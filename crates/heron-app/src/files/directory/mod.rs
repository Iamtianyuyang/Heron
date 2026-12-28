mod editor;
mod entries;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};

use super::{canonical_root, AppError, DirectoryListing, TreeEntry, MAX_DIRECTORY_ENTRIES};
use entries::{checked_location, children, select_children, Window};

const PAGE_SIZE: usize = 1_000;
const WINDOW_SIZE: usize = 20_000;

#[derive(Clone, Debug)]
pub struct DirectoryContext {
    pub(crate) root: PathBuf,
    pub(crate) generation: u64,
    pub(crate) session: Weak<()>,
}

#[derive(Clone, Debug)]
pub struct DirectoryCursor {
    generation: u64,
    relative: String,
    window: Arc<Window>,
    offset: usize,
}

impl DirectoryCursor {
    pub fn buffered_len(&self) -> usize {
        self.window.entries.len()
    }
}

#[derive(Clone, Debug)]
pub struct DirectoryPage {
    pub entries: Vec<TreeEntry>,
    pub next: Option<DirectoryCursor>,
    pub skipped: usize,
    pub preferred_file: Option<String>,
}

impl DirectoryContext {
    pub fn generation(&self) -> u64 {
        self.generation
    }

    fn check(&self, cancelled: &AtomicBool) -> Result<(), AppError> {
        if cancelled.load(Ordering::Relaxed) || self.session.strong_count() == 0 {
            return Err(AppError::Validation("目录加载已取消。".into()));
        }
        Ok(())
    }

    pub fn child(&self, relative: &str, cancelled: &AtomicBool) -> Result<TreeEntry, AppError> {
        self.check(cancelled)?;
        if relative.is_empty() {
            return Err(AppError::Validation("请选择项目内的文件或目录。".into()));
        }
        let (path, metadata) = checked_location(&self.root, relative)?;
        self.check(cancelled)?;
        let name = path
            .file_name()
            .ok_or_else(|| AppError::Validation("文件名无效。".into()))?;
        Ok(TreeEntry {
            path: relative.to_string(),
            name: name.to_string_lossy().into_owned(),
            is_dir: metadata.is_dir(),
        })
    }

    pub fn page(
        &self,
        relative: &str,
        cursor: Option<&DirectoryCursor>,
        cancelled: &AtomicBool,
    ) -> Result<DirectoryPage, AppError> {
        self.check(cancelled)?;
        if let Some(cursor) = cursor {
            if cursor.generation != self.generation {
                return Err(AppError::StaleGeneration {
                    expected: cursor.generation,
                    current: self.generation,
                });
            }
            if cursor.relative != relative {
                return Err(AppError::Validation("目录与分页位置不匹配。".into()));
            }
        }
        let directory = checked_directory(&self.root, relative)?;
        let (window, offset) = match cursor {
            Some(cursor) if cursor.offset < cursor.window.entries.len() => {
                (cursor.window.clone(), cursor.offset)
            }
            _ => {
                let after = cursor.and_then(|cursor| cursor.window.entries.last());
                let window = select_children(
                    children(&directory, relative)?,
                    after,
                    WINDOW_SIZE,
                    relative.is_empty(),
                    || self.check(cancelled),
                )?;
                (Arc::new(window), 0)
            }
        };
        self.check(cancelled)?;
        let end = (offset + PAGE_SIZE).min(window.entries.len());
        let entries = window.page(relative, offset, end);
        let skipped = window.skipped;
        let preferred_file = window.preferred_file.clone();
        let next = (end < window.entries.len() || window.has_more).then(|| DirectoryCursor {
            generation: self.generation,
            relative: relative.to_string(),
            window,
            offset: end,
        });
        Ok(DirectoryPage {
            entries,
            next,
            skipped,
            preferred_file,
        })
    }
}

fn checked_directory(root: &Path, relative: &str) -> Result<PathBuf, AppError> {
    let (directory, metadata) = checked_location(root, relative)?;
    if !metadata.is_dir() {
        return Err(AppError::Validation(format!("不是目录：{relative}")));
    }
    Ok(directory)
}

pub fn list_directory(root: &Path, relative: &str) -> Result<DirectoryListing, AppError> {
    let directory = checked_directory(&canonical_root(root)?, relative)?;
    Ok(entries::listing(children(&directory, relative)?, relative))
}
