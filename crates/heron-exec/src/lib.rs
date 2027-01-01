use std::fs::File;
use std::io::Read;

/// A stable identity for an open file: device and inode on Unix, volume
/// serial and file index on Windows. Reading the identity again through a
/// separately opened handle detects a path that was removed or replaced while
/// the first handle stayed open.
#[cfg(unix)]
pub fn file_identity(file: &File) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let metadata = file.metadata().ok()?;
    Some((metadata.dev(), metadata.ino()))
}

/// Number of directory entries that name this file. A lock file must be the
/// only name, so a hard link planted in an untrusted project cannot redirect a
/// record write into another file.
#[cfg(unix)]
pub fn file_link_count(file: &File) -> Option<u32> {
    use std::os::unix::fs::MetadataExt;
    u32::try_from(file.metadata().ok()?.nlink()).ok()
}

/// Number of directory entries that name this file. A lock file must be the
/// only name, so a hard link planted in an untrusted project cannot redirect a
/// record write into another file.
#[cfg(not(any(unix, windows)))]
pub fn file_link_count(_file: &File) -> Option<u32> {
    None
}

#[cfg(windows)]
fn handle_information(
    file: &File,
) -> Option<windows_sys::Win32::Storage::FileSystem::BY_HANDLE_FILE_INFORMATION> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
    };
    // SAFETY: the handle is valid for the lifetime of `file`, and an all-zero
    // structure is a valid initial value for this C struct.
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: `file` owns a live handle and `info` is a valid out pointer.
    let success = unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) };
    if success == 0 {
        return None;
    }
    Some(info)
}

/// A stable identity for an open file: device and inode on Unix, volume
/// serial and file index on Windows. Reading the identity again through a
/// separately opened handle detects a path that was removed or replaced while
/// the first handle stayed open.
#[cfg(windows)]
pub fn file_identity(file: &File) -> Option<(u64, u64)> {
    let info = handle_information(file)?;
    let index = (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow);
    Some((u64::from(info.dwVolumeSerialNumber), index))
}

/// Number of directory entries that name this file. A lock file must be the
/// only name, so a hard link planted in an untrusted project cannot redirect a
/// record write into another file.
#[cfg(windows)]
pub fn file_link_count(file: &File) -> Option<u32> {
    handle_information(file).map(|info| info.nNumberOfLinks)
}

/// A stable identity for an open file: device and inode on Unix, volume
/// serial and file index on Windows. Reading the identity again through a
/// separately opened handle detects a path that was removed or replaced while
/// the first handle stayed open.
#[cfg(not(any(unix, windows)))]
pub fn file_identity(file: &File) -> Option<(u64, u64)> {
    let metadata = file.metadata().ok()?;
    let created = metadata.created().ok()?;
    let elapsed = created.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some((elapsed.as_secs(), u64::from(elapsed.subsec_nanos())))
}

/// Read at most `limit + 1` bytes.
///
/// The extra byte lets a caller detect content that grew past its metadata
/// size between the length check and the read without ever allocating more
/// than the cap allows.
pub fn read_at_most(reader: impl Read, limit: usize) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    reader
        .take((limit as u64).saturating_add(1))
        .read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// 这个文件系统对象是符号链接或 Windows 重解析点吗。
///
/// 项目目录里的链接可以绕过「路径仍在项目根内」的校验，所以凡是把路径当可信输入的地方
/// （项目根校验、目录列举、快照、MCP 通道）都要先问一句。放在这里是因为它是纯平台查询，
/// 不依赖任何用例。
pub fn is_link_or_reparse(metadata: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return true;
        }
    }
    metadata.file_type().is_symlink()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_read_stops_one_byte_past_limit() {
        assert_eq!(read_at_most(&b"ab"[..], 2).unwrap(), b"ab");
        assert_eq!(read_at_most(&b"abcd"[..], 2).unwrap(), b"abc");
    }

    #[cfg(any(unix, windows))]
    #[test]
    fn file_link_count_tracks_hard_links() {
        use std::fs;
        let output = tempfile::tempdir().unwrap();
        let path = output.path().join("lock");
        fs::write(&path, b"record").unwrap();
        let file = File::open(&path).unwrap();
        assert_eq!(file_link_count(&file), Some(1));
        fs::hard_link(&path, output.path().join("other")).unwrap();
        assert_eq!(file_link_count(&file), Some(2));
        let other = File::open(output.path().join("other")).unwrap();
        assert_eq!(file_identity(&other), Some(file_identity(&file).unwrap()));
    }

    #[test]
    fn regular_entries_are_not_links() {
        use std::fs;
        let output = tempfile::tempdir().unwrap();
        let file = output.path().join("note.md");
        fs::write(&file, b"text").unwrap();
        assert!(!is_link_or_reparse(&fs::symlink_metadata(&file).unwrap()));
        assert!(!is_link_or_reparse(
            &fs::symlink_metadata(output.path()).unwrap()
        ));
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_are_links() {
        use std::fs;
        let output = tempfile::tempdir().unwrap();
        let file = output.path().join("note.md");
        fs::write(&file, b"text").unwrap();
        let link = output.path().join("link.md");
        std::os::unix::fs::symlink(&file, &link).unwrap();
        assert!(is_link_or_reparse(&fs::symlink_metadata(&link).unwrap()));
    }
}
