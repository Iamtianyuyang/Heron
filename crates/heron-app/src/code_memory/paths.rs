use super::protocol::*;
use super::*;

pub(super) fn project_code_roots(root: &Path) -> Vec<String> {
    let fallback = vec!["code".to_string()];
    let Ok(file) = std::fs::File::open(root.join("project.yaml")) else {
        return fallback;
    };
    let mut bytes = Vec::new();
    if file.take(64 * 1024 + 1).read_to_end(&mut bytes).is_err() || bytes.len() > 64 * 1024 {
        return fallback;
    }
    let Ok(text) = String::from_utf8(bytes) else {
        return fallback;
    };
    let Ok(manifest) = heron_domain::parse_project_manifest(&text) else {
        return fallback;
    };
    if manifest.code_roots.is_empty() {
        return fallback;
    }
    manifest
        .code_roots
        .into_iter()
        .map(|entry| {
            entry
                .trim()
                .replace('\\', "/")
                .trim_matches('/')
                .to_string()
        })
        .filter(|entry| !entry.is_empty())
        .collect()
}

pub(super) fn path_in_roots(file: &str, roots: &[String]) -> bool {
    let normalized = file.replace('\\', "/");
    let normalized = normalized.trim_start_matches("./");
    let file_key = if cfg!(windows) {
        normalized.to_ascii_lowercase()
    } else {
        normalized.to_string()
    };
    for root in roots {
        let root = root.trim_matches('/');
        if root.is_empty() {
            continue;
        }
        let root_key = if cfg!(windows) {
            root.to_ascii_lowercase()
        } else {
            root.to_string()
        };
        if file_key == root_key || file_key.starts_with(&format!("{root_key}/")) {
            return true;
        }
    }
    false
}

pub(super) fn is_test_path(file: &str) -> bool {
    let lower = file.replace('\\', "/").to_ascii_lowercase();
    if lower
        .split('/')
        .any(|segment| matches!(segment, "test" | "tests" | "__tests__"))
    {
        return true;
    }
    let name = lower.rsplit('/').next().unwrap_or("");
    (name.starts_with("test_") && name.ends_with(".py"))
        || name.ends_with("_test.py")
        || name.contains(".test.")
        || name.contains(".spec.")
}

pub(super) fn encode_cbm_relative_path(path: &str) -> Option<String> {
    let path = path.strip_prefix("./").unwrap_or(path);
    if path.is_empty() || path.ends_with('/') || path.contains('\0') {
        return None;
    }
    let mut parts = Vec::new();
    for segment in path.split('/') {
        if segment.is_empty() || segment == "." || segment == ".." || segment.contains('\\') {
            return None;
        }
        parts.push(encode_component(OsStr::new(segment)));
    }
    Some(parts.join("/"))
}

pub(super) fn relative_forward_path(path: &Path) -> Result<String, String> {
    let mut parts = Vec::new();
    for component in path.components() {
        match component {
            Component::Normal(name) => parts.push(
                name.to_str()
                    .ok_or_else(|| "文件名不是有效 UTF-8".to_string())?
                    .to_string(),
            ),
            Component::CurDir => {}
            _ => return Err("源码路径无效".to_string()),
        }
    }
    if parts.is_empty() {
        return Err("源码路径无效".to_string());
    }
    Ok(parts.join("/"))
}

pub(super) fn index_failure(payload: &Value) -> String {
    let detail = payload
        .get("error")
        .and_then(Value::as_str)
        .or_else(|| payload.get("message").and_then(Value::as_str))
        .unwrap_or("索引任务未成功");
    format!(
        "codebase-memory-mcp 建立索引失败: {}",
        clip_text(detail, 300)
    )
}
