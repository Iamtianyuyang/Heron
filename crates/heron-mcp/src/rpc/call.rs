use super::args::*;
use super::drafts::*;
use super::patch::*;
use super::preview::*;
use super::queries::*;
use super::*;

pub(super) fn call_tool(params: Value, server: &Server) -> RpcResult<Value> {
    let object = params
        .as_object()
        .ok_or_else(|| (-32602, "Tool call params must be an object".to_string()))?;
    let name = object
        .get("name")
        .and_then(Value::as_str)
        .ok_or_else(|| (-32602, "Missing tool name".to_string()))?;
    let arguments = object
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| json!({}));
    let arguments = arguments
        .as_object()
        .ok_or_else(|| (-32602, "Tool arguments must be an object".to_string()))?;
    match execute_tool(name, arguments, server)? {
        Ok(structured) => {
            server.record_tool(name, arguments, &structured);
            tool_result(structured)
        }
        Err(message) => Ok(tool_error(&message)),
    }
}

pub(super) fn execute_tool(
    name: &str,
    arguments: &Map<String, Value>,
    server: &Server,
) -> RpcResult<Result<Value, String>> {
    let store = server.store();
    match name {
        "heron_registry_snapshot" => {
            expect_keys(arguments, &[])?;
            Ok(store.snapshot().map(snapshot_value).map_err(snapshot_error))
        }
        "heron_registry_region" => {
            expect_keys(arguments, &["id"])?;
            let id = identifier(arguments, "id")?;
            Ok(store.snapshot().map_err(snapshot_error).and_then(|loaded| {
                let (_, _, visible) = visible_parts(&loaded.file);
                visible
                    .get(id)
                    .copied()
                    .map(|region| {
                        let mut region = region.clone();
                        if derived_parent_id(&region, &visible).is_none() {
                            region.parent_id = None;
                        }
                        json!({
                            "projectKey": loaded.state.project_key,
                            "registryRevision": loaded.state.registry_revision,
                            "registrySchema": loaded.state.registry_schema,
                            "region": region
                        })
                    })
                    .ok_or_else(|| "Requested region or link does not exist.".into())
            }))
        }
        "heron_registry_link" => {
            expect_keys(arguments, &["id"])?;
            let id = identifier(arguments, "id")?;
            Ok(store.snapshot().map_err(snapshot_error).and_then(|loaded| {
                let (_, links, _) = visible_parts(&loaded.file);
                links
                    .iter()
                    .find(|link| link.id == id)
                    .copied()
                    .cloned()
                    .ok_or_else(|| "Requested region or link does not exist.".into())
                    .map(|link| {
                        json!({
                            "projectKey": loaded.state.project_key,
                            "registryRevision": loaded.state.registry_revision,
                            "registrySchema": loaded.state.registry_schema,
                            "link": link
                        })
                    })
            }))
        }
        "heron_project" => {
            expect_keys(arguments, &[])?;
            let project = ProjectView::new(store.root().to_path_buf());
            let result = (|| {
                let name = project.manifest_name().map_err(|error| error.to_string())?;
                let (documents, truncated) = project
                    .list_documents()
                    .map_err(|error| error.to_string())?;
                let loaded = store.snapshot().map_err(snapshot_error)?;
                let (regions, links, _) = visible_parts(&loaded.file);
                Ok(json!({
                    "name": name,
                    "documents": documents,
                    "truncated": truncated,
                    "regionCount": regions.len(),
                    "linkCount": links.len()
                }))
            })();
            Ok(result)
        }
        "heron_search" => search_tool(arguments, store),
        "heron_notes" => notes_tool(arguments, store),
        "heron_context" => context_tool(arguments, store),
        "heron_lookup_line" => lookup_line_tool(arguments, store),
        "heron_read_document" => {
            expect_keys(arguments, &["file", "page", "offset"])?;
            let file = required_str(arguments, "file", 1, 1024)?;
            let page = optional_u64(arguments, "page", 1)?;
            let offset = optional_offset(arguments)?;
            let project = ProjectView::new(store.root().to_path_buf());
            let result = project
                .read_document(file, page, offset as u64)
                .map_err(|error| error.to_string());
            if let Ok(document) = &result {
                server
                    .channel()
                    .track_document(file, offset as u64, document);
            }
            Ok(result)
        }
        "heron_propose_links" => propose_links_tool(arguments, store),
        "heron_identity" => Ok(identity_tool(arguments, server)),
        "heron_pair_desktop" => Ok(pair_desktop_tool(arguments, server)),
        "heron_library_search" => Ok(library_search_tool(arguments, server)),
        "heron_symbol_lookup" => Ok(symbol_lookup_tool(arguments, server)),
        "heron_library_result" => Ok(library_result_tool(arguments, server)),
        "heron_current_selection" => Ok(current_selection_tool(arguments, server)),
        "heron_current_selection_result" => Ok(current_selection_result_tool(arguments, server)),
        "heron_find_code" => Ok(find_code_tool(arguments, server)),
        "heron_take_task" => Ok(take_task_tool(arguments, server)),
        "heron_submit_result" => Ok(submit_result_tool(arguments, server)),
        "heron_prepare_draft" => prepare_draft_tool(arguments, server),
        "heron_registry_update_link" => {
            let (id, expected, patch) = parse_link_patch(arguments)?;
            Ok(store
                .update_link(id, expected, patch)
                .map(write_outcome_value)
                .map_err(snapshot_error))
        }
        "heron_registry_update_region" => {
            let (id, expected, patch) = parse_region_patch(arguments)?;
            Ok(store
                .update_region(id, expected, patch)
                .map(write_outcome_value)
                .map_err(snapshot_error))
        }
        _ => Err((-32602, "Unknown tool".into())),
    }
}

pub(super) fn tool_input_error(error: (i32, String)) -> String {
    error.1
}

pub(super) fn identity_tool(
    arguments: &Map<String, Value>,
    server: &Server,
) -> Result<Value, String> {
    expect_keys(arguments, &[]).map_err(tool_input_error)?;
    Ok(server.identity().peer())
}

pub(super) fn pair_desktop_tool(
    arguments: &Map<String, Value>,
    server: &Server,
) -> Result<Value, String> {
    expect_keys(arguments, &[]).map_err(tool_input_error)?;
    server.channel().pair(server.identity())
}

pub(super) fn library_search_tool(
    arguments: &Map<String, Value>,
    server: &Server,
) -> Result<Value, String> {
    expect_keys(arguments, &["query", "method"]).map_err(tool_input_error)?;
    let query = required_session_text(arguments, "query", 240, true).map_err(tool_input_error)?;
    let method = match arguments.get("method") {
        None => "keyword",
        Some(value) => value
            .as_str()
            .filter(|method| matches!(*method, "keyword" | "related" | "semantic"))
            .ok_or_else(|| "method must be keyword, related or semantic".to_string())?,
    };
    server.channel().request(&query, method, None)
}

pub(super) fn symbol_lookup_tool(
    arguments: &Map<String, Value>,
    server: &Server,
) -> Result<Value, String> {
    expect_keys(arguments, &["regionId", "query"]).map_err(tool_input_error)?;
    let region_id =
        required_session_text(arguments, "regionId", 256, true).map_err(tool_input_error)?;
    let query = required_session_text(arguments, "query", 128, true).map_err(tool_input_error)?;
    server
        .channel()
        .request(&query, "keyword", Some(&region_id))
}

pub(super) fn library_result_tool(
    arguments: &Map<String, Value>,
    server: &Server,
) -> Result<Value, String> {
    expect_keys(arguments, &["requestId"]).map_err(tool_input_error)?;
    let request_id = required_uuid(arguments, "requestId").map_err(tool_input_error)?;
    server.channel().result(&request_id)
}

pub(super) fn current_selection_tool(
    arguments: &Map<String, Value>,
    server: &Server,
) -> Result<Value, String> {
    expect_keys(arguments, &["note", "includeSelected", "intent"]).map_err(tool_input_error)?;
    let intent = arguments
        .get("intent")
        .map(|v| {
            serde_json::from_value(v.clone())
                .map_err(|_| "intent must be explain or split".to_string())
        })
        .transpose()?;
    let note = match arguments.get("note") {
        None => String::new(),
        Some(value) => {
            let note = value
                .as_str()
                .ok_or_else(|| "note must be a string".to_string())?;
            if utf16_len(note) > 120 || note.chars().any(char::is_control) {
                return Err(
                    "note must be at most 120 characters without control characters".into(),
                );
            }
            note.trim().to_string()
        }
    };
    let include_selected = match arguments.get("includeSelected") {
        None => intent.is_some(),
        Some(value) => value
            .as_bool()
            .ok_or_else(|| "includeSelected must be a boolean".to_string())?,
    };
    match intent {
        Some(intent) => server
            .channel()
            .request_analysis(&note, include_selected, intent),
        None => server.channel().request_selection(&note, include_selected),
    }
    .map_err(|error| {
        if error == CHANNEL_WAITING {
            "Desktop is not paired or connected. Pair and connect the MCP panel first.".to_string()
        } else {
            error
        }
    })
}

pub(super) fn current_selection_result_tool(
    arguments: &Map<String, Value>,
    server: &Server,
) -> Result<Value, String> {
    expect_keys(arguments, &["requestId"]).map_err(tool_input_error)?;
    let request_id = required_uuid(arguments, "requestId").map_err(tool_input_error)?;
    server.channel().selection_result(&request_id)
}

pub(super) fn take_task_tool(
    arguments: &Map<String, Value>,
    server: &Server,
) -> Result<Value, String> {
    expect_keys(arguments, &[]).map_err(tool_input_error)?;
    server.channel().take_task()
}

pub(super) fn task_sources(server: &Server) -> Result<TaskSources, String> {
    let registry = server.store().snapshot().map_err(snapshot_error)?;
    Ok(TaskSources::new(
        ProjectView::new(server.store().root().to_path_buf()),
        &registry.file,
    ))
}

pub(super) fn find_code_tool(
    arguments: &Map<String, Value>,
    server: &Server,
) -> Result<Value, String> {
    let input: CodeSearch =
        serde_json::from_value(Value::Object(arguments.clone())).map_err(|_| {
            "Use taskId and a literal query, or file with 1-based start/end.".to_string()
        })?;
    let id = input.task_id.clone();
    let check = || {
        server.channel().selection_job(&id)?.ok_or_else(|| {
            "Use the desktop Ask AI action, then heron_take_task before searching.".to_string()
        })
    };
    check()?;
    let hit = task_sources(server)?.find(input)?;
    // A disconnect, expiry or cancellation during disk IO revokes the grant.
    check()?;
    Ok(hit)
}

pub(super) fn submit_result_tool(
    arguments: &Map<String, Value>,
    server: &Server,
) -> Result<Value, String> {
    expect_keys(arguments, &["taskId", "result"]).map_err(tool_input_error)?;
    let task_id = required_uuid(arguments, "taskId").map_err(tool_input_error)?;
    let result = arguments.get("result").ok_or("result is required")?;
    if let Some(task) = server.channel().selection_job(&task_id)? {
        let value = if let Some(raw) = result.as_str() {
            serde_json::from_str(raw).map_err(|_| "Expected JSON selection result.")?
        } else {
            result.clone()
        };
        let mut answer = SelectionAnswer::parse(&value, task.paper_lines.len())?;
        let sources = task_sources(server)?;
        for part in &mut answer.parts {
            if let Some(s) = &mut part.source {
                let text = sources.read(&s.file)?;
                s.excerpt = s.verified_excerpt(&text)?;
                for binding in &part.bindings {
                    binding.paper_span(&task.paper_lines)?;
                    binding.code_span(s)?;
                }
            }
        }
        let checked = serde_json::to_string(&answer).map_err(|_| "Cannot encode result.")?;
        return server.channel().submit_result(&task_id, &checked);
    }
    let result = result
        .as_str()
        .filter(|s| !s.is_empty() && utf16_len(s) <= 65_536)
        .ok_or_else(|| "result is missing or too long".to_string())?;
    server.channel().submit_result(&task_id, result)
}
