use super::args::*;
use super::preview::*;
use super::*;

pub(super) fn parse_link_patch(
    arguments: &Map<String, Value>,
) -> RpcResult<(&str, u64, LinkPatch)> {
    expect_keys(arguments, &["id", "expectedRevision", "patch"])?;
    let id = identifier(arguments, "id")?;
    let expected = expected_revision(arguments)?;
    let patch = arguments
        .get("patch")
        .and_then(Value::as_object)
        .ok_or_else(|| (-32602, "patch must be an object".to_string()))?;
    expect_keys(patch, &["note", "review", "muted", "role"])?;
    if patch.is_empty() {
        return Err((-32602, "patch must contain at least one field".into()));
    }
    let note = match patch.get("note") {
        None => None,
        Some(value) => Some(
            value
                .as_str()
                .filter(|note| note.len() <= 4096)
                .ok_or_else(|| (-32602, "note must be a string up to 4096 bytes".into()))?
                .to_string(),
        ),
    };
    let review = match patch.get("review") {
        None => None,
        Some(value) => Some(parse_review(value)?),
    };
    let muted = match patch.get("muted") {
        None => None,
        Some(value) => Some(
            value
                .as_bool()
                .ok_or_else(|| (-32602, "muted must be a boolean".into()))?,
        ),
    };
    let role = match patch.get("role") {
        None => None,
        Some(value) => Some(parse_role(value)?),
    };
    Ok((
        id,
        expected,
        LinkPatch {
            note,
            review,
            muted,
            role,
        },
    ))
}

pub(super) fn parse_region_patch(
    arguments: &Map<String, Value>,
) -> RpcResult<(&str, u64, RegionPatch)> {
    expect_keys(arguments, &["id", "expectedRevision", "patch"])?;
    let id = identifier(arguments, "id")?;
    let expected = expected_revision(arguments)?;
    let patch = arguments
        .get("patch")
        .and_then(Value::as_object)
        .ok_or_else(|| (-32602, "patch must be an object".to_string()))?;
    expect_keys(patch, &["label", "summary", "review", "muted", "color"])?;
    if patch.is_empty() {
        return Err((-32602, "patch must contain at least one field".into()));
    }
    let label = match patch.get("label") {
        None => None,
        Some(value) => Some(
            value
                .as_str()
                .filter(|label| label.len() <= 200)
                .ok_or_else(|| (-32602, "label must be a string up to 200 bytes".into()))?
                .to_string(),
        ),
    };
    let summary = match patch.get("summary") {
        None => None,
        Some(value) => Some(
            value
                .as_str()
                .filter(|summary| summary.len() <= 2000)
                .ok_or_else(|| (-32602, "summary must be a string up to 2000 bytes".into()))?
                .to_string(),
        ),
    };
    let review = match patch.get("review") {
        None => None,
        Some(value) => Some(parse_review(value)?),
    };
    let muted = match patch.get("muted") {
        None => None,
        Some(value) => Some(
            value
                .as_bool()
                .ok_or_else(|| (-32602, "muted must be a boolean".into()))?,
        ),
    };
    let color = match patch.get("color") {
        None => None,
        Some(value) => Some(
            value
                .as_u64()
                .filter(|color| *color <= 7)
                .ok_or_else(|| (-32602, "color must be an integer from 0 to 7".into()))?
                as u8,
        ),
    };
    Ok((
        id,
        expected,
        RegionPatch {
            label,
            summary,
            review,
            muted,
            color,
        },
    ))
}

pub(super) fn parse_review(value: &Value) -> RpcResult<Review> {
    match value.as_str() {
        Some("draft") => Ok(Review::Draft),
        Some("confirmed") => Ok(Review::Confirmed),
        _ => Err((-32602, "review must be draft or confirmed".into())),
    }
}

pub(super) fn parse_role(value: &Value) -> RpcResult<Role> {
    match value.as_str() {
        Some("implements") => Ok(Role::Implements),
        Some("assumes") => Ok(Role::Assumes),
        Some("validates") => Ok(Role::Validates),
        Some("caveat") => Ok(Role::Caveat),
        Some("reference") => Ok(Role::Reference),
        _ => Err((-32602, "Unsupported link role".into())),
    }
}

pub(super) fn expected_revision(arguments: &Map<String, Value>) -> RpcResult<u64> {
    arguments
        .get("expectedRevision")
        .and_then(Value::as_u64)
        .filter(|revision| *revision >= 1)
        .ok_or_else(|| {
            (
                -32602,
                "expectedRevision must be a positive integer".to_string(),
            )
        })
}

pub(super) fn snapshot_value(loaded: heron_store::LoadedRegistry) -> Value {
    let file = visible_file(&loaded.file);
    json!({
        "projectKey": loaded.state.project_key,
        "registryRevision": loaded.state.registry_revision,
        "registrySchema": loaded.state.registry_schema,
        "file": file
    })
}

pub(super) fn write_outcome_value(outcome: WriteOutcome) -> Value {
    let mut value = Map::new();
    value.insert("projectKey".into(), json!(outcome.project_key));
    value.insert(
        "registryRevision".into(),
        json!(outcome.state.registry_revision),
    );
    value.insert(
        "registrySchema".into(),
        json!(outcome.state.registry_schema),
    );
    match outcome.record {
        UpdatedRecord::Link(link) => {
            value.insert("link".into(), json!(link));
        }
        UpdatedRecord::Region(region) => {
            value.insert("region".into(), json!(region));
        }
    }
    Value::Object(value)
}

pub(super) fn snapshot_error(error: SnapshotError) -> String {
    match error {
        SnapshotError::WriteDisabled => {
            "Write access is disabled. Restart heron-mcp with --allow-write to permit registry edits."
                .to_string()
        }
        SnapshotError::NotRegistered => {
            "Project is not registered in this SQLite data directory.".to_string()
        }
        SnapshotError::NotLoaded => {
            "Workspace registry or requested record is not available.".to_string()
        }
        SnapshotError::NotFound => "Requested region or link does not exist.".to_string(),
        SnapshotError::Invalid(message) => {
            if message.is_empty() {
                "Workspace registry failed validation.".to_string()
            } else {
                message
            }
        }
        SnapshotError::Unavailable => "Cannot read the SQLite workspace snapshot.".to_string(),
        SnapshotError::Conflict { expected, actual } => format!(
            "Workspace revision conflict: expected revision {expected}, found {actual}; reload before retrying."
        ),
    }
}
