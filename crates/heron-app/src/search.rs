use std::cmp::Ordering;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};

use heron_domain::exclusions::is_runtime_dir;
use heron_domain::paths::{decode_relative_path, encode_component, relative_path};
use heron_store::PROJECT_LOCK_FILE;

use crate::files::read_source_text;
use heron_domain::AppError;

const MAX_DEPTH: usize = 8;
const MAX_QUERY_CHARS: usize = 200;
const MAX_SEARCH_FILES: usize = 1_200;
const MAX_SEARCH_LINE: usize = 300;
const MAX_QUICK_OPEN_FILES: usize = 30_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchHit {
    pub path: String,
    pub line: u32,
    pub text: String,
    pub column: usize,
    pub matched: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathSearchEntry {
    pub path: String,
    pub name: String,
    pub size: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathSearchResult {
    pub entries: Vec<PathSearchEntry>,
    pub scanned: u32,
    pub truncated: bool,
}

pub fn search_project(
    root: &Path,
    query: &str,
    limit: Option<usize>,
) -> Result<Vec<SearchHit>, AppError> {
    search_project_with_buffers(root, query, limit, |_| None)
}

pub fn search_project_with_buffers(
    root: &Path,
    query: &str,
    limit: Option<usize>,
    buffer: impl FnMut(&str) -> Option<String>,
) -> Result<Vec<SearchHit>, AppError> {
    search_project_with_budget(root, query, limit, MAX_SEARCH_FILES, buffer)
}

fn original_match(line: &str, lowercase_start: usize, lowercase_len: usize) -> (usize, String) {
    if line.is_ascii() {
        let original = &line[lowercase_start..lowercase_start + lowercase_len];
        return (lowercase_start, original.into());
    }
    let mut lowercase_end = 0;
    let mut column = 0;
    let mut matched = String::new();
    for character in line.chars() {
        lowercase_end += character.to_lowercase().map(char::len_utf8).sum::<usize>();
        if lowercase_end <= lowercase_start {
            column += 1;
            continue;
        }
        matched.push(character);
        if lowercase_end >= lowercase_start + lowercase_len {
            break;
        }
    }
    (column, matched)
}

fn search_project_with_budget(
    root: &Path,
    query: &str,
    limit: Option<usize>,
    file_budget: usize,
    mut buffer: impl FnMut(&str) -> Option<String>,
) -> Result<Vec<SearchHit>, AppError> {
    let needle = query.trim().to_lowercase();
    let query_chars = needle.chars().count();
    if query_chars < 2 {
        return Err(AppError::Validation("搜索词至少需要 2 个字符".to_string()));
    }
    if query_chars > MAX_QUERY_CHARS {
        return Err(AppError::Validation("搜索词过长".to_string()));
    }
    let limit = limit.unwrap_or(60).clamp(1, 200);
    let root = match fs::canonicalize(root) {
        Ok(root) if root.is_dir() => root,
        _ => return Ok(Vec::new()),
    };
    let mut hits = Vec::new();
    let mut scanned = 0usize;
    let mut stack = vec![(root.clone(), 0usize)];
    'walk: while let Some((directory, depth)) = stack.pop() {
        if hits.len() >= limit || scanned >= file_budget {
            break;
        }
        let Ok(entries) = fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries {
            if hits.len() >= limit || scanned >= file_budget {
                break 'walk;
            }
            let Ok(entry) = entry else {
                continue;
            };
            let name = encode_component(&entry.file_name());
            if is_internal_hidden(&name) {
                continue;
            }
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_symlink() {
                continue;
            }
            let path = entry.path();
            if kind.is_dir() {
                if depth >= MAX_DEPTH || is_runtime_dir(OsStr::new(&name)) {
                    continue;
                }
                if let Ok(canonical) = fs::canonicalize(path) {
                    if canonical.starts_with(&root) {
                        stack.push((canonical, depth + 1));
                    }
                }
                continue;
            }
            if !kind.is_file() {
                continue;
            }
            let canonical = match fs::canonicalize(&path) {
                Ok(canonical) if canonical.starts_with(&root) => canonical,
                _ => continue,
            };
            let encoded_path = relative_path(&root, &canonical);
            if encoded_path.eq_ignore_ascii_case(heron_domain::LINKS_PATH) {
                continue;
            }
            scanned += 1;
            let Some(text) =
                buffer(&encoded_path).or_else(|| read_source_text(&root, &encoded_path).ok())
            else {
                continue;
            };
            for (index, line) in text.lines().enumerate() {
                let Some(start) = line.to_lowercase().find(&needle) else {
                    continue;
                };
                let (column, matched) = original_match(line, start, needle.len());
                hits.push(SearchHit {
                    path: encoded_path.clone(),
                    line: (index + 1) as u32,
                    text: line.trim().chars().take(MAX_SEARCH_LINE).collect(),
                    column,
                    matched,
                });
                if hits.len() >= limit {
                    break;
                }
            }
        }
    }
    Ok(hits)
}

pub fn search_project_paths(
    root: &Path,
    query: &str,
    directory: Option<&str>,
    limit: Option<usize>,
) -> Result<PathSearchResult, AppError> {
    search_project_paths_with_budget(root, query, directory, limit, MAX_QUICK_OPEN_FILES)
}

fn search_project_paths_with_budget(
    root: &Path,
    query: &str,
    directory: Option<&str>,
    limit: Option<usize>,
    file_budget: usize,
) -> Result<PathSearchResult, AppError> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return Ok(PathSearchResult {
            entries: Vec::new(),
            scanned: 0,
            truncated: false,
        });
    }
    if needle.chars().count() > MAX_QUERY_CHARS {
        return Err(AppError::Validation("搜索词过长".to_string()));
    }
    let limit = limit.unwrap_or(30).clamp(1, 200);
    let root =
        fs::canonicalize(root).map_err(|_| AppError::Validation("项目目录不可用".to_string()))?;
    if !root.is_dir() {
        return Err(AppError::Validation("项目目录不可用".to_string()));
    }
    let scope = resolve_scope(&root, directory)?;
    let mut candidates = Vec::new();
    let mut stack = vec![scope];
    let mut scanned = 0usize;
    let mut truncated = false;
    'walk: while let Some(directory) = stack.pop() {
        let Ok(entries) = fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries {
            if scanned >= file_budget {
                truncated = true;
                break 'walk;
            }
            let Ok(entry) = entry else {
                continue;
            };
            let name = encode_component(&entry.file_name());
            if is_internal_hidden(&name) {
                continue;
            }
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_symlink() {
                continue;
            }
            let path = entry.path();
            if kind.is_dir() {
                if is_runtime_dir(OsStr::new(&name)) {
                    continue;
                }
                if let Ok(canonical) = fs::canonicalize(path) {
                    if canonical.starts_with(&root) {
                        stack.push(canonical);
                    }
                }
                continue;
            }
            if !kind.is_file() {
                continue;
            }
            let canonical = match fs::canonicalize(&path) {
                Ok(canonical) if canonical.starts_with(&root) => canonical,
                _ => continue,
            };
            let encoded_path = relative_path(&root, &canonical);
            if encoded_path.eq_ignore_ascii_case(heron_domain::LINKS_PATH) {
                continue;
            }
            scanned += 1;
            let Some(score) = quick_open_score(&needle, &name, &encoded_path) else {
                continue;
            };
            let size = fs::symlink_metadata(&canonical).ok().map(|meta| meta.len());
            candidates.push((score, name, encoded_path, size));
        }
    }
    candidates.sort_by(|left, right| {
        left.0
            .cmp(&right.0)
            .then_with(|| left.2.len().cmp(&right.2.len()))
            .then_with(|| compare_names(&left.1, &right.1))
            .then_with(|| left.2.cmp(&right.2))
    });
    let entries = candidates
        .into_iter()
        .take(limit)
        .map(|(_, name, path, size)| PathSearchEntry { path, name, size })
        .collect();
    Ok(PathSearchResult {
        entries,
        scanned: scanned.min(u32::MAX as usize) as u32,
        truncated,
    })
}

fn resolve_scope(root: &Path, directory: Option<&str>) -> Result<PathBuf, AppError> {
    let Some(relative) = directory.filter(|value| !value.is_empty()) else {
        return Ok(root.to_path_buf());
    };
    let decoded = decode_relative_path(relative)
        .ok_or_else(|| AppError::Validation("目录路径必须是项目内的相对路径".to_string()))?;
    let scope = fs::canonicalize(root.join(decoded))
        .map_err(|_| AppError::Validation(format!("目录不存在: {relative}")))?;
    if !scope.starts_with(root) || !scope.is_dir() {
        return Err(AppError::Validation("目录路径越出了项目目录".to_string()));
    }
    Ok(scope)
}

pub(crate) fn is_internal_hidden(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower == ".heron"
        || lower == ".heron-ref"
        || lower == PROJECT_LOCK_FILE
        || lower.starts_with(".heron-apply-")
}

fn quick_open_score(query: &str, name: &str, path: &str) -> Option<u32> {
    let name = name.to_lowercase();
    let path = path.to_lowercase();
    if name == query {
        return Some(0);
    }
    if name.starts_with(query) {
        return Some(4 + name.len() as u32);
    }
    if let Some(index) = name.find(query) {
        return Some(20 + index as u32);
    }
    if path.contains(query) {
        return Some(70 + path.find(query).unwrap_or(0) as u32);
    }
    let chars = name.chars().collect::<Vec<_>>();
    let mut cursor = 0usize;
    let mut gaps = 0u32;
    let mut last = None;
    for wanted in query.chars() {
        let offset = chars[cursor..]
            .iter()
            .position(|actual| *actual == wanted)?;
        let index = cursor + offset;
        if last
            .replace(index)
            .is_some_and(|previous| index > previous + 1)
        {
            gaps += 1;
        }
        cursor = index + 1;
    }
    Some(120 + gaps * 8 + name.len() as u32)
}

pub(crate) fn compare_names(left: &str, right: &str) -> Ordering {
    left.chars()
        .flat_map(char::to_lowercase)
        .cmp(right.chars().flat_map(char::to_lowercase))
        .then_with(|| left.cmp(right))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::tempdir;

    use super::{
        search_project, search_project_paths_with_budget, search_project_with_budget,
        search_project_with_buffers,
    };

    #[test]
    fn search_disk_bom_is_not_a_buffer_character() {
        let temp = tempdir().unwrap();
        let root = temp.path();
        for (name, prefix) in [("single", "\u{feff}"), ("double", "\u{feff}\u{feff}")] {
            let text = format!("{prefix}Kernel_BOM\r\n");
            for (encoding, bytes) in [
                ("utf8", text.as_bytes().to_vec()),
                (
                    "le",
                    text.encode_utf16().flat_map(u16::to_le_bytes).collect(),
                ),
                (
                    "be",
                    text.encode_utf16().flat_map(u16::to_be_bytes).collect(),
                ),
            ] {
                fs::write(root.join(format!("{name}-{encoding}.cu")), bytes).unwrap();
            }
        }
        fs::write(root.join("plain.c"), "中\u{feff}Kernel_BOM\n").unwrap();
        fs::write(root.join("gbk.c"), b"\xd6\xd0Kernel_BOM\r\n").unwrap();
        fs::write(root.join("unsaved.cu"), "Kernel_BOM on disk").unwrap();
        let mut hits = search_project_with_buffers(root, "kernel_bom", None, |path| {
            (path == "unsaved.cu").then(|| "\u{feff}Kernel_BOM in memory\r\n".into())
        })
        .unwrap();
        hits.sort_by(|left, right| left.path.cmp(&right.path));
        let positions = hits
            .iter()
            .map(|hit| {
                assert_eq!(hit.line, 1);
                assert_eq!(hit.matched, "Kernel_BOM");
                (hit.path.as_str(), hit.column, hit.text.as_str())
            })
            .collect::<Vec<_>>();
        assert_eq!(
            positions,
            [
                ("double-be.cu", 1, "\u{feff}Kernel_BOM"),
                ("double-le.cu", 1, "\u{feff}Kernel_BOM"),
                ("double-utf8.cu", 1, "\u{feff}Kernel_BOM"),
                ("gbk.c", 1, "中Kernel_BOM"),
                ("plain.c", 2, "中\u{feff}Kernel_BOM"),
                ("single-be.cu", 0, "Kernel_BOM"),
                ("single-le.cu", 0, "Kernel_BOM"),
                ("single-utf8.cu", 0, "Kernel_BOM"),
                ("unsaved.cu", 1, "\u{feff}Kernel_BOM in memory"),
            ]
        );
    }

    #[test]
    fn search_hit_tracks_original_unicode_columns_beyond_the_preview() {
        let temp = tempdir().unwrap();
        let prefix = format!("  İ标🙂{}", "n".repeat(302));
        fs::write(
            temp.path().join("train.py"),
            format!("# first\r\n{prefix}LoSSİ=1\r\n"),
        )
        .unwrap();
        let hits = search_project(temp.path(), "lossi", None).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].line, 2);
        assert_eq!(hits[0].text.chars().count(), 300);
        assert_eq!(hits[0].column, prefix.chars().count());
        assert_eq!(hits[0].matched, "LoSSİ");
    }

    #[test]
    fn search_buffers_replace_disk_before_limits_without_bypassing_exclusions() {
        let temp = tempdir().unwrap();
        let root = temp.path();
        fs::create_dir(root.join(".heron")).unwrap();
        fs::write(root.join(".heron/hidden.py"), "probe").unwrap();
        fs::write(root.join("train.py"), "old_probe\n".repeat(24)).unwrap();
        fs::write(root.join("other.py"), "other_probe\n").unwrap();
        let mut seen = Vec::new();
        let hits = search_project_with_buffers(root, "PROBE", Some(24), |path| {
            seen.push(path.to_owned());
            (path == "train.py").then(|| "# 未保存\r\n  新_probe  \r\n".into())
        })
        .unwrap();
        seen.sort();
        assert_eq!(seen, ["other.py", "train.py"]);
        assert_eq!(hits.len(), 2);
        assert!(hits
            .iter()
            .any(|hit| hit.path == "train.py" && hit.line == 2 && hit.text == "新_probe"));
        assert!(hits
            .iter()
            .any(|hit| hit.path == "other.py" && hit.line == 1));
        assert_eq!(
            search_project(root, "old_probe", Some(24)).unwrap().len(),
            24
        );
        let empty =
            search_project_with_buffers(root, "old_probe", None, |_| Some(String::new())).unwrap();
        assert!(empty.is_empty());
        let limited =
            search_project_with_buffers(root, "probe", Some(24), |_| Some("probe\n".repeat(25)))
                .unwrap();
        assert_eq!(limited.len(), 24);
    }

    #[test]
    fn scan_budgets_report_truncation_and_stop_content_search() {
        let temp = tempdir().unwrap();
        for index in 0..4 {
            fs::write(temp.path().join(format!("attn-{index}.txt")), "attention\n").unwrap();
        }
        let paths =
            search_project_paths_with_budget(temp.path(), "attn", None, Some(20), 2).unwrap();
        assert!(paths.truncated);
        assert_eq!(paths.scanned, 2);
        assert!(paths.entries.len() <= 2);
        let hits =
            search_project_with_budget(temp.path(), "attention", Some(20), 2, |_| None).unwrap();
        assert_eq!(hits.len(), 2);
    }
}
