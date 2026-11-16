pub mod db;

pub use db::{ArtifactRecord, Database, NewRun, RunRecord};

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

const EXCLUDED_DIRS: [&str; 3] = [".git", "__pycache__", "target"];

pub fn discover_repo(path: &Path) -> Option<git2::Repository> {
    git2::Repository::discover(path).ok()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RevisionKind {
    Git,
    ContentHash,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Revision {
    pub id: String,
    pub kind: RevisionKind,
    pub dirty: bool,
}

pub fn revision(module_root: &Path) -> Result<Revision, String> {
    if let Some(repo) = discover_repo(module_root) {
        if let Some(commit) = repo.head().ok().and_then(|head| head.target()) {
            let dirty = module_is_dirty(&repo, module_root)?;
            return Ok(Revision {
                id: commit.to_string(),
                kind: RevisionKind::Git,
                dirty,
            });
        }
    }
    Ok(Revision {
        id: content_hash(module_root)?,
        kind: RevisionKind::ContentHash,
        dirty: false,
    })
}

fn module_is_dirty(repo: &git2::Repository, module_root: &Path) -> Result<bool, String> {
    let workdir = repo
        .workdir()
        .ok_or_else(|| "bare repository".to_string())?;
    let workdir = workdir.canonicalize().map_err(|error| error.to_string())?;
    let module_root = module_root
        .canonicalize()
        .map_err(|error| error.to_string())?;
    let relative = module_root
        .strip_prefix(&workdir)
        .map_err(|_| "module is outside the repository worktree".to_string())?;
    let statuses = repo.statuses(None).map_err(|error| error.to_string())?;
    Ok(statuses.iter().any(|entry| {
        entry
            .path()
            .is_some_and(|path| Path::new(path).starts_with(relative))
    }))
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    format!("{:x}", hasher.finalize())
}

pub fn content_hash(module_root: &Path) -> Result<String, String> {
    let root = module_root
        .canonicalize()
        .map_err(|error| error.to_string())?;
    let mut files = Vec::new();
    collect_files(&root, &root, &mut files)?;
    files.sort();
    let mut hasher = Sha256::new();
    for file in files {
        let relative = file
            .strip_prefix(&root)
            .map_err(|error| error.to_string())?
            .to_string_lossy()
            .replace('\\', "/");
        hasher.update(relative.as_bytes());
        hasher.update([0]);
        let mut handle = fs::File::open(&file).map_err(|error| error.to_string())?;
        let mut buffer = [0_u8; 64 * 1024];
        loop {
            let read = handle
                .read(&mut buffer)
                .map_err(|error| error.to_string())?;
            if read == 0 {
                break;
            }
            hasher.update(&buffer[..read]);
        }
    }
    Ok(format!("{:x}", hasher.finalize()))
}

fn collect_files(root: &Path, directory: &Path, files: &mut Vec<PathBuf>) -> Result<(), String> {
    for entry in fs::read_dir(directory).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        let path = entry.path();
        let file_type = entry.file_type().map_err(|error| error.to_string())?;
        if file_type.is_dir() {
            let name = entry.file_name().to_string_lossy().to_string();
            if !EXCLUDED_DIRS.contains(&name.as_str()) {
                collect_files(root, &path, files)?;
            }
        } else if file_type.is_file() {
            let canonical = path.canonicalize().map_err(|error| error.to_string())?;
            if canonical.starts_with(root) {
                files.push(canonical);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example_root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../modules/acoustic2d")
            .canonicalize()
            .unwrap()
    }

    #[test]
    fn discovers_workspace_repository() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"));
        assert!(super::discover_repo(path).is_some());
    }

    #[test]
    fn reports_git_revision_for_module_in_repository() {
        let revision = revision(&example_root()).unwrap();
        assert_eq!(revision.kind, RevisionKind::Git);
        assert_eq!(revision.id.len(), 40);
        assert!(revision
            .id
            .chars()
            .all(|character| character.is_ascii_hexdigit()));
    }

    #[test]
    fn content_hash_tracks_file_changes() {
        let temp = tempfile::tempdir().unwrap();
        fs::write(temp.path().join("a.txt"), "one").unwrap();
        let first = content_hash(temp.path()).unwrap();
        fs::write(temp.path().join("a.txt"), "two").unwrap();
        let second = content_hash(temp.path()).unwrap();
        assert_ne!(first, second);
        let revision = revision(temp.path()).unwrap();
        assert_eq!(revision.kind, RevisionKind::ContentHash);
        assert_eq!(revision.id.len(), 64);
    }
}
