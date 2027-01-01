//! `workspace.rs` 的测试：按主题分文件，全部只经过 `ProjectSession` 这类公开入口验证。

mod blocks;
mod history;
mod pdf_area;
mod ports;
mod preferences;

use super::*;
use rusqlite::Connection;
use tempfile::tempdir;

const AREA_DIGEST: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn quote(text: &str, hash: &str) -> QuoteAnchor {
    QuoteAnchor {
        text: text.to_string(),
        prefix: String::new(),
        suffix: String::new(),
        ordinal: 1,
        hash: format!("sha256:{hash}"),
    }
}

fn sample_file() -> LinksFile {
    LinksFile {
        schema: DRAWING_SCHEMA,
        regions: vec![
            Region {
                id: "reg_parent".to_string(),
                parent_id: None,
                theory: TheoryRange {
                    path: "papers/ddpm.pdf".to_string(),
                    heading: Vec::new(),
                    start: quote("predict", "aaaa"),
                    end: quote("noise", "bbbb"),
                    area: Some(PageArea {
                        page: 1,
                        left: 100_000,
                        top: 100_000,
                        right: 500_000,
                        bottom: 500_000,
                        digest: AREA_DIGEST.to_string(),
                    }),
                },
                kind: RegionKind::Objective,
                label: "预测噪声".to_string(),
                summary: "目标区域".to_string(),
                source: Source::Agent,
                review: Review::Confirmed,
                muted: false,
                color: Some(2),
                created_at: "t1".to_string(),
                updated_at: "t2".to_string(),
            },
            Region {
                id: "reg_child".to_string(),
                parent_id: Some("reg_parent".to_string()),
                theory: TheoryRange {
                    path: "theory/ddpm.md".to_string(),
                    heading: vec!["Training".to_string()],
                    start: quote("loss", "cccc"),
                    end: quote("gradient", "dddd"),
                    area: None,
                },
                kind: RegionKind::Derivation,
                label: "损失推导".to_string(),
                summary: String::new(),
                source: Source::User,
                review: Review::Draft,
                muted: true,
                color: None,
                created_at: "t3".to_string(),
                updated_at: "t4".to_string(),
            },
        ],
        code_blocks: vec![CodeBlock {
            id: "blk_forward".to_string(),
            color: 1,
            code: CodeAnchor {
                path: "src/train.py".to_string(),
                symbol: Some("forward".to_string()),
                language: Some("python".to_string()),
                start: 10,
                end: 12,
                start_column: Some(5),
                end_column: Some(15),
                snippet: "model(x, t)".to_string(),
                hash: "sha256:eeee".to_string(),
            },
        }],
        links: vec![Link {
            id: "lnk_noise".to_string(),
            region_id: Some("reg_child".to_string()),
            role: Role::Implements,
            theory: TheoryAnchor {
                path: "theory/ddpm.md".to_string(),
                heading: vec!["Training".to_string()],
                quote: quote("predict noise", "ffff"),
            },
            code: CodeAnchor {
                path: "src/train.py".to_string(),
                symbol: None,
                language: Some("python".to_string()),
                start: 10,
                end: 10,
                start_column: Some(5),
                end_column: Some(15),
                snippet: "model(x,t)".to_string(),
                hash: "sha256:1111".to_string(),
            },
            note: "训练目标".to_string(),
            source: Source::User,
            review: Review::Confirmed,
            muted: false,
            created_at: "t5".to_string(),
            updated_at: "t6".to_string(),
        }],
        evidence: vec![Evidence {
            id: "ev_loss".to_string(),
            link_id: Some("lnk_noise".to_string()),
            region_id: Some("reg_parent".to_string()),
            path: "experiments/loss.json".to_string(),
            note: "loss".to_string(),
            created_at: "t7".to_string(),
        }],
        frame_ports: Vec::new(),
        port_bindings: Vec::new(),
        frame_links: Vec::new(),
    }
}

fn canonical(mut file: LinksFile) -> LinksFile {
    file.sort();
    file
}

pub(super) fn setup_project() -> (tempfile::TempDir, PathBuf) {
    let temp = tempdir().unwrap();
    let project = temp.path().join("project");
    fs::create_dir_all(project.join("theory")).unwrap();
    (temp, project)
}

fn margin_position(
    document_path: &str,
    note_key: &str,
    page: u32,
    x: i32,
    y: i32,
    width: i32,
    inline: bool,
) -> MarginPosition {
    MarginPosition {
        document_path: document_path.to_string(),
        note_key: note_key.to_string(),
        page,
        x,
        y,
        width,
        height: Some(300_000),
        inline,
        updated_at: 0,
    }
}

fn assert_sqlite_integrity(database: &Database) {
    let connection = database.connect().unwrap();
    let integrity: String = connection
        .query_row("PRAGMA integrity_check", [], |row| row.get(0))
        .unwrap();
    assert_eq!(integrity, "ok");
    let mut statement = connection.prepare("PRAGMA foreign_key_check").unwrap();
    let violations = statement
        .query_map([], |row| row.get::<_, String>(0))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert!(
        violations.is_empty(),
        "foreign key violations: {violations:?}"
    );
}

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
