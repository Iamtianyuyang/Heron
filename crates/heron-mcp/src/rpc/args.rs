use super::*;

pub(super) fn identifier<'a>(arguments: &'a Map<String, Value>, key: &str) -> RpcResult<&'a str> {
    let value = arguments
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| (-32602, format!("Missing string {key}")))?;
    if value.is_empty()
        || value.len() > 128
        || !value.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '_' | '-' | '.')
        })
    {
        return Err((-32602, "Invalid registry id".into()));
    }
    Ok(value)
}

pub(super) fn required_lookup_id<'a>(
    arguments: &'a Map<String, Value>,
    key: &str,
) -> RpcResult<&'a str> {
    arguments
        .get(key)
        .and_then(Value::as_str)
        .filter(|value| {
            !value.is_empty()
                && utf16_len(value) <= 256
                && !value.chars().any(|character| character.is_control())
        })
        .ok_or_else(|| (-32602, format!("{key} is invalid")))
}

pub(super) fn optional_lookup_id<'a>(
    arguments: &'a Map<String, Value>,
    key: &str,
) -> RpcResult<Option<&'a str>> {
    match arguments.get(key) {
        None => Ok(None),
        Some(_) => required_lookup_id(arguments, key).map(Some),
    }
}

pub(super) fn required_str<'a>(
    arguments: &'a Map<String, Value>,
    key: &str,
    minimum: usize,
    maximum: usize,
) -> RpcResult<&'a str> {
    arguments
        .get(key)
        .and_then(Value::as_str)
        .filter(|value| {
            utf16_len(value) >= minimum
                && utf16_len(value) <= maximum
                && !value.chars().any(char::is_control)
        })
        .ok_or_else(|| (-32602, format!("{key} is missing or invalid")))
}

pub(super) fn required_trimmed<'a>(
    arguments: &'a Map<String, Value>,
    key: &str,
    maximum: usize,
) -> RpcResult<&'a str> {
    arguments
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty() && value.len() <= maximum)
        .ok_or_else(|| (-32602, format!("{key} is missing or too long")))
}

pub(super) fn required_session_text(
    arguments: &Map<String, Value>,
    key: &str,
    maximum: usize,
    trimmed: bool,
) -> RpcResult<String> {
    arguments
        .get(key)
        .and_then(Value::as_str)
        .map(|value| if trimmed { value.trim() } else { value })
        .filter(|value| {
            !value.is_empty() && utf16_len(value) <= maximum && !value.chars().any(char::is_control)
        })
        .map(str::to_string)
        .ok_or_else(|| (-32602, format!("{key} is missing or invalid")))
}

pub(super) fn required_uuid(arguments: &Map<String, Value>, key: &str) -> RpcResult<String> {
    arguments
        .get(key)
        .and_then(Value::as_str)
        .filter(|value| is_uuid_format(value))
        .map(str::to_string)
        .ok_or_else(|| (-32602, format!("{key} must be a UUID")))
}

pub(super) fn optional_query(arguments: &Map<String, Value>) -> RpcResult<String> {
    match arguments.get("query") {
        None => Ok(String::new()),
        Some(value) => value
            .as_str()
            .filter(|query| utf16_len(query) <= 256)
            .map(str::to_string)
            .ok_or_else(|| (-32602, "query must be a string up to 256 characters".into())),
    }
}

pub(super) fn optional_u64(
    arguments: &Map<String, Value>,
    key: &str,
    default: u64,
) -> RpcResult<u64> {
    match arguments.get(key) {
        None => Ok(default),
        Some(value) => value
            .as_u64()
            .ok_or_else(|| (-32602, format!("{key} must be a non-negative integer"))),
    }
}

pub(super) fn optional_offset(arguments: &Map<String, Value>) -> RpcResult<usize> {
    let value = optional_u64(arguments, "offset", 0)?;
    if value > 10_000_000 {
        return Err((-32602, "offset is too large".into()));
    }
    Ok(value as usize)
}

pub(super) fn parse_exclude_roots(arguments: &Map<String, Value>) -> RpcResult<Vec<String>> {
    let Some(value) = arguments.get("excludeRoots") else {
        return Ok(Vec::new());
    };
    let roots = value
        .as_array()
        .filter(|roots| roots.len() <= 512)
        .ok_or_else(|| {
            (
                -32602,
                "excludeRoots must be an array of up to 512 entries".into(),
            )
        })?;
    let mut output = Vec::with_capacity(roots.len());
    for root in roots {
        let Some(root) = root.as_str() else {
            return Err((-32602, "excludeRoots entries must be strings".into()));
        };
        if !valid_exclude_root(root) {
            return Err((-32602, "Invalid excludeRoots entry".into()));
        }
        output.push(root.to_string());
    }
    Ok(output)
}

pub(super) fn valid_exclude_root(root: &str) -> bool {
    if root.len() > 1024 {
        return false;
    }
    let Some(rest) = root.strip_prefix("code/") else {
        return false;
    };
    let mut chars = rest.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if first == '.' || matches!(first, '/' | '\\' | ':') || first <= '\u{1f}' {
        return false;
    }
    !chars.any(|character| matches!(character, '/' | '\\' | ':') || character <= '\u{1f}')
}

pub(super) fn string_array(
    object: &Map<String, Value>,
    key: &str,
    required: bool,
) -> RpcResult<Vec<String>> {
    let Some(value) = object.get(key) else {
        if required {
            return Err((-32602, format!("{key} is required")));
        }
        return Ok(Vec::new());
    };
    let array = value
        .as_array()
        .ok_or_else(|| (-32602, format!("{key} must be an array")))?;
    if (required && array.is_empty()) || array.len() > 12 {
        return Err((-32602, format!("{key} has an invalid length")));
    }
    let mut values = Vec::with_capacity(array.len());
    for item in array {
        let value = item
            .as_str()
            .filter(|value| !value.is_empty() && value.len() <= 256)
            .ok_or_else(|| (-32602, format!("{key} contains an invalid value")))?;
        values.push(value.to_string());
    }
    Ok(values)
}

pub(super) fn expect_keys(object: &Map<String, Value>, allowed: &[&str]) -> RpcResult<()> {
    if let Some(key) = object.keys().find(|key| !allowed.contains(&key.as_str())) {
        return Err((-32602, format!("Unknown argument `{key}`")));
    }
    Ok(())
}
