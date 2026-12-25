use std::collections::HashSet;
use std::fmt;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection, OpenFlags, OptionalExtension};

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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunFinish {
    pub status: String,
    pub exit_code: Option<i32>,
    pub error: Option<String>,
    pub failure_json: Option<String>,
    pub validation_status: String,
    pub artifacts: Vec<ArtifactRecord>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunLifecycleError {
    Database(String),
    InvalidInput(String),
    NotFound {
        run_id: String,
    },
    ProjectMismatch {
        run_id: String,
        expected: String,
        actual: Option<String>,
    },
    DuplicateRunId {
        run_id: String,
    },
    RunAlreadyActive {
        project_root: String,
        active_run_id: String,
        active_status: String,
    },
    InvalidTransition {
        run_id: String,
        from: String,
        to: String,
    },
    InvalidTargetStatus {
        status: String,
    },
    InvalidValidationStatus {
        status: String,
    },
    InvalidArtifact {
        message: String,
    },
}

impl fmt::Display for RunLifecycleError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Database(message) => write!(formatter, "database error: {message}"),
            Self::InvalidInput(message) => write!(formatter, "invalid run input: {message}"),
            Self::NotFound { run_id } => write!(formatter, "run `{run_id}` not found"),
            Self::ProjectMismatch {
                run_id,
                expected,
                actual,
            } => write!(
                formatter,
                "run `{run_id}` belongs to project {actual:?}, expected `{expected}`"
            ),
            Self::DuplicateRunId { run_id } => {
                write!(formatter, "run `{run_id}` already exists")
            }
            Self::RunAlreadyActive {
                project_root,
                active_run_id,
                active_status,
            } => write!(
                formatter,
                "project `{project_root}` already has active run `{active_run_id}` ({active_status})"
            ),
            Self::InvalidTransition { run_id, from, to } => {
                write!(
                    formatter,
                    "run `{run_id}` cannot transition from `{from}` to `{to}`"
                )
            }
            Self::InvalidTargetStatus { status } => {
                write!(formatter, "terminal run status `{status}` is not supported")
            }
            Self::InvalidValidationStatus { status } => {
                write!(
                    formatter,
                    "validation status `{status}` is not supported"
                )
            }
            Self::InvalidArtifact { message } => write!(formatter, "invalid artifact: {message}"),
        }
    }
}

impl std::error::Error for RunLifecycleError {}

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

    /// Reserve a project run row in `queued` state.
    ///
    /// The immediate transaction serializes concurrent claims across
    /// connections and processes. A project can own at most one active
    /// (`queued` or `running`) row, so a second launch is rejected before it
    /// can write any provenance or start a process.
    pub fn claim_project_run(&self, run: &NewRun) -> Result<RunRecord, RunLifecycleError> {
        if run.id.trim().is_empty() {
            return Err(RunLifecycleError::InvalidInput(
                "run id must not be empty".into(),
            ));
        }
        let project_root = run
            .project_root
            .as_deref()
            .filter(|root| !root.trim().is_empty())
            .ok_or_else(|| {
                RunLifecycleError::InvalidInput(
                    "claim_project_run requires a non-empty project_root".into(),
                )
            })?;
        let guard = self
            .writer_connection()
            .map_err(RunLifecycleError::Database)?;
        let connection = guard.as_ref().ok_or_else(|| {
            RunLifecycleError::Database("database connection is read-only".into())
        })?;
        connection
            .execute_batch("BEGIN IMMEDIATE")
            .map_err(db_error)?;
        let result = (|| -> Result<RunRecord, RunLifecycleError> {
            let duplicate = connection
                .query_row(
                    "SELECT id FROM runs WHERE id = ?1",
                    params![run.id],
                    |row| row.get::<_, String>(0),
                )
                .optional()
                .map_err(db_error)?;
            if duplicate.is_some() {
                return Err(RunLifecycleError::DuplicateRunId {
                    run_id: run.id.clone(),
                });
            }
            if let Some((active_run_id, active_status)) = connection
                .query_row(
                    "SELECT id, status FROM runs
                     WHERE project_root = ?1 AND status IN ('queued', 'running')
                     ORDER BY created_at DESC, id DESC LIMIT 1",
                    params![project_root],
                    |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
                )
                .optional()
                .map_err(db_error)?
            {
                return Err(RunLifecycleError::RunAlreadyActive {
                    project_root: project_root.to_string(),
                    active_run_id,
                    active_status,
                });
            }
            connection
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
                .map_err(db_error)?;
            load_run(connection, &run.id)?.ok_or_else(|| RunLifecycleError::NotFound {
                run_id: run.id.clone(),
            })
        })();
        finish_write_transaction(connection, result)
    }

    /// Move a claimed project run from `queued` to `running`.
    ///
    /// Only the owning project can start the row, and a legacy database that
    /// already contains another active row for this project is rejected
    /// instead of silently creating two active runs.
    pub fn mark_project_running(
        &self,
        id: &str,
        project_root: &str,
    ) -> Result<RunRecord, RunLifecycleError> {
        validate_project_root(project_root)?;
        let guard = self
            .writer_connection()
            .map_err(RunLifecycleError::Database)?;
        let connection = guard.as_ref().ok_or_else(|| {
            RunLifecycleError::Database("database connection is read-only".into())
        })?;
        connection
            .execute_batch("BEGIN IMMEDIATE")
            .map_err(db_error)?;
        let result = (|| -> Result<RunRecord, RunLifecycleError> {
            let run = load_run(connection, id)?.ok_or_else(|| RunLifecycleError::NotFound {
                run_id: id.to_string(),
            })?;
            ensure_project_owner(&run, project_root)?;
            if run.status != "queued" {
                return Err(RunLifecycleError::InvalidTransition {
                    run_id: id.to_string(),
                    from: run.status,
                    to: "running".into(),
                });
            }
            if let Some((active_run_id, active_status)) = connection
                .query_row(
                    "SELECT id, status FROM runs
                     WHERE project_root = ?1 AND status IN ('queued', 'running') AND id <> ?2
                     ORDER BY created_at DESC, id DESC LIMIT 1",
                    params![project_root, id],
                    |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
                )
                .optional()
                .map_err(db_error)?
            {
                return Err(RunLifecycleError::RunAlreadyActive {
                    project_root: project_root.to_string(),
                    active_run_id,
                    active_status,
                });
            }
            let changed = connection
                .execute(
                    "UPDATE runs SET status = 'running', started_at = ?2
                     WHERE id = ?1 AND project_root = ?3 AND status = 'queued'",
                    params![id, now_ms(), project_root],
                )
                .map_err(db_error)?;
            if changed != 1 {
                return Err(RunLifecycleError::Database(format!(
                    "run `{id}` changed while it was being started"
                )));
            }
            load_run(connection, id)?.ok_or_else(|| RunLifecycleError::NotFound {
                run_id: id.to_string(),
            })
        })();
        finish_write_transaction(connection, result)
    }

    /// Read a project run only when it belongs to `project_root`.
    pub fn get_project_run(
        &self,
        id: &str,
        project_root: &str,
    ) -> Result<Option<RunRecord>, RunLifecycleError> {
        validate_project_root(project_root)?;
        let connection = self.connect().map_err(RunLifecycleError::Database)?;
        let Some(run) = load_run(&connection, id)? else {
            return Ok(None);
        };
        ensure_project_owner(&run, project_root)?;
        Ok(Some(run))
    }

    /// Return the newest active run owned by this project, if one exists.
    pub fn active_project_run(
        &self,
        project_root: &str,
    ) -> Result<Option<RunRecord>, RunLifecycleError> {
        validate_project_root(project_root)?;
        let connection = self.connect().map_err(RunLifecycleError::Database)?;
        connection
            .query_row(
                "SELECT * FROM runs
                 WHERE project_root = ?1 AND status IN ('queued', 'running')
                 ORDER BY created_at DESC, id DESC LIMIT 1",
                params![project_root],
                map_run,
            )
            .optional()
            .map_err(db_error)
    }

    /// Commit a terminal project-run state and all its artifacts in one
    /// transaction.
    ///
    /// The row must still be `queued` or `running`; repeating a finish or
    /// moving a settled row is rejected without touching it. Any trigger,
    /// constraint or I/O error rolls back the status, validation and every
    /// artifact insert together.
    pub fn finish_project_run(
        &self,
        id: &str,
        project_root: &str,
        finish: &RunFinish,
    ) -> Result<RunRecord, RunLifecycleError> {
        validate_project_root(project_root)?;
        validate_run_finish(id, finish)?;
        let guard = self
            .writer_connection()
            .map_err(RunLifecycleError::Database)?;
        let connection = guard.as_ref().ok_or_else(|| {
            RunLifecycleError::Database("database connection is read-only".into())
        })?;
        connection
            .execute_batch("BEGIN IMMEDIATE")
            .map_err(db_error)?;
        let result = (|| -> Result<RunRecord, RunLifecycleError> {
            let run = load_run(connection, id)?.ok_or_else(|| RunLifecycleError::NotFound {
                run_id: id.to_string(),
            })?;
            ensure_project_owner(&run, project_root)?;
            if !matches!(run.status.as_str(), "queued" | "running") {
                return Err(RunLifecycleError::InvalidTransition {
                    run_id: id.to_string(),
                    from: run.status,
                    to: finish.status.clone(),
                });
            }
            let changed = connection
                .execute(
                    "UPDATE runs
                     SET status = ?2, exit_code = ?3, error = ?4, failure_json = ?5,
                         validation_status = ?6, finished_at = ?7
                     WHERE id = ?1 AND project_root = ?8 AND status IN ('queued', 'running')",
                    params![
                        id,
                        finish.status,
                        finish.exit_code,
                        finish.error,
                        finish.failure_json,
                        finish.validation_status,
                        now_ms(),
                        project_root
                    ],
                )
                .map_err(db_error)?;
            if changed != 1 {
                return Err(RunLifecycleError::Database(format!(
                    "run `{id}` changed while it was being finished"
                )));
            }
            for artifact in &finish.artifacts {
                let size = i64::try_from(artifact.size).map_err(|_| {
                    RunLifecycleError::InvalidArtifact {
                        message: format!("artifact `{}` size is too large", artifact.name),
                    }
                })?;
                connection
                    .execute(
                        "INSERT INTO artifacts (run_id, name, path, size, sha256)
                         VALUES (?1, ?2, ?3, ?4, ?5)",
                        params![
                            artifact.run_id,
                            artifact.name,
                            artifact.path,
                            size,
                            artifact.sha256
                        ],
                    )
                    .map_err(db_error)?;
            }
            load_run(connection, id)?.ok_or_else(|| RunLifecycleError::NotFound {
                run_id: id.to_string(),
            })
        })();
        finish_write_transaction(connection, result)
    }

    /// Read artifacts only after checking that the run belongs to the project.
    pub fn project_run_artifacts(
        &self,
        id: &str,
        project_root: &str,
    ) -> Result<Vec<ArtifactRecord>, RunLifecycleError> {
        validate_project_root(project_root)?;
        let connection = self.connect().map_err(RunLifecycleError::Database)?;
        let run = load_run(&connection, id)?.ok_or_else(|| RunLifecycleError::NotFound {
            run_id: id.to_string(),
        })?;
        ensure_project_owner(&run, project_root)?;
        read_artifacts(&connection, id).map_err(db_error)
    }

    /// Interrupt every active run owned by one project and return their ids.
    ///
    /// This is the startup-recovery primitive: rows from another project and
    /// already-settled rows are untouched.
    pub fn interrupt_project_runs(
        &self,
        project_root: &str,
        reason: &str,
    ) -> Result<Vec<String>, RunLifecycleError> {
        validate_project_root(project_root)?;
        let message = if reason.trim().is_empty() {
            "application restarted"
        } else {
            reason
        };
        let guard = self
            .writer_connection()
            .map_err(RunLifecycleError::Database)?;
        let connection = guard.as_ref().ok_or_else(|| {
            RunLifecycleError::Database("database connection is read-only".into())
        })?;
        connection
            .execute_batch("BEGIN IMMEDIATE")
            .map_err(db_error)?;
        let result = (|| -> Result<Vec<String>, RunLifecycleError> {
            let ids = {
                let mut statement = connection
                    .prepare(
                        "SELECT id FROM runs
                         WHERE project_root = ?1 AND status IN ('queued', 'running')
                         ORDER BY created_at ASC, id ASC",
                    )
                    .map_err(db_error)?;
                let rows = statement
                    .query_map(params![project_root], |row| row.get::<_, String>(0))
                    .map_err(db_error)?;
                rows.collect::<Result<Vec<_>, _>>().map_err(db_error)?
            };
            if ids.is_empty() {
                return Ok(ids);
            }
            let changed = connection
                .execute(
                    "UPDATE runs SET status = 'interrupted', error = ?2, finished_at = ?3
                     WHERE project_root = ?1 AND status IN ('queued', 'running')",
                    params![project_root, message, now_ms()],
                )
                .map_err(db_error)?;
            if changed != ids.len() {
                return Err(RunLifecycleError::Database(format!(
                    "interrupted {changed} runs but selected {}",
                    ids.len()
                )));
            }
            Ok(ids)
        })();
        finish_write_transaction(connection, result)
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

fn load_run(connection: &Connection, id: &str) -> Result<Option<RunRecord>, RunLifecycleError> {
    connection
        .query_row("SELECT * FROM runs WHERE id = ?1", params![id], map_run)
        .optional()
        .map_err(db_error)
}

fn ensure_project_owner(run: &RunRecord, project_root: &str) -> Result<(), RunLifecycleError> {
    match run.project_root.as_deref() {
        Some(actual) if actual == project_root => Ok(()),
        actual => Err(RunLifecycleError::ProjectMismatch {
            run_id: run.id.clone(),
            expected: project_root.to_string(),
            actual: actual.map(str::to_string),
        }),
    }
}

fn validate_project_root(project_root: &str) -> Result<(), RunLifecycleError> {
    if project_root.trim().is_empty() {
        Err(RunLifecycleError::InvalidInput(
            "project_root must not be empty".into(),
        ))
    } else {
        Ok(())
    }
}

fn validate_run_finish(run_id: &str, finish: &RunFinish) -> Result<(), RunLifecycleError> {
    if !matches!(
        finish.status.as_str(),
        "succeeded" | "failed" | "canceled" | "interrupted"
    ) {
        return Err(RunLifecycleError::InvalidTargetStatus {
            status: finish.status.clone(),
        });
    }
    if !matches!(
        finish.validation_status.as_str(),
        "not_run" | "passed" | "failed"
    ) {
        return Err(RunLifecycleError::InvalidValidationStatus {
            status: finish.validation_status.clone(),
        });
    }
    let mut names = HashSet::new();
    for artifact in &finish.artifacts {
        if artifact.run_id != run_id {
            return Err(RunLifecycleError::InvalidArtifact {
                message: format!(
                    "artifact `{}` belongs to run `{}`, expected `{run_id}`",
                    artifact.name, artifact.run_id
                ),
            });
        }
        if artifact.name.trim().is_empty() {
            return Err(RunLifecycleError::InvalidArtifact {
                message: "artifact name must not be empty".into(),
            });
        }
        if !names.insert(artifact.name.as_str()) {
            return Err(RunLifecycleError::InvalidArtifact {
                message: format!("duplicate artifact name `{}`", artifact.name),
            });
        }
        if artifact.path.trim().is_empty() || !heron_domain::is_safe_relative(&artifact.path) {
            return Err(RunLifecycleError::InvalidArtifact {
                message: format!(
                    "artifact `{}` path must be a safe relative path",
                    artifact.name
                ),
            });
        }
        if artifact.sha256.trim().is_empty() {
            return Err(RunLifecycleError::InvalidArtifact {
                message: format!("artifact `{}` sha256 must not be empty", artifact.name),
            });
        }
        i64::try_from(artifact.size).map_err(|_| RunLifecycleError::InvalidArtifact {
            message: format!("artifact `{}` size is too large", artifact.name),
        })?;
    }
    Ok(())
}

fn read_artifacts(
    connection: &Connection,
    run_id: &str,
) -> Result<Vec<ArtifactRecord>, rusqlite::Error> {
    let mut statement = connection.prepare(
        "SELECT run_id, name, path, size, sha256 FROM artifacts WHERE run_id = ?1 ORDER BY name",
    )?;
    let rows = statement.query_map(params![run_id], |row| {
        Ok(ArtifactRecord {
            run_id: row.get(0)?,
            name: row.get(1)?,
            path: row.get(2)?,
            size: row.get::<_, i64>(3)? as u64,
            sha256: row.get(4)?,
        })
    })?;
    rows.collect()
}

fn db_error(error: rusqlite::Error) -> RunLifecycleError {
    RunLifecycleError::Database(error.to_string())
}

fn finish_write_transaction<T>(
    connection: &Connection,
    result: Result<T, RunLifecycleError>,
) -> Result<T, RunLifecycleError> {
    match result {
        Ok(value) => match connection.execute_batch("COMMIT") {
            Ok(()) => Ok(value),
            Err(error) => {
                let _ = connection.execute_batch("ROLLBACK");
                Err(db_error(error))
            }
        },
        Err(error) => {
            let _ = connection.execute_batch("ROLLBACK");
            Err(error)
        }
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

    fn project_run(id: &str, project_root: &str) -> NewRun {
        let mut value = run(id);
        value.project_root = Some(project_root.to_string());
        value.experiment_id = Some("demo".to_string());
        value
    }

    fn artifact(run_id: &str, name: &str) -> ArtifactRecord {
        ArtifactRecord {
            run_id: run_id.to_string(),
            name: name.to_string(),
            path: format!("artifacts/{name}.png"),
            size: 12,
            sha256: format!("sha-{name}"),
        }
    }

    fn finish_fixture(status: &str, artifacts: Vec<ArtifactRecord>) -> RunFinish {
        RunFinish {
            status: status.to_string(),
            exit_code: (status == "succeeded").then_some(0),
            error: None,
            failure_json: None,
            validation_status: if status == "succeeded" {
                "passed".to_string()
            } else {
                "not_run".to_string()
            },
            artifacts,
        }
    }

    fn assert_integrity(database: &Database) {
        let result: String = database
            .connect()
            .unwrap()
            .query_row("PRAGMA integrity_check", [], |row| row.get(0))
            .unwrap();
        assert_eq!(result, "ok");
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
        assert!(database.insert_run(&run("forbidden")).is_err());
        let after = crate::sha256_hex(&std::fs::read(&path).unwrap());
        assert_eq!(after, before);
        assert!(database.get_run("forbidden").unwrap().is_none());
    }

    #[test]
    fn claim_project_run_enforces_one_active_run_per_project() {
        let temp = tempfile::tempdir().unwrap();
        let database = Database::open(temp.path().join("heron.db")).unwrap();
        let first = database
            .claim_project_run(&project_run("run-a1", "/work/a"))
            .unwrap();
        assert_eq!(first.status, "queued");
        assert_eq!(first.validation_status, "not_run");
        assert_eq!(first.project_root.as_deref(), Some("/work/a"));
        assert_eq!(first.experiment_id.as_deref(), Some("demo"));
        assert!(first.started_at.is_none());
        assert!(first.finished_at.is_none());
        assert_eq!(
            database.active_project_run("/work/a").unwrap().unwrap().id,
            "run-a1"
        );
        assert!(database.active_project_run("/work/b").unwrap().is_none());
        assert!(database.active_project_run(" ").is_err());

        let second = database
            .claim_project_run(&project_run("run-a2", "/work/a"))
            .unwrap_err();
        assert!(
            matches!(
                second,
                RunLifecycleError::RunAlreadyActive {
                    ref project_root,
                    ref active_run_id,
                    ref active_status,
                } if project_root == "/work/a"
                    && active_run_id == "run-a1"
                    && active_status == "queued"
            ),
            "{second}"
        );
        assert!(database.get_run("run-a2").unwrap().is_none());
        assert_eq!(database.list_project_runs("/work/a").unwrap().len(), 1);

        let other = database
            .claim_project_run(&project_run("run-b1", "/work/b"))
            .unwrap();
        assert_eq!(other.status, "queued");
        let duplicate = database
            .claim_project_run(&project_run("run-a1", "/work/b"))
            .unwrap_err();
        assert!(
            matches!(
                duplicate,
                RunLifecycleError::DuplicateRunId { ref run_id } if run_id == "run-a1"
            ),
            "{duplicate}"
        );
        let missing_root = database
            .claim_project_run(&run("run-no-project"))
            .unwrap_err();
        assert!(matches!(missing_root, RunLifecycleError::InvalidInput(_)));

        let finished = database
            .finish_project_run(
                "run-a1",
                "/work/a",
                &finish_fixture("succeeded", Vec::new()),
            )
            .unwrap();
        assert_eq!(finished.status, "succeeded");
        assert!(database.active_project_run("/work/a").unwrap().is_none());
        let next = database
            .claim_project_run(&project_run("run-a3", "/work/a"))
            .unwrap();
        assert_eq!(next.status, "queued");
        assert_eq!(
            database.active_project_run("/work/a").unwrap().unwrap().id,
            "run-a3"
        );
        assert_integrity(&database);
    }

    #[test]
    fn mark_project_running_requires_queued_state_and_project_owner() {
        let temp = tempfile::tempdir().unwrap();
        let database = Database::open(temp.path().join("heron.db")).unwrap();
        database
            .claim_project_run(&project_run("run-a1", "/work/a"))
            .unwrap();

        let wrong_project = database
            .mark_project_running("run-a1", "/work/b")
            .unwrap_err();
        assert!(
            matches!(
                wrong_project,
                RunLifecycleError::ProjectMismatch {
                    ref run_id,
                    ref expected,
                    ref actual,
                } if run_id == "run-a1"
                    && expected == "/work/b"
                    && actual.as_deref() == Some("/work/a")
            ),
            "{wrong_project}"
        );
        assert_eq!(
            database.get_run("run-a1").unwrap().unwrap().status,
            "queued"
        );

        let running = database.mark_project_running("run-a1", "/work/a").unwrap();
        assert_eq!(running.status, "running");
        assert!(running.started_at.is_some());
        assert_eq!(
            running.started_at,
            database.get_run("run-a1").unwrap().unwrap().started_at
        );

        let repeated = database
            .mark_project_running("run-a1", "/work/a")
            .unwrap_err();
        assert!(
            matches!(
                repeated,
                RunLifecycleError::InvalidTransition {
                    ref run_id,
                    ref from,
                    ref to,
                } if run_id == "run-a1" && from == "running" && to == "running"
            ),
            "{repeated}"
        );

        database
            .insert_run(&project_run("legacy-queued", "/work/a"))
            .unwrap();
        let conflict = database
            .mark_project_running("legacy-queued", "/work/a")
            .unwrap_err();
        assert!(
            matches!(
                conflict,
                RunLifecycleError::RunAlreadyActive {
                    ref active_run_id,
                    ref active_status,
                    ..
                } if active_run_id == "run-a1" && active_status == "running"
            ),
            "{conflict}"
        );
        let legacy = database.get_run("legacy-queued").unwrap().unwrap();
        assert_eq!(legacy.status, "queued");
        assert!(legacy.started_at.is_none());

        let missing = database
            .mark_project_running("missing", "/work/a")
            .unwrap_err();
        assert!(
            matches!(missing, RunLifecycleError::NotFound { ref run_id } if run_id == "missing")
        );
        assert_integrity(&database);
    }

    #[test]
    fn finish_project_run_validates_inputs_and_commits_results() {
        let temp = tempfile::tempdir().unwrap();
        let database = Database::open(temp.path().join("heron.db")).unwrap();
        database
            .claim_project_run(&project_run("run-a1", "/work/a"))
            .unwrap();
        database.mark_project_running("run-a1", "/work/a").unwrap();

        let valid = RunFinish {
            status: "succeeded".into(),
            exit_code: Some(0),
            error: None,
            failure_json: Some("{\"code\":\"ok\"}".into()),
            validation_status: "passed".into(),
            artifacts: vec![artifact("run-a1", "plot"), artifact("run-a1", "table")],
        };
        let mut invalid = valid.clone();
        invalid.status = "running".into();
        let error = database
            .finish_project_run("run-a1", "/work/a", &invalid)
            .unwrap_err();
        assert!(matches!(
            error,
            RunLifecycleError::InvalidTargetStatus { .. }
        ));
        invalid = valid.clone();
        invalid.validation_status = "ok".into();
        let error = database
            .finish_project_run("run-a1", "/work/a", &invalid)
            .unwrap_err();
        assert!(matches!(
            error,
            RunLifecycleError::InvalidValidationStatus { .. }
        ));
        invalid = valid.clone();
        invalid.artifacts = vec![artifact("other-run", "plot")];
        assert!(matches!(
            database
                .finish_project_run("run-a1", "/work/a", &invalid)
                .unwrap_err(),
            RunLifecycleError::InvalidArtifact { .. }
        ));
        invalid = valid.clone();
        invalid.artifacts = vec![artifact("run-a1", "plot"), artifact("run-a1", "plot")];
        assert!(matches!(
            database
                .finish_project_run("run-a1", "/work/a", &invalid)
                .unwrap_err(),
            RunLifecycleError::InvalidArtifact { .. }
        ));
        invalid = valid.clone();
        invalid.artifacts = vec![ArtifactRecord {
            path: "../escape.png".into(),
            ..artifact("run-a1", "escape")
        }];
        assert!(matches!(
            database
                .finish_project_run("run-a1", "/work/a", &invalid)
                .unwrap_err(),
            RunLifecycleError::InvalidArtifact { .. }
        ));
        let untouched = database.get_run("run-a1").unwrap().unwrap();
        assert_eq!(untouched.status, "running");
        assert_eq!(untouched.validation_status, "not_run");
        assert_eq!(untouched.exit_code, None);
        assert_eq!(untouched.failure_json, None);
        assert_eq!(untouched.finished_at, None);
        assert!(database
            .project_run_artifacts("run-a1", "/work/a")
            .unwrap()
            .is_empty());

        let finished = database
            .finish_project_run("run-a1", "/work/a", &valid)
            .unwrap();
        assert_eq!(finished.status, "succeeded");
        assert_eq!(finished.exit_code, Some(0));
        assert_eq!(finished.validation_status, "passed");
        assert_eq!(finished.failure_json.as_deref(), Some("{\"code\":\"ok\"}"));
        assert!(finished.started_at.is_some());
        assert!(finished.finished_at.is_some());
        let artifacts = database.project_run_artifacts("run-a1", "/work/a").unwrap();
        assert_eq!(
            artifacts
                .iter()
                .map(|item| item.name.as_str())
                .collect::<Vec<_>>(),
            vec!["plot", "table"]
        );
        assert_eq!(artifacts[0].size, 12);
        assert_eq!(artifacts[0].sha256, "sha-plot");

        let repeated = database
            .finish_project_run("run-a1", "/work/a", &valid)
            .unwrap_err();
        assert!(
            matches!(
                repeated,
                RunLifecycleError::InvalidTransition {
                    ref from,
                    ref to,
                    ..
                } if from == "succeeded" && to == "succeeded"
            ),
            "{repeated}"
        );
        let wrong_project = database
            .finish_project_run("run-a1", "/work/b", &valid)
            .unwrap_err();
        assert!(matches!(
            wrong_project,
            RunLifecycleError::ProjectMismatch { .. }
        ));
        assert!(matches!(
            database
                .project_run_artifacts("run-a1", "/work/b")
                .unwrap_err(),
            RunLifecycleError::ProjectMismatch { .. }
        ));
        assert!(matches!(
            database.get_project_run("run-a1", "/work/b").unwrap_err(),
            RunLifecycleError::ProjectMismatch { .. }
        ));
        assert!(database
            .get_project_run("run-a1", "/work/a")
            .unwrap()
            .is_some());
        assert!(database
            .get_project_run("missing", "/work/a")
            .unwrap()
            .is_none());
        let missing = database
            .finish_project_run("missing", "/work/a", &finish_fixture("failed", Vec::new()))
            .unwrap_err();
        assert!(matches!(missing, RunLifecycleError::NotFound { .. }));
        assert_integrity(&database);
    }

    #[test]
    fn finish_project_run_rolls_back_every_write_on_artifact_failure() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("heron.db");
        let database = Database::open(&path).unwrap();
        database
            .claim_project_run(&project_run("run-a1", "/work/a"))
            .unwrap();
        database.mark_project_running("run-a1", "/work/a").unwrap();
        database
            .connect()
            .unwrap()
            .execute_batch(
                "CREATE TRIGGER reject_blocked_artifact
                 BEFORE INSERT ON artifacts
                 WHEN NEW.name = 'blocked'
                 BEGIN SELECT RAISE(ABORT, 'artifact insert failed'); END;",
            )
            .unwrap();

        let finish = RunFinish {
            status: "succeeded".into(),
            exit_code: Some(0),
            error: None,
            failure_json: Some("{\"code\":\"validation_failed\"}".into()),
            validation_status: "passed".into(),
            artifacts: vec![artifact("run-a1", "first"), artifact("run-a1", "blocked")],
        };
        let error = database
            .finish_project_run("run-a1", "/work/a", &finish)
            .unwrap_err();
        assert!(
            matches!(
                error,
                RunLifecycleError::Database(ref message) if message.contains("artifact insert failed")
            ),
            "{error}"
        );

        let stored = database.get_run("run-a1").unwrap().unwrap();
        assert_eq!(stored.status, "running");
        assert_eq!(stored.validation_status, "not_run");
        assert_eq!(stored.exit_code, None);
        assert_eq!(stored.failure_json, None);
        assert_eq!(stored.finished_at, None);
        assert!(database
            .project_run_artifacts("run-a1", "/work/a")
            .unwrap()
            .is_empty());
        assert_eq!(
            database.active_project_run("/work/a").unwrap().unwrap().id,
            "run-a1"
        );

        database
            .connect()
            .unwrap()
            .execute_batch("DROP TRIGGER reject_blocked_artifact;")
            .unwrap();
        let finished = database
            .finish_project_run("run-a1", "/work/a", &finish)
            .unwrap();
        assert_eq!(finished.status, "succeeded");
        assert_eq!(finished.validation_status, "passed");
        assert_eq!(
            finished.failure_json.as_deref(),
            Some("{\"code\":\"validation_failed\"}")
        );
        assert_eq!(
            database
                .project_run_artifacts("run-a1", "/work/a")
                .unwrap()
                .len(),
            2
        );
        drop(database);

        let reopened = Database::open(&path).unwrap();
        let stored = reopened
            .get_project_run("run-a1", "/work/a")
            .unwrap()
            .unwrap();
        assert_eq!(stored.status, "succeeded");
        assert_eq!(
            reopened
                .project_run_artifacts("run-a1", "/work/a")
                .unwrap()
                .len(),
            2
        );
        assert_integrity(&reopened);
    }

    #[test]
    fn interrupt_project_runs_marks_only_active_rows_for_that_project() {
        let temp = tempfile::tempdir().unwrap();
        let database = Database::open(temp.path().join("heron.db")).unwrap();
        database
            .claim_project_run(&project_run("run-a-active", "/work/a"))
            .unwrap();
        database
            .insert_run(&project_run("run-a-legacy-running", "/work/a"))
            .unwrap();
        database.mark_running("run-a-legacy-running").unwrap();
        database
            .insert_run(&project_run("run-a-old", "/work/a"))
            .unwrap();
        database
            .finish("run-a-old", "succeeded", Some(0), None)
            .unwrap();
        database.set_validation("run-a-old", "passed").unwrap();
        database
            .claim_project_run(&project_run("run-b-active", "/work/b"))
            .unwrap();
        database
            .mark_project_running("run-b-active", "/work/b")
            .unwrap();

        let mut interrupted = database
            .interrupt_project_runs("/work/a", "host restarted")
            .unwrap();
        interrupted.sort();
        assert_eq!(
            interrupted,
            vec![
                "run-a-active".to_string(),
                "run-a-legacy-running".to_string()
            ]
        );
        for id in &interrupted {
            let record = database.get_run(id).unwrap().unwrap();
            assert_eq!(record.status, "interrupted");
            assert_eq!(record.error.as_deref(), Some("host restarted"));
            assert!(record.finished_at.is_some());
        }
        assert!(database.active_project_run("/work/a").unwrap().is_none());
        let old = database.get_run("run-a-old").unwrap().unwrap();
        assert_eq!(old.status, "succeeded");
        assert_eq!(old.validation_status, "passed");
        assert_eq!(old.error, None);
        let other = database.get_run("run-b-active").unwrap().unwrap();
        assert_eq!(other.status, "running");
        assert_eq!(other.error, None);
        assert_eq!(
            database.active_project_run("/work/b").unwrap().unwrap().id,
            "run-b-active"
        );
        assert!(database
            .interrupt_project_runs("/work/a", "again")
            .unwrap()
            .is_empty());
        assert_eq!(
            database.interrupt_project_runs("/work/b", "").unwrap(),
            vec!["run-b-active".to_string()]
        );
        let other = database.get_run("run-b-active").unwrap().unwrap();
        assert_eq!(other.status, "interrupted");
        assert_eq!(other.error.as_deref(), Some("application restarted"));
        assert_integrity(&database);
    }

    #[test]
    fn concurrent_project_run_claims_allow_only_one_active_row() {
        use std::sync::{mpsc, Arc, Barrier};

        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("heron.db");
        drop(Database::open(&path).unwrap());
        let barrier = Arc::new(Barrier::new(2));
        let (sender, receiver) = mpsc::channel();
        let handles = (0..2)
            .map(|index| {
                let path = path.clone();
                let barrier = Arc::clone(&barrier);
                let sender = sender.clone();
                std::thread::spawn(move || {
                    let database = Database::open(&path).unwrap();
                    let candidate = project_run(&format!("concurrent-{index}"), "/work/a");
                    barrier.wait();
                    let result = database.claim_project_run(&candidate);
                    sender.send((index, result)).unwrap();
                })
            })
            .collect::<Vec<_>>();
        drop(sender);
        let results: Vec<_> = receiver.iter().collect();
        for handle in handles {
            handle.join().unwrap();
        }
        assert_eq!(results.len(), 2);
        let mut winners = Vec::new();
        let mut conflicts = 0;
        for (index, result) in results {
            match result {
                Ok(record) => {
                    assert_eq!(record.id, format!("concurrent-{index}"));
                    winners.push(record.id);
                }
                Err(RunLifecycleError::RunAlreadyActive { .. }) => conflicts += 1,
                Err(other) => panic!("unexpected claim error: {other}"),
            }
        }
        assert_eq!(winners.len(), 1);
        assert_eq!(conflicts, 1);

        let database = Database::open(&path).unwrap();
        assert_eq!(
            database.active_project_run("/work/a").unwrap().unwrap().id,
            winners[0]
        );
        let active_count: i64 = database
            .connect()
            .unwrap()
            .query_row(
                "SELECT COUNT(*) FROM runs
                 WHERE project_root = '/work/a' AND status IN ('queued', 'running')",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(active_count, 1);
        assert_eq!(database.list_project_runs("/work/a").unwrap().len(), 1);
        assert_integrity(&database);
    }
}
