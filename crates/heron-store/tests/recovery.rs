use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

use heron_domain::links::LinksFile;
use heron_store::Database;
use rusqlite::{params, Connection};
use tempfile::tempdir;

#[test]
fn crash_during_write_helper() {
    let Some(path) = std::env::var_os("HERON_CRASH_DB") else {
        return;
    };
    let project_key = std::env::var("HERON_CRASH_PROJECT_KEY").unwrap();
    let connection = Connection::open(Path::new(&path)).unwrap();
    connection.busy_timeout(Duration::from_secs(5)).unwrap();
    connection.execute_batch("BEGIN IMMEDIATE").unwrap();
    connection
        .execute(
            "UPDATE workspace_projects SET registry_revision = 999 WHERE project_key = ?1",
            params![project_key],
        )
        .unwrap();
    connection
        .execute(
            "INSERT INTO workspace_reading_positions
                (project_key, document_path, line_number, updated_at)
             VALUES (?1, 'theory/uncommitted.md', 9, 999)",
            params![project_key],
        )
        .unwrap();
    std::process::exit(77);
}

#[test]
fn killed_writer_rolls_back_and_reopens_with_integrity() {
    let temp = tempdir().unwrap();
    let project = temp.path().join("project");
    let data = temp.path().join("data");
    let database_path = data.join("heron.db");
    fs::create_dir_all(project.join("theory")).unwrap();
    fs::write(project.join("theory/source.md"), "# unchanged\n").unwrap();
    fs::write(
        project.join("theory/links.yaml"),
        "schema: 3\nregions: []\nlinks: []\nevidence: []\n",
    )
    .unwrap();
    let yaml_before = fs::read(project.join("theory/links.yaml")).unwrap();
    let source_before = fs::read(project.join("theory/source.md")).unwrap();
    let state = {
        let database = Database::open(&database_path).unwrap();
        let state = database.ensure_project(&project).unwrap();
        database
            .initialize_registry(&state.project_key, &LinksFile::default())
            .unwrap()
    };

    let status = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "crash_during_write_helper",
            "--nocapture",
            "--test-threads=1",
        ])
        .env("HERON_CRASH_DB", &database_path)
        .env("HERON_CRASH_PROJECT_KEY", &state.project_key)
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(77));

    let database = Database::open(&database_path).unwrap();
    let recovered = database.project_state(&state.project_key).unwrap().unwrap();
    assert_eq!(recovered.registry_revision, state.registry_revision);
    assert!(database
        .reading_state(&state.project_key)
        .unwrap()
        .positions
        .is_empty());
    let connection = Connection::open(&database_path).unwrap();
    let integrity: String = connection
        .query_row("PRAGMA integrity_check", [], |row| row.get(0))
        .unwrap();
    assert_eq!(integrity, "ok");
    let mut statement = connection.prepare("PRAGMA foreign_key_check").unwrap();
    let mut rows = statement.query([]).unwrap();
    let foreign_key_violations = rows.next().unwrap();
    assert!(foreign_key_violations.is_none());
    assert_eq!(
        fs::read(project.join("theory/links.yaml")).unwrap(),
        yaml_before
    );
    assert_eq!(
        fs::read(project.join("theory/source.md")).unwrap(),
        source_before
    );
}
