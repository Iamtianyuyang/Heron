use super::*;

pub(super) fn capture_frame(path: &Path, expected: &[u8]) -> Result<(FileId, Vec<u8>), String> {
    let metadata = fs::symlink_metadata(path).map_err(|_| STALE_CHANNEL.to_string())?;
    if !metadata.is_file()
        || is_link_or_reparse(&metadata)
        || fs::canonicalize(path).ok().as_deref() != Some(path)
    {
        return Err(STALE_CHANNEL.into());
    }
    let mut file = File::open(path).map_err(|_| STALE_CHANNEL.to_string())?;
    let identity = heron_exec::file_identity(&file).ok_or_else(|| STALE_CHANNEL.to_string())?;
    let before = file.metadata().map_err(|_| STALE_CHANNEL.to_string())?;
    if !before.is_file()
        || heron_exec::file_link_count(&file) != Some(1)
        || before.len() != expected.len() as u64
    {
        return Err(STALE_CHANNEL.into());
    }
    let mut bytes = Vec::with_capacity(expected.len());
    (&mut file)
        .take(expected.len() as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| STALE_CHANNEL.to_string())?;
    let after = file.metadata().map_err(|_| STALE_CHANNEL.to_string())?;
    if bytes != expected
        || after.len() != before.len()
        || heron_exec::file_identity(&file) != Some(identity)
        || heron_exec::file_link_count(&file) != Some(1)
    {
        return Err(STALE_CHANNEL.into());
    }
    Ok((identity, bytes))
}

pub(super) fn safe_u64(value: Option<&Value>) -> Option<u64> {
    value?.as_u64().filter(|value| *value <= MAX_SAFE_INTEGER)
}

pub(super) fn is_protocol_id36(value: &str) -> bool {
    value.len() == 36
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || matches!(byte, b'a'..=b'f' | b'-'))
}

pub(super) fn valid_tool_name(value: &str) -> bool {
    let Some(rest) = value.strip_prefix("heron_") else {
        return false;
    };
    (1..=36).contains(&rest.len())
        && rest
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte == b'_')
}
