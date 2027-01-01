use super::*;

pub(super) fn changed_error() -> ProjectError {
    ProjectError::Unavailable("File changed during reading. Retry.".into())
}

pub(super) fn file_state(file: &File) -> Result<FileState, ProjectError> {
    let metadata = file
        .metadata()
        .map_err(|_| ProjectError::Unavailable("Cannot inspect this project file.".into()))?;
    if !metadata.is_file() {
        return Err(ProjectError::Unavailable(
            "Expected a regular project file.".into(),
        ));
    }
    let links = heron_exec::file_link_count(file)
        .ok_or_else(|| ProjectError::Unavailable("Cannot inspect this project file.".into()))?;
    if links != 1 {
        return Err(ProjectError::Unavailable(
            "Hard-linked project files are not readable.".into(),
        ));
    }
    let identity = heron_exec::file_identity(file)
        .ok_or_else(|| ProjectError::Unavailable("Cannot inspect this project file.".into()))?;
    let modified = metadata
        .modified()
        .map_err(|_| ProjectError::Unavailable("Cannot inspect this project file.".into()))?;
    Ok(FileState {
        identity,
        links,
        len: metadata.len(),
        modified,
    })
}

pub(super) fn path_matches_handle(file: &File, path: &std::path::Path) -> bool {
    let Ok(path_file) = File::open(path) else {
        return false;
    };
    if !path_file
        .metadata()
        .is_ok_and(|metadata| metadata.is_file())
        || heron_exec::file_link_count(&path_file) != Some(1)
    {
        return false;
    }
    match (
        heron_exec::file_identity(file),
        heron_exec::file_identity(&path_file),
    ) {
        (Some(handle), Some(on_disk)) => handle == on_disk,
        _ => false,
    }
}

pub(super) fn verify_file_unchanged(
    target: &std::path::Path,
    canonical: &std::path::Path,
    file: &File,
    expected: &FileState,
) -> Result<(), ProjectError> {
    if file_state(file)? != *expected {
        return Err(changed_error());
    }
    if fs::canonicalize(target).map_err(|_| changed_error())? != canonical
        || !path_matches_handle(file, canonical)
    {
        return Err(changed_error());
    }
    Ok(())
}

pub(super) fn read_checked_file(
    target: &std::path::Path,
    canonical: &std::path::Path,
    file: File,
    expected: &FileState,
    max_bytes: u64,
) -> Result<Vec<u8>, ProjectError> {
    verify_file_unchanged(target, canonical, &file, expected)?;
    let mut bytes = Vec::new();
    (&file)
        .take(max_bytes + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| ProjectError::Unavailable("Cannot read this project file.".into()))?;
    if bytes.len() as u64 != expected.len || bytes.len() as u64 > max_bytes {
        return Err(changed_error());
    }
    verify_file_unchanged(target, canonical, &file, expected)?;
    Ok(bytes)
}
