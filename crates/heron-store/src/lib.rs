pub mod agent;
pub mod db;
pub mod paper;
pub mod workcopy;
pub mod workspace;

pub use agent::{
    AgentFileChangeRecord, AgentFileChangeStatus, AgentFinish, AgentMessageKind,
    AgentMessageRecord, AgentMessageRole, AgentPermissionOption, AgentPermissionPolicy,
    AgentPermissionRequestRecord, AgentPermissionStatus, AgentRunDetail, AgentRunRecord,
    AgentRunStatus, NewAgentFileChange, NewAgentMessage, NewAgentPermissionRequest, NewAgentRun,
    AGENT_RUNTIMES, MAX_AGENT_ERROR_BYTES, MAX_AGENT_FILE_CHANGES_PER_RUN,
    MAX_AGENT_FILE_PATH_BYTES, MAX_AGENT_FILE_TEXT_BYTES, MAX_AGENT_LIST_LIMIT,
    MAX_AGENT_MESSAGES_PER_RUN, MAX_AGENT_MESSAGE_BYTES, MAX_AGENT_OPTION_BYTES,
    MAX_AGENT_PAYLOAD_BYTES, MAX_AGENT_PERMISSIONS_PER_RUN, MAX_AGENT_PERMISSION_OPTIONS,
    MAX_AGENT_PERMISSION_TITLE_BYTES, MAX_AGENT_PROMPT_BYTES, MAX_AGENT_RUNTIME_BYTES,
    MAX_AGENT_RUN_ID_BYTES,
};
pub use db::{ArtifactRecord, Database, NewRun, RunFinish, RunLifecycleError, RunRecord};
pub use workspace::{
    AnnotationChange, AnnotationColor, AnnotationPoint, AnnotationRect, AnnotationShape,
    CollapsedPane, HistoryEntity, HistoryEntityKind, HistoryEntry, LoadedRegistry, MarginPosition,
    PdfAnnotation, PdfAnnotationDraft, ProjectState, ReadingPairPreference, ReadingPosition,
    ReadingPreferences, ReadingSelection, ReadingState, SidebarLayout, SourceDraft,
    SourceDraftPath, SplitLayout, StickyAnchor, StickyChange, StickyNote, StrokeMode,
    WorkspaceConflict, WorkspaceError, YamlExportResult, YamlImportResult, ANNOTATION_PPM,
    WORKSPACE_SCHEMA_VERSION,
};

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

// The walk skips runtime and build directories with the same rule the symbol
// index uses (`heron_domain::exclusions`), so a revision and the index keyed
// by it always read the same tree.

/// Runtime lock file held in an open project root while Heron uses it.
///
/// It is not project content: it changes every session, and on Windows its
/// mandatory byte-range lock makes it unreadable while the project is open.
/// The content hash and the Git dirty flag both exclude it.
pub const PROJECT_LOCK_FILE: &str = ".heron.lock";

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

fn revision_with(root: &Path, limits: Limits) -> Result<Revision, String> {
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

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    format!("{:x}", hasher.finalize())
}

/// Hash the content of a plugin tree with the strict plugin budget.
///
/// The walk is bounded to 64 directory levels, 8,192 discovered files, and
/// 8,192 discovered directories, so an untrusted tree cannot exhaust the
/// thread stack or hold an unbounded worklist. Each file is hashed into its
/// own SHA-256 and the tree hash records the relative path, a frame tag, and
/// that digest, so different trees keep different revisions. A file that
/// cannot be resolved or read, or that is larger than 2 MiB, contributes its
/// path and a skip tag instead of failing the whole tree; exceeding the
/// 64 MiB total content cap fails with one error naming the limit.
pub fn content_hash(plugin_root: &Path) -> Result<String, String> {
    content_hash_with(plugin_root, Limits::plugins())
}

#[derive(Debug, Clone, Copy)]
struct Limits {
    noun: &'static str,
    max_directory_depth: usize,
    max_discovered_files: usize,
    max_discovered_directories: usize,
    max_file_bytes: u64,
    max_total_bytes: u64,
}

impl Limits {
    /// Plugin revisions key the symbol cache, so their budget stays strict.
    fn plugins() -> Self {
        Self {
            noun: "plugin",
            max_directory_depth: 64,
            max_discovered_files: 8_192,
            max_discovered_directories: 8_192,
            max_file_bytes: 2 * 1024 * 1024,
            max_total_bytes: 64 * 1024 * 1024,
        }
    }

    /// Project roots can hold datasets and build output; the budget is larger
    /// but still bounds the walk and the bytes read before a run starts.
    fn projects() -> Self {
        Self {
            noun: "project",
            max_directory_depth: 64,
            max_discovered_files: 65_536,
            max_discovered_directories: 65_536,
            max_file_bytes: 256 * 1024 * 1024,
            max_total_bytes: 2 * 1024 * 1024 * 1024,
        }
    }
}

impl Default for Limits {
    fn default() -> Self {
        Self::plugins()
    }
}

fn limit_label(limit: u64) -> String {
    if limit.is_multiple_of(1024 * 1024) {
        format!("{} MiB", limit / (1024 * 1024))
    } else if limit.is_multiple_of(1024) {
        format!("{} KiB", limit / 1024)
    } else {
        format!("{limit} bytes")
    }
}

// Frame tags keep a readable file, an unreadable file, and a file over the
// per-file cap distinct, so "present but skipped" never hashes like "absent".
const FILE_HASHED: u8 = 1;
const FILE_UNREADABLE: u8 = 2;
const FILE_TOO_LARGE: u8 = 3;

struct HashFile {
    path: PathBuf,
    relative: String,
    resolvable: bool,
}

fn content_hash_with(plugin_root: &Path, limits: Limits) -> Result<String, String> {
    let root = plugin_root
        .canonicalize()
        .map_err(|error| error.to_string())?;
    let mut files = Vec::new();
    collect_files(&root, &limits, &mut files)?;
    files.sort_by(|left, right| left.relative.cmp(&right.relative));
    let mut hasher = Sha256::new();
    // Every byte actually read counts here, including the chunk that crosses
    // the per-file cap and the prefix of a file that then fails: otherwise a
    // tree of over-cap files would be charged nothing and could read far past
    // the total budget.
    let mut inspected_bytes = 0_u64;
    for file in files {
        let mut content = Sha256::new();
        let mut file_bytes = 0_u64;
        let mut tag = FILE_UNREADABLE;
        if file.resolvable {
            if let Ok(mut handle) = fs::File::open(&file.path) {
                tag = FILE_HASHED;
                let mut buffer = [0_u8; 64 * 1024];
                loop {
                    match handle.read(&mut buffer) {
                        Ok(0) => break,
                        Ok(read) => {
                            file_bytes += read as u64;
                            inspected_bytes += read as u64;
                            if inspected_bytes > limits.max_total_bytes {
                                return Err(format!(
                                    "{} `{}` exceeds the {} total content limit",
                                    limits.noun,
                                    root.display(),
                                    limit_label(limits.max_total_bytes)
                                ));
                            }
                            if file_bytes > limits.max_file_bytes {
                                tag = FILE_TOO_LARGE;
                                break;
                            }
                            content.update(&buffer[..read]);
                        }
                        Err(_) => {
                            tag = FILE_UNREADABLE;
                            break;
                        }
                    }
                }
            }
        }
        hasher.update(file.relative.as_bytes());
        hasher.update([0]);
        hasher.update([tag]);
        if tag == FILE_HASHED {
            hasher.update(content.finalize());
        }
    }
    Ok(format!("{:x}", hasher.finalize()))
}

fn collect_files(root: &Path, limits: &Limits, files: &mut Vec<HashFile>) -> Result<(), String> {
    let mut stack = vec![(root.to_path_buf(), 0_usize)];
    let mut discovered_files = 0_usize;
    let mut discovered_directories = 0_usize;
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
                if heron_domain::is_runtime_dir(&entry.file_name()) {
                    continue;
                }
                if depth + 1 > limits.max_directory_depth {
                    return Err(format!(
                        "{} `{}` exceeds the {} directory depth limit",
                        limits.noun,
                        root.display(),
                        limits.max_directory_depth
                    ));
                }
                discovered_directories += 1;
                if discovered_directories > limits.max_discovered_directories {
                    return Err(format!(
                        "{} `{}` exceeds the {} discovered-directory limit",
                        limits.noun,
                        root.display(),
                        limits.max_discovered_directories
                    ));
                }
                stack.push((path, depth + 1));
            } else if file_type.is_file() {
                // The project lock is runtime state, not project content: it
                // changes every session, and on Windows its mandatory byte-range
                // lock makes it unreadable while the project is open.
                if entry.file_name().to_str() == Some(PROJECT_LOCK_FILE) {
                    continue;
                }
                discovered_files += 1;
                if discovered_files > limits.max_discovered_files {
                    return Err(format!(
                        "{} `{}` exceeds the {} discovered-file limit",
                        limits.noun,
                        root.display(),
                        limits.max_discovered_files
                    ));
                }
                // The same encoded relative path the index reports, so two
                // names that differ only in an invalid byte frame differently.
                let relative = heron_domain::paths::relative_path(root, &path);
                // A file that cannot be resolved (deleted, locked, or a
                // dangling link) still contributes its path and a skip tag so
                // the revision stays sensitive to the file set.
                match path.canonicalize() {
                    Ok(canonical) if canonical.starts_with(root) => files.push(HashFile {
                        path: canonical,
                        relative,
                        resolvable: true,
                    }),
                    Ok(_) => {}
                    Err(_) => files.push(HashFile {
                        path,
                        relative,
                        resolvable: false,
                    }),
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
        git(temp.path(), &["init", "-q", "-b", "main"]);
        fs::write(temp.path().join("a.txt"), "one").unwrap();
        let first = content_hash(temp.path()).unwrap();
        fs::write(temp.path().join("a.txt"), "two").unwrap();
        let second = content_hash(temp.path()).unwrap();
        assert_ne!(first, second);
        let revision = revision(temp.path()).unwrap();
        assert_eq!(revision.kind, RevisionKind::ContentHash);
        assert_eq!(revision.id.len(), 64);
        assert_eq!(revision.id, second);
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

    // The framing uses the same percent-encoded relative path as the index, so
    // two names that differ only in an invalid byte hash differently. With the
    // lossy framing both names became `a\u{FFFD}.py` and a same-size swap
    // reused the entry.
    #[cfg(unix)]
    #[test]
    fn content_hash_distinguishes_invalid_byte_file_names() {
        use std::ffi::OsString;
        use std::os::unix::ffi::OsStringExt;
        let temp = tempfile::tempdir().unwrap();
        fs::write(
            temp.path().join(OsString::from_vec(b"a\xff.py".to_vec())),
            "one",
        )
        .unwrap();
        let first = content_hash(temp.path()).unwrap();
        fs::remove_file(temp.path().join(OsString::from_vec(b"a\xff.py".to_vec()))).unwrap();
        fs::write(
            temp.path().join(OsString::from_vec(b"a\xfe.py".to_vec())),
            "one",
        )
        .unwrap();
        let second = content_hash(temp.path()).unwrap();
        assert_ne!(
            first, second,
            "a name that differs only in an invalid byte must change the hash"
        );
    }

    // Ordinary names keep the established framing: the relative path, a zero
    // separator, the hashed-file tag, and the file digest.
    #[test]
    fn content_hash_frames_ordinary_paths_unchanged() {
        let temp = tempfile::tempdir().unwrap();
        fs::create_dir(temp.path().join("sub")).unwrap();
        fs::write(temp.path().join("a.txt"), "one").unwrap();
        fs::write(temp.path().join("sub/b.md"), "two").unwrap();
        assert_eq!(
            content_hash(temp.path()).unwrap(),
            "182e3cdcad5876be33fdb7c77f57ab21e928c4d400d6207dad8811823ba3fef8"
        );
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

    fn commit_all(root: &Path, message: &str) {
        git(root, &["add", "-A"]);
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
                message,
            ],
        );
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

    #[test]
    fn git_revision_ignores_an_untracked_project_lock() {
        let temp = tempfile::tempdir().unwrap();
        init_repo(temp.path());
        fs::write(temp.path().join(PROJECT_LOCK_FILE), "locked").unwrap();
        let revision = revision(temp.path()).unwrap();
        assert_eq!(revision.kind, RevisionKind::Git);
        assert!(!revision.dirty);
    }

    #[test]
    fn git_revision_ignores_an_ignored_project_lock() {
        let temp = tempfile::tempdir().unwrap();
        init_repo(temp.path());
        fs::write(
            temp.path().join(".gitignore"),
            format!("{PROJECT_LOCK_FILE}\n"),
        )
        .unwrap();
        commit_all(temp.path(), "ignore the project lock");
        fs::write(temp.path().join(PROJECT_LOCK_FILE), "locked").unwrap();

        // Prove the fixture ignores the lock rather than merely missing it.
        let cli = git(temp.path(), &["status", "--porcelain", "--ignored"]);
        assert!(
            cli.contains(PROJECT_LOCK_FILE),
            "lock is not ignored: {cli}"
        );
        assert!(!revision(temp.path()).unwrap().dirty);
    }

    #[test]
    fn git_revision_dirty_tracks_content_but_not_ignored_files() {
        let temp = tempfile::tempdir().unwrap();
        init_repo(temp.path());
        assert!(!revision(temp.path()).unwrap().dirty);

        // An untracked source file is content, not runtime state.
        fs::write(temp.path().join("new.txt"), "new\n").unwrap();
        assert!(revision(temp.path()).unwrap().dirty);
        fs::remove_file(temp.path().join("new.txt")).unwrap();

        // A tracked modification is dirty.
        fs::write(temp.path().join("tracked.txt"), "two\n").unwrap();
        assert!(revision(temp.path()).unwrap().dirty);
        fs::write(temp.path().join("tracked.txt"), "one\n").unwrap();

        // An ignored build artifact is not.
        fs::write(temp.path().join(".gitignore"), "__pycache__/\n").unwrap();
        commit_all(temp.path(), "ignore build artifacts");
        fs::create_dir(temp.path().join("__pycache__")).unwrap();
        fs::write(temp.path().join("__pycache__/x.pyc"), "bytecode").unwrap();
        git(temp.path(), &["check-ignore", "-q", "__pycache__/x.pyc"]);
        assert!(!revision(temp.path()).unwrap().dirty);
    }

    #[test]
    fn git_revision_scopes_dirty_state_to_the_plugin_directory() {
        let temp = tempfile::tempdir().unwrap();
        let repository = temp.path().join("repo");
        init_repo(&repository);
        let plugin = repository.join("plugins/example");
        fs::create_dir_all(&plugin).unwrap();
        fs::write(plugin.join("main.py"), "print('hi')\n").unwrap();
        assert!(revision(&plugin).unwrap().dirty);

        commit_all(&repository, "add plugin");
        assert!(!revision(&plugin).unwrap().dirty);

        // Runtime state inside the plugin and untracked content at the
        // repository root are both outside the plugin's dirty scope.
        fs::write(plugin.join(PROJECT_LOCK_FILE), "locked").unwrap();
        fs::write(repository.join("root.txt"), "new\n").unwrap();
        assert!(!revision(&plugin).unwrap().dirty);

        fs::write(plugin.join("extra.py"), "print('more')\n").unwrap();
        assert!(revision(&plugin).unwrap().dirty);
    }

    #[test]
    fn project_git_state_reports_dirty_when_status_fails() {
        let temp = tempfile::tempdir().unwrap();
        init_repo(temp.path());
        assert!(!project_git_state(temp.path()).unwrap().dirty);

        // A corrupt index makes libgit2's status query fail; the view must not
        // claim a clean tree from a query it could not complete.
        fs::write(temp.path().join(".git/index"), b"corrupt index").unwrap();
        assert!(project_git_state(temp.path()).unwrap().dirty);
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
    fn keeps_the_revision_sensitive_to_an_unreadable_file() {
        let temp = tempfile::tempdir().unwrap();
        fs::write(temp.path().join("readable.py"), "print('hi')\n").unwrap();
        let unreadable = temp.path().join("secret.py");
        fs::write(&unreadable, "print('secret')\n").unwrap();

        // On Unix the mode bits make the open fail. On Windows an exclusive
        // handle also makes canonicalize fail, so the file is reported as
        // unreadable instead of being opened. Both paths must keep its path
        // in the hash.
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
        assert_eq!(
            content_hash(temp.path()).unwrap(),
            with_unreadable,
            "the same tree must hash deterministically"
        );

        #[cfg(windows)]
        drop(lock);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&unreadable, fs::Permissions::from_mode(0o600)).unwrap();
        }
        fs::remove_file(&unreadable).unwrap();
        let without = content_hash(temp.path()).unwrap();
        assert_ne!(
            with_unreadable, without,
            "a file that is present but unreadable must not hash like an absent file"
        );
    }

    #[test]
    fn bounds_the_directory_count() {
        let temp = tempfile::tempdir().unwrap();
        let mut directory = temp.path().to_path_buf();
        for _ in 0..10 {
            directory = directory.join("d");
            fs::create_dir(&directory).unwrap();
        }

        let error = content_hash_with(
            temp.path(),
            Limits {
                max_discovered_directories: 4,
                ..Limits::plugins()
            },
        )
        .unwrap_err();
        assert!(error.contains("4 discovered-directory limit"), "{error}");
    }

    #[test]
    fn marks_a_file_over_the_per_file_byte_limit() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("big.bin");
        fs::write(&path, vec![b'a'; 64]).unwrap();
        let limits = Limits {
            max_file_bytes: 32,
            ..Limits::plugins()
        };

        let with_file = content_hash_with(temp.path(), limits).unwrap();
        fs::write(&path, vec![b'b'; 64]).unwrap();
        assert_eq!(
            content_hash_with(temp.path(), limits).unwrap(),
            with_file,
            "content beyond the per-file cap is not hashed"
        );

        fs::remove_file(&path).unwrap();
        assert_ne!(
            content_hash_with(temp.path(), limits).unwrap(),
            with_file,
            "a file over the cap must still keep its path in the hash"
        );
    }

    #[test]
    fn errors_when_total_content_bytes_exceed_the_limit() {
        let temp = tempfile::tempdir().unwrap();
        fs::write(temp.path().join("one.bin"), vec![b'a'; 16]).unwrap();
        fs::write(temp.path().join("two.bin"), vec![b'b'; 16]).unwrap();
        let error = content_hash_with(
            temp.path(),
            Limits {
                max_total_bytes: 20,
                ..Limits::plugins()
            },
        )
        .unwrap_err();
        assert!(
            error.contains("20 bytes total content limit"),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn errors_when_over_cap_files_exceed_the_total_budget() {
        let temp = tempfile::tempdir().unwrap();
        for name in ["a.bin", "b.bin", "c.bin"] {
            fs::write(temp.path().join(name), vec![b'x'; 11]).unwrap();
        }
        let error = content_hash_with(
            temp.path(),
            Limits {
                max_file_bytes: 10,
                max_total_bytes: 25,
                ..Limits::plugins()
            },
        )
        .unwrap_err();
        assert!(
            error.contains("25 bytes total content limit"),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn errors_when_over_cap_files_exceed_the_plugin_total_budget() {
        // The review probe: 40 files one byte over the 2 MiB per-file cap sum
        // to 83,886,120 bytes, above the 64 MiB plugin total.
        const FILE_BYTES: u64 = 2 * 1024 * 1024 + 1;
        let temp = tempfile::tempdir().unwrap();
        for index in 0..40 {
            let file = fs::File::create(temp.path().join(format!("f{index:02}.bin"))).unwrap();
            file.set_len(FILE_BYTES).unwrap();
        }
        let error = content_hash(temp.path()).unwrap_err();
        assert!(
            error.contains("64 MiB total content limit"),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn content_hash_ignores_runtime_directories_in_any_case() {
        let temp = tempfile::tempdir().unwrap();
        fs::write(temp.path().join("a.txt"), "one").unwrap();
        let before = content_hash(temp.path()).unwrap();
        for directory in [".venv", "venv", "node_modules", "Target", "__pycache__"] {
            let path = temp.path().join(directory);
            fs::create_dir(&path).unwrap();
            fs::write(path.join("x.py"), "print('hidden')").unwrap();
        }
        assert_eq!(
            content_hash(temp.path()).unwrap(),
            before,
            "runtime directories are not project content"
        );
    }

    #[test]
    fn project_revision_allows_more_files_than_the_plugin_limit() {
        let temp = tempfile::tempdir().unwrap();
        git(temp.path(), &["init", "-q", "-b", "main"]);
        for index in 0..8_200 {
            fs::write(temp.path().join(format!("f{index}.txt")), "").unwrap();
        }

        let error = revision(temp.path()).unwrap_err();
        assert!(
            error.contains("8192 discovered-file limit"),
            "unexpected plugin error: {error}"
        );

        let project = project_revision(temp.path()).unwrap();
        assert_eq!(project.kind, RevisionKind::ContentHash);
        assert_eq!(project.id.len(), 64);
        assert!(!project.dirty);
    }
}
