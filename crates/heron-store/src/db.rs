use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection, OptionalExtension};

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS runs (
    id TEXT PRIMARY KEY,
    plugin_id TEXT NOT NULL,
    plugin_version TEXT NOT NULL,
    revision TEXT NOT NULL,
    revision_kind TEXT NOT NULL,
    dirty INTEGER NOT NULL,
    parameters TEXT NOT NULL,
    input_hash TEXT NOT NULL,
    environment TEXT NOT NULL,
    status TEXT NOT NULL,
    validation_status TEXT NOT NULL,
    exit_code INTEGER,
    error TEXT,
    run_dir TEXT NOT NULL,
    project_root TEXT,
    experiment_id TEXT,
    failure_json TEXT,
    created_at INTEGER NOT NULL,
    started_at INTEGER,
    finished_at INTEGER
);
CREATE INDEX IF NOT EXISTS runs_by_plugin ON runs (plugin_id, created_at DESC);
CREATE INDEX IF NOT EXISTS runs_by_project ON runs (project_root, created_at DESC);
CREATE TABLE IF NOT EXISTS artifacts (
    run_id TEXT NOT NULL,
    name TEXT NOT NULL,
    path TEXT NOT NULL,
    size INTEGER NOT NULL,
    sha256 TEXT NOT NULL,
    PRIMARY KEY (run_id, name),
    FOREIGN KEY (run_id) REFERENCES runs (id)
);
"#;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewRun {
    pub id: String,
    pub plugin_id: String,
    pub plugin_version: String,
    pub revision: String,
    pub revision_kind: String,
    pub dirty: bool,
    pub parameters: String,
    pub input_hash: String,
    pub environment: String,
    pub run_dir: String,
    pub project_root: Option<String>,
    pub experiment_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunRecord {
    pub id: String,
    pub plugin_id: String,
    pub plugin_version: String,
    pub revision: String,
    pub revision_kind: String,
    pub dirty: bool,
    pub parameters: String,
    pub input_hash: String,
    pub environment: String,
    pub status: String,
    pub validation_status: String,
    pub exit_code: Option<i32>,
    pub error: Option<String>,
    pub failure_json: Option<String>,
    pub run_dir: String,
    pub project_root: Option<String>,
    pub experiment_id: Option<String>,
    pub created_at: i64,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtifactRecord {
    pub run_id: String,
    pub name: String,
    pub path: String,
    pub size: u64,
    pub sha256: String,
}

/// Bring an existing `runs` table up to the current schema.
///
/// The transaction starts before the first introspection, so two processes
/// opening the same data directory cannot both decide from the same stale
/// column list. A second opener waits at `BEGIN IMMEDIATE` until the first
/// opener commits, then reads the committed schema and either no-ops or
/// repairs it. Intra-transaction DDL and `PRAGMA table_info` are both valid
/// in SQLite, so the whole migration is atomic.
fn migrate(connection: &Connection) -> Result<(), String> {
    connection
        .execute_batch("BEGIN IMMEDIATE")
        .map_err(|error| error.to_string())?;
    if let Err(error) = migrate_locked(connection) {
        // A failed statement can already have rolled the transaction back;
        // a rollback failure must not replace the original error.
        let _ = connection.execute_batch("ROLLBACK");
        return Err(error);
    }
    if let Err(error) = connection.execute_batch("COMMIT") {
        let _ = connection.execute_batch("ROLLBACK");
        return Err(error.to_string());
    }
    Ok(())
}

fn migrate_locked(connection: &Connection) -> Result<(), String> {
    let columns = run_columns(connection)?;
    if columns.is_empty() {
        return Ok(());
    }
    let has = |name: &str| columns.iter().any(|column| column == name);
    let mut statements = Vec::new();
    if has("module_id") && !has("plugin_id") {
        statements.push("ALTER TABLE runs RENAME COLUMN module_id TO plugin_id;");
    }
    if has("module_version") && !has("plugin_version") {
        statements.push("ALTER TABLE runs RENAME COLUMN module_version TO plugin_version;");
    }
    statements.push("DROP INDEX IF EXISTS runs_by_module;");
    if !has("project_root") {
        statements.push("ALTER TABLE runs ADD COLUMN project_root TEXT;");
    }
    if !has("experiment_id") {
        statements.push("ALTER TABLE runs ADD COLUMN experiment_id TEXT;");
    }
    for statement in statements {
        connection
            .execute_batch(statement)
            .map_err(|error| error.to_string())?;
    }
    if !columns.iter().any(|name| name == "failure_json") {
        connection
            .execute_batch("ALTER TABLE runs ADD COLUMN failure_json TEXT;")
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn run_columns(connection: &Connection) -> Result<Vec<String>, String> {
    let mut statement = connection
        .prepare("PRAGMA table_info(runs)")
        .map_err(|error| error.to_string())?;
    let columns: Vec<String> = statement
        .query_map([], |row| row.get::<_, String>(1))
        .map_err(|error| error.to_string())?
        .collect::<Result<_, _>>()
        .map_err(|error| error.to_string())?;
    Ok(columns)
}

#[derive(Clone)]
pub struct Database {
    path: PathBuf,
}

impl Database {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, String> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        let database = Self { path };
        let connection = database.connect()?;
        migrate(&connection)?;
        connection
            .execute_batch(SCHEMA)
            .map_err(|error| error.to_string())?;
        Ok(database)
    }

    fn connect(&self) -> Result<Connection, String> {
        let connection = Connection::open(&self.path).map_err(|error| error.to_string())?;
        // Pin the wait at this connection instead of relying on rusqlite's own
        // default, so every operation tolerates a competing writer for 5 s.
        connection
            .busy_timeout(Duration::from_secs(5))
            .map_err(|error| error.to_string())?;
        connection
            .execute_batch("PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON;")
            .map_err(|error| error.to_string())?;
        Ok(connection)
    }

    pub fn insert_run(&self, run: &NewRun) -> Result<(), String> {
        self.connect()?
            .execute(
                "INSERT INTO runs (id, plugin_id, plugin_version, revision, revision_kind, dirty, parameters, input_hash, environment, status, validation_status, run_dir, project_root, experiment_id, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'queued', 'not_run', ?10, ?11, ?12, ?13)",
                params![
                    run.id,
                    run.plugin_id,
                    run.plugin_version,
                    run.revision,
                    run.revision_kind,
                    run.dirty as i64,
                    run.parameters,
                    run.input_hash,
                    run.environment,
                    run.run_dir,
                    run.project_root,
                    run.experiment_id,
                    now_ms()
                ],
            )
            .map_err(|error| error.to_string())?;
        Ok(())
    }

    pub fn mark_running(&self, id: &str) -> Result<(), String> {
        self.connect()?
            .execute(
                "UPDATE runs SET status = 'running', started_at = ?2 WHERE id = ?1",
                params![id, now_ms()],
            )
            .map_err(|error| error.to_string())?;
        Ok(())
    }

    pub fn finish(
        &self,
        id: &str,
        status: &str,
        exit_code: Option<i32>,
        error: Option<&str>,
    ) -> Result<(), String> {
        self.finish_with_failure(id, status, exit_code, error, None)
    }

    pub fn finish_with_failure(
        &self,
        id: &str,
        status: &str,
        exit_code: Option<i32>,
        error: Option<&str>,
        failure_json: Option<&str>,
    ) -> Result<(), String> {
        self.connect()?
            .execute(
                "UPDATE runs SET status = ?2, exit_code = ?3, error = ?4, failure_json = ?5, finished_at = ?6 WHERE id = ?1",
                params![id, status, exit_code, error, failure_json, now_ms()],
            )
            .map_err(|error| error.to_string())?;
        Ok(())
    }

    pub fn set_validation(&self, id: &str, validation_status: &str) -> Result<(), String> {
        self.connect()?
            .execute(
                "UPDATE runs SET validation_status = ?2 WHERE id = ?1",
                params![id, validation_status],
            )
            .map_err(|error| error.to_string())?;
        Ok(())
    }

    pub fn interrupt_active(&self) -> Result<usize, String> {
        self.connect()?
            .execute(
                "UPDATE runs SET status = 'interrupted', error = 'application restarted', finished_at = ?1 WHERE project_root IS NULL AND status IN ('running')",
                params![now_ms()],
            )
            .map_err(|error| error.to_string())
    }

    pub fn get_run(&self, id: &str) -> Result<Option<RunRecord>, String> {
        self.connect()?
            .query_row("SELECT * FROM runs WHERE id = ?1", params![id], map_run)
            .optional()
            .map_err(|error| error.to_string())
    }

    pub fn list_runs(&self, plugin_id: Option<&str>) -> Result<Vec<RunRecord>, String> {
        let connection = self.connect()?;
        // Two statements instead of one `(?1 IS NULL OR plugin_id = ?1)`: the
        // OR keeps the filtered listing on `runs_by_project`, reading every
        // plugin run in `created_at` order, while a separate equality lets
        // SQLite seek `runs_by_plugin` directly. Both statements still
        // return only plugin runs, newest first, capped at 100.
        let mut statement = match plugin_id {
            Some(_) => connection.prepare(
                "SELECT * FROM runs WHERE project_root IS NULL AND plugin_id = ?1 ORDER BY created_at DESC LIMIT 100",
            ),
            None => connection.prepare(
                "SELECT * FROM runs WHERE project_root IS NULL ORDER BY created_at DESC LIMIT 100",
            ),
        }
        .map_err(|error| error.to_string())?;
        let rows = match plugin_id {
            Some(plugin_id) => statement.query_map(params![plugin_id], map_run),
            None => statement.query_map([], map_run),
        }
        .map_err(|error| error.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|error| error.to_string())
    }

    pub fn list_project_runs(&self, project_root: &str) -> Result<Vec<RunRecord>, String> {
        let connection = self.connect()?;
        let mut statement = connection
            .prepare(
                "SELECT * FROM runs WHERE project_root = ?1 ORDER BY created_at DESC LIMIT 100",
            )
            .map_err(|error| error.to_string())?;
        let rows = statement
            .query_map(params![project_root], map_run)
            .map_err(|error| error.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| error.to_string());
        rows
    }

    pub fn active_project_runs(&self) -> Result<Vec<(String, String, String)>, String> {
        let connection = self.connect()?;
        let mut statement = connection.prepare("SELECT id, project_root, status FROM runs WHERE project_root IS NOT NULL AND status IN ('queued', 'running')")
            .map_err(|error| error.to_string())?;
        let rows = statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .map_err(|error| error.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|error| error.to_string())
    }

    /// Plugin runs that may still own an operating-system process.
    ///
    /// A queued plugin run never launched, so only `running` rows are
    /// returned. Startup recovery uses this to stop scopes left behind by a
    /// previous Heron process before it marks the rows interrupted.
    pub fn active_plugin_runs(&self) -> Result<Vec<String>, String> {
        let connection = self.connect()?;
        let mut statement = connection
            .prepare("SELECT id FROM runs WHERE project_root IS NULL AND status = 'running'")
            .map_err(|error| error.to_string())?;
        let rows = statement
            .query_map([], |row| row.get(0))
            .map_err(|error| error.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|error| error.to_string())
    }

    /// Plugin runs that are still waiting to launch.
    ///
    /// `list_runs` is the UI listing capped at the newest 100 rows; startup
    /// recovery must see every queued row, including ones older than that cap.
    pub fn queued_plugin_runs(&self) -> Result<Vec<RunRecord>, String> {
        let connection = self.connect()?;
        let mut statement = connection
            .prepare("SELECT * FROM runs WHERE project_root IS NULL AND status = 'queued' ORDER BY created_at ASC")
            .map_err(|error| error.to_string())?;
        let rows = statement
            .query_map([], map_run)
            .map_err(|error| error.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|error| error.to_string())
    }

    pub fn interrupt_project_run(&self, id: &str) -> Result<(), String> {
        self.connect()?
            .execute(
                "UPDATE runs SET status = 'interrupted', error = 'application restarted', finished_at = ?2 WHERE id = ?1 AND status IN ('queued', 'running')",
                params![id, now_ms()],
            )
            .map_err(|error| error.to_string())?;
        Ok(())
    }

    /// Mark a run that never launched as failed with the start error.
    ///
    /// The `status = 'queued'` guard is the contract: startup recovery resumes
    /// every queued plugin row, so a row whose start failed must be failed
    /// here, but another path (a worker or recovery) may already have advanced
    /// the row and that status must not be overwritten. An unknown id and a
    /// row in any other status are no-ops.
    pub fn fail_queued_run(&self, id: &str, message: &str) -> Result<(), String> {
        self.connect()?
            .execute(
                "UPDATE runs SET status = 'failed', error = ?2, finished_at = ?3 WHERE id = ?1 AND status = 'queued'",
                params![id, message, now_ms()],
            )
            .map_err(|error| error.to_string())?;
        Ok(())
    }

    pub fn add_artifact(&self, artifact: &ArtifactRecord) -> Result<(), String> {
        self.connect()?
            .execute(
                "INSERT OR REPLACE INTO artifacts (run_id, name, path, size, sha256) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![artifact.run_id, artifact.name, artifact.path, artifact.size as i64, artifact.sha256],
            )
            .map_err(|error| error.to_string())?;
        Ok(())
    }

    pub fn artifacts(&self, run_id: &str) -> Result<Vec<ArtifactRecord>, String> {
        let connection = self.connect()?;
        let mut statement = connection
            .prepare("SELECT run_id, name, path, size, sha256 FROM artifacts WHERE run_id = ?1 ORDER BY name")
            .map_err(|error| error.to_string())?;
        let rows = statement
            .query_map(params![run_id], |row| {
                Ok(ArtifactRecord {
                    run_id: row.get(0)?,
                    name: row.get(1)?,
                    path: row.get(2)?,
                    size: row.get::<_, i64>(3)? as u64,
                    sha256: row.get(4)?,
                })
            })
            .map_err(|error| error.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|error| error.to_string())
    }
}

fn map_run(row: &rusqlite::Row<'_>) -> rusqlite::Result<RunRecord> {
    Ok(RunRecord {
        id: row.get("id")?,
        plugin_id: row.get("plugin_id")?,
        plugin_version: row.get("plugin_version")?,
        revision: row.get("revision")?,
        revision_kind: row.get("revision_kind")?,
        dirty: row.get::<_, i64>("dirty")? != 0,
        parameters: row.get("parameters")?,
        input_hash: row.get("input_hash")?,
        environment: row.get("environment")?,
        status: row.get("status")?,
        validation_status: row.get("validation_status")?,
        exit_code: row.get("exit_code")?,
        error: row.get("error")?,
        failure_json: row.get("failure_json")?,
        run_dir: row.get("run_dir")?,
        project_root: row.get("project_root")?,
        experiment_id: row.get("experiment_id")?,
        created_at: row.get("created_at")?,
        started_at: row.get("started_at")?,
        finished_at: row.get("finished_at")?,
    })
}

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(id: &str) -> NewRun {
        NewRun {
            id: id.to_string(),
            plugin_id: "test.plugin".to_string(),
            plugin_version: "0.0.1".to_string(),
            revision: "abc".to_string(),
            revision_kind: "git".to_string(),
            dirty: true,
            parameters: "{}".to_string(),
            input_hash: "hash".to_string(),
            environment: "{}".to_string(),
            run_dir: format!("runs/{id}"),
            project_root: None,
            experiment_id: None,
        }
    }

    /// Create the schema the pre-plugin-rename build wrote, with a row in it.
    fn legacy_module_database(path: &Path, row_id: &str) -> Connection {
        let legacy = Connection::open(path).unwrap();
        legacy
            .execute_batch(
                "CREATE TABLE runs (
                    id TEXT PRIMARY KEY,
                    module_id TEXT NOT NULL,
                    module_version TEXT NOT NULL,
                    revision TEXT NOT NULL,
                    revision_kind TEXT NOT NULL,
                    dirty INTEGER NOT NULL,
                    parameters TEXT NOT NULL,
                    input_hash TEXT NOT NULL,
                    environment TEXT NOT NULL,
                    status TEXT NOT NULL,
                    validation_status TEXT NOT NULL,
                    exit_code INTEGER,
                    error TEXT,
                    run_dir TEXT NOT NULL,
                    created_at INTEGER NOT NULL,
                    started_at INTEGER,
                    finished_at INTEGER
                );
                CREATE INDEX runs_by_module ON runs (module_id, created_at DESC);",
            )
            .unwrap();
        legacy
            .execute(
                "INSERT INTO runs (id, module_id, module_version, revision, revision_kind, dirty, parameters, input_hash, environment, status, validation_status, run_dir, created_at)
                 VALUES (?1, 'legacy.plugin', '1.2.3', 'abc', 'git', 0, '{}', 'hash', '{}', 'succeeded', 'passed', ?2, 0)",
                params![row_id, format!("runs/{row_id}")],
            )
            .unwrap();
        legacy
    }

    #[test]
    fn migrates_legacy_plugin_columns() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("heron.db");
        drop(legacy_module_database(&path, "legacy-run"));
        let database = Database::open(&path).unwrap();
        let preserved = database.get_run("legacy-run").unwrap().unwrap();
        assert_eq!(preserved.plugin_id, "legacy.plugin");
        assert_eq!(preserved.plugin_version, "1.2.3");
        assert_eq!(preserved.status, "succeeded");
        database.insert_run(&run("run-1")).unwrap();
        let listed = database.list_runs(Some("test.plugin")).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].plugin_id, "test.plugin");
    }

    #[test]
    fn a_concurrent_opener_reads_the_committed_migration() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("heron.db");
        drop(legacy_module_database(&path, "legacy-run"));

        let (renamed_tx, renamed_rx) = std::sync::mpsc::channel();
        let (committed_tx, committed_rx) = std::sync::mpsc::channel();
        let first_opener = {
            let path = path.clone();
            std::thread::spawn(move || {
                let connection = Connection::open(&path).unwrap();
                // Put the file in WAL mode before taking the write lock, so
                // the second opener's own WAL pragma is a no-op instead of a
                // lock failure.
                connection.execute_batch("PRAGMA journal_mode=WAL").unwrap();
                connection.execute_batch("BEGIN IMMEDIATE").unwrap();
                connection
                    .execute_batch(
                        "ALTER TABLE runs RENAME COLUMN module_id TO plugin_id;
                         ALTER TABLE runs RENAME COLUMN module_version TO plugin_version;",
                    )
                    .unwrap();
                renamed_tx.send(()).unwrap();
                // Hold the write lock while the second opener starts, so it
                // decides from a schema that is about to be replaced.
                std::thread::sleep(Duration::from_millis(300));
                connection.execute_batch("COMMIT").unwrap();
                committed_tx.send(()).unwrap();
            })
        };

        renamed_rx.recv().unwrap();
        let opened = Database::open(&path);
        committed_rx.recv().unwrap();
        first_opener.join().unwrap();

        let database = opened.expect("a second opener must read the committed schema");
        database.insert_run(&run("after-race")).unwrap();
        let stored = database.get_run("after-race").unwrap().unwrap();
        assert_eq!(stored.plugin_id, "test.plugin");
        let connection = Connection::open(&path).unwrap();
        let columns: Vec<String> = connection
            .prepare("PRAGMA table_info(runs)")
            .unwrap()
            .query_map([], |row| row.get::<_, String>(1))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert!(columns.iter().any(|name| name == "plugin_id"));
        assert!(columns.iter().any(|name| name == "plugin_version"));
        assert!(!columns.iter().any(|name| name == "module_id"));
        assert!(!columns.iter().any(|name| name == "module_version"));
        assert_eq!(
            database.get_run("legacy-run").unwrap().unwrap().plugin_id,
            "legacy.plugin"
        );
    }

    #[test]
    fn repairs_a_partial_legacy_rename() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("heron.db");
        let partial = Connection::open(&path).unwrap();
        partial
            .execute_batch(
                "CREATE TABLE runs (
                    id TEXT PRIMARY KEY,
                    plugin_id TEXT NOT NULL,
                    module_version TEXT NOT NULL,
                    revision TEXT NOT NULL,
                    revision_kind TEXT NOT NULL,
                    dirty INTEGER NOT NULL,
                    parameters TEXT NOT NULL,
                    input_hash TEXT NOT NULL,
                    environment TEXT NOT NULL,
                    status TEXT NOT NULL,
                    validation_status TEXT NOT NULL,
                    exit_code INTEGER,
                    error TEXT,
                    run_dir TEXT NOT NULL,
                    created_at INTEGER NOT NULL,
                    started_at INTEGER,
                    finished_at INTEGER
                );
                CREATE INDEX runs_by_module ON runs (plugin_id, created_at DESC);",
            )
            .unwrap();
        partial
            .execute(
                "INSERT INTO runs (id, plugin_id, module_version, revision, revision_kind, dirty, parameters, input_hash, environment, status, validation_status, run_dir, created_at)
                 VALUES ('partial-run', 'partial.plugin', '2.3.4', 'abc', 'git', 0, '{}', 'hash', '{}', 'succeeded', 'passed', 'runs/partial-run', 0)",
                [],
            )
            .unwrap();
        drop(partial);
        let database = Database::open(&path).unwrap();
        let preserved = database.get_run("partial-run").unwrap().unwrap();
        assert_eq!(preserved.plugin_id, "partial.plugin");
        assert_eq!(preserved.plugin_version, "2.3.4");
        database.insert_run(&run("run-1")).unwrap();
        let listed = database.list_runs(Some("test.plugin")).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].plugin_id, "test.plugin");
        assert_eq!(listed[0].plugin_version, "0.0.1");

        let connection = Connection::open(&path).unwrap();
        let columns: Vec<String> = connection
            .prepare("PRAGMA table_info(runs)")
            .unwrap()
            .query_map([], |row| row.get::<_, String>(1))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert!(columns.iter().any(|name| name == "plugin_id"));
        assert!(columns.iter().any(|name| name == "plugin_version"));
        assert!(!columns.iter().any(|name| name == "module_id"));
        assert!(!columns.iter().any(|name| name == "module_version"));
        let legacy_index: Option<String> = connection
            .query_row(
                "SELECT name FROM sqlite_master WHERE type = 'index' AND name = 'runs_by_module'",
                [],
                |row| row.get(0),
            )
            .optional()
            .unwrap();
        assert!(legacy_index.is_none());
    }

    #[test]
    fn failure_json_round_trips_and_old_rows_are_nullable() {
        let temp = tempfile::tempdir().unwrap();
        let database = Database::open(temp.path().join("heron.db")).unwrap();
        database.insert_run(&run("old-run")).unwrap();
        let old = database.get_run("old-run").unwrap().unwrap();
        assert_eq!(old.failure_json, None);
        database.insert_run(&run("failure-run")).unwrap();
        database
            .finish_with_failure(
                "failure-run",
                "failed",
                Some(1),
                Some("ModuleNotFoundError"),
                Some("{\"code\":\"dependency_missing\"}"),
            )
            .unwrap();
        let failed = database.get_run("failure-run").unwrap().unwrap();
        assert_eq!(
            failed.failure_json.as_deref(),
            Some("{\"code\":\"dependency_missing\"}")
        );
    }

    #[test]
    fn migrates_project_run_columns_and_scopes_history() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("heron.db");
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
                );",
            )
            .unwrap();
        drop(legacy);
        let database = Database::open(&path).unwrap();
        let mut project_run = run("project-1");
        project_run.project_root = Some("/work/a".to_string());
        project_run.experiment_id = Some("demo".to_string());
        let mut other_run = run("project-2");
        other_run.project_root = Some("/work/b".to_string());
        database.insert_run(&project_run).unwrap();
        database.insert_run(&other_run).unwrap();
        assert_eq!(database.list_project_runs("/work/a").unwrap().len(), 1);
        database.interrupt_project_run("project-1").unwrap();
        let stored = database.get_run("project-1").unwrap().unwrap();
        assert_eq!(stored.status, "interrupted");
        assert_eq!(stored.experiment_id.as_deref(), Some("demo"));
    }

    #[test]
    fn stores_and_updates_runs() {
        let temp = tempfile::tempdir().unwrap();
        let database = Database::open(temp.path().join("heron.db")).unwrap();
        database.insert_run(&run("run-1")).unwrap();
        database.insert_run(&run("run-2")).unwrap();
        assert_eq!(database.get_run("run-1").unwrap().unwrap().status, "queued");
        database.mark_running("run-1").unwrap();
        database
            .finish("run-1", "succeeded", Some(0), None)
            .unwrap();
        database.set_validation("run-1", "passed").unwrap();
        let stored = database.get_run("run-1").unwrap().unwrap();
        assert_eq!(stored.status, "succeeded");
        assert_eq!(stored.validation_status, "passed");
        assert!(stored.started_at.is_some());
        assert!(stored.finished_at.is_some());
        let listed = database.list_runs(Some("test.plugin")).unwrap();
        assert_eq!(listed.len(), 2);
        assert_eq!(database.interrupt_active().unwrap(), 0);
    }

    #[test]
    fn interrupt_active_marks_only_active_plugin_rows() {
        let temp = tempfile::tempdir().unwrap();
        let database = Database::open(temp.path().join("heron.db")).unwrap();
        database.insert_run(&run("running-plugin")).unwrap();
        database.mark_running("running-plugin").unwrap();
        database.insert_run(&run("queued-plugin")).unwrap();
        database.insert_run(&run("succeeded-plugin")).unwrap();
        database
            .finish("succeeded-plugin", "succeeded", Some(0), None)
            .unwrap();
        let mut project_run = run("running-project");
        project_run.project_root = Some("/work/a".to_string());
        database.insert_run(&project_run).unwrap();
        database.mark_running("running-project").unwrap();

        assert_eq!(database.interrupt_active().unwrap(), 1);

        let interrupted = database.get_run("running-plugin").unwrap().unwrap();
        assert_eq!(interrupted.status, "interrupted");
        assert_eq!(interrupted.error.as_deref(), Some("application restarted"));
        assert!(interrupted.finished_at.is_some());

        let queued = database.get_run("queued-plugin").unwrap().unwrap();
        assert_eq!(queued.status, "queued");
        assert_eq!(queued.error, None);
        assert_eq!(queued.finished_at, None);

        let succeeded = database.get_run("succeeded-plugin").unwrap().unwrap();
        assert_eq!(succeeded.status, "succeeded");
        assert_eq!(succeeded.error, None);

        let project = database.get_run("running-project").unwrap().unwrap();
        assert_eq!(project.status, "running");
        assert_eq!(project.error, None);
        assert_eq!(project.finished_at, None);
    }

    #[test]
    fn lists_plugin_runs_newest_first_without_project_rows() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("heron.db");
        let database = Database::open(&path).unwrap();
        let connection = Connection::open(&path).unwrap();
        let insert = |id: &str, plugin_id: &str, project_root: Option<&str>, created_at: i64| {
            connection
                .execute(
                    "INSERT INTO runs (id, plugin_id, plugin_version, revision, revision_kind, dirty, parameters, input_hash, environment, status, validation_status, run_dir, project_root, created_at)
                     VALUES (?1, ?2, '0.0.1', 'abc', 'git', 0, '{}', 'hash', '{}', 'queued', 'not_run', ?3, ?4, ?5)",
                    params![id, plugin_id, format!("runs/{id}"), project_root, created_at],
                )
                .unwrap();
        };
        for index in 0..105 {
            insert(&format!("plugin-{index:03}"), "test.plugin", None, index);
        }
        insert("other-plugin", "other.plugin", None, 200);
        insert("project-run", "test.plugin", Some("/work/a"), 300);

        let unfiltered = database.list_runs(None).unwrap();
        assert_eq!(unfiltered.len(), 100);
        assert_eq!(unfiltered[0].id, "other-plugin");
        assert_eq!(unfiltered[1].id, "plugin-104");
        assert_eq!(unfiltered[99].id, "plugin-006");
        assert!(unfiltered.iter().all(|run| run.project_root.is_none()));
        assert!(unfiltered
            .windows(2)
            .all(|pair| pair[0].created_at >= pair[1].created_at));

        let filtered = database.list_runs(Some("test.plugin")).unwrap();
        assert_eq!(filtered.len(), 100);
        assert_eq!(filtered[0].id, "plugin-104");
        assert_eq!(filtered[99].id, "plugin-005");
        assert!(filtered
            .iter()
            .all(|run| run.plugin_id == "test.plugin" && run.project_root.is_none()));

        let other = database.list_runs(Some("other.plugin")).unwrap();
        assert_eq!(
            other.iter().map(|run| run.id.as_str()).collect::<Vec<_>>(),
            vec!["other-plugin"]
        );
    }

    #[test]
    fn queued_plugin_runs_sees_rows_older_than_the_listing_cap() {
        let temp = tempfile::tempdir().unwrap();
        let database = Database::open(temp.path().join("heron.db")).unwrap();
        database.insert_run(&run("old-queued")).unwrap();
        database
            .connect()
            .unwrap()
            .execute("UPDATE runs SET created_at = 1 WHERE id = 'old-queued'", [])
            .unwrap();
        for index in 0..120 {
            let id = format!("settled-{index}");
            database.insert_run(&run(&id)).unwrap();
            database.finish(&id, "succeeded", Some(0), None).unwrap();
        }
        let mut project_queued = run("project-queued");
        project_queued.project_root = Some("/work/a".to_string());
        database.insert_run(&project_queued).unwrap();

        let queued: Vec<String> = database
            .queued_plugin_runs()
            .unwrap()
            .into_iter()
            .map(|run| run.id)
            .collect();
        assert_eq!(queued, vec!["old-queued"]);
        assert!(database
            .list_runs(None)
            .unwrap()
            .iter()
            .all(|run| run.id != "old-queued"));
    }

    #[test]
    fn fail_queued_run_only_fails_a_row_still_queued() {
        let temp = tempfile::tempdir().unwrap();
        let database = Database::open(temp.path().join("heron.db")).unwrap();
        database.insert_run(&run("never-launched")).unwrap();
        database
            .fail_queued_run("never-launched", "cannot write provenance.json")
            .unwrap();
        let stored = database.get_run("never-launched").unwrap().unwrap();
        assert_eq!(stored.status, "failed");
        assert_eq!(
            stored.error.as_deref(),
            Some("cannot write provenance.json")
        );
        assert!(stored.finished_at.is_some());

        database.insert_run(&run("already-running")).unwrap();
        database.mark_running("already-running").unwrap();
        database
            .fail_queued_run("already-running", "must not apply")
            .unwrap();
        let stored = database.get_run("already-running").unwrap().unwrap();
        assert_eq!(stored.status, "running");
        assert_eq!(stored.error, None);
        assert_eq!(stored.finished_at, None);

        database.fail_queued_run("unknown", "ignored").unwrap();
        assert!(database.get_run("unknown").unwrap().is_none());
    }

    #[test]
    fn a_write_waits_for_a_competing_writer() {
        use std::time::{Duration, Instant};

        let temp = tempfile::tempdir().unwrap();
        let database = Database::open(temp.path().join("heron.db")).unwrap();
        let holder = database.connect().unwrap();
        holder.execute_batch("BEGIN IMMEDIATE").unwrap();
        holder
            .execute(
                "INSERT INTO runs (id, plugin_id, plugin_version, revision, revision_kind, dirty, parameters, input_hash, environment, status, validation_status, run_dir, created_at)
                 VALUES ('holder', 'test.plugin', '0.0.1', 'abc', 'git', 0, '{}', 'hash', '{}', 'queued', 'not_run', 'runs/holder', 0)",
                [],
            )
            .unwrap();

        let hold = Duration::from_millis(250);
        let (entered_tx, entered_rx) = std::sync::mpsc::channel();
        let (result_tx, result_rx) = std::sync::mpsc::channel();
        let writer = {
            let database = database.clone();
            std::thread::spawn(move || {
                entered_tx.send(()).unwrap();
                let started = Instant::now();
                let result = database.insert_run(&run("waited"));
                result_tx.send((result, started.elapsed())).unwrap();
            })
        };
        entered_rx.recv().unwrap();
        std::thread::sleep(hold);
        holder.execute_batch("COMMIT").unwrap();
        let (result, elapsed) = result_rx.recv().unwrap();
        writer.join().unwrap();

        assert!(result.is_ok(), "second writer failed: {result:?}");
        assert!(
            elapsed >= hold - Duration::from_millis(50),
            "second writer did not wait for the lock: {elapsed:?}"
        );
        assert_eq!(
            database.get_run("waited").unwrap().unwrap().status,
            "queued"
        );
    }

    #[test]
    fn stores_artifacts() {
        let temp = tempfile::tempdir().unwrap();
        let database = Database::open(temp.path().join("heron.db")).unwrap();
        database.insert_run(&run("run-1")).unwrap();
        database
            .add_artifact(&ArtifactRecord {
                run_id: "run-1".to_string(),
                name: "preview".to_string(),
                path: "artifacts/preview.png".to_string(),
                size: 3,
                sha256: "digest".to_string(),
            })
            .unwrap();
        let artifacts = database.artifacts("run-1").unwrap();
        assert_eq!(artifacts.len(), 1);
        assert_eq!(artifacts[0].name, "preview");
    }
}
