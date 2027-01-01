use super::paths::*;
use super::*;

pub fn validate_candidate(value: &Value) -> Result<Value, ProjectError> {
    let candidate = value
        .as_object()
        .ok_or_else(|| ProjectError::Invalid("Candidate must be an object.".into()))?;
    if candidate.keys().any(|key| {
        !matches!(
            key.as_str(),
            "file" | "start" | "excerpt" | "evidence" | "mapping" | "uncertainty" | "suggestion"
        )
    }) {
        return Err(ProjectError::Invalid(
            "Candidate contains an unsupported field.".into(),
        ));
    }
    let file = candidate
        .get("file")
        .and_then(Value::as_str)
        .ok_or_else(|| ProjectError::Invalid("Candidate file is required.".into()))?;
    if !is_review_source(file) {
        return Err(ProjectError::Invalid(
            "Use a source supported by the desktop under code/ and a short complete excerpt."
                .into(),
        ));
    }
    let start = candidate
        .get("start")
        .and_then(Value::as_u64)
        .filter(|start| *start > 0)
        .ok_or_else(|| ProjectError::Invalid("Candidate start line must be positive.".into()))?;
    let excerpt = candidate
        .get("excerpt")
        .and_then(Value::as_str)
        .filter(|text| !text.trim().is_empty() && text.len() <= MAX_CANDIDATE_EXCERPT)
        .ok_or_else(|| ProjectError::Invalid("Use a short complete candidate excerpt.".into()))?;
    let evidence = candidate
        .get("evidence")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty() && text.len() <= MAX_CANDIDATE_TEXT)
        .ok_or_else(|| ProjectError::Invalid("Candidate evidence is required.".into()))?;
    let mapping = optional_string(candidate, "mapping", 512)?;
    let uncertainty = optional_string(candidate, "uncertainty", 512)?;
    let suggestion = match candidate.get("suggestion") {
        Some(value) => Some(
            value
                .as_str()
                .filter(|text| text.len() <= MAX_CANDIDATE_TEXT)
                .ok_or_else(|| ProjectError::Invalid("Candidate suggestion is too long.".into()))?,
        ),
        None => None,
    };
    let mut output = Map::new();
    output.insert("file".into(), json!(file));
    output.insert("start".into(), json!(start));
    output.insert("excerpt".into(), json!(excerpt));
    output.insert("evidence".into(), json!(evidence));
    output.insert("mapping".into(), json!(mapping));
    output.insert("uncertainty".into(), json!(uncertainty));
    if let Some(suggestion) = suggestion {
        output.insert("suggestion".into(), json!(suggestion));
    }
    Ok(Value::Object(output))
}

pub(super) fn optional_string(
    object: &Map<String, Value>,
    key: &str,
    max_bytes: usize,
) -> Result<String, ProjectError> {
    match object.get(key) {
        None => Ok(String::new()),
        Some(value) => value
            .as_str()
            .filter(|text| text.len() <= max_bytes)
            .map(str::to_string)
            .ok_or_else(|| ProjectError::Invalid(format!("Candidate {key} is invalid."))),
    }
}

pub(super) fn utf8_text(bytes: &[u8], strip_bom: bool) -> Result<String, std::str::Utf8Error> {
    let text = std::str::from_utf8(bytes)?;
    if strip_bom {
        Ok(text.strip_prefix('\u{feff}').unwrap_or(text).to_string())
    } else {
        Ok(text.to_string())
    }
}

pub fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

pub(super) fn normalize_newlines(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

pub(super) fn normalized_lines(text: &str) -> Vec<String> {
    normalize_newlines(text)
        .split('\n')
        .map(str::to_string)
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ResolveStatus {
    Exact,
    Moved,
    Stale,
}
