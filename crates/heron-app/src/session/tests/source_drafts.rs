use super::*;

fn draft(text: &str) -> SourceDraft {
    SourceDraft {
        base_hash: format!("sha256:{}", heron_store::sha256_hex(b"old")),
        encoding: "utf-8".into(),
        text: text.into(),
    }
}

#[test]
fn source_draft_survives_reopen_without_touching_source_history_or_other_projects() {
    let (_temp, root, data) = setup_project();
    let (_other_temp, other_root, _) = setup_project();
    let file = "草稿.py";
    fs::write(root.join(file), "old").unwrap();
    let session = open_project(&root, &data).unwrap();
    let original = session.registry().clone();
    let saved = draft("未保存😀\r\n");
    session
        .prepare_source_draft(file)
        .unwrap()
        .run(Some(saved.clone()))
        .unwrap();
    assert_eq!(fs::read(root.join(file)).unwrap(), b"old");
    drop(session);
    let session = open_project(&root, &data).unwrap();
    assert_eq!(session.source_draft_paths().unwrap(), [file]);
    assert_eq!(session.source_draft(file).unwrap(), Some(saved));
    assert_eq!(session.registry(), &original);
    let other = open_project(&other_root, &data).unwrap();
    assert!(other.source_draft(file).unwrap().is_none());
    assert!(other.source_draft_paths().unwrap().is_empty());
    session
        .prepare_source_draft(file)
        .unwrap()
        .run(None)
        .unwrap();
    drop(session);
    let reopened = open_project(&root, &data).unwrap();
    assert!(reopened.source_draft(file).unwrap().is_none());
    assert_eq!(reopened.registry(), &original);
}

#[test]
fn late_snapshot_cannot_revive_a_cleared_alias_or_outlive_the_session() {
    let (_temp, root, data) = setup_project();
    let mut session = open_project(&root, &data).unwrap();
    let first = session.prepare_source_draft("code/./%61.py").unwrap();
    let other = session.prepare_source_draft("code/second.py").unwrap();
    session
        .prepare_source_draft("code/a.py")
        .unwrap()
        .run(None)
        .unwrap();
    assert!(first.run(Some(draft("stale"))).is_err());
    other.run(Some(draft(""))).unwrap();
    let late = session.prepare_source_draft("code/second.py").unwrap();
    session.close().unwrap();
    let reopened = open_project(&root, &data).unwrap();
    assert!(late.run(None).is_err());
    assert!(session.source_draft_paths().is_err());
    assert!(session.prepare_source_draft("code/a.py").is_err());
    assert_eq!(reopened.source_draft_paths().unwrap(), ["code/second.py"]);
    assert_eq!(
        reopened.source_draft("code/second.py").unwrap(),
        Some(draft(""))
    );
    assert_eq!(
        reopened.source_draft("CODE\\second.py").unwrap().is_some(),
        cfg!(windows)
    );
}

#[test]
fn failed_or_invalid_draft_writes_leave_the_previous_snapshot_available_for_retry() {
    let (_temp, root, data) = setup_project();
    let mut session = open_project(&root, &data).unwrap();
    let file = "code/100%25.py";
    let write = session.prepare_source_draft(file).unwrap();
    for rejected in [
        "",
        "/src",
        "a/../b",
        "a/%2e%2e/b",
        "a%2fb",
        "x%00.py",
        ".git/config",
    ] {
        assert!(
            session.prepare_source_draft(rejected).is_err(),
            "{rejected}"
        );
    }
    write.run(Some(draft("first"))).unwrap();
    let writable = session.database.clone();
    session.database = Database::open_read_only(writable.path()).unwrap();
    let failed = session.prepare_source_draft(file).unwrap();
    assert!(failed.run(Some(draft("second"))).is_err());
    assert_eq!(session.source_draft(file).unwrap(), Some(draft("first")));
    session.database = writable;
    session
        .prepare_source_draft(file)
        .unwrap()
        .run(Some(draft("second")))
        .unwrap();
    assert_eq!(session.source_draft(file).unwrap(), Some(draft("second")));
}
