use super::*;
use std::collections::BTreeMap;

mod pairs;

#[test]
fn populated_v5_migration_backs_up_reading_state_and_keeps_the_journal() {
    verify_preference_migration(5);
}

#[test]
fn populated_v6_migration_keeps_stroke_mode_and_adds_a_balanced_split() {
    verify_preference_migration(6);
}

#[test]
fn populated_v7_migration_keeps_the_collapsed_split_and_defaults_sidebar_sizes() {
    verify_preference_migration(7);
}

#[test]
fn populated_v8_adds_empty_source_drafts_without_changing_sidebar_or_history() {
    verify_preference_migration(8);
}

fn verify_preference_migration(previous_version: i32) {
    assert_eq!(WORKSPACE_SCHEMA_VERSION, 16);
    let (temp, root) = setup_project();
    let path = temp.path().join("data/heron.db");
    let database = Database::open(&path).unwrap();
    let key = database.ensure_project(&root).unwrap().project_key;
    let state = database.initialize_registry(&key, &sample_file()).unwrap();
    let mut region = sample_file().regions.remove(0);
    region.summary = "改动必须可撤销".into();
    database
        .upsert_region(&key, state.registry_revision, &region)
        .unwrap();
    database
        .save_reading_position(&key, "papers/ddpm.pdf", 1, Some(4))
        .unwrap();
    database
        .save_reading_selection(&key, Some("papers/ddpm.pdf"), Some(&region.id), None)
        .unwrap();
    let registry = database.load_registry(&key).unwrap();
    let reading = database.reading_state(&key).unwrap();
    drop(database);
    let mut preferences = ReadingPreferences::default();
    {
        let connection = Connection::open(&path).unwrap();
        connection
            .execute_batch("DROP TABLE workspace_reading_pairs; DROP TABLE workspace_stickies; DROP TABLE workspace_source_drafts;")
            .unwrap();
        if previous_version == 5 {
            connection
                .execute_batch("DROP TABLE workspace_reading_preferences;")
                .unwrap();
        } else if previous_version == 8 {
            connection
                .execute(
                    "INSERT INTO workspace_reading_preferences
                        (project_key, sidebar_width, regions_height) VALUES (?1, 340, 190)",
                    [&key],
                )
                .unwrap();
            preferences.sidebar = SidebarLayout {
                width: Some(340),
                regions_height: Some(190),
            };
        } else {
            connection
                .execute_batch(
                    "ALTER TABLE workspace_reading_preferences DROP COLUMN sidebar_width;
                     ALTER TABLE workspace_reading_preferences DROP COLUMN regions_height;",
                )
                .unwrap();
            if previous_version == 6 {
                connection
                    .execute_batch(
                        "ALTER TABLE workspace_reading_preferences DROP COLUMN collapsed_pane;
                         ALTER TABLE workspace_reading_preferences DROP COLUMN split_ratio;",
                    )
                    .unwrap();
            }
            connection
                .execute(
                    "INSERT INTO workspace_reading_preferences (project_key, stroke_mode) VALUES (?1, 'all')",
                    [&key],
                )
                .unwrap();
            preferences.stroke_mode = StrokeMode::All;
            if previous_version == 7 {
                connection
                    .execute(
                        "UPDATE workspace_reading_preferences SET split_ratio = 0.625,
                         collapsed_pane = 'source' WHERE project_key = ?1",
                        [&key],
                    )
                    .unwrap();
                preferences.split = SplitLayout {
                    ratio: 0.625,
                    collapsed: Some(CollapsedPane::Source),
                };
            }
        }
        connection
            .pragma_update(None, "user_version", previous_version)
            .unwrap();
    }

    let database = Database::open(&path).unwrap();
    let backups: Vec<_> = fs::read_dir(path.parent().unwrap())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with(&format!("heron.db.pre-v{previous_version}-"))
        })
        .collect();
    assert_eq!(backups.len(), 1);
    let backup = Database::open_read_only(&backups[0]).unwrap();
    assert!(backup.source_draft_paths(&key).is_err());
    assert!(database.source_draft_paths(&key).unwrap().is_empty());
    for (store, version) in [
        (&backup, previous_version),
        (&database, WORKSPACE_SCHEMA_VERSION),
    ] {
        let connection = store.connect().unwrap();
        let actual: i32 = connection
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        assert_eq!(actual, version);
        let sticky_tables: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM sqlite_schema WHERE type = 'table' AND name = 'workspace_stickies'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(
            sticky_tables,
            i64::from(version == WORKSPACE_SCHEMA_VERSION)
        );
        assert_eq!(store.load_registry(&key).unwrap(), registry);
        assert_eq!(store.reading_state(&key).unwrap(), reading);
        assert_sqlite_integrity(store);
    }
    assert_eq!(database.reading_preferences(&key).unwrap(), preferences);
    let connection = database.connect().unwrap();
    let rows: i64 = connection
        .query_row(
            "SELECT COUNT(*) FROM workspace_reading_preferences",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(rows, i64::from(previous_version >= 6));
    preferences.sidebar = SidebarLayout {
        width: Some(320),
        regions_height: Some(184),
    };
    preferences.stroke_mode = StrokeMode::Focus;
    preferences.split = SplitLayout {
        ratio: 0.75,
        collapsed: Some(CollapsedPane::Paper),
    };
    database
        .save_reading_preferences(&key, preferences)
        .unwrap();
    assert_eq!(database.load_registry(&key).unwrap(), registry);
    assert_eq!(database.reading_state(&key).unwrap(), reading);
    let undo = database
        .undo_with_history(&key, registry.state.registry_revision)
        .unwrap();
    assert_eq!(undo.label, "upsert_region");
    assert_eq!(
        database.load_registry(&key).unwrap().file,
        canonical(sample_file())
    );
    preferences.stroke_mode = StrokeMode::Hidden;
    database
        .save_reading_preferences(&key, preferences)
        .unwrap();
    database.redo(&key, undo.state.registry_revision).unwrap();
    assert_eq!(database.load_registry(&key).unwrap().file, registry.file);
    assert_eq!(database.reading_preferences(&key).unwrap(), preferences);
}

#[test]
fn v7_named_column_upsert_keeps_v8_sidebar_sizes() {
    let (temp, root) = setup_project();
    let database = Database::open(temp.path().join("data/heron.db")).unwrap();
    let key = database.ensure_project(&root).unwrap().project_key;
    let sidebar = SidebarLayout {
        width: Some(540),
        regions_height: Some(96),
    };
    database
        .save_reading_preferences(
            &key,
            ReadingPreferences {
                sidebar,
                ..Default::default()
            },
        )
        .unwrap();
    database
        .connect()
        .unwrap()
        .execute(
            "INSERT INTO workspace_reading_preferences
                 (project_key, stroke_mode, split_ratio, collapsed_pane) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(project_key) DO UPDATE SET stroke_mode = excluded.stroke_mode,
                 split_ratio = excluded.split_ratio, collapsed_pane = excluded.collapsed_pane",
            params![key, "hidden", 0.75, "paper"],
        )
        .unwrap();
    let saved = database.reading_preferences(&key).unwrap();
    assert_eq!(saved.sidebar, sidebar);
    assert_eq!(saved.stroke_mode, StrokeMode::Hidden);
    assert_eq!(saved.split.ratio, 0.75);
    assert_eq!(saved.split.collapsed, Some(CollapsedPane::Paper));
}

#[test]
fn only_registered_projects_can_save_recognized_modes() {
    let (temp, root) = setup_project();
    let database = Database::open(temp.path().join("data/heron.db")).unwrap();
    let key = database.ensure_project(&root).unwrap().project_key;
    let mut preferences = ReadingPreferences {
        stroke_mode: StrokeMode::All,
        ..Default::default()
    };
    assert!(database
        .save_reading_preferences("missing", preferences)
        .is_err());
    assert!(database.reading_preferences("missing").is_err());
    database
        .save_reading_preferences(&key, preferences)
        .unwrap();
    let connection = database.connect().unwrap();
    for invalid in [
        "stroke_mode = 'invalid'",
        "split_ratio = 0.0",
        "split_ratio = 1.0",
        "collapsed_pane = 'both'",
        "sidebar_width = 203",
        "sidebar_width = 541",
        "sidebar_width = 320.5",
        "regions_height = 95",
        "regions_height = 621",
        "regions_height = 'auto'",
    ] {
        let update =
            format!("UPDATE workspace_reading_preferences SET {invalid} WHERE project_key = ?1");
        assert!(connection.execute(&update, [&key]).is_err());
    }
    let reader = Database::open_read_only(database.path()).unwrap();
    assert!(reader.save_reading_preferences(&key, preferences).is_err());
    assert_eq!(reader.reading_preferences(&key).unwrap(), preferences);
    preferences.split.ratio = f32::NAN;
    assert!(database
        .save_reading_preferences(&key, preferences)
        .is_err());
}

#[test]
fn v15_upgrade_keeps_the_registry_and_stores_wire_layouts() {
    let (temp, root) = setup_project();
    let path = temp.path().join("data/heron.db");
    let database = Database::open(&path).unwrap();
    let key = database.ensure_project(&root).unwrap().project_key;
    let state = database.initialize_registry(&key, &sample_file()).unwrap();
    database
        .connect()
        .unwrap()
        .execute_batch("DROP TABLE workspace_wire_layouts; PRAGMA user_version = 15;")
        .unwrap();
    drop(database);

    let database = Database::open(&path).unwrap();
    let version: i32 = database
        .connect()
        .unwrap()
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .unwrap();
    assert_eq!(version, WORKSPACE_SCHEMA_VERSION);
    assert!(database.wire_layouts(&key).unwrap().is_empty());
    assert_eq!(
        database.load_registry(&key).unwrap().file,
        canonical(sample_file())
    );
    assert_eq!(
        database
            .load_registry(&key)
            .unwrap()
            .state
            .registry_revision,
        state.registry_revision
    );

    let wire = |source: &str| ("papers/ddpm.pdf".to_string(), source.to_string());
    let layouts = BTreeMap::from([
        (wire("src/train.py"), Some("{\"dense\":true}".to_string())),
        (
            wire("theory/ddpm.md"),
            Some("{\"dense\":false}".to_string()),
        ),
    ]);
    database
        .save_reading_choices_with_layouts(&key, ReadingPreferences::default(), &[], &layouts)
        .unwrap();
    let mut saved = database.wire_layouts(&key).unwrap();
    assert_eq!(saved.len(), 2);
    assert_eq!(
        saved.remove(&wire("src/train.py")),
        Some("{\"dense\":true}".to_string())
    );

    let delete = BTreeMap::from([(wire("src/train.py"), None)]);
    database
        .save_reading_choices_with_layouts(&key, ReadingPreferences::default(), &[], &delete)
        .unwrap();
    let remaining = database.wire_layouts(&key).unwrap();
    assert_eq!(remaining.len(), 1);
    assert_eq!(
        remaining.get(&wire("theory/ddpm.md")),
        Some(&"{\"dense\":false}".to_string())
    );
}
