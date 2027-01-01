use super::*;

#[test]
fn nested_region_move_and_margin_position_commit_as_one_revision() {
    let (temp, project) = setup_project();
    let database_path = temp.path().join("data/heron.db");
    let database = Database::open(&database_path).unwrap();
    let state = database.ensure_project(&project).unwrap();
    let state = database
        .initialize_registry(&state.project_key, &sample_file())
        .unwrap();
    let project_key = state.project_key.clone();
    let initial_revision = state.registry_revision;
    let mut moved_child = database
        .load_registry(&project_key)
        .unwrap()
        .file
        .regions
        .into_iter()
        .find(|region| region.id == "reg_child")
        .unwrap();
    assert_eq!(moved_child.parent_id.as_deref(), Some("reg_parent"));
    moved_child.parent_id = None;

    let moved_position = margin_position(
        "theory/ddpm.md",
        "reg_child",
        0,
        300_000,
        125_000,
        350_000,
        false,
    );
    let state = database
        .upsert_region_with_margin_position(
            &project_key,
            initial_revision,
            &moved_child,
            &moved_position,
        )
        .unwrap();
    assert_eq!(state.registry_revision, initial_revision + 1);
    let saved_position = database
        .load_margin_positions(&project_key)
        .unwrap()
        .into_iter()
        .find(|position| {
            position.document_path == "theory/ddpm.md" && position.note_key == "reg_child"
        })
        .unwrap();
    assert_eq!(saved_position.page, 0);
    assert_eq!(saved_position.x, moved_position.x);
    assert_eq!(saved_position.y, moved_position.y);
    assert_eq!(saved_position.width, moved_position.width);
    assert!(!saved_position.inline);
    assert!(saved_position.updated_at > 0);
    assert_eq!(
        database
            .load_registry(&project_key)
            .unwrap()
            .file
            .regions
            .into_iter()
            .find(|region| region.id == "reg_child")
            .unwrap()
            .parent_id,
        None
    );

    let connection = database.connect().unwrap();
    let (change_id, label): (i64, String) = connection
        .query_row(
            "SELECT change_id, label FROM workspace_changes
             WHERE project_key = ?1 AND label = 'upsert_region_with_margin_position'",
            params![project_key],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(label, "upsert_region_with_margin_position");
    let row_kinds = connection
        .prepare(
            "SELECT entity_kind FROM workspace_change_rows
             WHERE change_id = ?1 ORDER BY seq ASC",
        )
        .unwrap()
        .query_map(params![change_id], |row| row.get::<_, String>(0))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(row_kinds, vec!["region", "margin_position"]);
    let atomic_changes: i64 = connection
        .query_row(
            "SELECT count(*) FROM workspace_changes
             WHERE project_key = ?1 AND label = 'upsert_region_with_margin_position'",
            params![project_key],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(atomic_changes, 1);

    let state = database
        .undo(&project_key, state.registry_revision)
        .unwrap();
    assert_eq!(state.registry_revision, initial_revision + 2);
    assert_eq!(
        database
            .load_registry(&project_key)
            .unwrap()
            .file
            .regions
            .into_iter()
            .find(|region| region.id == "reg_child")
            .unwrap()
            .parent_id
            .as_deref(),
        Some("reg_parent")
    );
    assert!(database
        .load_margin_positions(&project_key)
        .unwrap()
        .is_empty());

    let state = database
        .redo(&project_key, state.registry_revision)
        .unwrap();
    assert_eq!(state.registry_revision, initial_revision + 3);
    assert_eq!(
        database
            .load_registry(&project_key)
            .unwrap()
            .file
            .regions
            .into_iter()
            .find(|region| region.id == "reg_child")
            .unwrap()
            .parent_id,
        None
    );
    assert_eq!(
        database.load_margin_positions(&project_key).unwrap(),
        vec![saved_position.clone()]
    );
    let changes_before_failure: i64 = connection
        .query_row("SELECT count(*) FROM workspace_changes", [], |row| {
            row.get(0)
        })
        .unwrap();

    let mut rejected_child = moved_child;
    rejected_child.parent_id = Some("reg_parent".to_string());
    let error = database
        .upsert_region_with_margin_position(
            &project_key,
            state.registry_revision,
            &rejected_child,
            &margin_position(
                "theory/ddpm.md",
                "reg_child",
                0,
                900_000,
                100_000,
                200_000,
                false,
            ),
        )
        .unwrap_err();
    assert!(matches!(error, WorkspaceError::Validation(_)));
    assert_eq!(
        database
            .project_state(&project_key)
            .unwrap()
            .unwrap()
            .registry_revision,
        state.registry_revision
    );
    assert_eq!(
        database
            .load_registry(&project_key)
            .unwrap()
            .file
            .regions
            .into_iter()
            .find(|region| region.id == "reg_child")
            .unwrap()
            .parent_id,
        None
    );
    assert_eq!(
        database.load_margin_positions(&project_key).unwrap(),
        vec![saved_position.clone()]
    );
    let changes_after_failure: i64 = connection
        .query_row("SELECT count(*) FROM workspace_changes", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(changes_after_failure, changes_before_failure);
    drop(connection);
    drop(database);

    let reopened = Database::open(&database_path).unwrap();
    assert_eq!(
        reopened
            .project_state(&project_key)
            .unwrap()
            .unwrap()
            .registry_revision,
        state.registry_revision
    );
    assert_eq!(
        reopened.load_margin_positions(&project_key).unwrap(),
        vec![saved_position]
    );
    assert_eq!(
        reopened
            .load_registry(&project_key)
            .unwrap()
            .file
            .regions
            .into_iter()
            .find(|region| region.id == "reg_child")
            .unwrap()
            .parent_id,
        None
    );
    assert_sqlite_integrity(&reopened);
}

#[test]
fn canvas_layout_move_updates_region_and_positions_in_one_undo_group() {
    let (temp, project) = setup_project();
    let database_path = temp.path().join("data/heron.db");
    let database = Database::open(&database_path).unwrap();
    let state = database.ensure_project(&project).unwrap();
    let state = database
        .initialize_registry(&state.project_key, &sample_file())
        .unwrap();
    let project_key = state.project_key.clone();
    let initial_revision = state.registry_revision;
    let mut parent = database
        .load_registry(&project_key)
        .unwrap()
        .file
        .regions
        .into_iter()
        .find(|region| region.id == "reg_parent")
        .unwrap();
    let original_label = parent.label.clone();
    parent.label = "移动后的外框".to_string();
    let positions = vec![
        margin_position(
            "theory/ddpm.md",
            "reg_parent",
            0,
            220_000,
            90_000,
            420_000,
            false,
        ),
        margin_position(
            "theory/ddpm.md",
            "reg_child",
            0,
            260_000,
            130_000,
            300_000,
            false,
        ),
    ];
    let state = database
        .upsert_canvas_layout(&project_key, initial_revision, Some(&parent), &positions)
        .unwrap();
    assert_eq!(state.registry_revision, initial_revision + 1);
    let saved_positions = database.load_margin_positions(&project_key).unwrap();
    assert_eq!(saved_positions.len(), 2);
    assert!(saved_positions
        .iter()
        .any(|position| position.note_key == "reg_parent" && position.x == 220_000));
    assert!(saved_positions
        .iter()
        .any(|position| position.note_key == "reg_child" && position.x == 260_000));

    let connection = database.connect().unwrap();
    let (change_id, label): (i64, String) = connection
        .query_row(
            "SELECT change_id, label FROM workspace_changes
             WHERE project_key = ?1 AND label = 'upsert_canvas_layout'",
            params![project_key],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(label, "upsert_canvas_layout");
    let row_kinds = connection
        .prepare(
            "SELECT entity_kind FROM workspace_change_rows
             WHERE change_id = ?1 ORDER BY seq ASC",
        )
        .unwrap()
        .query_map(params![change_id], |row| row.get::<_, String>(0))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(
        row_kinds,
        vec!["region", "margin_position", "margin_position"]
    );
    let changes_before_failure: i64 = connection
        .query_row("SELECT count(*) FROM workspace_changes", [], |row| {
            row.get(0)
        })
        .unwrap();
    drop(connection);

    let duplicate = vec![positions[0].clone(), positions[0].clone()];
    let error = database
        .upsert_canvas_layout(&project_key, state.registry_revision, None, &duplicate)
        .unwrap_err();
    assert!(matches!(error, WorkspaceError::Validation(_)));
    let invalid = vec![margin_position(
        "theory/ddpm.md",
        "reg_child",
        0,
        900_000,
        100_000,
        200_000,
        false,
    )];
    let error = database
        .upsert_canvas_layout(&project_key, state.registry_revision, None, &invalid)
        .unwrap_err();
    assert!(matches!(error, WorkspaceError::Validation(_)));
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
        saved_positions
    );
    let connection = database.connect().unwrap();
    let changes_after_failure: i64 = connection
        .query_row("SELECT count(*) FROM workspace_changes", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(changes_after_failure, changes_before_failure);
    drop(connection);

    let state = database
        .undo(&project_key, state.registry_revision)
        .unwrap();
    assert_eq!(state.registry_revision, initial_revision + 2);
    assert_eq!(
        database
            .load_registry(&project_key)
            .unwrap()
            .file
            .regions
            .into_iter()
            .find(|region| region.id == "reg_parent")
            .unwrap()
            .label,
        original_label
    );
    assert!(database
        .load_margin_positions(&project_key)
        .unwrap()
        .is_empty());
    let state = database
        .redo(&project_key, state.registry_revision)
        .unwrap();
    assert_eq!(state.registry_revision, initial_revision + 3);
    assert_eq!(
        database.load_margin_positions(&project_key).unwrap(),
        saved_positions
    );
    drop(database);

    let reopened = Database::open(&database_path).unwrap();
    assert_eq!(
        reopened
            .load_registry(&project_key)
            .unwrap()
            .file
            .regions
            .into_iter()
            .find(|region| region.id == "reg_parent")
            .unwrap()
            .label,
        "移动后的外框"
    );
    assert_eq!(
        reopened.load_margin_positions(&project_key).unwrap(),
        saved_positions
    );
    assert_sqlite_integrity(&reopened);
}

#[test]
fn rewire_link_and_detached_code_share_one_undo_group() {
    let (temp, project) = setup_project();
    let database_path = temp.path().join("data/heron.db");
    let database = Database::open(&database_path).unwrap();
    let state = database.ensure_project(&project).unwrap();
    let state = database
        .initialize_registry(&state.project_key, &sample_file())
        .unwrap();
    let project_key = state.project_key.clone();
    let initial_revision = state.registry_revision;
    let original = database
        .load_registry(&project_key)
        .unwrap()
        .file
        .links
        .into_iter()
        .find(|link| link.id == "lnk_noise")
        .unwrap();
    let mut updated = original.clone();
    updated.code.start = 11;
    updated.code.end = 11;
    updated.source = Source::User;
    let detached = CodeBlock {
        id: "code_detached".to_string(),
        color: 2,
        code: original.code.clone(),
    };
    let state = database
        .rewire_link(&project_key, initial_revision, &updated, Some(&detached))
        .unwrap();
    assert_eq!(state.registry_revision, initial_revision + 1);
    let loaded = database.load_registry(&project_key).unwrap().file;
    assert_eq!(
        loaded
            .links
            .iter()
            .find(|link| link.id == "lnk_noise")
            .unwrap(),
        &updated
    );
    assert!(loaded.code_blocks.iter().any(|block| block == &detached));

    let connection = database.connect().unwrap();
    let (change_id, label): (i64, String) = connection
        .query_row(
            "SELECT change_id, label FROM workspace_changes
             WHERE project_key = ?1 AND label = 'rewire_link'",
            params![project_key],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(label, "rewire_link");
    let row_kinds = connection
        .prepare(
            "SELECT entity_kind FROM workspace_change_rows
             WHERE change_id = ?1 ORDER BY seq ASC",
        )
        .unwrap()
        .query_map(params![change_id], |row| row.get::<_, String>(0))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(row_kinds, vec!["link", "code_block"]);
    drop(connection);

    let state = database
        .undo(&project_key, state.registry_revision)
        .unwrap();
    assert_eq!(state.registry_revision, initial_revision + 2);
    let loaded = database.load_registry(&project_key).unwrap().file;
    assert_eq!(
        loaded
            .links
            .iter()
            .find(|link| link.id == "lnk_noise")
            .unwrap(),
        &original
    );
    assert!(!loaded
        .code_blocks
        .iter()
        .any(|block| block.id == "code_detached"));
    let state = database
        .redo(&project_key, state.registry_revision)
        .unwrap();
    assert_eq!(state.registry_revision, initial_revision + 3);
    let loaded = database.load_registry(&project_key).unwrap().file;
    assert_eq!(
        loaded
            .links
            .iter()
            .find(|link| link.id == "lnk_noise")
            .unwrap(),
        &updated
    );
    assert!(loaded.code_blocks.iter().any(|block| block == &detached));

    let invalid_block = CodeBlock {
        id: "lnk_noise".to_string(),
        color: 2,
        code: original.code.clone(),
    };
    let error = database
        .rewire_link(
            &project_key,
            state.registry_revision,
            &updated,
            Some(&invalid_block),
        )
        .unwrap_err();
    assert!(matches!(error, WorkspaceError::Validation(_)));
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
