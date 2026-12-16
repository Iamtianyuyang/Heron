use std::cmp::Ordering;
use std::collections::BinaryHeap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};

use base64::Engine;
use heron_domain::paths::{decode_relative_path, encode_component, relative_path};
use heron_domain::project::{parse_project_manifest, PROJECT_DIRS};
use heron_store::project_git_state;

use crate::state::{display_path, AppState};
use crate::text_file::{decode as decode_text, encode as encode_text, TextFormat};

const MAX_ENTRIES: usize = 4000;
const MAX_DEPTH: usize = 8;
const MAX_DIRECTORY_ENTRIES: usize = 20_000;
const MAX_DIRECTORY_LIMIT: u32 = 1_000;
const MAX_QUICK_OPEN_FILES: usize = 30_000;
const MAX_FILE_BYTES: u64 = crate::text_file::MAX_TEXT_FILE_BYTES;
const MAX_PDF_BYTES: u64 = 64 * 1024 * 1024;
const MAX_IMAGE_BYTES: u64 = 20 * 1024 * 1024;
const MAX_MANIFEST_BYTES: u64 = 64 * 1024;
const SKIP_DIRS: &[&str] = &[
    ".git",
    ".heron",
    ".heron-ref",
    "node_modules",
    "__pycache__",
    ".venv",
    ".uv",
    "target",
    "dist",
];

fn size_limit_text() -> String {
    format!("{} MiB", MAX_FILE_BYTES / (1024 * 1024))
}

/// App-managed state and temporary files stay hidden from the editor. Other
/// dot-prefixed project files (`.gitignore`, `.github/…`, `.env`, …) behave
/// like ordinary project files.
fn is_internal_hidden(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower == ".heron"
        || lower == ".heron-ref"
        || lower == ".heron.lock"
        || lower.starts_with(".heron-apply-")
}

fn is_skipped_dir(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    SKIP_DIRS.iter().any(|dir| *dir == lower)
}

fn is_protected_component(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower == "project.yaml"
        || lower == ".git"
        || lower == ".heron"
        || lower == ".heron-ref"
        || lower == ".heron.lock"
        || lower.starts_with(".heron-")
        || platform_name_conflicts(name)
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct ProjectView {
    pub name: String,
    pub description: Option<String>,
    pub root: String,
    pub branch: Option<String>,
    pub revision: Option<String>,
    pub dirty: bool,
    pub missing_dirs: Vec<String>,
    pub code_roots: Vec<String>,
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct ProjectEntry {
    pub path: String,
    pub kind: String,
    pub size: Option<f64>,
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct ProjectTree {
    pub entries: Vec<ProjectEntry>,
    pub truncated: bool,
}

/// One directory page for the lazy source explorer. Paths are project-relative
/// in the same encoded form as [`ProjectTree`], so they can be passed straight
/// back to this command or to `read_project_file`.
#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct ProjectDirectory {
    pub path: String,
    pub entries: Vec<ProjectEntry>,
    pub offset: u32,
    pub total: u32,
    pub has_more: bool,
    pub truncated: bool,
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct ProjectPathSearch {
    pub entries: Vec<ProjectEntry>,
    pub scanned: u32,
    pub truncated: bool,
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct ProjectFile {
    pub path: String,
    pub content: String,
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct ProjectBinaryFile {
    pub path: String,
    pub base64: String,
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct SearchHit {
    pub path: String,
    pub line: u32,
    pub text: String,
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct RecentProjectView {
    pub root: String,
    pub name: String,
    pub available: bool,
}

pub fn open_at(state: &AppState, root: &Path) -> Result<ProjectView, String> {
    let canonical = root
        .canonicalize()
        .map_err(|_| format!("项目目录不可用: {}", root.display()))?;
    if !canonical.is_dir() {
        return Err("请选择一个项目文件夹".to_string());
    }
    let view = view_for(&canonical)?;
    state.open_project(canonical, &view.name)?;
    Ok(view)
}

/// Open a root that the IPC caller supplied only when the app already knows it
/// from the recent-project list.
///
/// `open_project_at` takes an absolute path from the WebView, so without this
/// check any directory containing a `project.yaml` could be opened and then
/// read through the project commands. The dialog-based commands (`open_project`,
/// `import_project`, `create_project`) remain the way to open a new root.
/// Both sides are canonicalized, so a case or separator variant of a recent
/// root is accepted on platforms whose path handling normalizes it.
pub fn open_recent_at(state: &AppState, root: &Path) -> Result<ProjectView, String> {
    let canonical = root
        .canonicalize()
        .map_err(|_| format!("项目目录不可用: {}", root.display()))?;
    let known = state.recent_projects().into_iter().any(|entry| {
        Path::new(&entry.root)
            .canonicalize()
            .is_ok_and(|known| known == canonical)
    });
    if !known {
        return Err("只能打开最近项目列表中的项目".to_string());
    }
    open_at(state, &canonical)
}

/// The webview can request a managed project by paper identity, never by
/// supplying a directory. Do not switch an existing working project.
pub fn create_paper_project(
    state: &AppState,
    title: &str,
    digest: &str,
) -> Result<ProjectView, String> {
    if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("论文标识无效。".into());
    }
    if state.project_root().is_some() {
        return Err("当前已有项目，请选择将论文添加到当前项目。".into());
    }
    let data = state
        .data_dir
        .canonicalize()
        .map_err(|_| "无法访问本机数据目录。")?;
    let parent = data.join("paper-projects");
    match fs::create_dir(&parent) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(format!("无法创建本机项目目录，{e}")),
    }
    let metadata = fs::symlink_metadata(&parent).map_err(|_| "无法验证本机项目目录。")?;
    if !metadata.is_dir() || parent.canonicalize().ok().as_ref() != Some(&parent) {
        return Err("本机项目目录不可用，请手动选择位置。".into());
    }
    let title = title
        .split(|c: char| c.is_whitespace() || c.is_control() || r#"/\<>:"|?*"#.contains(c))
        .filter(|word| !word.trim_matches('.').is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let stem = title
        .trim_start_matches('.')
        .chars()
        .take(48)
        .collect::<String>();
    let short = if stem.trim().is_empty() {
        "论文"
    } else {
        stem.trim()
    };
    create_under(
        state,
        &parent,
        &format!("{short} - {}", digest[..16].to_ascii_lowercase()),
        short,
    )
}

pub fn create_at(state: &AppState, parent: &Path, name: &str) -> Result<ProjectView, String> {
    create_under(state, parent, name.trim(), name.trim())
}

// Folder identity disambiguates editions. Keep the readable paper title in
// the project switcher and manifest, without the on-disk digest suffix.
fn create_under(
    state: &AppState,
    parent: &Path,
    name: &str,
    title: &str,
) -> Result<ProjectView, String> {
    if name.is_empty() {
        return Err("项目名称不能为空".to_string());
    }
    if name.chars().count() > 80 {
        return Err("项目名称不能超过 80 个字符".to_string());
    }
    if name == "."
        || name == ".."
        || name.chars().any(|c| {
            matches!(c, '/' | '\\' | '<' | '>' | ':' | '"' | '|' | '?' | '*') || c.is_control()
        })
    {
        return Err("项目名称不能包含路径分隔符或特殊字符".to_string());
    }
    let parent = parent
        .canonicalize()
        .map_err(|_| format!("上级目录不可用: {}", parent.display()))?;
    if !parent.is_dir() {
        return Err("请选择一个上级文件夹".to_string());
    }
    let root = parent.join(name);
    if root.exists() {
        return Err(format!("目录已存在: {}", root.display()));
    }
    fs::create_dir(&root).map_err(|error| format!("无法创建项目目录: {error}"))?;
    for dir in PROJECT_DIRS {
        fs::create_dir_all(root.join(dir)).map_err(|error| format!("无法创建 {dir}/: {error}"))?;
    }
    let escaped = title.replace('\\', "\\\\").replace('"', "\\\"");
    fs::write(
        root.join("project.yaml"),
        format!("schema_version: \"0.1\"\nname: \"{escaped}\"\n"),
    )
    .map_err(|error| format!("无法写入 project.yaml: {error}"))?;
    open_at(state, &root)
}

pub fn import_at(state: &AppState, root: &Path) -> Result<ProjectView, String> {
    let canonical = root
        .canonicalize()
        .map_err(|_| format!("目录不可用: {}", root.display()))?;
    if !canonical.is_dir() {
        return Err("请选择一个文件夹".to_string());
    }
    let manifest = canonical.join("project.yaml");
    if !manifest.exists() {
        let name = canonical
            .file_name()
            .and_then(|value| value.to_str())
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or("project");
        let escaped = name.replace('\\', "\\\\").replace('"', "\\\"");
        let mut text = format!("schema_version: \"0.1\"\nname: \"{escaped}\"\n");
        let roots = infer_code_roots(&canonical);
        if roots != ["code"] {
            text.push_str("code_roots:\n");
            for root in &roots {
                text.push_str(&format!(
                    "  - \"{}\"\n",
                    root.replace('\\', "\\\\").replace('"', "\\\"")
                ));
            }
        }
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&manifest)
            .and_then(|mut file| file.write_all(text.as_bytes()))
            .map_err(|error| format!("无法写入 project.yaml: {error}"))?;
    }
    open_at(state, &canonical)
}

pub fn current(state: &AppState) -> Result<Option<ProjectView>, String> {
    let Some(root) = state.project_root() else {
        return Ok(None);
    };
    match view_for(&root) {
        Ok(view) => Ok(Some(view)),
        Err(error) => {
            state.close_project()?;
            Err(error)
        }
    }
}

pub fn recent(state: &AppState) -> Vec<RecentProjectView> {
    state
        .recent_projects()
        .into_iter()
        .map(|entry| RecentProjectView {
            available: Path::new(&entry.root).join("project.yaml").is_file(),
            root: entry.root,
            name: entry.name,
        })
        .collect()
}

pub fn tree_at(root: &Path) -> ProjectTree {
    let root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let mut entries = Vec::new();
    let mut truncated = false;
    walk(&root, &mut entries, &mut truncated);
    ProjectTree { entries, truncated }
}

/// List the direct children of one project directory without walking its
/// descendants. This keeps navigation independent of repository depth and
/// lets a wide directory arrive in bounded pages.
pub fn directory_at(
    root: &Path,
    relative_dir: &str,
    offset: Option<u32>,
    limit: Option<u32>,
) -> Result<ProjectDirectory, String> {
    let root = root
        .canonicalize()
        .map_err(|_| "项目目录不可用".to_string())?;
    let dir = if relative_dir.is_empty() {
        root.clone()
    } else {
        let relative = decode_relative_path(relative_dir)
            .ok_or_else(|| "目录路径必须是项目内的相对路径".to_string())?;
        let dir = root
            .join(relative)
            .canonicalize()
            .map_err(|_| format!("目录不存在: {relative_dir}"))?;
        if !dir.starts_with(&root) {
            return Err("目录路径越出了项目目录".to_string());
        }
        dir
    };
    let metadata = fs::metadata(&dir).map_err(|error| error.to_string())?;
    if !metadata.is_dir() {
        return Err("只能展开目录".to_string());
    }
    let mut truncated = false;
    let children = select_children(&root, &dir, MAX_DIRECTORY_ENTRIES, &mut truncated);
    let total = children.len();
    let offset = offset.unwrap_or(0);
    let limit = limit
        .unwrap_or(MAX_DIRECTORY_LIMIT)
        .clamp(1, MAX_DIRECTORY_LIMIT);
    let entries = children
        .into_iter()
        .skip(offset as usize)
        .take(limit as usize)
        .map(|child| {
            if child.is_dir {
                ProjectEntry {
                    path: relative_path(&root, &child.path),
                    kind: "dir".to_string(),
                    size: None,
                }
            } else {
                let size = fs::symlink_metadata(&child.path)
                    .ok()
                    .map(|meta| meta.len() as f64);
                ProjectEntry {
                    path: relative_path(&root, &child.path),
                    kind: "file".to_string(),
                    size,
                }
            }
        })
        .collect::<Vec<_>>();
    let has_more = (offset as usize).saturating_add(entries.len()) < total;
    Ok(ProjectDirectory {
        path: if dir == root {
            String::new()
        } else {
            relative_path(&root, &dir)
        },
        entries,
        offset,
        total: total as u32,
        has_more,
        truncated,
    })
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
    if let Some(at) = name.find(query) {
        return Some(20 + at as u32);
    }
    if path.contains(query) {
        return Some(70 + path.find(query).unwrap_or(0) as u32);
    }
    // Path quick open also accepts the familiar subsequence form (`attn` →
    // `attention`). Consecutive matches rank before scattered ones.
    let chars = name.chars().collect::<Vec<_>>();
    let mut cursor = 0usize;
    let mut gaps = 0u32;
    let mut last: Option<usize> = None;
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

/// Search previewable file paths without first loading the whole repository
/// into the WebView. The optional directory limits the same walk to a subtree;
/// returned entries are project-relative and can be opened immediately.
pub fn search_paths(
    root: &Path,
    query: &str,
    directory: Option<&str>,
    limit: Option<usize>,
) -> Result<ProjectPathSearch, String> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return Ok(ProjectPathSearch {
            entries: Vec::new(),
            scanned: 0,
            truncated: false,
        });
    }
    if needle.chars().count() > 200 {
        return Err("搜索词过长".to_string());
    }
    let limit = limit.unwrap_or(30).clamp(1, 200);
    let root = root
        .canonicalize()
        .map_err(|_| "项目目录不可用".to_string())?;
    let scope = match directory.filter(|value| !value.is_empty()) {
        Some(relative_dir) => {
            let relative = decode_relative_path(relative_dir)
                .ok_or_else(|| "目录路径必须是项目内的相对路径".to_string())?;
            let dir = root
                .join(relative)
                .canonicalize()
                .map_err(|_| format!("目录不存在: {relative_dir}"))?;
            if !dir.starts_with(&root) || !dir.is_dir() {
                return Err("目录路径越出了项目目录".to_string());
            }
            dir
        }
        None => root.clone(),
    };
    let mut candidates: Vec<(u32, String, String, Option<f64>)> = Vec::new();
    let mut stack = vec![scope];
    let mut scanned = 0usize;
    let mut truncated = false;
    while let Some(dir) = stack.pop() {
        let Ok(read) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in read {
            if scanned >= MAX_QUICK_OPEN_FILES {
                truncated = true;
                break;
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
                if is_skipped_dir(&name) {
                    continue;
                }
                if let Ok(canonical) = path.canonicalize() {
                    if canonical.starts_with(&root) {
                        stack.push(canonical);
                    }
                }
                continue;
            }
            if !kind.is_file() {
                continue;
            }
            let encoded = relative_path(&root, &path);
            if encoded == "theory/links.yaml" {
                continue;
            }
            scanned += 1;
            let Some(score) = quick_open_score(&needle, &name, &encoded) else {
                continue;
            };
            let size = fs::symlink_metadata(&path)
                .ok()
                .map(|meta| meta.len() as f64);
            candidates.push((score, name, encoded, size));
        }
        if truncated {
            break;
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
        .map(|(_, _, path, size)| ProjectEntry {
            path,
            kind: "file".to_string(),
            size,
        })
        .collect();
    Ok(ProjectPathSearch {
        entries,
        scanned: scanned.min(u32::MAX as usize) as u32,
        truncated,
    })
}

const MAX_SEARCH_LINE: usize = 300;
const MAX_SEARCH_FILES: usize = 1200;

/// Only plain web and mail links may be handed to the system opener.
pub fn validate_external_url(url: &str) -> Result<&str, String> {
    let trimmed = url.trim();
    if trimmed.is_empty() || trimmed.len() > 2048 {
        return Err("链接为空或过长".to_string());
    }
    let lower = trimmed.to_ascii_lowercase();
    if !lower.starts_with("http://")
        && !lower.starts_with("https://")
        && !lower.starts_with("mailto:")
    {
        return Err("只支持 http/https/mailto 链接".to_string());
    }
    Ok(trimmed)
}

const MAX_EXPORT_BYTES: u64 = 5 * 1024 * 1024;

/// Write an alignment export atomically; the destination directory must exist.
pub fn write_export(destination: &Path, contents: &str) -> Result<(), String> {
    if contents.len() as u64 > MAX_EXPORT_BYTES {
        return Err("导出的内容超过 5 MiB".to_string());
    }
    let parent = destination
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .ok_or_else(|| "导出路径缺少目录".to_string())?;
    if !parent.is_dir() {
        return Err(format!("导出目录不存在：{}", parent.display()));
    }
    use std::io::Write;
    let mut temp = tempfile::NamedTempFile::new_in(parent).map_err(|error| error.to_string())?;
    temp.write_all(contents.as_bytes())
        .map_err(|error| error.to_string())?;
    temp.as_file()
        .sync_all()
        .map_err(|error| error.to_string())?;
    temp.persist(destination)
        .map_err(|error| error.error.to_string())?;
    Ok(())
}

/// Outcome of a read that must stay within a byte cap.
enum CappedRead {
    Content(Vec<u8>),
    NotRegular,
    TooLarge,
}

/// Open `path` for reading without waiting for a writer on a special file.
///
/// Callers pass a path they already canonicalized, so links are resolved
/// before this open. On Unix `O_NONBLOCK` makes an open of a FIFO that
/// replaced the checked path return immediately instead of blocking until a
/// writer appears; the opened handle is then rejected as non-regular. On
/// Windows a named pipe is not a filesystem path, so the default open is used.
fn open_for_read(path: &Path) -> std::io::Result<fs::File> {
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK);
    }
    options.open(path)
}

/// Read an opened handle under `cap`, rejecting content that crossed it.
///
/// The read itself is bounded (`take(cap + 1)`), so content that appears after
/// an earlier size check is rejected rather than read to its new end. Exactly
/// `cap` bytes are accepted.
fn read_capped(reader: impl Read, cap: u64) -> std::io::Result<CappedRead> {
    let bytes = heron_exec::read_at_most(reader, cap as usize)?;
    if bytes.len() as u64 > cap {
        return Ok(CappedRead::TooLarge);
    }
    Ok(CappedRead::Content(bytes))
}

/// Inspect an opened handle and read it under `cap`.
///
/// The size check describes the opened file, not the path, and is only a fast
/// path: the bound is the read in [`read_capped`], so a file that grows after
/// the check cannot be read past the cap. A parent directory swapped between
/// canonicalization and this open can still redirect the read; the cap and the
/// regular-file check still apply to whatever was opened.
fn inspect_capped(file: fs::File, cap: u64) -> std::io::Result<CappedRead> {
    let metadata = file.metadata()?;
    if !metadata.is_file() {
        return Ok(CappedRead::NotRegular);
    }
    if metadata.len() > cap {
        return Ok(CappedRead::TooLarge);
    }
    read_capped(file, cap)
}

/// Open `path` once and read it under `cap`; see [`inspect_capped`].
fn open_capped(path: &Path, cap: u64) -> std::io::Result<CappedRead> {
    inspect_capped(open_for_read(path)?, cap)
}

/// Case-insensitive text search over project text files, capped by file count
/// and hit count so a large checkout cannot stall the caller.
///
/// Directories are streamed one at a time: files are inspected as they are
/// enumerated and subdirectories are queued, so a wide directory is never
/// materialized. Every inspected text file other than the skipped registry
/// metadata counts against the scan budget before its bytes are read or
/// decoded. Entries are canonicalized and must stay inside the project root
/// before they are read or descended into.
pub fn search_root(
    root: &Path,
    query: &str,
    limit: Option<usize>,
) -> Result<Vec<SearchHit>, String> {
    let needle = query.trim().to_lowercase();
    if needle.chars().count() < 2 {
        return Err("搜索词至少需要 2 个字符".to_string());
    }
    if needle.chars().count() > 200 {
        return Err("搜索词过长".to_string());
    }
    let limit = limit.unwrap_or(60).clamp(1, 200);
    let root = match root.canonicalize() {
        Ok(root) => root,
        Err(_) => return Ok(Vec::new()),
    };
    let mut hits = Vec::new();
    let mut scanned = 0usize;
    let mut stack = vec![(root.clone(), 0usize)];
    while let Some((dir, depth)) = stack.pop() {
        if hits.len() >= limit || scanned >= MAX_SEARCH_FILES {
            break;
        }
        let Ok(read) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in read {
            if hits.len() >= limit || scanned >= MAX_SEARCH_FILES {
                return Ok(hits);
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
                if depth >= MAX_DEPTH || is_skipped_dir(&name) {
                    continue;
                }
                // Check containment before descending, in case the directory
                // was replaced by a link after it was enumerated.
                if let Ok(canonical) = path.canonicalize() {
                    if canonical.starts_with(&root) {
                        stack.push((canonical, depth + 1));
                    }
                }
                continue;
            }
            if !kind.is_file() {
                continue;
            }
            let encoded_path = relative_path(&root, &path);
            // Registry metadata repeats theory text and is not search content.
            if encoded_path == "theory/links.yaml" {
                continue;
            }
            // Every inspected text file other than the skipped registry
            // metadata uses the budget, including files whose bytes turn out
            // not to be UTF-8.
            if scanned >= MAX_SEARCH_FILES {
                return Ok(hits);
            }
            scanned += 1;
            let canonical = match path.canonicalize() {
                Ok(canonical) if canonical.starts_with(&root) => canonical,
                _ => continue,
            };
            let Ok(metadata) = fs::metadata(&canonical) else {
                continue;
            };
            if !metadata.is_file() || metadata.len() > MAX_FILE_BYTES {
                continue;
            }
            // The metadata check above is a fast path; the read is what
            // enforces the cap, so a file that grows after the check is
            // skipped instead of being read whole.
            let Ok(CappedRead::Content(bytes)) = open_capped(&canonical, MAX_FILE_BYTES) else {
                continue;
            };
            let Ok(decoded) = decode_text(&bytes) else {
                continue;
            };
            let content = decoded.text;
            for (index, line) in content.lines().enumerate() {
                if !line.to_lowercase().contains(&needle) {
                    continue;
                }
                let text: String = line.trim().chars().take(MAX_SEARCH_LINE).collect();
                hits.push(SearchHit {
                    path: encoded_path.clone(),
                    line: (index + 1) as u32,
                    text,
                });
                if hits.len() >= limit {
                    break;
                }
            }
        }
    }
    Ok(hits)
}

/// Read one project text file under the 16 MiB cap.
///
/// `relative_path` is the percent-encoded form the project tree and search
/// report; it is decoded with `heron_domain::paths::decode_relative_path`
/// before it is joined under the root. A path that decodes to an empty,
/// absolute, parent, or backslash component is refused, and the existing
/// containment checks still apply after canonicalization. The metadata checks
/// are a fast path; the read itself is bounded through one opened handle, so a
/// file that grows after the check is rejected rather than read to its new end.
/// Text detection is content-based, so files with unknown, missing or
/// dot-prefixed names open just like source files; UTF-8, UTF-8/UTF-16 BOMs,
/// and legacy encodings detected by chardetng are decoded.
pub fn read_file(root: &Path, relative_path: &str) -> Result<ProjectFile, String> {
    let relative = decode_relative_path(relative_path)
        .ok_or_else(|| "文件路径必须是项目内的相对路径".to_string())?;
    let path = root
        .join(&relative)
        .canonicalize()
        .map_err(|_| format!("文件不存在: {relative_path}"))?;
    if !path.starts_with(root) {
        return Err("文件路径越出了项目目录".to_string());
    }
    let metadata = fs::metadata(&path).map_err(|error| error.to_string())?;
    if !metadata.is_file() {
        return Err("只能读取文件".to_string());
    }
    if metadata.len() > MAX_FILE_BYTES {
        return Err(format!(
            "文件超过 {}，暂不在阅读器中打开",
            size_limit_text()
        ));
    }
    let content = match open_capped(&path, MAX_FILE_BYTES).map_err(|error| error.to_string())? {
        CappedRead::Content(bytes) => decode_text(&bytes)?.text,
        CappedRead::NotRegular => return Err("只能读取文件".to_string()),
        CappedRead::TooLarge => {
            return Err(format!(
                "文件超过 {}，暂不在阅读器中打开",
                size_limit_text()
            ));
        }
    };
    Ok(ProjectFile {
        path: relative_path.to_string(),
        content,
    })
}

/// Read one project PDF or image file through one opened handle.
///
/// Like [`read_file`], `relative_path` is the percent-encoded form the project
/// tree and search report and is decoded before it is joined under the root.
/// The base64 encoding runs on the caller's blocking worker, and the read is
/// bounded by the per-format cap, so a file that grows after the metadata
/// check is rejected instead of being encoded at its new size.
pub fn read_binary_file(root: &Path, relative_path: &str) -> Result<ProjectBinaryFile, String> {
    let relative = decode_relative_path(relative_path)
        .ok_or_else(|| "文件路径必须是项目内的相对路径".to_string())?;
    let path = root
        .join(&relative)
        .canonicalize()
        .map_err(|_| format!("文件不存在: {relative_path}"))?;
    if !path.starts_with(root) {
        return Err("文件路径越出了项目目录".to_string());
    }
    let metadata = fs::metadata(&path).map_err(|error| error.to_string())?;
    if !metadata.is_file() {
        return Err("只能读取文件".to_string());
    }
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let (limit, label) = match extension.as_str() {
        "pdf" => (MAX_PDF_BYTES, "PDF"),
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "ico" => (MAX_IMAGE_BYTES, "图片"),
        _ => {
            return Err(format!(
                "`.{extension}` 不是支持的二进制格式（PDF 或 png/jpg/jpeg/webp/gif/bmp/ico 图片）"
            ))
        }
    };
    let bytes = match open_capped(&path, limit).map_err(|error| error.to_string())? {
        CappedRead::Content(bytes) => bytes,
        CappedRead::NotRegular => return Err("只能读取文件".to_string()),
        CappedRead::TooLarge => {
            return Err(format!(
                "{label} 超过 {} MiB，暂不打开",
                limit / (1024 * 1024)
            ));
        }
    };
    Ok(ProjectBinaryFile {
        path: relative_path.to_string(),
        base64: base64::engine::general_purpose::STANDARD.encode(bytes),
    })
}

fn require_root(state: &AppState) -> Result<PathBuf, String> {
    state
        .project_root()
        .ok_or_else(|| "请先打开一个项目".to_string())
}

fn view_for(root: &Path) -> Result<ProjectView, String> {
    let manifest_path = root.join("project.yaml");
    let file = match open_for_read(&manifest_path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err("所选文件夹缺少 project.yaml，不是 Heron 项目".to_string())
        }
        Err(error) => return Err(format!("无法读取 project.yaml: {error}")),
    };
    let text = match inspect_capped(file, MAX_MANIFEST_BYTES) {
        Ok(CappedRead::Content(bytes)) => String::from_utf8(bytes)
            .map_err(|_| "无法读取 project.yaml: 内容不是 UTF-8 文本".to_string())?,
        Ok(CappedRead::TooLarge) => return Err("project.yaml 超过 64 KiB".to_string()),
        Ok(CappedRead::NotRegular) => return Err("无法读取 project.yaml: 不是普通文件".to_string()),
        Err(error) => return Err(format!("无法读取 project.yaml: {error}")),
    };
    let manifest = parse_project_manifest(&text)?;
    let code_roots = if manifest.code_roots.is_empty() {
        vec!["code".to_string()]
    } else {
        manifest.code_roots.clone()
    };
    let missing_dirs = PROJECT_DIRS
        .iter()
        .filter(|name| **name != "code" || code_roots.iter().any(|root| root == "code"))
        .filter(|name| !root.join(name).is_dir())
        .map(|name| name.to_string())
        .collect();
    let (branch, revision, dirty) = match project_git_state(root) {
        Some(git) => (git.branch, git.revision, git.dirty),
        None => (None, None, false),
    };
    Ok(ProjectView {
        name: manifest.name.trim().to_string(),
        description: manifest
            .description
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty()),
        root: display_path(root),
        branch,
        revision,
        dirty,
        missing_dirs,
        code_roots,
    })
}

const SOURCE_EXTENSIONS: [&str; 24] = [
    "py", "rs", "c", "cc", "cpp", "cxx", "h", "hpp", "hh", "cu", "cuh", "go", "java", "kt", "js",
    "jsx", "mjs", "ts", "tsx", "vue", "m", "mm", "swift", "jl",
];

const NON_CODE_TOP_DIRS: [&str; 16] = [
    "theory",
    "papers",
    "experiments",
    "research",
    "data",
    "docs",
    "doc",
    "tests",
    "test",
    "node_modules",
    "target",
    "dist",
    "build",
    "venv",
    "__pycache__",
    "site-packages",
];

const SKIPPED_NESTED_DIRS: [&str; 6] = [
    "node_modules",
    "target",
    "dist",
    "build",
    "__pycache__",
    "venv",
];

fn infer_code_roots(root: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(root) else {
        return vec!["code".to_string()];
    };
    let mut folders = Vec::new();
    let mut files = Vec::new();
    for entry in entries.flatten() {
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if name.starts_with('.')
            || name.trim() != name
            || name.chars().any(char::is_control)
            || platform_name_conflicts(&name)
            || !heron_domain::is_safe_relative(&name)
        {
            continue;
        }
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_file() && source_extension(&entry.path()) {
            // Name an exact root script. Granting "." would sweep in papers,
            // credentials and unrelated files alongside the implementation.
            files.push(name);
        } else if kind.is_dir()
            && !NON_CODE_TOP_DIRS.contains(&name.to_lowercase().as_str())
            && (name == "code" || contains_source_file(&entry.path(), 4))
        {
            folders.push(name);
        }
    }
    if folders.iter().any(|path| path == "code") {
        folders.retain(|path| path == "code");
    }
    folders.sort();
    files.sort();
    folders.extend(files);
    folders.truncate(heron_domain::project::MAX_CODE_ROOTS);
    if folders.is_empty() {
        folders.push("code".into());
    }
    folders
}

fn source_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|value| value.to_str())
        .is_some_and(|ext| {
            SOURCE_EXTENSIONS
                .iter()
                .any(|item| item.eq_ignore_ascii_case(ext))
        })
}

fn contains_source_file(dir: &Path, depth: usize) -> bool {
    if depth == 0 {
        return false;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            let lower = name.to_lowercase();
            if SKIPPED_NESTED_DIRS.contains(&lower.as_str()) {
                continue;
            }
            if contains_source_file(&path, depth - 1) {
                return true;
            }
        } else if kind.is_file() && source_extension(&path) {
            return true;
        }
    }
    false
}

/// A listable child retained while a directory is enumerated.
///
/// Ordering is the tree's display order: directories first, then a
/// case-insensitive name compare with the original name as a case-sensitive
/// tiebreaker, so sibling order never depends on the order the filesystem
/// returns entries in.
struct TreeChild {
    path: PathBuf,
    name: String,
    is_dir: bool,
}

impl Ord for TreeChild {
    fn cmp(&self, other: &Self) -> Ordering {
        child_order(self.is_dir, &self.name, other)
    }
}

impl PartialOrd for TreeChild {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for TreeChild {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for TreeChild {}

fn compare_names(left: &str, right: &str) -> Ordering {
    left.chars()
        .flat_map(char::to_lowercase)
        .cmp(right.chars().flat_map(char::to_lowercase))
        .then_with(|| left.cmp(right))
}

/// Display order of a candidate described by its kind and name against a
/// retained child.
fn child_order(is_dir: bool, name: &str, other: &TreeChild) -> Ordering {
    match (is_dir, other.is_dir) {
        (true, false) => Ordering::Less,
        (false, true) => Ordering::Greater,
        _ => compare_names(name, &other.name),
    }
}

/// Enumerate one directory and keep only the first `budget` listable children
/// in display order, so a wide directory never becomes a wide allocation.
///
/// The whole directory is scanned (the filesystem cannot enumerate in name
/// order), but the max-heap holds at most `budget` candidates and the rest are
/// compared by name and discarded before any path resolution. A candidate that
/// would be retained is canonicalized before it is listed or descended into, so
/// a link that resolves outside the project root is skipped. A directory that
/// cannot be read is reported through `truncated` because its contents are
/// missing from the result.
fn select_children(root: &Path, dir: &Path, budget: usize, truncated: &mut bool) -> Vec<TreeChild> {
    if budget == 0 {
        return Vec::new();
    }
    let Ok(read) = fs::read_dir(dir) else {
        *truncated = true;
        return Vec::new();
    };
    let mut selected: BinaryHeap<TreeChild> = BinaryHeap::new();
    for entry in read {
        let Ok(entry) = entry else {
            *truncated = true;
            continue;
        };
        let name = encode_component(&entry.file_name());
        if is_internal_hidden(&name) {
            continue;
        }
        let Ok(kind) = entry.file_type() else {
            *truncated = true;
            continue;
        };
        if kind.is_symlink() {
            continue;
        }
        let is_dir = kind.is_dir();
        if !is_dir && !kind.is_file() {
            continue;
        }
        if is_dir && is_skipped_dir(&name) {
            continue;
        }
        let retained = selected.len() < budget
            || selected
                .peek()
                .is_some_and(|last| child_order(is_dir, &name, last).is_lt());
        if !retained {
            *truncated = true;
            continue;
        }
        let path = match entry.path().canonicalize() {
            Ok(path) if path.starts_with(root) => path,
            Ok(_) => continue, // resolves outside the project root
            Err(_) => {
                *truncated = true;
                continue;
            }
        };
        let child = TreeChild { path, name, is_dir };
        if selected.len() < budget {
            selected.push(child);
        } else {
            selected.pop();
            selected.push(child);
            *truncated = true;
        }
    }
    selected.into_sorted_vec()
}

/// Whether the tree would list anything inside `dir`. A directory at the depth
/// limit or after the entry budget is reported as truncation only when it
/// actually hides listable entries. `None` means the directory is unreadable.
fn has_visible_child(dir: &Path) -> Option<bool> {
    let read = fs::read_dir(dir).ok()?;
    for entry in read.flatten() {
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
        if kind.is_dir() && is_skipped_dir(&name) {
            continue;
        }
        if kind.is_dir() || kind.is_file() {
            return Some(true);
        }
    }
    Some(false)
}

fn walk(root: &Path, entries: &mut Vec<ProjectEntry>, truncated: &mut bool) {
    struct Frame {
        depth: usize,
        children: std::vec::IntoIter<TreeChild>,
    }
    let mut stack = vec![Frame {
        depth: 0,
        children: select_children(root, root, MAX_ENTRIES, truncated).into_iter(),
    }];
    while let Some(frame) = stack.last_mut() {
        let Some(child) = frame.children.next() else {
            stack.pop();
            continue;
        };
        if entries.len() >= MAX_ENTRIES {
            // A listable sibling is dropped because the budget is full.
            *truncated = true;
            return;
        }
        let depth = frame.depth;
        if child.is_dir {
            entries.push(ProjectEntry {
                path: relative_path(root, &child.path),
                kind: "dir".to_string(),
                size: None,
            });
            if depth + 1 >= MAX_DEPTH || entries.len() >= MAX_ENTRIES {
                // Children are not walked, so report truncation only when the
                // directory actually contains something the tree would list.
                if !matches!(has_visible_child(&child.path), Some(false)) {
                    *truncated = true;
                }
            } else {
                let children =
                    select_children(root, &child.path, MAX_ENTRIES - entries.len(), truncated);
                stack.push(Frame {
                    depth: depth + 1,
                    children: children.into_iter(),
                });
            }
        } else {
            let size = fs::symlink_metadata(&child.path)
                .ok()
                .map(|meta| meta.len() as f64);
            entries.push(ProjectEntry {
                path: relative_path(root, &child.path),
                kind: "file".to_string(),
                size,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_external_links() {
        assert!(validate_external_url(" https://example.com/a ").is_ok());
        assert!(validate_external_url("http://example.com").is_ok());
        assert!(validate_external_url("mailto:author@example.com").is_ok());
        assert!(validate_external_url("MAILTO:author@example.com?subject=Hi").is_ok());
        assert!(validate_external_url("file:///etc/passwd").is_err());
        assert!(validate_external_url("javascript:alert(1)").is_err());
        assert!(validate_external_url("ftp://example.com").is_err());
        // The frontend normalizes scheme-relative links before invoking.
        assert!(validate_external_url("//example.com").is_err());
        assert!(validate_external_url("").is_err());
        assert!(validate_external_url(&format!("https://e.com/{}", "a".repeat(3000))).is_err());
    }

    #[test]
    fn writes_alignment_exports_and_rejects_missing_dirs() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("alignment.md");
        write_export(&path, "# 对齐摘要\n").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "# 对齐摘要\n");
        assert!(write_export(&dir.path().join("missing/out.md"), "x").is_err());
        assert!(write_export(&path, &"x".repeat((MAX_EXPORT_BYTES + 1) as usize)).is_err());
    }

    fn write_project(root: &Path) {
        fs::create_dir_all(root.join("code/tests")).unwrap();
        fs::create_dir_all(root.join("theory")).unwrap();
        fs::create_dir_all(root.join("papers")).unwrap();
        fs::write(
            root.join("project.yaml"),
            "schema_version: \"0.1\"\nname: Demo Project\ndescription: A test project.\n",
        )
        .unwrap();
        fs::write(root.join("code/demo.py"), "def solve():\n    return 1\n").unwrap();
        fs::write(
            root.join("code/tests/test_demo.py"),
            "def test_demo():\n    pass\n",
        )
        .unwrap();
        fs::write(root.join("theory/demo.md"), "# Demo theory\n").unwrap();
        fs::write(root.join("paper.pdf"), b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n\0").unwrap();
        fs::write(
            root.join("code/plot.png"),
            [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x00],
        )
        .unwrap();
    }

    fn open_state(data: &Path) -> AppState {
        AppState::new(data.join(".data"), data.join(".plugins"), None).unwrap()
    }

    fn tree(state: &AppState) -> Result<ProjectTree, String> {
        let root = state
            .project_root()
            .ok_or_else(|| "请先打开一个项目".to_string())?;
        Ok(tree_at(&root))
    }

    fn canonical_text(root: &Path) -> String {
        display_path(&root.canonicalize().unwrap())
    }

    #[cfg(windows)]
    fn fsmonitor_script(directory: &Path, marker: &Path) -> PathBuf {
        let script = directory.join("fsmonitor.cmd");
        let marker = marker.to_string_lossy().replace('\\', "/");
        fs::write(&script, format!("@echo off\r\necho ran > \"{marker}\"\r\n")).unwrap();
        script
    }

    #[cfg(not(windows))]
    fn fsmonitor_script(directory: &Path, marker: &Path) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let script = directory.join("fsmonitor.sh");
        fs::write(
            &script,
            format!("#!/bin/sh\necho ran > \"{}\"\n", marker.display()),
        )
        .unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        script
    }

    #[test]
    fn opens_lists_and_reads_a_project() {
        let temp = tempfile::tempdir().unwrap();
        write_project(temp.path());
        let state = open_state(temp.path());
        let view = open_at(&state, temp.path()).unwrap();
        assert_eq!(view.name, "Demo Project");
        assert_eq!(view.missing_dirs.len(), 3);
        assert!(view.branch.is_none());
        let tree = tree(&state).unwrap();
        assert!(tree
            .entries
            .iter()
            .any(|entry| entry.path == "code/demo.py" && entry.kind == "file"));
        assert!(tree
            .entries
            .iter()
            .any(|entry| entry.path == "code/tests/test_demo.py"));
        let root = state.project_root().unwrap();
        let file = read_file(&root, "code/demo.py").unwrap();
        assert!(file.content.contains("def solve"));
        assert!(read_file(&root, "paper.pdf").is_err());
        assert!(read_file(&root, "../Cargo.toml").is_err());
        assert!(read_file(&root, "code/missing.py").is_err());
        let binary = read_binary_file(&root, "paper.pdf").unwrap();
        assert_eq!(binary.path, "paper.pdf");
        // "%PDF" in base64.
        assert!(binary.base64.starts_with("JVBERi0"));
        assert!(read_binary_file(&root, "code/demo.py").is_err());
        let image = read_binary_file(&root, "code/plot.png").unwrap();
        assert!(image.base64.starts_with("iVBORw"));
        assert!(read_binary_file(&root, "../Cargo.toml").is_err());
        assert!(read_binary_file(&root, "code/missing.pdf").is_err());
        assert!(read_binary_file(&root, "code/plot.txt").is_err());
    }

    fn sparse_file(path: &Path, len: u64) {
        let file = fs::File::create(path).unwrap();
        file.set_len(len).unwrap();
    }

    #[test]
    fn text_reads_accept_the_cap_and_reject_cap_plus_one() {
        let temp = tempfile::tempdir().unwrap();
        write_project(temp.path());
        let state = open_state(temp.path());
        open_at(&state, temp.path()).unwrap();
        let root = state.project_root().unwrap();

        fs::write(
            temp.path().join("code/exact.py"),
            "a".repeat(MAX_FILE_BYTES as usize),
        )
        .unwrap();
        let exact = read_file(&root, "code/exact.py").unwrap();
        assert_eq!(exact.content.len() as u64, MAX_FILE_BYTES);

        fs::write(
            temp.path().join("code/over.py"),
            "a".repeat(MAX_FILE_BYTES as usize + 1),
        )
        .unwrap();
        let error = read_file(&root, "code/over.py").unwrap_err();
        assert_eq!(error, "文件超过 16 MiB，暂不在阅读器中打开");
    }

    #[test]
    fn binary_reads_accept_the_cap_and_reject_cap_plus_one() {
        let temp = tempfile::tempdir().unwrap();
        write_project(temp.path());
        let state = open_state(temp.path());
        open_at(&state, temp.path()).unwrap();
        let root = state.project_root().unwrap();

        sparse_file(&temp.path().join("code/exact.png"), MAX_IMAGE_BYTES);
        let exact = read_binary_file(&root, "code/exact.png").unwrap();
        let expected = MAX_IMAGE_BYTES.div_ceil(3) * 4;
        assert_eq!(exact.base64.len() as u64, expected);

        sparse_file(&temp.path().join("code/over.png"), MAX_IMAGE_BYTES + 1);
        let error = read_binary_file(&root, "code/over.png").unwrap_err();
        assert_eq!(error, "图片 超过 20 MiB，暂不打开");

        sparse_file(&temp.path().join("paper-over.pdf"), MAX_PDF_BYTES + 1);
        let error = read_binary_file(&root, "paper-over.pdf").unwrap_err();
        assert_eq!(error, "PDF 超过 64 MiB，暂不打开");
    }

    struct CountingReader<R> {
        inner: R,
        served: usize,
    }

    impl<R: Read> Read for CountingReader<R> {
        fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
            let read = self.inner.read(buffer)?;
            self.served += read;
            Ok(read)
        }
    }

    // A file can grow after the size check that precedes the read. The bound
    // is the read itself, so content past the cap is rejected instead of read
    // to the file's new end. The fixture opens and checks the file while it is
    // small, then appends past the cap before the read starts, which makes the
    // growth deterministic without a timing race.
    #[test]
    fn the_read_itself_rejects_growth_past_the_cap() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("grow.py");
        let mut writer = fs::File::create(&path).unwrap();
        writer.write_all(b"x").unwrap();
        writer.flush().unwrap();
        let file = fs::File::open(&path).unwrap();
        assert_eq!(file.metadata().unwrap().len(), 1);
        writer
            .write_all(&vec![b'x'; (MAX_FILE_BYTES * 2) as usize])
            .unwrap();
        writer.flush().unwrap();

        let mut reader = CountingReader {
            inner: file,
            served: 0,
        };
        let outcome = read_capped(&mut reader, MAX_FILE_BYTES).unwrap();
        assert!(matches!(outcome, CappedRead::TooLarge));
        // The read stopped at cap + 1 even though the file holds more.
        assert_eq!(reader.served as u64, MAX_FILE_BYTES + 1);
    }

    #[test]
    fn manifest_reads_accept_the_cap_and_reject_cap_plus_one() {
        let temp = tempfile::tempdir().unwrap();
        let prefix = "schema_version: \"0.1\"\nname: \"Manifest\"\n#";
        let padding = MAX_MANIFEST_BYTES as usize - prefix.len();
        let exact = format!("{prefix}{}", "#".repeat(padding));
        assert_eq!(exact.len() as u64, MAX_MANIFEST_BYTES);
        fs::write(temp.path().join("project.yaml"), exact).unwrap();
        let state = open_state(temp.path());
        let view = open_at(&state, temp.path()).unwrap();
        assert_eq!(view.name, "Manifest");

        let over = format!("{prefix}{}", "#".repeat(padding + 1));
        fs::write(temp.path().join("project.yaml"), over).unwrap();
        let root = temp.path().canonicalize().unwrap();
        assert_eq!(view_for(&root).unwrap_err(), "project.yaml 超过 64 KiB");
        // The read alone rejects the over-cap manifest; the metadata check is
        // only a fast path.
        let file = open_for_read(&root.join("project.yaml")).unwrap();
        assert!(matches!(
            read_capped(file, MAX_MANIFEST_BYTES).unwrap(),
            CappedRead::TooLarge
        ));
    }

    #[test]
    fn search_skips_an_over_cap_file_instead_of_reading_it_whole() {
        let temp = tempfile::tempdir().unwrap();
        write_project(temp.path());
        let path = temp.path().join("code/huge.py");
        let mut file = fs::File::create(&path).unwrap();
        file.write_all(b"const needle = 1;\n").unwrap();
        file.set_len(MAX_FILE_BYTES * 2).unwrap();
        file.flush().unwrap();
        let state = open_state(temp.path());
        open_at(&state, temp.path()).unwrap();
        let hits = search_root(&state.project_root().unwrap(), "needle", None).unwrap();
        assert!(
            !hits.iter().any(|hit| hit.path == "code/huge.py"),
            "{hits:?}"
        );
    }

    #[test]
    fn binary_pdf_is_not_read_as_text_and_still_opens_in_the_binary_reader() {
        let temp = tempfile::tempdir().unwrap();
        write_project(temp.path());
        let state = open_state(temp.path());
        open_at(&state, temp.path()).unwrap();
        let root = state.project_root().unwrap();
        let error = read_file(&root, "paper.pdf").unwrap_err();
        assert_eq!(error, "这是二进制文件，不能以文本方式打开");
        // The binary command reads the same PDF.
        assert!(read_binary_file(&root, "paper.pdf").is_ok());
    }

    #[test]
    fn reads_unknown_filenames_hidden_files_and_legacy_encodings() {
        let temp = tempfile::tempdir().unwrap();
        write_project(temp.path());
        let state = open_state(temp.path());
        open_at(&state, temp.path()).unwrap();
        let root = state.project_root().unwrap();
        fs::write(temp.path().join("code/Dockerfile"), "FROM scratch\n").unwrap();
        fs::write(temp.path().join("code/.gitignore"), "*.pyc\n__pycache__/\n").unwrap();
        fs::write(temp.path().join("code/Makefile"), "all:\n\techo ok\n").unwrap();
        assert_eq!(
            read_file(&root, "code/Dockerfile").unwrap().content,
            "FROM scratch\n"
        );
        assert_eq!(
            read_file(&root, "code/.gitignore").unwrap().content,
            "*.pyc\n__pycache__/\n"
        );
        assert_eq!(
            read_file(&root, "code/Makefile").unwrap().content,
            "all:\n\techo ok\n"
        );

        let (gbk, _, _) = encoding_rs::GBK.encode("# 中文注释\ndef 解析():\n    return 1\n");
        fs::write(temp.path().join("code/legacy.py"), &gbk).unwrap();
        let legacy = read_file(&root, "code/legacy.py").unwrap();
        assert!(legacy.content.contains("中文注释"));
        assert!(legacy.content.contains("解析"));
        let edited = apply_agent_change(
            &state,
            &display_path(&root),
            "code/legacy.py",
            Some(legacy.content.clone()),
            legacy.content.replace("中文注释", "中文修改"),
        )
        .unwrap();
        assert!(!edited.created);
        let saved = fs::read(temp.path().join("code/legacy.py")).unwrap();
        assert!(crate::text_file::decode(&saved)
            .unwrap()
            .text
            .contains("中文修改"));

        let mut utf16 = vec![0xFF, 0xFE];
        for unit in "// 注释\nint value = 1;\n".encode_utf16() {
            utf16.extend_from_slice(&unit.to_le_bytes());
        }
        fs::write(temp.path().join("code/legacy.c"), &utf16).unwrap();
        let decoded = read_file(&root, "code/legacy.c").unwrap();
        assert_eq!(decoded.content, "// 注释\nint value = 1;\n");
        apply_agent_change(
            &state,
            &display_path(&root),
            "code/legacy.c",
            Some(decoded.content.clone()),
            decoded.content.replace("value = 1", "value = 2"),
        )
        .unwrap();
        let saved = fs::read(temp.path().join("code/legacy.c")).unwrap();
        assert_eq!(&saved[..2], &[0xFF, 0xFE]);
        assert_eq!(
            crate::text_file::decode(&saved).unwrap().text,
            "// 注释\nint value = 2;\n"
        );

        let error = apply_agent_change(
            &state,
            &display_path(&root),
            "code/plot.png",
            Some(String::new()),
            "x".into(),
        )
        .unwrap_err();
        assert_eq!(error, "这是二进制文件，不能以文本方式打开");
    }

    #[test]
    fn lists_and_searches_hidden_project_files_but_keeps_internal_state_hidden() {
        let temp = tempfile::tempdir().unwrap();
        write_project(temp.path());
        fs::create_dir_all(temp.path().join(".github/workflows")).unwrap();
        fs::write(
            temp.path().join(".github/workflows/ci.yml"),
            "name: ci\n# hidden needle\n",
        )
        .unwrap();
        fs::write(temp.path().join(".gitignore"), "*.pyc\n# ignore needle\n").unwrap();
        fs::create_dir_all(temp.path().join(".heron/agent")).unwrap();
        fs::write(temp.path().join(".heron/agent/session.json"), "needle").unwrap();
        fs::write(temp.path().join(".heron.lock"), "needle").unwrap();
        let state = open_state(temp.path());
        open_at(&state, temp.path()).unwrap();
        let root = state.project_root().unwrap();
        let entries = tree(&state).unwrap().entries;
        assert!(entries.iter().any(|entry| entry.path == ".gitignore"));
        assert!(entries
            .iter()
            .any(|entry| entry.path == ".github/workflows/ci.yml"));
        assert!(!entries.iter().any(|entry| entry.path.contains(".heron")));
        let directory = directory_at(&root, "", None, None).unwrap();
        assert!(directory
            .entries
            .iter()
            .any(|entry| entry.path == ".github" && entry.kind == "dir"));
        let found = search_root(&root, "ignore needle", None).unwrap();
        assert!(found.iter().any(|hit| hit.path == ".gitignore"));
        let hidden = search_root(&root, "hidden needle", None).unwrap();
        assert!(hidden
            .iter()
            .any(|hit| hit.path == ".github/workflows/ci.yml"));
        assert!(!search_root(&root, "needle", None)
            .unwrap()
            .iter()
            .any(|hit| hit.path.contains(".heron")));
        assert!(search_paths(&root, ".gitignore", None, None)
            .unwrap()
            .entries
            .iter()
            .any(|entry| entry.path == ".gitignore"));
        assert!(search_paths(&root, "ci.yml", None, None)
            .unwrap()
            .entries
            .iter()
            .any(|entry| entry.path == ".github/workflows/ci.yml"));
    }

    // A FIFO swapped in after the regular-file check must not block the open
    // or the read; the opened handle is rejected as non-regular.
    #[cfg(unix)]
    #[test]
    fn opening_a_fifo_does_not_block() {
        use std::ffi::CString;
        use std::os::unix::ffi::OsStrExt;
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("pipe.py");
        let raw = CString::new(path.as_os_str().as_bytes()).unwrap();
        // SAFETY: creates a named pipe at a path inside the test's temp dir.
        let created = unsafe { libc::mkfifo(raw.as_ptr(), 0o600) };
        assert_eq!(
            created,
            0,
            "mkfifo failed: {}",
            std::io::Error::last_os_error()
        );
        let (sender, receiver) = std::sync::mpsc::channel();
        let probe = path.clone();
        std::thread::spawn(move || {
            let outcome = open_capped(&probe, MAX_FILE_BYTES)
                .map(|read| matches!(read, CappedRead::NotRegular));
            let _ = sender.send(outcome);
        });
        let outcome = receiver
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("opening a FIFO blocked; it must not wait for a writer");
        assert!(outcome.unwrap());
    }

    #[test]
    fn rejects_folders_without_a_manifest() {
        let temp = tempfile::tempdir().unwrap();
        let state = open_state(temp.path());
        assert!(open_at(&state, temp.path()).is_err());
        assert!(tree(&state).is_err());
    }

    #[test]
    fn imports_top_level_scripts_as_individual_sources() {
        let temp = tempfile::tempdir().unwrap();
        let repo = temp.path().join("flat");
        fs::create_dir(&repo).unwrap();
        for path in [
            "scale.py",
            "entry.RS",
            "README.md",
            ".private.py",
            "secret.txt",
        ] {
            fs::write(repo.join(path), "example").unwrap();
        }
        let state = open_state(temp.path());
        let view = import_at(&state, &repo).unwrap();
        assert_eq!(view.code_roots, ["entry.RS", "scale.py"]);
        assert!(!repo.join("code").exists());
        fs::create_dir(repo.join("code")).unwrap();
        assert_eq!(infer_code_roots(&repo), ["code", "entry.RS", "scale.py"]);
        assert_eq!(
            view_for(&repo).unwrap().code_roots,
            ["entry.RS", "scale.py"]
        );
    }

    #[test]
    fn imports_a_plain_folder_and_keeps_existing_manifests() {
        let temp = tempfile::tempdir().unwrap();
        let repo = temp.path().join("open-sora");
        fs::create_dir_all(repo.join("src")).unwrap();
        fs::write(repo.join("README.md"), "# Open Sora\n").unwrap();
        fs::write(repo.join("src/model.py"), "x = 1\n").unwrap();
        fs::create_dir_all(repo.join("docs")).unwrap();
        fs::write(repo.join("docs/guide.md"), "# guide\n").unwrap();
        let state = open_state(temp.path());
        assert!(open_at(&state, &repo).is_err());
        let view = import_at(&state, &repo).unwrap();
        assert_eq!(view.name, "open-sora");
        assert!(repo.join("project.yaml").is_file());
        // The repo layout is left alone; no skeleton directories are created.
        assert!(!repo.join("theory").exists());
        // Source files outside code/ are found and recorded as code roots.
        let manifest = fs::read_to_string(repo.join("project.yaml")).unwrap();
        assert!(manifest.contains("code_roots"));
        assert!(manifest.contains("src"));
        assert_eq!(view.code_roots, vec!["src"]);
        assert!(!view.missing_dirs.iter().any(|dir| dir == "code"));

        let other = temp.path().join("custom");
        fs::create_dir_all(&other).unwrap();
        fs::write(
            other.join("project.yaml"),
            "schema_version: \"0.1\"\nname: Custom Project\n",
        )
        .unwrap();
        let view = import_at(&state, &other).unwrap();
        assert_eq!(view.name, "Custom Project");
        assert!(fs::read_to_string(other.join("project.yaml"))
            .unwrap()
            .contains("Custom Project"));
        // An existing manifest is never rewritten, so custom roots are kept.
        assert_eq!(view.code_roots, vec!["code"]);

        let conventional = temp.path().join("with-code");
        fs::create_dir_all(conventional.join("code")).unwrap();
        fs::write(conventional.join("code/main.py"), "x = 1\n").unwrap();
        fs::write(conventional.join("notes.md"), "# notes\n").unwrap();
        let view = import_at(&state, &conventional).unwrap();
        let manifest = fs::read_to_string(conventional.join("project.yaml")).unwrap();
        assert!(!manifest.contains("code_roots"));
        assert_eq!(view.code_roots, vec!["code"]);

        let file = temp.path().join("notes.md");
        fs::write(&file, "x").unwrap();
        assert!(import_at(&state, &file).is_err());
    }

    #[cfg(any(unix, windows))]
    #[test]
    fn import_rejects_dangling_manifest_symlink() {
        let temp = tempfile::tempdir().unwrap();
        let repo = temp.path().join("repo");
        fs::create_dir(&repo).unwrap();
        let outside = temp.path().join("outside.yaml");
        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside, repo.join("project.yaml")).unwrap();
        #[cfg(windows)]
        if let Err(error) = std::os::windows::fs::symlink_file(&outside, repo.join("project.yaml"))
        {
            if error.raw_os_error() == Some(1314) {
                return; // Windows may require developer mode or symlink privileges.
            }
            panic!("could not create test symlink: {error}");
        }
        let state = open_state(temp.path());
        assert!(import_at(&state, &repo).is_err());
        assert!(!outside.exists());
    }

    #[test]
    fn hides_internal_runtime_entries_and_exposes_project_dotfiles() {
        let temp = tempfile::tempdir().unwrap();
        write_project(temp.path());
        fs::create_dir_all(temp.path().join("code/__pycache__")).unwrap();
        fs::write(temp.path().join("code/__pycache__/demo.pyc"), "x").unwrap();
        fs::write(temp.path().join(".env"), "secret").unwrap();
        fs::create_dir_all(temp.path().join(".heron/agent")).unwrap();
        fs::write(temp.path().join(".heron/agent/session.json"), "x").unwrap();
        let state = open_state(temp.path());
        open_at(&state, temp.path()).unwrap();
        let tree = tree(&state).unwrap();
        assert!(!tree
            .entries
            .iter()
            .any(|entry| entry.path.contains("__pycache__")));
        assert!(tree.entries.iter().any(|entry| entry.path == ".env"));
        assert!(!tree.entries.iter().any(|entry| entry.path == ".heron.lock"));
        assert!(!tree
            .entries
            .iter()
            .any(|entry| entry.path.starts_with(".heron")));
    }

    #[test]
    fn reports_a_project_owned_repository() {
        let temp = tempfile::tempdir().unwrap();
        write_project(temp.path());
        let run = |args: &[&str]| {
            let status = std::process::Command::new("git")
                .arg("-C")
                .arg(temp.path())
                .args(args)
                .status()
                .unwrap();
            assert!(status.success());
        };
        run(&["init"]);
        run(&["config", "user.email", "test@example.com"]);
        run(&["config", "user.name", "Test"]);
        run(&["add", "project.yaml", "code", "theory", "papers"]);
        run(&["commit", "-m", "init"]);
        let marker = temp.path().join("fsmonitor-ran");
        let script = fsmonitor_script(temp.path(), &marker);
        let hook = script.to_string_lossy().replace('\\', "/");
        run(&["config", "core.fsmonitor", &hook]);
        // The fixture must run the monitor under git, or a missing marker
        // would not prove anything.
        run(&["status", "--porcelain", "--untracked-files=no"]);
        assert!(marker.exists(), "fsmonitor fixture did not run under git");
        fs::remove_file(&marker).unwrap();
        let state = open_state(temp.path());
        let view = open_at(&state, temp.path()).unwrap();
        assert!(view.branch.is_some());
        assert!(view.revision.is_some());
        assert!(!view.dirty);
        assert!(!marker.exists(), "opening a project ran core.fsmonitor");
    }

    #[test]
    fn records_recent_projects_in_order() {
        let temp = tempfile::tempdir().unwrap();
        let first = temp.path().join("first");
        let second = temp.path().join("second");
        write_project(&first);
        write_project(&second);
        let second_text = canonical_text(&second);
        let first_text = canonical_text(&first);
        let data = temp.path().join("runtime");
        {
            let state = open_state(&data);
            open_at(&state, &first).unwrap();
        }
        {
            let state = open_state(&data);
            open_at(&state, &second).unwrap();
        }
        let state = open_state(&data);
        let opened = recent(&state);
        assert_eq!(opened.len(), 2);
        assert_eq!(opened[0].root, second_text);
        assert_eq!(opened[1].root, first_text);
        assert!(opened.iter().all(|entry| entry.available));

        open_at(&state, &first).unwrap();
        let opened = recent(&state);
        assert_eq!(opened.len(), 2);
        assert_eq!(opened[0].root, first_text);

        fs::remove_dir_all(&second).unwrap();
        let opened = recent(&state);
        assert!(
            !opened
                .iter()
                .find(|entry| entry.root == second_text)
                .unwrap()
                .available
        );
    }

    #[test]
    fn opens_only_roots_that_are_in_the_recent_list() {
        let temp = tempfile::tempdir().unwrap();
        let project = temp.path().join("demo");
        write_project(&project);
        let other = temp.path().join("other");
        write_project(&other);
        let state = open_state(temp.path());
        open_at(&state, &project).unwrap();

        // The recent root opens again.
        let view = open_recent_at(&state, &project).unwrap();
        assert_eq!(view.name, "Demo Project");

        // A trailing separator is a path variant that canonicalization
        // normalizes.
        let trailing = PathBuf::from(format!(
            "{}{}",
            project.display(),
            std::path::MAIN_SEPARATOR
        ));
        assert!(open_recent_at(&state, &trailing).is_ok());

        // A different valid project that the app has never opened is refused,
        // and the current project stays open.
        let error = open_recent_at(&state, &other).unwrap_err();
        assert!(error.contains("最近项目"), "{error}");
        assert_eq!(
            state.project_root().unwrap(),
            project.canonicalize().unwrap()
        );
    }

    #[cfg(windows)]
    #[test]
    fn accepts_a_case_variant_of_a_recent_root() {
        let temp = tempfile::tempdir().unwrap();
        let project = temp.path().join("CaseDemo");
        write_project(&project);
        let state = open_state(temp.path());
        open_at(&state, &project).unwrap();
        let upper = PathBuf::from(project.display().to_string().to_uppercase());
        assert_ne!(upper, project.canonicalize().unwrap());
        let view = open_recent_at(&state, &upper).unwrap();
        assert_eq!(view.name, "Demo Project");
    }

    #[test]
    fn paper_projects_are_named_clipped_and_created_only_in_managed_storage() {
        let data = tempfile::tempdir().unwrap();
        let state = open_state(data.path());
        let id = "9".repeat(64);
        assert!(create_paper_project(&state, "invalid", "../outside").is_err());
        assert!(create_paper_project(&state, "invalid", &"g".repeat(64)).is_err());
        let name = format!("../A:B\\C?\n{}", "推导".repeat(70));
        let view = create_paper_project(&state, &name, &id).unwrap();
        let root = state.project_root().unwrap();
        let parent = data.path().join(".data/paper-projects");
        assert_eq!(root.parent().unwrap(), parent.canonicalize().unwrap());
        assert!(view.name.contains("A B C"));
        assert!(!view.name.ends_with(&id[..16]));
        assert!(view.root.ends_with(&id[..16]));
        assert!(root.join("project.yaml").is_file());
        assert!(create_paper_project(&state, "Second", &"a".repeat(64)).is_err());
        assert_eq!(state.project_root().unwrap(), root);
        drop(state);
        let reopened = open_state(data.path());
        assert!(create_paper_project(&reopened, &name, &id).is_err());
    }

    #[test]
    fn paper_project_refuses_non_directory_storage() {
        let data = tempfile::tempdir().unwrap();
        let state = open_state(data.path());
        let parent = data.path().join(".data/paper-projects");
        fs::write(&parent, "unchanged").unwrap();
        assert!(create_paper_project(&state, "New", &"a".repeat(64)).is_err());
        assert_eq!(fs::read_to_string(parent).unwrap(), "unchanged");
        assert!(state.project_root().is_none());
    }

    #[test]
    fn creates_a_project_with_the_default_layout() {
        let temp = tempfile::tempdir().unwrap();
        let state = open_state(temp.path());
        let view = create_at(&state, temp.path(), "  New Project  ").unwrap();
        assert_eq!(view.name, "New Project");
        let root = temp.path().join("New Project");
        for dir in PROJECT_DIRS {
            assert!(root.join(dir).is_dir(), "missing {dir}");
        }
        let manifest = fs::read_to_string(root.join("project.yaml")).unwrap();
        let parsed = parse_project_manifest(&manifest).unwrap();
        assert_eq!(parsed.name, "New Project");
        assert_eq!(state.project_root().unwrap(), root.canonicalize().unwrap());
    }

    #[test]
    fn keeps_punctuation_in_the_created_manifest() {
        let temp = tempfile::tempdir().unwrap();
        let state = open_state(temp.path());
        let view = create_at(&state, temp.path(), "O'Brien study").unwrap();
        assert_eq!(view.name, "O'Brien study");
    }

    #[test]
    fn searches_project_text_case_insensitively_with_line_numbers() {
        let temp = tempfile::tempdir().unwrap();
        write_project(temp.path());
        let state = open_state(temp.path());
        open_at(&state, temp.path()).unwrap();
        let root = state.project_root().unwrap();
        let hits = search_root(&root, "solve", Some(10)).unwrap();
        assert!(hits.iter().any(|hit| {
            hit.path == "code/demo.py" && hit.line == 1 && hit.text.contains("def solve")
        }));
        let hits = search_root(&root, "DEMO THEORY", Some(10)).unwrap();
        assert!(hits
            .iter()
            .any(|hit| hit.path == "theory/demo.md" && hit.line == 1));
    }

    #[test]
    fn search_rejects_short_queries_and_searches_hidden_text_but_not_binary_files() {
        let temp = tempfile::tempdir().unwrap();
        write_project(temp.path());
        fs::create_dir_all(temp.path().join(".hidden")).unwrap();
        fs::write(
            temp.path().join(".hidden/secret.py"),
            "def solve():\n    pass\n",
        )
        .unwrap();
        let state = open_state(temp.path());
        open_at(&state, temp.path()).unwrap();
        let root = state.project_root().unwrap();
        assert!(search_root(&root, "x", None).is_err());
        let hits = search_root(&root, "solve", None).unwrap();
        assert!(hits.iter().any(|hit| hit.path == ".hidden/secret.py"));
        assert!(search_root(&root, "%PDF", None).unwrap().is_empty());
        assert_eq!(search_root(&root, "def", Some(1)).unwrap().len(), 1);
    }

    #[test]
    fn rejects_invalid_or_existing_project_dirs() {
        let temp = tempfile::tempdir().unwrap();
        let state = open_state(temp.path());
        assert!(create_at(&state, temp.path(), "   ").is_err());
        assert!(create_at(&state, temp.path(), "a/b").is_err());
        assert!(create_at(&state, temp.path(), "..").is_err());
        assert!(create_at(&state, temp.path(), "bad*name").is_err());
        fs::create_dir_all(temp.path().join("taken")).unwrap();
        assert!(create_at(&state, temp.path(), "taken").is_err());
        assert!(create_at(&state, &temp.path().join("missing"), "x").is_err());
    }

    fn wide_project(count: usize) -> (tempfile::TempDir, tempfile::TempDir, AppState) {
        let temp = tempfile::tempdir().unwrap();
        let data = tempfile::tempdir().unwrap();
        fs::write(
            temp.path().join("project.yaml"),
            "schema_version: \"0.1\"\nname: Wide\n",
        )
        .unwrap();
        for index in 0..count {
            fs::write(temp.path().join(format!("f{index:05}.py")), "x").unwrap();
        }
        let state =
            AppState::new(data.path().to_path_buf(), data.path().join("plugins"), None).unwrap();
        open_at(&state, temp.path()).unwrap();
        (temp, data, state)
    }

    fn tree_paths(tree: &ProjectTree) -> Vec<String> {
        tree.entries
            .iter()
            .map(|entry| entry.path.clone())
            .collect()
    }

    // The walk must stop enumerating once the entry budget is full, so a wide
    // directory costs the budget, not the directory. The first entries in
    // case-insensitive order are the ones kept.
    #[test]
    fn stops_the_tree_at_the_entry_budget_while_enumerating() {
        let (_temp, _data, state) = wide_project(5000);
        let first = tree(&state).unwrap();
        assert_eq!(first.entries.len(), MAX_ENTRIES);
        assert!(first.truncated);
        assert_eq!(first.entries[0].path, "f00000.py");
        assert_eq!(first.entries[MAX_ENTRIES - 1].path, "f03999.py");

        let (_temp, _data, state) = wide_project(MAX_ENTRIES + 1);
        let second = tree(&state).unwrap();
        assert_eq!(second.entries.len(), MAX_ENTRIES);
        assert!(second.truncated);
    }

    // A tree that exactly fills the budget is complete, not truncated.
    #[test]
    fn does_not_report_truncation_at_the_exact_budget() {
        let (_temp, _data, state) = wide_project(MAX_ENTRIES - 1);
        let complete = tree(&state).unwrap();
        assert_eq!(complete.entries.len(), MAX_ENTRIES);
        assert!(!complete.truncated);
    }

    #[test]
    fn bounded_selection_keeps_the_first_children_in_display_order() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["c.py", "a.py", "b.py", "D.py"] {
            fs::write(dir.path().join(name), "x").unwrap();
        }
        let root = dir.path().canonicalize().unwrap();
        let mut truncated = false;
        let children = select_children(&root, &root, 3, &mut truncated);
        let names: Vec<_> = children.iter().map(|child| child.name.as_str()).collect();
        assert_eq!(names, ["a.py", "b.py", "c.py"]);
        assert!(truncated);

        let mut truncated = false;
        let children = select_children(&root, &root, 4, &mut truncated);
        assert_eq!(children.len(), 4);
        assert!(!truncated);
    }

    #[test]
    fn directory_pages_reach_beyond_the_flat_tree_depth_and_budget() {
        let temp = tempfile::tempdir().unwrap();
        fs::write(
            temp.path().join("project.yaml"),
            "schema_version: \"0.1\"\nname: Deep\n",
        )
        .unwrap();
        let mut dir = temp.path().to_path_buf();
        let mut deepest = Vec::new();
        for level in 0..18 {
            let component = format!("d{level}");
            dir = dir.join(&component);
            fs::create_dir(&dir).unwrap();
            deepest.push(component);
        }
        fs::write(dir.join("model.py"), "x = 1\n").unwrap();
        let root = temp.path();
        let top = directory_at(root, "", None, None).unwrap();
        assert_eq!(top.path, "");
        assert_eq!(top.entries.len(), 2, "project.yaml plus d0");
        assert_eq!(top.entries[0].kind, "dir");
        let relative = deepest.join("/");
        let leaf = directory_at(root, &relative, None, None).unwrap();
        assert_eq!(leaf.path, relative);
        assert_eq!(leaf.entries.len(), 1);
        assert_eq!(leaf.entries[0].path, format!("{relative}/model.py"));
        assert!(directory_at(root, "../", None, None).is_err());
    }

    #[test]
    fn directory_pages_are_bounded_and_mark_when_more_remain() {
        let temp = tempfile::tempdir().unwrap();
        for name in ["a.py", "b.py", "c.py", "d.py", "e.py", "f.py", "g.py"] {
            fs::write(temp.path().join(name), "x").unwrap();
        }
        let root = temp.path();
        let first = directory_at(root, "", Some(0), Some(3)).unwrap();
        assert_eq!(
            first
                .entries
                .iter()
                .map(|entry| entry.path.as_str())
                .collect::<Vec<_>>(),
            ["a.py", "b.py", "c.py"]
        );
        assert_eq!(first.total, 7);
        assert!(first.has_more);
        let last = directory_at(root, "", Some(6), Some(3)).unwrap();
        assert_eq!(last.entries.len(), 1);
        assert_eq!(last.entries[0].path, "g.py");
        assert!(!last.has_more);
        assert!(!last.truncated);
    }

    #[test]
    fn quick_open_searches_every_depth_and_ranks_name_prefix_first() {
        let temp = tempfile::tempdir().unwrap();
        fs::create_dir_all(temp.path().join("src/attention")).unwrap();
        fs::write(temp.path().join("src/attention/paged_attention.py"), "x").unwrap();
        fs::write(temp.path().join("src/attention/attention_notes.md"), "x").unwrap();
        fs::write(temp.path().join("src/attention/Other.java"), "x").unwrap();
        let found = search_paths(temp.path(), "paged", None, None).unwrap();
        assert_eq!(found.entries.len(), 1);
        assert_eq!(found.entries[0].path, "src/attention/paged_attention.py");
        assert_eq!(found.scanned, 3, "every project file is scanned");
        assert_eq!(
            search_paths(temp.path(), "Other.java", None, None)
                .unwrap()
                .entries[0]
                .path,
            "src/attention/Other.java"
        );

        let fuzzy = search_paths(temp.path(), "pattn", None, None).unwrap();
        assert_eq!(fuzzy.entries[0].path, "src/attention/paged_attention.py");
        let scoped =
            search_paths(temp.path(), "attention", Some("src/attention"), Some(10)).unwrap();
        assert_eq!(scoped.entries.len(), 3);
        assert!(scoped.scanned >= 3);
    }

    #[test]
    fn compares_names_case_insensitively_with_a_case_tiebreaker() {
        assert!(compare_names("alpha.py", "Beta.py").is_lt());
        assert!(compare_names("Alpha.py", "alpha.py").is_lt());
        assert_eq!(compare_names("same.py", "same.py"), Ordering::Equal);
    }

    // A depth-limited directory with nothing to list hides nothing, so it must
    // not report truncation.
    #[test]
    fn does_not_report_truncation_for_an_empty_depth_limit_directory() {
        let temp = tempfile::tempdir().unwrap();
        fs::write(
            temp.path().join("project.yaml"),
            "schema_version: \"0.1\"\nname: Deep\n",
        )
        .unwrap();
        let mut dir = temp.path().to_path_buf();
        for level in 0..MAX_DEPTH {
            dir = dir.join(format!("d{level}"));
            fs::create_dir(&dir).unwrap();
        }
        let state = open_state(temp.path());
        open_at(&state, temp.path()).unwrap();
        let tree = tree(&state).unwrap();
        assert!(tree_paths(&tree).contains(&"d0/d1/d2/d3/d4/d5/d6/d7".to_string()));
        assert!(!tree.truncated);
    }

    #[cfg(unix)]
    #[test]
    fn reports_an_unreadable_directory_as_truncated() {
        use std::os::unix::fs::PermissionsExt;
        let temp = tempfile::tempdir().unwrap();
        fs::write(
            temp.path().join("project.yaml"),
            "schema_version: \"0.1\"\nname: Locked\n",
        )
        .unwrap();
        let locked = temp.path().join("locked");
        fs::create_dir(&locked).unwrap();
        fs::write(locked.join("hidden.py"), "x").unwrap();
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
        if fs::read_dir(&locked).is_ok() {
            // A privileged user can read the directory, so the fixture cannot
            // express the unreadable case on this host.
            fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
            return;
        }
        let state = open_state(temp.path());
        open_at(&state, temp.path()).unwrap();
        let tree = tree(&state);
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(tree.unwrap().truncated);
    }

    #[cfg(any(unix, windows))]
    #[test]
    fn skips_a_linked_directory_that_leaves_the_project() {
        let temp = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("secret.py"), "const needle = 1;\n").unwrap();
        fs::write(
            temp.path().join("project.yaml"),
            "schema_version: \"0.1\"\nname: Linked\n",
        )
        .unwrap();
        fs::create_dir(temp.path().join("code")).unwrap();
        fs::write(temp.path().join("code/inside.py"), "const needle = 2;\n").unwrap();
        let link = temp.path().join("linked");
        #[cfg(unix)]
        std::os::unix::fs::symlink(outside.path(), &link).unwrap();
        #[cfg(windows)]
        {
            // Junction creation does not need administrator rights, unlike a
            // directory symlink. Fall back to a symlink where junctions are
            // unavailable, and skip only when neither can be created.
            let junction = std::process::Command::new("cmd")
                .args(["/C", "mklink", "/J"])
                .arg(&link)
                .arg(outside.path())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
            if !matches!(junction, Ok(status) if status.success()) {
                if let Err(error) = std::os::windows::fs::symlink_dir(outside.path(), &link) {
                    if error.raw_os_error() == Some(1314) {
                        return; // No junction and no symlink privilege.
                    }
                    panic!("could not create test directory link: {error}");
                }
            }
        }
        let state = open_state(temp.path());
        open_at(&state, temp.path()).unwrap();
        let tree = tree(&state).unwrap();
        assert!(!tree
            .entries
            .iter()
            .any(|entry| entry.path.starts_with("linked")));
        let hits = search_root(&state.project_root().unwrap(), "needle", None).unwrap();
        assert_eq!(hits.len(), 1, "{hits:?}");
        assert_eq!(hits[0].path, "code/inside.py");
    }

    #[cfg(unix)]
    #[test]
    fn orders_case_only_siblings_deterministically() {
        let temp = tempfile::tempdir().unwrap();
        fs::write(
            temp.path().join("project.yaml"),
            "schema_version: \"0.1\"\nname: Case\n",
        )
        .unwrap();
        for name in ["Alpha.py", "alpha.py", "Beta.py"] {
            fs::write(temp.path().join(name), "x").unwrap();
        }
        let state = open_state(temp.path());
        open_at(&state, temp.path()).unwrap();
        let first = tree(&state).unwrap();
        let second = tree(&state).unwrap();
        assert_eq!(tree_paths(&first), tree_paths(&second));
        let position = |target: &str| {
            first
                .entries
                .iter()
                .position(|entry| entry.path == target)
                .unwrap()
        };
        // Case-insensitive first, then the original name breaks the tie.
        assert!(position("alpha.py") < position("Beta.py"));
        assert!(position("Alpha.py") < position("alpha.py"));
    }

    // A file name that is not valid UTF-8 is listed in the same percent-encoded
    // form the read command accepts, so the row can be opened and search
    // reports the same path. Before the encoding, the tree showed U+FFFD and
    // the read command looked for a different name.
    #[cfg(unix)]
    #[test]
    fn percent_encodes_non_utf8_names_for_the_tree_search_and_read() {
        use std::ffi::OsString;
        use std::os::unix::ffi::OsStringExt;
        let temp = tempfile::tempdir().unwrap();
        write_project(temp.path());
        fs::write(
            temp.path()
                .join("code")
                .join(OsString::from_vec(b"a\xff.py".to_vec())),
            "const needle = 1;\n",
        )
        .unwrap();
        let state = open_state(temp.path());
        open_at(&state, temp.path()).unwrap();
        let root = state.project_root().unwrap();

        let tree = tree(&state).unwrap();
        assert!(
            tree.entries
                .iter()
                .any(|entry| entry.path == "code/a%FF.py"),
            "{:?}",
            tree_paths(&tree)
        );

        let hits = search_root(&root, "needle", None).unwrap();
        let matching: Vec<_> = hits
            .iter()
            .filter(|hit| hit.path == "code/a%FF.py")
            .collect();
        assert_eq!(matching.len(), 1, "{hits:?}");
        assert_eq!(matching[0].text, "const needle = 1;");

        let file = read_file(&root, "code/a%FF.py").unwrap();
        assert_eq!(file.content, "const needle = 1;\n");
        assert_eq!(file.path, "code/a%FF.py");
    }

    // A literal `%` and a literal `%FF` in a name stay distinct from an
    // invalid byte: `100%.py` is listed as `100%25.py` and the literal
    // `a%FF.py` as `a%25FF.py`, while the invalid-byte name is `a%FF.py`.
    #[cfg(unix)]
    #[test]
    fn percent_names_round_trip_and_stay_distinct() {
        use std::ffi::OsString;
        use std::os::unix::ffi::OsStringExt;
        let temp = tempfile::tempdir().unwrap();
        write_project(temp.path());
        fs::write(temp.path().join("code/100%.py"), "percent = 1\n").unwrap();
        fs::write(temp.path().join("code/a%FF.py"), "literal = 1\n").unwrap();
        fs::write(
            temp.path()
                .join("code")
                .join(OsString::from_vec(b"a\xff.py".to_vec())),
            "invalid = 1\n",
        )
        .unwrap();
        let state = open_state(temp.path());
        open_at(&state, temp.path()).unwrap();
        let root = state.project_root().unwrap();

        let tree = tree(&state).unwrap();
        let paths = tree_paths(&tree);
        for expected in ["code/100%25.py", "code/a%25FF.py", "code/a%FF.py"] {
            assert!(
                paths.iter().any(|path| path == expected),
                "{expected} missing in {paths:?}"
            );
        }
        assert_eq!(
            paths.iter().filter(|path| *path == "code/a%FF.py").count(),
            1,
            "{paths:?}"
        );

        assert_eq!(
            read_file(&root, "code/100%25.py").unwrap().content,
            "percent = 1\n"
        );
        assert_eq!(
            read_file(&root, "code/a%25FF.py").unwrap().content,
            "literal = 1\n"
        );
        assert_eq!(
            read_file(&root, "code/a%FF.py").unwrap().content,
            "invalid = 1\n"
        );
        // An ordinary name with a literal `%` and no two hex digits stays
        // usable when it is supplied unencoded.
        assert_eq!(
            read_file(&root, "code/100%.py").unwrap().content,
            "percent = 1\n"
        );
    }

    // Windows names can hold an unpaired surrogate, which is not valid UTF-8
    // and used to be replaced by U+FFFD in the tree, so the row could not be
    // opened. The encoded form uses the same `%XX` escapes as an invalid byte.
    #[cfg(windows)]
    #[test]
    fn percent_encodes_unpaired_surrogate_names() {
        use std::os::windows::ffi::OsStringExt;
        let temp = tempfile::tempdir().unwrap();
        write_project(temp.path());
        // `a<U+D800>.py`
        let name = std::ffi::OsString::from_wide(&[0x61, 0xD800, 0x2E, 0x70, 0x79]);
        if fs::write(temp.path().join("code").join(&name), "surrogate = 1\n").is_err() {
            // Some filesystems reject unpaired surrogates; the fixture cannot
            // express the case on this host.
            return;
        }
        let state = open_state(temp.path());
        open_at(&state, temp.path()).unwrap();
        let root = state.project_root().unwrap();

        let tree = tree(&state).unwrap();
        let encoded = "code/a%ED%A0%80.py";
        assert!(
            tree.entries.iter().any(|entry| entry.path == encoded),
            "{:?}",
            tree_paths(&tree)
        );
        assert_eq!(
            read_file(&root, encoded).unwrap().content,
            "surrogate = 1\n"
        );
    }

    // Decoding only accepts the encoded form of a safe relative path: a
    // percent escape may not introduce a separator or a parent component.
    #[test]
    fn percent_decoded_paths_cannot_escape_or_add_separators() {
        let temp = tempfile::tempdir().unwrap();
        write_project(temp.path());
        let state = open_state(temp.path());
        open_at(&state, temp.path()).unwrap();
        let root = state.project_root().unwrap();
        for path in [
            "code%2Fdemo.py",
            "%2e%2e%2fCargo.toml",
            "code/%2e%2e/demo.py",
            "code//demo.py",
            "code/",
            "",
            "/demo.py",
            "code\\demo.py",
        ] {
            assert!(read_file(&root, path).is_err(), "text path {path:?}");
            assert!(
                read_binary_file(&root, path).is_err(),
                "binary path {path:?}"
            );
        }
        // The decoded form of an ordinary path is the path itself.
        assert!(read_file(&root, "code/demo.py").is_ok());
        assert!(read_binary_file(&root, "paper.pdf").is_ok());
    }

    // Every inspected text file counts against the scan budget before its bytes
    // are decoded, so a tree of undecodable files still stops at the budget.
    #[test]
    fn search_counts_inspected_files_before_decoding() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        for index in 0..MAX_SEARCH_FILES {
            fs::write(root.join(format!("bad{index:05}.py")), [0xFF, 0xFE, 0xFD]).unwrap();
        }
        fs::create_dir(root.join("zzz")).unwrap();
        fs::write(root.join("zzz/hit.py"), "const needle = 1;\n").unwrap();
        let hits = search_root(root, "needle", None).unwrap();
        assert!(hits.is_empty(), "{hits:?}");

        // One inspected file below the budget still reaches the subdirectory.
        fs::remove_file(root.join(format!("bad{:05}.py", MAX_SEARCH_FILES - 1))).unwrap();
        let hits = search_root(root, "needle", None).unwrap();
        assert_eq!(hits.len(), 1, "{hits:?}");
        assert_eq!(hits[0].path, "zzz/hit.py");
    }
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct AppliedAgentChange {
    pub path: String,
    pub created: bool,
}

fn publish_replace(temp: &Path, target: &Path, expected: &[u8]) -> Result<(), String> {
    if fs::symlink_metadata(target)
        .map(|metadata| metadata.file_type().is_symlink())
        .unwrap_or(true)
    {
        return Err("目标文件在应用前发生变化，未应用".to_string());
    }
    let bytes = fs::read(target).map_err(|error| format!("无法复核目标文件: {error}"))?;
    if bytes.len() as u64 > MAX_FILE_BYTES || bytes != expected {
        return Err("文件内容已变化，未应用；请重新读取并核对".to_string());
    }
    rename_with_retry(temp, target).map_err(|error| format!("无法替换目标文件: {error}"))
}

fn publish_new_file(temp: &Path, target: &Path) -> Result<(), String> {
    match fs::hard_link(temp, target) {
        Ok(()) => {
            let _ = fs::remove_file(temp);
            Ok(())
        }
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            Err("目标文件已出现，未应用".to_string())
        }
        Err(link_error) => {
            // A filesystem may not support hard links. create_new still refuses
            // to replace an existing target; remove a partially written one.
            let mut target_file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(target)
                .map_err(|error| {
                    if error.kind() == std::io::ErrorKind::AlreadyExists {
                        "目标文件已出现，未应用".to_string()
                    } else {
                        format!("无法发布新文件（硬链接失败: {link_error}）: {error}")
                    }
                })?;
            let mut source = fs::File::open(temp).map_err(|error| error.to_string())?;
            let result =
                std::io::copy(&mut source, &mut target_file).and_then(|_| target_file.sync_all());
            drop(target_file);
            if let Err(error) = result {
                let _ = fs::remove_file(target);
                return Err(format!("无法写入新文件: {error}"));
            }
            let _ = fs::remove_file(temp);
            Ok(())
        }
    }
}

fn canonical_target_protected(name: &str) -> bool {
    is_protected_component(name)
}

#[cfg(windows)]
fn platform_name_conflicts(name: &str) -> bool {
    windows_name_conflicts(name)
}

#[cfg(not(windows))]
fn platform_name_conflicts(_name: &str) -> bool {
    false
}

#[cfg(windows)]
fn windows_name_conflicts(name: &str) -> bool {
    if name.contains(':') || name.ends_with('.') || name.ends_with(' ') {
        return true;
    }
    let base = name
        .split('.')
        .next()
        .unwrap_or(name)
        .trim_end_matches(['.', ' '])
        .to_ascii_uppercase();
    matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (base.len() == 4
            && (base.starts_with("COM") || base.starts_with("LPT"))
            && matches!(base.as_bytes()[3], b'1'..=b'9'))
}

fn rename_with_retry(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut last = None;
    for attempt in 0..3 {
        match fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(error) => {
                last = Some(error);
                if attempt < 2 {
                    std::thread::sleep(std::time::Duration::from_millis(40));
                }
            }
        }
    }
    Err(last.unwrap())
}

pub fn apply_agent_change(
    state: &AppState,
    project_root: &str,
    relative_path: &str,
    old_text: Option<String>,
    new_text: String,
) -> Result<AppliedAgentChange, String> {
    let _transition = state
        .project_transition
        .lock()
        .map_err(|_| "project transition lock poisoned".to_string())?;
    state.ensure_open_for_work()?;
    let root = require_root(state)?;
    if display_path(&root) != project_root {
        return Err("项目已切换，Agent 修改未应用".to_string());
    }
    let relative = Path::new(relative_path);
    let parts: Vec<_> = relative.components().collect();
    let unsafe_name = parts.iter().any(|part| match part {
        Component::Normal(name) => {
            let name = name.to_string_lossy();
            is_protected_component(&name)
        }
        _ => true,
    });
    if !heron_domain::is_safe_relative(relative_path)
        || !parts
            .iter()
            .any(|part| matches!(part, Component::Normal(_)))
        || unsafe_name
    {
        return Err("Agent 修改路径不可写入项目内该位置".to_string());
    }
    if new_text.len() as u64 > MAX_FILE_BYTES
        || old_text
            .as_ref()
            .is_some_and(|text| text.len() as u64 > MAX_FILE_BYTES)
    {
        return Err(format!("Agent 修改超过 {}，未应用", size_limit_text()));
    }
    let file_name = relative
        .file_name()
        .ok_or_else(|| "Agent 修改缺少文件名".to_string())?;
    let parent = root
        .join(relative)
        .parent()
        .ok_or_else(|| "Agent 修改路径缺少父目录".to_string())?
        .canonicalize()
        .map_err(|_| "目标文件的父目录不存在".to_string())?;
    if !parent.starts_with(&root) || !parent.is_dir() {
        return Err("Agent 修改路径越出了项目目录".to_string());
    }
    let target = parent.join(file_name);
    let existing = match fs::symlink_metadata(&target) {
        Ok(metadata) => {
            if metadata.file_type().is_symlink() {
                return Err("拒绝写入符号链接目标".to_string());
            }
            if !metadata.is_file() {
                return Err("Agent 修改目标不是普通文件".to_string());
            }
            let canonical = target
                .canonicalize()
                .map_err(|error| format!("无法解析目标文件: {error}"))?;
            if !canonical.starts_with(&root) {
                return Err("Agent 修改目标越出了项目目录".to_string());
            }
            let canonical_name = canonical
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or_default();
            if canonical_target_protected(canonical_name) {
                return Err("Agent 修改目标解析为受保护的项目文件".to_string());
            }
            if metadata.len() > MAX_FILE_BYTES {
                return Err(format!("目标文件超过 {}，未应用", size_limit_text()));
            }
            let bytes =
                fs::read(&canonical).map_err(|error| format!("无法读取目标文件: {error}"))?;
            if bytes.len() as u64 > MAX_FILE_BYTES {
                return Err(format!("目标文件超过 {}，未应用", size_limit_text()));
            }
            let decoded = decode_text(&bytes)?;
            Some((decoded.text, decoded.format, bytes))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(format!("无法检查目标文件: {error}")),
    };
    if old_text.is_some()
        && existing
            .as_ref()
            .is_some_and(|(text, _, _)| text == &new_text)
    {
        return Ok(AppliedAgentChange {
            path: relative_path.replace('\\', "/"),
            created: false,
        });
    }
    match (&existing, &old_text) {
        (Some((current, _, _)), Some(expected)) if current == expected => {}
        (Some(_), None) => {
            return Err("目标文件已存在，不能按新建文件应用".to_string());
        }
        (Some(_), _) => return Err("文件内容已变化，未应用；请重新读取并核对".to_string()),
        (None, Some(_)) => return Err("目标文件不存在，无法按旧文本应用".to_string()),
        (None, None) => {}
    }
    let temp = parent.join(format!(
        ".heron-apply-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|value| value.as_nanos())
            .unwrap_or(0)
    ));
    let format = existing
        .as_ref()
        .map(|(_, format, _)| *format)
        .unwrap_or_else(TextFormat::default);
    let encoded = encode_text(&new_text, format)?;
    if encoded.len() as u64 > MAX_FILE_BYTES {
        return Err(format!("修改后文件超过 {}，未应用", size_limit_text()));
    }
    let result = (|| {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)
            .map_err(|error| format!("无法创建临时文件: {error}"))?;
        file.write_all(&encoded)
            .and_then(|_| file.sync_all())
            .map_err(|error| format!("无法写入临时文件: {error}"))?;
        drop(file);
        #[cfg(unix)]
        if existing.is_some() {
            use std::os::unix::fs::PermissionsExt;
            let metadata =
                fs::metadata(&target).map_err(|error| format!("无法读取目标文件权限: {error}"))?;
            fs::set_permissions(
                &temp,
                fs::Permissions::from_mode(metadata.permissions().mode()),
            )
            .map_err(|error| format!("无法保留目标文件权限: {error}"))?;
        }
        let current_parent = parent
            .canonicalize()
            .map_err(|error| format!("目标父目录不可用: {error}"))?;
        if !current_parent.starts_with(&root) || current_parent != parent {
            return Err("目标父目录在应用前发生变化，未应用".to_string());
        }
        if existing.is_some() {
            publish_replace(
                &temp,
                &target,
                existing
                    .as_ref()
                    .map(|(_, _, bytes)| bytes.as_slice())
                    .unwrap_or_default(),
            )?;
        } else {
            publish_new_file(&temp, &target)?;
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result?;
    Ok(AppliedAgentChange {
        path: relative_path.replace('\\', "/"),
        created: existing.is_none(),
    })
}

#[cfg(test)]
mod apply_agent_change_tests {
    use super::*;

    fn fixture() -> (tempfile::TempDir, tempfile::TempDir, AppState) {
        let root = tempfile::tempdir().unwrap();
        let data = tempfile::tempdir().unwrap();
        fs::create_dir_all(root.path().join("code")).unwrap();
        fs::write(
            root.path().join("project.yaml"),
            "schema_version: \"0.1\"\nname: Demo\n",
        )
        .unwrap();
        fs::write(root.path().join("code/demo.py"), "old\n").unwrap();
        let state =
            AppState::new(data.path().to_path_buf(), data.path().join("plugins"), None).unwrap();
        state
            .open_project(root.path().canonicalize().unwrap(), "Demo")
            .unwrap();
        (root, data, state)
    }

    fn display(state: &AppState) -> String {
        display_path(&state.project_root().unwrap())
    }

    #[test]
    fn replaces_exact_existing_bytes_and_reports_not_created() {
        let (root, _data, state) = fixture();
        let result = apply_agent_change(
            &state,
            &display(&state),
            "code/demo.py",
            Some("old\n".into()),
            "new\n".into(),
        )
        .unwrap();
        assert!(!result.created);
        assert_eq!(
            fs::read(root.path().join("code/demo.py")).unwrap(),
            b"new\n"
        );
    }

    #[test]
    fn creates_a_new_file_without_old_text() {
        let (root, _data, state) = fixture();
        let result = apply_agent_change(
            &state,
            &display(&state),
            "code/new.py",
            None,
            "print('x')\n".into(),
        )
        .unwrap();
        assert!(result.created);
        assert_eq!(
            fs::read_to_string(root.path().join("code/new.py")).unwrap(),
            "print('x')\n"
        );
    }

    #[test]
    fn rejects_conflicts_missing_parents_and_unsafe_paths() {
        let (_root, _data, state) = fixture();
        let root = display(&state);
        assert!(apply_agent_change(
            &state,
            &root,
            "code/demo.py",
            Some("wrong\n".into()),
            "x".into()
        )
        .is_err());
        assert!(apply_agent_change(&state, &root, "code/demo.py", None, "x".into()).is_err());
        assert!(apply_agent_change(
            &state,
            &root,
            "code/missing.py",
            Some("old".into()),
            "x".into()
        )
        .is_err());
        assert!(apply_agent_change(&state, &root, "missing/new.py", None, "x".into()).is_err());
        assert!(apply_agent_change(&state, &root, "../escape.py", None, "x".into()).is_err());
        assert!(apply_agent_change(&state, &root, "/etc/passwd", None, "x".into()).is_err());
        assert_eq!(
            fs::read_to_string(_root.path().join("code/demo.py")).unwrap(),
            "old\n"
        );
    }

    #[test]
    fn rejects_another_project_root_and_oversized_content() {
        let (_root, _data, state) = fixture();
        assert!(apply_agent_change(
            &state,
            r"C:\other",
            "code/demo.py",
            Some("old\n".into()),
            "x".into()
        )
        .is_err());
        let huge = "x".repeat(MAX_FILE_BYTES as usize + 1);
        assert!(apply_agent_change(
            &state,
            &display(&state),
            "code/demo.py",
            Some("old\n".into()),
            huge
        )
        .is_err());
    }

    #[test]
    fn allows_ordinary_dotfiles_and_rejects_internal_and_project_paths() {
        let (_root, _data, state) = fixture();
        let root = display(&state);
        for path in [
            "code/.heron",
            "code/.heron-ref/cache.py",
            "code/.heron.lock",
            ".git/config",
            ".heron.lock",
            "project.yaml",
            "code/project.yaml",
        ] {
            assert!(
                apply_agent_change(&state, &root, path, None, "x".into()).is_err(),
                "{path}"
            );
        }
        apply_agent_change(&state, &root, "code/.gitignore", None, "*.pyc\n".into()).unwrap();
        assert_eq!(
            fs::read_to_string(_root.path().join("code/.gitignore")).unwrap(),
            "*.pyc\n"
        );
        apply_agent_change(&state, &root, "code/.hidden.py", None, "x = 1\n".into()).unwrap();
        assert_eq!(
            fs::read_to_string(_root.path().join("code/.hidden.py")).unwrap(),
            "x = 1\n"
        );
    }

    #[test]
    fn treats_current_content_equal_to_new_text_as_idempotent() {
        let (_root, _data, state) = fixture();
        let result = apply_agent_change(
            &state,
            &display(&state),
            "code/demo.py",
            Some("stale\n".into()),
            "old\n".into(),
        )
        .unwrap();
        assert!(!result.created);
        assert_eq!(
            fs::read_to_string(_root.path().join("code/demo.py")).unwrap(),
            "old\n"
        );
    }

    #[test]
    fn rejects_new_file_proposal_when_existing_content_matches_new_text() {
        let (root, _data, state) = fixture();
        let before = fs::read(root.path().join("code/demo.py")).unwrap();
        let error = apply_agent_change(
            &state,
            &display(&state),
            "code/demo.py",
            None,
            "old\n".into(),
        )
        .unwrap_err();
        assert!(
            error.contains("已存在") || error.contains("已变化"),
            "{error}"
        );
        assert_eq!(fs::read(root.path().join("code/demo.py")).unwrap(), before);
    }

    #[test]
    fn rejects_protected_canonical_names_on_every_platform() {
        for name in [
            "project.yaml",
            "Project.yaml",
            "PROJECT.YAML",
            ".heron",
            ".heron.lock",
            ".heron-ref",
            ".git",
        ] {
            assert!(canonical_target_protected(name), "{name}");
        }
        assert!(!canonical_target_protected("numerics.py"));
        assert!(!canonical_target_protected(".gitignore"));
        assert!(!canonical_target_protected(".hidden"));
    }

    #[cfg(windows)]
    #[test]
    fn rejects_windows_reserved_name_aliases() {
        for name in [
            "project.yaml.",
            "project.yaml ",
            "CON",
            "con",
            "NUL.txt",
            "COM1.py",
            "LPT9",
            "aux.tar",
            "stream.py:evil",
            "alias.py.",
            "alias.py ",
        ] {
            assert!(canonical_target_protected(name), "{name}");
        }
        assert!(!canonical_target_protected("console.py"));
        assert!(!canonical_target_protected("COM10.py"));
        assert!(!canonical_target_protected("lpt.py"));
    }

    #[cfg(windows)]
    #[test]
    fn rejects_windows_alias_and_reserved_paths() {
        let (_root, _data, state) = fixture();
        let root = display(&state);
        for path in [
            "Project.yaml",
            "PROJECT.YAML",
            "project.yaml.",
            "project.yaml ",
            "code/CON",
            "code/NUL.txt",
            "code/alias.py.",
            "code/alias.py ",
            "code/stream.py:evil",
            "code/COM1.py",
            "code/LPT9",
        ] {
            assert!(
                apply_agent_change(&state, &root, path, None, "x".into()).is_err(),
                "{path}"
            );
        }
    }

    #[test]
    fn rejects_an_oversized_existing_target_before_reading_it() {
        let (root, _data, state) = fixture();
        fs::write(
            root.path().join("code/large.py"),
            vec![b'x'; MAX_FILE_BYTES as usize + 1],
        )
        .unwrap();
        assert!(apply_agent_change(
            &state,
            &display(&state),
            "code/large.py",
            Some("x".into()),
            "y".into()
        )
        .is_err());
    }

    #[test]
    fn publish_replace_rechecks_content_and_preserves_a_changed_target() {
        let dir = tempfile::tempdir().unwrap();
        let temp = dir.path().join("temp.py");
        let target = dir.path().join("target.py");
        fs::write(&temp, "new\n").unwrap();
        fs::write(&target, "external\n").unwrap();
        assert!(publish_replace(&temp, &target, b"old\n").is_err());
        assert_eq!(fs::read_to_string(&target).unwrap(), "external\n");
    }

    #[cfg(windows)]
    #[test]
    fn returns_forward_slash_paths() {
        let (root, _data, state) = fixture();
        let result = apply_agent_change(
            &state,
            &display(&state),
            r"code\demo.py",
            Some("old\n".into()),
            "new\n".into(),
        )
        .unwrap();
        assert_eq!(result.path, "code/demo.py");
        assert_eq!(
            fs::read_to_string(root.path().join("code/demo.py")).unwrap(),
            "new\n"
        );
    }

    #[test]
    fn new_file_publish_never_replaces_a_file_that_appeared() {
        let dir = tempfile::tempdir().unwrap();
        let temp = dir.path().join("temp.py");
        let target = dir.path().join("target.py");
        fs::write(&temp, "new\n").unwrap();
        fs::write(&target, "outside\n").unwrap();
        assert!(publish_new_file(&temp, &target).is_err());
        assert_eq!(fs::read_to_string(&target).unwrap(), "outside\n");
    }

    #[cfg(unix)]
    #[test]
    fn preserves_unix_permissions_when_replacing() {
        use std::os::unix::fs::PermissionsExt;
        let (root, _data, state) = fixture();
        let path = root.path().join("code/demo.py");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();
        apply_agent_change(
            &state,
            &display(&state),
            "code/demo.py",
            Some("old\n".into()),
            "new\n".into(),
        )
        .unwrap();
        assert_eq!(
            fs::metadata(path).unwrap().permissions().mode() & 0o777,
            0o640
        );
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlinked_parent_escape() {
        use std::os::unix::fs::symlink;
        let (root, _data, state) = fixture();
        let outside = tempfile::tempdir().unwrap();
        fs::create_dir_all(outside.path().join("nested")).unwrap();
        symlink(
            outside.path().join("nested"),
            root.path().join("code/linked"),
        )
        .unwrap();
        assert!(apply_agent_change(
            &state,
            &display(&state),
            "code/linked/escape.py",
            None,
            "x".into()
        )
        .is_err());
        assert!(!outside.path().join("nested/escape.py").exists());
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlink_targets() {
        use std::os::unix::fs::symlink;
        let (root, _data, state) = fixture();
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("outside.py"), "outside\n").unwrap();
        symlink(
            outside.path().join("outside.py"),
            root.path().join("code/link.py"),
        )
        .unwrap();
        assert!(apply_agent_change(
            &state,
            &display(&state),
            "code/link.py",
            Some("outside\n".into()),
            "x".into()
        )
        .is_err());
        assert_eq!(
            fs::read_to_string(outside.path().join("outside.py")).unwrap(),
            "outside\n"
        );
    }
}
