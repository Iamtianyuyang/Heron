use super::*;

#[test]
fn margin_positions_reject_invalid_paths_keys_and_geometry() {
    let (temp, project) = setup_project();
    let database = Database::open(temp.path().join("data/heron.db")).unwrap();
    let state = database.ensure_project(&project).unwrap();
    let project_key = state.project_key.clone();
    let valid = margin_position(
        "theory/ddpm.md",
        "reg_parent",
        1,
        100_000,
        200_000,
        300_000,
        false,
    );

    let mut invalid = Vec::new();
    for path in [
        "",
        "../outside.md",
        "/absolute.md",
        "theory/../../outside.md",
    ] {
        let mut position = valid.clone();
        position.document_path = path.to_string();
        invalid.push((format!("path `{path}`"), position));
    }
    for note_key in [String::new(), "k".repeat(MAX_MARGIN_NOTE_KEY_BYTES + 1)] {
        let mut position = valid.clone();
        position.note_key = note_key;
        invalid.push(("note key".to_string(), position));
    }
    for (label, page, x, y, width) in [
        ("negative PDF y", 1, 100_000, -1, 100_000),
        ("flow y too low", 0, 100_000, -1_000_001, 100_000),
        ("flow y too high", 0, 100_000, 1_000_001, 100_000),
        ("PDF y too high", 1, 100_000, 1_000_001, 100_000),
        ("negative x", 1, -1, 100_000, 100_000),
        ("x too large", 1, 1_000_001, 100_000, 1),
        ("zero width", 1, 100_000, 100_000, 0),
        ("negative width", 1, 100_000, 100_000, -1),
        ("width too large", 1, 0, 100_000, 1_000_001),
        ("x plus width too large", 1, 600_000, 100_000, 400_001),
    ] {
        let mut position = valid.clone();
        position.page = page;
        position.x = x;
        position.y = y;
        position.width = width;
        invalid.push((label.to_string(), position));
    }
    for (label, height) in [
        ("zero height", Some(0)),
        ("negative height", Some(-1)),
        ("height too large", Some(1_000_001)),
        ("non-height sentinel", Some(i32::MAX)),
    ] {
        let mut position = valid.clone();
        position.height = height;
        invalid.push((label.to_string(), position));
    }

    for (label, position) in invalid {
        let result = database.upsert_margin_position(&project_key, 0, &position);
        assert!(
            matches!(result, Err(WorkspaceError::Validation(_))),
            "{label} unexpectedly returned {result:?}"
        );
    }
    assert!(database
        .load_margin_positions(&project_key)
        .unwrap()
        .is_empty());
    assert_eq!(
        database
            .project_state(&project_key)
            .unwrap()
            .unwrap()
            .registry_revision,
        0
    );

    let too_long = "k".repeat(MAX_MARGIN_NOTE_KEY_BYTES + 1);
    for (path, note_key) in [
        ("../outside.md", "reg_parent"),
        ("theory/ddpm.md", ""),
        ("theory/ddpm.md", too_long.as_str()),
    ] {
        let result = database.remove_margin_position(&project_key, 0, path, note_key);
        assert!(matches!(result, Err(WorkspaceError::Validation(_))));
    }
    let missing = database.remove_margin_position(&project_key, 0, "theory/ddpm.md", "reg_parent");
    assert!(matches!(missing, Err(WorkspaceError::NotFound(_))));

    let max_key = "k".repeat(MAX_MARGIN_NOTE_KEY_BYTES);
    let state = database
        .upsert_margin_position(
            &project_key,
            0,
            &margin_position(
                "theory/ddpm.md",
                &max_key,
                0,
                0,
                -1_000_000,
                1_000_000,
                true,
            ),
        )
        .unwrap();
    assert_eq!(state.registry_revision, 1);
    let state = database
        .upsert_margin_position(
            &project_key,
            state.registry_revision,
            &margin_position(
                "papers/ddpm.pdf",
                "reg_parent",
                1,
                0,
                1_000_000,
                1_000_000,
                false,
            ),
        )
        .unwrap();
    assert_eq!(state.registry_revision, 2);
    assert_eq!(
        database.load_margin_positions(&project_key).unwrap().len(),
        2
    );
    assert_sqlite_integrity(&database);
}

#[test]
fn v3_database_is_backed_up_and_upgraded_to_margin_schema_v4() {
    let (temp, project) = setup_project();
    let data_dir = temp.path().join("data");
    let database_path = data_dir.join("heron.db");
    {
        let database = Database::open(&database_path).unwrap();
        let state = database.ensure_project(&project).unwrap();
        let state = database
            .initialize_registry(&state.project_key, &sample_file())
            .unwrap();
        database
            .upsert_margin_position(
                &state.project_key,
                state.registry_revision,
                &margin_position(
                    "theory/ddpm.md",
                    "reg_parent",
                    1,
                    100_000,
                    200_000,
                    300_000,
                    false,
                ),
            )
            .unwrap();
    }
    {
        let connection = Connection::open(&database_path).unwrap();
        connection
            .execute_batch(
                "DROP TABLE workspace_margin_positions;
                 PRAGMA user_version = 3;",
            )
            .unwrap();
    }

    let database = Database::open(&database_path).unwrap();
    let connection = database.connect().unwrap();
    let version: i32 = connection
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .unwrap();
    assert_eq!(version, WORKSPACE_SCHEMA_VERSION);
    let margin_table: i64 = connection
        .query_row(
            "SELECT count(*) FROM sqlite_master
             WHERE type = 'table' AND name = 'workspace_margin_positions'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(margin_table, 1);
    drop(connection);
    let state = database.project_state_by_root(&project).unwrap().unwrap();
    assert_eq!(state.registry_revision, 2);
    assert_eq!(
        database.load_registry(&state.project_key).unwrap().file,
        canonical(sample_file())
    );
    assert!(database
        .load_margin_positions(&state.project_key)
        .unwrap()
        .is_empty());
    assert_sqlite_integrity(&database);

    let backups = fs::read_dir(&data_dir)
        .unwrap()
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("heron.db.pre-v3-") && name.ends_with(".bak"))
        })
        .collect::<Vec<_>>();
    assert_eq!(backups.len(), 1);
    let backup = Connection::open(&backups[0]).unwrap();
    let backup_version: i32 = backup
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .unwrap();
    assert_eq!(backup_version, 3);
    let backup_margin_tables: i64 = backup
        .query_row(
            "SELECT count(*) FROM sqlite_master
             WHERE type = 'table' AND name = 'workspace_margin_positions'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(backup_margin_tables, 0);
    let backup_projects: i64 = backup
        .query_row("SELECT count(*) FROM workspace_projects", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(backup_projects, 1);
    drop(backup);
    drop(database);

    let reopened = Database::open(&database_path).unwrap();
    let backups_after_reopen = fs::read_dir(&data_dir)
        .unwrap()
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("heron.db.pre-v3-") && name.ends_with(".bak"))
        })
        .count();
    assert_eq!(backups_after_reopen, 1);
    assert_eq!(
        reopened
            .project_state_by_root(&project)
            .unwrap()
            .unwrap()
            .registry_revision,
        2
    );
    assert_sqlite_integrity(&reopened);
}

#[test]
fn v4_database_is_backed_up_and_upgraded_to_height_schema_v5() {
    let (temp, project) = setup_project();
    let data_dir = temp.path().join("data");
    let database_path = data_dir.join("heron.db");
    let project_key;
    let legacy_position;
    {
        let database = Database::open(&database_path).unwrap();
        let state = database.ensure_project(&project).unwrap();
        project_key = state.project_key.clone();
        let state = database
            .initialize_registry(&project_key, &sample_file())
            .unwrap();
        let mut position = margin_position(
            "theory/ddpm.md",
            "reg_parent",
            0,
            100_000,
            -50_000,
            320_000,
            false,
        );
        position.height = None;
        let state = database
            .upsert_margin_position(&project_key, state.registry_revision, &position)
            .unwrap();
        assert_eq!(state.registry_revision, 2);
        legacy_position = database.load_margin_positions(&project_key).unwrap()[0].clone();
    }
    {
        let connection = Connection::open(&database_path).unwrap();
        connection
            .execute_batch(
                "ALTER TABLE workspace_margin_positions RENAME TO workspace_margin_positions_v5;
                 CREATE TABLE workspace_margin_positions (
                     project_key TEXT NOT NULL,
                     document_path TEXT NOT NULL,
                     note_key TEXT NOT NULL,
                     page INTEGER NOT NULL CHECK (page >= 0),
                     x INTEGER NOT NULL CHECK (x BETWEEN 0 AND 1000000),
                     y INTEGER NOT NULL,
                     width INTEGER NOT NULL CHECK (width BETWEEN 1 AND 1000000),
                     inline INTEGER NOT NULL DEFAULT 0 CHECK (inline IN (0, 1)),
                     updated_at INTEGER NOT NULL,
                     PRIMARY KEY (project_key, document_path, note_key),
                     FOREIGN KEY (project_key) REFERENCES workspace_projects (project_key) ON DELETE CASCADE,
                     CHECK (x + width <= 1000000),
                     CHECK (
                         (page = 0 AND y BETWEEN -1000000 AND 1000000)
                         OR (page > 0 AND y BETWEEN 0 AND 1000000)
                     )
                 );
                 INSERT INTO workspace_margin_positions
                     (project_key, document_path, note_key, page, x, y, width, inline, updated_at)
                 SELECT project_key, document_path, note_key, page, x, y, width, inline, updated_at
                 FROM workspace_margin_positions_v5;
                 DROP TABLE workspace_margin_positions_v5;
                 UPDATE workspace_change_rows
                 SET after_json = REPLACE(after_json, ',\"height\":null', '')
                 WHERE entity_kind = 'margin_position' AND after_json IS NOT NULL;
                 UPDATE workspace_change_rows
                 SET before_json = REPLACE(before_json, ',\"height\":null', '')
                 WHERE entity_kind = 'margin_position' AND before_json IS NOT NULL;
                 PRAGMA user_version = 4;",
            )
            .unwrap();
    }

    let database = Database::open(&database_path).unwrap();
    let connection = database.connect().unwrap();
    let version: i32 = connection
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .unwrap();
    assert_eq!(version, WORKSPACE_SCHEMA_VERSION);
    let height_column: i64 = connection
        .query_row(
            "SELECT count(*) FROM pragma_table_info('workspace_margin_positions')
             WHERE name = 'height'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(height_column, 1);
    drop(connection);
    assert_eq!(
        database.load_margin_positions(&project_key).unwrap(),
        vec![legacy_position.clone()]
    );
    assert_sqlite_integrity(&database);

    let backups = fs::read_dir(&data_dir)
        .unwrap()
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("heron.db.pre-v4-") && name.ends_with(".bak"))
        })
        .collect::<Vec<_>>();
    assert_eq!(backups.len(), 1);
    let backup = Connection::open(&backups[0]).unwrap();
    let backup_version: i32 = backup
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .unwrap();
    assert_eq!(backup_version, 4);
    let backup_height_column: i64 = backup
        .query_row(
            "SELECT count(*) FROM pragma_table_info('workspace_margin_positions')
             WHERE name = 'height'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(backup_height_column, 0);
    let backup_positions: i64 = backup
        .query_row(
            "SELECT count(*) FROM workspace_margin_positions",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(backup_positions, 1);
    drop(backup);

    let state = database
        .undo(&project_key, 2)
        .expect("v4 journal without height must remain replayable");
    assert_eq!(state.registry_revision, 3);
    assert!(database
        .load_margin_positions(&project_key)
        .unwrap()
        .is_empty());
    let state = database
        .redo(&project_key, state.registry_revision)
        .unwrap();
    assert_eq!(state.registry_revision, 4);
    assert_eq!(
        database.load_margin_positions(&project_key).unwrap(),
        vec![legacy_position]
    );

    let mut resized = margin_position(
        "theory/ddpm.md",
        "reg_parent",
        0,
        100_000,
        -50_000,
        320_000,
        false,
    );
    resized.height = Some(410_000);
    let state = database
        .upsert_margin_position(&project_key, state.registry_revision, &resized)
        .unwrap();
    assert_eq!(state.registry_revision, 5);
    let saved = database.load_margin_positions(&project_key).unwrap();
    assert_eq!(saved[0].height, Some(410_000));
    assert_eq!(saved[0].width, 320_000);
    assert_eq!(saved[0].y, -50_000);
    drop(database);

    let reopened = Database::open(&database_path).unwrap();
    assert_eq!(
        reopened.load_margin_positions(&project_key).unwrap()[0].height,
        Some(410_000)
    );
    assert_sqlite_integrity(&reopened);
}

#[test]
fn yaml_round_trip_and_registry_replacement_preserve_margin_positions() {
    let (temp, project) = setup_project();
    let database = Database::open(temp.path().join("data/heron.db")).unwrap();
    let original = sample_file();
    let original_yaml = links_yaml(&original).unwrap();
    fs::write(project.join(LINKS_PATH), &original_yaml).unwrap();
    let state = database.ensure_project(&project).unwrap();
    let state = database
        .import_links_yaml(&state.project_key, None)
        .unwrap()
        .state;
    let project_key = state.project_key.clone();
    let before_file = database.load_registry(&project_key).unwrap().file;
    let state = database
        .upsert_margin_position(
            &project_key,
            state.registry_revision,
            &margin_position(
                "theory/ddpm.md",
                "reg_parent",
                1,
                777_000,
                333_000,
                123_000,
                true,
            ),
        )
        .unwrap();
    let saved = database.load_margin_positions(&project_key).unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(
        database.load_registry(&project_key).unwrap().file,
        before_file
    );
    assert_eq!(
        links_yaml(&database.load_registry(&project_key).unwrap().file).unwrap(),
        original_yaml
    );

    let exported = database
        .export_links_yaml(&project_key, Some(state.registry_revision))
        .unwrap();
    let exported_text = fs::read_to_string(&exported.path).unwrap();
    assert_eq!(exported_text, original_yaml);
    for marker in [
        "margin_position",
        "note_key",
        "777000",
        "333000",
        "\"inline\"",
    ] {
        assert!(!exported_text.contains(marker), "YAML leaked {marker}");
    }

    let mut external = original.clone();
    external.regions[0].label = "外部修改".to_string();
    fs::write(project.join(LINKS_PATH), links_yaml(&external).unwrap()).unwrap();
    let imported = database
        .import_links_yaml(&project_key, Some(state.registry_revision))
        .unwrap();
    assert_eq!(database.load_margin_positions(&project_key).unwrap(), saved);
    assert_eq!(
        database.load_registry(&project_key).unwrap().file,
        canonical(external.clone())
    );
    assert!(matches!(
        database.undo(&project_key, imported.state.registry_revision),
        Err(WorkspaceError::NotFound(_))
    ));

    let mut replacement = external;
    replacement.regions[0].label = "替换".to_string();
    let state = database
        .replace_registry(&project_key, imported.state.registry_revision, &replacement)
        .unwrap();
    assert_eq!(database.load_margin_positions(&project_key).unwrap(), saved);
    assert_eq!(
        database.load_registry(&project_key).unwrap().file,
        canonical(replacement)
    );
    assert_eq!(
        database
            .project_state(&project_key)
            .unwrap()
            .unwrap()
            .registry_revision,
        state.registry_revision
    );
    assert_sqlite_integrity(&database);
}

#[test]
fn margin_positions_are_isolated_by_project() {
    let (temp, project_a) = setup_project();
    let project_b = temp.path().join("project-b");
    fs::create_dir_all(project_b.join("theory")).unwrap();
    let database = Database::open(temp.path().join("data/heron.db")).unwrap();
    let state_a = database.ensure_project(&project_a).unwrap();
    let state_a = database
        .initialize_registry(&state_a.project_key, &sample_file())
        .unwrap();
    let state_b = database.ensure_project(&project_b).unwrap();
    let state_b = database
        .initialize_registry(&state_b.project_key, &sample_file())
        .unwrap();

    let state_a = database
        .upsert_margin_position(
            &state_a.project_key,
            state_a.registry_revision,
            &margin_position(
                "theory/ddpm.md",
                "reg_parent",
                0,
                100_000,
                100_000,
                100_000,
                false,
            ),
        )
        .unwrap();
    let state_b = database
        .upsert_margin_position(
            &state_b.project_key,
            state_b.registry_revision,
            &margin_position(
                "theory/ddpm.md",
                "reg_parent",
                2,
                800_000,
                700_000,
                200_000,
                true,
            ),
        )
        .unwrap();
    let positions_a = database
        .load_margin_positions(&state_a.project_key)
        .unwrap();
    let positions_b = database
        .load_margin_positions(&state_b.project_key)
        .unwrap();
    assert_eq!(positions_a.len(), 1);
    assert_eq!(positions_b.len(), 1);
    assert_eq!(positions_a[0].page, 0);
    assert!(!positions_a[0].inline);
    assert_eq!(positions_b[0].page, 2);
    assert!(positions_b[0].inline);

    database
        .remove_margin_position(
            &state_a.project_key,
            state_a.registry_revision,
            "theory/ddpm.md",
            "reg_parent",
        )
        .unwrap();
    assert!(database
        .load_margin_positions(&state_a.project_key)
        .unwrap()
        .is_empty());
    assert_eq!(
        database
            .load_margin_positions(&state_b.project_key)
            .unwrap(),
        positions_b
    );
    assert_eq!(
        database
            .project_state(&state_b.project_key)
            .unwrap()
            .unwrap()
            .registry_revision,
        state_b.registry_revision
    );
    assert_sqlite_integrity(&database);
}
