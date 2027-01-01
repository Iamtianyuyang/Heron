use super::*;
use limits::*;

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
