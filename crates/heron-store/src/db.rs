use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OpenFlags};

// Workspace migration counts both legacy tables before deciding whether to back up.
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
    writer: std::sync::Arc<std::sync::Mutex<Option<Connection>>>,
    read_only: bool,
}

impl Database {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, String> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        let connection = Self::open_connection(&path, false)?;
        connection
            .execute_batch("PRAGMA journal_mode=WAL;")
            .map_err(|error| error.to_string())?;
        migrate(&connection)?;
        connection
            .execute_batch(SCHEMA)
            .map_err(|error| error.to_string())?;
        crate::workspace::migrate_workspace(&connection, &path)?;
        Ok(Self {
            path,
            writer: std::sync::Arc::new(std::sync::Mutex::new(Some(connection))),
            read_only: false,
        })
    }

    pub fn open_read_only(path: impl AsRef<Path>) -> Result<Self, String> {
        let path = path.as_ref().to_path_buf();
        drop(Self::open_connection(&path, true)?);
        Ok(Self {
            path,
            writer: std::sync::Arc::new(std::sync::Mutex::new(None)),
            read_only: true,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub(crate) fn writer_connection(
        &self,
    ) -> Result<std::sync::MutexGuard<'_, Option<Connection>>, String> {
        let guard = self
            .writer
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if guard.is_none() {
            return Err("database connection is read-only".to_string());
        }
        Ok(guard)
    }

    pub(crate) fn connect(&self) -> Result<Connection, String> {
        Self::open_connection(&self.path, self.read_only)
    }

    fn open_connection(path: &Path, read_only: bool) -> Result<Connection, String> {
        let connection = if read_only {
            Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
                .map_err(|error| error.to_string())?
        } else {
            Connection::open(path).map_err(|error| error.to_string())?
        };
        // Pin the wait at this connection instead of relying on rusqlite's own
        // default, so every operation tolerates a competing writer for 5 s.
        connection
            .busy_timeout(Duration::from_secs(5))
            .map_err(|error| error.to_string())?;
        if read_only {
            connection
                .execute_batch("PRAGMA foreign_keys=ON; PRAGMA query_only=ON;")
                .map_err(|error| error.to_string())?;
        } else {
            connection
                .execute_batch("PRAGMA foreign_keys=ON; PRAGMA synchronous=NORMAL;")
                .map_err(|error| error.to_string())?;
        }
        Ok(connection)
    }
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
    use rusqlite::{params, OptionalExtension};

    fn assert_legacy_run(database: &Database, id: &str, plugin: &str, version: &str) {
        let preserved: bool = database
            .connect()
            .unwrap()
            .query_row(
                "SELECT plugin_id = ?2 AND plugin_version = ?3 AND status = 'succeeded'
                     AND project_root IS NULL AND experiment_id IS NULL AND failure_json IS NULL
                 FROM runs WHERE id = ?1",
                params![id, plugin, version],
                |row| row.get(0),
            )
            .unwrap();
        assert!(preserved);
    }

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
        assert_legacy_run(&database, "legacy-run", "legacy.plugin", "1.2.3");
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
        assert_legacy_run(&database, "legacy-run", "legacy.plugin", "1.2.3");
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
        assert_legacy_run(&database, "partial-run", "partial.plugin", "2.3.4");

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
    fn a_write_waits_for_a_competing_writer() {
        use std::time::{Duration, Instant};

        let temp = tempfile::tempdir().unwrap();
        let database = Database::open(temp.path().join("heron.db")).unwrap();
        let holder = database.connect().unwrap();
        holder.execute_batch("BEGIN IMMEDIATE").unwrap();

        let hold = Duration::from_millis(250);
        let (entered_tx, entered_rx) = std::sync::mpsc::channel();
        let (result_tx, result_rx) = std::sync::mpsc::channel();
        let writer = {
            let database = database.clone();
            let project = temp.path().to_path_buf();
            std::thread::spawn(move || {
                entered_tx.send(()).unwrap();
                let started = Instant::now();
                let result = database.ensure_project(&project);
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
            database.project_state_by_root(temp.path()).unwrap(),
            Some(result.unwrap())
        );
    }

    #[test]
    fn read_only_open_does_not_create_a_missing_database() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("missing/data/heron.db");
        assert!(Database::open_read_only(&path).is_err());
        assert!(!path.exists());
        assert!(!path.parent().unwrap().exists());
    }

    #[test]
    fn read_only_connections_preserve_the_database_and_reject_writes() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("data/heron.db");
        let project = temp.path().join("project");
        std::fs::create_dir_all(&project).unwrap();
        let state = {
            let database = Database::open(&path).unwrap();
            let state = database.ensure_project(&project).unwrap();
            database
                .initialize_registry(
                    &state.project_key,
                    &heron_domain::links::LinksFile::default(),
                )
                .unwrap()
        };
        let before = crate::sha256_hex(&std::fs::read(&path).unwrap());
        let database = Database::open_read_only(&path).unwrap();
        let loaded = database.load_registry(&state.project_key).unwrap();
        assert_eq!(loaded.state.registry_revision, 1);
        assert!(database.ensure_project(temp.path()).is_err());
        let after = crate::sha256_hex(&std::fs::read(&path).unwrap());
        assert_eq!(after, before);
        assert_eq!(database.project_state_by_root(temp.path()).unwrap(), None);
    }
}
