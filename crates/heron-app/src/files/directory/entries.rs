use std::cmp::Ordering;
use std::collections::BinaryHeap;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use heron_domain::exclusions::is_runtime_dir;
use heron_domain::paths::{decode_relative_path, encode_component, relative_path};

use super::{AppError, DirectoryListing, TreeEntry, MAX_DIRECTORY_ENTRIES};
use crate::search::{compare_names, is_internal_hidden};
use crate::snapshots::is_link_or_reparse;

impl Ord for TreeEntry {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .is_dir
            .cmp(&self.is_dir)
            .then_with(|| compare_names(&self.name, &other.name))
            .then_with(|| self.path.cmp(&other.path))
    }
}

impl PartialOrd for TreeEntry {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn hidden(name: &OsStr) -> bool {
    is_runtime_dir(name)
        || name.to_str().is_some_and(is_internal_hidden)
        || (cfg!(windows) && name.as_encoded_bytes().contains(&b':'))
}

pub(super) fn checked_location(
    root: &Path,
    relative: &str,
) -> Result<(PathBuf, fs::Metadata), AppError> {
    let mut location = root.to_path_buf();
    let mut metadata = fs::symlink_metadata(root)?;
    if is_link_or_reparse(&metadata) || !metadata.is_dir() || fs::canonicalize(root)? != root {
        return Err(AppError::Validation("项目根目录已改变。".into()));
    }
    if !relative.is_empty() {
        let decoded = decode_relative_path(relative)
            .ok_or_else(|| AppError::Validation("目录路径必须是项目内的相对路径。".into()))?;
        for part in decoded.iter() {
            if hidden(part) || !metadata.is_dir() {
                return Err(AppError::Validation("无法展开该项目路径。".into()));
            }
            location.push(part);
            metadata = fs::symlink_metadata(&location)?;
            if is_link_or_reparse(&metadata) || !(metadata.is_dir() || metadata.is_file()) {
                return Err(AppError::Validation("无法访问重定向或特殊文件。".into()));
            }
        }
        let resolved = fs::canonicalize(&location)?;
        if !resolved.starts_with(root) || relative_path(root, &resolved) != relative {
            return Err(AppError::Validation("项目路径已改变。".into()));
        }
    }
    Ok((location, metadata))
}

type Child = io::Result<Option<TreeEntry>>;

pub(super) fn children(
    directory: &Path,
    relative: &str,
) -> io::Result<impl Iterator<Item = Child>> {
    let theory = relative.eq_ignore_ascii_case("theory");
    Ok(fs::read_dir(directory)?.map(move |entry| {
        let entry = entry?;
        let name = entry.file_name();
        if hidden(&name) || (theory && name.eq_ignore_ascii_case("links.yaml")) {
            return Ok(None);
        }
        let metadata = entry.metadata()?;
        if is_link_or_reparse(&metadata) || !(metadata.is_file() || metadata.is_dir()) {
            return Ok(None);
        }
        Ok(Some(TreeEntry {
            path: encode_component(&name),
            name: name.to_string_lossy().into_owned(),
            is_dir: metadata.is_dir(),
        }))
    }))
}

fn under(relative: &str, mut entry: TreeEntry) -> TreeEntry {
    if !relative.is_empty() {
        entry.path = format!("{relative}/{}", entry.path);
    }
    entry
}

pub(super) fn listing(children: impl Iterator<Item = Child>, relative: &str) -> DirectoryListing {
    let mut entries = Vec::new();
    let mut truncated = false;
    for child in children.filter_map(Result::transpose) {
        let Ok(child) = child else {
            truncated = true;
            continue;
        };
        if entries.len() == MAX_DIRECTORY_ENTRIES {
            truncated = true;
            break;
        }
        entries.push(under(relative, child));
    }
    entries.sort_unstable();
    DirectoryListing { entries, truncated }
}

#[derive(Debug)]
pub(super) struct Window {
    pub entries: Vec<TreeEntry>,
    pub skipped: usize,
    pub has_more: bool,
    pub preferred_file: Option<String>,
}

impl Window {
    pub fn page(&self, relative: &str, start: usize, end: usize) -> Vec<TreeEntry> {
        self.entries[start..end]
            .iter()
            .cloned()
            .map(|entry| under(relative, entry))
            .collect()
    }
}

pub(super) fn select_children(
    children: impl Iterator<Item = Child>,
    after: Option<&TreeEntry>,
    budget: usize,
    root: bool,
    check: impl Fn() -> Result<(), AppError>,
) -> Result<Window, AppError> {
    let mut selected = BinaryHeap::new();
    let mut skipped = 0;
    let mut has_more = false;
    let mut preferred: Option<TreeEntry> = None;
    for child in children {
        check()?;
        let child = match child {
            Ok(Some(child)) => child,
            Ok(None) => continue,
            Err(_) => {
                skipped += 1;
                continue;
            }
        };
        if after.is_some_and(|last| &child <= last) {
            continue;
        }
        if root && after.is_none() && !child.is_dir && !child.name.ends_with(".yaml") {
            let fallback = |entry: &TreeEntry| !entry.name.eq_ignore_ascii_case("README.md");
            if preferred
                .as_ref()
                .is_none_or(|best| (fallback(&child), &child) < (fallback(best), best))
            {
                preferred = Some(child.clone());
            }
        }
        if selected.len() < budget {
            selected.push(child);
        } else {
            has_more = true;
            if let Some(mut last) = selected.peek_mut() {
                if child < *last {
                    *last = child;
                }
            }
        }
    }
    check()?;
    Ok(Window {
        entries: selected.into_sorted_vec(),
        skipped,
        has_more,
        preferred_file: preferred.map(|entry| entry.path),
    })
}
