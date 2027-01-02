use super::frames::*;
use super::*;

pub(super) fn validate_offer_body(
    body: &str,
    spki: &[u8],
    receipt: &DesktopReceipt,
    address: &str,
    now: u64,
) -> Result<u64, String> {
    let Some(encoded) = body.strip_prefix('.') else {
        return Err("MCP pairing offer is missing".into());
    };
    let bytes =
        b64_decode(encoded, OFFER_LIMIT).map_err(|_| "Invalid MCP pairing offer".to_string())?;
    let envelope: Value =
        serde_json::from_slice(&bytes).map_err(|_| "Invalid MCP pairing offer".to_string())?;
    let payload = envelope
        .get("payload")
        .and_then(Value::as_str)
        .ok_or_else(|| "Invalid MCP pairing offer".to_string())?;
    let signature = envelope
        .get("signature")
        .and_then(Value::as_str)
        .ok_or_else(|| "Invalid MCP pairing offer".to_string())?;
    let signature =
        b64_decode(signature, 256).map_err(|_| "Invalid MCP pairing offer".to_string())?;
    if envelope.get("format").and_then(Value::as_str) != Some("heron-signed-v1")
        || !verify_spki_fixed(spki, payload.as_bytes(), &signature)
    {
        return Err("MCP pairing offer signature is invalid".into());
    }
    let data: Value =
        serde_json::from_str(payload).map_err(|_| "Invalid MCP pairing offer".to_string())?;
    let issued =
        safe_u64(data.get("issued")).ok_or_else(|| "Invalid MCP pairing offer".to_string())?;
    if data.get("project").and_then(Value::as_str) != Some(receipt.peer.project.as_str())
        || data.get("session").and_then(Value::as_str) != Some(receipt.peer.session.as_str())
        || data.get("challenge").and_then(Value::as_str) != Some(address)
        || data
            .get("packet")
            .and_then(|packet| packet.get("format"))
            .and_then(Value::as_str)
            != Some("heron-offer-v1")
        || issued > now
    {
        return Err(STALE_CHANNEL.into());
    }
    if now - issued > OFFER_AGE_MS {
        return Err("MCP pairing offer has expired".into());
    }
    let expires = issued.saturating_add(OFFER_AGE_MS);
    Ok(expires)
}

pub(super) fn validate_snapshot(value: &Value, last_sequence: u64, now: u64) -> Result<(), String> {
    let object = value
        .as_object()
        .ok_or_else(|| "Invalid MCP snapshot".to_string())?;
    let sequence =
        safe_u64(object.get("sequence")).ok_or_else(|| "Invalid MCP snapshot".to_string())?;
    let time = safe_u64(object.get("time")).ok_or_else(|| "Invalid MCP snapshot".to_string())?;
    if sequence < last_sequence || time > now || now - time > SNAPSHOT_AGE_MS {
        return Err("MCP snapshot is stale".into());
    }
    if object
        .get("acceptsJobs")
        .is_some_and(|value| !value.is_null() && !value.is_boolean())
    {
        return Err("Invalid MCP snapshot".into());
    }
    let audit = object
        .get("audit")
        .and_then(Value::as_array)
        .ok_or_else(|| "Invalid MCP snapshot".to_string())?;
    if audit.len() > 64 {
        return Err("Invalid MCP snapshot".into());
    }
    for entry in audit {
        validate_audit_entry(entry)?;
    }
    if let Some(request) = object.get("request").filter(|value| !value.is_null()) {
        validate_request(request)?;
    }
    if let Some(job) = object.get("job").filter(|value| !value.is_null()) {
        validate_job_progress(job)?;
    }
    Ok(())
}

pub(super) fn validate_audit_entry(value: &Value) -> Result<(), String> {
    let object = value
        .as_object()
        .ok_or_else(|| "Invalid MCP audit entry".to_string())?;
    let tool = object
        .get("tool")
        .and_then(Value::as_str)
        .ok_or_else(|| "Invalid MCP audit entry".to_string())?;
    if safe_u64(object.get("seq")).is_none()
        || safe_u64(object.get("time")).is_none()
        || !valid_tool_name(tool)
    {
        return Err("Invalid MCP audit entry".into());
    }
    let paths = object
        .get("paths")
        .and_then(Value::as_array)
        .ok_or_else(|| "Invalid MCP audit entry".to_string())?;
    if paths.len() > 12
        || paths
            .iter()
            .any(|path| path.as_str().is_none_or(|path| utf16_len(path) > 1024))
    {
        return Err("Invalid MCP audit entry".into());
    }
    Ok(())
}

pub(super) fn validate_request(value: &Value) -> Result<(), String> {
    let object = value
        .as_object()
        .ok_or_else(|| "Invalid MCP request".to_string())?;
    let _ = object
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| is_protocol_id36(id))
        .ok_or_else(|| "Invalid MCP request".to_string())?;
    let text = object
        .get("text")
        .and_then(Value::as_str)
        .ok_or_else(|| "Invalid MCP request".to_string())?;
    let method = object
        .get("method")
        .and_then(Value::as_str)
        .ok_or_else(|| "Invalid MCP request".to_string())?;
    if text.trim().is_empty()
        || utf16_len(text) > 240
        || !matches!(
            method,
            "keyword" | "semantic" | "related" | "current_selection"
        )
        || safe_u64(object.get("expires")).is_none()
    {
        return Err("Invalid MCP request".into());
    }
    if let Some(intent) = object.get("intent") {
        if object["method"] != "current_selection"
            || !matches!(intent.as_str(), Some("explain" | "split"))
        {
            return Err("Invalid selection task intent".into());
        }
    }
    if let Some(include_selected) = object.get("includeSelected") {
        if !include_selected.is_boolean() {
            return Err("Invalid MCP request".into());
        }
    }
    if let Some(region) = object.get("regionId") {
        let region = region
            .as_str()
            .ok_or_else(|| "Invalid MCP request".to_string())?;
        if method != "keyword"
            || utf16_len(text) > 128
            || region.trim().is_empty()
            || utf16_len(region) > 256
            || region
                .chars()
                .chain(text.chars())
                .any(|character| character <= '\u{1f}' || character == '\u{7f}')
        {
            return Err("Invalid MCP request".into());
        }
    }
    Ok(())
}

pub(super) fn validate_job_progress(value: &Value) -> Result<(), String> {
    let object = value
        .as_object()
        .ok_or_else(|| "Invalid MCP job".to_string())?;
    let _ = object
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| is_protocol_id36(id))
        .ok_or_else(|| "Invalid MCP job".to_string())?;
    let stage = object
        .get("stage")
        .and_then(Value::as_str)
        .ok_or_else(|| "Invalid MCP job".to_string())?;
    if !matches!(stage, "queued" | "reading" | "returned") {
        return Err("Invalid MCP job".into());
    }
    let mut counts = [0u64; 4];
    for (index, field) in ["pages", "complete", "empty", "page"].iter().enumerate() {
        let count = safe_u64(object.get(*field))
            .filter(|count| *count <= 1_000_000)
            .ok_or_else(|| "Invalid MCP job".to_string())?;
        counts[index] = count;
    }
    if counts[1] > counts[0] || counts[2] > counts[1] || counts[3] > counts[0] {
        return Err("Invalid MCP job".into());
    }
    let has_result = object.contains_key("result");
    if (stage == "returned") != has_result {
        return Err("Invalid MCP job".into());
    }
    if stage == "returned" {
        let size = serde_json::to_vec(&object["result"])
            .map_err(|_| "Invalid MCP job".to_string())?
            .len();
        if size > 65_536 {
            return Err("Invalid MCP job".into());
        }
    }
    Ok(())
}

pub(super) fn public_rows(rows: &[DesktopMaterial]) -> Result<Vec<Value>, String> {
    if rows.len() > 8 {
        return Err("At most eight materials can be shared".into());
    }
    let mut output = Vec::with_capacity(rows.len());
    for row in rows {
        if utf16_len(&row.title) > 1024 || utf16_len(&row.text) > 8192 {
            return Err("Shared material is too large".into());
        }
        output.push(json!({ "title": row.title, "text": row.text }));
    }
    let size = serde_json::to_vec(&output)
        .map_err(|_| "Invalid shared material".to_string())?
        .len();
    if size > 65_536 {
        return Err("Shared material is too large".into());
    }
    Ok(output)
}

pub(super) fn replace_response(
    folder: &Path,
    folder_id: FileId,
    prefix: &str,
    previous: &str,
    next: &str,
) -> Result<(), String> {
    if next.len() > CHANNEL_LIMIT {
        return Err("MCP response frame is too large".into());
    }
    if folder_identity(folder).map_err(|_| STALE_CHANNEL.to_string())? != folder_id {
        return Err(STALE_CHANNEL.into());
    }
    let response = folder.join("response");
    let current = read_frame(&response, prefix, CHANNEL_LIMIT + prefix.len(), false)
        .map_err(|_| STALE_CHANNEL.to_string())?;
    if current != previous {
        return Err(STALE_CHANNEL.into());
    }
    let previous_bytes = format!("{prefix}{previous}");
    let (response_id, response_bytes) = capture_frame(&response, previous_bytes.as_bytes())?;
    let full = format!("{prefix}{next}");
    let temp_path = folder.join(format!(".response-{}", random_uuid_v4()?));
    let mut created = Vec::new();
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(&temp_path)
        .map_err(|error| error.to_string())?;
    let temp_id = heron_exec::file_identity(&file)
        .ok_or_else(|| "Cannot identify the MCP response frame".to_string())?;
    file.write_all(full.as_bytes())
        .and_then(|_| file.sync_data())
        .map_err(|error| error.to_string())?;
    created.push((temp_path.clone(), temp_id, full.as_bytes().to_vec()));
    drop(file);
    let result = (|| -> Result<(), String> {
        if folder_identity(folder).map_err(|_| STALE_CHANNEL.to_string())? != folder_id
            || !file_matches(&response, response_id, &response_bytes)
        {
            return Err(STALE_CHANNEL.into());
        }
        fs::remove_file(&response).map_err(|_| STALE_CHANNEL.to_string())?;
        fs::rename(&temp_path, &response).map_err(|_| STALE_CHANNEL.to_string())?;
        if folder_identity(folder).map_err(|_| STALE_CHANNEL.to_string())? != folder_id {
            return Err(STALE_CHANNEL.into());
        }
        let written = read_frame(&response, prefix, CHANNEL_LIMIT + prefix.len(), false)
            .map_err(|_| STALE_CHANNEL.to_string())?;
        if written != next {
            return Err(STALE_CHANNEL.into());
        }
        Ok(())
    })();
    if result.is_err() {
        for (path, identity, content) in created.iter().rev() {
            if file_matches(path, *identity, content) {
                let _ = fs::remove_file(path);
            }
        }
    }
    result
}
