use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use heron_store::sha256_hex;

use crate::error::AppError;
use crate::session::ProjectSession;

pub const WRITING_DIR: &str = "theory";
pub const MAX_WRITING_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_DRAFT_TITLE_BYTES: usize = 128;
pub const MAX_DRAFTS: usize = 5_000;
pub const INVALID_DRAFT_TITLE_MESSAGE: &str = "请填写简短标题，避开路径符号。";
pub const DRAFT_EXISTS_MESSAGE: &str = "同名文档已存在，请更换标题。";
pub const DRAFT_CONFLICT_MESSAGE: &str = "磁盘文件已更改，未覆盖。请先复制草稿，再重新载入。";
pub const WRITING_TOO_LARGE_MESSAGE: &str = "正文超过 2 MiB，请拆分为多份文档。";

const UTF8_BOM: [u8; 3] = [0xEF, 0xBB, 0xBF];
const TEMP_FILE_ATTEMPTS: usize = 64;
static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(1);
static WRITING_SAVE_LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftEntry {
    pub path: String,
    pub title: String,
    pub bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftListing {
    pub entries: Vec<DraftEntry>,
    pub truncated: bool,
}

/// A direct `theory/<title>.md` draft with its exact on-disk UTF-8 bytes.
///
/// `text` omits a UTF-8 BOM but preserves CRLF and Heron markers verbatim.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftDocument {
    pub path: String,
    pub title: String,
    pub text: String,
    pub bytes: Vec<u8>,
    pub sha256: String,
    pub has_bom: bool,
}

impl DraftDocument {
    /// Encodes edited text with the BOM policy of the document that was read.
    pub fn encode_text(&self, text: &str) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(text.len() + usize::from(self.has_bom) * 3);
        if self.has_bom {
            bytes.extend_from_slice(&UTF8_BOM);
        }
        bytes.extend_from_slice(text.as_bytes());
        bytes
    }
}

/// Project-scoped pure Markdown drafts directly under `theory/`.
///
/// Capture the session generation with [`WritingContext::from_session`] and
/// pass the current `ProjectSession::generation()` to every operation so work
/// from an older project generation is rejected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WritingContext {
    root: PathBuf,
    generation: u64,
}

impl WritingContext {
    /// Captures a project root and its session generation for stale-work checks.
    pub fn new(root: &Path, generation: u64) -> Result<Self, AppError> {
        Ok(Self {
            root: canonical_root(root)?,
            generation,
        })
    }

    pub fn from_session(session: &ProjectSession) -> Result<Self, AppError> {
        Self::new(session.root(), session.generation())
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Accepts only the current session generation; an older captured context is stale.
    pub fn accept_generation(&self, current_generation: u64) -> Result<(), AppError> {
        if current_generation == self.generation {
            Ok(())
        } else {
            Err(AppError::StaleGeneration {
                expected: self.generation,
                current: current_generation,
            })
        }
    }

    /// Lists direct regular `theory/*.md` children, skipping hidden and linked entries.
    pub fn list_drafts(&self, current_generation: u64) -> Result<DraftListing, AppError> {
        self.accept_generation(current_generation)?;
        let root = self.current_root()?;
        let Some(theory) = inspect_theory_dir(&root, false)? else {
            return Ok(DraftListing {
                entries: Vec::new(),
                truncated: false,
            });
        };
        let mut entries = Vec::new();
        let mut truncated = false;
        for entry in fs::read_dir(&theory)
            .map_err(|error| AppError::Io(format!("无法读取 theory 目录：{error}")))?
        {
            let entry = match entry {
                Ok(entry) => entry,
                Err(_) => continue,
            };
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            if name.starts_with('.') {
                continue;
            }
            let Some(stem) = markdown_stem(&name) else {
                continue;
            };
            if !is_valid_draft_name(stem) || validate_platform_draft_name(stem).is_err() {
                continue;
            }
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_symlink() || !file_type.is_file() {
                continue;
            }
            let metadata = match fs::symlink_metadata(entry.path()) {
                Ok(metadata) if !is_link_or_reparse(&metadata) && metadata.is_file() => metadata,
                _ => continue,
            };
            if entries.len() >= MAX_DRAFTS {
                truncated = true;
                break;
            }
            entries.push(DraftEntry {
                path: format!("{WRITING_DIR}/{name}"),
                title: stem.to_string(),
                bytes: metadata.len(),
            });
        }
        entries.sort_by(|left, right| {
            left.title
                .to_lowercase()
                .cmp(&right.title.to_lowercase())
                .then_with(|| left.title.cmp(&right.title))
                .then_with(|| left.path.cmp(&right.path))
        });
        Ok(DraftListing { entries, truncated })
    }

    /// Reads a UTF-8 draft up to 2 MiB, preserving raw bytes and markers.
    pub fn read_draft(
        &self,
        current_generation: u64,
        path: &str,
    ) -> Result<DraftDocument, AppError> {
        self.accept_generation(current_generation)?;
        let valid = validate_draft_path(path)?;
        let snapshot = self.snapshot_existing(&valid)?;
        draft_from_bytes(&valid, snapshot.bytes)
    }

    /// Publish a new manuscript without overwriting an existing project file.
    pub fn create_manuscript(&self, generation: u64, text: &str) -> Result<(), AppError> {
        self.accept_generation(generation)?;
        if text.len() > MAX_WRITING_BYTES {
            return Err(too_large());
        }
        let root = self.current_root()?;
        let theory = inspect_theory_dir(&root, true)?
            .ok_or_else(|| AppError::Io("无法创建 theory 目录".into()))?;
        self.publish_new_draft(&root, &theory, &theory.join("main.tex"), text.as_bytes())
    }

    /// Validates a legacy title and exclusively creates `theory/<title>.md`.
    pub fn create_draft(
        &self,
        current_generation: u64,
        title: &str,
        text: &str,
    ) -> Result<DraftDocument, AppError> {
        self.accept_generation(current_generation)?;
        let title = validate_draft_title(title)?;
        validate_platform_draft_name(&title)?;
        if text.len() > MAX_WRITING_BYTES {
            return Err(too_large());
        }
        let bytes = text.as_bytes().to_vec();
        let valid = ValidatedDraftPath {
            path: format!("{WRITING_DIR}/{title}.md"),
            file_name: format!("{title}.md"),
            title,
        };
        let root = self.current_root()?;
        let theory = inspect_theory_dir(&root, true)?
            .ok_or_else(|| AppError::Io("无法创建 theory 目录".to_string()))?;
        let target = theory.join(&valid.file_name);
        self.publish_new_draft(&root, &theory, &target, &bytes)?;
        draft_from_bytes(&valid, bytes)
    }

    /// Replaces an existing draft only when its raw-byte SHA-256 still matches.
    ///
    /// The existing BOM policy is retained; CRLF and Heron markers in `text`
    /// are written verbatim.
    pub fn save_draft(
        &self,
        current_generation: u64,
        path: &str,
        expected_sha256: &str,
        text: &str,
    ) -> Result<DraftDocument, AppError> {
        self.accept_generation(current_generation)?;
        let valid = validate_draft_path(path)?;
        validate_sha256(expected_sha256)?;
        if text.len() > MAX_WRITING_BYTES {
            return Err(too_large());
        }
        let _save_guard = WRITING_SAVE_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let initial = self.snapshot_existing(&valid)?;
        if sha256_hex(&initial.bytes) != expected_sha256 {
            return Err(conflict());
        }
        decode_utf8(&initial.bytes, &valid.path)?;
        let has_bom = initial.bytes.starts_with(&UTF8_BOM);
        let bytes = encode_text(text, has_bom);
        if bytes.len() > MAX_WRITING_BYTES {
            return Err(too_large());
        }
        self.commit_updated_draft(&valid, &initial, expected_sha256, bytes)
    }

    /// Replaces an existing UTF-8 draft with exact bytes after a raw hash check.
    pub fn save_draft_bytes(
        &self,
        current_generation: u64,
        path: &str,
        expected_sha256: &str,
        bytes: &[u8],
    ) -> Result<DraftDocument, AppError> {
        self.accept_generation(current_generation)?;
        let valid = validate_draft_path(path)?;
        validate_sha256(expected_sha256)?;
        if bytes.len() > MAX_WRITING_BYTES {
            return Err(too_large());
        }
        decode_utf8(bytes, &valid.path)?;
        let _save_guard = WRITING_SAVE_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let initial = self.snapshot_existing(&valid)?;
        if sha256_hex(&initial.bytes) != expected_sha256 {
            return Err(conflict());
        }
        decode_utf8(&initial.bytes, &valid.path)?;
        self.commit_updated_draft(&valid, &initial, expected_sha256, bytes.to_vec())
    }

    /// Writes clean Markdown to a new `theory/<export_title>.md` file.
    ///
    /// Top-level Heron metadata markers are removed while fenced examples are
    /// kept. The source Markdown and any `.refs.json` sidecars are never changed.
    pub fn export_draft(
        &self,
        current_generation: u64,
        source_path: &str,
        export_title: &str,
    ) -> Result<DraftDocument, AppError> {
        self.accept_generation(current_generation)?;
        let source = validate_draft_path(source_path)?;
        let title = validate_draft_title(export_title)?;
        validate_platform_draft_name(&title)?;
        let source_document = self.read_draft(current_generation, &source.path)?;
        let bytes = clean_markdown(&source_document.text).into_bytes();
        if bytes.len() > MAX_WRITING_BYTES {
            return Err(too_large());
        }
        let valid = ValidatedDraftPath {
            path: format!("{WRITING_DIR}/{title}.md"),
            file_name: format!("{title}.md"),
            title,
        };
        let root = self.current_root()?;
        let theory = inspect_theory_dir(&root, true)?
            .ok_or_else(|| AppError::Io("无法创建 theory 目录".to_string()))?;
        let target = theory.join(&valid.file_name);
        self.publish_new_draft(&root, &theory, &target, &bytes)?;
        draft_from_bytes(&valid, bytes)
    }

    fn commit_updated_draft(
        &self,
        valid: &ValidatedDraftPath,
        initial: &DraftSnapshot,
        expected_sha256: &str,
        bytes: Vec<u8>,
    ) -> Result<DraftDocument, AppError> {
        if bytes == initial.bytes {
            return draft_from_bytes(valid, bytes);
        }
        let root = self.current_root()?;
        let theory = inspect_theory_dir(&root, false)?
            .ok_or_else(|| AppError::Io(format!("无法打开 {}：theory 目录不存在", valid.path)))?;
        if theory != initial.theory {
            return Err(conflict());
        }
        let temp = write_temp(&theory, &bytes, Some(initial.metadata.permissions()))?;
        let result = (|| {
            let current = self.snapshot_existing(valid)?;
            if current.theory != initial.theory || current.target != initial.target {
                return Err(conflict());
            }
            if sha256_hex(&current.bytes) != expected_sha256 {
                return Err(conflict());
            }
            replace_regular_file(&temp, &current.target, &current.theory)
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temp);
        }
        result?;
        draft_from_bytes(valid, bytes)
    }

    fn publish_new_draft(
        &self,
        root: &Path,
        theory: &Path,
        target: &Path,
        bytes: &[u8],
    ) -> Result<(), AppError> {
        ensure_target_absent(target)?;
        let current_theory = inspect_theory_dir(root, false)?
            .ok_or_else(|| AppError::Io("theory 目录不存在".to_string()))?;
        if current_theory != theory {
            return Err(AppError::Validation(
                "theory 目录在保存前发生变化，请重试。".to_string(),
            ));
        }
        let temp = write_temp(&current_theory, bytes, None)?;
        let result = (|| {
            let current_theory = inspect_theory_dir(root, false)?
                .ok_or_else(|| AppError::Io("theory 目录不存在".to_string()))?;
            if current_theory != theory {
                return Err(AppError::Validation(
                    "theory 目录在保存前发生变化，请重试。".to_string(),
                ));
            }
            publish_new_file(&temp, target)
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temp);
        }
        result
    }

    fn snapshot_existing(&self, valid: &ValidatedDraftPath) -> Result<DraftSnapshot, AppError> {
        let root = self.current_root()?;
        let theory = inspect_theory_dir(&root, false)?
            .ok_or_else(|| AppError::Io(format!("无法打开 {}：theory 目录不存在", valid.path)))?;
        let target = theory.join(&valid.file_name);
        let (bytes, metadata) = read_regular_file(&target, &theory, &valid.path)?;
        Ok(DraftSnapshot {
            theory,
            target,
            bytes,
            metadata,
        })
    }

    fn current_root(&self) -> Result<PathBuf, AppError> {
        let root = canonical_root(&self.root)?;
        if root != self.root {
            return Err(AppError::Validation(
                "项目目录已发生变化，请重新打开项目。".to_string(),
            ));
        }
        Ok(root)
    }
}

/// Validates a legacy draft title and returns its normalized name.
pub fn validate_draft_title(title: &str) -> Result<String, AppError> {
    let trimmed = trim_title(title);
    let name = strip_markdown_suffix(trimmed).unwrap_or(trimmed);
    let name = trim_title(name);
    if !is_valid_draft_name(name) {
        return Err(AppError::Validation(
            INVALID_DRAFT_TITLE_MESSAGE.to_string(),
        ));
    }
    Ok(name.to_string())
}

/// Maps a legacy draft title to `theory/<title>.md`.
pub fn draft_path(title: &str) -> Result<String, AppError> {
    Ok(format!("{WRITING_DIR}/{}.md", validate_draft_title(title)?))
}

/// Removes top-level Heron markers outside code fences without normalizing line endings.
pub fn clean_markdown(source: &str) -> String {
    if source.is_empty() {
        return String::new();
    }
    let lines = source_lines(source);
    let literal = literal_line_flags(&lines);
    let mut output = String::with_capacity(source.len());
    for (index, line) in lines.iter().enumerate() {
        let drop_line = if index == 0 && line.terminated_by_lf && is_refs_marker(line.content) {
            true
        } else {
            !literal[index] && line.terminated_by_lf && is_block_marker(line.content)
        };
        if !drop_line {
            output.push_str(&source[line.start..line.end]);
        }
    }
    output
}

struct ValidatedDraftPath {
    path: String,
    file_name: String,
    title: String,
}

struct DraftSnapshot {
    theory: PathBuf,
    target: PathBuf,
    bytes: Vec<u8>,
    metadata: fs::Metadata,
}

#[derive(Clone, Copy)]
struct SourceLine<'a> {
    start: usize,
    end: usize,
    content: &'a str,
    terminated_by_lf: bool,
}

fn canonical_root(root: &Path) -> Result<PathBuf, AppError> {
    let canonical = fs::canonicalize(root)
        .map_err(|error| AppError::Io(format!("无法解析项目目录：{error}")))?;
    if !canonical.is_dir() {
        return Err(AppError::Validation("项目路径不是目录".to_string()));
    }
    Ok(canonical)
}

fn inspect_theory_dir(root: &Path, create: bool) -> Result<Option<PathBuf>, AppError> {
    let theory = root.join(WRITING_DIR);
    match fs::symlink_metadata(&theory) {
        Ok(metadata) => Ok(Some(validate_theory_directory(root, &theory, &metadata)?)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            if !create {
                return Ok(None);
            }
            match fs::create_dir(&theory) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => {
                    return Err(AppError::Io(format!("无法创建 theory 目录：{error}")));
                }
            }
            let metadata = fs::symlink_metadata(&theory)
                .map_err(|error| AppError::Io(format!("无法检查 theory 目录：{error}")))?;
            Ok(Some(validate_theory_directory(root, &theory, &metadata)?))
        }
        Err(error) => Err(AppError::Io(format!("无法检查 theory 目录：{error}"))),
    }
}

fn validate_theory_directory(
    root: &Path,
    theory: &Path,
    metadata: &fs::Metadata,
) -> Result<PathBuf, AppError> {
    if is_link_or_reparse(metadata) {
        return Err(AppError::Validation(
            "theory 目录不能是符号链接或重解析点".to_string(),
        ));
    }
    if !metadata.is_dir() {
        return Err(AppError::Validation("theory 不是目录".to_string()));
    }
    let canonical = fs::canonicalize(theory)
        .map_err(|error| AppError::Io(format!("无法解析 theory 目录：{error}")))?;
    if canonical.parent() != Some(root) {
        return Err(AppError::Validation(
            "theory 目录越出了项目目录".to_string(),
        ));
    }
    #[cfg(unix)]
    if canonical != theory {
        return Err(AppError::Validation(
            "theory 目录不能重定向到其他位置".to_string(),
        ));
    }
    #[cfg(windows)]
    {
        let expected_name = theory.file_name().and_then(|name| name.to_str());
        let actual_name = canonical.file_name().and_then(|name| name.to_str());
        if !matches!(
            (expected_name, actual_name),
            (Some(expected), Some(actual)) if expected.eq_ignore_ascii_case(actual)
        ) {
            return Err(AppError::Validation(
                "theory 目录不能重定向到其他位置".to_string(),
            ));
        }
    }
    let final_metadata = fs::symlink_metadata(theory)
        .map_err(|error| AppError::Io(format!("无法检查 theory 目录：{error}")))?;
    if is_link_or_reparse(&final_metadata) || !final_metadata.is_dir() {
        return Err(AppError::Validation(
            "theory 目录不能是符号链接或重解析点".to_string(),
        ));
    }
    let final_canonical = fs::canonicalize(theory)
        .map_err(|error| AppError::Io(format!("无法解析 theory 目录：{error}")))?;
    if final_canonical != canonical {
        return Err(AppError::Validation(
            "theory 目录在访问时发生变化，请重试。".to_string(),
        ));
    }
    Ok(canonical)
}

fn read_regular_file(
    target: &Path,
    theory: &Path,
    display_path: &str,
) -> Result<(Vec<u8>, fs::Metadata), AppError> {
    let initial = fs::symlink_metadata(target)
        .map_err(|error| AppError::Io(format!("无法打开 {display_path}：{error}")))?;
    if is_link_or_reparse(&initial) {
        return Err(AppError::Validation(format!(
            "拒绝访问符号链接文稿：{display_path}"
        )));
    }
    if !initial.is_file() {
        return Err(AppError::Validation(format!(
            "文稿不是普通文件：{display_path}"
        )));
    }
    if initial.len() > MAX_WRITING_BYTES as u64 {
        return Err(too_large());
    }
    let canonical = fs::canonicalize(target)
        .map_err(|error| AppError::Io(format!("无法解析 {display_path}：{error}")))?;
    if canonical.parent() != Some(theory) {
        return Err(AppError::Validation(format!(
            "文稿路径越出了 theory 目录：{display_path}"
        )));
    }
    let file = File::open(&canonical)
        .map_err(|error| AppError::Io(format!("无法打开 {display_path}：{error}")))?;
    let opened = file
        .metadata()
        .map_err(|error| AppError::Io(format!("无法检查 {display_path}：{error}")))?;
    if !opened.is_file() {
        return Err(AppError::Validation(format!(
            "文稿不是普通文件：{display_path}"
        )));
    }
    if opened.len() > MAX_WRITING_BYTES as u64 {
        return Err(too_large());
    }
    let mut bytes = Vec::new();
    (&file)
        .take((MAX_WRITING_BYTES as u64) + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| AppError::Io(format!("无法读取 {display_path}：{error}")))?;
    if bytes.len() > MAX_WRITING_BYTES {
        return Err(too_large());
    }
    let after = file
        .metadata()
        .map_err(|error| AppError::Io(format!("无法检查 {display_path}：{error}")))?;
    if !after.is_file() || after.len() != bytes.len() as u64 {
        return Err(AppError::Validation(
            "文稿在读取时发生了变化，请重试。".to_string(),
        ));
    }
    let final_metadata = fs::symlink_metadata(target)
        .map_err(|_| AppError::Validation("文稿在读取时发生了变化，请重试。".to_string()))?;
    if is_link_or_reparse(&final_metadata) || !final_metadata.is_file() {
        return Err(AppError::Validation(
            "文稿在读取时发生了变化，请重试。".to_string(),
        ));
    }
    let final_canonical = fs::canonicalize(target)
        .map_err(|_| AppError::Validation("文稿在读取时发生了变化，请重试。".to_string()))?;
    if final_canonical != canonical || !same_file_at_path(target, &file) {
        return Err(AppError::Validation(
            "文稿在读取时发生了变化，请重试。".to_string(),
        ));
    }
    Ok((bytes, final_metadata))
}

fn same_file_at_path(path: &Path, file: &File) -> bool {
    let Ok(other) = File::open(path) else {
        return false;
    };
    if !other.metadata().is_ok_and(|metadata| metadata.is_file()) {
        return false;
    }
    match (
        heron_exec::file_identity(file),
        heron_exec::file_identity(&other),
    ) {
        (Some(left), Some(right)) => left == right,
        _ => false,
    }
}

fn draft_from_bytes(valid: &ValidatedDraftPath, bytes: Vec<u8>) -> Result<DraftDocument, AppError> {
    let (text, has_bom) = decode_utf8(&bytes, &valid.path)?;
    let sha256 = sha256_hex(&bytes);
    Ok(DraftDocument {
        path: valid.path.clone(),
        title: valid.title.clone(),
        text: text.to_string(),
        bytes,
        sha256,
        has_bom,
    })
}

fn decode_utf8<'a>(bytes: &'a [u8], path: &str) -> Result<(&'a str, bool), AppError> {
    let (body, has_bom) = if let Some(body) = bytes.strip_prefix(&UTF8_BOM) {
        (body, true)
    } else {
        (bytes, false)
    };
    let text = std::str::from_utf8(body)
        .map_err(|_| AppError::Validation(format!("文稿不是有效的 UTF-8：{path}")))?;
    Ok((text, has_bom))
}

fn encode_text(text: &str, has_bom: bool) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(text.len() + usize::from(has_bom) * 3);
    if has_bom {
        bytes.extend_from_slice(&UTF8_BOM);
    }
    bytes.extend_from_slice(text.as_bytes());
    bytes
}

fn validate_draft_path(path: &str) -> Result<ValidatedDraftPath, AppError> {
    let Some(file_name) = path.strip_prefix("theory/") else {
        return Err(invalid_path(path));
    };
    if file_name.is_empty() || file_name.contains('/') || file_name.contains('\\') {
        return Err(invalid_path(path));
    }
    let Some(stem) = markdown_stem(file_name) else {
        return Err(invalid_path(path));
    };
    if !is_valid_draft_name(stem) {
        return Err(invalid_path(path));
    }
    validate_platform_draft_name(stem)?;
    Ok(ValidatedDraftPath {
        path: format!("{WRITING_DIR}/{file_name}"),
        file_name: file_name.to_string(),
        title: stem.to_string(),
    })
}

fn invalid_path(path: &str) -> AppError {
    AppError::Validation(format!("不安全的文稿路径：{path}"))
}

fn trim_title(value: &str) -> &str {
    value.trim_matches(|character: char| character.is_whitespace() || character == '\u{feff}')
}

fn is_valid_draft_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_DRAFT_TITLE_BYTES
        && !name.starts_with('.')
        && !name.ends_with('.')
        && !name.chars().any(is_forbidden_draft_char)
}

fn is_forbidden_draft_char(character: char) -> bool {
    matches!(
        character,
        '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\u{0000}'..='\u{001f}'
    )
}

fn markdown_stem(file_name: &str) -> Option<&str> {
    if file_name.len() < 3 {
        return None;
    }
    if !file_name.as_bytes()[file_name.len() - 3..].eq_ignore_ascii_case(b".md") {
        return None;
    }
    file_name.get(..file_name.len() - 3)
}

fn strip_markdown_suffix(value: &str) -> Option<&str> {
    if value.len() < 3 {
        return None;
    }
    if !value.as_bytes()[value.len() - 3..].eq_ignore_ascii_case(b".md") {
        return None;
    }
    value.get(..value.len() - 3)
}

#[cfg(windows)]
fn validate_platform_draft_name(name: &str) -> Result<(), AppError> {
    let base = name
        .split('.')
        .next()
        .unwrap_or(name)
        .trim_end_matches([' ', '.']);
    let upper = base.to_ascii_uppercase();
    let reserved = matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (upper.len() == 4
            && (upper.starts_with("COM") || upper.starts_with("LPT"))
            && matches!(upper.as_bytes()[3], b'1'..=b'9'));
    if reserved || name.ends_with([' ', '.']) {
        return Err(AppError::Validation(
            INVALID_DRAFT_TITLE_MESSAGE.to_string(),
        ));
    }
    Ok(())
}

#[cfg(not(windows))]
fn validate_platform_draft_name(_name: &str) -> Result<(), AppError> {
    Ok(())
}

fn validate_sha256(digest: &str) -> Result<(), AppError> {
    if digest.len() == 64
        && digest
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    {
        Ok(())
    } else {
        Err(AppError::Validation("预期文稿哈希格式无效。".to_string()))
    }
}

fn ensure_target_absent(target: &Path) -> Result<(), AppError> {
    match fs::symlink_metadata(target) {
        Ok(_) => Err(exists()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(AppError::Io(format!("无法检查目标文稿：{error}"))),
    }
}

fn write_temp(
    directory: &Path,
    bytes: &[u8],
    permissions: Option<fs::Permissions>,
) -> Result<PathBuf, AppError> {
    for _ in 0..TEMP_FILE_ATTEMPTS {
        let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or_default();
        let candidate = directory.join(format!(
            ".heron-writing-{}-{stamp}-{sequence}.tmp",
            std::process::id()
        ));
        let mut file = match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => {
                return Err(AppError::Io(format!("无法创建文稿临时文件：{error}")));
            }
        };
        let written = file.write_all(bytes).and_then(|_| file.sync_all());
        drop(file);
        if let Err(error) = written {
            let _ = fs::remove_file(&candidate);
            return Err(AppError::Io(format!("无法写入文稿临时文件：{error}")));
        }
        if let Some(permissions) = permissions {
            if let Err(error) = fs::set_permissions(&candidate, permissions) {
                let _ = fs::remove_file(&candidate);
                return Err(AppError::Io(format!("无法保留文稿权限：{error}")));
            }
        }
        return Ok(candidate);
    }
    Err(AppError::Io("无法创建唯一的文稿临时文件".to_string()))
}

fn publish_new_file(temp: &Path, target: &Path) -> Result<(), AppError> {
    match fs::hard_link(temp, target) {
        Ok(()) => {
            let _ = fs::remove_file(temp);
            Ok(())
        }
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Err(exists()),
        Err(link_error) => {
            if fs::symlink_metadata(target).is_ok() {
                return Err(exists());
            }
            let mut source = File::open(temp)
                .map_err(|error| AppError::Io(format!("无法读取文稿临时文件：{error}")))?;
            let mut target_file = match OpenOptions::new().write(true).create_new(true).open(target)
            {
                Ok(file) => file,
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                    return Err(exists());
                }
                Err(error) => {
                    return Err(AppError::Io(format!(
                        "无法创建文稿（硬链接失败：{link_error}）：{error}"
                    )));
                }
            };
            let result =
                std::io::copy(&mut source, &mut target_file).and_then(|_| target_file.sync_all());
            drop(source);
            drop(target_file);
            if let Err(error) = result {
                let _ = fs::remove_file(target);
                return Err(AppError::Io(format!("无法写入文稿：{error}")));
            }
            let _ = fs::remove_file(temp);
            Ok(())
        }
    }
}

fn replace_regular_file(temp: &Path, target: &Path, theory: &Path) -> Result<(), AppError> {
    let metadata = fs::symlink_metadata(target).map_err(|_| conflict())?;
    if is_link_or_reparse(&metadata) || !metadata.is_file() {
        return Err(conflict());
    }
    let canonical = fs::canonicalize(target).map_err(|_| conflict())?;
    if canonical.parent() != Some(theory) {
        return Err(conflict());
    }
    replace_path(temp, target).map_err(|error| AppError::Io(format!("无法保存文稿：{error}")))
}

#[cfg(not(windows))]
fn replace_path(source: &Path, target: &Path) -> std::io::Result<()> {
    fs::rename(source, target)
}

#[cfg(windows)]
fn replace_path(source: &Path, target: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;

    #[link(name = "kernel32")]
    extern "system" {
        fn MoveFileExW(existing: *const u16, new: *const u16, flags: u32) -> i32;
    }

    const MOVEFILE_REPLACE_EXISTING: u32 = 0x0000_0001;
    const MOVEFILE_WRITE_THROUGH: u32 = 0x0000_0008;

    let source_wide: Vec<u16> = source
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let target_wide: Vec<u16> = target
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut attempt = 0u32;
    loop {
        // SAFETY: both paths are null-terminated UTF-16 buffers that live for the call.
        let moved = unsafe {
            MoveFileExW(
                source_wide.as_ptr(),
                target_wide.as_ptr(),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        };
        if moved != 0 {
            return Ok(());
        }
        let error = std::io::Error::last_os_error();
        let retryable = error.kind() == std::io::ErrorKind::PermissionDenied
            || matches!(error.raw_os_error(), Some(32 | 33));
        if !retryable || attempt >= 2 {
            return Err(error);
        }
        attempt += 1;
        std::thread::sleep(std::time::Duration::from_millis(30));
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
        metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    {
        false
    }
}

fn source_lines(source: &str) -> Vec<SourceLine<'_>> {
    let bytes = source.as_bytes();
    let mut lines = Vec::new();
    let mut start = 0usize;
    let mut index = 0usize;
    while index < bytes.len() {
        match bytes[index] {
            b'\n' => {
                lines.push(SourceLine {
                    start,
                    end: index + 1,
                    content: &source[start..index],
                    terminated_by_lf: true,
                });
                start = index + 1;
                index += 1;
            }
            b'\r' => {
                let end = if index + 1 < bytes.len() && bytes[index + 1] == b'\n' {
                    index + 2
                } else {
                    index + 1
                };
                lines.push(SourceLine {
                    start,
                    end,
                    content: &source[start..index],
                    terminated_by_lf: end == index + 2,
                });
                start = end;
                index = end;
            }
            _ => index += 1,
        }
    }
    if start < bytes.len() {
        lines.push(SourceLine {
            start,
            end: bytes.len(),
            content: &source[start..],
            terminated_by_lf: false,
        });
    }
    lines
}

fn literal_line_flags(lines: &[SourceLine<'_>]) -> Vec<bool> {
    let mut flags = vec![false; lines.len()];
    let mut fence: Option<(u8, usize)> = None;
    for (index, line) in lines.iter().enumerate() {
        if let Some((character, length)) = fence {
            flags[index] = true;
            if let Some((closing_character, closing_length, rest)) = fence_prefix(line.content) {
                if closing_character == character
                    && closing_length >= length
                    && rest.trim().is_empty()
                {
                    fence = None;
                }
            }
        } else if let Some((character, length, rest)) = fence_prefix(line.content) {
            if !(character == b'`' && rest.contains('`')) {
                flags[index] = true;
                fence = Some((character, length));
            }
        }
    }
    flags
}

fn fence_prefix(line: &str) -> Option<(u8, usize, &str)> {
    let bytes = line.as_bytes();
    let spaces = bytes.iter().take_while(|byte| **byte == b' ').count();
    if spaces > 3 || spaces >= bytes.len() {
        return None;
    }
    let character = bytes[spaces];
    if character != b'`' && character != b'~' {
        return None;
    }
    let length = bytes[spaces..]
        .iter()
        .take_while(|byte| **byte == character)
        .count();
    if length < 3 {
        return None;
    }
    let rest = line.get(spaces + length..)?;
    Some((character, length, rest))
}

fn is_refs_marker(line: &str) -> bool {
    let Some(hash) = line
        .strip_prefix("<!-- heron:refs ")
        .and_then(|rest| rest.strip_suffix(" -->"))
    else {
        return false;
    };
    hash.len() == 64 && hash.bytes().all(is_lower_hex)
}

fn is_block_marker(line: &str) -> bool {
    let Some(id) = line
        .strip_prefix("<!-- heron:block ")
        .and_then(|rest| rest.strip_suffix(" -->"))
    else {
        return false;
    };
    let bytes = id.as_bytes();
    if bytes.len() != 36 {
        return false;
    }
    bytes.iter().enumerate().all(|(index, byte)| {
        if matches!(index, 8 | 13 | 18 | 23) {
            *byte == b'-'
        } else {
            is_lower_hex(*byte)
        }
    })
}

fn is_lower_hex(byte: u8) -> bool {
    matches!(byte, b'0'..=b'9' | b'a'..=b'f')
}

fn too_large() -> AppError {
    AppError::Validation(WRITING_TOO_LARGE_MESSAGE.to_string())
}

fn exists() -> AppError {
    AppError::Validation(DRAFT_EXISTS_MESSAGE.to_string())
}

fn conflict() -> AppError {
    AppError::Validation(DRAFT_CONFLICT_MESSAGE.to_string())
}
