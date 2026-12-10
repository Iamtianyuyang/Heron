//! Directory names that are not project content.
//!
//! The plugin revision hash and the symbol index must walk the same source
//! tree: the hash keys the symbol cache, so a directory read by one and
//! skipped by the other makes an edit invisible to the cache key. Both
//! `heron-store` and `heron-index` use these helpers instead of keeping their
//! own lists.

use std::ffi::OsStr;

/// Runtime and build state, skipped by both the revision hash and the index.
///
/// A plugin developed in place commonly holds a local `.venv`, `node_modules`,
/// `target`, or `__pycache__`; none of it is plugin content, and walking it
/// would fail the discovered-file bound or make the hash miss files the index
/// reads.
pub const RUNTIME_DIRS: &[&str] = &[
    ".git",
    "__pycache__",
    "target",
    "node_modules",
    ".venv",
    "venv",
];

/// Directories the symbol index skips by design while the revision hash still
/// covers them.
///
/// `tests/` holds no plugin symbols, but a validation reference may read a
/// test file there, so its content stays part of the revision. The C-family
/// index does not exclude it.
pub const INDEX_ONLY_DIRS: &[&str] = &["tests"];

/// Whether `name` is a runtime or build directory skipped when hashing and
/// indexing a tree.
pub fn is_runtime_dir(name: &OsStr) -> bool {
    matches_name(name, RUNTIME_DIRS)
}

/// Whether `name` is excluded from the symbol index, either as runtime state
/// or as an index-only directory such as `tests`.
pub fn is_index_excluded_dir(name: &OsStr) -> bool {
    is_runtime_dir(name) || matches_name(name, INDEX_ONLY_DIRS)
}

fn matches_name(name: &OsStr, candidates: &[&str]) -> bool {
    // Compare case-insensitively: Windows and default macOS volumes are
    // case-insensitive, so `Tests/` and `Target/` name the same directories
    // there. Applying the same rule everywhere also keeps an index built on
    // one platform comparable with an index built on another.
    name.to_str().is_some_and(|name| {
        candidates
            .iter()
            .any(|candidate| name.eq_ignore_ascii_case(candidate))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_runtime_and_index_only_names_case_insensitively() {
        for name in [
            ".git",
            ".GIT",
            "__pycache__",
            "target",
            "Target",
            "node_modules",
            "Node_Modules",
            ".venv",
            ".VENV",
            "venv",
        ] {
            assert!(
                is_runtime_dir(OsStr::new(name)),
                "`{name}` must be runtime state"
            );
            assert!(
                is_index_excluded_dir(OsStr::new(name)),
                "`{name}` must be excluded from the index"
            );
        }

        for name in ["tests", "Tests", "TESTS"] {
            assert!(
                !is_runtime_dir(OsStr::new(name)),
                "`{name}` must stay in the revision hash"
            );
            assert!(
                is_index_excluded_dir(OsStr::new(name)),
                "`{name}` must be excluded from the symbol index"
            );
        }

        for name in ["src", "testing", "test", "lib"] {
            assert!(!is_index_excluded_dir(OsStr::new(name)), "`{name}`");
        }
    }
}
