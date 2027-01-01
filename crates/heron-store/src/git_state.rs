use super::*;

pub fn discover_repo(path: &Path) -> Option<git2::Repository> {
    git2::Repository::discover(path).ok()
}

/// Git state of a project folder that is the root of its own worktree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectGitState {
    pub branch: Option<String>,
    pub revision: Option<String>,
    pub dirty: bool,
}

/// Read the branch, short revision, and tracked-change state of `root`.
///
/// Uses git2 only, so opening an untrusted project never runs a program
/// configured in the repository, such as the `core.fsmonitor` hook that
/// `git status` would execute. Returns `None` when `root` is not the
/// worktree root of its own repository, or the repository cannot be read.
/// A status query that fails counts as dirty, so the result never claims a
/// clean worktree from an error.
pub fn project_git_state(root: &Path) -> Option<ProjectGitState> {
    let root = root.canonicalize().ok()?;
    let repo = git2::Repository::discover(&root).ok()?;
    let workdir = repo.workdir()?.canonicalize().ok()?;
    if workdir != root {
        // A nested project inside another repository is not committed separately.
        return None;
    }
    let head = repo.head();
    let branch = match &head {
        Ok(head) if head.is_branch() => head.shorthand().map(str::to_string),
        Ok(_) => None,
        Err(error) if error.code() == git2::ErrorCode::UnbornBranch => {
            // An unborn branch has no commit, but its symbolic HEAD still
            // names the branch the user initialized.
            repo.find_reference("HEAD")
                .ok()
                .and_then(|head| head.symbolic_target().map(str::to_string))
                .and_then(|target| target.strip_prefix("refs/heads/").map(str::to_string))
        }
        Err(_) => None,
    };
    let revision = head
        .as_ref()
        .ok()
        .and_then(|head| head.peel_to_commit().ok())
        .and_then(|commit| commit.as_object().short_id().ok())
        .and_then(|id| id.as_str().map(str::to_string));
    let mut options = git2::StatusOptions::new();
    // Match `git status --porcelain --untracked-files=no`.
    options.include_untracked(false).include_ignored(false);
    // A failed status query means the working tree cannot be proven clean, so
    // report dirty instead of claiming a clean checkout from an error.
    let dirty = repo.statuses(Some(&mut options)).map_or(true, |statuses| {
        statuses
            .iter()
            .any(|entry| !is_untracked_submodule_change(&repo, &entry))
    });
    Some(ProjectGitState {
        branch,
        revision,
        dirty,
    })
}

/// libgit2 reports a submodule entry when its workdir contains only untracked
/// files, while `git status --untracked-files=no` hides that case. Keep every
/// other submodule change visible, including a different checked-out commit.
pub(super) fn is_untracked_submodule_change(
    repo: &git2::Repository,
    entry: &git2::StatusEntry<'_>,
) -> bool {
    let Some(path) = entry.path() else {
        return false;
    };
    let Ok(submodule) = repo.find_submodule(path) else {
        return false;
    };
    let Some(name) = submodule.name() else {
        return false;
    };
    let Ok(status) = repo.submodule_status(name, submodule.ignore_rule()) else {
        return false;
    };
    let changed = git2::SubmoduleStatus::INDEX_ADDED
        | git2::SubmoduleStatus::INDEX_DELETED
        | git2::SubmoduleStatus::INDEX_MODIFIED
        | git2::SubmoduleStatus::WD_ADDED
        | git2::SubmoduleStatus::WD_DELETED
        | git2::SubmoduleStatus::WD_MODIFIED
        | git2::SubmoduleStatus::WD_INDEX_MODIFIED
        | git2::SubmoduleStatus::WD_WD_MODIFIED;
    (status & changed).is_empty()
}
