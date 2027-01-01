use std::fmt;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use heron_domain::is_safe_relative;
use heron_domain::{
    association_identity, sanitize_frame_link_color, CodeAnchor, CodeBlock, Evidence, FrameLink,
    FrameOwner, Link, LinksFile, PageArea, QuoteAnchor, Region, RegionKind, Review, Role, Source,
    TheoryAnchor, TheoryRange, CUSTOM_PORTS_SCHEMA, DRAWING_SCHEMA, FRAME_LINKS_SCHEMA, LINKS_PATH,
    LINKS_SCHEMA,
};
use heron_domain::{links_yaml, parse_links, parse_links_lenient};
use rusqlite::{params, Connection, OptionalExtension};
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

mod links;
mod migrate;
mod rows;
mod yaml;
pub(crate) use links::*;
pub(crate) use migrate::*;
pub(crate) use rows::*;
pub(crate) use yaml::*;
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
pub(crate) enum EntityKind {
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

pub(crate) struct ChangeRow {
    kind: EntityKind,
    id: String,
    before: Option<String>,
    after: Option<String>,
}

fn encode_record<T: serde::Serialize>(record: &T) -> Result<String, WorkspaceError> {
    serde_json::to_string(record)
        .map_err(|error| WorkspaceError::Database(format!("cannot encode journal record: {error}")))
}

mod database;

#[cfg(test)]
mod tests;
