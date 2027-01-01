use std::fs;
use std::fs::File;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use encoding_rs::{Encoding, UTF_8};
use heron_domain::paths::relative_path;

use heron_domain::paths::decode_relative_path;
use heron_domain::AppError;
use heron_exec::{file_link_count, is_link_or_reparse, read_at_most};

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
    if heron_exec::is_link_or_reparse(&fs::symlink_metadata(root)?) {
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

pub(crate) fn resolve_regular_file(
    root: &Path,
    path: &str,
) -> Result<(PathBuf, fs::Metadata), AppError> {
    let decoded = decode_relative_path(path)
        .ok_or_else(|| AppError::Validation("不安全的项目路径。".to_string()))?;
    if !decoded
        .components()
        .all(|component| matches!(component, Component::Normal(_)))
    {
        return Err(AppError::Validation("不安全的项目路径。".to_string()));
    }
    let mut current = root.to_path_buf();
    let components = decoded.components().collect::<Vec<_>>();
    let (file_name, parents) = components
        .split_last()
        .ok_or_else(|| AppError::Validation("不安全的项目路径。".to_string()))?;
    for component in parents {
        let Component::Normal(part) = component else {
            return Err(AppError::Validation("不安全的项目路径。".to_string()));
        };
        current.push(part);
        let metadata = fs::symlink_metadata(&current)
            .map_err(|error| AppError::Io(format!("无法检查目标父目录：{error}")))?;
        if is_link_or_reparse(&metadata) || !metadata.is_dir() {
            return Err(AppError::Validation(
                "拒绝写入符号链接或重解析点目录。".to_string(),
            ));
        }
        let canonical = fs::canonicalize(&current)
            .map_err(|error| AppError::Io(format!("无法解析目标父目录：{error}")))?;
        if canonical != current || !canonical.starts_with(root) {
            return Err(AppError::Validation(
                "目标父目录在写入前发生变化。".to_string(),
            ));
        }
    }
    let Component::Normal(part) = file_name else {
        return Err(AppError::Validation("不安全的项目路径。".to_string()));
    };
    current.push(part);
    let metadata = fs::symlink_metadata(&current)
        .map_err(|error| AppError::Io(format!("无法检查目标文件：{error}")))?;
    if is_link_or_reparse(&metadata) || !metadata.is_file() {
        return Err(AppError::Validation(
            "目标文件不是普通文件或已被重定向。".to_string(),
        ));
    }
    let canonical = fs::canonicalize(&current)
        .map_err(|error| AppError::Io(format!("无法解析目标文件：{error}")))?;
    if canonical != current
        || !canonical.starts_with(root)
        || relative_path(root, &canonical) != path
    {
        return Err(AppError::Validation(
            "目标文件在写入前发生变化。".to_string(),
        ));
    }
    Ok((canonical, metadata))
}

pub(crate) fn read_regular_bytes(root: &Path, path: &str, limit: u64) -> Result<Vec<u8>, AppError> {
    resolve_regular_file(root, path)?;
    let file_path = root.join(
        decode_relative_path(path)
            .ok_or_else(|| AppError::Validation("不安全的项目路径。".to_string()))?,
    );
    let file = File::open(&file_path)
        .map_err(|error| AppError::Io(format!("无法读取 {path}：{error}")))?;
    let metadata = file
        .metadata()
        .map_err(|error| AppError::Io(format!("无法读取 {path}：{error}")))?;
    if !metadata.is_file() || file_link_count(&file) != Some(1) {
        return Err(AppError::Validation(format!("{path} 不是独立的普通文件。")));
    }
    let bytes = read_at_most(file, limit as usize)
        .map_err(|error| AppError::Io(format!("无法读取 {path}：{error}")))?;
    if bytes.len() as u64 > limit {
        return Err(AppError::Validation(format!(
            "{path} 超过 {} MiB 上限。",
            limit / (1024 * 1024)
        )));
    }
    Ok(bytes)
}
