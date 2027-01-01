use std::collections::{HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use serde_json::{json, Value};

use crate::crypto::{
    b64_decode, b64_encode, channel_id, is_legacy_job_id, now_ms, random_uuid_v4, ChannelKeys,
    Direction, ExchangeKeyPair, CHANNEL_LIMIT,
};
use crate::identity::SigningIdentity;
use heron_exec::is_link_or_reparse;

pub const WAITING: &str = "Desktop approval required. No material available.";
const NOT_CONNECTED: &str = "MCP desktop session is not connected";
const INVALID_SELECTION: &str = "The desktop shared a selection payload this server cannot read.";
/// Distinct from [`WAITING`] so a client can tell "not connected" from "busy".
pub const SLOT_BUSY: &str = "Another desktop request is awaiting review or pickup";
/// Wire `method` of the read-only current-selection request.
pub const METHOD_CURRENT_SELECTION: &str = "current_selection";
const SELECTION_REQUEST_WAIT: u64 = 120_000;
const TERMINAL_RECEIPT_TTL: u64 = 60_000;
const NO_TASK: &str = "No active desktop task for this connection.";
const INVALID_RESULT: &str =
    "Return an unmodified proposal, review draft or a short heron-batch-v1 report for this task.";
const LINK_WAIT: u64 = 45_000;
const PAIR_WAIT: u64 = 120_000;
const REQUEST_WAIT: u64 = 10 * 60_000;
const RESULT_WAIT: u64 = 60_000;
const HEARTBEAT_PUBLISH: u64 = 5_000;

pub(crate) type FileId = (u64, u64);

pub struct ChannelManager {
    root: PathBuf,
    project: String,
    session: String,
    inner: Mutex<Option<ChannelSession>>,
}

impl ChannelManager {
    pub fn new(root: PathBuf, project: String, session: String) -> Self {
        Self {
            root,
            project,
            session,
            inner: Mutex::new(None),
        }
    }

    pub fn start_background(self: &Arc<Self>) {
        let weak = Arc::downgrade(self);
        let _ = thread::Builder::new()
            .name("heron-mcp-channel".into())
            .spawn(move || loop {
                thread::sleep(Duration::from_millis(100));
                let Some(manager) = weak.upgrade() else {
                    break;
                };
                manager.tick();
            });
    }

    pub fn pair(&self, identity: &SigningIdentity) -> Result<Value, String> {
        let root = fs::canonicalize(&self.root)
            .map_err(|_| "Cannot resolve the project root".to_string())?;
        let exchange = ExchangeKeyPair::generate()?;
        let peer = identity.peer();
        let receipt = json!({
            "format": "heron-channel-v1",
            "peer": peer,
            "exchange": exchange.exchange()
        });
        let address = channel_id(
            "heron-channel-v1",
            &self.project,
            &self.session,
            peer.get("fingerprint")
                .and_then(Value::as_str)
                .unwrap_or_default(),
            exchange.exchange(),
        );
        let temp = std::env::temp_dir()
            .canonicalize()
            .map_err(|_| "Cannot resolve the temporary directory".to_string())?;
        let folder = temp.join(format!("heron-mcp-v1-{address}"));
        if folder.starts_with(&root) || root.starts_with(&folder) {
            return Err(WAITING.into());
        }
        let prefix = format!("heron-mcp-v1/{address}/{}\n", self.project);
        let offer_packet = json!({ "format": "heron-offer-v1" });
        let envelope = identity.seal(offer_packet, &address)?;
        let offer = format!(
            ".{}",
            b64_encode(
                &serde_json::to_vec(&envelope)
                    .map_err(|_| "Cannot encode the pairing offer".to_string())?
            )
        );
        let folder_id = create_channel_folder(&folder)?;
        if initialize_channel_frames(
            &folder,
            folder_id,
            format!("{prefix}.").as_bytes(),
            format!("{prefix}{offer}").as_bytes(),
        )
        .is_err()
        {
            return Err(WAITING.into());
        }
        let now = now_ms();
        let session = ChannelSession {
            folder,
            folder_id,
            address,
            prefix,
            expected_request: offer,
            expected_response: ".".into(),
            expected_outgoing: None,
            expires: now + PAIR_WAIT,
            exchange,
            client_exchange: None,
            cipher: None,
            last_serial: 0,
            previous: ".".into(),
            ended: false,
            sequence: 0,
            last_published: 0,
            published_audit: 0,
            audit_number: 0,
            audit: Vec::new(),
            request: None,
            result: None,
            terminal: None,
            jobs: JobsState::default(),
            failures: 0,
            dirty: false,
        };
        let mut guard = self
            .inner
            .lock()
            .map_err(|_| "Channel state is unavailable".to_string())?;
        if let Some(mut previous) = guard.take() {
            previous.close();
        }
        *guard = Some(session);
        Ok(receipt)
    }

    pub fn request(
        &self,
        query: &str,
        method: &str,
        region_id: Option<&str>,
    ) -> Result<Value, String> {
        self.request_with_ttl(query, method, region_id, false, REQUEST_WAIT)
    }

    /// Ask the desktop for a material request with an explicit lifetime.
    ///
    /// `include_selected` is only meaningful for [`METHOD_CURRENT_SELECTION`]
    /// and adds the `includeSelected` wire key the desktop reads.
    pub fn request_with_ttl(
        &self,
        query: &str,
        method: &str,
        region_id: Option<&str>,
        include_selected: bool,
        ttl_ms: u64,
    ) -> Result<Value, String> {
        self.request_material(query, method, region_id, include_selected, ttl_ms, None)
    }

    fn request_material(
        &self,
        query: &str,
        method: &str,
        region_id: Option<&str>,
        include_selected: bool,
        ttl_ms: u64,
        intent: Option<crate::selection_task::Intent>,
    ) -> Result<Value, String> {
        let now = now_ms();
        let mut guard = self.lock()?;
        let live = guard.as_mut().ok_or_else(|| WAITING.to_string())?;
        live.expire(now);
        if !live.connected(now) {
            return Err(WAITING.into());
        }
        live.jobs.expire(now, &mut live.dirty);
        if intent.is_some() && live.jobs.task.is_some() {
            return Err("A desktop task is already active. Use heron_take_task first.".into());
        }
        if live.request.is_some() || live.result.is_some() {
            return Err(SLOT_BUSY.into());
        }
        let id = random_uuid_v4()?;
        let mut request = json!({
            "id": id,
            "text": query,
            "method": method,
            "expires": now.saturating_add(ttl_ms)
        });
        if let Some(region_id) = region_id {
            if let Some(object) = request.as_object_mut() {
                object.insert("regionId".into(), json!(region_id));
            }
        }
        if include_selected {
            if let Some(object) = request.as_object_mut() {
                object.insert("includeSelected".into(), json!(true));
            }
        }
        if let Some(intent) = intent {
            request["intent"] = json!(intent);
        }
        live.terminal = None;
        live.request = Some(request);
        live.dirty = true;
        // The library tools keep their exact two-key receipt (an existing test
        // pins that key set); only the selection ticket also names its expiry.
        let mut receipt = json!({ "status": "pending", "requestId": id });
        if method == METHOD_CURRENT_SELECTION {
            receipt["expires"] = json!(now.saturating_add(ttl_ms));
        }
        Ok(receipt)
    }

    /// Read-only request for the desktop's current unsaved selection.
    pub fn request_selection(&self, note: &str, include_selected: bool) -> Result<Value, String> {
        self.request_selection_with_ttl(note, include_selected, SELECTION_REQUEST_WAIT)
    }

    pub(crate) fn request_analysis(
        &self,
        note: &str,
        include_selected: bool,
        intent: crate::selection_task::Intent,
    ) -> Result<Value, String> {
        let purpose = match intent {
            crate::selection_task::Intent::Explain => "查找对应实现",
            crate::selection_task::Intent::Split => "按步骤细分",
        };
        let text = if note.is_empty() {
            purpose.to_string()
        } else {
            format!("{purpose} · {note}")
        };
        self.request_material(
            &text,
            METHOD_CURRENT_SELECTION,
            None,
            include_selected,
            SELECTION_REQUEST_WAIT,
            Some(intent),
        )
    }

    /// Same as [`ChannelManager::request_selection`] with a caller-chosen
    /// lifetime, so integration tests do not have to wait two minutes.
    pub fn request_selection_with_ttl(
        &self,
        note: &str,
        include_selected: bool,
        ttl_ms: u64,
    ) -> Result<Value, String> {
        let subject = if include_selected {
            "读取当前选区"
        } else {
            "读取当前未保存框选"
        };
        let text = if note.trim().is_empty() {
            subject.to_string()
        } else {
            format!("{subject} · {}", note.trim())
        };
        self.request_with_ttl(
            &text,
            METHOD_CURRENT_SELECTION,
            None,
            include_selected,
            ttl_ms,
        )
    }

    pub fn result(&self, request_id: &str) -> Result<Value, String> {
        let now = now_ms();
        let mut guard = self.lock()?;
        let live = guard.as_mut().ok_or_else(|| WAITING.to_string())?;
        live.expire(now);
        let Some(result) = live.result.as_ref() else {
            return Err(WAITING.into());
        };
        // A selection ticket is only reachable through `selection_result`; the
        // library tool must not consume or expose it.
        if result.method == METHOD_CURRENT_SELECTION {
            return Err(WAITING.into());
        }
        if result.id != request_id || result.expires <= now {
            return Err(WAITING.into());
        }
        let Some(result) = live.result.take() else {
            return Err(WAITING.into());
        };
        Ok(json!({ "materials": result.rows }))
    }

    /// Six-state read of a selection ticket. Unlike [`ChannelManager::result`]
    /// it names the terminal outcome, because a selection request is not a
    /// library enumeration guess: the desktop already showed it to the user.
    pub fn selection_result(&self, request_id: &str) -> Result<Value, String> {
        let now = now_ms();
        let mut guard = self.lock().map_err(|_| NOT_CONNECTED.to_string())?;
        let Some(live) = guard.as_mut() else {
            return Err(NOT_CONNECTED.into());
        };
        live.expire(now);
        if !live.connected(now) {
            return Ok(json!({ "requestId": request_id, "status": "not_found" }));
        }
        if live.result.as_ref().is_some_and(|result| {
            result.id == request_id && result.method == METHOD_CURRENT_SELECTION
        }) {
            let result = live.result.take().expect("checked above");
            if result.expires <= now {
                return Ok(json!({ "requestId": request_id, "status": "not_found" }));
            }
            let Some(row) = result.rows.first() else {
                return Err(INVALID_SELECTION.into());
            };
            let Some(text) = row.get("text").and_then(Value::as_str) else {
                return Err(INVALID_SELECTION.into());
            };
            let selection: Value = serde_json::from_str(text).map_err(|_| INVALID_SELECTION)?;
            if selection.get("format").and_then(Value::as_str)
                != Some(heron_domain::SELECTION_FORMAT)
            {
                return Err(INVALID_SELECTION.into());
            }
            live.terminal = Some(TerminalReceipt {
                id: request_id.to_string(),
                outcome: "consumed",
                expires: now.saturating_add(TERMINAL_RECEIPT_TTL),
            });
            let mut out = json!({
                "requestId": request_id,
                "status": "shared",
                "finishedAt": now,
                "selection": selection
            });
            if live
                .jobs
                .task
                .as_ref()
                .is_some_and(|job| job["id"] == request_id && job.get("selection").is_some())
            {
                out["taskId"] = json!(request_id);
                out["next"] = json!("Call heron_take_task now, verify code via heron_find_code, then send heron_submit_result.");
            }
            let items = selection_audit_items(&selection);
            if !items.is_empty() {
                out["items"] = Value::Array(items);
            }
            return Ok(out);
        }
        if live
            .request
            .as_ref()
            .filter(|request| {
                request.get("method").and_then(Value::as_str) == Some(METHOD_CURRENT_SELECTION)
            })
            .and_then(|request| request.get("id").and_then(Value::as_str))
            == Some(request_id)
        {
            let expires = live
                .request
                .as_ref()
                .and_then(|request| request.get("expires").and_then(Value::as_u64))
                .unwrap_or(now);
            return Ok(json!({
                "requestId": request_id,
                "status": "pending",
                "expires": expires
            }));
        }
        if live
            .terminal
            .as_ref()
            .is_some_and(|receipt| receipt.id == request_id && receipt.expires > now)
        {
            let outcome = live
                .terminal
                .as_ref()
                .map(|receipt| receipt.outcome)
                .unwrap_or("expired");
            return Ok(json!({
                "requestId": request_id,
                "status": outcome,
                "finishedAt": now
            }));
        }
        Ok(json!({ "requestId": request_id, "status": "not_found" }))
    }

    pub fn take_task(&self) -> Result<Value, String> {
        let now = now_ms();
        let mut guard = self.lock()?;
        let live = guard.as_mut().ok_or_else(|| WAITING.to_string())?;
        live.expire(now);
        if !live.connected(now) {
            return Err(WAITING.into());
        }
        let mut dirty = false;
        let task = live.jobs.take(now, &mut dirty);
        if dirty {
            live.dirty = true;
        }
        task.ok_or_else(|| NO_TASK.to_string())
    }

    /// A read grant exists only for a selection explicitly sent from the
    /// connected desktop and picked up by this same client. Legacy jobs and
    /// ordinary read-only selection tickets do not grant code search.
    pub(crate) fn selection_job(
        &self,
        id: &str,
    ) -> Result<Option<crate::selection_task::SelectionTask>, String> {
        let now = now_ms();
        let mut guard = self.lock()?;
        let live = guard.as_mut().ok_or(NO_TASK)?;
        live.expire(now);
        if !live.connected(now) {
            return Err(NO_TASK.into());
        }
        live.jobs.expire(now, &mut live.dirty);
        let task = live
            .jobs
            .task
            .as_ref()
            .filter(|v| {
                v["id"].as_str() == Some(id)
                    && live
                        .jobs
                        .progress
                        .as_ref()
                        .is_some_and(|p| p.stage == JobStage::Reading)
            })
            .ok_or(NO_TASK)?;
        if task.get("selection").is_none() {
            return Ok(None);
        }
        serde_json::from_value(task.clone())
            .map(Some)
            .map_err(|_| NO_TASK.into())
    }

    pub fn submit_result(&self, task_id: &str, result: &str) -> Result<Value, String> {
        let now = now_ms();
        let mut guard = self.lock()?;
        let live = guard.as_mut().ok_or_else(|| WAITING.to_string())?;
        live.expire(now);
        if !live.connected(now) {
            return Err(WAITING.into());
        }
        let mut dirty = false;
        let response = live
            .jobs
            .submit(task_id, result, now, &mut dirty)
            .map_err(|error| error.to_string())?;
        if dirty {
            live.dirty = true;
        }
        Ok(response)
    }

    pub fn track_document(&self, file: &str, offset: u64, document: &Value) {
        let now = now_ms();
        let Ok(mut guard) = self.lock() else {
            return;
        };
        let Some(live) = guard.as_mut() else {
            return;
        };
        live.expire(now);
        if !live.connected(now) {
            return;
        }
        let mut dirty = false;
        live.jobs.read(file, offset, document, now, &mut dirty);
        if dirty {
            live.dirty = true;
        }
    }

    pub fn record(&self, tool: &str, candidate_paths: &[String]) {
        let now = now_ms();
        let Ok(mut guard) = self.lock() else {
            return;
        };
        let Some(live) = guard.as_mut() else {
            return;
        };
        if !live.connected(now) {
            return;
        }
        let mut seen = HashSet::new();
        let mut paths = Vec::new();
        for path in candidate_paths {
            if paths.len() >= 12 {
                break;
            }
            if safely_relative_path(path) && seen.insert(path.clone()) {
                paths.push(path.clone());
            }
        }
        live.audit_number = live.audit_number.saturating_add(1);
        live.audit.insert(
            0,
            json!({
                "tool": tool,
                "paths": paths,
                "seq": live.audit_number,
                "time": now
            }),
        );
        live.audit.truncate(64);
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Option<ChannelSession>>, String> {
        self.inner
            .lock()
            .map_err(|_| "Channel state is unavailable".to_string())
    }

    fn tick(&self) {
        let Ok(mut guard) = self.lock() else {
            return;
        };
        let Some(live) = guard.as_mut() else {
            return;
        };
        live.step();
        if live.ended {
            let _ = guard.take();
        }
    }
}

impl Drop for ChannelManager {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.inner.lock() {
            if let Some(mut live) = guard.take() {
                live.close();
            }
        }
    }
}

mod frames;
mod jobs;
mod rows;
mod session;
use frames::*;
pub(crate) use frames::{file_matches, folder_identity, read_frame};
pub(crate) use jobs::job_valid;
use jobs::*;
pub(crate) use rows::{safely_relative_path, selection_audit_items, utf16_len};
use session::*;

#[cfg(test)]
mod tests;
