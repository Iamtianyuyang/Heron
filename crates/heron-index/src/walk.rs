use std::fs::{self, File};
use std::io::Read;
use std::path::{Component, Path, PathBuf};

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
/// bounds. Candidate files pass the extension check, are canonicalized, must
/// stay inside `root`, and must be regular files; the result is sorted and
/// deduplicated.
pub(crate) fn collect_files(
    root: &Path,
    limits: &Limits,
    excluded_dirs: &[&str],
    extension_allowed: &dyn Fn(&Path) -> bool,
    diagnostics: &mut Vec<IndexDiagnostic>,
) -> Result<Vec<PathBuf>, String> {
    let mut files = Vec::new();
    let mut stack = vec![(root.to_path_buf(), 0_usize)];
    let mut discovered = 0_usize;
    while let Some((directory, depth)) = stack.pop() {
        let entries = fs::read_dir(&directory)
            .map_err(|error| format!("cannot read `{}`: {error}", directory.display()))?;
        for entry in entries {
            let entry = entry.map_err(|error| {
                format!("cannot read an entry of `{}`: {error}", directory.display())
            })?;
            let path = entry.path();
            let file_type = entry
                .file_type()
                .map_err(|error| format!("cannot inspect `{}`: {error}", path.display()))?;
            if file_type.is_dir() {
                let name = entry.file_name().to_string_lossy().to_string();
                if excluded_dirs.contains(&name.as_str()) {
                    continue;
                }
                if depth + 1 > limits.max_directory_depth {
                    return Err(format!(
                        "plugin `{}` exceeds the {} directory depth limit",
                        root.display(),
                        limits.max_directory_depth
                    ));
                }
                stack.push((path, depth + 1));
            } else {
                discovered += 1;
                if discovered > limits.max_discovered_files {
                    return Err(format!(
                        "plugin `{}` exceeds the {} discovered-file limit",
                        root.display(),
                        limits.max_discovered_files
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
}
