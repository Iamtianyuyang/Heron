use std::collections::{HashMap, HashSet};
use std::io::{self, BufRead, Write};

use heron_domain::{Link, LinksFile, Region, Review, Role};
use serde_json::{json, Map, Value};

use crate::channel::WAITING as CHANNEL_WAITING;
use crate::crypto::is_uuid_format;
use crate::project::code_search::{CodeSearch, TaskSources};
use crate::project::{
    is_code_path, is_review_source, keeps_outside_selection, project_path_parts, utf16_len,
    validate_candidate, ProjectView,
};
use crate::selection_task::SelectionAnswer;
use crate::server::Server;
use crate::store::{
    LinkPatch, RegionPatch, SnapshotError, SnapshotStore, UpdatedRecord, WriteOutcome,
};

pub const MAX_REQUEST_BYTES: usize = 1024 * 1024;
const MAX_RESULT_BYTES: usize = 128 * 1024;
// Most recent first. A newer client decides whether it can use our fallback.
const PROTOCOL_VERSIONS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
const VISUAL_STANDARD_URI: &str = "heron://design/standards";
const VISUAL_STANDARD: &str = include_str!("../../../docs/visual-system.md");

type RpcResult<T> = Result<T, (i32, String)>;
type DraftRange = (String, u64, u64, Option<(u64, u64)>);

pub enum InputLine {
    Line(Vec<u8>),
    TooLarge,
    Eof,
}

pub fn read_input_line(reader: &mut impl BufRead) -> io::Result<InputLine> {
    let mut line = Vec::new();
    let mut too_large = false;
    loop {
        let (consumed, found_newline) = {
            let buffer = reader.fill_buf()?;
            if buffer.is_empty() {
                if line.is_empty() && !too_large {
                    return Ok(InputLine::Eof);
                }
                return if too_large || line.len() > MAX_REQUEST_BYTES {
                    Ok(InputLine::TooLarge)
                } else {
                    Ok(InputLine::Line(line))
                };
            }
            let newline = buffer.iter().position(|byte| *byte == b'\n');
            let chunk_len = newline.unwrap_or(buffer.len());
            if !too_large {
                let remaining = MAX_REQUEST_BYTES
                    .saturating_add(1)
                    .saturating_sub(line.len());
                let accepted = chunk_len.min(remaining);
                line.extend_from_slice(&buffer[..accepted]);
                if accepted < chunk_len {
                    too_large = true;
                }
            }
            (
                chunk_len + usize::from(newline.is_some()),
                newline.is_some(),
            )
        };
        reader.consume(consumed);
        if found_newline {
            if too_large {
                return Ok(InputLine::TooLarge);
            }
            while matches!(line.last(), Some(b'\n' | b'\r')) {
                line.pop();
            }
            return if line.len() > MAX_REQUEST_BYTES {
                Ok(InputLine::TooLarge)
            } else {
                Ok(InputLine::Line(line))
            };
        }
    }
}

pub fn handle_line(line: &[u8], server: &Server) -> Option<Value> {
    let request: Value = match serde_json::from_slice(line) {
        Ok(request) => request,
        Err(_) => return Some(error(Value::Null, -32700, "Parse error")),
    };
    let Some(object) = request.as_object() else {
        return Some(error(Value::Null, -32600, "Invalid request"));
    };
    let id = object.get("id").cloned();
    let response_id = id.clone().unwrap_or(Value::Null);
    if object.get("jsonrpc").and_then(Value::as_str) != Some("2.0")
        || object.get("method").and_then(Value::as_str).is_none()
    {
        return Some(error(response_id, -32600, "Invalid request"));
    }
    let method = object["method"].as_str().unwrap_or_default();
    id.as_ref()?;
    let params = object.get("params").cloned().unwrap_or_else(|| json!({}));
    match dispatch(method, params, server) {
        Ok(result) => Some(json!({ "jsonrpc": "2.0", "id": response_id, "result": result })),
        Err((code, message)) => Some(error(response_id, code, &message)),
    }
}

fn dispatch(method: &str, params: Value, server: &Server) -> RpcResult<Value> {
    match method {
        "initialize" => initialize(params, server.store().write_enabled()),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({
            "tools": tool_definitions(server.store().write_enabled())
        })),
        "tools/call" => call_tool(params, server),
        "resources/list" => Ok(resources_list()),
        "resources/templates/list" => Ok(json!({ "resourceTemplates": [] })),
        "resources/read" => resources_read(params),
        _ => Err((-32601, "Method not found".into())),
    }
}

mod args;
mod call;
mod drafts;
mod handshake;
mod patch;
mod preview;
mod queries;
mod tools;

use call::*;
use handshake::*;
use preview::*;
use tools::*;

pub use preview::write_response;
