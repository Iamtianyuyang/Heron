use std::fs::File;
use std::path::PathBuf;

use heron_exec::{file_identity, file_link_count};

use super::{checked_location, AppError, DirectoryContext};
use crate::snapshots::is_link_or_reparse;

impl DirectoryContext {
    pub fn open_editor_file(&self, relative: &str) -> Result<(PathBuf, File), AppError> {
        if self.session.strong_count() == 0 {
            return Err(AppError::Validation("项目已关闭。".into()));
        }
        let (path, metadata) = checked_location(&self.root, relative)?;
        if !metadata.is_file() {
            return Err(AppError::Validation("请选择项目内的普通文件。".into()));
        }
        let mut options = File::options();
        options.read(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW);
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
            options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
        }
        let file = options.open(&path)?;
        let opened = file.metadata()?;
        if !opened.is_file() || is_link_or_reparse(&opened) || file_link_count(&file) != Some(1) {
            return Err(AppError::Validation("目标不是独立的普通文件。".into()));
        }
        checked_location(&self.root, relative)?;
        Ok((path, file))
    }

    pub fn verify_editor_target(&self, relative: &str, expected: &File) -> Result<(), AppError> {
        let (_, current) = self.open_editor_file(relative)?;
        let identity = file_identity(expected);
        if identity.is_none() || identity != file_identity(&current) {
            return Err(AppError::Validation("目标文件在保存前已被替换。".into()));
        }
        Ok(())
    }
}
