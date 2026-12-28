pub(crate) mod code_search;

use std::fmt;
use std::fs::{self, File};
use std::io::Read;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::SystemTime;

use heron_domain::links::{CodeAnchor, Link, PageArea};
use heron_domain::parse_project_manifest;
use heron_pdf::{NormalizedRect, PageText, PdfDocument};
use serde_json::{json, Map, Value};

pub const MAX_DOCUMENT_CHUNK: usize = 8_000;
const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;
const MAX_MARKDOWN_BYTES: u64 = 2 * 1024 * 1024;
const MAX_CODE_BYTES: u64 = 2 * 1024 * 1024;
const MAX_PDF_BYTES: u64 = 32 * 1024 * 1024;
const MAX_CANDIDATE_EXCERPT: usize = 4000;
const MAX_CANDIDATE_TEXT: usize = 1024;

#[derive(Debug)]
pub enum ProjectError {
    NotFound(String),
    Unavailable(String),
    Invalid(String),
    Unsupported(String),
}

impl fmt::Display for ProjectError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound(message)
            | Self::Unavailable(message)
            | Self::Invalid(message)
            | Self::Unsupported(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for ProjectError {}

#[derive(Clone)]
pub struct ProjectView {
    root: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FileState {
    identity: (u64, u64),
    links: u32,
    len: u64,
    modified: SystemTime,
}

pub fn area_rect(area: &PageArea) -> NormalizedRect {
    const UNIT: f32 = 1_000_000.;
    NormalizedRect {
        x: area.left as f32 / UNIT,
        y: area.top as f32 / UNIT,
        width: area.right.saturating_sub(area.left) as f32 / UNIT,
        height: area.bottom.saturating_sub(area.top) as f32 / UNIT,
    }
}

pub fn area_quote(page: &PageText, area: &PageArea) -> String {
    page.lines_in_rect(area_rect(area))
        .into_iter()
        .map(|row| row.text)
        .collect::<Vec<_>>()
        .join("\n")
}

impl ProjectView {
    /// Reload a PDF box only against the exact saved document. The metadata
    /// hash in a geometric anchor is not itself the text the reader selected.
    pub(crate) fn pdf_excerpt(&self, file: &str, area: &PageArea) -> Value {
        if !is_doc_path(file) || !file.to_ascii_lowercase().ends_with(".pdf") || area.page == 0 {
            return json!({"status":"unsupported"});
        }
        let Ok(bytes) = self.read_safe_bytes(file, MAX_PDF_BYTES) else {
            return json!({"status":"unavailable"});
        };
        if heron_store::sha256_hex(&bytes) != area.digest {
            return json!({"status":"stale"});
        }
        let Ok(document) = PdfDocument::from_shared_bytes(Arc::new(bytes)) else {
            return json!({"status":"unavailable"});
        };
        let Ok(page) = document.page_text(area.page as usize - 1) else {
            return json!({"status":"unavailable"});
        };
        let text = area_quote(&page, area);
        if text.trim().is_empty() {
            return json!({"status":"no_text"});
        }
        let excerpt = heron_domain::selection::clip(&text, MAX_DOCUMENT_CHUNK);
        json!({"status":"exact","text":excerpt,"truncated":text!=excerpt})
    }

    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    pub fn manifest_name(&self) -> Result<String, ProjectError> {
        let bytes = self.read_safe_bytes("project.yaml", MAX_MANIFEST_BYTES)?;
        let text = utf8_text(&bytes, true)
            .map_err(|_| ProjectError::Invalid("Cannot read project.yaml.".into()))?;
        let manifest = parse_project_manifest(&text)
            .map_err(|_| ProjectError::Invalid("Cannot read project.yaml.".into()))?;
        Ok(manifest.name)
    }

    pub fn list_documents(&self) -> Result<(Vec<String>, bool), ProjectError> {
        let mut documents = Vec::new();
        let mut remaining = 4000u64;
        let mut truncated = false;
        for folder in ["papers", "theory"] {
            self.visit_documents(folder, 1, &mut remaining, &mut documents, &mut truncated)?;
        }
        documents.sort();
        Ok((documents, truncated))
    }

    fn visit_documents(
        &self,
        folder: &str,
        depth: usize,
        remaining: &mut u64,
        documents: &mut Vec<String>,
        truncated: &mut bool,
    ) -> Result<(), ProjectError> {
        let target = self.root.join(folder);
        if !target.exists() {
            return Ok(());
        }
        if is_link_or_reparse(&fs::symlink_metadata(&target).map_err(|_| {
            ProjectError::Unavailable("Cannot inspect the project documents.".into())
        })?) {
            return Err(ProjectError::Unavailable("Links are not readable.".into()));
        }
        let mut entries = fs::read_dir(&target)
            .map_err(|_| ProjectError::Unavailable("Cannot read the project documents.".into()))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| ProjectError::Unavailable("Cannot read the project documents.".into()))?;
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            if *remaining == 0 || documents.len() >= 200 {
                *truncated = true;
                break;
            }
            *remaining -= 1;
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('.') {
                continue;
            }
            let metadata = fs::symlink_metadata(entry.path()).map_err(|_| {
                ProjectError::Unavailable("Cannot inspect the project documents.".into())
            })?;
            if is_link_or_reparse(&metadata) {
                continue;
            }
            let relative = format!("{folder}/{name}");
            if metadata.is_dir() {
                if depth < 12 {
                    self.visit_documents(&relative, depth + 1, remaining, documents, truncated)?;
                }
            } else if metadata.is_file() && is_doc_path(&relative) {
                if project_path_parts(&relative).is_some() {
                    documents.push(relative);
                }
                if documents.len() >= 200 {
                    *truncated = true;
                }
            }
        }
        Ok(())
    }

    pub fn read_document(&self, file: &str, page: u64, offset: u64) -> Result<Value, ProjectError> {
        if page == 0 || !is_doc_path(file) {
            return Err(ProjectError::Invalid(
                "Choose a paper PDF or a theory PDF/Markdown file.".into(),
            ));
        }
        let pdf = file.to_ascii_lowercase().ends_with(".pdf");
        let bytes = self.read_safe_bytes(
            file,
            if pdf {
                MAX_PDF_BYTES
            } else {
                MAX_MARKDOWN_BYTES
            },
        )?;
        let digest = heron_store::sha256_hex(&bytes);
        let (body, pages) = if pdf {
            let document = PdfDocument::from_shared_bytes(Arc::new(bytes))
                .map_err(|_| ProjectError::Unavailable("Cannot read this PDF document.".into()))?;
            let pages = document.page_count();
            if page as usize > pages {
                return Err(ProjectError::Invalid("Page is out of bounds.".into()));
            }
            let text = document
                .page_text(page as usize - 1)
                .map_err(|_| {
                    ProjectError::Unavailable("Cannot extract this PDF page text.".into())
                })?
                .text();
            (text.trim().to_string(), pages as u64)
        } else {
            if page != 1 {
                return Err(ProjectError::Invalid(
                    "Markdown uses page 1. Use offset to continue.".into(),
                ));
            }
            let text = utf8_text(&bytes, true)
                .map_err(|_| ProjectError::Invalid("Document is not valid UTF-8.".into()))?;
            (text, 1)
        };
        let offset = usize::try_from(offset)
            .map_err(|_| ProjectError::Invalid("Offset is too large.".into()))?;
        let units = body.encode_utf16().collect::<Vec<_>>();
        if offset > units.len() {
            return Ok(json!({
                "file": file,
                "page": page,
                "pages": pages,
                "digest": digest,
                "text": "",
                "nextOffset": null
            }));
        }
        let end = (offset + MAX_DOCUMENT_CHUNK).min(units.len());
        let chunk = String::from_utf16_lossy(&units[offset..end]);
        let next = if end < units.len() {
            Some(end as u64)
        } else {
            None
        };
        Ok(json!({
            "file": file,
            "page": page,
            "pages": pages,
            "digest": digest,
            "text": chunk,
            "nextOffset": next
        }))
    }

    pub fn read_code_source(&self, file: &str) -> Result<String, ProjectError> {
        if !is_code_path(file) {
            return Err(ProjectError::Unsupported(
                "Unsupported project source path.".into(),
            ));
        }
        let bytes = self.read_safe_bytes(file, MAX_CODE_BYTES)?;
        utf8_text(&bytes, false)
            .map_err(|_| ProjectError::Unavailable("Source is not valid UTF-8.".into()))
    }

    pub fn resolve_link(&self, link: &Link, with_text: bool, cached_source: Option<&str>) -> Value {
        let mut out = Map::new();
        out.insert("id".into(), json!(link.id));
        out.insert("symbol".into(), json!(link.code.symbol));
        out.insert("role".into(), json!(link.role));
        out.insert("review".into(), json!(link.review));
        if with_text && !link.note.is_empty() {
            out.insert("note".into(), json!(link.note));
        }
        if !is_code_path(&link.code.path) || link.code.end < link.code.start {
            out.insert("status".into(), json!("unsupported"));
            return Value::Object(out);
        }
        let source = match cached_source {
            Some(source) => Ok(source.to_string()),
            None => self.read_code_source(&link.code.path),
        };
        let source = match source {
            Ok(source) => source,
            Err(ProjectError::NotFound(_)) => {
                out.insert("status".into(), json!("missing"));
                return Value::Object(out);
            }
            Err(_) => {
                out.insert("status".into(), json!("unavailable"));
                return Value::Object(out);
            }
        };
        let resolution = resolve_code_range(&source, &link.code);
        if resolution.status == ResolveStatus::Stale {
            out.insert("path".into(), json!(link.code.path));
            out.insert("status".into(), json!("stale"));
            return Value::Object(out);
        }
        out.insert("path".into(), json!(link.code.path));
        out.insert("start".into(), json!(resolution.start));
        out.insert("end".into(), json!(resolution.end));
        out.insert(
            "status".into(),
            json!(if resolution.status == ResolveStatus::Exact {
                "exact"
            } else {
                "moved"
            }),
        );
        let columns = verify_columns(&source, &link.code, &resolution);
        let verified = match columns {
            ColumnState::Invalid => {
                out.remove("start");
                out.remove("end");
                out.insert("status".into(), json!("stale"));
                return Value::Object(out);
            }
            ColumnState::Absent => None,
            ColumnState::Verified(columns) => Some(columns),
        };
        if let Some(columns) = &verified {
            out.insert("startColumn".into(), json!(columns.start));
            out.insert("endColumn".into(), json!(columns.end));
            if with_text && utf16_len(&columns.selection) <= 6000 {
                out.insert("selection".into(), json!(columns.selection));
            }
        }
        if with_text {
            let excerpt = normalized_lines(&source)
                .into_iter()
                .skip(resolution.start as usize - 1)
                .take((resolution.end - resolution.start + 1) as usize)
                .collect::<Vec<_>>()
                .join("\n");
            let excerpt_units = excerpt.encode_utf16().collect::<Vec<_>>();
            let truncated = excerpt_units.len() > 6000;
            let excerpt = String::from_utf16_lossy(&excerpt_units[..excerpt_units.len().min(6000)]);
            out.insert("excerpt".into(), json!(excerpt));
            out.insert("truncated".into(), json!(truncated));
        }
        Value::Object(out)
    }

    fn read_safe_bytes(&self, relative: &str, max_bytes: u64) -> Result<Vec<u8>, ProjectError> {
        let parts = project_path_parts(relative)
            .ok_or_else(|| ProjectError::Invalid("Unsupported project path.".into()))?;
        let mut target = self.root.clone();
        for part in &parts {
            target.push(part);
            let metadata = fs::symlink_metadata(&target).map_err(|error| {
                if error.kind() == std::io::ErrorKind::NotFound {
                    ProjectError::NotFound("Project file is missing.".into())
                } else {
                    ProjectError::Unavailable("Cannot inspect this project file.".into())
                }
            })?;
            if is_link_or_reparse(&metadata) {
                return Err(ProjectError::Unavailable("Links are not readable.".into()));
            }
        }
        let metadata = fs::symlink_metadata(&target)
            .map_err(|_| ProjectError::Unavailable("Cannot inspect this project file.".into()))?;
        if !metadata.is_file() {
            return Err(ProjectError::Invalid(
                "Expected a regular project file.".into(),
            ));
        }
        if metadata.len() > max_bytes {
            return Err(ProjectError::Unavailable(
                "File exceeds MCP read limits.".into(),
            ));
        }
        let initial_modified = metadata
            .modified()
            .map_err(|_| ProjectError::Unavailable("Cannot inspect this project file.".into()))?;
        let canonical = fs::canonicalize(&target)
            .map_err(|_| ProjectError::Unavailable("Cannot resolve this project file.".into()))?;
        if !canonical.starts_with(&self.root) {
            return Err(ProjectError::Unavailable("Path leaves the project.".into()));
        }
        let file = File::open(&canonical)
            .map_err(|_| ProjectError::Unavailable("Cannot open this project file.".into()))?;
        let opened = file_state(&file)?;
        if opened.len > max_bytes {
            return Err(ProjectError::Unavailable(
                "File exceeds MCP read limits.".into(),
            ));
        }
        if opened.len != metadata.len() || opened.modified != initial_modified {
            return Err(changed_error());
        }
        read_checked_file(&target, &canonical, file, &opened, max_bytes)
    }
}

fn changed_error() -> ProjectError {
    ProjectError::Unavailable("File changed during reading. Retry.".into())
}

fn file_state(file: &File) -> Result<FileState, ProjectError> {
    let metadata = file
        .metadata()
        .map_err(|_| ProjectError::Unavailable("Cannot inspect this project file.".into()))?;
    if !metadata.is_file() {
        return Err(ProjectError::Unavailable(
            "Expected a regular project file.".into(),
        ));
    }
    let links = heron_exec::file_link_count(file)
        .ok_or_else(|| ProjectError::Unavailable("Cannot inspect this project file.".into()))?;
    if links != 1 {
        return Err(ProjectError::Unavailable(
            "Hard-linked project files are not readable.".into(),
        ));
    }
    let identity = heron_exec::file_identity(file)
        .ok_or_else(|| ProjectError::Unavailable("Cannot inspect this project file.".into()))?;
    let modified = metadata
        .modified()
        .map_err(|_| ProjectError::Unavailable("Cannot inspect this project file.".into()))?;
    Ok(FileState {
        identity,
        links,
        len: metadata.len(),
        modified,
    })
}

fn path_matches_handle(file: &File, path: &std::path::Path) -> bool {
    let Ok(path_file) = File::open(path) else {
        return false;
    };
    if !path_file
        .metadata()
        .is_ok_and(|metadata| metadata.is_file())
        || heron_exec::file_link_count(&path_file) != Some(1)
    {
        return false;
    }
    match (
        heron_exec::file_identity(file),
        heron_exec::file_identity(&path_file),
    ) {
        (Some(handle), Some(on_disk)) => handle == on_disk,
        _ => false,
    }
}

fn verify_file_unchanged(
    target: &std::path::Path,
    canonical: &std::path::Path,
    file: &File,
    expected: &FileState,
) -> Result<(), ProjectError> {
    if file_state(file)? != *expected {
        return Err(changed_error());
    }
    if fs::canonicalize(target).map_err(|_| changed_error())? != canonical
        || !path_matches_handle(file, canonical)
    {
        return Err(changed_error());
    }
    Ok(())
}

fn read_checked_file(
    target: &std::path::Path,
    canonical: &std::path::Path,
    file: File,
    expected: &FileState,
    max_bytes: u64,
) -> Result<Vec<u8>, ProjectError> {
    verify_file_unchanged(target, canonical, &file, expected)?;
    let mut bytes = Vec::new();
    (&file)
        .take(max_bytes + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| ProjectError::Unavailable("Cannot read this project file.".into()))?;
    if bytes.len() as u64 != expected.len || bytes.len() as u64 > max_bytes {
        return Err(changed_error());
    }
    verify_file_unchanged(target, canonical, &file, expected)?;
    Ok(bytes)
}

pub fn project_path_parts(file: &str) -> Option<Vec<&str>> {
    if utf16_len(file) > 1024 {
        return None;
    }
    let parts = file.split('/').collect::<Vec<_>>();
    if parts.is_empty() || parts.len() > 32 {
        return None;
    }
    for part in &parts {
        if part.is_empty()
            || part.starts_with('.')
            || part.ends_with([' ', '.'])
            || part.chars().any(|character| {
                matches!(character, '\\' | ':' | '<' | '>' | '|' | '"' | '?' | '*')
                    || character <= '\u{1f}'
            })
            || is_reserved_windows_name(part)
        {
            return None;
        }
    }
    Some(parts)
}

fn is_reserved_windows_name(part: &str) -> bool {
    let stem = part.split('.').next().unwrap_or(part).to_ascii_lowercase();
    matches!(stem.as_str(), "con" | "aux" | "nul" | "prn")
        || (stem.len() == 4
            && (stem.starts_with("com") || stem.starts_with("lpt"))
            && stem.as_bytes()[3].is_ascii_digit())
}

pub fn is_doc_path(file: &str) -> bool {
    let lower = file.to_ascii_lowercase();
    (lower.starts_with("papers/") && lower.ends_with(".pdf"))
        || (lower.starts_with("theory/") && (lower.ends_with(".md") || lower.ends_with(".pdf")))
}

pub fn is_code_path(file: &str) -> bool {
    let lower = file.to_ascii_lowercase();
    let Some(extension) = lower.rsplit_once('.').map(|(_, extension)| extension) else {
        return false;
    };
    lower.starts_with("code/")
        && matches!(
            extension,
            "py" | "pyi"
                | "rs"
                | "c"
                | "h"
                | "cc"
                | "cpp"
                | "cxx"
                | "hpp"
                | "cu"
                | "cuh"
                | "go"
                | "java"
                | "js"
                | "mjs"
                | "ts"
                | "tsx"
                | "jsx"
                | "vue"
                | "jl"
                | "r"
                | "m"
                | "swift"
                | "kt"
                | "scala"
                | "cs"
                | "rb"
                | "sh"
                | "lua"
        )
}

pub fn is_review_source(file: &str) -> bool {
    let Some(parts) = project_path_parts(file) else {
        return false;
    };
    file.starts_with("code/")
        && parts
            .iter()
            .all(|part| !part.eq_ignore_ascii_case("project.yaml"))
        && is_text_source(file)
}

fn is_text_source(file: &str) -> bool {
    let extension = file
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase())
        .unwrap_or_default();
    !matches!(
        extension.as_str(),
        "png"
            | "jpg"
            | "jpeg"
            | "gif"
            | "webp"
            | "bmp"
            | "ico"
            | "pdf"
            | "zip"
            | "gz"
            | "tgz"
            | "xz"
            | "7z"
            | "rar"
            | "tar"
            | "exe"
            | "dll"
            | "so"
            | "dylib"
            | "bin"
            | "wasm"
            | "class"
            | "jar"
            | "pyc"
            | "pyo"
            | "pt"
            | "pth"
            | "ckpt"
            | "onnx"
            | "pkl"
            | "pickle"
            | "npy"
            | "npz"
            | "h5"
            | "hdf5"
            | "parquet"
            | "sqlite"
            | "sqlite3"
            | "doc"
            | "docx"
            | "xls"
            | "xlsx"
            | "ppt"
            | "pptx"
    )
}

pub fn validate_candidate(value: &Value) -> Result<Value, ProjectError> {
    let candidate = value
        .as_object()
        .ok_or_else(|| ProjectError::Invalid("Candidate must be an object.".into()))?;
    if candidate.keys().any(|key| {
        !matches!(
            key.as_str(),
            "file" | "start" | "excerpt" | "evidence" | "mapping" | "uncertainty" | "suggestion"
        )
    }) {
        return Err(ProjectError::Invalid(
            "Candidate contains an unsupported field.".into(),
        ));
    }
    let file = candidate
        .get("file")
        .and_then(Value::as_str)
        .ok_or_else(|| ProjectError::Invalid("Candidate file is required.".into()))?;
    if !is_review_source(file) {
        return Err(ProjectError::Invalid(
            "Use a source supported by the desktop under code/ and a short complete excerpt."
                .into(),
        ));
    }
    let start = candidate
        .get("start")
        .and_then(Value::as_u64)
        .filter(|start| *start > 0)
        .ok_or_else(|| ProjectError::Invalid("Candidate start line must be positive.".into()))?;
    let excerpt = candidate
        .get("excerpt")
        .and_then(Value::as_str)
        .filter(|text| !text.trim().is_empty() && text.len() <= MAX_CANDIDATE_EXCERPT)
        .ok_or_else(|| ProjectError::Invalid("Use a short complete candidate excerpt.".into()))?;
    let evidence = candidate
        .get("evidence")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty() && text.len() <= MAX_CANDIDATE_TEXT)
        .ok_or_else(|| ProjectError::Invalid("Candidate evidence is required.".into()))?;
    let mapping = optional_string(candidate, "mapping", 512)?;
    let uncertainty = optional_string(candidate, "uncertainty", 512)?;
    let suggestion = match candidate.get("suggestion") {
        Some(value) => Some(
            value
                .as_str()
                .filter(|text| text.len() <= MAX_CANDIDATE_TEXT)
                .ok_or_else(|| ProjectError::Invalid("Candidate suggestion is too long.".into()))?,
        ),
        None => None,
    };
    let mut output = Map::new();
    output.insert("file".into(), json!(file));
    output.insert("start".into(), json!(start));
    output.insert("excerpt".into(), json!(excerpt));
    output.insert("evidence".into(), json!(evidence));
    output.insert("mapping".into(), json!(mapping));
    output.insert("uncertainty".into(), json!(uncertainty));
    if let Some(suggestion) = suggestion {
        output.insert("suggestion".into(), json!(suggestion));
    }
    Ok(Value::Object(output))
}

fn optional_string(
    object: &Map<String, Value>,
    key: &str,
    max_bytes: usize,
) -> Result<String, ProjectError> {
    match object.get(key) {
        None => Ok(String::new()),
        Some(value) => value
            .as_str()
            .filter(|text| text.len() <= max_bytes)
            .map(str::to_string)
            .ok_or_else(|| ProjectError::Invalid(format!("Candidate {key} is invalid."))),
    }
}

fn is_link_or_reparse(metadata: &fs::Metadata) -> bool {
    if metadata.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return true;
        }
    }
    false
}

fn utf8_text(bytes: &[u8], strip_bom: bool) -> Result<String, std::str::Utf8Error> {
    let text = std::str::from_utf8(bytes)?;
    if strip_bom {
        Ok(text.strip_prefix('\u{feff}').unwrap_or(text).to_string())
    } else {
        Ok(text.to_string())
    }
}

pub fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

fn normalize_newlines(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

fn normalized_lines(text: &str) -> Vec<String> {
    normalize_newlines(text)
        .split('\n')
        .map(str::to_string)
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ResolveStatus {
    Exact,
    Moved,
    Stale,
}

#[derive(Clone, Debug)]
struct RangeResolution {
    start: u32,
    end: u32,
    status: ResolveStatus,
    start_column: Option<u32>,
    end_column: Option<u32>,
}

#[derive(Clone, Debug)]
struct VerifiedColumns {
    start: u32,
    end: u32,
    selection: String,
}

enum ColumnState {
    Absent,
    Invalid,
    Verified(VerifiedColumns),
}

fn resolve_code_range(content: &str, code: &CodeAnchor) -> RangeResolution {
    let normalized = normalize_newlines(content);
    let line_strings = normalized.split('\n').collect::<Vec<_>>();
    let lines = line_strings
        .iter()
        .map(|line| line.encode_utf16().collect::<Vec<_>>())
        .collect::<Vec<_>>();
    let text = normalized.encode_utf16().collect::<Vec<_>>();
    let start = code.start.max(1).min(lines.len() as u32);
    let end = code.end.max(start).min(lines.len() as u32);
    let snippet = normalize_newlines(&code.snippet);
    let snippet_strings = snippet.split('\n').collect::<Vec<_>>();
    let snippet_lines = snippet_strings
        .iter()
        .map(|line| line.encode_utf16().collect::<Vec<_>>())
        .collect::<Vec<_>>();
    let snippet_units = snippet.encode_utf16().collect::<Vec<_>>();
    let columns = code.start_column.zip(code.end_column);
    let precise = columns.is_some_and(|(start_column, end_column)| {
        code.start == code.end
            && snippet_lines.len() == 1
            && end_column >= start_column
            && (end_column - start_column) as usize == snippet_units.len()
    });
    let symbol = precise && code.symbol.as_deref() == Some(snippet.as_str());
    if !snippet.trim().is_empty() && code.start == start && code.end == end {
        let exact = if let Some((start_column, end_column)) = columns {
            matches_selection_columns(
                &lines,
                start as usize,
                end as usize,
                start_column as usize,
                end_column as usize,
                &snippet_lines,
            )
        } else {
            lines[start as usize - 1..end as usize]
                .iter()
                .map(|line| String::from_utf16_lossy(line))
                .collect::<Vec<_>>()
                .join("\n")
                .trim()
                == snippet.trim()
        };
        if exact
            && (!symbol
                || whole_identifier_at(
                    &lines[start as usize - 1],
                    code.start_column.unwrap_or(1).saturating_sub(1) as usize,
                    &snippet,
                ))
        {
            return RangeResolution {
                start,
                end,
                status: ResolveStatus::Exact,
                start_column: None,
                end_column: None,
            };
        }
    }
    if !snippet.trim().is_empty() {
        if let Some(first) = unique_offset(&text, &snippet_units, symbol) {
            let line = text[..first]
                .iter()
                .filter(|unit| **unit == u16::from(b'\n'))
                .count() as u32
                + 1;
            let moved_end = line + snippet_lines.len() as u32 - 1;
            if columns.is_none()
                && line == code.start
                && (moved_end == code.end || moved_end + 1 == code.end)
            {
                return RangeResolution {
                    start: line,
                    end: moved_end,
                    status: ResolveStatus::Exact,
                    start_column: None,
                    end_column: None,
                };
            }
            if precise {
                let start_column = first_unit_column(&text, first) as u32;
                if Some(start_column) != code.start_column {
                    return RangeResolution {
                        start: line,
                        end: moved_end,
                        status: ResolveStatus::Moved,
                        start_column: Some(start_column),
                        end_column: Some(start_column + snippet_units.len() as u32),
                    };
                }
            }
            return RangeResolution {
                start: line,
                end: moved_end,
                status: ResolveStatus::Moved,
                start_column: None,
                end_column: None,
            };
        }
    }
    let python_path = code.path.to_ascii_lowercase();
    if (python_path.ends_with(".py") || python_path.ends_with(".pyi"))
        && !snippet.trim().is_empty()
        && find_subslice(&text, &snippet_units, 0).is_none()
        && (columns.is_none() || code.start_column == Some(1))
    {
        if let Some(moved) = python_layout_range(&normalized, &snippet, snippet_lines.len()) {
            return moved;
        }
    }
    RangeResolution {
        start,
        end,
        status: ResolveStatus::Stale,
        start_column: None,
        end_column: None,
    }
}

fn first_unit_column(text: &[u16], offset: usize) -> usize {
    let last_newline = text[..offset]
        .iter()
        .rposition(|unit| *unit == u16::from(b'\n'));
    match last_newline {
        Some(index) => offset - index,
        None => offset + 1,
    }
}

fn find_subslice(haystack: &[u16], needle: &[u16], from: usize) -> Option<usize> {
    if needle.is_empty() || from >= haystack.len() || needle.len() > haystack.len() - from {
        return None;
    }
    let first = needle[0];
    let mut index = from;
    let limit = haystack.len() - needle.len();
    while index <= limit {
        if haystack[index] == first && haystack[index..index + needle.len()] == *needle {
            return Some(index);
        }
        index += 1;
    }
    None
}

fn unique_offset(text: &[u16], snippet: &[u16], symbol: bool) -> Option<usize> {
    let mut first = None;
    let mut cursor = 0usize;
    while let Some(found) = find_subslice(text, snippet, cursor) {
        if symbol && !whole_identifier_at(text, found, &String::from_utf16_lossy(snippet)) {
            cursor = found + 1;
            continue;
        }
        if first.is_some() {
            return None;
        }
        first = Some(found);
        cursor = found + 1;
    }
    first
}

const PYTHON_MULTI_OPERATORS: &[&str] = &[
    "**=", "//=", "<<=", ">>=", "==", "!=", "<=", ">=", ":=", "->", "**", "//", "<<", ">>", "+=",
    "-=", "*=", "/=", "%=", "&=", "^=", "|=", "@=",
];

fn python_layout_range(text: &str, snippet: &str, count: usize) -> Option<RangeResolution> {
    if text.encode_utf16().count() > 1_048_576 || snippet.encode_utf16().count() > 4000 {
        return None;
    }
    let contents = format!("\n{}\n", python_layout(text));
    let key = format!("\n{}\n", python_layout(snippet));
    let first = contents.find(&key)?;
    if contents[first + 1..].contains(&key) {
        return None;
    }
    let start = contents[..first]
        .bytes()
        .filter(|byte| *byte == b'\n')
        .count() as u32
        + 1;
    Some(RangeResolution {
        start,
        end: start + count as u32 - 1,
        status: ResolveStatus::Moved,
        start_column: None,
        end_column: None,
    })
}

fn python_layout(source: &str) -> String {
    let mut multiline: Option<&str> = None;
    let mut output = Vec::new();
    for line in source.split('\n') {
        if let Some(marker) = multiline {
            if line.contains(marker) {
                multiline = None;
            }
            output.push(serde_json::to_string(&[line]).expect("string serialization cannot fail"));
            continue;
        }
        let indent_len = line
            .bytes()
            .take_while(|byte| *byte == b' ' || *byte == b'\t')
            .count();
        let mut tokens = vec![&line[..indent_len]];
        let mut cursor = indent_len;
        let mut raw_line = false;
        while cursor < line.len() {
            let rest = &line[cursor..];
            let first = rest
                .chars()
                .next()
                .expect("cursor is on a character boundary");
            if first == ' ' || first == '\t' {
                cursor += first.len_utf8();
                while cursor < line.len() && matches!(line.as_bytes()[cursor], b' ' | b'\t') {
                    cursor += 1;
                }
                continue;
            }
            if first == '#' {
                break;
            }
            if rest.starts_with("\"\"\"") || rest.starts_with("'''") {
                let marker = &rest[..3];
                if !rest[3..].contains(marker) {
                    multiline = Some(marker);
                }
                raw_line = true;
                break;
            }
            if first == '"' || first == '\'' {
                if let Some(length) = quoted_token_len(rest, first) {
                    tokens.push(&rest[..length]);
                    cursor += length;
                    continue;
                }
                raw_line = true;
                break;
            }
            if first == '$' || first == '_' || first.is_alphabetic() {
                let mut length = first.len_utf8();
                for character in rest[length..].chars() {
                    if is_identifier_continue(character) {
                        length += character.len_utf8();
                    } else {
                        break;
                    }
                }
                tokens.push(&rest[..length]);
                cursor += length;
                continue;
            }
            if first.is_ascii_digit() {
                let bytes = rest.as_bytes();
                let mut length = 1;
                while length < bytes.len() && bytes[length].is_ascii_digit() {
                    length += 1;
                }
                if length + 1 < bytes.len()
                    && bytes[length] == b'.'
                    && bytes[length + 1].is_ascii_digit()
                {
                    length += 2;
                    while length < bytes.len() && bytes[length].is_ascii_digit() {
                        length += 1;
                    }
                }
                tokens.push(&rest[..length]);
                cursor += length;
                continue;
            }
            if let Some(operator) = PYTHON_MULTI_OPERATORS
                .iter()
                .find(|operator| rest.starts_with(**operator))
            {
                tokens.push(&rest[..operator.len()]);
                cursor += operator.len();
                continue;
            }
            if !first.is_whitespace() {
                tokens.push(&rest[..first.len_utf8()]);
            }
            cursor += first.len_utf8();
        }
        if raw_line {
            output.push(serde_json::to_string(&[line]).expect("string serialization cannot fail"));
        } else {
            output.push(serde_json::to_string(&tokens).expect("string serialization cannot fail"));
        }
    }
    output.join("\n")
}

fn quoted_token_len(text: &str, quote: char) -> Option<usize> {
    let mut characters = text[quote.len_utf8()..].char_indices();
    while let Some((offset, character)) = characters.next() {
        if character == '\\' {
            characters.next()?;
        } else if character == quote {
            return Some(quote.len_utf8() + offset + character.len_utf8());
        }
    }
    None
}

fn whole_identifier_at(text: &[u16], offset: usize, name: &str) -> bool {
    let mut name_chars = name.chars();
    let Some(first) = name_chars.next() else {
        return false;
    };
    if !is_identifier_start(first) || !name_chars.all(is_identifier_continue) {
        return false;
    }
    let before = String::from_utf16_lossy(&text[..offset.min(text.len())]);
    if before
        .chars()
        .next_back()
        .is_some_and(is_identifier_continue)
    {
        return false;
    }
    let end = offset
        .saturating_add(name.encode_utf16().count())
        .min(text.len());
    let after = String::from_utf16_lossy(&text[end..]);
    !after.chars().next().is_some_and(is_identifier_continue)
}

pub(crate) fn is_identifier_start(character: char) -> bool {
    matches!(character, '$' | '_') || character.is_alphabetic()
}

pub(crate) fn is_identifier_continue(character: char) -> bool {
    matches!(character, '$' | '_' | '\u{200c}' | '\u{200d}') || character.is_alphanumeric()
}

fn matches_selection_columns(
    lines: &[Vec<u16>],
    start: usize,
    end: usize,
    start_column: usize,
    end_column: usize,
    snippet_lines: &[Vec<u16>],
) -> bool {
    if start == 0 || end > lines.len() || start_column == 0 || end_column == 0 || start > end {
        return false;
    }
    if snippet_lines.is_empty() || snippet_lines.len() > end - start + 1 {
        return false;
    }
    let Some(first) = lines[start - 1].get(start_column - 1..) else {
        return false;
    };
    if snippet_lines.len() == 1 {
        if end != start || end_column < start_column {
            return false;
        }
        let selected = if end_column == 1 {
            first
        } else {
            let length = end_column - start_column;
            if length > first.len() {
                return false;
            }
            &first[..length]
        };
        return selected == snippet_lines[0].as_slice();
    }
    if first != snippet_lines[0].as_slice() {
        return false;
    }
    for index in 1..snippet_lines.len() - 1 {
        if lines[start - 1 + index] != snippet_lines[index] {
            return false;
        }
    }
    let stored_last = String::from_utf16_lossy(snippet_lines.last().unwrap());
    let last = &lines[end - 1];
    if end_column > 1 {
        let Some(prefix) = last.get(..end_column - 1) else {
            return false;
        };
        prefix == snippet_lines.last().unwrap().as_slice()
    } else {
        String::from_utf16_lossy(last).trim() == stored_last.trim()
    }
}

fn verify_columns(content: &str, code: &CodeAnchor, resolution: &RangeResolution) -> ColumnState {
    let (Some(code_start), Some(code_end)) = (code.start_column, code.end_column) else {
        return ColumnState::Absent;
    };
    if resolution.status == ResolveStatus::Stale {
        return ColumnState::Invalid;
    }
    let snippet = normalize_newlines(&code.snippet);
    if snippet.trim().is_empty() {
        return ColumnState::Invalid;
    }
    let normalized = normalize_newlines(content);
    let lines = normalized.split('\n').collect::<Vec<_>>();
    if resolution.start == 0 || resolution.end as usize > lines.len() {
        return ColumnState::Invalid;
    }
    let excerpt = lines[resolution.start as usize - 1..resolution.end as usize].join("\n");
    let excerpt_units = excerpt.encode_utf16().collect::<Vec<_>>();
    let snippet_units = snippet.encode_utf16().collect::<Vec<_>>();
    let last_start = excerpt_units
        .iter()
        .rposition(|unit| *unit == u16::from(b'\n'))
        .map(|index| index + 1)
        .unwrap_or(0);
    let first_end = excerpt_units
        .iter()
        .position(|unit| *unit == u16::from(b'\n'))
        .unwrap_or(excerpt_units.len());
    let mut start_column = resolution.start_column.unwrap_or(code_start);
    let mut end_column = resolution.end_column.unwrap_or(code_end);
    if end_column == 1 {
        end_column = (excerpt_units.len() - last_start + 1) as u32;
    }
    if resolution.status == ResolveStatus::Moved && resolution.start_column.is_none() {
        if let Some(at) = unique_offset(&excerpt_units, &snippet_units, false) {
            start_column = at as u32 + 1;
            end_column = (at + snippet_units.len() - last_start + 1) as u32;
        }
    }
    if start_column < 1
        || start_column as usize > first_end + 1
        || end_column < 1
        || end_column as usize > excerpt_units.len() - last_start + 1
    {
        return ColumnState::Invalid;
    }
    let start = start_column as usize - 1;
    let end = last_start + end_column as usize - 1;
    if end < start || end > excerpt_units.len() || excerpt_units[start..end] != snippet_units {
        return ColumnState::Invalid;
    }
    if excerpt == snippet && code.symbol.as_deref() != Some(snippet.as_str()) {
        return ColumnState::Absent;
    }
    ColumnState::Verified(VerifiedColumns {
        start: start_column,
        end: end_column,
        selection: snippet,
    })
}

pub fn keeps_outside_selection(before: &str, after: &str, columns: &Value) -> bool {
    let Some(start_column) = columns.get("startColumn").and_then(Value::as_u64) else {
        return true;
    };
    let Some(end_column) = columns.get("endColumn").and_then(Value::as_u64) else {
        return true;
    };
    if start_column == 0 || end_column == 0 {
        return false;
    }
    let before_units = before.encode_utf16().collect::<Vec<_>>();
    let after_units = after.encode_utf16().collect::<Vec<_>>();
    let left_end = (start_column as usize - 1).min(before_units.len());
    let last_newline = before_units
        .iter()
        .rposition(|unit| *unit == u16::from(b'\n'));
    let right_start = match last_newline {
        Some(index) => index.saturating_add(end_column as usize),
        None => (end_column as usize).saturating_sub(1),
    };
    if right_start < left_end || right_start > before_units.len() {
        return false;
    }
    let left = &before_units[..left_end];
    let right = &before_units[right_start..];
    if after_units.len() < left.len() + right.len() {
        return false;
    }
    after_units.starts_with(left)
        && after_units.ends_with(right)
        && (before.contains('\n') || !after.contains(['\r', '\n']))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn anchor(path: &str, start: u32, end: u32, snippet: &str) -> CodeAnchor {
        CodeAnchor {
            path: path.to_string(),
            symbol: None,
            language: None,
            start,
            end,
            start_column: None,
            end_column: None,
            snippet: snippet.to_string(),
            hash: String::new(),
        }
    }

    #[test]
    fn python_layout_finds_unique_reformatted_block() {
        let resolution = resolve_code_range(
            "import torch\n\ntotal=call(alpha,beta)  # edited comment\n",
            &anchor("code/train.py", 2, 2, "total = call(alpha, beta)"),
        );
        assert_eq!(resolution.status, ResolveStatus::Moved);
        assert_eq!((resolution.start, resolution.end), (3, 3));
    }

    #[test]
    fn python_layout_never_guesses_ambiguous_protected_or_reindented_text() {
        let duplicate = "total=call(alpha,beta)\ntotal=call(alpha,beta)\n";
        assert_eq!(
            resolve_code_range(
                duplicate,
                &anchor("code/train.py", 1, 1, "total = call(alpha, beta)")
            )
            .status,
            ResolveStatus::Stale
        );
        let quoted = resolve_code_range(
            "label=\"a  b\"\n",
            &anchor("code/train.py", 1, 1, "label = \"a b\""),
        );
        assert_eq!(quoted.status, ResolveStatus::Stale);
        let multiline = resolve_code_range(
            "message = \"\"\"a  b\"\"\"\n",
            &anchor("code/train.py", 1, 1, "message = \"\"\"a b\"\"\""),
        );
        assert_eq!(multiline.status, ResolveStatus::Stale);
        let operators = resolve_code_range(
            "value=left / / right\n",
            &anchor("code/train.py", 1, 1, "value = left // right"),
        );
        assert_eq!(operators.status, ResolveStatus::Stale);
        let indentation = resolve_code_range(
            "  value=1\n",
            &anchor("code/train.py", 1, 1, "    value = 1"),
        );
        assert_eq!(indentation.status, ResolveStatus::Stale);
    }

    #[test]
    fn python_layout_supports_stubs_and_stays_python_only() {
        let stub = resolve_code_range(
            "def run(alpha:int)->None:...\n",
            &anchor("code/api.pyi", 1, 1, "def run(alpha: int) -> None: ..."),
        );
        assert_eq!(stub.status, ResolveStatus::Moved);
        assert_eq!((stub.start, stub.end), (1, 1));
        let script = resolve_code_range(
            "total=call(alpha,beta)\n",
            &anchor("code/train.js", 1, 1, "total = call(alpha, beta)"),
        );
        assert_eq!(script.status, ResolveStatus::Stale);
    }

    #[test]
    fn project_reads_reject_hard_links() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("project");
        fs::create_dir_all(root.join("code")).unwrap();
        let source = root.join("code/train.py");
        fs::write(&source, "steps = 1\n").unwrap();
        fs::hard_link(&source, root.join("code/alias.py")).unwrap();
        let view = ProjectView::new(fs::canonicalize(&root).unwrap());
        let error = view.read_code_source("code/train.py").unwrap_err();
        assert!(
            error.to_string().contains("Hard-linked"),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn opened_file_checks_detect_path_replacement_link_addition_and_truncation() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("train.py");
        fs::write(&source, "steps = 1\n").unwrap();
        let canonical = fs::canonicalize(&source).unwrap();

        let file = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&canonical)
            .unwrap();
        let expected = file_state(&file).unwrap();
        let moved = temp.path().join("moved.py");
        fs::rename(&canonical, &moved).unwrap();
        fs::write(&canonical, "other = 2\n").unwrap();
        let error = read_checked_file(&canonical, &canonical, file, &expected, 1024).unwrap_err();
        assert!(error.to_string().contains("changed"), "{error}");

        let source = moved;
        fs::write(&source, "steps = 1\n").unwrap();
        let canonical = fs::canonicalize(&source).unwrap();
        let file = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&canonical)
            .unwrap();
        let expected = file_state(&file).unwrap();
        fs::hard_link(&canonical, temp.path().join("alias.py")).unwrap();
        let error = read_checked_file(&canonical, &canonical, file, &expected, 1024).unwrap_err();
        assert!(
            error.to_string().contains("Hard-linked") || error.to_string().contains("changed"),
            "{error}"
        );

        fs::remove_file(temp.path().join("alias.py")).unwrap();
        let file = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&canonical)
            .unwrap();
        let expected = file_state(&file).unwrap();
        file.set_len(1).unwrap();
        let error = read_checked_file(&canonical, &canonical, file, &expected, 1024).unwrap_err();
        assert!(error.to_string().contains("changed"), "{error}");
    }
}
