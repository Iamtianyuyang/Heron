use std::path::{Component, Path};

pub fn is_safe_relative(path: &str) -> bool {
    let path = Path::new(path);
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
