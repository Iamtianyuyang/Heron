use std::fs::{self, File};
use std::hash::{Hash, Hasher};
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::IndexDiagnostic;

/// Per-file byte cap for source files, matching the command layer's plugin
/// source limit.
pub(crate) const SOURCE_FILE_LIMIT: u64 = 2 * 1024 * 1024;

#[derive(Debug, Clone, Copy)]
pub(crate) struct Limits {
    pub(crate) source_file_bytes: u64,
    pub(crate) reference_file_bytes: u64,
    pub(crate) max_discovered_files: usize,
    pub(crate) max_total_source_bytes: u64,
    pub(crate) max_references_per_symbol: usize,
    pub(crate) max_directory_depth: usize,
    pub(crate) max_ast_depth: usize,
    pub(crate) max_ast_nodes: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            source_file_bytes: SOURCE_FILE_LIMIT,
            reference_file_bytes: SOURCE_FILE_LIMIT,
            max_discovered_files: 8_192,
            max_total_source_bytes: 64 * 1024 * 1024,
            max_references_per_symbol: 32,
            max_directory_depth: 64,
            max_ast_depth: 1_024,
            max_ast_nodes: 4_000_000,
        }
    }
}

#[derive(Debug)]
pub(crate) enum BoundedReadError {
    TooLarge,
    Io(std::io::Error),
}

pub(crate) fn read_bounded(reader: impl Read, cap: u64) -> Result<Vec<u8>, BoundedReadError> {
    let mut bytes = Vec::new();
    reader
        .take(cap + 1)
        .read_to_end(&mut bytes)
        .map_err(BoundedReadError::Io)?;
    if bytes.len() as u64 > cap {
        Err(BoundedReadError::TooLarge)
    } else {
        Ok(bytes)
    }
}

pub(crate) fn read_bounded_path(path: &Path, cap: u64) -> Result<Vec<u8>, BoundedReadError> {
    let file = File::open(path).map_err(BoundedReadError::Io)?;
    read_bounded(file, cap)
}

pub(crate) fn limit_label(limit: u64) -> String {
    if limit.is_multiple_of(1024 * 1024) {
        format!("{} MiB", limit / (1024 * 1024))
    } else if limit.is_multiple_of(1024) {
        format!("{} KiB", limit / 1024)
    } else {
        format!("{limit} bytes")
    }
}

/// A plugin-relative path with `%` and invalid UTF-8 bytes percent-encoded so
/// distinct operating-system file names stay distinct in text.
pub(crate) fn relative_path(root: &Path, path: &Path) -> String {
    let relative = path.strip_prefix(root).unwrap_or(path);
    let mut parts = Vec::new();
    for component in relative.components() {
        if let Component::Normal(name) = component {
            parts.push(encode_component(name));
        }
    }
    parts.join("/")
}

/// [`relative_path`] for an error message: the plugin root itself is `.`
/// instead of an empty string, and no absolute path is ever reported.
pub(crate) fn relative_label(root: &Path, path: &Path) -> String {
    let relative = relative_path(root, path);
    if relative.is_empty() {
        ".".to_string()
    } else {
        relative
    }
}

fn encode_component(name: &std::ffi::OsStr) -> String {
    let bytes = name.as_encoded_bytes();
    let mut encoded = String::new();
    let mut rest = bytes;
    loop {
        match std::str::from_utf8(rest) {
            Ok(valid) => {
                push_valid(&mut encoded, valid);
                break;
            }
            Err(error) => {
                let (valid, after) = rest.split_at(error.valid_up_to());
                if let Ok(valid) = std::str::from_utf8(valid) {
                    push_valid(&mut encoded, valid);
                }
                let invalid = error.error_len().unwrap_or(after.len());
                for byte in &after[..invalid] {
                    encoded.push_str(&format!("%{byte:02X}"));
                }
                rest = &after[invalid..];
            }
        }
    }
    encoded
}

fn push_valid(encoded: &mut String, valid: &str) {
    for character in valid.chars() {
        if character == '%' {
            encoded.push_str("%25");
        } else {
            encoded.push(character);
        }
    }
}

/// Walk `root` without following links, enforcing depth and discovered-file
/// bounds. `excluded_dir` decides which directory names are runtime state and
/// never descended; `heron_index` and `heron_store` share the
/// `heron_domain` exclusion rule so the index and the revision hash that keys
/// it always read the same tree. Candidate files pass the extension check,
/// are canonicalized, must stay inside `root`, and must be regular files; the
/// result is sorted and deduplicated.
pub(crate) fn collect_files(
    root: &Path,
    limits: &Limits,
    excluded_dir: &dyn Fn(&std::ffi::OsStr) -> bool,
    extension_allowed: &dyn Fn(&Path) -> bool,
    diagnostics: &mut Vec<IndexDiagnostic>,
) -> Result<Vec<PathBuf>, String> {
    let mut files = Vec::new();
    let mut stack = vec![(root.to_path_buf(), 0_usize)];
    let mut discovered = 0_usize;
    while let Some((directory, depth)) = stack.pop() {
        let entries = fs::read_dir(&directory).map_err(|error| {
            format!(
                "cannot read `{}`: {error}",
                relative_label(root, &directory)
            )
        })?;
        for entry in entries {
            let entry = entry.map_err(|error| {
                format!(
                    "cannot read an entry of `{}`: {error}",
                    relative_label(root, &directory)
                )
            })?;
            let path = entry.path();
            let file_type = entry.file_type().map_err(|error| {
                format!("cannot inspect `{}`: {error}", relative_label(root, &path))
            })?;
            if file_type.is_dir() {
                if excluded_dir(&entry.file_name()) {
                    continue;
                }
                if depth + 1 > limits.max_directory_depth {
                    return Err(format!(
                        "plugin tree exceeds the {} directory depth limit at `{}`",
                        limits.max_directory_depth,
                        relative_label(root, &path)
                    ));
                }
                stack.push((path, depth + 1));
            } else {
                discovered += 1;
                if discovered > limits.max_discovered_files {
                    return Err(format!(
                        "plugin exceeds the {} discovered-file limit at `{}`",
                        limits.max_discovered_files,
                        relative_label(root, &path)
                    ));
                }
                if !extension_allowed(&path) {
                    continue;
                }
                let relative = relative_path(root, &path);
                let canonical = match path.canonicalize() {
                    Ok(canonical) => canonical,
                    Err(error) => {
                        diagnostics.push(IndexDiagnostic {
                            path: relative,
                            reason: format!("cannot resolve: {error}"),
                        });
                        continue;
                    }
                };
                if !canonical.starts_with(root) {
                    continue;
                }
                match fs::metadata(&canonical) {
                    Ok(metadata) if metadata.is_file() => {}
                    Ok(_) => {
                        diagnostics.push(IndexDiagnostic {
                            path: relative,
                            reason: "not a regular file".to_string(),
                        });
                        continue;
                    }
                    Err(error) => {
                        diagnostics.push(IndexDiagnostic {
                            path: relative,
                            reason: format!("cannot inspect: {error}"),
                        });
                        continue;
                    }
                }
                if !extension_allowed(&canonical) {
                    continue;
                }
                files.push(canonical);
            }
        }
    }
    files.sort();
    files.dedup();
    Ok(files)
}

/// A cheap description of the plugin tree the symbol index reads.
///
/// The symbol cache compares this on every call: it walks the same tree with
/// the same bounds as the index but reads no file content, so a cache hit
/// costs one directory walk instead of discovery, a Git status query, and a
/// full content hash. It covers every walked file (not only `.py` sources),
/// because theory and validation references are read from the same tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginSignature {
    /// Canonical plugin root.
    pub root: String,
    /// Number of walked files whose metadata was read successfully; a file
    /// whose metadata read failed still contributes its path to the digest.
    pub files: usize,
    /// Newest modification time in the tree, in nanoseconds since the epoch.
    pub max_modified_nanos: u128,
    /// Largest file size in the tree, in bytes.
    pub max_file_bytes: u64,
    /// Digest over each walked file's relative path, modification time, and
    /// size, so a rename or a same-count replacement also changes it.
    pub metadata_digest: u64,
}

/// Compute a [`PluginSignature`] for `root` without reading file content.
pub fn plugin_signature(root: &Path) -> Result<PluginSignature, String> {
    let root = root
        .canonicalize()
        .map_err(|error| format!("cannot resolve the plugin root: {error}"))?;
    let limits = Limits::default();
    let mut diagnostics = Vec::new();
    let files = collect_files(
        &root,
        &limits,
        &heron_domain::is_runtime_dir,
        &|_| true,
        &mut diagnostics,
    )?;
    let mut signature = PluginSignature {
        root: root.display().to_string(),
        files: 0,
        max_modified_nanos: 0,
        max_file_bytes: 0,
        metadata_digest: 0,
    };
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for file in &files {
        let Ok(metadata) = fs::metadata(file) else {
            // The path set still covers the file; only its metadata is
            // unavailable, and the walk already reported it as a candidate.
            relative_path(&root, file).hash(&mut hasher);
            continue;
        };
        let modified = metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        signature.files += 1;
        signature.max_modified_nanos = signature.max_modified_nanos.max(modified);
        signature.max_file_bytes = signature.max_file_bytes.max(metadata.len());
        relative_path(&root, file).hash(&mut hasher);
        modified.hash(&mut hasher);
        metadata.len().hash(&mut hasher);
    }
    signature.metadata_digest = hasher.finish();
    Ok(signature)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_bounded_rejects_growth_after_open() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("grow.md");
        fs::write(&path, vec![b'a'; 16]).unwrap();
        let opened = File::open(&path).unwrap();
        use std::io::Write;
        let mut append = fs::OpenOptions::new().append(true).open(&path).unwrap();
        append.write_all(&[b'b'; 16]).unwrap();
        drop(append);
        match read_bounded(opened, 16) {
            Err(BoundedReadError::TooLarge) => {}
            other => panic!("a grown file must be rejected on bytes read, got {other:?}"),
        }
    }

    #[test]
    fn read_bounded_accepts_a_file_at_the_cap() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("exact.md");
        fs::write(&path, vec![b'a'; 16]).unwrap();
        let bytes = read_bounded_path(&path, 16).unwrap();
        assert_eq!(bytes.len(), 16);
    }

    #[test]
    fn signature_is_stable_and_tracks_names_and_content() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("a.py");
        fs::write(&path, "one").unwrap();
        let first = plugin_signature(temp.path()).unwrap();
        assert_eq!(
            plugin_signature(temp.path()).unwrap(),
            first,
            "an unchanged tree must keep the same signature"
        );

        // A rename keeps the count, size, and modification time; the digest
        // over relative paths must still see it.
        fs::rename(&path, temp.path().join("b.py")).unwrap();
        let renamed = plugin_signature(temp.path()).unwrap();
        assert_ne!(renamed, first, "a rename must change the signature");

        fs::write(temp.path().join("b.py"), "much longer").unwrap();
        assert_ne!(
            plugin_signature(temp.path()).unwrap(),
            renamed,
            "a content change must change the signature"
        );
    }

    #[test]
    fn signature_ignores_runtime_directories() {
        let temp = tempfile::tempdir().unwrap();
        fs::write(temp.path().join("a.py"), "one").unwrap();
        let first = plugin_signature(temp.path()).unwrap();
        for directory in [".venv", "node_modules", "Target", "__pycache__"] {
            let path = temp.path().join(directory);
            fs::create_dir(&path).unwrap();
            fs::write(path.join("x.py"), "print('x')").unwrap();
        }
        assert_eq!(
            plugin_signature(temp.path()).unwrap(),
            first,
            "runtime directories are not part of the indexed tree"
        );
    }

    #[test]
    fn signature_covers_directories_the_symbol_index_skips() {
        // `tests/` holds no symbols, but validation references read test
        // files there, so a change under it must invalidate the index.
        let temp = tempfile::tempdir().unwrap();
        fs::write(temp.path().join("a.py"), "one").unwrap();
        let first = plugin_signature(temp.path()).unwrap();
        fs::create_dir(temp.path().join("tests")).unwrap();
        fs::write(
            temp.path().join("tests/test_a.py"),
            "def test_a():\n    pass\n",
        )
        .unwrap();
        assert_ne!(
            plugin_signature(temp.path()).unwrap(),
            first,
            "a change under tests/ must change the signature"
        );
    }
}
