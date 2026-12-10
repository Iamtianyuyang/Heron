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
    let dirty = repo.statuses(Some(&mut options)).is_ok_and(|statuses| {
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
fn is_untracked_submodule_change(repo: &git2::Repository, entry: &git2::StatusEntry<'_>) -> bool {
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

pub fn revision(plugin_root: &Path) -> Result<Revision, String> {
    if let Some(repo) = discover_repo(plugin_root) {
        if let Some(commit) = repo.head().ok().and_then(|head| head.target()) {
            let dirty = plugin_is_dirty(&repo, plugin_root)?;
            return Ok(Revision {
                id: commit.to_string(),
                kind: RevisionKind::Git,
                dirty,
            });
        }
    }
    Ok(Revision {
        id: content_hash(plugin_root)?,
        kind: RevisionKind::ContentHash,
        dirty: false,
    })
}

fn plugin_is_dirty(repo: &git2::Repository, plugin_root: &Path) -> Result<bool, String> {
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

/// Hash the readable files under `plugin_root`.
///
/// The walk is bounded to 64 directory levels and 8,192 discovered files so
/// an untrusted plugin tree cannot exhaust the thread stack. Files that
/// cannot be resolved or read are excluded from the hash instead of failing
/// the whole plugin; the indexer reports them as per-file diagnostics.
pub fn content_hash(plugin_root: &Path) -> Result<String, String> {
    content_hash_with(plugin_root, Limits::default())
}

#[derive(Debug, Clone, Copy)]
struct Limits {
    max_directory_depth: usize,
    max_discovered_files: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_directory_depth: 64,
            max_discovered_files: 8_192,
        }
    }
}

fn content_hash_with(plugin_root: &Path, limits: Limits) -> Result<String, String> {
    let root = plugin_root
        .canonicalize()
        .map_err(|error| error.to_string())?;
    let mut files = Vec::new();
    collect_files(&root, &limits, &mut files)?;
    files.sort();
    let mut hasher = Sha256::new();
    for file in files {
        let relative = file
            .strip_prefix(&root)
            .map_err(|error| error.to_string())?
            .to_string_lossy()
            .replace('\\', "/");
        // Hash each file into a clone so a read error can drop the file
        // without leaving partial bytes in the plugin hash. A file that
        // cannot be read cannot contribute symbols; the indexer reports it.
        let mut candidate = hasher.clone();
        candidate.update(relative.as_bytes());
        candidate.update([0]);
        let Ok(mut handle) = fs::File::open(&file) else {
            continue;
        };
        let mut buffer = [0_u8; 64 * 1024];
        let mut readable = true;
        loop {
            match handle.read(&mut buffer) {
                Ok(0) => break,
                Ok(read) => candidate.update(&buffer[..read]),
                Err(_) => {
                    readable = false;
                    break;
                }
            }
        }
        if readable {
            hasher = candidate;
        }
    }
    Ok(format!("{:x}", hasher.finalize()))
}

fn collect_files(root: &Path, limits: &Limits, files: &mut Vec<PathBuf>) -> Result<(), String> {
    let mut stack = vec![(root.to_path_buf(), 0_usize)];
    let mut discovered = 0_usize;
    while let Some((directory, depth)) = stack.pop() {
        let entries = fs::read_dir(&directory)
            .map_err(|error| format!("cannot read `{}`: {error}", directory.display()))?;
        for entry in entries {
            let entry = entry.map_err(|error| {
                format!("cannot read an entry of `{}`: {error}", directory.display())
            })?;
            let path = entry.path();
            let file_type = entry
                .file_type()
                .map_err(|error| format!("cannot inspect `{}`: {error}", path.display()))?;
            if file_type.is_dir() {
                let name = entry.file_name().to_string_lossy().to_string();
                if EXCLUDED_DIRS.contains(&name.as_str()) {
                    continue;
                }
                if depth + 1 > limits.max_directory_depth {
                    return Err(format!(
                        "plugin `{}` exceeds the {} directory depth limit",
                        root.display(),
                        limits.max_directory_depth
                    ));
                }
                stack.push((path, depth + 1));
            } else if file_type.is_file() {
                // The project lock is runtime state, not project content: it
                // changes every session, and on Windows its mandatory byte-range
                // lock makes it unreadable while the project is open.
                if entry.file_name().to_str() == Some(".heron.lock") {
                    continue;
                }
                discovered += 1;
                if discovered > limits.max_discovered_files {
                    return Err(format!(
                        "plugin `{}` exceeds the {} discovered-file limit",
                        root.display(),
                        limits.max_discovered_files
                    ));
                }
                // A file that cannot be resolved (deleted, locked, or a
                // dangling link) cannot be read either; skip it so the hash
                // covers the readable set instead of failing the whole plugin.
                let Ok(canonical) = path.canonicalize() else {
                    continue;
                };
                if canonical.starts_with(root) {
                    files.push(canonical);
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovers_workspace_repository() {
        assert!(super::discover_repo(Path::new(env!("CARGO_MANIFEST_DIR"))).is_some());
    }

    #[test]
    fn reports_git_revision_for_directory_in_repository() {
        let revision = revision(Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();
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

    #[test]
    fn content_hash_ignores_the_project_lock_file() {
        let temp = tempfile::tempdir().unwrap();
        fs::write(temp.path().join("a.txt"), "one").unwrap();
        let before = content_hash(temp.path()).unwrap();
        fs::write(temp.path().join(".heron.lock"), "first").unwrap();
        assert_eq!(content_hash(temp.path()).unwrap(), before);
        fs::write(temp.path().join(".heron.lock"), "second").unwrap();
        assert_eq!(content_hash(temp.path()).unwrap(), before);
    }

    fn git(root: &Path, args: &[&str]) -> String {
        let output = std::process::Command::new("git")
            .arg("-C")
            .arg(root)
            .args(args)
            .output()
            .expect("git must be installed for fixture setup");
        assert!(
            output.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_string()
    }

    fn init_repo(root: &Path) {
        fs::create_dir_all(root).unwrap();
        git(root, &["init", "-q", "-b", "main"]);
        fs::write(root.join("tracked.txt"), "one\n").unwrap();
        git(root, &["add", "tracked.txt"]);
        git(
            root,
            &[
                "-c",
                "user.email=test@example.com",
                "-c",
                "user.name=Test",
                "-c",
                "commit.gpgsign=false",
                "commit",
                "-qm",
                "init",
            ],
        );
    }

    #[cfg(windows)]
    fn fsmonitor_script(directory: &Path, marker: &Path) -> PathBuf {
        let script = directory.join("fsmonitor.cmd");
        let marker = marker.to_string_lossy().replace('\\', "/");
        fs::write(&script, format!("@echo off\r\necho ran > \"{marker}\"\r\n")).unwrap();
        script
    }

    #[cfg(not(windows))]
    fn fsmonitor_script(directory: &Path, marker: &Path) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let script = directory.join("fsmonitor.sh");
        fs::write(
            &script,
            format!("#!/bin/sh\necho ran > \"{}\"\n", marker.display()),
        )
        .unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        script
    }

    #[test]
    fn reads_project_git_state_without_running_fsmonitor() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        init_repo(root);
        let head = git(root, &["rev-parse", "HEAD"]);
        let marker = temp.path().join("fsmonitor-ran");
        let script = fsmonitor_script(temp.path(), &marker);
        let hook = script.to_string_lossy().replace('\\', "/");
        git(root, &["config", "core.fsmonitor", &hook]);

        // The fixture must be able to run the monitor; otherwise a missing
        // marker would not prove anything.
        git(root, &["status", "--porcelain", "--untracked-files=no"]);
        assert!(marker.exists(), "fsmonitor fixture did not run under git");
        fs::remove_file(&marker).unwrap();

        let state = project_git_state(root).unwrap();
        assert_eq!(state.branch.as_deref(), Some("main"));
        let revision = state.revision.as_deref().unwrap();
        assert!(head.starts_with(revision));
        assert!(revision.len() >= 7);
        assert!(!state.dirty);
        assert!(!marker.exists(), "project_git_state ran core.fsmonitor");
    }

    #[test]
    fn reports_tracked_changes_but_not_untracked_files_as_dirty() {
        let temp = tempfile::tempdir().unwrap();
        init_repo(temp.path());
        assert!(!project_git_state(temp.path()).unwrap().dirty);

        fs::write(temp.path().join("untracked.txt"), "new\n").unwrap();
        assert!(!project_git_state(temp.path()).unwrap().dirty);

        fs::write(temp.path().join("tracked.txt"), "two\n").unwrap();
        assert!(project_git_state(temp.path()).unwrap().dirty);

        // Staged changes count too, like `git status --porcelain -uno`.
        git(temp.path(), &["checkout", "--", "tracked.txt"]);
        fs::write(temp.path().join("staged.txt"), "new\n").unwrap();
        git(temp.path(), &["add", "staged.txt"]);
        assert!(project_git_state(temp.path()).unwrap().dirty);
    }

    #[test]
    fn ignores_untracked_content_inside_a_submodule() {
        let temp = tempfile::tempdir().unwrap();
        let origin = temp.path().join("sub-origin");
        init_repo(&origin);
        let superproject = temp.path().join("super");
        init_repo(&superproject);
        git(
            &superproject,
            &[
                "-c",
                "protocol.file.allow=always",
                "submodule",
                "add",
                origin.to_str().unwrap(),
                "sub",
            ],
        );
        git(
            &superproject,
            &[
                "-c",
                "user.email=test@example.com",
                "-c",
                "user.name=Test",
                "commit",
                "-qm",
                "add submodule",
            ],
        );
        assert!(!project_git_state(&superproject).unwrap().dirty);

        fs::write(superproject.join("sub/untracked.txt"), "new\n").unwrap();
        let cli = git(
            &superproject,
            &["status", "--porcelain", "--untracked-files=no"],
        );
        assert!(cli.is_empty(), "git -uno unexpectedly reports: {cli}");
        assert!(!project_git_state(&superproject).unwrap().dirty);

        fs::write(superproject.join("sub/tracked.txt"), "two\n").unwrap();
        let cli = git(
            &superproject,
            &["status", "--porcelain", "--untracked-files=no"],
        );
        assert!(!cli.is_empty());
        assert!(project_git_state(&superproject).unwrap().dirty);
    }

    #[test]
    fn reports_no_git_state_for_a_project_nested_in_another_repository() {
        let temp = tempfile::tempdir().unwrap();
        let outer = temp.path().join("outer");
        init_repo(&outer);
        let inner = outer.join("inner");
        fs::create_dir(&inner).unwrap();
        assert!(project_git_state(&inner).is_none());
        assert!(project_git_state(&outer).is_some());
    }

    #[test]
    fn handles_detached_unborn_bare_and_missing_repositories() {
        let temp = tempfile::tempdir().unwrap();

        let detached = temp.path().join("detached");
        init_repo(&detached);
        git(&detached, &["checkout", "-q", "--detach", "HEAD"]);
        let state = project_git_state(&detached).unwrap();
        assert!(state.branch.is_none());
        assert!(state.revision.is_some());

        let unborn = temp.path().join("unborn");
        fs::create_dir(&unborn).unwrap();
        git(&unborn, &["init", "-q", "-b", "main"]);
        let state = project_git_state(&unborn).unwrap();
        assert_eq!(state.branch.as_deref(), Some("main"));
        assert!(state.revision.is_none());
        assert!(!state.dirty);

        git(temp.path(), &["init", "-q", "--bare", "bare.git"]);
        assert!(project_git_state(&temp.path().join("bare.git")).is_none());
        assert!(project_git_state(&temp.path().join("missing")).is_none());
    }

    #[test]
    fn bounds_the_directory_depth_before_hashing() {
        let temp = tempfile::tempdir().unwrap();
        let mut directory = temp.path().to_path_buf();
        for _ in 0..10 {
            directory = directory.join("d");
            fs::create_dir(&directory).unwrap();
        }

        let error = content_hash_with(
            temp.path(),
            Limits {
                max_directory_depth: 4,
                ..Limits::default()
            },
        )
        .unwrap_err();
        assert!(error.contains("4 directory depth limit"), "{error}");
    }

    #[test]
    fn walks_a_deep_tree_without_recursing_on_the_thread_stack() {
        // Recursion over this tree overflows a small stack and aborts the
        // test process; the bounded worklist instead returns the depth error.
        const DEPTH: usize = 1_500;
        let temp = tempfile::tempdir().unwrap();
        let mut directory = temp.path().to_path_buf();
        let mut created = Vec::with_capacity(DEPTH);
        for _ in 0..DEPTH {
            directory = directory.join("d");
            fs::create_dir(&directory).unwrap();
            created.push(directory.clone());
        }

        let root = temp.path().to_path_buf();
        let result = std::thread::Builder::new()
            .stack_size(128 * 1024)
            .spawn(move || content_hash(&root))
            .unwrap()
            .join();

        for path in created.iter().rev() {
            fs::remove_dir(path).unwrap();
        }

        let error = result
            .expect("the directory walk must not overflow its thread stack")
            .unwrap_err();
        assert!(error.contains("64 directory depth limit"), "{error}");
    }

    #[test]
    fn hashes_the_readable_files_when_one_file_cannot_be_read() {
        let temp = tempfile::tempdir().unwrap();
        fs::write(temp.path().join("readable.py"), "print('hi')\n").unwrap();
        let unreadable = temp.path().join("secret.py");
        fs::write(&unreadable, "print('secret')\n").unwrap();

        #[cfg(windows)]
        let lock = {
            use std::os::windows::fs::OpenOptionsExt;
            let lock = fs::OpenOptions::new()
                .read(true)
                .share_mode(0)
                .open(&unreadable)
                .unwrap();
            assert!(
                fs::File::open(&unreadable).is_err(),
                "the exclusive handle must block reads of the fixture"
            );
            lock
        };
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&unreadable, fs::Permissions::from_mode(0o000)).unwrap();
            assert!(
                fs::File::open(&unreadable).is_err(),
                "the fixture must make the file unreadable"
            );
        }

        let with_unreadable = content_hash(temp.path()).unwrap();

        #[cfg(windows)]
        drop(lock);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&unreadable, fs::Permissions::from_mode(0o600)).unwrap();
        }
        fs::remove_file(&unreadable).unwrap();
        let without = content_hash(temp.path()).unwrap();
        assert_eq!(
            with_unreadable, without,
            "a file that cannot be read must not change the hash"
        );
    }
}
