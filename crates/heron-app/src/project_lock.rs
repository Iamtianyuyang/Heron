use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{ErrorKind, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use heron_store::PROJECT_LOCK_FILE;
use serde::{Deserialize, Serialize};

use heron_domain::AppError;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct LockRecord {
    machine: String,
    pid: u32,
    started_at: u64,
}

/// Advisory per-project lock held for the lifetime of a session.
pub struct ProjectLock {
    path: PathBuf,
    file: File,
    released: bool,
}

impl ProjectLock {
    pub fn acquire(root: &Path) -> Result<Self, AppError> {
        let path = root.join(PROJECT_LOCK_FILE);
        if fs::symlink_metadata(&path).is_ok_and(|metadata| metadata.file_type().is_symlink()) {
            return Err(AppError::Locked(format!(
                "项目锁 {} 是符号链接；确认没有其他 Heron 在使用该项目后删除它",
                path.display()
            )));
        }
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)
            .map_err(|error| AppError::Io(format!("无法创建项目锁: {error}")))?;
        let metadata = file
            .metadata()
            .map_err(|error| AppError::Io(format!("无法读取项目锁: {error}")))?;
        if !metadata.is_file() {
            return Err(AppError::Locked(format!(
                "项目锁 {} 不是普通文件；确认没有其他 Heron 在使用该项目后删除它",
                path.display()
            )));
        }
        match file.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => {
                let project = root
                    .file_name()
                    .unwrap_or(root.as_os_str())
                    .to_string_lossy();
                return Err(AppError::Locked(format!(
                    "项目已被锁定。请先在其他窗口关闭「{project}」，再重新打开。"
                )));
            }
            Err(TryLockError::Error(error)) => {
                return Err(AppError::Io(format!("无法锁定项目: {error}")));
            }
        }
        let record = LockRecord {
            machine: std::env::var("COMPUTERNAME")
                .or_else(|_| std::env::var("HOSTNAME"))
                .unwrap_or_else(|_| "unknown".to_string()),
            pid: std::process::id(),
            started_at: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|duration| duration.as_secs())
                .unwrap_or_default(),
        };
        let bytes = serde_json::to_vec_pretty(&record)
            .map_err(|error| AppError::Io(format!("无法序列化项目锁: {error}")))?;
        let mut handle = &file;
        handle
            .seek(SeekFrom::Start(0))
            .and_then(|_| file.set_len(0))
            .and_then(|_| handle.write_all(&bytes))
            .and_then(|_| file.sync_all())
            .map_err(|error| AppError::Io(format!("无法写入项目锁: {error}")))?;
        Ok(Self {
            path,
            file,
            released: false,
        })
    }

    pub fn release(mut self) -> Result<(), AppError> {
        self.released = true;
        let removal = match fs::remove_file(&self.path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
            Err(error) => Err(AppError::Io(format!(
                "无法删除项目锁 {}: {error}",
                self.path.display()
            ))),
        };
        let _ = self.file.unlock();
        removal
    }
}

impl Drop for ProjectLock {
    fn drop(&mut self) {
        if self.released {
            return;
        }
        let _ = fs::remove_file(&self.path);
        let _ = self.file.unlock();
    }
}
