use std::fmt;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use heron_domain::links::{
    association_identity, sanitize_frame_link_color, CodeAnchor, CodeBlock, Evidence, FrameLink,
    FrameOwner, Link, LinksFile, PageArea, QuoteAnchor, Region, RegionKind, Review, Role, Source,
    TheoryAnchor, TheoryRange, CUSTOM_PORTS_SCHEMA, DRAWING_SCHEMA, FRAME_LINKS_SCHEMA, LINKS_PATH,
    LINKS_SCHEMA,
};
use heron_domain::paths::is_safe_relative;
use heron_domain::{links_yaml, parse_links, parse_links_lenient};
use rusqlite::{named_params, params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tempfile::NamedTempFile;

use crate::db::{now_ms, Database};

mod blocks;
pub use blocks::DisconnectResult;
mod annotations;
pub use annotations::{
    AnnotationChange, AnnotationColor, AnnotationPoint, AnnotationRect, AnnotationShape,
    PdfAnnotation, PdfAnnotationDraft, ANNOTATION_PPM,
};
mod history;
pub use history::HistoryChanges;
mod ports;
pub use ports::{CodeFrameResizeResult, CustomPortsState, PortBindingUpdate};
mod pdf_area;
mod preferences;
pub use preferences::{
    CollapsedPane, ReadingPairPreference, ReadingPreferences, SidebarLayout, SplitLayout,
    StrokeMode,
};
mod region_link;
pub(crate) mod research_copy;
mod source_drafts;
pub use source_drafts::{SourceDraft, SourceDraftPath};
mod stickies;
pub use stickies::{StickyAnchor, StickyChange, StickyNote};

pub const WORKSPACE_SCHEMA_VERSION: i32 = 16;
const MAX_LINKS_BYTES: u64 = 1024 * 1024;
const MAX_READING_POSITIONS: usize = 512;
const MAX_MARGIN_NOTE_KEY_BYTES: usize = 512;
const MARGIN_SCALE: i32 = 1_000_000;

const WORKSPACE_SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS workspace_projects (
    project_key TEXT PRIMARY KEY,
    canonical_root TEXT NOT NULL UNIQUE,
    registry_revision INTEGER NOT NULL DEFAULT 0,
    registry_schema INTEGER NOT NULL DEFAULT 3,
    loaded INTEGER NOT NULL DEFAULT 0,
    frame_ports TEXT NOT NULL DEFAULT '[]',
    port_bindings TEXT NOT NULL DEFAULT '[]',
    last_import_hash TEXT,
    last_export_hash TEXT,
    last_imported_at INTEGER,
    last_exported_at INTEGER,
    updated_at INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS workspace_regions (
    project_key TEXT NOT NULL,
    id TEXT NOT NULL,
    parent_id TEXT,
    theory_path TEXT NOT NULL,
    theory_heading TEXT NOT NULL DEFAULT '[]',
    start_text TEXT NOT NULL,
    start_prefix TEXT NOT NULL DEFAULT '',
    start_suffix TEXT NOT NULL DEFAULT '',
    start_ordinal INTEGER NOT NULL,
    start_hash TEXT NOT NULL,
    end_text TEXT NOT NULL,
    end_prefix TEXT NOT NULL DEFAULT '',
    end_suffix TEXT NOT NULL DEFAULT '',
    end_ordinal INTEGER NOT NULL,
    end_hash TEXT NOT NULL,
    area_page INTEGER,
    area_left INTEGER,
    area_top INTEGER,
    area_right INTEGER,
    area_bottom INTEGER,
    area_digest TEXT,
    kind TEXT NOT NULL,
    label TEXT NOT NULL,
    summary TEXT NOT NULL,
    source TEXT NOT NULL,
    review TEXT NOT NULL,
    muted INTEGER NOT NULL DEFAULT 0,
    color INTEGER,
    created_at TEXT NOT NULL DEFAULT '',
    updated_at TEXT NOT NULL DEFAULT '',
    PRIMARY KEY (project_key, id),
    FOREIGN KEY (project_key) REFERENCES workspace_projects (project_key) ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS workspace_regions_by_path
    ON workspace_regions (project_key, theory_path);
CREATE INDEX IF NOT EXISTS workspace_regions_by_parent
    ON workspace_regions (project_key, parent_id);
CREATE TABLE IF NOT EXISTS workspace_code_blocks (
    project_key TEXT NOT NULL,
    id TEXT NOT NULL,
    color INTEGER NOT NULL,
    code_path TEXT NOT NULL,
    symbol TEXT,
    language TEXT,
    start_line INTEGER NOT NULL,
    end_line INTEGER NOT NULL,
    start_column INTEGER,
    end_column INTEGER,
    snippet TEXT NOT NULL DEFAULT '',
    hash TEXT NOT NULL,
    PRIMARY KEY (project_key, id),
    FOREIGN KEY (project_key) REFERENCES workspace_projects (project_key) ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS workspace_code_blocks_by_path
    ON workspace_code_blocks (project_key, code_path, start_line);
CREATE TABLE IF NOT EXISTS workspace_links (
    project_key TEXT NOT NULL,
    id TEXT NOT NULL,
    region_id TEXT,
    role TEXT NOT NULL,
    association_key TEXT NOT NULL,
    theory_path TEXT NOT NULL,
    theory_heading TEXT NOT NULL DEFAULT '[]',
    theory_text TEXT NOT NULL,
    theory_prefix TEXT NOT NULL DEFAULT '',
    theory_suffix TEXT NOT NULL DEFAULT '',
    theory_ordinal INTEGER NOT NULL,
    theory_hash TEXT NOT NULL,
    code_path TEXT NOT NULL,
    code_symbol TEXT,
    code_language TEXT,
    code_start INTEGER NOT NULL,
    code_end INTEGER NOT NULL,
    code_start_column INTEGER,
    code_end_column INTEGER,
    code_snippet TEXT NOT NULL DEFAULT '',
    code_hash TEXT NOT NULL,
    note TEXT NOT NULL DEFAULT '',
    source TEXT NOT NULL,
    review TEXT NOT NULL,
    muted INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL DEFAULT '',
    updated_at TEXT NOT NULL DEFAULT '',
    PRIMARY KEY (project_key, id),
    FOREIGN KEY (project_key) REFERENCES workspace_projects (project_key) ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS workspace_links_by_path
    ON workspace_links (project_key, theory_path, code_path);
CREATE INDEX IF NOT EXISTS workspace_links_by_region
    ON workspace_links (project_key, region_id);
CREATE UNIQUE INDEX IF NOT EXISTS workspace_links_by_association
    ON workspace_links (project_key, association_key);
CREATE TABLE IF NOT EXISTS workspace_frame_links (
    project_key TEXT NOT NULL,
    id TEXT NOT NULL,
    from_region_id TEXT NOT NULL,
    to_region_id TEXT NOT NULL,
    from_port TEXT,
    to_port TEXT,
    color INTEGER,
    created_at TEXT NOT NULL DEFAULT '',
    updated_at TEXT NOT NULL DEFAULT '',
    PRIMARY KEY (project_key, id),
    FOREIGN KEY (project_key) REFERENCES workspace_projects (project_key) ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS workspace_frame_links_by_region
    ON workspace_frame_links (project_key, from_region_id, to_region_id);
CREATE TABLE IF NOT EXISTS workspace_evidence (
    project_key TEXT NOT NULL,
    id TEXT NOT NULL,
    link_id TEXT,
    region_id TEXT,
    path TEXT NOT NULL,
    note TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL DEFAULT '',
    PRIMARY KEY (project_key, id),
    FOREIGN KEY (project_key) REFERENCES workspace_projects (project_key) ON DELETE CASCADE
);
CREATE TABLE IF NOT EXISTS workspace_changes (
    change_id INTEGER PRIMARY KEY AUTOINCREMENT,
    project_key TEXT NOT NULL,
    applied INTEGER NOT NULL DEFAULT 1,
    label TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    FOREIGN KEY (project_key) REFERENCES workspace_projects (project_key) ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS workspace_changes_by_project
    ON workspace_changes (project_key, applied, change_id);
CREATE TABLE IF NOT EXISTS workspace_change_rows (
    change_id INTEGER NOT NULL,
    seq INTEGER NOT NULL,
    entity_kind TEXT NOT NULL,
    entity_id TEXT NOT NULL,
    before_json TEXT,
    after_json TEXT,
    PRIMARY KEY (change_id, seq),
    FOREIGN KEY (change_id) REFERENCES workspace_changes (change_id) ON DELETE CASCADE
);
CREATE TABLE IF NOT EXISTS workspace_reading_preferences (
    project_key TEXT PRIMARY KEY NOT NULL,
    stroke_mode TEXT NOT NULL DEFAULT 'all' CHECK (stroke_mode IN ('auto', 'focus', 'all', 'hidden')),
    FOREIGN KEY (project_key) REFERENCES workspace_projects (project_key) ON DELETE CASCADE
);
CREATE TABLE IF NOT EXISTS workspace_wire_layouts (
    project_key TEXT NOT NULL,
    document_path TEXT NOT NULL,
    source_path TEXT NOT NULL,
    layout_json TEXT NOT NULL,
    PRIMARY KEY (project_key, document_path, source_path),
    FOREIGN KEY (project_key) REFERENCES workspace_projects (project_key) ON DELETE CASCADE
);
CREATE TABLE IF NOT EXISTS workspace_reading_pairs (
    project_key TEXT NOT NULL,
    document_path TEXT NOT NULL CHECK (length(CAST(document_path AS BLOB)) BETWEEN 1 AND 32768),
    pdf_digest TEXT NOT NULL CHECK (length(pdf_digest) = 64 AND pdf_digest NOT GLOB '*[^0-9a-f]*'),
    source_path TEXT,
    source_hash TEXT,
    CHECK ((source_path IS NULL AND source_hash IS NULL) OR
           (source_path IS NOT NULL AND source_hash IS NOT NULL AND source_path <> document_path AND
            length(CAST(source_path AS BLOB)) BETWEEN 1 AND 32768 AND length(source_hash) = 71 AND
            substr(source_hash, 1, 7) = 'sha256:' AND substr(source_hash, 8) NOT GLOB '*[^0-9a-f]*')),
    PRIMARY KEY (project_key, document_path),
    FOREIGN KEY (project_key) REFERENCES workspace_projects (project_key) ON DELETE CASCADE
);
CREATE TABLE IF NOT EXISTS workspace_source_drafts (
    project_key TEXT NOT NULL,
    path_key TEXT NOT NULL,
    document_path TEXT NOT NULL,
    base_hash TEXT NOT NULL,
    encoding TEXT NOT NULL,
    updated_at INTEGER NOT NULL,
    text TEXT NOT NULL,
    PRIMARY KEY (project_key, path_key),
    FOREIGN KEY (project_key) REFERENCES workspace_projects (project_key) ON DELETE CASCADE
);
CREATE TABLE IF NOT EXISTS workspace_reading_positions (
    project_key TEXT NOT NULL,
    document_path TEXT NOT NULL,
    line_number INTEGER NOT NULL DEFAULT 1,
    pdf_page INTEGER,
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (project_key, document_path),
    FOREIGN KEY (project_key) REFERENCES workspace_projects (project_key) ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS workspace_reading_positions_by_update
    ON workspace_reading_positions (project_key, updated_at DESC);
CREATE TABLE IF NOT EXISTS workspace_reading_selection (
    project_key TEXT PRIMARY KEY,
    document_path TEXT,
    region_id TEXT,
    link_id TEXT,
    updated_at INTEGER NOT NULL,
    FOREIGN KEY (project_key) REFERENCES workspace_projects (project_key) ON DELETE CASCADE
);
CREATE TABLE IF NOT EXISTS workspace_stickies (
    project_key TEXT NOT NULL,
    id TEXT NOT NULL CHECK (length(CAST(id AS BLOB)) = 32),
    body TEXT NOT NULL CHECK (length(CAST(body AS BLOB)) BETWEEN 1 AND 4096),
    anchor_json TEXT NOT NULL,
    PRIMARY KEY (project_key, id),
    FOREIGN KEY (project_key) REFERENCES workspace_projects (project_key) ON DELETE CASCADE
);
CREATE TABLE IF NOT EXISTS workspace_pdf_annotations (
    project_key TEXT NOT NULL,
    id TEXT NOT NULL CHECK (length(CAST(id AS BLOB)) = 32),
    data_json TEXT NOT NULL CHECK (length(CAST(data_json AS BLOB)) BETWEEN 2 AND 524288),
    PRIMARY KEY (project_key, id),
    FOREIGN KEY (project_key) REFERENCES workspace_projects (project_key) ON DELETE CASCADE
);
CREATE TABLE IF NOT EXISTS workspace_margin_positions (
    project_key TEXT NOT NULL,
    document_path TEXT NOT NULL,
    note_key TEXT NOT NULL,
    page INTEGER NOT NULL CHECK (page >= 0),
    x INTEGER NOT NULL CHECK (x BETWEEN 0 AND 1000000),
    y INTEGER NOT NULL,
    width INTEGER NOT NULL CHECK (width BETWEEN 1 AND 1000000),
    height INTEGER CHECK (height IS NULL OR height BETWEEN 1 AND 1000000),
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
"#;

pub type WorkspaceConflict = heron_domain::Conflict;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkspaceError {
    Validation(String),
    Io(String),
    Database(String),
    Conflict(WorkspaceConflict),
    StaleRevision { expected: u64, actual: u64 },
    NotFound(String),
}

impl fmt::Display for WorkspaceError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Validation(message) => write!(formatter, "{message}"),
            Self::Io(message) => write!(formatter, "{message}"),
            Self::Database(message) => write!(formatter, "{message}"),
            Self::Conflict(conflict) => write!(formatter, "{}", conflict.message),
            Self::StaleRevision { expected, actual } => {
                write!(
                    formatter,
                    "workspace registry changed outside this edit (expected revision {expected}, found {actual})"
                )
            }
            Self::NotFound(message) => write!(formatter, "{message}"),
        }
    }
}

impl std::error::Error for WorkspaceError {}

/// 往外只暴露领域层的失败形态：上层不该知道存储实现。
impl From<WorkspaceError> for heron_domain::Failure {
    fn from(error: WorkspaceError) -> Self {
        match error {
            WorkspaceError::Validation(message) => Self::Validation(message),
            WorkspaceError::Io(message) => Self::Io(message),
            WorkspaceError::Database(message) => Self::Database(message),
            WorkspaceError::Conflict(conflict) => Self::Conflict(conflict),
            WorkspaceError::StaleRevision { expected, actual } => {
                Self::StaleRevision { expected, actual }
            }
            WorkspaceError::NotFound(message) => Self::NotFound(message),
        }
    }
}

impl From<rusqlite::Error> for WorkspaceError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Database(error.to_string())
    }
}

impl From<std::io::Error> for WorkspaceError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error.to_string())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectState {
    pub project_key: String,
    pub canonical_root: String,
    pub registry_revision: u64,
    pub registry_schema: u32,
    pub loaded: bool,
    pub last_import_hash: Option<String>,
    pub last_export_hash: Option<String>,
    pub last_imported_at: Option<i64>,
    pub last_exported_at: Option<i64>,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedRegistry {
    pub state: ProjectState,
    pub file: LinksFile,
    /// 读取时修复过的数据（例如越界的连线色回退为默认色）。
    /// 打开已存在的项目不会重新导入 YAML，所以这些警告只能从读侧产生。
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct YamlImportResult {
    pub state: ProjectState,
    pub warnings: Vec<String>,
    pub skipped_records: u32,
    pub imported_hash: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct YamlExportResult {
    pub state: ProjectState,
    pub path: PathBuf,
    pub hash: String,
    pub backed_up: Option<PathBuf>,
    pub bytes_written: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadingPosition {
    pub document_path: String,
    pub line: u32,
    pub pdf_page: Option<u32>,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadingSelection {
    pub document_path: Option<String>,
    pub region_id: Option<String>,
    pub link_id: Option<String>,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryEntityKind {
    Region,
    CodeBlock,
    Link,
    Evidence,
    MarginPosition,
    Sticky,
    FrameLink,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryEntity {
    pub kind: HistoryEntityKind,
    pub id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryEntry {
    pub state: ProjectState,
    pub label: String,
    pub entities: Vec<HistoryEntity>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarginPosition {
    pub document_path: String,
    pub note_key: String,
    pub page: u32,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    #[serde(default)]
    pub height: Option<i32>,
    pub inline: bool,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReadingState {
    pub positions: Vec<ReadingPosition>,
    pub selection: Option<ReadingSelection>,
}

pub(crate) fn migrate_workspace(connection: &Connection, db_path: &Path) -> Result<(), String> {
    let version: i32 = connection
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .map_err(|error| error.to_string())?;
    if version >= WORKSPACE_SCHEMA_VERSION {
        return Ok(());
    }
    let existing_rows: i64 = connection
        .query_row(
            "SELECT (SELECT count(*) FROM runs) + (SELECT count(*) FROM artifacts)",
            [],
            |row| row.get(0),
        )
        .map_err(|error| error.to_string())?;
    let workspace_exists: i64 = connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master
                           WHERE type = 'table' AND name = 'workspace_projects')",
            [],
            |row| row.get(0),
        )
        .map_err(|error| error.to_string())?;
    let workspace_rows = if workspace_exists != 0 {
        connection
            .query_row("SELECT count(*) FROM workspace_projects", [], |row| {
                row.get::<_, i64>(0)
            })
            .map_err(|error| error.to_string())?
    } else {
        0
    };
    if existing_rows + workspace_rows > 0 {
        backup_database(connection, db_path, version)?;
    }
    connection
        .execute_batch("BEGIN IMMEDIATE")
        .map_err(|error| error.to_string())?;
    if let Err(error) = connection.execute_batch(WORKSPACE_SCHEMA) {
        let _ = connection.execute_batch("ROLLBACK");
        return Err(error.to_string());
    }
    if let Err(error) = ensure_workspace_columns(connection) {
        let _ = connection.execute_batch("ROLLBACK");
        return Err(error.to_string());
    }
    if let Err(error) = drop_retired_agent_tables(connection) {
        let _ = connection.execute_batch("ROLLBACK");
        return Err(error.to_string());
    }
    if let Err(error) = connection.pragma_update(None, "user_version", WORKSPACE_SCHEMA_VERSION) {
        let _ = connection.execute_batch("ROLLBACK");
        return Err(error.to_string());
    }
    if let Err(error) = connection.execute_batch("COMMIT") {
        let _ = connection.execute_batch("ROLLBACK");
        return Err(error.to_string());
    }
    Ok(())
}

/// The embedded agent runtime is retired: its four tables and every row in them
/// are dropped instead of migrated, and the data is not exported anywhere.
/// Children go first because they reference `agent_runs`.
fn drop_retired_agent_tables(connection: &Connection) -> rusqlite::Result<()> {
    connection.execute_batch(
        "DROP TABLE IF EXISTS agent_messages;
         DROP TABLE IF EXISTS agent_permission_requests;
         DROP TABLE IF EXISTS agent_file_changes;
         DROP TABLE IF EXISTS agent_runs;",
    )
}

fn ensure_workspace_columns(connection: &Connection) -> rusqlite::Result<()> {
    for (table, column, migration) in [
        (
            "workspace_margin_positions",
            "height",
            "ALTER TABLE workspace_margin_positions
             ADD COLUMN height INTEGER CHECK (height IS NULL OR height BETWEEN 1 AND 1000000);",
        ),
        (
            "workspace_reading_preferences",
            "split_ratio",
            "ALTER TABLE workspace_reading_preferences
             ADD COLUMN split_ratio REAL NOT NULL DEFAULT 0.5 CHECK (split_ratio BETWEEN 0.1 AND 0.9);",
        ),
        (
            "workspace_reading_preferences",
            "collapsed_pane",
            "ALTER TABLE workspace_reading_preferences
             ADD COLUMN collapsed_pane TEXT CHECK (collapsed_pane IN ('paper', 'source'));",
        ),
        (
            "workspace_reading_preferences",
            "sidebar_width",
            "ALTER TABLE workspace_reading_preferences
             ADD COLUMN sidebar_width INTEGER CHECK (sidebar_width IS NULL OR
                 (typeof(sidebar_width) = 'integer' AND sidebar_width BETWEEN 204 AND 540));",
        ),
        (
            "workspace_reading_preferences",
            "regions_height",
            "ALTER TABLE workspace_reading_preferences
             ADD COLUMN regions_height INTEGER CHECK (regions_height IS NULL OR
                 (typeof(regions_height) = 'integer' AND regions_height BETWEEN 96 AND 620));",
        ),
        (
            "workspace_projects",
            "frame_ports",
            "ALTER TABLE workspace_projects
             ADD COLUMN frame_ports TEXT NOT NULL DEFAULT '[]';",
        ),
        (
            "workspace_projects",
            "port_bindings",
            "ALTER TABLE workspace_projects
             ADD COLUMN port_bindings TEXT NOT NULL DEFAULT '[]';",
        ),
    ] {
        let exists: bool = connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info(?1) WHERE name = ?2)",
            [table, column],
            |row| row.get(0),
        )?;
        if !exists {
            connection.execute_batch(migration)?;
        }
    }
    Ok(())
}

fn backup_database(connection: &Connection, db_path: &Path, version: i32) -> Result<(), String> {
    let parent = db_path.parent().unwrap_or_else(|| Path::new("."));
    let file_name = db_path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("heron.db");
    let stamp = now_ms();
    let mut attempt = 0u32;
    let target = loop {
        let candidate = if attempt == 0 {
            parent.join(format!("{file_name}.pre-v{version}-{stamp}.bak"))
        } else {
            parent.join(format!("{file_name}.pre-v{version}-{stamp}-{attempt}.bak"))
        };
        if !candidate.exists() {
            break candidate;
        }
        attempt += 1;
    };
    connection
        .execute(
            "VACUUM INTO ?1",
            params![target.to_string_lossy().to_string()],
        )
        .map_err(|error| format!("cannot back up database before migration: {error}"))?;
    Ok(())
}

fn project_identity(root: &Path) -> Result<(String, String), WorkspaceError> {
    let canonical = fs::canonicalize(root)
        .map_err(|error| WorkspaceError::Io(format!("cannot resolve project root: {error}")))?;
    if !canonical.is_dir() {
        return Err(WorkspaceError::Io(format!(
            "project root is not a directory: {}",
            canonical.display()
        )));
    }
    let root_text = canonical.to_string_lossy().to_string();
    let mut hasher = Sha256::new();
    hasher.update(root_text.as_bytes());
    let key = format!("{:x}", hasher.finalize());
    Ok((key, root_text))
}

fn require_project(
    connection: &Connection,
    project_key: &str,
) -> Result<ProjectState, WorkspaceError> {
    read_project_state(connection, project_key)?.ok_or_else(|| {
        WorkspaceError::NotFound(format!("project `{project_key}` is not registered"))
    })
}

fn read_project_state(
    connection: &Connection,
    project_key: &str,
) -> Result<Option<ProjectState>, WorkspaceError> {
    let state = connection
        .query_row(
            "SELECT project_key, canonical_root, registry_revision, registry_schema, loaded,
                    last_import_hash, last_export_hash, last_imported_at, last_exported_at, updated_at
             FROM workspace_projects WHERE project_key = ?1",
            params![project_key],
            |row| {
                Ok(ProjectState {
                    project_key: row.get(0)?,
                    canonical_root: row.get(1)?,
                    registry_revision: row.get::<_, i64>(2)? as u64,
                    registry_schema: row.get::<_, i64>(3)? as u32,
                    loaded: row.get::<_, i64>(4)? != 0,
                    last_import_hash: row.get(5)?,
                    last_export_hash: row.get(6)?,
                    last_imported_at: row.get(7)?,
                    last_exported_at: row.get(8)?,
                    updated_at: row.get(9)?,
                })
            },
        )
        .optional()?;
    Ok(state)
}

fn check_revision(state: &ProjectState, expected: u64) -> Result<(), WorkspaceError> {
    if state.registry_revision != expected {
        return Err(WorkspaceError::StaleRevision {
            expected,
            actual: state.registry_revision,
        });
    }
    Ok(())
}

fn validate_reading_position(
    document_path: &str,
    line: u32,
    pdf_page: Option<u32>,
) -> Result<(), WorkspaceError> {
    if !is_safe_relative(document_path) {
        return Err(WorkspaceError::Validation(format!(
            "unsafe reading document path `{document_path}`"
        )));
    }
    if line == 0 || pdf_page == Some(0) {
        return Err(WorkspaceError::Validation(
            "reading line and PDF page are one-based".into(),
        ));
    }
    Ok(())
}

fn validate_margin_position_identity(
    document_path: &str,
    note_key: &str,
) -> Result<(), WorkspaceError> {
    if !is_safe_relative(document_path) {
        return Err(WorkspaceError::Validation(format!(
            "unsafe margin document path `{document_path}`"
        )));
    }
    if note_key.is_empty() || note_key.len() > MAX_MARGIN_NOTE_KEY_BYTES {
        return Err(WorkspaceError::Validation(format!(
            "margin note key must be 1-{MAX_MARGIN_NOTE_KEY_BYTES} bytes"
        )));
    }
    Ok(())
}

fn validate_margin_position(position: &MarginPosition) -> Result<(), WorkspaceError> {
    validate_margin_position_identity(&position.document_path, &position.note_key)?;
    if !(0..=MARGIN_SCALE).contains(&position.x) {
        return Err(WorkspaceError::Validation(
            "margin x must be between 0 and 1000000".into(),
        ));
    }
    if !(1..=MARGIN_SCALE).contains(&position.width) {
        return Err(WorkspaceError::Validation(
            "margin width must be between 1 and 1000000".into(),
        ));
    }
    if position
        .height
        .is_some_and(|height| !(1..=MARGIN_SCALE).contains(&height))
    {
        return Err(WorkspaceError::Validation(
            "margin height must be between 1 and 1000000".into(),
        ));
    }
    if i64::from(position.x) + i64::from(position.width) > i64::from(MARGIN_SCALE) {
        return Err(WorkspaceError::Validation(
            "margin x plus width must not exceed 1000000".into(),
        ));
    }
    let y_valid = if position.page == 0 {
        (-MARGIN_SCALE..=MARGIN_SCALE).contains(&position.y)
    } else {
        (0..=MARGIN_SCALE).contains(&position.y)
    };
    if !y_valid {
        return Err(WorkspaceError::Validation(
            "margin y is outside the allowed range".into(),
        ));
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EntityKind {
    Region,
    CodeBlock,
    Link,
    Evidence,
    MarginPosition,
    Sticky,
    CustomPorts,
    PdfAnnotation,
    FrameLink,
}

impl EntityKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Region => "region",
            Self::CodeBlock => "code_block",
            Self::Link => "link",
            Self::Evidence => "evidence",
            Self::MarginPosition => "margin_position",
            Self::Sticky => "sticky",
            Self::CustomPorts => "custom_ports",
            Self::PdfAnnotation => "pdf_annotation",
            Self::FrameLink => "frame_link",
        }
    }

    fn from_str(value: &str) -> Result<Self, WorkspaceError> {
        match value {
            "region" => Ok(Self::Region),
            "code_block" => Ok(Self::CodeBlock),
            "link" => Ok(Self::Link),
            "evidence" => Ok(Self::Evidence),
            "margin_position" => Ok(Self::MarginPosition),
            "sticky" => Ok(Self::Sticky),
            "custom_ports" => Ok(Self::CustomPorts),
            "pdf_annotation" => Ok(Self::PdfAnnotation),
            "frame_link" => Ok(Self::FrameLink),
            other => Err(WorkspaceError::Database(format!(
                "unknown journal entity kind `{other}`"
            ))),
        }
    }

    fn history_kind(self) -> Option<HistoryEntityKind> {
        match self {
            Self::Region => Some(HistoryEntityKind::Region),
            Self::CodeBlock => Some(HistoryEntityKind::CodeBlock),
            Self::Link => Some(HistoryEntityKind::Link),
            Self::Evidence => Some(HistoryEntityKind::Evidence),
            Self::MarginPosition => Some(HistoryEntityKind::MarginPosition),
            Self::Sticky => Some(HistoryEntityKind::Sticky),
            Self::FrameLink => Some(HistoryEntityKind::FrameLink),
            Self::CustomPorts => None,
            Self::PdfAnnotation => None,
        }
    }
}

struct ChangeRow {
    kind: EntityKind,
    id: String,
    before: Option<String>,
    after: Option<String>,
}

fn encode_record<T: serde::Serialize>(record: &T) -> Result<String, WorkspaceError> {
    serde_json::to_string(record)
        .map_err(|error| WorkspaceError::Database(format!("cannot encode journal record: {error}")))
}

impl Database {
    fn run_write<T>(
        &self,
        action: impl FnOnce(&Connection) -> Result<T, WorkspaceError>,
    ) -> Result<T, WorkspaceError> {
        let guard = self.writer_connection().map_err(WorkspaceError::Database)?;
        let connection = guard.as_ref().ok_or_else(|| {
            WorkspaceError::Database("database connection is read-only".to_string())
        })?;
        connection
            .execute_batch("BEGIN IMMEDIATE")
            .map_err(|error| WorkspaceError::Database(error.to_string()))?;
        match action(connection) {
            Ok(value) => {
                if let Err(error) = connection.execute_batch("COMMIT") {
                    let _ = connection.execute_batch("ROLLBACK");
                    return Err(WorkspaceError::Database(error.to_string()));
                }
                Ok(value)
            }
            Err(error) => {
                let _ = connection.execute_batch("ROLLBACK");
                Err(error)
            }
        }
    }

    pub fn ensure_project(&self, root: &Path) -> Result<ProjectState, WorkspaceError> {
        let (key, canonical_root) = project_identity(root)?;
        self.run_write(|connection| {
            connection.execute(
                "INSERT OR IGNORE INTO workspace_projects
                    (project_key, canonical_root, registry_revision, registry_schema, loaded, updated_at)
                 VALUES (?1, ?2, 0, ?3, 0, ?4)",
                params![key, canonical_root, LINKS_SCHEMA, now_ms()],
            )?;
            read_project_state(connection, &key)?
                .ok_or_else(|| WorkspaceError::Database("project row was not created".into()))
        })
    }

    pub fn project_state(&self, project_key: &str) -> Result<Option<ProjectState>, WorkspaceError> {
        let connection = self.connect().map_err(WorkspaceError::Database)?;
        read_project_state(&connection, project_key)
    }

    pub fn project_state_by_root(
        &self,
        root: &Path,
    ) -> Result<Option<ProjectState>, WorkspaceError> {
        let (key, _) = project_identity(root)?;
        self.project_state(&key)
    }

    pub fn recent_projects(&self, limit: usize) -> Result<Vec<(String, String)>, WorkspaceError> {
        let connection = self.connect().map_err(WorkspaceError::Database)?;
        let mut statement = connection.prepare(
            "SELECT project_key, canonical_root FROM workspace_projects
             ORDER BY updated_at DESC LIMIT ?1",
        )?;
        let rows = statement
            .query_map(params![limit as i64], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn reading_state(&self, project_key: &str) -> Result<ReadingState, WorkspaceError> {
        let connection = self.connect().map_err(WorkspaceError::Database)?;
        Self::read_positions(&connection, project_key)
    }

    fn read_positions(
        connection: &Connection,
        project_key: &str,
    ) -> Result<ReadingState, WorkspaceError> {
        require_project(connection, project_key)?;
        let mut statement = connection.prepare(
            "SELECT document_path, line_number, pdf_page, updated_at
             FROM workspace_reading_positions
             WHERE project_key = ?1
             ORDER BY updated_at DESC, document_path DESC
             LIMIT ?2",
        )?;
        let positions = statement
            .query_map(params![project_key, MAX_READING_POSITIONS as i64], |row| {
                Ok(ReadingPosition {
                    document_path: row.get(0)?,
                    line: row.get::<_, i64>(1)? as u32,
                    pdf_page: row.get::<_, Option<i64>>(2)?.map(|page| page as u32),
                    updated_at: row.get(3)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        let selection = connection
            .query_row(
                "SELECT document_path, region_id, link_id, updated_at
                 FROM workspace_reading_selection WHERE project_key = ?1",
                params![project_key],
                |row| {
                    Ok(ReadingSelection {
                        document_path: row.get(0)?,
                        region_id: row.get(1)?,
                        link_id: row.get(2)?,
                        updated_at: row.get(3)?,
                    })
                },
            )
            .optional()?;
        Ok(ReadingState {
            positions,
            selection,
        })
    }

    pub fn save_reading_position(
        &self,
        project_key: &str,
        document_path: &str,
        line: u32,
        pdf_page: Option<u32>,
    ) -> Result<ReadingPosition, WorkspaceError> {
        validate_reading_position(document_path, line, pdf_page)?;
        self.run_write(|connection| {
            require_project(connection, project_key)?;
            let updated_at = now_ms();
            connection.execute(
                "INSERT INTO workspace_reading_positions
                    (project_key, document_path, line_number, pdf_page, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(project_key, document_path) DO UPDATE SET
                    line_number = excluded.line_number,
                    pdf_page = excluded.pdf_page,
                    updated_at = excluded.updated_at",
                params![
                    project_key,
                    document_path,
                    line as i64,
                    pdf_page.map(|page| page as i64),
                    updated_at
                ],
            )?;
            connection.execute(
                "DELETE FROM workspace_reading_positions
                 WHERE project_key = ?1 AND document_path IN (
                     SELECT document_path FROM workspace_reading_positions
                     WHERE project_key = ?1
                     ORDER BY updated_at DESC, document_path DESC
                     LIMIT -1 OFFSET ?2
                 )",
                params![project_key, MAX_READING_POSITIONS as i64],
            )?;
            Ok(ReadingPosition {
                document_path: document_path.to_string(),
                line,
                pdf_page,
                updated_at,
            })
        })
    }

    pub fn save_reading_selection(
        &self,
        project_key: &str,
        document_path: Option<&str>,
        region_id: Option<&str>,
        link_id: Option<&str>,
    ) -> Result<ReadingSelection, WorkspaceError> {
        if let Some(path) = document_path {
            validate_reading_position(path, 1, None)?;
        }
        for id in [region_id, link_id].into_iter().flatten() {
            if id.is_empty() || id.len() > 128 {
                return Err(WorkspaceError::Validation(
                    "reading selection id is empty or too long".into(),
                ));
            }
        }
        self.run_write(|connection| {
            require_project(connection, project_key)?;
            let updated_at = now_ms();
            connection.execute(
                "INSERT INTO workspace_reading_selection
                    (project_key, document_path, region_id, link_id, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(project_key) DO UPDATE SET
                    document_path = excluded.document_path,
                    region_id = excluded.region_id,
                    link_id = excluded.link_id,
                    updated_at = excluded.updated_at",
                params![project_key, document_path, region_id, link_id, updated_at],
            )?;
            Ok(ReadingSelection {
                document_path: document_path.map(str::to_string),
                region_id: region_id.map(str::to_string),
                link_id: link_id.map(str::to_string),
                updated_at,
            })
        })
    }

    pub fn load_margin_positions(
        &self,
        project_key: &str,
    ) -> Result<Vec<MarginPosition>, WorkspaceError> {
        let connection = self.connect().map_err(WorkspaceError::Database)?;
        let snapshot = connection.unchecked_transaction()?;
        Self::read_margin_positions(&snapshot, project_key)
    }

    fn read_margin_positions(
        connection: &Connection,
        project_key: &str,
    ) -> Result<Vec<MarginPosition>, WorkspaceError> {
        require_project(connection, project_key)?;
        let mut statement = connection.prepare(
            "SELECT document_path, note_key, page, x, y, width, height, inline, updated_at
             FROM workspace_margin_positions
             WHERE project_key = ?1
             ORDER BY document_path, note_key",
        )?;
        let positions = statement
            .query_map(params![project_key], margin_position_from_row)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(positions)
    }

    /// Store local note geometry, assign its timestamp, and record an undoable change.
    pub fn upsert_margin_position(
        &self,
        project_key: &str,
        expected_revision: u64,
        position: &MarginPosition,
    ) -> Result<ProjectState, WorkspaceError> {
        self.upsert_checked_margin_position(
            project_key,
            expected_revision,
            position.clone(),
            || Ok(()),
        )
        .map(|(state, _)| state)
    }

    pub fn upsert_checked_margin_position(
        &self,
        project_key: &str,
        expected_revision: u64,
        mut stored: MarginPosition,
        check_session: impl FnOnce() -> Result<(), WorkspaceError>,
    ) -> Result<(ProjectState, MarginPosition), WorkspaceError> {
        validate_margin_position(&stored)?;
        self.run_write(|connection| {
            let state = require_project(connection, project_key)?;
            check_revision(&state, expected_revision)?;
            check_session()?;
            stored.updated_at = now_ms();
            let before = load_margin_position_by_key(
                connection,
                project_key,
                &stored.document_path,
                &stored.note_key,
            )?;
            upsert_margin_position_row(connection, project_key, &stored)?;
            let rows = vec![ChangeRow {
                kind: EntityKind::MarginPosition,
                id: encode_margin_position_entity_id(&stored.document_path, &stored.note_key)?,
                before: before.as_ref().map(encode_record).transpose()?,
                after: Some(encode_record(&stored)?),
            }];
            let state = finish_change(connection, project_key, "upsert_margin_position", rows)?;
            Ok((state, stored))
        })
    }

    pub fn remove_margin_position(
        &self,
        project_key: &str,
        expected_revision: u64,
        document_path: &str,
        note_key: &str,
    ) -> Result<ProjectState, WorkspaceError> {
        self.remove_checked_margin_position(
            project_key,
            expected_revision,
            document_path,
            note_key,
            || Ok(()),
        )
    }

    pub fn remove_checked_margin_position(
        &self,
        project_key: &str,
        expected_revision: u64,
        document_path: &str,
        note_key: &str,
        check_session: impl FnOnce() -> Result<(), WorkspaceError>,
    ) -> Result<ProjectState, WorkspaceError> {
        validate_margin_position_identity(document_path, note_key)?;
        self.run_write(|connection| {
            let state = require_project(connection, project_key)?;
            check_revision(&state, expected_revision)?;
            check_session()?;
            let position =
                load_margin_position_by_key(connection, project_key, document_path, note_key)?
                    .ok_or_else(|| {
                        WorkspaceError::NotFound(format!(
                            "margin position `{document_path}` / `{note_key}`"
                        ))
                    })?;
            let entity_id = encode_margin_position_entity_id(document_path, note_key)?;
            delete_entity(
                connection,
                project_key,
                EntityKind::MarginPosition,
                &entity_id,
            )?;
            let rows = vec![ChangeRow {
                kind: EntityKind::MarginPosition,
                id: entity_id,
                before: Some(encode_record(&position)?),
                after: None,
            }];
            finish_change(connection, project_key, "remove_margin_position", rows)
        })
    }

    pub fn load_registry(&self, project_key: &str) -> Result<LoadedRegistry, WorkspaceError> {
        let connection = self.connect().map_err(WorkspaceError::Database)?;
        let snapshot = connection.unchecked_transaction()?;
        Self::read_registry(&snapshot, project_key)
    }

    fn read_registry(
        connection: &Connection,
        project_key: &str,
    ) -> Result<LoadedRegistry, WorkspaceError> {
        let state = require_project(connection, project_key)?;
        if !state.loaded {
            let mut file = LinksFile::default();
            file.schema = state.registry_schema;
            file.schema = file.canonical_schema();
            return Ok(LoadedRegistry {
                state,
                file,
                warnings: Vec::new(),
            });
        }
        let mut statement = connection
            .prepare("SELECT * FROM workspace_regions WHERE project_key = ?1 ORDER BY id")?;
        let regions = statement
            .query_map(params![project_key], region_from_row)?
            .collect::<Result<Vec<_>, _>>()?;
        let mut statement = connection
            .prepare("SELECT * FROM workspace_code_blocks WHERE project_key = ?1 ORDER BY id")?;
        let code_blocks = statement
            .query_map(params![project_key], code_block_from_row)?
            .collect::<Result<Vec<_>, _>>()?;
        let mut statement = connection
            .prepare("SELECT * FROM workspace_links WHERE project_key = ?1 ORDER BY id")?;
        let links = statement
            .query_map(params![project_key], link_from_row)?
            .collect::<Result<Vec<_>, _>>()?;
        let mut statement = connection
            .prepare("SELECT * FROM workspace_evidence WHERE project_key = ?1 ORDER BY id")?;
        let evidence = statement
            .query_map(params![project_key], evidence_from_row)?
            .collect::<Result<Vec<_>, _>>()?;
        let mut statement = connection
            .prepare("SELECT * FROM workspace_frame_links WHERE project_key = ?1 ORDER BY id")?;
        let mut frame_links = statement
            .query_map(params![project_key], frame_link_from_row)?
            .collect::<Result<Vec<_>, _>>()?;
        let mut warnings = Vec::new();
        for frame_link in &mut frame_links {
            if sanitize_frame_link_color(frame_link) {
                warnings.push(format!(
                    "框间关联 `{}` 的颜色档超出 0–7，已回退为默认色。",
                    frame_link.id
                ));
            }
        }
        let custom_ports = ports::read_custom_ports(connection, project_key)?;
        let mut file = LinksFile {
            schema: state.registry_schema,
            regions,
            code_blocks,
            links,
            evidence,
            frame_ports: custom_ports.frame_ports,
            port_bindings: custom_ports.port_bindings,
            frame_links,
        };
        file.schema = file.canonical_schema();
        file.sort();
        Ok(LoadedRegistry {
            state,
            file,
            warnings,
        })
    }

    pub fn initialize_registry(
        &self,
        project_key: &str,
        file: &LinksFile,
    ) -> Result<ProjectState, WorkspaceError> {
        file.validate().map_err(WorkspaceError::Validation)?;
        self.run_write(|connection| {
            let state = require_project(connection, project_key)?;
            if state.loaded {
                return Err(WorkspaceError::StaleRevision {
                    expected: 0,
                    actual: state.registry_revision,
                });
            }
            write_all_records(connection, project_key, file)?;
            clear_changes(connection, project_key)?;
            connection.execute(
                "UPDATE workspace_projects
                 SET loaded = 1, registry_schema = ?2, registry_revision = ?3, updated_at = ?4
                 WHERE project_key = ?1",
                params![
                    project_key,
                    file.canonical_schema(),
                    (state.registry_revision + 1) as i64,
                    now_ms()
                ],
            )?;
            require_project(connection, project_key)
        })
    }

    pub fn replace_registry(
        &self,
        project_key: &str,
        expected_revision: u64,
        file: &LinksFile,
    ) -> Result<ProjectState, WorkspaceError> {
        file.validate().map_err(WorkspaceError::Validation)?;
        self.run_write(|connection| {
            let state = require_project(connection, project_key)?;
            check_revision(&state, expected_revision)?;
            write_all_records(connection, project_key, file)?;
            clear_changes(connection, project_key)?;
            connection.execute(
                "UPDATE workspace_projects
                 SET loaded = 1, registry_schema = ?2, registry_revision = ?3, updated_at = ?4
                 WHERE project_key = ?1",
                params![
                    project_key,
                    file.canonical_schema(),
                    (state.registry_revision + 1) as i64,
                    now_ms()
                ],
            )?;
            require_project(connection, project_key)
        })
    }

    pub fn upsert_region(
        &self,
        project_key: &str,
        expected_revision: u64,
        region: &Region,
    ) -> Result<ProjectState, WorkspaceError> {
        region.validate().map_err(WorkspaceError::Validation)?;
        self.run_write(|connection| {
            let state = require_project(connection, project_key)?;
            check_revision(&state, expected_revision)?;
            validate_region_parent(connection, project_key, region)?;
            if row_exists(connection, "workspace_code_blocks", project_key, &region.id)? {
                return Err(WorkspaceError::Validation(format!(
                    "conflicting code block and region id `{}`",
                    region.id
                )));
            }
            let before = load_region_by_id(connection, project_key, &region.id)?;
            upsert_region_row(connection, project_key, region)?;
            let rows = vec![ChangeRow {
                kind: EntityKind::Region,
                id: region.id.clone(),
                before: before.as_ref().map(encode_record).transpose()?,
                after: Some(encode_record(region)?),
            }];
            finish_change(connection, project_key, "upsert_region", rows)
        })
    }

    /// Persist a nested canvas move (parent change plus geometry) as one revision.
    pub fn upsert_region_with_margin_position(
        &self,
        project_key: &str,
        expected_revision: u64,
        region: &Region,
        position: &MarginPosition,
    ) -> Result<ProjectState, WorkspaceError> {
        region.validate().map_err(WorkspaceError::Validation)?;
        validate_margin_position(position)?;
        self.run_write(|connection| {
            let state = require_project(connection, project_key)?;
            check_revision(&state, expected_revision)?;
            validate_region_parent(connection, project_key, region)?;
            if row_exists(connection, "workspace_code_blocks", project_key, &region.id)? {
                return Err(WorkspaceError::Validation(format!(
                    "conflicting code block and region id `{}`",
                    region.id
                )));
            }
            let region_before = load_region_by_id(connection, project_key, &region.id)?;
            upsert_region_row(connection, project_key, region)?;
            let stored = MarginPosition {
                updated_at: now_ms(),
                ..position.clone()
            };
            let position_before = load_margin_position_by_key(
                connection,
                project_key,
                &stored.document_path,
                &stored.note_key,
            )?;
            upsert_margin_position_row(connection, project_key, &stored)?;
            let rows = vec![
                ChangeRow {
                    kind: EntityKind::Region,
                    id: region.id.clone(),
                    before: region_before.as_ref().map(encode_record).transpose()?,
                    after: Some(encode_record(region)?),
                },
                ChangeRow {
                    kind: EntityKind::MarginPosition,
                    id: encode_margin_position_entity_id(&stored.document_path, &stored.note_key)?,
                    before: position_before.as_ref().map(encode_record).transpose()?,
                    after: Some(encode_record(&stored)?),
                },
            ];
            finish_change(
                connection,
                project_key,
                "upsert_region_with_margin_position",
                rows,
            )
        })
    }

    /// Persist an optional region update and multiple card positions in one undo group.
    pub fn upsert_canvas_layout(
        &self,
        project_key: &str,
        expected_revision: u64,
        region: Option<&Region>,
        positions: &[MarginPosition],
    ) -> Result<ProjectState, WorkspaceError> {
        if region.is_none() && positions.is_empty() {
            return Err(WorkspaceError::Validation(
                "canvas layout has no changes to persist".to_string(),
            ));
        }
        if let Some(region) = region {
            region.validate().map_err(WorkspaceError::Validation)?;
        }
        for (index, position) in positions.iter().enumerate() {
            validate_margin_position(position)?;
            if positions[..index].iter().any(|existing| {
                existing.document_path == position.document_path
                    && existing.note_key == position.note_key
            }) {
                return Err(WorkspaceError::Validation(format!(
                    "duplicate canvas position `{}` / `{}`",
                    position.document_path, position.note_key
                )));
            }
        }
        self.run_write(|connection| {
            let state = require_project(connection, project_key)?;
            check_revision(&state, expected_revision)?;
            let mut rows = Vec::with_capacity(positions.len() + usize::from(region.is_some()));
            if let Some(region) = region {
                validate_region_parent(connection, project_key, region)?;
                if row_exists(connection, "workspace_code_blocks", project_key, &region.id)? {
                    return Err(WorkspaceError::Validation(format!(
                        "conflicting code block and region id `{}`",
                        region.id
                    )));
                }
                let before = load_region_by_id(connection, project_key, &region.id)?;
                upsert_region_row(connection, project_key, region)?;
                rows.push(ChangeRow {
                    kind: EntityKind::Region,
                    id: region.id.clone(),
                    before: before.as_ref().map(encode_record).transpose()?,
                    after: Some(encode_record(region)?),
                });
            }
            let timestamp = now_ms();
            for position in positions {
                let stored = MarginPosition {
                    updated_at: timestamp,
                    ..position.clone()
                };
                let before = load_margin_position_by_key(
                    connection,
                    project_key,
                    &stored.document_path,
                    &stored.note_key,
                )?;
                upsert_margin_position_row(connection, project_key, &stored)?;
                rows.push(ChangeRow {
                    kind: EntityKind::MarginPosition,
                    id: encode_margin_position_entity_id(&stored.document_path, &stored.note_key)?,
                    before: before.as_ref().map(encode_record).transpose()?,
                    after: Some(encode_record(&stored)?),
                });
            }
            finish_change(connection, project_key, "upsert_canvas_layout", rows)
        })
    }

    pub fn remove_region(
        &self,
        project_key: &str,
        expected_revision: u64,
        id: &str,
    ) -> Result<ProjectState, WorkspaceError> {
        self.run_write(|connection| {
            let state = require_project(connection, project_key)?;
            check_revision(&state, expected_revision)?;
            let before_custom = ports::read_custom_ports(connection, project_key)?;
            let region = load_region_by_id(connection, project_key, id)?
                .ok_or_else(|| WorkspaceError::NotFound(format!("region `{id}`")))?;
            let mut rows = Vec::new();

            let children = {
                let mut statement = connection.prepare(
                    "SELECT * FROM workspace_regions
                     WHERE project_key = ?1 AND parent_id = ?2 ORDER BY id",
                )?;
                let rows = statement
                    .query_map(params![project_key, id], region_from_row)?
                    .collect::<Result<Vec<_>, _>>()?;
                rows
            };
            for mut child in children {
                let before = encode_record(&child)?;
                child.parent_id = None;
                upsert_region_row(connection, project_key, &child)?;
                rows.push(ChangeRow {
                    kind: EntityKind::Region,
                    id: child.id.clone(),
                    before: Some(before),
                    after: Some(encode_record(&child)?),
                });
            }

            let links = {
                let mut statement = connection.prepare(
                    "SELECT * FROM workspace_links
                     WHERE project_key = ?1 AND region_id = ?2 ORDER BY id",
                )?;
                let rows = statement
                    .query_map(params![project_key, id], link_from_row)?
                    .collect::<Result<Vec<_>, _>>()?;
                rows
            };
            for mut link in links {
                let before = encode_record(&link)?;
                link.region_id = None;
                upsert_link_row(connection, project_key, &link)?;
                rows.push(ChangeRow {
                    kind: EntityKind::Link,
                    id: link.id.clone(),
                    before: Some(before),
                    after: Some(encode_record(&link)?),
                });
            }

            let evidence = {
                let mut statement = connection.prepare(
                    "SELECT * FROM workspace_evidence
                     WHERE project_key = ?1 AND region_id = ?2 ORDER BY id",
                )?;
                let rows = statement
                    .query_map(params![project_key, id], evidence_from_row)?
                    .collect::<Result<Vec<_>, _>>()?;
                rows
            };
            for mut item in evidence {
                let before = encode_record(&item)?;
                item.region_id = None;
                upsert_evidence_row(connection, project_key, &item)?;
                rows.push(ChangeRow {
                    kind: EntityKind::Evidence,
                    id: item.id.clone(),
                    before: Some(before),
                    after: Some(encode_record(&item)?),
                });
            }

            let frame_links = {
                let mut statement = connection.prepare(
                    "SELECT * FROM workspace_frame_links
                     WHERE project_key = ?1 AND (from_region_id = ?2 OR to_region_id = ?2)
                     ORDER BY id",
                )?;
                let rows = statement
                    .query_map(params![project_key, id], frame_link_from_row)?
                    .collect::<Result<Vec<_>, _>>()?;
                rows
            };
            for frame_link in frame_links {
                delete_entity(
                    connection,
                    project_key,
                    EntityKind::FrameLink,
                    &frame_link.id,
                )?;
                rows.push(ChangeRow {
                    kind: EntityKind::FrameLink,
                    id: frame_link.id.clone(),
                    before: Some(encode_record(&frame_link)?),
                    after: None,
                });
            }

            delete_entity(connection, project_key, EntityKind::Region, id)?;
            rows.push(ChangeRow {
                kind: EntityKind::Region,
                id: id.to_string(),
                before: Some(encode_record(&region)?),
                after: None,
            });
            ports::reconcile_and_commit_custom_ports(
                connection,
                project_key,
                &before_custom,
                &mut rows,
            )?;
            finish_change(connection, project_key, "remove_region", rows)
        })
    }

    pub fn upsert_code_block(
        &self,
        project_key: &str,
        expected_revision: u64,
        block: &CodeBlock,
    ) -> Result<ProjectState, WorkspaceError> {
        block.validate().map_err(WorkspaceError::Validation)?;
        self.run_write(|connection| {
            let state = require_project(connection, project_key)?;
            check_revision(&state, expected_revision)?;
            let before_custom = ports::read_custom_ports(connection, project_key)?;
            if row_exists(connection, "workspace_links", project_key, &block.id)? {
                return Err(WorkspaceError::Validation(format!(
                    "conflicting code block and link id `{}`",
                    block.id
                )));
            }
            let before = load_code_block_by_id(connection, project_key, &block.id)?;
            upsert_code_block_row(connection, project_key, block)?;
            let mut rows = vec![ChangeRow {
                kind: EntityKind::CodeBlock,
                id: block.id.clone(),
                before: before.as_ref().map(encode_record).transpose()?,
                after: Some(encode_record(block)?),
            }];
            ports::reconcile_and_commit_custom_ports(
                connection,
                project_key,
                &before_custom,
                &mut rows,
            )?;
            finish_change(connection, project_key, "upsert_code_block", rows)
        })
    }

    pub fn remove_code_block(
        &self,
        project_key: &str,
        expected_revision: u64,
        id: &str,
    ) -> Result<ProjectState, WorkspaceError> {
        self.run_write(|connection| {
            let state = require_project(connection, project_key)?;
            check_revision(&state, expected_revision)?;
            let before_custom = ports::read_custom_ports(connection, project_key)?;
            let block = load_code_block_by_id(connection, project_key, id)?
                .ok_or_else(|| WorkspaceError::NotFound(format!("code block `{id}`")))?;
            let code = &block.code;
            let linked: bool = connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM workspace_links
                 WHERE project_key=?1 AND code_path=?2 AND code_start=?3 AND code_end=?4
                 AND code_start_column IS ?5 AND code_end_column IS ?6 AND code_hash=?7)",
                params![
                    project_key,
                    code.path,
                    code.start,
                    code.end,
                    code.start_column,
                    code.end_column,
                    code.hash
                ],
                |row| row.get(0),
            )?;
            if linked {
                return Err(WorkspaceError::Validation(
                    "此代码块仍有关联，请先断开连线或解除参数配对。".into(),
                ));
            }
            delete_entity(connection, project_key, EntityKind::CodeBlock, id)?;
            let mut rows = vec![ChangeRow {
                kind: EntityKind::CodeBlock,
                id: id.to_string(),
                before: Some(encode_record(&block)?),
                after: None,
            }];
            ports::reconcile_and_commit_custom_ports(
                connection,
                project_key,
                &before_custom,
                &mut rows,
            )?;
            finish_change(connection, project_key, "remove_code_block", rows)
        })
    }

    pub fn upsert_link(
        &self,
        project_key: &str,
        expected_revision: u64,
        link: &Link,
    ) -> Result<ProjectState, WorkspaceError> {
        link.validate().map_err(WorkspaceError::Validation)?;
        self.run_write(|connection| {
            let state = require_project(connection, project_key)?;
            check_revision(&state, expected_revision)?;
            let before_custom = ports::read_custom_ports(connection, project_key)?;
            if row_exists(connection, "workspace_code_blocks", project_key, &link.id)? {
                return Err(WorkspaceError::Validation(format!(
                    "conflicting code block and link id `{}`",
                    link.id
                )));
            }
            if let Some(region_id) = &link.region_id {
                if !row_exists(connection, "workspace_regions", project_key, region_id)? {
                    return Err(WorkspaceError::Validation(format!(
                        "link `{}` references missing region `{region_id}`",
                        link.id
                    )));
                }
            }
            let association = association_identity(link);
            let existing: Option<String> = connection
                .query_row(
                    "SELECT id FROM workspace_links
                     WHERE project_key = ?1 AND association_key = ?2 AND id <> ?3 LIMIT 1",
                    params![project_key, association, link.id],
                    |row| row.get(0),
                )
                .optional()?;
            if let Some(existing_id) = existing {
                return Err(WorkspaceError::Validation(format!(
                    "duplicate association `{existing_id}`"
                )));
            }
            let before = load_link_by_id(connection, project_key, &link.id)?;
            upsert_link_row(connection, project_key, link)?;
            let mut rows = vec![ChangeRow {
                kind: EntityKind::Link,
                id: link.id.clone(),
                before: before.as_ref().map(encode_record).transpose()?,
                after: Some(encode_record(link)?),
            }];
            ports::reconcile_and_commit_custom_ports(
                connection,
                project_key,
                &before_custom,
                &mut rows,
            )?;
            finish_change(connection, project_key, "upsert_link", rows)
        })
    }

    pub fn upsert_frame_link(
        &self,
        project_key: &str,
        expected_revision: u64,
        frame_link: &FrameLink,
    ) -> Result<ProjectState, WorkspaceError> {
        self.run_write(|connection| {
            let state = require_project(connection, project_key)?;
            check_revision(&state, expected_revision)?;
            validate_frame_link(connection, project_key, frame_link)?;
            let duplicate: Option<String> = connection
                .query_row(
                    "SELECT id FROM workspace_frame_links
                     WHERE project_key = ?1 AND id <> ?2
                       AND ((from_region_id = ?3 AND to_region_id = ?4)
                         OR (from_region_id = ?4 AND to_region_id = ?3))
                     LIMIT 1",
                    params![
                        project_key,
                        frame_link.id,
                        frame_link.from_region_id,
                        frame_link.to_region_id
                    ],
                    |row| row.get(0),
                )
                .optional()?;
            if let Some(existing) = duplicate {
                return Err(WorkspaceError::Validation(format!(
                    "duplicate frame link `{existing}`"
                )));
            }
            let before = load_frame_link_by_id(connection, project_key, &frame_link.id)?;
            upsert_frame_link_row(connection, project_key, frame_link)?;
            let rows = vec![ChangeRow {
                kind: EntityKind::FrameLink,
                id: frame_link.id.clone(),
                before: before.as_ref().map(encode_record).transpose()?,
                after: Some(encode_record(frame_link)?),
            }];
            finish_change(connection, project_key, "upsert_frame_link", rows)
        })
    }

    pub fn remove_frame_link(
        &self,
        project_key: &str,
        expected_revision: u64,
        id: &str,
    ) -> Result<ProjectState, WorkspaceError> {
        self.run_write(|connection| {
            let state = require_project(connection, project_key)?;
            check_revision(&state, expected_revision)?;
            let frame_link = load_frame_link_by_id(connection, project_key, id)?
                .ok_or_else(|| WorkspaceError::NotFound(format!("frame link `{id}`")))?;
            delete_entity(connection, project_key, EntityKind::FrameLink, id)?;
            let rows = vec![ChangeRow {
                kind: EntityKind::FrameLink,
                id: id.to_string(),
                before: Some(encode_record(&frame_link)?),
                after: None,
            }];
            finish_change(connection, project_key, "remove_frame_link", rows)
        })
    }

    /// Replace an existing link and optionally retain its old code anchor as a
    /// standalone block in the same undo group.
    pub fn rewire_link(
        &self,
        project_key: &str,
        expected_revision: u64,
        link: &Link,
        detached_code_block: Option<&CodeBlock>,
    ) -> Result<ProjectState, WorkspaceError> {
        self.rewire_link_with_state(project_key, expected_revision, link, detached_code_block)
            .map(|(state, _)| state)
    }

    pub fn rewire_link_with_state(
        &self,
        project_key: &str,
        expected_revision: u64,
        link: &Link,
        detached_code_block: Option<&CodeBlock>,
    ) -> Result<(ProjectState, CustomPortsState), WorkspaceError> {
        self.rewire_link_inner(
            project_key,
            expected_revision,
            link,
            detached_code_block,
            None,
            || Ok(()),
        )
    }

    // debt: 参数聚合成结构体重构前先让门禁变绿。
    #[allow(clippy::too_many_arguments)]
    pub fn rewire_link_with_ports(
        &self,
        project_key: &str,
        expected_revision: u64,
        link: &Link,
        detached_code_block: Option<&CodeBlock>,
        paper_port: Option<&str>,
        code_port: Option<&str>,
        check_files: impl FnOnce() -> Result<(), WorkspaceError>,
    ) -> Result<(ProjectState, CustomPortsState), WorkspaceError> {
        self.rewire_link_inner(
            project_key,
            expected_revision,
            link,
            detached_code_block,
            Some((paper_port, code_port)),
            check_files,
        )
    }

    fn rewire_link_inner(
        &self,
        project_key: &str,
        expected_revision: u64,
        link: &Link,
        detached_code_block: Option<&CodeBlock>,
        selection: Option<(Option<&str>, Option<&str>)>,
        check_files: impl FnOnce() -> Result<(), WorkspaceError>,
    ) -> Result<(ProjectState, CustomPortsState), WorkspaceError> {
        link.validate().map_err(WorkspaceError::Validation)?;
        if let Some(block) = detached_code_block {
            block.validate().map_err(WorkspaceError::Validation)?;
        }
        self.run_write(|connection| {
            let state = require_project(connection, project_key)?;
            check_revision(&state, expected_revision)?;
            check_files()?;
            let before_custom = ports::read_custom_ports(connection, project_key)?;
            if row_exists(connection, "workspace_code_blocks", project_key, &link.id)? {
                return Err(WorkspaceError::Validation(format!(
                    "conflicting code block and link id `{}`",
                    link.id
                )));
            }
            if let Some(region_id) = &link.region_id {
                if !row_exists(connection, "workspace_regions", project_key, region_id)? {
                    return Err(WorkspaceError::Validation(format!(
                        "link `{}` references missing region `{region_id}`",
                        link.id
                    )));
                }
            }
            let association = association_identity(link);
            let existing: Option<String> = connection
                .query_row(
                    "SELECT id FROM workspace_links
                     WHERE project_key = ?1 AND association_key = ?2 AND id <> ?3 LIMIT 1",
                    params![project_key, association, link.id],
                    |row| row.get(0),
                )
                .optional()?;
            if let Some(existing_id) = existing {
                return Err(WorkspaceError::Validation(format!(
                    "duplicate association `{existing_id}`"
                )));
            }
            let before_link = load_link_by_id(connection, project_key, &link.id)?
                .ok_or_else(|| WorkspaceError::NotFound(format!("link `{}`", link.id)))?;
            if let Some(block) = detached_code_block {
                if row_exists(connection, "workspace_links", project_key, &block.id)? {
                    return Err(WorkspaceError::Validation(format!(
                        "conflicting code block and link id `{}`",
                        block.id
                    )));
                }
                if load_code_block_by_id(connection, project_key, &block.id)?.is_some() {
                    return Err(WorkspaceError::Validation(format!(
                        "code block `{}` already exists",
                        block.id
                    )));
                }
            }
            let mut rows = Vec::with_capacity(1 + usize::from(detached_code_block.is_some()));
            upsert_link_row(connection, project_key, link)?;
            rows.push(ChangeRow {
                kind: EntityKind::Link,
                id: link.id.clone(),
                before: Some(encode_record(&before_link)?),
                after: Some(encode_record(link)?),
            });
            if let Some(block) = detached_code_block {
                upsert_code_block_row(connection, project_key, block)?;
                rows.push(ChangeRow {
                    kind: EntityKind::CodeBlock,
                    id: block.id.clone(),
                    before: None,
                    after: Some(encode_record(block)?),
                });
            }
            let after_custom = match selection {
                Some((paper_port, code_port)) => Database::apply_explicit_binding(
                    connection,
                    project_key,
                    &before_custom,
                    link,
                    paper_port,
                    code_port,
                    &mut rows,
                )?,
                None => ports::reconcile_and_commit_custom_ports(
                    connection,
                    project_key,
                    &before_custom,
                    &mut rows,
                )?,
            };
            let state = finish_change(connection, project_key, "rewire_link", rows)?;
            Ok((state, after_custom))
        })
    }

    pub fn remove_link(
        &self,
        project_key: &str,
        expected_revision: u64,
        id: &str,
    ) -> Result<ProjectState, WorkspaceError> {
        self.run_write(|connection| {
            let state = require_project(connection, project_key)?;
            check_revision(&state, expected_revision)?;
            let before_custom = ports::read_custom_ports(connection, project_key)?;
            let link = load_link_by_id(connection, project_key, id)?
                .ok_or_else(|| WorkspaceError::NotFound(format!("link `{id}`")))?;
            let mut rows = Vec::new();
            let evidence = {
                let mut statement = connection.prepare(
                    "SELECT * FROM workspace_evidence
                     WHERE project_key = ?1 AND link_id = ?2 ORDER BY id",
                )?;
                let rows = statement
                    .query_map(params![project_key, id], evidence_from_row)?
                    .collect::<Result<Vec<_>, _>>()?;
                rows
            };
            for mut item in evidence {
                let before = encode_record(&item)?;
                item.link_id = None;
                upsert_evidence_row(connection, project_key, &item)?;
                rows.push(ChangeRow {
                    kind: EntityKind::Evidence,
                    id: item.id.clone(),
                    before: Some(before),
                    after: Some(encode_record(&item)?),
                });
            }
            delete_entity(connection, project_key, EntityKind::Link, id)?;
            rows.push(ChangeRow {
                kind: EntityKind::Link,
                id: id.to_string(),
                before: Some(encode_record(&link)?),
                after: None,
            });
            ports::reconcile_and_commit_custom_ports(
                connection,
                project_key,
                &before_custom,
                &mut rows,
            )?;
            finish_change(connection, project_key, "remove_link", rows)
        })
    }

    pub fn upsert_evidence(
        &self,
        project_key: &str,
        expected_revision: u64,
        evidence: &Evidence,
    ) -> Result<ProjectState, WorkspaceError> {
        evidence.validate().map_err(WorkspaceError::Validation)?;
        self.run_write(|connection| {
            let state = require_project(connection, project_key)?;
            check_revision(&state, expected_revision)?;
            if let Some(link_id) = &evidence.link_id {
                if !row_exists(connection, "workspace_links", project_key, link_id)? {
                    return Err(WorkspaceError::Validation(format!(
                        "evidence `{}` references missing link `{link_id}`",
                        evidence.id
                    )));
                }
            }
            if let Some(region_id) = &evidence.region_id {
                if !row_exists(connection, "workspace_regions", project_key, region_id)? {
                    return Err(WorkspaceError::Validation(format!(
                        "evidence `{}` references missing region `{region_id}`",
                        evidence.id
                    )));
                }
            }
            let before = load_evidence_by_id(connection, project_key, &evidence.id)?;
            upsert_evidence_row(connection, project_key, evidence)?;
            let rows = vec![ChangeRow {
                kind: EntityKind::Evidence,
                id: evidence.id.clone(),
                before: before.as_ref().map(encode_record).transpose()?,
                after: Some(encode_record(evidence)?),
            }];
            finish_change(connection, project_key, "upsert_evidence", rows)
        })
    }

    pub fn remove_evidence(
        &self,
        project_key: &str,
        expected_revision: u64,
        id: &str,
    ) -> Result<ProjectState, WorkspaceError> {
        self.run_write(|connection| {
            let state = require_project(connection, project_key)?;
            check_revision(&state, expected_revision)?;
            let item = load_evidence_by_id(connection, project_key, id)?
                .ok_or_else(|| WorkspaceError::NotFound(format!("evidence `{id}`")))?;
            delete_entity(connection, project_key, EntityKind::Evidence, id)?;
            let rows = vec![ChangeRow {
                kind: EntityKind::Evidence,
                id: id.to_string(),
                before: Some(encode_record(&item)?),
                after: None,
            }];
            finish_change(connection, project_key, "remove_evidence", rows)
        })
    }

    pub fn undo(
        &self,
        project_key: &str,
        expected_revision: u64,
    ) -> Result<ProjectState, WorkspaceError> {
        self.undo_with_history(project_key, expected_revision)
            .map(|entry| entry.state)
    }

    pub fn undo_with_history(
        &self,
        project_key: &str,
        expected_revision: u64,
    ) -> Result<HistoryEntry, WorkspaceError> {
        self.undo_with_changes(project_key, expected_revision)
            .map(|(entry, _)| entry)
    }

    pub fn redo(
        &self,
        project_key: &str,
        expected_revision: u64,
    ) -> Result<ProjectState, WorkspaceError> {
        self.redo_with_history(project_key, expected_revision)
            .map(|entry| entry.state)
    }

    pub fn redo_with_history(
        &self,
        project_key: &str,
        expected_revision: u64,
    ) -> Result<HistoryEntry, WorkspaceError> {
        self.redo_with_changes(project_key, expected_revision)
            .map(|(entry, _)| entry)
    }

    pub fn import_links_yaml(
        &self,
        project_key: &str,
        expected_revision: Option<u64>,
    ) -> Result<YamlImportResult, WorkspaceError> {
        let state = require_project(
            &self.connect().map_err(WorkspaceError::Database)?,
            project_key,
        )?;
        let root = PathBuf::from(&state.canonical_root);
        let read = read_yaml_file(&root)?;
        let file = read.file;
        self.run_write(|connection| {
            let state = require_project(connection, project_key)?;
            if let Some(expected) = expected_revision {
                check_revision(&state, expected)?;
            }
            if expected_revision.is_none() && state.loaded {
                return Err(WorkspaceError::Validation(
                    "项目已有本机关联，请确认后再导入。".into(),
                ));
            }
            // Only the first open of an uninitialized project can start from
            // an absent interchange file. Re-check inside the write transaction.
            if read.hash.is_none() && expected_revision.is_some() {
                return Err(WorkspaceError::Validation(
                    "未找到 theory/links.yaml，数据库中的关联和撤销记录已保留。".into(),
                ));
            }
            if read.hash.is_some() {
                write_all_records(connection, project_key, &file)?;
                clear_changes(connection, project_key)?;
            }
            connection.execute(
                "UPDATE workspace_projects
                 SET loaded = 1, registry_revision = ?2, registry_schema = ?3,
                     last_import_hash = ?4, last_export_hash = ?4,
                     last_imported_at = CASE WHEN ?4 IS NOT NULL THEN ?5 END, updated_at = ?5
                 WHERE project_key = ?1",
                params![
                    project_key,
                    (state.registry_revision + 1) as i64,
                    file.canonical_schema(),
                    read.hash,
                    now_ms()
                ],
            )?;
            let updated = require_project(connection, project_key)?;
            Ok(YamlImportResult {
                state: updated,
                warnings: read.warnings,
                skipped_records: read.skipped,
                imported_hash: read.hash,
            })
        })
    }

    pub fn export_links_yaml(
        &self,
        project_key: &str,
        expected_revision: Option<u64>,
    ) -> Result<YamlExportResult, WorkspaceError> {
        let loaded = self.load_registry(project_key)?;
        if let Some(expected) = expected_revision {
            check_revision(&loaded.state, expected)?;
        }
        let state = loaded.state;
        let root = PathBuf::from(&state.canonical_root);
        let target = inspect_yaml_target(&root)?;
        let expected_disk = state
            .last_export_hash
            .as_deref()
            .or(state.last_import_hash.as_deref());
        match (target.exists, expected_disk) {
            (true, Some(expected)) if target.hash.as_deref() != Some(expected) => {
                return Err(conflict(
                    "file-changed",
                    "theory/links.yaml changed outside Heron; reload before saving",
                    Some(expected.to_string()),
                    target.hash,
                ));
            }
            (true, None) => {
                return Err(conflict(
                    "file-exists",
                    "theory/links.yaml already exists; import it before saving",
                    None,
                    target.hash,
                ));
            }
            (false, Some(expected)) => {
                return Err(conflict(
                    "file-removed",
                    "theory/links.yaml was removed outside Heron",
                    Some(expected.to_string()),
                    None,
                ));
            }
            _ => {}
        }

        let mut preserve_drawing = false;
        if let Some(bytes) = &target.bytes {
            let text = std::str::from_utf8(bytes).map_err(|_| {
                WorkspaceError::Validation("theory/links.yaml 不是有效的 UTF-8 文件。".into())
            })?;
            match parse_links(text) {
                Ok(previous) => {
                    preserve_drawing = previous.schema < DRAWING_SCHEMA
                        && loaded.file.canonical_schema() == DRAWING_SCHEMA;
                }
                Err(error) => {
                    let detail = match parse_links_lenient(text) {
                        Ok((_, warnings, _)) => warnings.into_iter().next().unwrap_or(error),
                        Err(detail) => detail,
                    };
                    return Err(WorkspaceError::Validation(format!(
                        "无法保存。请修复无效记录并重新读取。{detail}"
                    )));
                }
            }
        }

        let text = links_yaml(&loaded.file).map_err(WorkspaceError::Validation)?;
        if text.len() as u64 > MAX_LINKS_BYTES {
            return Err(WorkspaceError::Validation(format!(
                "关联文件超过 1 MiB 上限（当前 {} 字节），未保存；请减少笔记或代码片段后重试。",
                text.len()
            )));
        }
        let backed_up = match &target.bytes {
            Some(bytes) => Some(backup_yaml_bytes(self.path(), project_key, bytes)?),
            None => None,
        };
        let theory = root.join("theory");
        if preserve_drawing {
            if let Some(bytes) = &target.bytes {
                preserve_before_drawing(&theory, bytes)?;
            }
        }
        let recheck = inspect_yaml_target(&root)?;
        if recheck.hash != target.hash {
            return Err(conflict(
                "file-changed",
                "theory/links.yaml changed outside Heron; reload before saving",
                target.hash,
                recheck.hash,
            ));
        }
        fs::create_dir_all(&theory)?;
        let resolved_theory = fs::canonicalize(&theory)?;
        if !resolved_theory.starts_with(&root) {
            return Err(WorkspaceError::Validation(
                "theory/ does not stay inside the project".into(),
            ));
        }
        let path = resolved_theory.join("links.yaml");
        write_atomic(&path, &text)?;
        let written = fs::read(&path)?;
        if written != text.as_bytes() {
            return Err(WorkspaceError::Io(
                "theory/links.yaml did not read back as written".into(),
            ));
        }
        let new_hash = hash_bytes(&written);
        let updated = self.run_write(|connection| {
            let current = require_project(connection, project_key)?;
            if let Some(expected) = expected_revision {
                check_revision(&current, expected)?;
            }
            connection.execute(
                "UPDATE workspace_projects
                 SET last_export_hash = ?2, last_exported_at = ?3, updated_at = ?3
                 WHERE project_key = ?1",
                params![project_key, new_hash, now_ms()],
            )?;
            require_project(connection, project_key)
        })?;
        Ok(YamlExportResult {
            state: updated,
            path,
            hash: new_hash,
            backed_up,
            bytes_written: text.len(),
        })
    }
}

fn finish_change(
    connection: &Connection,
    project_key: &str,
    label: &str,
    rows: Vec<ChangeRow>,
) -> Result<ProjectState, WorkspaceError> {
    delete_unapplied_changes(connection, project_key)?;
    connection.execute(
        "INSERT INTO workspace_changes (project_key, applied, label, created_at)
         VALUES (?1, 1, ?2, ?3)",
        params![project_key, label, now_ms()],
    )?;
    let change_id = connection.last_insert_rowid();
    for (index, row) in rows.iter().enumerate() {
        connection.execute(
            "INSERT INTO workspace_change_rows
                (change_id, seq, entity_kind, entity_id, before_json, after_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                change_id,
                index as i64,
                row.kind.as_str(),
                row.id,
                row.before,
                row.after
            ],
        )?;
    }
    bump_revision(connection, project_key)
}

fn bump_revision(
    connection: &Connection,
    project_key: &str,
) -> Result<ProjectState, WorkspaceError> {
    connection.execute(
        "UPDATE workspace_projects
         SET registry_schema = CASE
                 WHEN registry_schema = ?6 THEN ?6
                 WHEN EXISTS (SELECT 1 FROM workspace_frame_links WHERE project_key = ?1) THEN ?6
                 WHEN registry_schema = ?5 THEN ?5
                 WHEN frame_ports <> '[]' OR port_bindings <> '[]' THEN ?5
                 WHEN registry_schema = ?3 THEN ?3
                 WHEN EXISTS (SELECT 1 FROM workspace_code_blocks WHERE project_key = ?1)
                   OR EXISTS (SELECT 1 FROM workspace_regions
                              WHERE project_key = ?1 AND area_page IS NOT NULL)
                 THEN ?3
                 ELSE ?4
             END,
             registry_revision = registry_revision + 1,
             updated_at = ?2
         WHERE project_key = ?1",
        params![
            project_key,
            now_ms(),
            DRAWING_SCHEMA as i64,
            LINKS_SCHEMA as i64,
            CUSTOM_PORTS_SCHEMA as i64,
            FRAME_LINKS_SCHEMA as i64
        ],
    )?;
    require_project(connection, project_key)
}

fn delete_unapplied_changes(
    connection: &Connection,
    project_key: &str,
) -> Result<(), WorkspaceError> {
    connection.execute(
        "DELETE FROM workspace_change_rows
         WHERE change_id IN (
             SELECT change_id FROM workspace_changes
             WHERE project_key = ?1 AND applied = 0
         )",
        params![project_key],
    )?;
    connection.execute(
        "DELETE FROM workspace_changes WHERE project_key = ?1 AND applied = 0",
        params![project_key],
    )?;
    Ok(())
}

fn clear_changes(connection: &Connection, project_key: &str) -> Result<(), WorkspaceError> {
    connection.execute(
        "DELETE FROM workspace_change_rows
         WHERE change_id IN (SELECT change_id FROM workspace_changes WHERE project_key = ?1)",
        params![project_key],
    )?;
    connection.execute(
        "DELETE FROM workspace_changes WHERE project_key = ?1",
        params![project_key],
    )?;
    Ok(())
}

fn delete_entity(
    connection: &Connection,
    project_key: &str,
    kind: EntityKind,
    id: &str,
) -> Result<(), WorkspaceError> {
    let table = match kind {
        EntityKind::Region => "workspace_regions",
        EntityKind::CodeBlock => "workspace_code_blocks",
        EntityKind::Link => "workspace_links",
        EntityKind::Evidence => "workspace_evidence",
        EntityKind::Sticky => "workspace_stickies",
        EntityKind::PdfAnnotation => "workspace_pdf_annotations",
        EntityKind::FrameLink => "workspace_frame_links",
        EntityKind::MarginPosition => {
            let (document_path, note_key) = decode_margin_position_entity_id(id)?;
            return delete_margin_position_row(connection, project_key, &document_path, &note_key);
        }
        EntityKind::CustomPorts => {
            connection.execute(
                "UPDATE workspace_projects
                 SET frame_ports = '[]', port_bindings = '[]'
                 WHERE project_key = ?1",
                params![project_key],
            )?;
            return Ok(());
        }
    };
    connection.execute(
        &format!("DELETE FROM {table} WHERE project_key = ?1 AND id = ?2"),
        params![project_key, id],
    )?;
    Ok(())
}

fn row_exists(
    connection: &Connection,
    table: &str,
    project_key: &str,
    id: &str,
) -> Result<bool, WorkspaceError> {
    let exists: i64 = connection.query_row(
        &format!("SELECT EXISTS(SELECT 1 FROM {table} WHERE project_key = ?1 AND id = ?2)"),
        params![project_key, id],
        |row| row.get(0),
    )?;
    Ok(exists != 0)
}

fn validate_region_parent(
    connection: &Connection,
    project_key: &str,
    region: &Region,
) -> Result<(), WorkspaceError> {
    let Some(parent_id) = &region.parent_id else {
        return Ok(());
    };
    if parent_id == &region.id {
        return Err(WorkspaceError::Validation(format!(
            "region `{}` cannot be its own parent",
            region.id
        )));
    }
    if !row_exists(connection, "workspace_regions", project_key, parent_id)? {
        return Err(WorkspaceError::Validation(format!(
            "region `{}` references missing parent `{parent_id}`",
            region.id
        )));
    }
    let cycle: i64 = connection.query_row(
        "WITH RECURSIVE chain(id) AS (
             SELECT ?2
             UNION
             SELECT region.parent_id FROM workspace_regions region
             JOIN chain ON region.id = chain.id
             WHERE region.project_key = ?1 AND region.parent_id IS NOT NULL
         )
         SELECT EXISTS(SELECT 1 FROM chain WHERE id = ?3)",
        params![project_key, parent_id, region.id],
        |row| row.get(0),
    )?;
    if cycle != 0 {
        return Err(WorkspaceError::Validation(format!(
            "region `{}` has a parent cycle",
            region.id
        )));
    }
    Ok(())
}

fn write_all_records(
    connection: &Connection,
    project_key: &str,
    file: &LinksFile,
) -> Result<(), WorkspaceError> {
    for table in [
        "workspace_regions",
        "workspace_code_blocks",
        "workspace_links",
        "workspace_evidence",
        "workspace_frame_links",
    ] {
        connection.execute(
            &format!("DELETE FROM {table} WHERE project_key = ?1"),
            params![project_key],
        )?;
    }
    for region in &file.regions {
        upsert_region_row(connection, project_key, region)?;
    }
    for block in &file.code_blocks {
        upsert_code_block_row(connection, project_key, block)?;
    }
    for link in &file.links {
        upsert_link_row(connection, project_key, link)?;
    }
    for evidence in &file.evidence {
        upsert_evidence_row(connection, project_key, evidence)?;
    }
    for frame_link in &file.frame_links {
        upsert_frame_link_row(connection, project_key, frame_link)?;
    }
    let custom_ports = CustomPortsState {
        frame_ports: file.frame_ports.clone(),
        port_bindings: file.port_bindings.clone(),
    };
    ports::write_custom_ports(connection, project_key, &custom_ports)?;
    Ok(())
}

fn region_kind_text(kind: RegionKind) -> &'static str {
    match kind {
        RegionKind::Assumption => "assumption",
        RegionKind::Definition => "definition",
        RegionKind::Derivation => "derivation",
        RegionKind::Objective => "objective",
        RegionKind::Algorithm => "algorithm",
        RegionKind::Experiment => "experiment",
        RegionKind::Caveat => "caveat",
        RegionKind::Other => "other",
    }
}

fn region_kind_from(value: &str) -> rusqlite::Result<RegionKind> {
    match value {
        "assumption" => Ok(RegionKind::Assumption),
        "definition" => Ok(RegionKind::Definition),
        "derivation" => Ok(RegionKind::Derivation),
        "objective" => Ok(RegionKind::Objective),
        "algorithm" => Ok(RegionKind::Algorithm),
        "experiment" => Ok(RegionKind::Experiment),
        "caveat" => Ok(RegionKind::Caveat),
        "other" => Ok(RegionKind::Other),
        other => Err(invalid_enum("region kind", other)),
    }
}

fn role_text(role: Role) -> &'static str {
    match role {
        Role::Implements => "implements",
        Role::Assumes => "assumes",
        Role::Validates => "validates",
        Role::Caveat => "caveat",
        Role::Reference => "reference",
    }
}

fn role_from(value: &str) -> rusqlite::Result<Role> {
    match value {
        "implements" => Ok(Role::Implements),
        "assumes" => Ok(Role::Assumes),
        "validates" => Ok(Role::Validates),
        "caveat" => Ok(Role::Caveat),
        "reference" => Ok(Role::Reference),
        other => Err(invalid_enum("link role", other)),
    }
}

fn source_text(source: Source) -> &'static str {
    match source {
        Source::User => "user",
        Source::Agent => "agent",
        Source::Import => "import",
    }
}

fn source_from(value: &str) -> rusqlite::Result<Source> {
    match value {
        "user" => Ok(Source::User),
        "agent" => Ok(Source::Agent),
        "import" => Ok(Source::Import),
        other => Err(invalid_enum("source", other)),
    }
}

fn review_text(review: Review) -> &'static str {
    match review {
        Review::Draft => "draft",
        Review::Confirmed => "confirmed",
    }
}

fn review_from(value: &str) -> rusqlite::Result<Review> {
    match value {
        "draft" => Ok(Review::Draft),
        "confirmed" => Ok(Review::Confirmed),
        other => Err(invalid_enum("review", other)),
    }
}

fn invalid_enum(field: &str, value: &str) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(
        0,
        rusqlite::types::Type::Text,
        Box::new(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("invalid {field} `{value}`"),
        )),
    )
}

fn json_column<T: serde::de::DeserializeOwned>(text: &str) -> rusqlite::Result<T> {
    serde_json::from_str(text).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(error))
    })
}

fn region_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Region> {
    let heading_json: String = row.get("theory_heading")?;
    let area = match (
        row.get::<_, Option<i64>>("area_page")?,
        row.get::<_, Option<i64>>("area_left")?,
        row.get::<_, Option<i64>>("area_top")?,
        row.get::<_, Option<i64>>("area_right")?,
        row.get::<_, Option<i64>>("area_bottom")?,
        row.get::<_, Option<String>>("area_digest")?,
    ) {
        (Some(page), Some(left), Some(top), Some(right), Some(bottom), Some(digest)) => {
            Some(PageArea {
                page: page as u32,
                left: left as u32,
                top: top as u32,
                right: right as u32,
                bottom: bottom as u32,
                digest,
            })
        }
        (None, None, None, None, None, None) => None,
        _ => {
            return Err(invalid_enum(
                "region area",
                "partially populated PDF area columns",
            ))
        }
    };
    Ok(Region {
        id: row.get("id")?,
        parent_id: row.get("parent_id")?,
        theory: TheoryRange {
            path: row.get("theory_path")?,
            heading: json_column(&heading_json)?,
            start: QuoteAnchor {
                text: row.get("start_text")?,
                prefix: row.get("start_prefix")?,
                suffix: row.get("start_suffix")?,
                ordinal: row.get::<_, i64>("start_ordinal")? as u32,
                hash: row.get("start_hash")?,
            },
            end: QuoteAnchor {
                text: row.get("end_text")?,
                prefix: row.get("end_prefix")?,
                suffix: row.get("end_suffix")?,
                ordinal: row.get::<_, i64>("end_ordinal")? as u32,
                hash: row.get("end_hash")?,
            },
            area,
        },
        kind: region_kind_from(&row.get::<_, String>("kind")?)?,
        label: row.get("label")?,
        summary: row.get("summary")?,
        source: source_from(&row.get::<_, String>("source")?)?,
        review: review_from(&row.get::<_, String>("review")?)?,
        muted: row.get::<_, i64>("muted")? != 0,
        color: row.get::<_, Option<i64>>("color")?.map(|value| value as u8),
        created_at: row.get("created_at")?,
        updated_at: row.get("updated_at")?,
    })
}

fn upsert_region_row(
    connection: &Connection,
    project_key: &str,
    region: &Region,
) -> Result<(), WorkspaceError> {
    let heading = serde_json::to_string(&region.theory.heading)
        .map_err(|error| WorkspaceError::Database(error.to_string()))?;
    let area = region.theory.area.as_ref();
    connection.execute(
        "INSERT INTO workspace_regions (
            project_key, id, parent_id, theory_path, theory_heading,
            start_text, start_prefix, start_suffix, start_ordinal, start_hash,
            end_text, end_prefix, end_suffix, end_ordinal, end_hash,
            area_page, area_left, area_top, area_right, area_bottom, area_digest,
            kind, label, summary, source, review, muted, color, created_at, updated_at
         ) VALUES (
            :project_key, :id, :parent_id, :theory_path, :theory_heading,
            :start_text, :start_prefix, :start_suffix, :start_ordinal, :start_hash,
            :end_text, :end_prefix, :end_suffix, :end_ordinal, :end_hash,
            :area_page, :area_left, :area_top, :area_right, :area_bottom, :area_digest,
            :kind, :label, :summary, :source, :review, :muted, :color, :created_at, :updated_at
         )
         ON CONFLICT(project_key, id) DO UPDATE SET
            parent_id = excluded.parent_id,
            theory_path = excluded.theory_path,
            theory_heading = excluded.theory_heading,
            start_text = excluded.start_text,
            start_prefix = excluded.start_prefix,
            start_suffix = excluded.start_suffix,
            start_ordinal = excluded.start_ordinal,
            start_hash = excluded.start_hash,
            end_text = excluded.end_text,
            end_prefix = excluded.end_prefix,
            end_suffix = excluded.end_suffix,
            end_ordinal = excluded.end_ordinal,
            end_hash = excluded.end_hash,
            area_page = excluded.area_page,
            area_left = excluded.area_left,
            area_top = excluded.area_top,
            area_right = excluded.area_right,
            area_bottom = excluded.area_bottom,
            area_digest = excluded.area_digest,
            kind = excluded.kind,
            label = excluded.label,
            summary = excluded.summary,
            source = excluded.source,
            review = excluded.review,
            muted = excluded.muted,
            color = excluded.color,
            created_at = excluded.created_at,
            updated_at = excluded.updated_at",
        named_params! {
            ":project_key": project_key,
            ":id": &region.id,
            ":parent_id": &region.parent_id,
            ":theory_path": &region.theory.path,
            ":theory_heading": &heading,
            ":start_text": &region.theory.start.text,
            ":start_prefix": &region.theory.start.prefix,
            ":start_suffix": &region.theory.start.suffix,
            ":start_ordinal": region.theory.start.ordinal as i64,
            ":start_hash": &region.theory.start.hash,
            ":end_text": &region.theory.end.text,
            ":end_prefix": &region.theory.end.prefix,
            ":end_suffix": &region.theory.end.suffix,
            ":end_ordinal": region.theory.end.ordinal as i64,
            ":end_hash": &region.theory.end.hash,
            ":area_page": area.map(|value| value.page as i64),
            ":area_left": area.map(|value| value.left as i64),
            ":area_top": area.map(|value| value.top as i64),
            ":area_right": area.map(|value| value.right as i64),
            ":area_bottom": area.map(|value| value.bottom as i64),
            ":area_digest": area.map(|value| value.digest.as_str()),
            ":kind": region_kind_text(region.kind),
            ":label": &region.label,
            ":summary": &region.summary,
            ":source": source_text(region.source),
            ":review": review_text(region.review),
            ":muted": if region.muted { 1i64 } else { 0i64 },
            ":color": region.color.map(i64::from),
            ":created_at": &region.created_at,
            ":updated_at": &region.updated_at,
        },
    )?;
    Ok(())
}

fn code_block_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<CodeBlock> {
    Ok(CodeBlock {
        id: row.get("id")?,
        color: row.get::<_, i64>("color")? as u8,
        code: CodeAnchor {
            path: row.get("code_path")?,
            symbol: row.get("symbol")?,
            language: row.get("language")?,
            start: row.get::<_, i64>("start_line")? as u32,
            end: row.get::<_, i64>("end_line")? as u32,
            start_column: row.get::<_, Option<i64>>("start_column")?.map(|v| v as u32),
            end_column: row.get::<_, Option<i64>>("end_column")?.map(|v| v as u32),
            snippet: row.get("snippet")?,
            hash: row.get("hash")?,
        },
    })
}

fn upsert_code_block_row(
    connection: &Connection,
    project_key: &str,
    block: &CodeBlock,
) -> Result<(), WorkspaceError> {
    connection.execute(
        "INSERT INTO workspace_code_blocks (
            project_key, id, color, code_path, symbol, language,
            start_line, end_line, start_column, end_column, snippet, hash
         ) VALUES (
            :project_key, :id, :color, :code_path, :symbol, :language,
            :start_line, :end_line, :start_column, :end_column, :snippet, :hash
         )
         ON CONFLICT(project_key, id) DO UPDATE SET
            color = excluded.color,
            code_path = excluded.code_path,
            symbol = excluded.symbol,
            language = excluded.language,
            start_line = excluded.start_line,
            end_line = excluded.end_line,
            start_column = excluded.start_column,
            end_column = excluded.end_column,
            snippet = excluded.snippet,
            hash = excluded.hash",
        named_params! {
            ":project_key": project_key,
            ":id": &block.id,
            ":color": block.color as i64,
            ":code_path": &block.code.path,
            ":symbol": &block.code.symbol,
            ":language": &block.code.language,
            ":start_line": block.code.start as i64,
            ":end_line": block.code.end as i64,
            ":start_column": block.code.start_column.map(i64::from),
            ":end_column": block.code.end_column.map(i64::from),
            ":snippet": &block.code.snippet,
            ":hash": &block.code.hash,
        },
    )?;
    Ok(())
}

fn link_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Link> {
    let heading_json: String = row.get("theory_heading")?;
    Ok(Link {
        id: row.get("id")?,
        region_id: row.get("region_id")?,
        role: role_from(&row.get::<_, String>("role")?)?,
        theory: TheoryAnchor {
            path: row.get("theory_path")?,
            heading: json_column(&heading_json)?,
            quote: QuoteAnchor {
                text: row.get("theory_text")?,
                prefix: row.get("theory_prefix")?,
                suffix: row.get("theory_suffix")?,
                ordinal: row.get::<_, i64>("theory_ordinal")? as u32,
                hash: row.get("theory_hash")?,
            },
        },
        code: CodeAnchor {
            path: row.get("code_path")?,
            symbol: row.get("code_symbol")?,
            language: row.get("code_language")?,
            start: row.get::<_, i64>("code_start")? as u32,
            end: row.get::<_, i64>("code_end")? as u32,
            start_column: row
                .get::<_, Option<i64>>("code_start_column")?
                .map(|v| v as u32),
            end_column: row
                .get::<_, Option<i64>>("code_end_column")?
                .map(|v| v as u32),
            snippet: row.get("code_snippet")?,
            hash: row.get("code_hash")?,
        },
        note: row.get("note")?,
        source: source_from(&row.get::<_, String>("source")?)?,
        review: review_from(&row.get::<_, String>("review")?)?,
        muted: row.get::<_, i64>("muted")? != 0,
        created_at: row.get("created_at")?,
        updated_at: row.get("updated_at")?,
    })
}

fn upsert_link_row(
    connection: &Connection,
    project_key: &str,
    link: &Link,
) -> Result<(), WorkspaceError> {
    let heading = serde_json::to_string(&link.theory.heading)
        .map_err(|error| WorkspaceError::Database(error.to_string()))?;
    let association = association_identity(link);
    connection.execute(
        "INSERT INTO workspace_links (
            project_key, id, region_id, role, association_key,
            theory_path, theory_heading, theory_text, theory_prefix, theory_suffix,
            theory_ordinal, theory_hash,
            code_path, code_symbol, code_language, code_start, code_end,
            code_start_column, code_end_column, code_snippet, code_hash,
            note, source, review, muted, created_at, updated_at
         ) VALUES (
            :project_key, :id, :region_id, :role, :association_key,
            :theory_path, :theory_heading, :theory_text, :theory_prefix, :theory_suffix,
            :theory_ordinal, :theory_hash,
            :code_path, :code_symbol, :code_language, :code_start, :code_end,
            :code_start_column, :code_end_column, :code_snippet, :code_hash,
            :note, :source, :review, :muted, :created_at, :updated_at
         )
         ON CONFLICT(project_key, id) DO UPDATE SET
            region_id = excluded.region_id,
            role = excluded.role,
            association_key = excluded.association_key,
            theory_path = excluded.theory_path,
            theory_heading = excluded.theory_heading,
            theory_text = excluded.theory_text,
            theory_prefix = excluded.theory_prefix,
            theory_suffix = excluded.theory_suffix,
            theory_ordinal = excluded.theory_ordinal,
            theory_hash = excluded.theory_hash,
            code_path = excluded.code_path,
            code_symbol = excluded.code_symbol,
            code_language = excluded.code_language,
            code_start = excluded.code_start,
            code_end = excluded.code_end,
            code_start_column = excluded.code_start_column,
            code_end_column = excluded.code_end_column,
            code_snippet = excluded.code_snippet,
            code_hash = excluded.code_hash,
            note = excluded.note,
            source = excluded.source,
            review = excluded.review,
            muted = excluded.muted,
            created_at = excluded.created_at,
            updated_at = excluded.updated_at",
        named_params! {
            ":project_key": project_key,
            ":id": &link.id,
            ":region_id": &link.region_id,
            ":role": role_text(link.role),
            ":association_key": &association,
            ":theory_path": &link.theory.path,
            ":theory_heading": &heading,
            ":theory_text": &link.theory.quote.text,
            ":theory_prefix": &link.theory.quote.prefix,
            ":theory_suffix": &link.theory.quote.suffix,
            ":theory_ordinal": link.theory.quote.ordinal as i64,
            ":theory_hash": &link.theory.quote.hash,
            ":code_path": &link.code.path,
            ":code_symbol": &link.code.symbol,
            ":code_language": &link.code.language,
            ":code_start": link.code.start as i64,
            ":code_end": link.code.end as i64,
            ":code_start_column": link.code.start_column.map(i64::from),
            ":code_end_column": link.code.end_column.map(i64::from),
            ":code_snippet": &link.code.snippet,
            ":code_hash": &link.code.hash,
            ":note": &link.note,
            ":source": source_text(link.source),
            ":review": review_text(link.review),
            ":muted": if link.muted { 1i64 } else { 0i64 },
            ":created_at": &link.created_at,
            ":updated_at": &link.updated_at,
        },
    )?;
    Ok(())
}

fn evidence_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Evidence> {
    Ok(Evidence {
        id: row.get("id")?,
        link_id: row.get("link_id")?,
        region_id: row.get("region_id")?,
        path: row.get("path")?,
        note: row.get("note")?,
        created_at: row.get("created_at")?,
    })
}

fn upsert_evidence_row(
    connection: &Connection,
    project_key: &str,
    evidence: &Evidence,
) -> Result<(), WorkspaceError> {
    connection.execute(
        "INSERT INTO workspace_evidence
            (project_key, id, link_id, region_id, path, note, created_at)
         VALUES (:project_key, :id, :link_id, :region_id, :path, :note, :created_at)
         ON CONFLICT(project_key, id) DO UPDATE SET
            link_id = excluded.link_id,
            region_id = excluded.region_id,
            path = excluded.path,
            note = excluded.note,
            created_at = excluded.created_at",
        named_params! {
            ":project_key": project_key,
            ":id": &evidence.id,
            ":link_id": &evidence.link_id,
            ":region_id": &evidence.region_id,
            ":path": &evidence.path,
            ":note": &evidence.note,
            ":created_at": &evidence.created_at,
        },
    )?;
    Ok(())
}

fn encode_margin_position_entity_id(
    document_path: &str,
    note_key: &str,
) -> Result<String, WorkspaceError> {
    encode_record(&(document_path, note_key))
}

fn decode_margin_position_entity_id(id: &str) -> Result<(String, String), WorkspaceError> {
    serde_json::from_str::<(String, String)>(id).map_err(|error| {
        WorkspaceError::Database(format!("cannot decode margin position journal id: {error}"))
    })
}

fn margin_position_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<MarginPosition> {
    Ok(MarginPosition {
        document_path: row.get("document_path")?,
        note_key: row.get("note_key")?,
        page: row.get::<_, i64>("page")? as u32,
        x: row.get("x")?,
        y: row.get("y")?,
        width: row.get("width")?,
        height: row.get("height")?,
        inline: row.get::<_, i64>("inline")? != 0,
        updated_at: row.get("updated_at")?,
    })
}

fn load_margin_position_by_key(
    connection: &Connection,
    project_key: &str,
    document_path: &str,
    note_key: &str,
) -> Result<Option<MarginPosition>, WorkspaceError> {
    let position = connection
        .query_row(
            "SELECT document_path, note_key, page, x, y, width, height, inline, updated_at
             FROM workspace_margin_positions
             WHERE project_key = ?1 AND document_path = ?2 AND note_key = ?3",
            params![project_key, document_path, note_key],
            margin_position_from_row,
        )
        .optional()?;
    Ok(position)
}

fn delete_margin_position_row(
    connection: &Connection,
    project_key: &str,
    document_path: &str,
    note_key: &str,
) -> Result<(), WorkspaceError> {
    connection.execute(
        "DELETE FROM workspace_margin_positions
         WHERE project_key = ?1 AND document_path = ?2 AND note_key = ?3",
        params![project_key, document_path, note_key],
    )?;
    Ok(())
}

fn upsert_margin_position_row(
    connection: &Connection,
    project_key: &str,
    position: &MarginPosition,
) -> Result<(), WorkspaceError> {
    connection.execute(
        "INSERT INTO workspace_margin_positions
            (project_key, document_path, note_key, page, x, y, width, height, inline, updated_at)
         VALUES (
            :project_key, :document_path, :note_key, :page, :x, :y, :width, :height, :inline,
            :updated_at
         )
         ON CONFLICT(project_key, document_path, note_key) DO UPDATE SET
            page = excluded.page,
            x = excluded.x,
            y = excluded.y,
            width = excluded.width,
            height = excluded.height,
            inline = excluded.inline,
            updated_at = excluded.updated_at",
        named_params! {
            ":project_key": project_key,
            ":document_path": &position.document_path,
            ":note_key": &position.note_key,
            ":page": i64::from(position.page),
            ":x": i64::from(position.x),
            ":y": i64::from(position.y),
            ":width": i64::from(position.width),
            ":height": position.height.map(i64::from),
            ":inline": if position.inline { 1i64 } else { 0i64 },
            ":updated_at": position.updated_at,
        },
    )?;
    Ok(())
}

fn load_region_by_id(
    connection: &Connection,
    project_key: &str,
    id: &str,
) -> Result<Option<Region>, WorkspaceError> {
    let region = connection
        .query_row(
            "SELECT * FROM workspace_regions WHERE project_key = ?1 AND id = ?2",
            params![project_key, id],
            region_from_row,
        )
        .optional()?;
    Ok(region)
}

fn load_code_block_by_id(
    connection: &Connection,
    project_key: &str,
    id: &str,
) -> Result<Option<CodeBlock>, WorkspaceError> {
    let block = connection
        .query_row(
            "SELECT * FROM workspace_code_blocks WHERE project_key = ?1 AND id = ?2",
            params![project_key, id],
            code_block_from_row,
        )
        .optional()?;
    Ok(block)
}

fn load_link_by_id(
    connection: &Connection,
    project_key: &str,
    id: &str,
) -> Result<Option<Link>, WorkspaceError> {
    let link = connection
        .query_row(
            "SELECT * FROM workspace_links WHERE project_key = ?1 AND id = ?2",
            params![project_key, id],
            link_from_row,
        )
        .optional()?;
    Ok(link)
}

fn frame_link_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<FrameLink> {
    Ok(FrameLink {
        id: row.get("id")?,
        from_region_id: row.get("from_region_id")?,
        to_region_id: row.get("to_region_id")?,
        from_port: row.get("from_port")?,
        to_port: row.get("to_port")?,
        // 越界或超出 u8 的整数折成 u8::MAX，交给读侧 sanitize 归一为默认色并告警；
        // 不能直接 `as u8`，否则 256 会环绕成 0 被当成合法色。
        color: row
            .get::<_, Option<i64>>("color")?
            .map(|value| u8::try_from(value).unwrap_or(u8::MAX)),
        created_at: row.get("created_at")?,
        updated_at: row.get("updated_at")?,
    })
}

fn upsert_frame_link_row(
    connection: &Connection,
    project_key: &str,
    frame_link: &FrameLink,
) -> Result<(), WorkspaceError> {
    connection.execute(
        "INSERT INTO workspace_frame_links (
            project_key, id, from_region_id, to_region_id,
            from_port, to_port, color, created_at, updated_at
         ) VALUES (
            :project_key, :id, :from_region_id, :to_region_id,
            :from_port, :to_port, :color, :created_at, :updated_at
         )
         ON CONFLICT(project_key, id) DO UPDATE SET
            from_region_id = excluded.from_region_id,
            to_region_id = excluded.to_region_id,
            from_port = excluded.from_port,
            to_port = excluded.to_port,
            color = excluded.color,
            created_at = excluded.created_at,
            updated_at = excluded.updated_at",
        named_params! {
            ":project_key": project_key,
            ":id": &frame_link.id,
            ":from_region_id": &frame_link.from_region_id,
            ":to_region_id": &frame_link.to_region_id,
            ":from_port": &frame_link.from_port,
            ":to_port": &frame_link.to_port,
            ":color": frame_link.color.map(i64::from),
            ":created_at": &frame_link.created_at,
            ":updated_at": &frame_link.updated_at,
        },
    )?;
    Ok(())
}

fn load_frame_link_by_id(
    connection: &Connection,
    project_key: &str,
    id: &str,
) -> Result<Option<FrameLink>, WorkspaceError> {
    let mut frame_link = connection
        .query_row(
            "SELECT * FROM workspace_frame_links WHERE project_key = ?1 AND id = ?2",
            params![project_key, id],
            frame_link_from_row,
        )
        .optional()?;
    if let Some(frame_link) = frame_link.as_mut() {
        sanitize_frame_link_color(frame_link);
    }
    Ok(frame_link)
}

fn validate_frame_link(
    connection: &Connection,
    project_key: &str,
    frame_link: &FrameLink,
) -> Result<(), WorkspaceError> {
    if frame_link.id.is_empty() || frame_link.id.len() > 128 {
        return Err(WorkspaceError::Validation(
            "invalid frame link id".to_string(),
        ));
    }
    if !row_exists(
        connection,
        "workspace_regions",
        project_key,
        &frame_link.from_region_id,
    )? || !row_exists(
        connection,
        "workspace_regions",
        project_key,
        &frame_link.to_region_id,
    )? {
        return Err(WorkspaceError::Validation(format!(
            "frame link `{}` references a missing region",
            frame_link.id
        )));
    }
    if frame_link.from_region_id == frame_link.to_region_id {
        return Err(WorkspaceError::Validation(format!(
            "frame link `{}` connects a frame to itself",
            frame_link.id
        )));
    }
    if frame_link.color.is_some_and(|color| color > 7) {
        return Err(WorkspaceError::Validation(format!(
            "frame link `{}` color is out of range",
            frame_link.id
        )));
    }
    let ports = if frame_link.from_port.is_some() || frame_link.to_port.is_some() {
        Some(ports::read_custom_ports(connection, project_key)?)
    } else {
        None
    };
    if let Some(ports) = ports {
        for (port_id, region_id) in [
            (&frame_link.from_port, &frame_link.from_region_id),
            (&frame_link.to_port, &frame_link.to_region_id),
        ] {
            let Some(port_id) = port_id else {
                continue;
            };
            let owned = ports.frame_ports.iter().any(|set| {
                set.owner
                    == FrameOwner::Region {
                        id: region_id.clone(),
                    }
                    && set.ports.iter().any(|port| &port.id == port_id)
            });
            if !owned {
                return Err(WorkspaceError::Validation(format!(
                    "frame link `{}` port `{port_id}` does not belong to its frame",
                    frame_link.id
                )));
            }
        }
    }
    Ok(())
}

fn load_evidence_by_id(
    connection: &Connection,
    project_key: &str,
    id: &str,
) -> Result<Option<Evidence>, WorkspaceError> {
    let evidence = connection
        .query_row(
            "SELECT * FROM workspace_evidence WHERE project_key = ?1 AND id = ?2",
            params![project_key, id],
            evidence_from_row,
        )
        .optional()?;
    Ok(evidence)
}

struct YamlFileRead {
    hash: Option<String>,
    file: LinksFile,
    warnings: Vec<String>,
    skipped: u32,
}

struct YamlTarget {
    exists: bool,
    bytes: Option<Vec<u8>>,
    hash: Option<String>,
}

fn read_yaml_file(root: &Path) -> Result<YamlFileRead, WorkspaceError> {
    let target = inspect_yaml_target(root)?;
    let Some(bytes) = target.bytes else {
        return Ok(YamlFileRead {
            hash: None,
            file: LinksFile::default(),
            warnings: Vec::new(),
            skipped: 0,
        });
    };
    let text = String::from_utf8(bytes)
        .map_err(|_| WorkspaceError::Validation("theory/links.yaml is not valid UTF-8".into()))?;
    let (file, warnings, skipped) = match parse_links(&text) {
        Ok(file) => (file, Vec::new(), 0u32),
        Err(strict_error) => match parse_links_lenient(&text) {
            Ok((file, warnings, skipped)) if !warnings.is_empty() || skipped > 0 => {
                (file, warnings, skipped as u32)
            }
            Ok(_) => return Err(WorkspaceError::Validation(strict_error)),
            Err(error) => return Err(WorkspaceError::Validation(error)),
        },
    };
    Ok(YamlFileRead {
        hash: target.hash,
        file,
        warnings,
        skipped,
    })
}

fn inspect_yaml_target(root: &Path) -> Result<YamlTarget, WorkspaceError> {
    let root = fs::canonicalize(root)
        .map_err(|error| WorkspaceError::Io(format!("cannot resolve project root: {error}")))?;
    let theory = root.join("theory");
    if let Ok(metadata) = fs::symlink_metadata(&theory) {
        if metadata.file_type().is_symlink() {
            return Err(WorkspaceError::Validation(
                "theory/ does not stay inside the project".into(),
            ));
        }
        if !metadata.is_dir() {
            return Err(WorkspaceError::Validation(
                "theory is not a directory".into(),
            ));
        }
        let resolved = fs::canonicalize(&theory)?;
        if !resolved.starts_with(&root) {
            return Err(WorkspaceError::Validation(
                "theory/ does not stay inside the project".into(),
            ));
        }
    }
    let path = root.join(LINKS_PATH);
    let metadata = match fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(YamlTarget {
                exists: false,
                bytes: None,
                hash: None,
            });
        }
        Err(error) => return Err(WorkspaceError::Io(error.to_string())),
    };
    if !metadata.file_type().is_file() {
        return Err(WorkspaceError::Validation(
            "theory/links.yaml is not a regular file".into(),
        ));
    }
    if metadata.len() > MAX_LINKS_BYTES {
        return Err(WorkspaceError::Validation(
            "theory/links.yaml is larger than 1 MiB".into(),
        ));
    }
    let resolved = fs::canonicalize(&path)?;
    if !resolved.starts_with(&root) {
        return Err(WorkspaceError::Validation(
            "theory/links.yaml does not stay inside the project".into(),
        ));
    }
    let file = fs::File::open(&path)?;
    let mut bytes = Vec::new();
    file.take(MAX_LINKS_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_LINKS_BYTES {
        return Err(WorkspaceError::Validation(
            "theory/links.yaml is larger than 1 MiB".into(),
        ));
    }
    let hash = hash_bytes(&bytes);
    std::str::from_utf8(&bytes)
        .map_err(|_| WorkspaceError::Validation("theory/links.yaml is not valid UTF-8".into()))?;
    Ok(YamlTarget {
        exists: true,
        bytes: Some(bytes),
        hash: Some(hash),
    })
}

fn hash_bytes(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    format!("sha256:{:x}", hasher.finalize())
}

fn conflict(
    code: &'static str,
    message: &str,
    expected_hash: Option<String>,
    actual_hash: Option<String>,
) -> WorkspaceError {
    WorkspaceError::Conflict(WorkspaceConflict {
        code,
        message: message.to_string(),
        expected_hash,
        actual_hash,
    })
}

fn backup_yaml_bytes(
    db_path: &Path,
    project_key: &str,
    bytes: &[u8],
) -> Result<PathBuf, WorkspaceError> {
    let data_dir = db_path.parent().unwrap_or_else(|| Path::new("."));
    let directory = data_dir.join("migration-backups").join(project_key);
    fs::create_dir_all(&directory)?;
    let stamp = now_ms();
    let mut attempt = 0u32;
    loop {
        let candidate = if attempt == 0 {
            directory.join(format!("{stamp}-links.yaml"))
        } else {
            directory.join(format!("{stamp}-{attempt}-links.yaml"))
        };
        if candidate.exists() {
            attempt += 1;
            continue;
        }
        let mut temp = NamedTempFile::new_in(&directory)?;
        temp.write_all(bytes)?;
        temp.as_file().sync_all()?;
        match temp.persist_noclobber(&candidate) {
            Ok(_) => return Ok(candidate),
            Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => {
                attempt += 1;
            }
            Err(error) => {
                return Err(WorkspaceError::Io(format!(
                    "cannot back up theory/links.yaml: {}",
                    error.error
                )))
            }
        }
    }
}

fn preserve_before_drawing(theory: &Path, bytes: &[u8]) -> Result<(), WorkspaceError> {
    let fingerprint = hash_bytes(bytes);
    let backup = theory.join(format!(".links.pre-v4-{}.bak", &fingerprint[7..23]));
    let mut copy = NamedTempFile::new_in(theory)?;
    copy.write_all(bytes)?;
    copy.as_file().sync_all()?;
    match copy.persist_noclobber(&backup) {
        Ok(_) => Ok(()),
        Err(error) => {
            if let Ok(metadata) = fs::symlink_metadata(&backup) {
                if metadata.file_type().is_file()
                    && metadata.len() == bytes.len() as u64
                    && fs::read(&backup).is_ok_and(|saved| saved == bytes)
                {
                    return Ok(());
                }
            }
            Err(WorkspaceError::Io(format!(
                "cannot write {}: {}",
                backup.display(),
                error.error
            )))
        }
    }
}

fn write_atomic(path: &Path, text: &str) -> Result<(), WorkspaceError> {
    let parent = path
        .parent()
        .ok_or_else(|| WorkspaceError::Io("theory/links.yaml has no parent directory".into()))?;
    fs::create_dir_all(parent)?;
    let mut temp = NamedTempFile::new_in(parent)?;
    temp.write_all(text.as_bytes())?;
    temp.as_file().sync_all()?;
    temp.persist(path).map_err(|error| {
        let detail = format!("cannot write {}: {}", path.display(), error.error);
        if error.error.kind() == std::io::ErrorKind::PermissionDenied {
            WorkspaceError::Io(format!(
                "项目为只读，无法保存关联；请检查目录权限。{detail}"
            ))
        } else {
            WorkspaceError::Io(detail)
        }
    })?;
    Ok(())
}

/// 存储错误转成领域层的应用错误，上层用问号运算符就能直接往上抛。
impl From<WorkspaceError> for heron_domain::AppError {
    fn from(error: WorkspaceError) -> Self {
        Self::Workspace(error.into())
    }
}

#[cfg(test)]
mod tests {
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
        let missing =
            database.remove_margin_position(&project_key, 0, "theory/ddpm.md", "reg_parent");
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
                    .is_some_and(|name| {
                        name.starts_with("heron.db.pre-v3-") && name.ends_with(".bak")
                    })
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
                    .is_some_and(|name| {
                        name.starts_with("heron.db.pre-v3-") && name.ends_with(".bak")
                    })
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
                    .is_some_and(|name| {
                        name.starts_with("heron.db.pre-v4-") && name.ends_with(".bak")
                    })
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
}

