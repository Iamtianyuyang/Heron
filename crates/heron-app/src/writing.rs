use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use heron_store::sha256_hex;

use heron_domain::AppError;
use heron_exec::is_link_or_reparse;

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
/// Capture the session generation with `WritingContext::from_session` and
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

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Accepts only the current session generation; an older captured context is stale.
    pub fn accept_generation(&self, current_generation: u64) -> Result<(), AppError> {
        heron_domain::accept_generation(self.generation, current_generation)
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

fn too_large() -> AppError {
    AppError::Validation(WRITING_TOO_LARGE_MESSAGE.to_string())
}

fn exists() -> AppError {
    AppError::Validation(DRAFT_EXISTS_MESSAGE.to_string())
}

fn conflict() -> AppError {
    AppError::Validation(DRAFT_CONFLICT_MESSAGE.to_string())
}

mod fsio;
mod markdown;

use fsio::*;
pub use markdown::clean_markdown;
