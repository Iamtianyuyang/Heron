use super::*;

pub fn discover_binary() -> Option<PathBuf> {
    discover_binary_from(
        std::env::var_os(BINARY_ENV).as_deref(),
        std::env::var_os("PATH").as_deref(),
        std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .as_deref(),
        std::env::var_os("LOCALAPPDATA").as_deref(),
    )
}

pub(super) fn cache_directory(launch_env: &[(String, String)]) -> Option<OsString> {
    launch_env
        .iter()
        .find(|(key, _)| key == CACHE_ENV)
        .map(|(_, value)| OsString::from(value))
        .or_else(|| std::env::var_os(CACHE_ENV))
}

pub(super) fn discover_binary_from(
    override_path: Option<&OsStr>,
    path_var: Option<&OsStr>,
    home: Option<&OsStr>,
    local_app_data: Option<&OsStr>,
) -> Option<PathBuf> {
    if let Some(override_path) = override_path {
        let candidate = PathBuf::from(override_path);
        return candidate.is_file().then_some(candidate);
    }
    let file_name = format!("{BINARY_STEM}{}", std::env::consts::EXE_SUFFIX);
    if let Some(path_var) = path_var {
        for directory in std::env::split_paths(path_var) {
            let candidate = directory.join(&file_name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    if let Some(home) = home {
        let candidate = PathBuf::from(home)
            .join(".local")
            .join("bin")
            .join(&file_name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    if let Some(local) = local_app_data {
        for candidate in [
            PathBuf::from(local)
                .join("Programs")
                .join(BINARY_STEM)
                .join(&file_name),
            PathBuf::from(local).join(BINARY_STEM).join(&file_name),
        ] {
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

pub(super) fn repo_path(root: &Path) -> String {
    let mut text = root.to_string_lossy().replace('\\', "/");
    if let Some(rest) = text.strip_prefix("//?/UNC/") {
        text = format!("//{rest}");
    } else if let Some(rest) = text.strip_prefix("//?/") {
        text = rest.to_string();
    }
    text
}

pub(super) fn normalized_root(path: &str) -> String {
    let mut text = path.replace('\\', "/");
    if let Some(rest) = text.strip_prefix("//?/UNC/") {
        text = format!("//{rest}");
    } else if let Some(rest) = text.strip_prefix("//?/") {
        text = rest.to_string();
    }
    while text.len() > 1 && text.ends_with('/') {
        text.pop();
    }
    if cfg!(windows) {
        text = text.to_lowercase();
    }
    text
}

pub(super) fn root_key(root: &Path) -> String {
    normalized_root(&root.to_string_lossy())
}

pub(super) fn same_root_path(left: &Path, right: &Path) -> bool {
    root_key(left) == root_key(right)
}

pub(super) fn same_root_text(root: &Path, reported: &str) -> bool {
    if normalized_root(reported) == root_key(root) {
        return true;
    }
    if let Ok(canonical) = std::fs::canonicalize(reported) {
        if same_root_path(root, &canonical) {
            return true;
        }
    }
    false
}

pub(super) fn deterministic_name(root: &Path) -> String {
    let key = root_key(root);
    let hex = sha256_hex(key.as_bytes());
    format!("heron-{}", &hex[..12])
}
