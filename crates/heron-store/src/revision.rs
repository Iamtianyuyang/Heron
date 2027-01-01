use super::limits::*;
use super::*;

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

/// Revision of a plugin root, used by plugin commands and plugin runs.
///
/// Non-Git plugins use the strict plugin content budget.
pub fn revision(plugin_root: &Path) -> Result<Revision, String> {
    revision_with(plugin_root, Limits::plugins())
}

/// Revision of a project root, used as run provenance.
///
/// Heron-created projects are usually not Git repositories, and they can
/// legitimately hold datasets and build output. The project budget is larger
/// than the plugin budget so an ordinary project does not fail to start; a
/// tree beyond it is still an explicit bounded error.
pub fn project_revision(root: &Path) -> Result<Revision, String> {
    revision_with(root, Limits::projects())
}

pub(super) fn revision_with(root: &Path, limits: Limits) -> Result<Revision, String> {
    if let Some(repo) = discover_repo(root) {
        if let Some(commit) = repo.head().ok().and_then(|head| head.target()) {
            let dirty = plugin_is_dirty(&repo, root)?;
            return Ok(Revision {
                id: commit.to_string(),
                kind: RevisionKind::Git,
                dirty,
            });
        }
    }
    Ok(Revision {
        id: content_hash_with(root, limits)?,
        kind: RevisionKind::ContentHash,
        dirty: false,
    })
}

/// Whether content under `plugin_root` has uncommitted changes in `repo`.
///
/// Tracked modifications and untracked files mark the revision dirty; ignored
/// files do not. `PROJECT_LOCK_FILE` is runtime state held in an open project
/// root, so it never marks a revision dirty even when it is untracked.
pub(super) fn plugin_is_dirty(repo: &git2::Repository, plugin_root: &Path) -> Result<bool, String> {
    let workdir = repo
        .workdir()
        .ok_or_else(|| "bare repository".to_string())?;
    let workdir = workdir.canonicalize().map_err(|error| error.to_string())?;
    let plugin_root = plugin_root
        .canonicalize()
        .map_err(|error| error.to_string())?;
    let relative = plugin_root
        .strip_prefix(&workdir)
        .map_err(|_| "plugin is outside the repository worktree".to_string())?;
    let lock = relative.join(PROJECT_LOCK_FILE);
    let mut options = git2::StatusOptions::new();
    // libgit2's defaults also include ignored entries, which would mark a
    // plugin dirty forever once it holds a `__pycache__/` or similar.
    options
        .include_untracked(true)
        .include_ignored(false)
        .recurse_untracked_dirs(true);
    let statuses = repo
        .statuses(Some(&mut options))
        .map_err(|error| error.to_string())?;
    Ok(statuses.iter().any(|entry| {
        entry.path().is_some_and(|path| {
            let path = Path::new(path);
            path.starts_with(relative) && path != lock
        })
    }))
}
