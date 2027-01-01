use super::*;

#[test]
fn reading_state_migration_backs_up_v1_and_preserves_registry() {
    let (temp, project) = setup_project();
    let path = temp.path().join("data/heron.db");
    {
        let database = Database::open(&path).unwrap();
        let state = database.ensure_project(&project).unwrap();
        database
            .initialize_registry(&state.project_key, &sample_file())
            .unwrap();
    }
    {
        let connection = Connection::open(&path).unwrap();
        connection
            .execute_batch(
                "DROP TABLE workspace_reading_positions;
                 DROP TABLE workspace_reading_selection;
                 PRAGMA user_version = 1;",
            )
            .unwrap();
    }
    let database = Database::open(&path).unwrap();
    let state = database.project_state_by_root(&project).unwrap().unwrap();
    assert_eq!(state.registry_revision, 1);
    assert_eq!(
        database.load_registry(&state.project_key).unwrap().file,
        canonical(sample_file())
    );
    assert!(database
        .reading_state(&state.project_key)
        .unwrap()
        .positions
        .is_empty());
    let backups = fs::read_dir(path.parent().unwrap())
        .unwrap()
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("heron.db.pre-v1-"))
        })
        .count();
    assert_eq!(backups, 1);
}

#[test]
fn reading_positions_and_selection_do_not_change_registry_revision() {
    let (temp, project) = setup_project();
    let database = Database::open(temp.path().join("data/heron.db")).unwrap();
    let state = database.ensure_project(&project).unwrap();
    let state = database
        .initialize_registry(&state.project_key, &sample_file())
        .unwrap();
    database
        .save_reading_position(&state.project_key, "papers/flash.pdf", 1, Some(4))
        .unwrap();
    database
        .save_reading_position(&state.project_key, "theory/ddpm.md", 20, None)
        .unwrap();
    database
        .save_reading_selection(
            &state.project_key,
            Some("papers/flash.pdf"),
            Some("reg_parent"),
            Some("lnk_noise"),
        )
        .unwrap();
    let reading = database.reading_state(&state.project_key).unwrap();
    assert_eq!(reading.positions.len(), 2);
    assert_eq!(reading.positions[0].document_path, "theory/ddpm.md");
    assert_eq!(reading.positions[1].pdf_page, Some(4));
    assert_eq!(
        reading.selection.unwrap().region_id.as_deref(),
        Some("reg_parent")
    );
    assert_eq!(
        database
            .project_state(&state.project_key)
            .unwrap()
            .unwrap()
            .registry_revision,
        state.registry_revision
    );
    assert!(database
        .save_reading_position(&state.project_key, "../outside.md", 1, None)
        .is_err());
    assert!(database
        .save_reading_position(&state.project_key, "theory/ddpm.md", 0, None)
        .is_err());
}

#[test]
fn reading_positions_are_bounded_to_recent_documents() {
    let (temp, project) = setup_project();
    let database = Database::open(temp.path().join("data/heron.db")).unwrap();
    let state = database.ensure_project(&project).unwrap();
    for index in 0..MAX_READING_POSITIONS + 3 {
        database
            .save_reading_position(
                &state.project_key,
                &format!("docs/document-{index:04}.md"),
                1,
                None,
            )
            .unwrap();
    }
    let reading = database.reading_state(&state.project_key).unwrap();
    assert_eq!(reading.positions.len(), MAX_READING_POSITIONS);
    assert!(reading
        .positions
        .iter()
        .any(|position| position.document_path == "docs/document-0514.md"));
    assert!(!reading
        .positions
        .iter()
        .any(|position| position.document_path == "docs/document-0000.md"));
}

#[test]
fn margin_position_schema_is_v5_and_enforces_its_checks() {
    let (temp, project) = setup_project();
    let database = Database::open(temp.path().join("data/heron.db")).unwrap();
    let connection = database.connect().unwrap();
    let version: i32 = connection
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .unwrap();
    assert_eq!(version, WORKSPACE_SCHEMA_VERSION);
    let table: i64 = connection
        .query_row(
            "SELECT count(*) FROM sqlite_master
             WHERE type = 'table' AND name = 'workspace_margin_positions'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(table, 1);
    let height_column: i64 = connection
        .query_row(
            "SELECT count(*) FROM pragma_table_info('workspace_margin_positions')
             WHERE name = 'height'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(height_column, 1);
    let state = database.ensure_project(&project).unwrap();
    assert!(database
        .load_margin_positions(&state.project_key)
        .unwrap()
        .is_empty());
    assert!(connection
        .execute(
            "INSERT INTO workspace_margin_positions
                (project_key, document_path, note_key, page, x, y, width, height, inline,
                 updated_at)
             VALUES (?1, 'theory/ddpm.md', 'reg_parent', 1, 100, 100, 0, 100, 0, 1)",
            params![state.project_key],
        )
        .is_err());
    for invalid_height in [0, 1_000_001] {
        assert!(connection
            .execute(
                "INSERT INTO workspace_margin_positions
                    (project_key, document_path, note_key, page, x, y, width, height, inline,
                     updated_at)
                 VALUES (?1, 'theory/ddpm.md', 'reg_parent', 1, 100, 100, 100, ?2, 0, 1)",
                params![state.project_key, invalid_height],
            )
            .is_err());
    }
    assert!(connection
        .execute(
            "INSERT INTO workspace_margin_positions
                (project_key, document_path, note_key, page, x, y, width, height, inline,
                 updated_at)
             VALUES (?1, 'theory/ddpm.md', 'reg_parent', 1, 100, 100, 100, 200, 0, 1)",
            params![state.project_key],
        )
        .is_ok());
    drop(connection);
    assert_sqlite_integrity(&database);
}

#[test]
fn margin_positions_round_trip_undo_redo_remove_and_restart() {
    let (temp, project) = setup_project();
    let database_path = temp.path().join("data/heron.db");
    let database = Database::open(&database_path).unwrap();
    let state = database.ensure_project(&project).unwrap();
    let state = database
        .initialize_registry(&state.project_key, &sample_file())
        .unwrap();
    let project_key = state.project_key.clone();
    let file_before = database.load_registry(&project_key).unwrap().file;
    let yaml_before = links_yaml(&file_before).unwrap();

    let mut first_input = margin_position(
        "theory/ddpm.md",
        "reg_child",
        0,
        700_000,
        -250_000,
        250_000,
        false,
    );
    first_input.updated_at = 42;
    let state = database
        .upsert_margin_position(&project_key, state.registry_revision, &first_input)
        .unwrap();
    assert_eq!(state.registry_revision, 2);
    let loaded = database.load_margin_positions(&project_key).unwrap();
    assert_eq!(loaded.len(), 1);
    let first_saved = loaded[0].clone();
    assert_eq!(first_saved.document_path, "theory/ddpm.md");
    assert_eq!(first_saved.note_key, "reg_child");
    assert_eq!(first_saved.page, 0);
    assert_eq!(first_saved.x, 700_000);
    assert_eq!(first_saved.y, -250_000);
    assert_eq!(first_saved.width, 250_000);
    assert_eq!(first_saved.height, Some(300_000));
    assert!(!first_saved.inline);
    assert!(first_saved.updated_at > 0);
    assert_ne!(first_saved.updated_at, 42);

    let second_input = margin_position(
        "papers/ddpm.pdf",
        "link-note:lnk_noise",
        3,
        500_000,
        400_000,
        400_000,
        true,
    );
    let state = database
        .upsert_margin_position(&project_key, state.registry_revision, &second_input)
        .unwrap();
    assert_eq!(state.registry_revision, 3);
    let loaded = database.load_margin_positions(&project_key).unwrap();
    let second_saved = loaded
        .iter()
        .find(|position| position.document_path == "papers/ddpm.pdf")
        .unwrap()
        .clone();
    assert!(second_saved.inline);
    assert_eq!(second_saved.y, 400_000);

    let boundary_input = margin_position(
        "theory/ddpm.md",
        "reg_parent",
        0,
        0,
        -1_000_000,
        1_000_000,
        true,
    );
    let state = database
        .upsert_margin_position(&project_key, state.registry_revision, &boundary_input)
        .unwrap();
    assert_eq!(state.registry_revision, 4);
    let loaded = database.load_margin_positions(&project_key).unwrap();
    assert_eq!(loaded.len(), 3);
    assert_eq!(
        loaded
            .iter()
            .map(|position| (position.document_path.as_str(), position.note_key.as_str()))
            .collect::<Vec<_>>(),
        vec![
            ("papers/ddpm.pdf", "link-note:lnk_noise"),
            ("theory/ddpm.md", "reg_child"),
            ("theory/ddpm.md", "reg_parent"),
        ]
    );

    let stale_error = database
        .upsert_margin_position(
            &project_key,
            1,
            &margin_position("theory/ddpm.md", "reg_child", 1, 1, 2, 3, true),
        )
        .unwrap_err();
    assert_eq!(
        stale_error,
        WorkspaceError::StaleRevision {
            expected: 1,
            actual: 4
        }
    );
    assert_eq!(
        database.load_margin_positions(&project_key).unwrap(),
        loaded
    );
    assert_eq!(
        database
            .project_state(&project_key)
            .unwrap()
            .unwrap()
            .registry_revision,
        4
    );

    let mut updated_input = margin_position(
        "theory/ddpm.md",
        "reg_child",
        1,
        100_000,
        200_000,
        300_000,
        true,
    );
    updated_input.height = Some(440_000);
    let state = database
        .upsert_margin_position(&project_key, state.registry_revision, &updated_input)
        .unwrap();
    assert_eq!(state.registry_revision, 5);
    let loaded = database.load_margin_positions(&project_key).unwrap();
    let updated = loaded
        .iter()
        .find(|position| {
            position.document_path == "theory/ddpm.md" && position.note_key == "reg_child"
        })
        .unwrap()
        .clone();
    assert_eq!(updated.page, 1);
    assert_eq!(updated.x, 100_000);
    assert_eq!(updated.y, 200_000);
    assert_eq!(updated.width, 300_000);
    assert_eq!(updated.height, Some(440_000));
    assert!(updated.inline);
    assert_eq!(
        database.load_registry(&project_key).unwrap().file,
        file_before
    );
    assert_eq!(
        links_yaml(&database.load_registry(&project_key).unwrap().file).unwrap(),
        yaml_before
    );

    let connection = database.connect().unwrap();
    let journal_rows: i64 = connection
        .query_row(
            "SELECT count(*) FROM workspace_change_rows
             WHERE entity_kind = 'margin_position'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(journal_rows, 4);
    let labels = connection
        .prepare("SELECT label FROM workspace_changes ORDER BY change_id")
        .unwrap()
        .query_map([], |row| row.get::<_, String>(0))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(labels, vec!["upsert_margin_position"; 4]);
    drop(connection);

    let state = database
        .undo(&project_key, state.registry_revision)
        .unwrap();
    assert_eq!(state.registry_revision, 6);
    assert_eq!(database.load_margin_positions(&project_key).unwrap(), {
        let mut expected = loaded.clone();
        let slot = expected
            .iter_mut()
            .find(|position| {
                position.document_path == "theory/ddpm.md" && position.note_key == "reg_child"
            })
            .unwrap();
        *slot = first_saved.clone();
        expected
    });

    let state = database
        .redo(&project_key, state.registry_revision)
        .unwrap();
    assert_eq!(state.registry_revision, 7);
    assert_eq!(
        database.load_margin_positions(&project_key).unwrap(),
        loaded
    );
    assert_eq!(
        database.load_margin_positions(&project_key).unwrap()[0],
        second_saved
    );

    let state = database
        .remove_margin_position(
            &project_key,
            state.registry_revision,
            "papers/ddpm.pdf",
            "link-note:lnk_noise",
        )
        .unwrap();
    assert_eq!(state.registry_revision, 8);
    assert!(database
        .load_margin_positions(&project_key)
        .unwrap()
        .iter()
        .all(|position| position.document_path != "papers/ddpm.pdf"));

    let not_found = database
        .remove_margin_position(
            &project_key,
            state.registry_revision,
            "papers/ddpm.pdf",
            "link-note:lnk_noise",
        )
        .unwrap_err();
    assert!(matches!(not_found, WorkspaceError::NotFound(_)));
    assert_eq!(
        database
            .project_state(&project_key)
            .unwrap()
            .unwrap()
            .registry_revision,
        8
    );

    let state = database
        .undo(&project_key, state.registry_revision)
        .unwrap();
    assert_eq!(state.registry_revision, 9);
    assert_eq!(
        database
            .load_margin_positions(&project_key)
            .unwrap()
            .iter()
            .find(|position| position.document_path == "papers/ddpm.pdf")
            .unwrap(),
        &second_saved
    );
    let state = database
        .redo(&project_key, state.registry_revision)
        .unwrap();
    assert_eq!(state.registry_revision, 10);
    let expected = database.load_margin_positions(&project_key).unwrap();
    assert!(expected
        .iter()
        .all(|position| position.document_path != "papers/ddpm.pdf"));

    drop(database);
    let database = Database::open(&database_path).unwrap();
    assert_eq!(
        database
            .project_state(&project_key)
            .unwrap()
            .unwrap()
            .registry_revision,
        state.registry_revision
    );
    assert_eq!(
        database.load_margin_positions(&project_key).unwrap(),
        expected
    );
    assert_eq!(
        database.load_registry(&project_key).unwrap().file,
        file_before
    );
    assert_sqlite_integrity(&database);
}
