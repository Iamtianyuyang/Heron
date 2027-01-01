use super::*;

pub(super) fn create_channel_folder(folder: &Path) -> Result<FileId, String> {
    #[allow(unused_mut)]
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(folder).map_err(|_| WAITING.to_string())?;
    let meta = fs::symlink_metadata(folder).map_err(|_| WAITING.to_string())?;
    if !meta.is_dir()
        || is_link_or_reparse(&meta)
        || fs::canonicalize(folder).map_err(|_| WAITING.to_string())? != folder
    {
        return Err(WAITING.into());
    }
    let directory = open_directory(folder)?;
    if fs::canonicalize(folder).map_err(|_| WAITING.to_string())? != folder {
        return Err(WAITING.into());
    }
    heron_exec::file_identity(&directory).ok_or_else(|| WAITING.to_string())
}

pub(crate) fn folder_identity(folder: &Path) -> Result<FileId, String> {
    let metadata = fs::symlink_metadata(folder).map_err(|_| WAITING.to_string())?;
    if !metadata.is_dir()
        || is_link_or_reparse(&metadata)
        || fs::canonicalize(folder).map_err(|_| WAITING.to_string())? != folder
    {
        return Err(WAITING.into());
    }
    let directory = open_directory(folder)?;
    if fs::canonicalize(folder).map_err(|_| WAITING.to_string())? != folder {
        return Err(WAITING.into());
    }
    heron_exec::file_identity(&directory).ok_or_else(|| WAITING.to_string())
}

pub(super) fn open_directory(folder: &Path) -> Result<File, String> {
    #[allow(unused_mut)]
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        options.custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT);
    }
    options.open(folder).map_err(|_| WAITING.to_string())
}

#[derive(Clone)]
pub(super) struct CreatedFrame {
    path: PathBuf,
    identity: FileId,
    content: Vec<u8>,
}

pub(super) fn initialize_channel_frames(
    folder: &Path,
    folder_id: FileId,
    response: &[u8],
    request: &[u8],
) -> Result<(), String> {
    let mut created = Vec::new();
    let initialized = (|| -> Result<(), String> {
        created.push(create_new_frame(&folder.join("response"), response)?);
        created.push(create_new_frame(&folder.join("request"), request)?);
        Ok(())
    })();
    if initialized.is_err() {
        for frame in created.iter().rev() {
            remove_created_frame(frame);
        }
        remove_empty_folder(folder, folder_id);
    }
    initialized
}

pub(super) fn create_new_frame(path: &Path, content: &[u8]) -> Result<CreatedFrame, String> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path).map_err(|error| error.to_string())?;
    let Some(identity) = heron_exec::file_identity(&file) else {
        drop(file);
        let _ = fs::remove_file(path);
        return Err("Cannot identify the channel frame".into());
    };
    if let Err(error) = file.write_all(content).and_then(|_| file.sync_data()) {
        drop(file);
        let owned = File::open(path).is_ok_and(|current| {
            heron_exec::file_identity(&current) == Some(identity)
                && heron_exec::file_link_count(&current) == Some(1)
                && fs::canonicalize(path).ok().as_deref() == Some(path)
        });
        if owned {
            let _ = fs::remove_file(path);
        }
        return Err(error.to_string());
    }
    Ok(CreatedFrame {
        path: path.to_path_buf(),
        identity,
        content: content.to_vec(),
    })
}

pub(super) fn write_new_frame(path: &Path, content: &[u8]) -> Result<(), String> {
    create_new_frame(path, content).map(|_| ())
}

pub(super) fn remove_created_frame(frame: &CreatedFrame) {
    if file_matches(&frame.path, frame.identity, &frame.content) {
        let _ = fs::remove_file(&frame.path);
    }
}

pub(crate) fn file_matches(path: &Path, identity: FileId, expected: &[u8]) -> bool {
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return false;
    };
    if !metadata.is_file()
        || is_link_or_reparse(&metadata)
        || metadata.len() != expected.len() as u64
        || fs::canonicalize(path).ok().as_deref() != Some(path)
    {
        return false;
    }
    let Ok(mut file) = File::open(path) else {
        return false;
    };
    if heron_exec::file_identity(&file) != Some(identity)
        || heron_exec::file_link_count(&file) != Some(1)
    {
        return false;
    }
    let Ok(before) = file.metadata() else {
        return false;
    };
    if !before.is_file() || before.len() != expected.len() as u64 {
        return false;
    }
    let mut bytes = Vec::with_capacity(expected.len());
    if (&mut file)
        .take(expected.len() as u64 + 1)
        .read_to_end(&mut bytes)
        .is_err()
        || bytes != expected
    {
        return false;
    }
    let Ok(after) = file.metadata() else {
        return false;
    };
    let Ok(current) = fs::symlink_metadata(path) else {
        return false;
    };
    if !current.is_file()
        || is_link_or_reparse(&current)
        || current.len() != before.len()
        || after.len() != before.len()
        || heron_exec::file_identity(&file) != Some(identity)
        || heron_exec::file_link_count(&file) != Some(1)
    {
        return false;
    }
    let Ok(path_file) = File::open(path) else {
        return false;
    };
    heron_exec::file_identity(&path_file) == Some(identity)
        && heron_exec::file_link_count(&path_file) == Some(1)
}

pub(super) fn remove_empty_folder(folder: &Path, folder_id: FileId) {
    if folder_identity(folder).ok() == Some(folder_id) {
        let _ = fs::remove_dir(folder);
    }
}

pub(crate) fn read_frame(
    path: &Path,
    prefix: &str,
    limit: usize,
    allow_empty: bool,
) -> Result<String, ()> {
    let metadata = fs::symlink_metadata(path).map_err(|_| ())?;
    if !metadata.is_file()
        || is_link_or_reparse(&metadata)
        || metadata.len() > limit as u64
        || fs::canonicalize(path).map_err(|_| ())? != path
    {
        return Err(());
    }
    let mut file = File::open(path).map_err(|_| ())?;
    let before = file.metadata().map_err(|_| ())?;
    if !before.is_file()
        || heron_exec::file_link_count(&file) != Some(1)
        || before.len() > limit as u64
    {
        return Err(());
    }
    let mut bytes = Vec::with_capacity(before.len() as usize);
    (&mut file)
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| ())?;
    let after = file.metadata().map_err(|_| ())?;
    if bytes.len() as u64 != before.len() || after.len() != before.len() || bytes.len() > limit {
        return Err(());
    }
    let text = std::str::from_utf8(&bytes).map_err(|_| ())?;
    let body = text.strip_prefix(prefix).ok_or(())?;
    if body.is_empty() && !allow_empty {
        return Err(());
    }
    if !body
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || b"+/=.".contains(&byte))
    {
        return Err(());
    }
    Ok(body.to_string())
}
