use super::*;

pub(super) fn canonical_root(root: &Path) -> Result<PathBuf, AppError> {
    let canonical = fs::canonicalize(root)
        .map_err(|error| AppError::Io(format!("无法解析项目目录：{error}")))?;
    if !canonical.is_dir() {
        return Err(AppError::Validation("项目路径不是目录".to_string()));
    }
    Ok(canonical)
}

pub(super) fn inspect_theory_dir(root: &Path, create: bool) -> Result<Option<PathBuf>, AppError> {
    let theory = root.join(WRITING_DIR);
    match fs::symlink_metadata(&theory) {
        Ok(metadata) => Ok(Some(validate_theory_directory(root, &theory, &metadata)?)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            if !create {
                return Ok(None);
            }
            match fs::create_dir(&theory) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => {
                    return Err(AppError::Io(format!("无法创建 theory 目录：{error}")));
                }
            }
            let metadata = fs::symlink_metadata(&theory)
                .map_err(|error| AppError::Io(format!("无法检查 theory 目录：{error}")))?;
            Ok(Some(validate_theory_directory(root, &theory, &metadata)?))
        }
        Err(error) => Err(AppError::Io(format!("无法检查 theory 目录：{error}"))),
    }
}

pub(super) fn validate_theory_directory(
    root: &Path,
    theory: &Path,
    metadata: &fs::Metadata,
) -> Result<PathBuf, AppError> {
    if is_link_or_reparse(metadata) {
        return Err(AppError::Validation(
            "theory 目录不能是符号链接或重解析点".to_string(),
        ));
    }
    if !metadata.is_dir() {
        return Err(AppError::Validation("theory 不是目录".to_string()));
    }
    let canonical = fs::canonicalize(theory)
        .map_err(|error| AppError::Io(format!("无法解析 theory 目录：{error}")))?;
    if canonical.parent() != Some(root) {
        return Err(AppError::Validation(
            "theory 目录越出了项目目录".to_string(),
        ));
    }
    #[cfg(unix)]
    if canonical != theory {
        return Err(AppError::Validation(
            "theory 目录不能重定向到其他位置".to_string(),
        ));
    }
    #[cfg(windows)]
    {
        let expected_name = theory.file_name().and_then(|name| name.to_str());
        let actual_name = canonical.file_name().and_then(|name| name.to_str());
        if !matches!(
            (expected_name, actual_name),
            (Some(expected), Some(actual)) if expected.eq_ignore_ascii_case(actual)
        ) {
            return Err(AppError::Validation(
                "theory 目录不能重定向到其他位置".to_string(),
            ));
        }
    }
    let final_metadata = fs::symlink_metadata(theory)
        .map_err(|error| AppError::Io(format!("无法检查 theory 目录：{error}")))?;
    if is_link_or_reparse(&final_metadata) || !final_metadata.is_dir() {
        return Err(AppError::Validation(
            "theory 目录不能是符号链接或重解析点".to_string(),
        ));
    }
    let final_canonical = fs::canonicalize(theory)
        .map_err(|error| AppError::Io(format!("无法解析 theory 目录：{error}")))?;
    if final_canonical != canonical {
        return Err(AppError::Validation(
            "theory 目录在访问时发生变化，请重试。".to_string(),
        ));
    }
    Ok(canonical)
}

pub(super) fn read_regular_file(
    target: &Path,
    theory: &Path,
    display_path: &str,
) -> Result<(Vec<u8>, fs::Metadata), AppError> {
    let initial = fs::symlink_metadata(target)
        .map_err(|error| AppError::Io(format!("无法打开 {display_path}：{error}")))?;
    if is_link_or_reparse(&initial) {
        return Err(AppError::Validation(format!(
            "拒绝访问符号链接文稿：{display_path}"
        )));
    }
    if !initial.is_file() {
        return Err(AppError::Validation(format!(
            "文稿不是普通文件：{display_path}"
        )));
    }
    if initial.len() > MAX_WRITING_BYTES as u64 {
        return Err(too_large());
    }
    let canonical = fs::canonicalize(target)
        .map_err(|error| AppError::Io(format!("无法解析 {display_path}：{error}")))?;
    if canonical.parent() != Some(theory) {
        return Err(AppError::Validation(format!(
            "文稿路径越出了 theory 目录：{display_path}"
        )));
    }
    let file = File::open(&canonical)
        .map_err(|error| AppError::Io(format!("无法打开 {display_path}：{error}")))?;
    let opened = file
        .metadata()
        .map_err(|error| AppError::Io(format!("无法检查 {display_path}：{error}")))?;
    if !opened.is_file() {
        return Err(AppError::Validation(format!(
            "文稿不是普通文件：{display_path}"
        )));
    }
    if opened.len() > MAX_WRITING_BYTES as u64 {
        return Err(too_large());
    }
    let mut bytes = Vec::new();
    (&file)
        .take((MAX_WRITING_BYTES as u64) + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| AppError::Io(format!("无法读取 {display_path}：{error}")))?;
    if bytes.len() > MAX_WRITING_BYTES {
        return Err(too_large());
    }
    let after = file
        .metadata()
        .map_err(|error| AppError::Io(format!("无法检查 {display_path}：{error}")))?;
    if !after.is_file() || after.len() != bytes.len() as u64 {
        return Err(AppError::Validation(
            "文稿在读取时发生了变化，请重试。".to_string(),
        ));
    }
    let final_metadata = fs::symlink_metadata(target)
        .map_err(|_| AppError::Validation("文稿在读取时发生了变化，请重试。".to_string()))?;
    if is_link_or_reparse(&final_metadata) || !final_metadata.is_file() {
        return Err(AppError::Validation(
            "文稿在读取时发生了变化，请重试。".to_string(),
        ));
    }
    let final_canonical = fs::canonicalize(target)
        .map_err(|_| AppError::Validation("文稿在读取时发生了变化，请重试。".to_string()))?;
    if final_canonical != canonical || !same_file_at_path(target, &file) {
        return Err(AppError::Validation(
            "文稿在读取时发生了变化，请重试。".to_string(),
        ));
    }
    Ok((bytes, final_metadata))
}

pub(super) fn same_file_at_path(path: &Path, file: &File) -> bool {
    let Ok(other) = File::open(path) else {
        return false;
    };
    if !other.metadata().is_ok_and(|metadata| metadata.is_file()) {
        return false;
    }
    match (
        heron_exec::file_identity(file),
        heron_exec::file_identity(&other),
    ) {
        (Some(left), Some(right)) => left == right,
        _ => false,
    }
}

pub(super) fn ensure_target_absent(target: &Path) -> Result<(), AppError> {
    match fs::symlink_metadata(target) {
        Ok(_) => Err(exists()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(AppError::Io(format!("无法检查目标文稿：{error}"))),
    }
}

pub(super) fn write_temp(
    directory: &Path,
    bytes: &[u8],
    permissions: Option<fs::Permissions>,
) -> Result<PathBuf, AppError> {
    for _ in 0..TEMP_FILE_ATTEMPTS {
        let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or_default();
        let candidate = directory.join(format!(
            ".heron-writing-{}-{stamp}-{sequence}.tmp",
            std::process::id()
        ));
        let mut file = match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => {
                return Err(AppError::Io(format!("无法创建文稿临时文件：{error}")));
            }
        };
        let written = file.write_all(bytes).and_then(|_| file.sync_all());
        drop(file);
        if let Err(error) = written {
            let _ = fs::remove_file(&candidate);
            return Err(AppError::Io(format!("无法写入文稿临时文件：{error}")));
        }
        if let Some(permissions) = permissions {
            if let Err(error) = fs::set_permissions(&candidate, permissions) {
                let _ = fs::remove_file(&candidate);
                return Err(AppError::Io(format!("无法保留文稿权限：{error}")));
            }
        }
        return Ok(candidate);
    }
    Err(AppError::Io("无法创建唯一的文稿临时文件".to_string()))
}

pub(super) fn publish_new_file(temp: &Path, target: &Path) -> Result<(), AppError> {
    match fs::hard_link(temp, target) {
        Ok(()) => {
            let _ = fs::remove_file(temp);
            Ok(())
        }
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Err(exists()),
        Err(link_error) => {
            if fs::symlink_metadata(target).is_ok() {
                return Err(exists());
            }
            let mut source = File::open(temp)
                .map_err(|error| AppError::Io(format!("无法读取文稿临时文件：{error}")))?;
            let mut target_file = match OpenOptions::new().write(true).create_new(true).open(target)
            {
                Ok(file) => file,
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                    return Err(exists());
                }
                Err(error) => {
                    return Err(AppError::Io(format!(
                        "无法创建文稿（硬链接失败：{link_error}）：{error}"
                    )));
                }
            };
            let result =
                std::io::copy(&mut source, &mut target_file).and_then(|_| target_file.sync_all());
            drop(source);
            drop(target_file);
            if let Err(error) = result {
                let _ = fs::remove_file(target);
                return Err(AppError::Io(format!("无法写入文稿：{error}")));
            }
            let _ = fs::remove_file(temp);
            Ok(())
        }
    }
}

pub(super) fn replace_regular_file(
    temp: &Path,
    target: &Path,
    theory: &Path,
) -> Result<(), AppError> {
    let metadata = fs::symlink_metadata(target).map_err(|_| conflict())?;
    if is_link_or_reparse(&metadata) || !metadata.is_file() {
        return Err(conflict());
    }
    let canonical = fs::canonicalize(target).map_err(|_| conflict())?;
    if canonical.parent() != Some(theory) {
        return Err(conflict());
    }
    replace_path(temp, target).map_err(|error| AppError::Io(format!("无法保存文稿：{error}")))
}

#[cfg(not(windows))]
pub(super) fn replace_path(source: &Path, target: &Path) -> std::io::Result<()> {
    fs::rename(source, target)
}

#[cfg(windows)]
pub(super) fn replace_path(source: &Path, target: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;

    #[link(name = "kernel32")]
    extern "system" {
        fn MoveFileExW(existing: *const u16, new: *const u16, flags: u32) -> i32;
    }

    const MOVEFILE_REPLACE_EXISTING: u32 = 0x0000_0001;
    const MOVEFILE_WRITE_THROUGH: u32 = 0x0000_0008;

    let source_wide: Vec<u16> = source
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let target_wide: Vec<u16> = target
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut attempt = 0u32;
    loop {
        // SAFETY: both paths are null-terminated UTF-16 buffers that live for the call.
        let moved = unsafe {
            MoveFileExW(
                source_wide.as_ptr(),
                target_wide.as_ptr(),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        };
        if moved != 0 {
            return Ok(());
        }
        let error = std::io::Error::last_os_error();
        let retryable = error.kind() == std::io::ErrorKind::PermissionDenied
            || matches!(error.raw_os_error(), Some(32 | 33));
        if !retryable || attempt >= 2 {
            return Err(error);
        }
        attempt += 1;
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
}
