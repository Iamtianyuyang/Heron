use std::path::{Component, Path};

pub fn is_safe_relative(path: &str) -> bool {
    is_safe_relative_path(Path::new(path))
}

/// [`is_safe_relative`] for a path that may not be valid UTF-8, such as a
/// percent-decoded plugin source path.
pub fn is_safe_relative_path(path: &Path) -> bool {
    !path.as_os_str().is_empty()
        && !path.is_absolute()
        && path
            .components()
            .all(|component| matches!(component, Component::Normal(_) | Component::CurDir))
}

#[cfg(test)]
mod tests {
    use super::is_safe_relative;

    #[test]
    fn accepts_relative_paths() {
        assert!(is_safe_relative("src/runner.py"));
        assert!(is_safe_relative("./theory.md"));
    }

    #[test]
    fn rejects_escaping_paths() {
        assert!(!is_safe_relative("../theory.md"));
        assert!(!is_safe_relative("src/../../x.py"));
        assert!(!is_safe_relative("/etc/passwd"));
        assert!(!is_safe_relative(""));
    }
}
