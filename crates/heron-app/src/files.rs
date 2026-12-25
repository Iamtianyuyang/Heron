use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use encoding_rs::{Encoding, UTF_8};
use heron_domain::paths::relative_path;

use crate::error::AppError;
use crate::snapshots::resolve_regular_file;

mod directory;
pub use directory::{list_directory, DirectoryContext, DirectoryCursor, DirectoryPage};

pub const MAX_TEXT_BYTES: u64 = 16 * 1024 * 1024;
pub const MAX_DIRECTORY_ENTRIES: usize = 5_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeEntry {
    pub path: String,
    pub name: String,
    pub is_dir: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirectoryListing {
    pub entries: Vec<TreeEntry>,
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextDocument {
    pub path: String,
    pub text: String,
    pub encoding: String,
    pub bytes: u64,
}

fn canonical_root(root: &Path) -> Result<PathBuf, AppError> {
    if crate::snapshots::is_link_or_reparse(&fs::symlink_metadata(root)?) {
        return Err(AppError::Validation("项目根目录已重定向。".into()));
    }
    let canonical = fs::canonicalize(root)
        .map_err(|error| AppError::Io(format!("cannot resolve project root: {error}")))?;
    if !canonical.is_dir() {
        return Err(AppError::Validation(format!(
            "项目路径不是目录：{}",
            canonical.display()
        )));
    }
    Ok(canonical)
}

fn read_text_bytes(root: &Path, relative: &str) -> Result<(String, Vec<u8>), AppError> {
    let canonical = canonical_root(root)?;
    let (resolved, metadata) = resolve_regular_file(&canonical, relative)?;
    if metadata.len() > MAX_TEXT_BYTES {
        return Err(AppError::Validation(format!(
            "文件超过 16 MiB 上限，未打开：{relative}"
        )));
    }
    let file = fs::File::open(&resolved)?;
    let mut bytes = Vec::new();
    file.take(MAX_TEXT_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_TEXT_BYTES {
        return Err(AppError::Validation(format!(
            "文件超过 16 MiB 上限，未打开：{relative}"
        )));
    }
    Ok((relative_path(&canonical, &resolved), bytes))
}

pub fn read_text_file(root: &Path, relative: &str) -> Result<TextDocument, AppError> {
    let (path, bytes) = read_text_bytes(root, relative)?;
    let (text, encoding) = decode_text(&bytes)?;
    Ok(TextDocument {
        path,
        text,
        encoding: encoding.to_string(),
        bytes: bytes.len() as u64,
    })
}

pub(crate) fn read_source_text(root: &Path, relative: &str) -> Result<String, AppError> {
    let (_, bytes) = read_text_bytes(root, relative)?;
    decode_source_text(&bytes)
}

pub(crate) fn decode_source_text(bytes: &[u8]) -> Result<String, AppError> {
    let Some((encoding, bom_len)) = Encoding::for_bom(bytes) else {
        return decode_text(bytes).map(|(text, _)| text);
    };
    let (text, had_errors) = encoding.decode_without_bom_handling(&bytes[bom_len..]);
    if had_errors || (std::ptr::eq(encoding, UTF_8) && bytes.contains(&0)) {
        return Err(AppError::Validation(
            "源码编码无效，请重新打开核对。".into(),
        ));
    }
    Ok(text.into_owned())
}

pub(crate) fn decode_text(bytes: &[u8]) -> Result<(String, &'static str), AppError> {
    if bytes.starts_with(&[0xFF, 0xFE]) {
        let (decoded, _, had_errors) = encoding_rs::UTF_16LE.decode(&bytes[2..]);
        if !had_errors {
            return Ok((decoded.into_owned(), "utf-16le"));
        }
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        let (decoded, _, had_errors) = encoding_rs::UTF_16BE.decode(&bytes[2..]);
        if !had_errors {
            return Ok((decoded.into_owned(), "utf-16be"));
        }
    }
    if !bytes.contains(&0) {
        if let Ok(text) = std::str::from_utf8(bytes) {
            return Ok((text.to_string(), "utf-8"));
        }
        let (decoded, _, had_errors) = encoding_rs::GBK.decode(bytes);
        if !had_errors {
            return Ok((decoded.into_owned(), "gbk"));
        }
    }
    Err(AppError::Validation(
        "文件不是受支持的文本编码（UTF-8、UTF-16 或 GBK）".to_string(),
    ))
}
