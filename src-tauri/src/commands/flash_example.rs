//! Bundled FlashAttention paper + official-source example.
//!
//! The 943-file repository, paper PDF and pre-validated annotations are kept
//! in one compressed archive so a packaged app can create the example without
//! carrying every file through `include_str!`. On first use the archive is
//! expanded into an ordinary editable local project, exactly like other
//! projects.
use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use flate2::read::GzDecoder;

use super::project::{self, ProjectView};
use crate::state::AppState;

const BUNDLE: &[u8] = include_bytes!("../../resources/flash-attention-example.bin.gz");
const MAGIC: &[u8; 8] = b"HERONEX1";
const MARKER: &str = ".heron-flash-attention-example";
const ROOT_NAME: &str = "flash-attention-example";
const MAX_EXPANDED_BYTES: usize = 64 * 1024 * 1024;
const MAX_FILES: usize = 20_000;
const MAX_PATH_BYTES: usize = 1024;
const MAX_FILE_BYTES: usize = 32 * 1024 * 1024;

pub(super) fn open(state: &AppState) -> Result<ProjectView, String> {
    let data = state.data_dir.canonicalize().map_err(io_error)?;
    let root = data.join(ROOT_NAME);
    if !root.try_exists().map_err(io_error)? {
        // Publish only a complete project. A failed extraction leaves no
        // partial directory at the final path.
        let stage = tempfile::tempdir_in(&data).map_err(io_error)?;
        extract(stage.path())?;
        fs::write(stage.path().join(MARKER), "1").map_err(io_error)?;
        fs::rename(stage.path(), &root).map_err(io_error)?;
    }
    let marker = root.join(MARKER);
    if root.canonicalize().map_err(io_error)? != root
        || !fs::symlink_metadata(&marker).is_ok_and(|info| info.is_file() && info.len() == 1)
        || !fs::read(&marker).is_ok_and(|bytes| bytes == b"1")
        || !regular_file(&root.join("project.yaml"))
        || !regular_file(&root.join("theory/links.yaml"))
    {
        return Err(format!(
            "FlashAttention 示例目录已被占用或不完整。请先将该目录移到别处再试。{}",
            root.display()
        ));
    }
    project::open_at(state, &root)
}

fn extract(dir: &Path) -> Result<(), String> {
    let mut decoder = GzDecoder::new(BUNDLE);
    let mut raw = Vec::with_capacity(12 * 1024 * 1024);
    decoder
        .read_to_end(&mut raw)
        .map_err(|error| format!("无法解压内置 FlashAttention 示例：{error}"))?;
    if raw.len() > MAX_EXPANDED_BYTES || raw.len() < 12 || &raw[..8] != MAGIC {
        return Err("内置 FlashAttention 示例归档已损坏".to_string());
    }
    let count = read_u32(&raw, 8)? as usize;
    if count == 0 || count > MAX_FILES {
        return Err("内置 FlashAttention 示例归档文件数量无效".to_string());
    }
    let mut position = 12usize;
    for _ in 0..count {
        let path_len = read_u32(&raw, position)? as usize;
        position += 4;
        let data_len = read_u32(&raw, position)? as usize;
        position += 4;
        if path_len == 0 || path_len > MAX_PATH_BYTES || data_len > MAX_FILE_BYTES {
            return Err("内置 FlashAttention 示例归档已损坏".to_string());
        }
        let path_end = position.checked_add(path_len).ok_or_else(archive_error)?;
        let data_end = path_end.checked_add(data_len).ok_or_else(archive_error)?;
        if data_end > raw.len() {
            return Err(archive_error());
        }
        let relative = std::str::from_utf8(&raw[position..path_end])
            .map_err(|_| "内置 FlashAttention 示例包含无效路径".to_string())?;
        let path = safe_relative(relative)
            .ok_or_else(|| "内置 FlashAttention 示例包含不安全路径".to_string())?;
        let contents = &raw[path_end..data_end];
        let target = dir.join(path);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(io_error)?;
        }
        fs::write(&target, contents).map_err(io_error)?;
        position = data_end;
    }
    if position != raw.len() {
        return Err(archive_error());
    }
    Ok(())
}

fn safe_relative(relative: &str) -> Option<PathBuf> {
    if relative.is_empty()
        || relative.contains('\\')
        || relative.contains(':')
        || relative.starts_with('/')
    {
        return None;
    }
    let mut clean = PathBuf::new();
    for component in Path::new(relative).components() {
        match component {
            Component::Normal(part) => {
                let text = part.to_str()?;
                if text.starts_with(".heron") {
                    return None;
                }
                clean.push(part);
            }
            _ => return None,
        }
    }
    (!clean.as_os_str().is_empty()).then_some(clean)
}

fn read_u32(bytes: &[u8], at: usize) -> Result<u32, String> {
    let slice = bytes.get(at..at + 4).ok_or_else(archive_error)?;
    Ok(u32::from_le_bytes(
        slice.try_into().map_err(|_| archive_error())?,
    ))
}

fn archive_error() -> String {
    "内置 FlashAttention 示例归档已损坏".to_string()
}

fn regular_file(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|info| info.is_file())
}

fn io_error(error: std::io::Error) -> String {
    format!("无法准备本地 FlashAttention 示例，请检查应用数据目录的空间和权限。{error}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::AppState;

    #[test]
    fn bundled_example_extracts_paper_sources_and_validated_annotations() {
        let temp = tempfile::tempdir().unwrap();
        let state =
            AppState::new(temp.path().join("data"), temp.path().join("plugins"), None).unwrap();
        let opened = open(&state).unwrap();
        let root = Path::new(&opened.root);
        assert!(root.ends_with(ROOT_NAME));
        assert_eq!(opened.name, "FlashAttention 论文与官方实现");
        assert!(root.join("README.md").is_file());
        assert!(root.join("code/flash_attn/flash_attn_triton.py").is_file());
        assert!(root
            .join("code/hopper/mainloop_fwd_sm90_tma_gmma_ws.hpp")
            .is_file());
        assert!(
            root.join("papers/flash-attention.pdf")
                .metadata()
                .unwrap()
                .len()
                > 2_000_000
        );
        let links = crate::links::load(root).unwrap();
        assert!(links.warnings.is_empty());
        assert_eq!(links.file.regions.len(), 10);
        assert_eq!(links.file.links.len(), 23);
        let child = links
            .file
            .regions
            .iter()
            .find(|region| region.id == "reg_checkpoint_stats")
            .unwrap();
        assert_eq!(child.parent_id.as_deref(), Some("reg_recomputation"));
        for link in &links.file.links {
            let source = fs::read_to_string(root.join(&link.code.path)).unwrap();
            let lines: Vec<_> = source.lines().collect();
            let snippet = lines[link.code.start as usize - 1..link.code.end as usize].join("\n");
            assert_eq!(snippet, link.code.snippet);
        }
        // Reopening reuses the same local copy.
        let again = open(&state).unwrap();
        assert_eq!(again.root, opened.root);
    }

    #[test]
    fn bundled_example_refuses_occupied_or_incomplete_directories() {
        let temp = tempfile::tempdir().unwrap();
        let state =
            AppState::new(temp.path().join("data"), temp.path().join("plugins"), None).unwrap();
        let root = state.data_dir.join(ROOT_NAME);
        fs::create_dir(&root).unwrap();
        fs::write(root.join("notes"), "untouched").unwrap();
        assert!(open(&state).is_err());
        assert!(!root.join("project.yaml").exists());
        fs::write(root.join(MARKER), "1").unwrap();
        assert!(open(&state).is_err());
        fs::write(
            root.join("project.yaml"),
            "schema_version: \"0.1\"\nname: x\n",
        )
        .unwrap();
        assert!(open(&state).is_err());
        assert_eq!(fs::read_to_string(root.join("notes")).unwrap(), "untouched");
    }
}
