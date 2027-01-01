//! `workspace.rs` 的这一组辅助函数：从原文件原样切出，只是挪到了子模块。

use super::*;

pub(crate) struct YamlFileRead {
    pub(crate) hash: Option<String>,
    pub(crate) file: LinksFile,
    pub(crate) warnings: Vec<String>,
    pub(crate) skipped: u32,
}

pub(crate) struct YamlTarget {
    pub(crate) exists: bool,
    pub(crate) bytes: Option<Vec<u8>>,
    pub(crate) hash: Option<String>,
}

pub(crate) fn read_yaml_file(root: &Path) -> Result<YamlFileRead, WorkspaceError> {
    let target = inspect_yaml_target(root)?;
    let Some(bytes) = target.bytes else {
        return Ok(YamlFileRead {
            hash: None,
            file: LinksFile::default(),
            warnings: Vec::new(),
            skipped: 0,
        });
    };
    let text = String::from_utf8(bytes)
        .map_err(|_| WorkspaceError::Validation("theory/links.yaml is not valid UTF-8".into()))?;
    let (file, warnings, skipped) = match parse_links(&text) {
        Ok(file) => (file, Vec::new(), 0u32),
        Err(strict_error) => match parse_links_lenient(&text) {
            Ok((file, warnings, skipped)) if !warnings.is_empty() || skipped > 0 => {
                (file, warnings, skipped as u32)
            }
            Ok(_) => return Err(WorkspaceError::Validation(strict_error)),
            Err(error) => return Err(WorkspaceError::Validation(error)),
        },
    };
    Ok(YamlFileRead {
        hash: target.hash,
        file,
        warnings,
        skipped,
    })
}

pub(crate) fn inspect_yaml_target(root: &Path) -> Result<YamlTarget, WorkspaceError> {
    let root = fs::canonicalize(root)
        .map_err(|error| WorkspaceError::Io(format!("cannot resolve project root: {error}")))?;
    let theory = root.join("theory");
    if let Ok(metadata) = fs::symlink_metadata(&theory) {
        if metadata.file_type().is_symlink() {
            return Err(WorkspaceError::Validation(
                "theory/ does not stay inside the project".into(),
            ));
        }
        if !metadata.is_dir() {
            return Err(WorkspaceError::Validation(
                "theory is not a directory".into(),
            ));
        }
        let resolved = fs::canonicalize(&theory)?;
        if !resolved.starts_with(&root) {
            return Err(WorkspaceError::Validation(
                "theory/ does not stay inside the project".into(),
            ));
        }
    }
    let path = root.join(LINKS_PATH);
    let metadata = match fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(YamlTarget {
                exists: false,
                bytes: None,
                hash: None,
            });
        }
        Err(error) => return Err(WorkspaceError::Io(error.to_string())),
    };
    if !metadata.file_type().is_file() {
        return Err(WorkspaceError::Validation(
            "theory/links.yaml is not a regular file".into(),
        ));
    }
    if metadata.len() > MAX_LINKS_BYTES {
        return Err(WorkspaceError::Validation(
            "theory/links.yaml is larger than 1 MiB".into(),
        ));
    }
    let resolved = fs::canonicalize(&path)?;
    if !resolved.starts_with(&root) {
        return Err(WorkspaceError::Validation(
            "theory/links.yaml does not stay inside the project".into(),
        ));
    }
    let file = fs::File::open(&path)?;
    let mut bytes = Vec::new();
    file.take(MAX_LINKS_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_LINKS_BYTES {
        return Err(WorkspaceError::Validation(
            "theory/links.yaml is larger than 1 MiB".into(),
        ));
    }
    let hash = hash_bytes(&bytes);
    std::str::from_utf8(&bytes)
        .map_err(|_| WorkspaceError::Validation("theory/links.yaml is not valid UTF-8".into()))?;
    Ok(YamlTarget {
        exists: true,
        bytes: Some(bytes),
        hash: Some(hash),
    })
}

pub(crate) fn hash_bytes(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    format!("sha256:{:x}", hasher.finalize())
}

pub(crate) fn conflict(
    code: &'static str,
    message: &str,
    expected_hash: Option<String>,
    actual_hash: Option<String>,
) -> WorkspaceError {
    WorkspaceError::Conflict(WorkspaceConflict {
        code,
        message: message.to_string(),
        expected_hash,
        actual_hash,
    })
}

pub(crate) fn backup_yaml_bytes(
    db_path: &Path,
    project_key: &str,
    bytes: &[u8],
) -> Result<PathBuf, WorkspaceError> {
    let data_dir = db_path.parent().unwrap_or_else(|| Path::new("."));
    let directory = data_dir.join("migration-backups").join(project_key);
    fs::create_dir_all(&directory)?;
    let stamp = now_ms();
    let mut attempt = 0u32;
    loop {
        let candidate = if attempt == 0 {
            directory.join(format!("{stamp}-links.yaml"))
        } else {
            directory.join(format!("{stamp}-{attempt}-links.yaml"))
        };
        if candidate.exists() {
            attempt += 1;
            continue;
        }
        let mut temp = NamedTempFile::new_in(&directory)?;
        temp.write_all(bytes)?;
        temp.as_file().sync_all()?;
        match temp.persist_noclobber(&candidate) {
            Ok(_) => return Ok(candidate),
            Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => {
                attempt += 1;
            }
            Err(error) => {
                return Err(WorkspaceError::Io(format!(
                    "cannot back up theory/links.yaml: {}",
                    error.error
                )))
            }
        }
    }
}

pub(crate) fn preserve_before_drawing(theory: &Path, bytes: &[u8]) -> Result<(), WorkspaceError> {
    let fingerprint = hash_bytes(bytes);
    let backup = theory.join(format!(".links.pre-v4-{}.bak", &fingerprint[7..23]));
    let mut copy = NamedTempFile::new_in(theory)?;
    copy.write_all(bytes)?;
    copy.as_file().sync_all()?;
    match copy.persist_noclobber(&backup) {
        Ok(_) => Ok(()),
        Err(error) => {
            if let Ok(metadata) = fs::symlink_metadata(&backup) {
                if metadata.file_type().is_file()
                    && metadata.len() == bytes.len() as u64
                    && fs::read(&backup).is_ok_and(|saved| saved == bytes)
                {
                    return Ok(());
                }
            }
            Err(WorkspaceError::Io(format!(
                "cannot write {}: {}",
                backup.display(),
                error.error
            )))
        }
    }
}

pub(crate) fn write_atomic(path: &Path, text: &str) -> Result<(), WorkspaceError> {
    let parent = path
        .parent()
        .ok_or_else(|| WorkspaceError::Io("theory/links.yaml has no parent directory".into()))?;
    fs::create_dir_all(parent)?;
    let mut temp = NamedTempFile::new_in(parent)?;
    temp.write_all(text.as_bytes())?;
    temp.as_file().sync_all()?;
    temp.persist(path).map_err(|error| {
        let detail = format!("cannot write {}: {}", path.display(), error.error);
        if error.error.kind() == std::io::ErrorKind::PermissionDenied {
            WorkspaceError::Io(format!(
                "项目为只读，无法保存关联；请检查目录权限。{detail}"
            ))
        } else {
            WorkspaceError::Io(detail)
        }
    })?;
    Ok(())
}

/// 存储错误转成领域层的应用错误，上层用问号运算符就能直接往上抛。
impl From<WorkspaceError> for heron_domain::AppError {
    fn from(error: WorkspaceError) -> Self {
        Self::Workspace(error.into())
    }
}
