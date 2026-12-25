use super::*;

fn choice(document: &str) -> ReadingPairPreference {
    ReadingPairPreference {
        document_path: document.into(),
        pdf_digest: "ab".repeat(32),
        source: Some(("src/train.py".into(), format!("sha256:{}", "cd".repeat(32)))),
    }
}

#[test]
fn version_ten_backup_preserves_notes_drafts_and_history_without_guessing_pairs() {
    let (temp, root) = setup_project();
    let path = temp.path().join("data/heron.db");
    let db = Database::open(&path).unwrap();
    let state = db.ensure_project(&root).unwrap();
    let key = &state.project_key;
    let draft_path = SourceDraftPath::parse("src/train.py").unwrap();
    let draft = SourceDraft {
        base_hash: format!("sha256:{}", "ab".repeat(32)),
        encoding: "utf-8".into(),
        text: "未存稿".into(),
    };
    db.set_source_draft(key, &draft_path, Some(&draft), || Ok(()))
        .unwrap();
    let change = StickyChange::Create {
        body: "独立便签".into(),
        anchor: StickyAnchor::Paper {
            path: "a/main.pdf".into(),
            digest: "ab".repeat(32),
            page: 1,
            page_count: 2,
            x_ppm: 200,
            y_ppm: 500,
        },
    };
    let (written, _, _) = db
        .write_sticky(key, state.registry_revision, None, change, || Ok(()))
        .unwrap();
    let notes = db.load_stickies(key, written.registry_revision).unwrap();
    db.save_reading_position(key, "a/main.pdf", 1, Some(2))
        .unwrap();
    let reading = db.reading_state(key).unwrap();
    db.connect()
        .unwrap()
        .execute_batch("DROP TABLE workspace_reading_pairs; PRAGMA user_version = 10;")
        .unwrap();
    drop(db);
    let db = Database::open(&path).unwrap();
    let backups: Vec<_> = fs::read_dir(path.parent().unwrap())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("heron.db.pre-v10-")
        })
        .collect();
    assert_eq!(backups.len(), 1);
    let backup = Database::open_read_only(&backups[0]).unwrap();
    assert!(backup.reading_pairs(key).is_err());
    assert!(db.reading_pairs(key).unwrap().is_empty());
    for (store, expected) in [(&backup, 10), (&db, WORKSPACE_SCHEMA_VERSION)] {
        let version: i32 = store
            .connect()
            .unwrap()
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        assert_eq!(version, expected);
        assert_eq!(store.reading_state(key).unwrap(), reading);
        assert_eq!(
            store.load_stickies(key, written.registry_revision).unwrap(),
            notes
        );
        assert_eq!(
            store.source_draft(key, &draft_path).unwrap().as_ref(),
            Some(&draft)
        );
        assert_sqlite_integrity(store);
    }
    db.save_reading_choices(key, ReadingPreferences::default(), &[choice("a/main.pdf")])
        .unwrap();
    let undone = db.undo(key, written.registry_revision).unwrap();
    assert!(db
        .load_stickies(key, undone.registry_revision)
        .unwrap()
        .is_empty());
    assert_eq!(db.reading_pairs(key).unwrap().len(), 1);
}

#[test]
fn invalid_pair_is_quarantined_per_document_and_never_rewritten_by_layout() {
    let (temp, root) = setup_project();
    let db = Database::open(temp.path().join("data/heron.db")).unwrap();
    let key = db.ensure_project(&root).unwrap().project_key;
    let first = choice("a/main.pdf");
    let second = choice("b/main.pdf");
    db.save_reading_choices(
        &key,
        ReadingPreferences::default(),
        &[first.clone(), second.clone()],
    )
    .unwrap();
    let connection = db.connect().unwrap();
    connection.execute("UPDATE workspace_reading_pairs SET source_path = '../outside.py' WHERE document_path = 'a/main.pdf'", []).unwrap();
    db.save_reading_preferences(&key, ReadingPreferences::default())
        .unwrap();
    assert_eq!(
        db.reading_pairs(&key).unwrap(),
        vec![
            (first.document_path.clone(), None),
            (second.document_path.clone(), Some(second))
        ]
    );
    let persisted: String = connection
        .query_row(
            "SELECT source_path FROM workspace_reading_pairs WHERE document_path = 'a/main.pdf'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(persisted, "../outside.py");
    for path in [
        "/absolute",
        "C:/root/file.py",
        "../outside.py",
        ".heron/file.py",
        "a/main.pdf",
    ] {
        let mut invalid = first.clone();
        invalid.source.as_mut().unwrap().0 = path.into();
        assert!(db
            .save_reading_choices(&key, ReadingPreferences::default(), &[invalid])
            .is_err());
    }
    assert!(connection
        .execute("UPDATE workspace_reading_pairs SET source_hash = NULL", [])
        .is_err());
}
