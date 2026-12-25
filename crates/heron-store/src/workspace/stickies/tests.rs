use super::*;
use tempfile::tempdir;

fn source(path: &str) -> StickyAnchor {
    StickyAnchor::Source {
        path: path.into(),
        file_hash: format!("sha256:{}", crate::sha256_hex("中文😀".as_bytes())),
        line: 1,
        column_utf16: 5,
        dx_milli: -1_024_000,
        dy_milli: 1_024,
    }
}

fn create() -> StickyChange {
    StickyChange::Create {
        body: "中文😀".into(),
        anchor: source("源码.py"),
    }
}

#[test]
fn rejects_ambiguous_paths_malformed_anchors_and_oversized_utf8() {
    for path in [
        "", "../a.py", "%2e%2e/a", "a%2Fb", "a\\b", "./a", "C:/x", ".heron/x", "a.pdf",
    ] {
        assert!(source(path).validate().is_err(), "{path}");
    }
    let valid = source("源码.py");
    valid.validate().unwrap();
    for (name, value) in [
        ("line", serde_json::json!(0)),
        ("column_utf16", serde_json::json!(0)),
        ("dx_milli", serde_json::json!(i32::MIN)),
        ("dy_milli", serde_json::json!(-1025)),
        ("file_hash", serde_json::json!("sha256:00")),
        ("page", serde_json::json!(1)),
        ("kind", serde_json::json!("unknown")),
    ] {
        let mut raw = serde_json::to_value(&valid).unwrap();
        raw[name] = value;
        assert!(
            serde_json::from_value::<StickyAnchor>(raw)
                .map_or(true, |anchor| anchor.validate().is_err()),
            "{name}"
        );
    }
    for (page, count, x_ppm, y_ppm) in [
        (0, 1, 0, 0),
        (2, 1, 0, 0),
        (1, 1, 1_000_001, 0),
        (1, 1, 0, 1_000_001),
    ] {
        let anchor = StickyAnchor::Paper {
            path: "论文.pdf".into(),
            digest: "a".repeat(64),
            page,
            page_count: count,
            x_ppm,
            y_ppm,
        };
        assert!(anchor.validate().is_err());
    }
    validate_body(&"😀".repeat(1024)).unwrap();
    for body in [" \n\t".to_owned(), "\0".into(), "😀".repeat(1025)] {
        assert!(validate_body(&body).is_err());
    }
}

#[test]
fn failure_after_journaling_rolls_back_data_revision_and_redo_chain() {
    let temp = tempdir().unwrap();
    let db = Database::open(temp.path().join("workspace.db")).unwrap();
    let initial = db.ensure_project(temp.path()).unwrap();
    let key = &initial.project_key;
    let (state, id, _) = db
        .write_sticky(key, initial.registry_revision, None, create(), || Ok(()))
        .unwrap();
    let revision = db
        .undo(key, state.registry_revision)
        .unwrap()
        .registry_revision;
    assert!(db
        .write_sticky(key, revision, None, create(), || Err(invalid()))
        .is_err());
    assert!(db.load_stickies(key, revision).unwrap().is_empty());
    let restored = db.redo(key, revision).unwrap();
    let notes = db.load_stickies(key, restored.registry_revision).unwrap();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].id, id);
    assert!(matches!(
        db.write_sticky(key, revision, None, create(), || Ok(())),
        Err(WorkspaceError::StaleRevision { .. })
    ));
    let mut stale = notes[0].clone();
    stale.body.push('旧');
    let delete = StickyChange::Delete { id };
    assert!(db
        .write_sticky(
            key,
            restored.registry_revision,
            Some(&stale),
            delete,
            || Ok(())
        )
        .is_err());
    assert_eq!(
        db.load_stickies(key, restored.registry_revision).unwrap(),
        notes
    );
}

#[test]
fn version_nine_migration_preserves_page_zero_and_its_undo_history() {
    let temp = tempdir().unwrap();
    let path = temp.path().join("workspace.db");
    let db = Database::open(&path).unwrap();
    let initial = db.ensure_project(temp.path()).unwrap();
    let key = &initial.project_key;
    let legacy = MarginPosition {
        document_path: "theory/旧.md".into(),
        note_key: "reg_old".into(),
        page: 0,
        x: 0,
        y: -100,
        width: 200_000,
        height: None,
        inline: false,
        updated_at: 0,
    };
    let first = db
        .upsert_margin_position(key, initial.registry_revision, &legacy)
        .unwrap();
    let linked = MarginPosition {
        document_path: "theory/论文.pdf".into(),
        note_key: "pdf-link-note:lnk_old".into(),
        page: 1,
        y: 100_000,
        inline: true,
        ..legacy
    };
    let state = db
        .upsert_margin_position(key, first.registry_revision, &linked)
        .unwrap();
    let saved = db.load_margin_positions(key).unwrap();
    assert_eq!(saved.len(), 2);
    db.connect()
        .unwrap()
        .execute_batch("DROP TABLE workspace_reading_pairs; DROP TABLE workspace_stickies; PRAGMA user_version = 9;")
        .unwrap();
    drop(db);
    let reopened = Database::open(&path).unwrap();
    assert_eq!(reopened.load_margin_positions(key).unwrap(), saved);
    assert!(reopened
        .load_stickies(key, state.registry_revision)
        .unwrap()
        .is_empty());
    let (created, _, _) = reopened
        .write_sticky(key, state.registry_revision, None, create(), || Ok(()))
        .unwrap();
    let undone = reopened.undo(key, created.registry_revision).unwrap();
    assert_eq!(reopened.load_margin_positions(key).unwrap(), saved);
    let remaining = reopened.undo(key, undone.registry_revision).unwrap();
    let positions = reopened.load_margin_positions(key).unwrap();
    assert_eq!(positions.len(), 1);
    assert_eq!(positions[0].page, 0);
    reopened.undo(key, remaining.registry_revision).unwrap();
    assert!(reopened.load_margin_positions(key).unwrap().is_empty());
}

#[test]
fn damaged_stored_anchor_and_journal_do_not_become_valid_notes() {
    let temp = tempdir().unwrap();
    let db = Database::open(temp.path().join("workspace.db")).unwrap();
    let initial = db.ensure_project(temp.path()).unwrap();
    let key = &initial.project_key;
    let (state, id, _) = db
        .write_sticky(key, initial.registry_revision, None, create(), || Ok(()))
        .unwrap();
    let connection = db.connect().unwrap();
    connection
        .execute(
            "UPDATE workspace_stickies SET anchor_json = '{}' WHERE project_key = ?1 AND id = ?2",
            params![key, id],
        )
        .unwrap();
    assert!(db.load_stickies(key, state.registry_revision).is_err());
    assert!(db.undo(key, state.registry_revision).is_err());
    connection
        .execute(
            "UPDATE workspace_stickies SET anchor_json = ?3 WHERE project_key = ?1 AND id = ?2",
            params![key, id, encode_record(&source("源码.py")).unwrap()],
        )
        .unwrap();
    let undone = db.undo(key, state.registry_revision).unwrap();
    connection
        .execute(
            "UPDATE workspace_change_rows SET after_json = '{}'
         WHERE entity_kind = 'sticky' AND entity_id = ?1",
            params![id],
        )
        .unwrap();
    assert!(db.redo(key, undone.registry_revision).is_err());
    assert!(db
        .load_stickies(key, undone.registry_revision)
        .unwrap()
        .is_empty());
}

#[test]
fn project_load_and_edit_include_the_4097th_note() {
    let temp = tempdir().unwrap();
    let db = Database::open(temp.path().join("workspace.db")).unwrap();
    let initial = db.ensure_project(temp.path()).unwrap();
    let key = &initial.project_key;
    let revision = initial.registry_revision;
    let anchor = encode_record(&source("源码.py")).unwrap();
    db.run_write(|connection| {
        connection.execute(
            "WITH RECURSIVE numbers(value) AS (
                VALUES(1) UNION ALL SELECT value + 1 FROM numbers WHERE value < 4097
             ) INSERT INTO workspace_stickies (project_key, id, body, anchor_json)
             SELECT ?1, printf('%032x', value), '便签', ?2 FROM numbers",
            params![key, anchor],
        )?;
        Ok(())
    })
    .unwrap();
    let notes = db.load_stickies(key, revision).unwrap();
    assert_eq!(notes.len(), 4097);
    let last = notes.last().unwrap();
    let edit = StickyChange::Edit {
        id: last.id.clone(),
        body: "更新".into(),
    };
    let (state, _, _) = db
        .write_sticky(key, revision, Some(last), edit, || Ok(()))
        .unwrap();
    let loaded = db.load_stickies(key, state.registry_revision).unwrap();
    assert_eq!(loaded.last().unwrap().body, "更新");
}
