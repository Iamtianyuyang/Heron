use super::*;

#[test]
fn legacy_database_is_backed_up_before_workspace_tables_are_added() {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    fs::create_dir_all(&data).unwrap();
    let path = data.join("heron.db");
    {
        let legacy = Connection::open(&path).unwrap();
        legacy
            .execute_batch(
                "CREATE TABLE runs (
                    id TEXT PRIMARY KEY, plugin_id TEXT NOT NULL, plugin_version TEXT NOT NULL,
                    revision TEXT NOT NULL, revision_kind TEXT NOT NULL, dirty INTEGER NOT NULL,
                    parameters TEXT NOT NULL, input_hash TEXT NOT NULL, environment TEXT NOT NULL,
                    status TEXT NOT NULL, validation_status TEXT NOT NULL, exit_code INTEGER,
                    error TEXT, run_dir TEXT NOT NULL, created_at INTEGER NOT NULL,
                    started_at INTEGER, finished_at INTEGER
                );
                CREATE TABLE artifacts (
                    run_id TEXT NOT NULL, name TEXT NOT NULL, path TEXT NOT NULL,
                    size INTEGER NOT NULL, sha256 TEXT NOT NULL,
                    PRIMARY KEY (run_id, name)
                );
                INSERT INTO runs
                    (id, plugin_id, plugin_version, revision, revision_kind, dirty,
                     parameters, input_hash, environment, status, validation_status,
                     run_dir, created_at)
                VALUES ('legacy-run', 'test.plugin', '0.0.1', 'abc', 'git', 0,
                     '{}', 'hash', '{}', 'succeeded', 'passed', 'runs/legacy-run', 1);
                INSERT INTO artifacts (run_id, name, path, size, sha256)
                VALUES ('legacy-run', 'report', 'report.txt', 42, 'digest');",
            )
            .unwrap();
    }

    let database = Database::open(&path).unwrap();
    let project = database.ensure_project(temp.path()).unwrap();
    let backups: Vec<PathBuf> = fs::read_dir(&data)
        .unwrap()
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("heron.db.pre-v0-"))
        })
        .collect();
    assert_eq!(backups.len(), 1);
    let connection = Connection::open(&path).unwrap();
    let version: i32 = connection
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .unwrap();
    assert_eq!(version, WORKSPACE_SCHEMA_VERSION);
    let tables: i64 = connection
        .query_row(
            "SELECT count(*) FROM sqlite_master
             WHERE type = 'table' AND name LIKE 'workspace_%'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert!(tables >= 6);
    drop(database);
    drop(connection);

    let reopened = Database::open(&path).unwrap();
    assert_eq!(
        reopened.project_state_by_root(temp.path()).unwrap(),
        Some(project)
    );
    let preserved: bool = reopened
        .connect()
        .unwrap()
        .query_row(
            "SELECT r.status = 'succeeded' AND r.validation_status = 'passed'
                 AND a.path = 'report.txt' AND a.size = 42 AND a.sha256 = 'digest'
             FROM runs r JOIN artifacts a ON a.run_id = r.id
             WHERE r.id = 'legacy-run' AND a.name = 'report'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert!(preserved);
    let backups_after_reopen = fs::read_dir(&data)
        .unwrap()
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("heron.db.pre-v0-"))
        })
        .count();
    assert_eq!(backups_after_reopen, 1);
}

#[test]
fn agent_tables_are_dropped_when_a_v14_database_upgrades() {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    fs::create_dir_all(&data).unwrap();
    let path = data.join("heron.db");
    {
        let legacy = Connection::open(&path).unwrap();
        legacy
            .execute_batch(
                "CREATE TABLE agent_runs (
                    project_key TEXT NOT NULL, id TEXT NOT NULL,
                    PRIMARY KEY (project_key, id)
                );
                CREATE TABLE agent_messages (
                    project_key TEXT NOT NULL, run_id TEXT NOT NULL,
                    seq INTEGER NOT NULL, text TEXT NOT NULL
                );
                CREATE TABLE agent_permission_requests (
                    project_key TEXT NOT NULL, run_id TEXT NOT NULL,
                    id TEXT NOT NULL, PRIMARY KEY (project_key, run_id, id)
                );
                CREATE TABLE agent_file_changes (
                    project_key TEXT NOT NULL, run_id TEXT NOT NULL,
                    id TEXT NOT NULL, PRIMARY KEY (project_key, run_id, id)
                );
                INSERT INTO agent_runs VALUES ('proj', 'run-1');
                INSERT INTO agent_messages VALUES ('proj', 'run-1', 1, 'hi');
                INSERT INTO agent_permission_requests VALUES ('proj', 'run-1', 'perm-1');
                INSERT INTO agent_file_changes VALUES ('proj', 'run-1', 'change-1');
                CREATE TABLE preserved_records (
                    id TEXT PRIMARY KEY, value TEXT NOT NULL
                );
                INSERT INTO preserved_records VALUES ('keep', 'row');
                PRAGMA user_version = 14;",
            )
            .unwrap();
    }

    let database = Database::open(&path).unwrap();
    assert_sqlite_integrity(&database);
    let connection = database.connect().unwrap();
    let version: i32 = connection
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .unwrap();
    assert_eq!(version, WORKSPACE_SCHEMA_VERSION);
    let agent_tables: i64 = connection
        .query_row(
            "SELECT count(*) FROM sqlite_master
             WHERE type = 'table' AND name IN (
                 'agent_runs', 'agent_messages',
                 'agent_permission_requests', 'agent_file_changes'
             )",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(agent_tables, 0);
    let preserved: String = connection
        .query_row(
            "SELECT value FROM preserved_records WHERE id = 'keep'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(preserved, "row");
    let workspace_tables: i64 = connection
        .query_row(
            "SELECT count(*) FROM sqlite_master
             WHERE type = 'table' AND name LIKE 'workspace_%'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert!(workspace_tables >= 6);
}

#[test]
fn sqlite_registry_round_trips_and_supports_revisioned_undo_redo() {
    let (_temp, project) = setup_project();
    let database = Database::open(_temp.path().join("data/heron.db")).unwrap();
    let state = database.ensure_project(&project).unwrap();
    assert!(!state.loaded);
    let file = sample_file();
    let state = database
        .initialize_registry(&state.project_key, &file)
        .unwrap();
    assert!(state.loaded);
    assert_eq!(state.registry_revision, 1);
    assert_eq!(state.registry_schema, DRAWING_SCHEMA);

    let loaded = database.load_registry(&state.project_key).unwrap();
    assert_eq!(canonical(loaded.file), canonical(file.clone()));

    let mut region = file.regions[1].clone();
    region.label = "更新后的标签".to_string();
    let state = database
        .upsert_region(&state.project_key, state.registry_revision, &region)
        .unwrap();
    assert_eq!(state.registry_revision, 2);
    assert_eq!(
        database
            .upsert_region(&state.project_key, 1, &region)
            .unwrap_err(),
        WorkspaceError::StaleRevision {
            expected: 1,
            actual: 2
        }
    );
    assert_eq!(
        database
            .load_registry(&state.project_key)
            .unwrap()
            .file
            .regions
            .iter()
            .find(|item| item.id == "reg_child")
            .unwrap()
            .label,
        "更新后的标签"
    );

    let state = database
        .remove_region(&state.project_key, state.registry_revision, "reg_parent")
        .unwrap();
    assert_eq!(state.registry_revision, 3);
    let after_remove = database.load_registry(&state.project_key).unwrap().file;
    assert!(after_remove
        .regions
        .iter()
        .all(|item| item.id != "reg_parent"));
    assert!(after_remove
        .regions
        .iter()
        .all(|item| item.parent_id.is_none()));
    let surviving_link = after_remove
        .links
        .iter()
        .find(|item| item.id == "lnk_noise")
        .unwrap();
    assert_eq!(surviving_link.region_id.as_deref(), Some("reg_child"));
    after_remove.validate().unwrap();

    let history = database
        .undo_with_history(&state.project_key, state.registry_revision)
        .unwrap();
    assert_eq!(history.label, "remove_region");
    assert!(history.entities.contains(&HistoryEntity {
        kind: HistoryEntityKind::Region,
        id: "reg_parent".to_string(),
    }));
    assert!(history.entities.contains(&HistoryEntity {
        kind: HistoryEntityKind::Region,
        id: "reg_child".to_string(),
    }));
    let state = history.state;
    assert_eq!(state.registry_revision, 4);
    let after_undo = database.load_registry(&state.project_key).unwrap().file;
    assert_eq!(after_undo.regions.len(), 2);
    assert_eq!(
        after_undo
            .regions
            .iter()
            .find(|item| item.id == "reg_child")
            .unwrap()
            .parent_id
            .as_deref(),
        Some("reg_parent")
    );
    assert_eq!(
        after_undo
            .links
            .iter()
            .find(|item| item.id == "lnk_noise")
            .unwrap()
            .region_id
            .as_deref(),
        Some("reg_child")
    );
    after_undo.validate().unwrap();

    let history = database
        .redo_with_history(&state.project_key, state.registry_revision)
        .unwrap();
    assert_eq!(history.label, "remove_region");
    assert!(history.entities.contains(&HistoryEntity {
        kind: HistoryEntityKind::Region,
        id: "reg_parent".to_string(),
    }));
    let state = history.state;
    let after_redo = database.load_registry(&state.project_key).unwrap().file;
    assert!(after_redo
        .regions
        .iter()
        .all(|item| item.id != "reg_parent"));
    after_redo.validate().unwrap();

    let state = database
        .undo(&state.project_key, state.registry_revision)
        .unwrap();
    let mut other = file.regions[0].clone();
    other.label = "新的分支".to_string();
    let state = database
        .upsert_region(&state.project_key, state.registry_revision, &other)
        .unwrap();
    assert!(matches!(
        database.redo(&state.project_key, state.registry_revision),
        Err(WorkspaceError::NotFound(_))
    ));
}

#[test]
fn rejects_duplicate_associations_and_parent_cycles() {
    let (temp, project) = setup_project();
    let database = Database::open(temp.path().join("data/heron.db")).unwrap();
    let state = database.ensure_project(&project).unwrap();
    let mut file = sample_file();
    file.regions[0].parent_id = Some("reg_child".to_string());
    assert!(matches!(
        database.initialize_registry(&state.project_key, &file),
        Err(WorkspaceError::Validation(_))
    ));

    let mut file = sample_file();
    let mut duplicate = file.links[0].clone();
    duplicate.id = "lnk_duplicate".to_string();
    file.links.push(duplicate);
    let state = database.ensure_project(&project).unwrap();
    assert!(matches!(
        database.initialize_registry(&state.project_key, &file),
        Err(WorkspaceError::Validation(_))
    ));
}

#[test]
fn yaml_import_export_round_trips_and_preserves_backups() {
    let (temp, project) = setup_project();
    let database = Database::open(temp.path().join("data/heron.db")).unwrap();
    let file = sample_file();
    let original_yaml = links_yaml(&file).unwrap();
    fs::write(project.join(LINKS_PATH), &original_yaml).unwrap();

    let state = database.ensure_project(&project).unwrap();
    let imported = database
        .import_links_yaml(&state.project_key, None)
        .unwrap();
    assert!(imported.warnings.is_empty());
    assert_eq!(imported.skipped_records, 0);
    assert_eq!(imported.state.registry_revision, 1);
    assert_eq!(
        imported.imported_hash.as_deref(),
        imported.state.last_import_hash.as_deref()
    );
    assert_eq!(
        canonical(database.load_registry(&state.project_key).unwrap().file),
        canonical(file.clone())
    );

    let mut edited = file.clone();
    edited.regions[0].label = "导出前修改".to_string();
    let loaded = database.load_registry(&state.project_key).unwrap();
    let state = database
        .replace_registry(&state.project_key, loaded.state.registry_revision, &edited)
        .unwrap();
    let exported = database
        .export_links_yaml(&state.project_key, Some(state.registry_revision))
        .unwrap();
    assert_eq!(
        fs::read_to_string(project.join(LINKS_PATH)).unwrap(),
        links_yaml(&edited).unwrap()
    );
    let backup = exported.backed_up.expect("existing YAML must be backed up");
    assert_eq!(fs::read_to_string(backup).unwrap(), original_yaml);
    assert_eq!(
        exported.hash,
        exported.state.last_export_hash.clone().unwrap()
    );
}

#[test]
fn yaml_conflicts_preserve_external_files_and_allow_explicit_reimport() {
    let (temp, project) = setup_project();
    let database = Database::open(temp.path().join("data/heron.db")).unwrap();
    let file = sample_file();
    fs::write(project.join(LINKS_PATH), links_yaml(&file).unwrap()).unwrap();
    let state = database.ensure_project(&project).unwrap();
    let state = database
        .import_links_yaml(&state.project_key, None)
        .unwrap()
        .state;

    let mut external = file.clone();
    external.regions[0].label = "外部修改".to_string();
    external.regions[0].summary = "外部摘要".to_string();
    let external_yaml = links_yaml(&external).unwrap();
    fs::write(project.join(LINKS_PATH), &external_yaml).unwrap();

    let error = database
        .export_links_yaml(&state.project_key, Some(state.registry_revision))
        .unwrap_err();
    match error {
        WorkspaceError::Conflict(conflict) => assert_eq!(conflict.code, "file-changed"),
        other => panic!("expected conflict, got {other:?}"),
    }
    assert_eq!(
        fs::read_to_string(project.join(LINKS_PATH)).unwrap(),
        external_yaml
    );

    let reimported = database
        .import_links_yaml(&state.project_key, Some(state.registry_revision))
        .unwrap();
    assert_eq!(
        reimported.state.registry_revision,
        state.registry_revision + 1
    );
    let loaded = database.load_registry(&state.project_key).unwrap();
    assert_eq!(
        loaded
            .file
            .regions
            .iter()
            .find(|region| region.id == "reg_parent")
            .unwrap()
            .label,
        "外部修改"
    );

    fs::remove_file(project.join(LINKS_PATH)).unwrap();
    let error = database
        .export_links_yaml(&state.project_key, None)
        .unwrap_err();
    match error {
        WorkspaceError::Conflict(conflict) => assert_eq!(conflict.code, "file-removed"),
        other => panic!("expected removed-file conflict, got {other:?}"),
    }
}

#[test]
fn yaml_export_refuses_to_overwrite_an_unimported_file() {
    let (temp, project) = setup_project();
    let database = Database::open(temp.path().join("data/heron.db")).unwrap();
    let state = database.ensure_project(&project).unwrap();
    let sentinel = "schema: 3\nregions: []\nlinks: []\nevidence: []\n";
    fs::write(project.join(LINKS_PATH), sentinel).unwrap();
    let error = database
        .export_links_yaml(&state.project_key, None)
        .unwrap_err();
    match error {
        WorkspaceError::Conflict(conflict) => assert_eq!(conflict.code, "file-exists"),
        other => panic!("expected existing-file conflict, got {other:?}"),
    }
    assert_eq!(
        fs::read_to_string(project.join(LINKS_PATH)).unwrap(),
        sentinel
    );
}

#[test]
fn lenient_import_surfaces_skipped_records_and_warnings() {
    let (temp, project) = setup_project();
    let database = Database::open(temp.path().join("data/heron.db")).unwrap();
    fs::write(
        project.join(LINKS_PATH),
        "schema: 3\nregions: []\nlinks:\n  - id: broken\n    role: implements\n    theory: {}\n    code: {}\nevidence: []\n",
    )
    .unwrap();
    let state = database.ensure_project(&project).unwrap();
    let result = database
        .import_links_yaml(&state.project_key, None)
        .unwrap();
    assert_eq!(result.skipped_records, 1);
    assert_eq!(result.warnings.len(), 1);
    assert!(result.warnings[0].contains("links[0]"));
    assert!(database
        .load_registry(&state.project_key)
        .unwrap()
        .file
        .links
        .is_empty());
}

#[test]
fn import_rejects_corrupt_files_and_oversized_files() {
    let (temp, project) = setup_project();
    let database = Database::open(temp.path().join("data/heron.db")).unwrap();
    let state = database.ensure_project(&project).unwrap();
    fs::write(project.join(LINKS_PATH), "schema: 99\nregions: []\n").unwrap();
    assert!(matches!(
        database.import_links_yaml(&state.project_key, None),
        Err(WorkspaceError::Validation(_))
    ));
    let mut oversized = b"schema: 3\n".to_vec();
    oversized.resize((MAX_LINKS_BYTES + 1024) as usize, b' ');
    fs::write(project.join(LINKS_PATH), oversized).unwrap();
    assert!(matches!(
        database.import_links_yaml(&state.project_key, None),
        Err(WorkspaceError::Validation(_))
    ));
    assert!(
        !database
            .project_state(&state.project_key)
            .unwrap()
            .unwrap()
            .loaded
    );
}
