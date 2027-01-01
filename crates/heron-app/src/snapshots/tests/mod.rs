use super::*;

use tempfile::tempdir;

fn setup() -> (tempfile::TempDir, PathBuf, PathBuf, SnapshotContext) {
    let temp = tempdir().unwrap();
    let root = temp.path().join("project");
    let data = temp.path().join("data");
    fs::create_dir_all(root.join("code/sub")).unwrap();
    fs::create_dir_all(root.join("theory")).unwrap();
    fs::create_dir_all(root.join("papers")).unwrap();
    fs::create_dir_all(root.join("node_modules")).unwrap();
    fs::create_dir_all(&data).unwrap();
    fs::write(
        root.join("project.yaml"),
        "schema_version: \"0.1\"\nname: Snapshot fixture\n",
    )
    .unwrap();
    fs::write(root.join("code/a.py"), "print('alpha')\n").unwrap();
    fs::write(root.join("code/sub/b.py"), "def beta():\n    return 1\n").unwrap();
    fs::write(root.join("theory/note.md"), "# Note\n").unwrap();
    fs::write(root.join("papers/paper.pdf"), b"%PDF-1.4\n").unwrap();
    fs::write(root.join("node_modules/runtime.js"), "runtime").unwrap();
    crate::open_project(&root, &data).unwrap().close().unwrap();
    let context = SnapshotContext::new(&root, &data, 11).unwrap();
    (temp, root, data, context)
}

#[test]
fn preview_compare_restore_and_fork_preserve_immutability_boundaries() {
    let (_temp, root, data, context) = setup();
    let base = context.preview(11).unwrap();
    assert!(!data.join("research-snapshots").exists());
    assert_eq!(base.id.len(), 64);
    assert_eq!(base.files.len(), 5);
    let captured = context.capture(11, false).unwrap();
    assert_eq!(captured.id, base.id);
    assert!(data.join("research-snapshots").is_dir());

    fs::write(root.join("code/a.py"), "print('local alpha')\n").unwrap();
    fs::write(root.join("code/sub/b.py"), "def beta():\n    return 2\n").unwrap();
    fs::write(root.join("code/added.py"), "print('later')\n").unwrap();
    fs::write(root.join("theory/note.md"), "# Local note\n").unwrap();
    let diff = context.compare(11, &base).unwrap();
    assert_eq!(diff.changes.len(), 4);
    let row = |path: &str| diff.changes.iter().find(|row| row.path == path).unwrap();
    assert_eq!(row("code/a.py").kind, SnapshotChangeKind::Changed);
    assert!(row("code/a.py").eligible);
    assert!(row("code/a.py").preview_available);
    assert!(row("code/sub/b.py").eligible);
    assert_eq!(row("code/added.py").kind, SnapshotChangeKind::AddedLater);
    assert!(!row("code/added.py").eligible);
    assert!(row("code/added.py").preview_available);
    assert_eq!(row("theory/note.md").kind, SnapshotChangeKind::Changed);
    assert!(!row("theory/note.md").eligible);
    assert!(row("theory/note.md").preview_available);

    let pair = context
        .read_pair(11, &base, &diff.current, "code/a.py")
        .unwrap();
    assert_eq!(pair.current, "print('local alpha')\n");
    assert_eq!(pair.snapshot, "print('alpha')\n");

    let blocked = context
        .restore_selected(
            11,
            &base,
            &diff.current,
            &["code/a.py".to_string(), "code/sub/b.py".to_string()],
            &["code/sub/b.py".to_string()],
        )
        .unwrap_err();
    assert!(blocked.to_string().contains("草稿"));
    assert_eq!(
        fs::read_to_string(root.join("code/a.py")).unwrap(),
        "print('local alpha')\n"
    );

    let restored = context
        .restore_selected(
            11,
            &base,
            &diff.current,
            &["code/a.py".to_string(), "code/sub/b.py".to_string()],
            &[],
        )
        .unwrap();
    assert_eq!(
        restored.restored,
        vec!["code/a.py".to_string(), "code/sub/b.py".to_string()]
    );
    assert_eq!(
        fs::read_to_string(root.join("code/a.py")).unwrap(),
        "print('alpha')\n"
    );
    assert_eq!(
        fs::read_to_string(root.join("code/sub/b.py")).unwrap(),
        "def beta():\n    return 1\n"
    );
    for directory in ["code", "code/sub", "theory", "papers"] {
        assert!(fs::read_dir(root.join(directory))
            .unwrap()
            .all(|entry| !entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".heron-snapshot-")));
    }
    assert_eq!(
        fs::read_to_string(root.join("theory/note.md")).unwrap(),
        "# Local note\n"
    );
    assert_eq!(
        fs::read_to_string(root.join("code/added.py")).unwrap(),
        "print('later')\n"
    );
    assert_eq!(
        snapshot::read_text(&root, &data, &restored.safety_snapshot_id, "code/a.py").unwrap(),
        "print('local alpha')\n"
    );

    let fork = context.fork(11, &base.id, "复现 v1", None).unwrap();
    assert_eq!(
        fork,
        fs::canonicalize(data.join("research-copies").join("复现 v1")).unwrap()
    );
    assert_eq!(
        fs::read_to_string(fork.join("code/a.py")).unwrap(),
        "print('alpha')\n"
    );
    assert!(!fork.join("code/added.py").exists());
    assert!(!fork.join("node_modules").exists());
    assert_eq!(
        fs::read(root.join("papers/paper.pdf")).unwrap(),
        fs::read(fork.join("papers/paper.pdf")).unwrap()
    );
    assert_eq!(
        fs::read_to_string(root.join("theory/note.md")).unwrap(),
        "# Local note\n"
    );
}

#[test]
fn restore_rejects_stale_or_unsafe_selections_without_writing() {
    let (_temp, root, _data, context) = setup();
    let base = context.preview(11).unwrap();
    context.capture(11, false).unwrap();
    fs::write(root.join("code/a.py"), "print('a')\n").unwrap();
    fs::write(root.join("code/sub/b.py"), "print('b')\n").unwrap();
    let diff = context.compare(11, &base).unwrap();
    fs::write(root.join("code/sub/b.py"), "print('race')\n").unwrap();
    let error = context
        .restore_selected(
            11,
            &base,
            &diff.current,
            &["code/a.py".to_string(), "code/sub/b.py".to_string()],
            &[],
        )
        .unwrap_err();
    assert!(error.to_string().contains("已变化"));
    assert_eq!(
        fs::read_to_string(root.join("code/a.py")).unwrap(),
        "print('a')\n"
    );
    assert_eq!(
        fs::read_to_string(root.join("code/sub/b.py")).unwrap(),
        "print('race')\n"
    );

    for path in [
        "project.yaml",
        "theory/note.md",
        "../outside.py",
        "code/../escape.py",
    ] {
        assert!(context
            .restore_selected(11, &base, &diff.current, &[path.to_string()], &[])
            .is_err());
    }
    assert!(context
        .restore_selected(12, &base, &diff.current, &["code/a.py".to_string()], &[])
        .is_err());
}

#[test]
fn restore_rejects_hard_linked_source_files() {
    let (temp, root, _data, context) = setup();
    let base = context.preview(11).unwrap();
    context.capture(11, false).unwrap();
    fs::write(root.join("code/a.py"), "print('local')\n").unwrap();
    let diff = context.compare(11, &base).unwrap();
    let elsewhere = temp.path().join("outside.py");
    if fs::hard_link(root.join("code/a.py"), &elsewhere).is_err() {
        return;
    }
    let error = context
        .restore_selected(11, &base, &diff.current, &["code/a.py".to_string()], &[])
        .unwrap_err();
    assert!(error.to_string().contains("普通文件"));
    assert_eq!(
        fs::read_to_string(root.join("code/a.py")).unwrap(),
        "print('local')\n"
    );
}

mod diff_rows;
