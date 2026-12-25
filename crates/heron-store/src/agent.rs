use std::collections::HashSet;
use std::path::Path;

use heron_domain::paths::is_safe_relative;
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};

use crate::db::{now_ms, Database};
use crate::workspace::WorkspaceError;

/// Runtime identifiers understood by the Agent layer.
pub const AGENT_RUNTIMES: &[&str] = &[
    "acp",
    "codex",
    "codex-app-server",
    "claude",
    "opencode",
    "kimi",
    "gemini",
    "qwen",
    "copilot",
    "goose",
    "droid",
    "cline",
    "cursor",
    "pi",
];

pub const MAX_AGENT_RUN_ID_BYTES: usize = 128;
pub const MAX_AGENT_RUNTIME_BYTES: usize = 64;
pub const MAX_AGENT_PROMPT_BYTES: usize = 1024 * 1024;
pub const MAX_AGENT_MESSAGE_BYTES: usize = 1024 * 1024;
pub const MAX_AGENT_PAYLOAD_BYTES: usize = 1024 * 1024;
pub const MAX_AGENT_ERROR_BYTES: usize = 64 * 1024;
pub const MAX_AGENT_PERMISSION_TITLE_BYTES: usize = 4096;
pub const MAX_AGENT_OPTION_BYTES: usize = 1024;
pub const MAX_AGENT_FILE_PATH_BYTES: usize = 4096;
pub const MAX_AGENT_FILE_TEXT_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_AGENT_MESSAGES_PER_RUN: usize = 4096;
pub const MAX_AGENT_PERMISSIONS_PER_RUN: usize = 1024;
pub const MAX_AGENT_FILE_CHANGES_PER_RUN: usize = 2048;
pub const MAX_AGENT_PERMISSION_OPTIONS: usize = 64;
pub const MAX_AGENT_LIST_LIMIT: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentPermissionPolicy {
    Ask,
    Auto,
    #[serde(rename = "readonly")]
    ReadOnly,
}

impl AgentPermissionPolicy {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ask => "ask",
            Self::Auto => "auto",
            Self::ReadOnly => "readonly",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "ask" => Some(Self::Ask),
            "auto" => Some(Self::Auto),
            "readonly" => Some(Self::ReadOnly),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentRunStatus {
    Queued,
    Running,
    Succeeded,
    Failed,
    Canceled,
    Interrupted,
}

impl AgentRunStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
            Self::Canceled => "canceled",
            Self::Interrupted => "interrupted",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "queued" => Some(Self::Queued),
            "running" => Some(Self::Running),
            "succeeded" => Some(Self::Succeeded),
            "failed" => Some(Self::Failed),
            "canceled" => Some(Self::Canceled),
            "interrupted" => Some(Self::Interrupted),
            _ => None,
        }
    }

    pub const fn is_active(self) -> bool {
        matches!(self, Self::Queued | Self::Running)
    }

    pub const fn is_terminal(self) -> bool {
        !self.is_active()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentMessageRole {
    User,
    Assistant,
    System,
    Tool,
}

impl AgentMessageRole {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Assistant => "assistant",
            Self::System => "system",
            Self::Tool => "tool",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "user" => Some(Self::User),
            "assistant" => Some(Self::Assistant),
            "system" => Some(Self::System),
            "tool" => Some(Self::Tool),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentMessageKind {
    Text,
    Notice,
    Tool,
    Permission,
    Diff,
}

impl AgentMessageKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Notice => "notice",
            Self::Tool => "tool",
            Self::Permission => "permission",
            Self::Diff => "diff",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "text" => Some(Self::Text),
            "notice" => Some(Self::Notice),
            "tool" => Some(Self::Tool),
            "permission" => Some(Self::Permission),
            "diff" => Some(Self::Diff),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentPermissionStatus {
    Pending,
    Resolved,
    Canceled,
}

impl AgentPermissionStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Resolved => "resolved",
            Self::Canceled => "canceled",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "pending" => Some(Self::Pending),
            "resolved" => Some(Self::Resolved),
            "canceled" => Some(Self::Canceled),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentFileChangeStatus {
    Pending,
    Applied,
    Rejected,
    Failed,
}

impl AgentFileChangeStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Applied => "applied",
            Self::Rejected => "rejected",
            Self::Failed => "failed",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "pending" => Some(Self::Pending),
            "applied" => Some(Self::Applied),
            "rejected" => Some(Self::Rejected),
            "failed" => Some(Self::Failed),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewAgentRun {
    pub id: String,
    pub runtime: String,
    pub permission_policy: AgentPermissionPolicy,
    pub prompt: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentRunRecord {
    pub project_key: String,
    pub id: String,
    pub runtime: String,
    pub permission_policy: AgentPermissionPolicy,
    pub prompt: String,
    pub status: AgentRunStatus,
    pub error: Option<String>,
    pub cleanup_confirmed: bool,
    pub created_at: i64,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentFinish {
    pub status: AgentRunStatus,
    pub error: Option<String>,
    pub cleanup_confirmed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewAgentMessage {
    pub role: AgentMessageRole,
    pub kind: AgentMessageKind,
    pub text: String,
    pub payload_json: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentMessageRecord {
    pub seq: u64,
    pub role: AgentMessageRole,
    pub kind: AgentMessageKind,
    pub text: String,
    pub payload_json: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentPermissionOption {
    pub id: String,
    pub name: String,
    pub kind: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewAgentPermissionRequest {
    pub id: String,
    pub title: String,
    pub options: Vec<AgentPermissionOption>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentPermissionRequestRecord {
    pub seq: u64,
    pub id: String,
    pub title: String,
    pub options: Vec<AgentPermissionOption>,
    pub status: AgentPermissionStatus,
    pub selected_option_id: Option<String>,
    pub created_at: i64,
    pub resolved_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewAgentFileChange {
    pub id: String,
    pub path: String,
    pub old_text: Option<String>,
    pub new_text: String,
    pub status: AgentFileChangeStatus,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentFileChangeRecord {
    pub seq: u64,
    pub id: String,
    pub path: String,
    pub old_text: Option<String>,
    pub new_text: String,
    pub status: AgentFileChangeStatus,
    pub created_at: i64,
    pub applied_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentRunDetail {
    pub run: AgentRunRecord,
    pub messages: Vec<AgentMessageRecord>,
    pub permissions: Vec<AgentPermissionRequestRecord>,
    pub file_changes: Vec<AgentFileChangeRecord>,
}

const RUN_COLUMNS: &str = "project_key, id, runtime, permission_policy, prompt, status, error, \
     cleanup_confirmed, created_at, started_at, finished_at";
const MESSAGE_COLUMNS: &str = "seq, role, kind, text, payload_json, created_at";
const PERMISSION_COLUMNS: &str =
    "seq, id, title, options_json, status, selected_option_id, created_at, resolved_at";
const FILE_CHANGE_COLUMNS: &str =
    "seq, id, path, old_text, new_text, status, created_at, applied_at";

fn validation(message: impl Into<String>) -> WorkspaceError {
    WorkspaceError::Validation(message.into())
}

fn run_not_found(project_key: &str, run_id: &str) -> WorkspaceError {
    WorkspaceError::NotFound(format!(
        "agent run `{run_id}` is not registered in project `{project_key}`"
    ))
}

fn permission_not_found(project_key: &str, run_id: &str, permission_id: &str) -> WorkspaceError {
    WorkspaceError::NotFound(format!(
        "agent permission request `{permission_id}` is not registered for run `{run_id}` \
         in project `{project_key}`"
    ))
}

fn file_change_not_found(project_key: &str, run_id: &str, change_id: &str) -> WorkspaceError {
    WorkspaceError::NotFound(format!(
        "agent file change `{change_id}` is not registered for run `{run_id}` \
         in project `{project_key}`"
    ))
}

fn invalid_stored_value(kind: &str, value: &str) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(
        0,
        rusqlite::types::Type::Text,
        Box::new(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("unknown {kind} `{value}`"),
        )),
    )
}

fn stored_sequence(value: i64, label: &str) -> rusqlite::Result<u64> {
    u64::try_from(value).map_err(|_| {
        rusqlite::Error::FromSqlConversionFailure(
            0,
            rusqlite::types::Type::Integer,
            Box::new(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("{label} must be a positive integer"),
            )),
        )
    })
}

fn validate_string(
    label: &str,
    value: &str,
    max_bytes: usize,
    allow_empty: bool,
) -> Result<(), WorkspaceError> {
    if value.len() > max_bytes {
        return Err(validation(format!(
            "{label} exceeds the {max_bytes}-byte limit (got {} bytes)",
            value.len()
        )));
    }
    if value.contains('\0') {
        return Err(validation(format!("{label} must not contain NUL")));
    }
    if !allow_empty && value.trim().is_empty() {
        return Err(validation(format!("{label} must not be empty")));
    }
    Ok(())
}

fn validate_identifier(label: &str, value: &str, max_bytes: usize) -> Result<(), WorkspaceError> {
    validate_string(label, value, max_bytes, false)?;
    if value != value.trim() {
        return Err(validation(format!(
            "{label} must not have leading or trailing whitespace"
        )));
    }
    if value.chars().any(char::is_control) {
        return Err(validation(format!(
            "{label} must not contain control characters"
        )));
    }
    Ok(())
}

fn normalize_optional_text(
    label: &str,
    value: Option<&str>,
    max_bytes: usize,
) -> Result<Option<String>, WorkspaceError> {
    let Some(value) = value else {
        return Ok(None);
    };
    validate_string(label, value, max_bytes, true)?;
    if value.trim().is_empty() {
        return Ok(None);
    }
    Ok(Some(value.to_string()))
}

fn validate_relative_path(path: &str) -> Result<(), WorkspaceError> {
    validate_string("agent file path", path, MAX_AGENT_FILE_PATH_BYTES, false)?;
    let unsafe_path = !is_safe_relative(path)
        || Path::new(path).file_name().is_none()
        || path.len() >= 2 && path.as_bytes()[1] == b':'
        || path
            .split(['/', '\\'])
            .any(|part| part.is_empty() || part == "." || part == "..")
        || path.chars().any(char::is_control);
    if unsafe_path {
        return Err(validation(format!("unsafe agent file path `{path}`")));
    }
    Ok(())
}

fn encode_permission_options(options: &[AgentPermissionOption]) -> Result<String, WorkspaceError> {
    if options.is_empty() || options.len() > MAX_AGENT_PERMISSION_OPTIONS {
        return Err(validation(format!(
            "agent permission request must offer between 1 and {MAX_AGENT_PERMISSION_OPTIONS} options"
        )));
    }
    let mut ids = HashSet::with_capacity(options.len());
    for option in options {
        validate_identifier(
            "agent permission option id",
            &option.id,
            MAX_AGENT_OPTION_BYTES,
        )?;
        validate_string(
            "agent permission option name",
            &option.name,
            MAX_AGENT_OPTION_BYTES,
            false,
        )?;
        validate_identifier(
            "agent permission option kind",
            &option.kind,
            MAX_AGENT_OPTION_BYTES,
        )?;
        if !ids.insert(option.id.as_str()) {
            return Err(validation(format!(
                "agent permission option id `{}` is duplicated",
                option.id
            )));
        }
    }
    let encoded = serde_json::to_string(options)
        .map_err(|error| WorkspaceError::Database(format!("cannot encode options: {error}")))?;
    if encoded.len() > MAX_AGENT_PAYLOAD_BYTES {
        return Err(validation(format!(
            "agent permission options exceed the {MAX_AGENT_PAYLOAD_BYTES}-byte limit"
        )));
    }
    Ok(encoded)
}

fn normalize_payload(payload: Option<&str>) -> Result<Option<String>, WorkspaceError> {
    let Some(payload) = payload else {
        return Ok(None);
    };
    validate_string(
        "agent message payload",
        payload,
        MAX_AGENT_PAYLOAD_BYTES,
        false,
    )?;
    serde_json::from_str::<serde_json::Value>(payload).map_err(|error| {
        validation(format!("agent message payload must be valid JSON: {error}"))
    })?;
    Ok(Some(payload.to_string()))
}

fn run_agent_write<T>(
    database: &Database,
    action: impl FnOnce(&Connection) -> Result<T, WorkspaceError>,
) -> Result<T, WorkspaceError> {
    let guard = database
        .writer_connection()
        .map_err(WorkspaceError::Database)?;
    let connection = guard
        .as_ref()
        .ok_or_else(|| WorkspaceError::Database("database connection is read-only".to_string()))?;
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

fn require_registered_project(
    connection: &Connection,
    project_key: &str,
) -> Result<(), WorkspaceError> {
    let exists: i64 = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM workspace_projects WHERE project_key = ?1)",
        params![project_key],
        |row| row.get(0),
    )?;
    if exists == 0 {
        return Err(WorkspaceError::NotFound(format!(
            "project `{project_key}` is not registered"
        )));
    }
    Ok(())
}

fn load_agent_run(
    connection: &Connection,
    project_key: &str,
    run_id: &str,
) -> Result<Option<AgentRunRecord>, WorkspaceError> {
    let query = format!("SELECT {RUN_COLUMNS} FROM agent_runs WHERE project_key = ?1 AND id = ?2");
    connection
        .query_row(&query, params![project_key, run_id], map_agent_run)
        .optional()
        .map_err(WorkspaceError::from)
}

fn require_agent_run(
    connection: &Connection,
    project_key: &str,
    run_id: &str,
) -> Result<AgentRunRecord, WorkspaceError> {
    load_agent_run(connection, project_key, run_id)?
        .ok_or_else(|| run_not_found(project_key, run_id))
}

fn load_permission(
    connection: &Connection,
    project_key: &str,
    run_id: &str,
    permission_id: &str,
) -> Result<Option<AgentPermissionRequestRecord>, WorkspaceError> {
    let query = format!(
        "SELECT {PERMISSION_COLUMNS} FROM agent_permission_requests
         WHERE project_key = ?1 AND run_id = ?2 AND id = ?3"
    );
    connection
        .query_row(
            &query,
            params![project_key, run_id, permission_id],
            map_agent_permission,
        )
        .optional()
        .map_err(WorkspaceError::from)
}

fn load_file_change(
    connection: &Connection,
    project_key: &str,
    run_id: &str,
    change_id: &str,
) -> Result<Option<AgentFileChangeRecord>, WorkspaceError> {
    let query = format!(
        "SELECT {FILE_CHANGE_COLUMNS} FROM agent_file_changes
         WHERE project_key = ?1 AND run_id = ?2 AND id = ?3"
    );
    connection
        .query_row(
            &query,
            params![project_key, run_id, change_id],
            map_agent_file_change,
        )
        .optional()
        .map_err(WorkspaceError::from)
}

fn next_sequence(
    connection: &Connection,
    table: &str,
    project_key: &str,
    run_id: &str,
    max_count: usize,
    noun: &str,
) -> Result<i64, WorkspaceError> {
    let query = format!(
        "SELECT count(*), COALESCE(MAX(seq), 0) FROM {table}
         WHERE project_key = ?1 AND run_id = ?2"
    );
    let (count, max_seq): (i64, i64) =
        connection.query_row(&query, params![project_key, run_id], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })?;
    if count >= max_count as i64 {
        return Err(validation(format!(
            "agent run `{run_id}` reached the {noun} limit of {max_count}"
        )));
    }
    max_seq
        .checked_add(1)
        .ok_or_else(|| WorkspaceError::Database(format!("agent {noun} sequence overflow")))
}

fn map_agent_run(row: &Row<'_>) -> rusqlite::Result<AgentRunRecord> {
    let policy_text: String = row.get(3)?;
    let policy = AgentPermissionPolicy::parse(&policy_text)
        .ok_or_else(|| invalid_stored_value("agent permission policy", &policy_text))?;
    let status_text: String = row.get(5)?;
    let status = AgentRunStatus::parse(&status_text)
        .ok_or_else(|| invalid_stored_value("agent run status", &status_text))?;
    Ok(AgentRunRecord {
        project_key: row.get(0)?,
        id: row.get(1)?,
        runtime: row.get(2)?,
        permission_policy: policy,
        prompt: row.get(4)?,
        status,
        error: row.get(6)?,
        cleanup_confirmed: row.get::<_, i64>(7)? != 0,
        created_at: row.get(8)?,
        started_at: row.get(9)?,
        finished_at: row.get(10)?,
    })
}

fn map_agent_message(row: &Row<'_>) -> rusqlite::Result<AgentMessageRecord> {
    let seq = stored_sequence(row.get(0)?, "agent message sequence")?;
    let role_text: String = row.get(1)?;
    let role = AgentMessageRole::parse(&role_text)
        .ok_or_else(|| invalid_stored_value("agent message role", &role_text))?;
    let kind_text: String = row.get(2)?;
    let kind = AgentMessageKind::parse(&kind_text)
        .ok_or_else(|| invalid_stored_value("agent message kind", &kind_text))?;
    Ok(AgentMessageRecord {
        seq,
        role,
        kind,
        text: row.get(3)?,
        payload_json: row.get(4)?,
        created_at: row.get(5)?,
    })
}

fn map_agent_permission(row: &Row<'_>) -> rusqlite::Result<AgentPermissionRequestRecord> {
    let seq = stored_sequence(row.get(0)?, "agent permission sequence")?;
    let options_json: String = row.get(3)?;
    let options =
        serde_json::from_str::<Vec<AgentPermissionOption>>(&options_json).map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(
                3,
                rusqlite::types::Type::Text,
                Box::new(error),
            )
        })?;
    let status_text: String = row.get(4)?;
    let status = AgentPermissionStatus::parse(&status_text)
        .ok_or_else(|| invalid_stored_value("agent permission status", &status_text))?;
    Ok(AgentPermissionRequestRecord {
        seq,
        id: row.get(1)?,
        title: row.get(2)?,
        options,
        status,
        selected_option_id: row.get(5)?,
        created_at: row.get(6)?,
        resolved_at: row.get(7)?,
    })
}

fn map_agent_file_change(row: &Row<'_>) -> rusqlite::Result<AgentFileChangeRecord> {
    let seq = stored_sequence(row.get(0)?, "agent file change sequence")?;
    let status_text: String = row.get(5)?;
    let status = AgentFileChangeStatus::parse(&status_text)
        .ok_or_else(|| invalid_stored_value("agent file change status", &status_text))?;
    Ok(AgentFileChangeRecord {
        seq,
        id: row.get(1)?,
        path: row.get(2)?,
        old_text: row.get(3)?,
        new_text: row.get(4)?,
        status,
        created_at: row.get(6)?,
        applied_at: row.get(7)?,
    })
}

impl Database {
    pub fn create_agent_run(
        &self,
        project_key: &str,
        run: &NewAgentRun,
    ) -> Result<AgentRunRecord, WorkspaceError> {
        validate_identifier("agent run id", &run.id, MAX_AGENT_RUN_ID_BYTES)?;
        validate_identifier("agent runtime", &run.runtime, MAX_AGENT_RUNTIME_BYTES)?;
        if !AGENT_RUNTIMES.contains(&run.runtime.as_str()) {
            return Err(validation(format!(
                "unsupported agent runtime `{}`",
                run.runtime
            )));
        }
        validate_string("agent prompt", &run.prompt, MAX_AGENT_PROMPT_BYTES, false)?;
        run_agent_write(self, |connection| {
            require_registered_project(connection, project_key)?;
            let duplicate: i64 = connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM agent_runs WHERE project_key = ?1 AND id = ?2)",
                params![project_key, run.id],
                |row| row.get(0),
            )?;
            if duplicate != 0 {
                return Err(validation(format!(
                    "agent run `{}` already exists in project `{project_key}`",
                    run.id
                )));
            }
            let active: Option<String> = connection
                .query_row(
                    "SELECT id FROM agent_runs
                     WHERE project_key = ?1 AND status IN ('queued', 'running')
                     LIMIT 1",
                    params![project_key],
                    |row| row.get(0),
                )
                .optional()?;
            if let Some(active_id) = active {
                return Err(validation(format!(
                    "project `{project_key}` already has active agent run `{active_id}`"
                )));
            }
            let created_at = now_ms();
            connection.execute(
                "INSERT INTO agent_runs
                    (project_key, id, runtime, permission_policy, prompt, status, error,
                     cleanup_confirmed, created_at, started_at, finished_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, 'queued', NULL, 0, ?6, NULL, NULL)",
                params![
                    project_key,
                    run.id,
                    run.runtime,
                    run.permission_policy.as_str(),
                    run.prompt,
                    created_at
                ],
            )?;
            Ok(AgentRunRecord {
                project_key: project_key.to_string(),
                id: run.id.clone(),
                runtime: run.runtime.clone(),
                permission_policy: run.permission_policy,
                prompt: run.prompt.clone(),
                status: AgentRunStatus::Queued,
                error: None,
                cleanup_confirmed: false,
                created_at,
                started_at: None,
                finished_at: None,
            })
        })
    }

    pub fn mark_agent_run_running(
        &self,
        project_key: &str,
        run_id: &str,
    ) -> Result<AgentRunRecord, WorkspaceError> {
        run_agent_write(self, |connection| {
            require_registered_project(connection, project_key)?;
            let mut run = require_agent_run(connection, project_key, run_id)?;
            if run.status != AgentRunStatus::Queued {
                return Err(validation(format!(
                    "agent run `{run_id}` cannot start from status `{}`",
                    run.status.as_str()
                )));
            }
            let started_at = now_ms();
            connection.execute(
                "UPDATE agent_runs SET status = 'running', started_at = ?3
                 WHERE project_key = ?1 AND id = ?2",
                params![project_key, run_id, started_at],
            )?;
            run.status = AgentRunStatus::Running;
            run.started_at = Some(started_at);
            Ok(run)
        })
    }

    pub fn finish_agent_run(
        &self,
        project_key: &str,
        run_id: &str,
        finish: &AgentFinish,
    ) -> Result<AgentRunRecord, WorkspaceError> {
        if !finish.status.is_terminal() {
            return Err(validation(format!(
                "agent run `{run_id}` cannot finish with non-terminal status `{}`",
                finish.status.as_str()
            )));
        }
        let error = normalize_optional_text(
            "agent run error",
            finish.error.as_deref(),
            MAX_AGENT_ERROR_BYTES,
        )?;
        run_agent_write(self, |connection| {
            require_registered_project(connection, project_key)?;
            let mut run = require_agent_run(connection, project_key, run_id)?;
            if !run.status.is_active() {
                return Err(validation(format!(
                    "agent run `{run_id}` is already finished with status `{}`",
                    run.status.as_str()
                )));
            }
            let finished_at = now_ms();
            connection.execute(
                "UPDATE agent_runs
                 SET status = ?3, error = ?4, cleanup_confirmed = ?5, finished_at = ?6
                 WHERE project_key = ?1 AND id = ?2",
                params![
                    project_key,
                    run_id,
                    finish.status.as_str(),
                    error.as_deref(),
                    finish.cleanup_confirmed as i64,
                    finished_at
                ],
            )?;
            connection.execute(
                "UPDATE agent_permission_requests
                 SET status = 'canceled', selected_option_id = NULL, resolved_at = ?3
                 WHERE project_key = ?1 AND run_id = ?2 AND status = 'pending'",
                params![project_key, run_id, finished_at],
            )?;
            run.status = finish.status;
            run.error = error;
            run.cleanup_confirmed = finish.cleanup_confirmed;
            run.finished_at = Some(finished_at);
            Ok(run)
        })
    }

    /// Record that a previously unconfirmed process-tree cleanup has now been
    /// verified. Only terminal runs can be confirmed; repeating the call on an
    /// already confirmed terminal run is idempotent.
    pub fn confirm_agent_run_cleanup(
        &self,
        project_key: &str,
        run_id: &str,
    ) -> Result<AgentRunRecord, WorkspaceError> {
        run_agent_write(self, |connection| {
            require_registered_project(connection, project_key)?;
            let mut run = require_agent_run(connection, project_key, run_id)?;
            if !run.status.is_terminal() {
                return Err(validation(format!(
                    "agent run `{run_id}` is active and cannot confirm cleanup"
                )));
            }
            if run.cleanup_confirmed {
                return Ok(run);
            }
            let updated = connection.execute(
                "UPDATE agent_runs
                 SET cleanup_confirmed = 1
                 WHERE project_key = ?1 AND id = ?2 AND cleanup_confirmed = 0
                   AND status IN ('succeeded', 'failed', 'canceled', 'interrupted')",
                params![project_key, run_id],
            )?;
            if updated != 1 {
                return Err(WorkspaceError::Database(format!(
                    "agent run `{run_id}` cleanup confirmation did not update exactly one row"
                )));
            }
            run.cleanup_confirmed = true;
            Ok(run)
        })
    }

    /// Mark every active run for a project as interrupted.
    ///
    /// This is the startup/recovery path for a run whose process boundary is no
    /// longer alive, so cleanup is recorded as unconfirmed and pending
    /// permission requests are canceled.
    pub fn interrupt_agent_runs(
        &self,
        project_key: &str,
        reason: Option<&str>,
    ) -> Result<Vec<String>, WorkspaceError> {
        let error =
            normalize_optional_text("agent interruption reason", reason, MAX_AGENT_ERROR_BYTES)?;
        run_agent_write(self, |connection| {
            require_registered_project(connection, project_key)?;
            let active_ids = {
                let mut statement = connection.prepare(
                    "SELECT id FROM agent_runs
                     WHERE project_key = ?1 AND status IN ('queued', 'running')
                     ORDER BY rowid ASC",
                )?;
                let rows = statement.query_map(params![project_key], |row| row.get(0))?;
                rows.collect::<Result<Vec<String>, _>>()?
            };
            if active_ids.is_empty() {
                return Ok(Vec::new());
            }
            let finished_at = now_ms();
            for run_id in &active_ids {
                connection.execute(
                    "UPDATE agent_runs
                     SET status = 'interrupted', error = ?3, cleanup_confirmed = 0,
                         finished_at = ?4
                     WHERE project_key = ?1 AND id = ?2",
                    params![project_key, run_id, error.as_deref(), finished_at],
                )?;
                connection.execute(
                    "UPDATE agent_permission_requests
                     SET status = 'canceled', selected_option_id = NULL, resolved_at = ?3
                     WHERE project_key = ?1 AND run_id = ?2 AND status = 'pending'",
                    params![project_key, run_id, finished_at],
                )?;
            }
            Ok(active_ids)
        })
    }

    pub fn active_agent_run(
        &self,
        project_key: &str,
    ) -> Result<Option<AgentRunRecord>, WorkspaceError> {
        let connection = self.connect().map_err(WorkspaceError::Database)?;
        require_registered_project(&connection, project_key)?;
        let query = format!(
            "SELECT {RUN_COLUMNS} FROM agent_runs
             WHERE project_key = ?1 AND status IN ('queued', 'running')
             ORDER BY created_at DESC, rowid DESC LIMIT 1"
        );
        connection
            .query_row(&query, params![project_key], map_agent_run)
            .optional()
            .map_err(WorkspaceError::from)
    }

    /// Return the newest terminal run whose process-tree cleanup has not
    /// been confirmed. Until it is confirmed, the project must not release
    /// its lock or start another Agent session.
    pub fn unconfirmed_agent_cleanup(
        &self,
        project_key: &str,
    ) -> Result<Option<AgentRunRecord>, WorkspaceError> {
        let connection = self.connect().map_err(WorkspaceError::Database)?;
        require_registered_project(&connection, project_key)?;
        let query = format!(
            "SELECT {RUN_COLUMNS} FROM agent_runs
             WHERE project_key = ?1 AND cleanup_confirmed = 0
               AND status IN ('succeeded', 'failed', 'canceled', 'interrupted')
             ORDER BY created_at DESC, rowid DESC LIMIT 1"
        );
        connection
            .query_row(&query, params![project_key], map_agent_run)
            .optional()
            .map_err(WorkspaceError::from)
    }

    pub fn active_agent_runs(&self) -> Result<Vec<AgentRunRecord>, WorkspaceError> {
        let connection = self.connect().map_err(WorkspaceError::Database)?;
        let query = format!(
            "SELECT {RUN_COLUMNS} FROM agent_runs
             WHERE status IN ('queued', 'running')
             ORDER BY project_key ASC, created_at ASC, rowid ASC"
        );
        let mut statement = connection.prepare(&query)?;
        let rows = statement.query_map([], map_agent_run)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(WorkspaceError::from)
    }

    pub fn list_agent_runs(
        &self,
        project_key: &str,
        limit: usize,
    ) -> Result<Vec<AgentRunRecord>, WorkspaceError> {
        let connection = self.connect().map_err(WorkspaceError::Database)?;
        require_registered_project(&connection, project_key)?;
        let limit = limit.min(MAX_AGENT_LIST_LIMIT);
        if limit == 0 {
            return Ok(Vec::new());
        }
        let query = format!(
            "SELECT {RUN_COLUMNS} FROM agent_runs
             WHERE project_key = ?1
             ORDER BY created_at DESC, rowid DESC LIMIT ?2"
        );
        let mut statement = connection.prepare(&query)?;
        let rows = statement.query_map(params![project_key, limit as i64], map_agent_run)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(WorkspaceError::from)
    }

    pub fn get_agent_run(
        &self,
        project_key: &str,
        run_id: &str,
    ) -> Result<Option<AgentRunRecord>, WorkspaceError> {
        let connection = self.connect().map_err(WorkspaceError::Database)?;
        require_registered_project(&connection, project_key)?;
        load_agent_run(&connection, project_key, run_id)
    }

    pub fn agent_run_detail(
        &self,
        project_key: &str,
        run_id: &str,
    ) -> Result<Option<AgentRunDetail>, WorkspaceError> {
        let connection = self.connect().map_err(WorkspaceError::Database)?;
        connection
            .execute_batch("BEGIN")
            .map_err(|error| WorkspaceError::Database(error.to_string()))?;
        let result = (|| {
            require_registered_project(&connection, project_key)?;
            let Some(run) = load_agent_run(&connection, project_key, run_id)? else {
                return Ok(None);
            };
            let message_query = format!(
                "SELECT {MESSAGE_COLUMNS} FROM agent_messages
                 WHERE project_key = ?1 AND run_id = ?2 ORDER BY seq ASC"
            );
            let mut statement = connection.prepare(&message_query)?;
            let messages = statement
                .query_map(params![project_key, run_id], map_agent_message)?
                .collect::<Result<Vec<_>, _>>()?;
            drop(statement);
            let permission_query = format!(
                "SELECT {PERMISSION_COLUMNS} FROM agent_permission_requests
                 WHERE project_key = ?1 AND run_id = ?2 ORDER BY seq ASC"
            );
            let mut statement = connection.prepare(&permission_query)?;
            let permissions = statement
                .query_map(params![project_key, run_id], map_agent_permission)?
                .collect::<Result<Vec<_>, _>>()?;
            drop(statement);
            let change_query = format!(
                "SELECT {FILE_CHANGE_COLUMNS} FROM agent_file_changes
                 WHERE project_key = ?1 AND run_id = ?2 ORDER BY seq ASC"
            );
            let mut statement = connection.prepare(&change_query)?;
            let file_changes = statement
                .query_map(params![project_key, run_id], map_agent_file_change)?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(Some(AgentRunDetail {
                run,
                messages,
                permissions,
                file_changes,
            }))
        })();
        let _ = connection.execute_batch("ROLLBACK");
        result
    }

    pub fn append_agent_message(
        &self,
        project_key: &str,
        run_id: &str,
        message: &NewAgentMessage,
    ) -> Result<AgentMessageRecord, WorkspaceError> {
        validate_string(
            "agent message text",
            &message.text,
            MAX_AGENT_MESSAGE_BYTES,
            true,
        )?;
        let payload = normalize_payload(message.payload_json.as_deref())?;
        if message.text.trim().is_empty() && payload.is_none() {
            return Err(validation(
                "agent message must contain text or a JSON payload",
            ));
        }
        run_agent_write(self, |connection| {
            require_registered_project(connection, project_key)?;
            require_agent_run(connection, project_key, run_id)?;
            let seq = next_sequence(
                connection,
                "agent_messages",
                project_key,
                run_id,
                MAX_AGENT_MESSAGES_PER_RUN,
                "message",
            )?;
            let created_at = now_ms();
            connection.execute(
                "INSERT INTO agent_messages
                    (project_key, run_id, seq, role, kind, text, payload_json, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    project_key,
                    run_id,
                    seq,
                    message.role.as_str(),
                    message.kind.as_str(),
                    message.text,
                    payload.as_deref(),
                    created_at
                ],
            )?;
            Ok(AgentMessageRecord {
                seq: seq as u64,
                role: message.role,
                kind: message.kind,
                text: message.text.clone(),
                payload_json: payload,
                created_at,
            })
        })
    }

    pub fn record_agent_permission_request(
        &self,
        project_key: &str,
        run_id: &str,
        request: &NewAgentPermissionRequest,
    ) -> Result<AgentPermissionRequestRecord, WorkspaceError> {
        validate_identifier(
            "agent permission request id",
            &request.id,
            MAX_AGENT_RUN_ID_BYTES,
        )?;
        validate_string(
            "agent permission request title",
            &request.title,
            MAX_AGENT_PERMISSION_TITLE_BYTES,
            false,
        )?;
        let options_json = encode_permission_options(&request.options)?;
        run_agent_write(self, |connection| {
            require_registered_project(connection, project_key)?;
            let run = require_agent_run(connection, project_key, run_id)?;
            if !run.status.is_active() {
                return Err(validation(format!(
                    "agent run `{run_id}` is finished and cannot request permission"
                )));
            }
            let duplicate: i64 = connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM agent_permission_requests
                               WHERE project_key = ?1 AND run_id = ?2 AND id = ?3)",
                params![project_key, run_id, request.id],
                |row| row.get(0),
            )?;
            if duplicate != 0 {
                return Err(validation(format!(
                    "agent permission request `{}` already exists for run `{run_id}`",
                    request.id
                )));
            }
            let seq = next_sequence(
                connection,
                "agent_permission_requests",
                project_key,
                run_id,
                MAX_AGENT_PERMISSIONS_PER_RUN,
                "permission request",
            )?;
            let created_at = now_ms();
            connection.execute(
                "INSERT INTO agent_permission_requests
                    (project_key, run_id, seq, id, title, options_json, status,
                     selected_option_id, created_at, resolved_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'pending', NULL, ?7, NULL)",
                params![
                    project_key,
                    run_id,
                    seq,
                    request.id,
                    request.title,
                    options_json,
                    created_at
                ],
            )?;
            Ok(AgentPermissionRequestRecord {
                seq: seq as u64,
                id: request.id.clone(),
                title: request.title.clone(),
                options: request.options.clone(),
                status: AgentPermissionStatus::Pending,
                selected_option_id: None,
                created_at,
                resolved_at: None,
            })
        })
    }

    pub fn resolve_agent_permission(
        &self,
        project_key: &str,
        run_id: &str,
        permission_id: &str,
        option_id: &str,
    ) -> Result<AgentPermissionRequestRecord, WorkspaceError> {
        run_agent_write(self, |connection| {
            require_registered_project(connection, project_key)?;
            let mut request = load_permission(connection, project_key, run_id, permission_id)?
                .ok_or_else(|| permission_not_found(project_key, run_id, permission_id))?;
            if request.status != AgentPermissionStatus::Pending {
                return Err(validation(format!(
                    "agent permission request `{permission_id}` is already `{}`",
                    request.status.as_str()
                )));
            }
            if !request.options.iter().any(|option| option.id == option_id) {
                return Err(validation(format!(
                    "option `{option_id}` is not offered by permission request `{permission_id}`"
                )));
            }
            let resolved_at = now_ms();
            connection.execute(
                "UPDATE agent_permission_requests
                 SET status = 'resolved', selected_option_id = ?4, resolved_at = ?5
                 WHERE project_key = ?1 AND run_id = ?2 AND id = ?3",
                params![project_key, run_id, permission_id, option_id, resolved_at],
            )?;
            request.status = AgentPermissionStatus::Resolved;
            request.selected_option_id = Some(option_id.to_string());
            request.resolved_at = Some(resolved_at);
            Ok(request)
        })
    }

    pub fn cancel_agent_permission(
        &self,
        project_key: &str,
        run_id: &str,
        permission_id: &str,
    ) -> Result<AgentPermissionRequestRecord, WorkspaceError> {
        run_agent_write(self, |connection| {
            require_registered_project(connection, project_key)?;
            let mut request = load_permission(connection, project_key, run_id, permission_id)?
                .ok_or_else(|| permission_not_found(project_key, run_id, permission_id))?;
            if request.status != AgentPermissionStatus::Pending {
                return Err(validation(format!(
                    "agent permission request `{permission_id}` is already `{}`",
                    request.status.as_str()
                )));
            }
            let resolved_at = now_ms();
            connection.execute(
                "UPDATE agent_permission_requests
                 SET status = 'canceled', selected_option_id = NULL, resolved_at = ?4
                 WHERE project_key = ?1 AND run_id = ?2 AND id = ?3",
                params![project_key, run_id, permission_id, resolved_at],
            )?;
            request.status = AgentPermissionStatus::Canceled;
            request.resolved_at = Some(resolved_at);
            Ok(request)
        })
    }

    pub fn record_agent_file_change(
        &self,
        project_key: &str,
        run_id: &str,
        change: &NewAgentFileChange,
    ) -> Result<AgentFileChangeRecord, WorkspaceError> {
        validate_identifier("agent file change id", &change.id, MAX_AGENT_RUN_ID_BYTES)?;
        validate_relative_path(&change.path)?;
        if let Some(old_text) = change.old_text.as_deref() {
            validate_string(
                "agent file previous text",
                old_text,
                MAX_AGENT_FILE_TEXT_BYTES,
                true,
            )?;
        }
        validate_string(
            "agent file new text",
            &change.new_text,
            MAX_AGENT_FILE_TEXT_BYTES,
            true,
        )?;
        run_agent_write(self, |connection| {
            require_registered_project(connection, project_key)?;
            require_agent_run(connection, project_key, run_id)?;
            let duplicate: i64 = connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM agent_file_changes
                               WHERE project_key = ?1 AND run_id = ?2 AND id = ?3)",
                params![project_key, run_id, change.id],
                |row| row.get(0),
            )?;
            if duplicate != 0 {
                return Err(validation(format!(
                    "agent file change `{}` already exists for run `{run_id}`",
                    change.id
                )));
            }
            let seq = next_sequence(
                connection,
                "agent_file_changes",
                project_key,
                run_id,
                MAX_AGENT_FILE_CHANGES_PER_RUN,
                "file change",
            )?;
            let created_at = now_ms();
            let applied_at =
                (change.status == AgentFileChangeStatus::Applied).then_some(created_at);
            connection.execute(
                "INSERT INTO agent_file_changes
                    (project_key, run_id, seq, id, path, old_text, new_text, status,
                     created_at, applied_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    project_key,
                    run_id,
                    seq,
                    change.id,
                    change.path,
                    change.old_text.as_deref(),
                    change.new_text,
                    change.status.as_str(),
                    created_at,
                    applied_at
                ],
            )?;
            Ok(AgentFileChangeRecord {
                seq: seq as u64,
                id: change.id.clone(),
                path: change.path.clone(),
                old_text: change.old_text.clone(),
                new_text: change.new_text.clone(),
                status: change.status,
                created_at,
                applied_at,
            })
        })
    }

    pub fn update_agent_file_change_status(
        &self,
        project_key: &str,
        run_id: &str,
        change_id: &str,
        status: AgentFileChangeStatus,
    ) -> Result<AgentFileChangeRecord, WorkspaceError> {
        run_agent_write(self, |connection| {
            require_registered_project(connection, project_key)?;
            let mut change = load_file_change(connection, project_key, run_id, change_id)?
                .ok_or_else(|| file_change_not_found(project_key, run_id, change_id))?;
            let allowed = matches!(
                (change.status, status),
                (
                    AgentFileChangeStatus::Pending,
                    AgentFileChangeStatus::Applied
                        | AgentFileChangeStatus::Rejected
                        | AgentFileChangeStatus::Failed
                )
            );
            if !allowed {
                return Err(validation(format!(
                    "agent file change `{change_id}` cannot transition from `{}` to `{}`",
                    change.status.as_str(),
                    status.as_str()
                )));
            }
            let applied_at = (status == AgentFileChangeStatus::Applied).then(now_ms);
            connection.execute(
                "UPDATE agent_file_changes
                 SET status = ?4, applied_at = ?5
                 WHERE project_key = ?1 AND run_id = ?2 AND id = ?3",
                params![project_key, run_id, change_id, status.as_str(), applied_at],
            )?;
            change.status = status;
            change.applied_at = applied_at;
            Ok(change)
        })
    }

    pub fn clear_agent_history(&self, project_key: &str) -> Result<usize, WorkspaceError> {
        run_agent_write(self, |connection| {
            require_registered_project(connection, project_key)?;
            let active: i64 = connection.query_row(
                "SELECT count(*) FROM agent_runs
                 WHERE project_key = ?1 AND status IN ('queued', 'running')",
                params![project_key],
                |row| row.get(0),
            )?;
            if active > 0 {
                return Err(validation(format!(
                    "project `{project_key}` has an active agent run; finish it before clearing history"
                )));
            }
            let removed = connection.execute(
                "DELETE FROM agent_runs WHERE project_key = ?1",
                params![project_key],
            )?;
            Ok(removed)
        })
    }
}

#[cfg(test)]
mod tests {
    use std::fmt::Debug;
    use std::fs;
    use std::sync::{Arc, Barrier};

    use rusqlite::{params, Connection};
    use tempfile::tempdir;

    use super::*;
    use crate::workspace::WORKSPACE_SCHEMA_VERSION;

    struct Fixture {
        _temp: tempfile::TempDir,
        database: Database,
        database_path: std::path::PathBuf,
        project_a: String,
        project_b: String,
    }

    fn fixture() -> Fixture {
        let temp = tempdir().unwrap();
        let project_a_root = temp.path().join("project-a");
        let project_b_root = temp.path().join("project-b");
        fs::create_dir_all(&project_a_root).unwrap();
        fs::create_dir_all(&project_b_root).unwrap();
        let database_path = temp.path().join("data/heron.db");
        let database = Database::open(&database_path).unwrap();
        let project_a = database
            .ensure_project(&project_a_root)
            .unwrap()
            .project_key;
        let project_b = database
            .ensure_project(&project_b_root)
            .unwrap()
            .project_key;
        Fixture {
            _temp: temp,
            database,
            database_path,
            project_a,
            project_b,
        }
    }

    fn new_run(id: &str) -> NewAgentRun {
        NewAgentRun {
            id: id.to_string(),
            runtime: "codex".to_string(),
            permission_policy: AgentPermissionPolicy::Ask,
            prompt: format!("work on {id}"),
        }
    }

    fn start_run(database: &Database, project_key: &str, id: &str) -> AgentRunRecord {
        let run = database
            .create_agent_run(project_key, &new_run(id))
            .unwrap();
        database.mark_agent_run_running(project_key, id).unwrap();
        run
    }

    fn finish(status: AgentRunStatus, error: Option<&str>, cleanup_confirmed: bool) -> AgentFinish {
        AgentFinish {
            status,
            error: error.map(str::to_string),
            cleanup_confirmed,
        }
    }

    fn text_message(role: AgentMessageRole, kind: AgentMessageKind, text: &str) -> NewAgentMessage {
        NewAgentMessage {
            role,
            kind,
            text: text.to_string(),
            payload_json: None,
        }
    }

    fn permission_request(id: &str) -> NewAgentPermissionRequest {
        NewAgentPermissionRequest {
            id: id.to_string(),
            title: "Apply file change?".to_string(),
            options: vec![
                AgentPermissionOption {
                    id: "allow_once".to_string(),
                    name: "Allow once".to_string(),
                    kind: "allow_once".to_string(),
                },
                AgentPermissionOption {
                    id: "reject_once".to_string(),
                    name: "Reject once".to_string(),
                    kind: "reject_once".to_string(),
                },
            ],
        }
    }

    fn file_change(
        id: &str,
        path: &str,
        old_text: Option<&str>,
        new_text: &str,
    ) -> NewAgentFileChange {
        NewAgentFileChange {
            id: id.to_string(),
            path: path.to_string(),
            old_text: old_text.map(str::to_string),
            new_text: new_text.to_string(),
            status: AgentFileChangeStatus::Pending,
        }
    }

    fn expect_validation<T: Debug>(result: Result<T, WorkspaceError>) {
        match result {
            Err(WorkspaceError::Validation(_)) => {}
            other => panic!("expected validation error, got {other:?}"),
        }
    }

    fn expect_not_found<T: Debug>(result: Result<T, WorkspaceError>) {
        match result {
            Err(WorkspaceError::NotFound(_)) => {}
            other => panic!("expected not-found error, got {other:?}"),
        }
    }

    fn expect_database_error<T: Debug>(result: Result<T, WorkspaceError>) {
        match result {
            Err(WorkspaceError::Database(_)) => {}
            other => panic!("expected database error, got {other:?}"),
        }
    }

    fn assert_integrity(database: &Database) {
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
    fn new_database_has_empty_agent_tables_and_passes_integrity_checks() {
        let fixture = fixture();
        let connection = fixture.database.connect().unwrap();
        let tables: i64 = connection
            .query_row(
                "SELECT count(*) FROM sqlite_master
                 WHERE type = 'table' AND name LIKE 'agent_%'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(tables, 4);
        assert!(fixture.database.active_agent_runs().unwrap().is_empty());
        assert!(fixture
            .database
            .list_agent_runs(&fixture.project_a, 20)
            .unwrap()
            .is_empty());
        assert!(fixture
            .database
            .active_agent_run(&fixture.project_a)
            .unwrap()
            .is_none());
        assert!(fixture
            .database
            .agent_run_detail(&fixture.project_a, "missing")
            .unwrap()
            .is_none());
        assert_integrity(&fixture.database);
    }

    #[test]
    fn v2_database_is_backed_up_and_upgraded_to_current_workspace_schema() {
        let fixture = fixture();
        let reading = fixture
            .database
            .save_reading_position(&fixture.project_a, "theory/a.md", 7, Some(3))
            .unwrap();
        drop(fixture.database);
        {
            let connection = Connection::open(&fixture.database_path).unwrap();
            connection
                .execute_batch(
                    "DROP TABLE agent_file_changes;
                     DROP TABLE agent_permission_requests;
                     DROP TABLE agent_messages;
                     DROP TABLE agent_runs;
                     PRAGMA user_version = 2;",
                )
                .unwrap();
        }

        let database = Database::open(&fixture.database_path).unwrap();
        let connection = database.connect().unwrap();
        let version: i32 = connection
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        assert_eq!(version, WORKSPACE_SCHEMA_VERSION);
        let agent_tables: i64 = connection
            .query_row(
                "SELECT count(*) FROM sqlite_master
                 WHERE type = 'table' AND name LIKE 'agent_%'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(agent_tables, 4);
        drop(connection);
        assert_eq!(
            database.reading_state(&fixture.project_a).unwrap(),
            crate::workspace::ReadingState {
                positions: vec![reading],
                selection: None,
            }
        );
        assert!(database
            .project_state(&fixture.project_a)
            .unwrap()
            .is_some());
        assert!(database
            .list_agent_runs(&fixture.project_a, 10)
            .unwrap()
            .is_empty());
        assert_integrity(&database);

        let backup_path = fs::read_dir(fixture.database_path.parent().unwrap())
            .unwrap()
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .find(|path| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| {
                        name.starts_with("heron.db.pre-v2-") && name.ends_with(".bak")
                    })
            })
            .expect("v2 upgrade must create a pre-v2 backup");
        let backup = Connection::open(&backup_path).unwrap();
        let backup_version: i32 = backup
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        assert_eq!(backup_version, 2);
        let backup_agent_tables: i64 = backup
            .query_row(
                "SELECT count(*) FROM sqlite_master
                 WHERE type = 'table' AND name LIKE 'agent_%'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(backup_agent_tables, 0);
    }

    #[test]
    fn run_lifecycle_is_strict_and_records_finish_fields() {
        let fixture = fixture();
        let queued = fixture
            .database
            .create_agent_run(&fixture.project_a, &new_run("run-1"))
            .unwrap();
        assert_eq!(queued.status, AgentRunStatus::Queued);
        assert!(!queued.cleanup_confirmed);
        assert!(queued.started_at.is_none());
        assert!(queued.finished_at.is_none());
        assert_eq!(
            fixture
                .database
                .active_agent_run(&fixture.project_a)
                .unwrap()
                .unwrap()
                .id,
            "run-1"
        );

        expect_validation(fixture.database.finish_agent_run(
            &fixture.project_a,
            "run-1",
            &finish(AgentRunStatus::Running, None, true),
        ));
        let running = fixture
            .database
            .mark_agent_run_running(&fixture.project_a, "run-1")
            .unwrap();
        assert_eq!(running.status, AgentRunStatus::Running);
        assert!(running.started_at.is_some());
        expect_validation(
            fixture
                .database
                .mark_agent_run_running(&fixture.project_a, "run-1"),
        );

        let succeeded = fixture
            .database
            .finish_agent_run(
                &fixture.project_a,
                "run-1",
                &finish(AgentRunStatus::Succeeded, None, true),
            )
            .unwrap();
        assert_eq!(succeeded.status, AgentRunStatus::Succeeded);
        assert!(succeeded.cleanup_confirmed);
        assert!(succeeded.finished_at.is_some());
        assert!(fixture
            .database
            .active_agent_run(&fixture.project_a)
            .unwrap()
            .is_none());
        expect_validation(fixture.database.finish_agent_run(
            &fixture.project_a,
            "run-1",
            &finish(AgentRunStatus::Canceled, None, true),
        ));
        expect_validation(
            fixture
                .database
                .mark_agent_run_running(&fixture.project_a, "run-1"),
        );

        fixture
            .database
            .create_agent_run(&fixture.project_a, &new_run("run-2"))
            .unwrap();
        let failed = fixture
            .database
            .finish_agent_run(
                &fixture.project_a,
                "run-2",
                &finish(AgentRunStatus::Failed, Some("spawn failed"), false),
            )
            .unwrap();
        assert_eq!(failed.status, AgentRunStatus::Failed);
        assert_eq!(failed.error.as_deref(), Some("spawn failed"));
        assert!(!failed.cleanup_confirmed);
        assert!(failed.finished_at.is_some());
        assert_eq!(
            fixture
                .database
                .get_agent_run(&fixture.project_a, "run-2")
                .unwrap()
                .unwrap(),
            failed
        );
        expect_not_found(
            fixture
                .database
                .mark_agent_run_running(&fixture.project_a, "missing"),
        );
        expect_not_found(fixture.database.finish_agent_run(
            &fixture.project_a,
            "missing",
            &finish(AgentRunStatus::Failed, None, true),
        ));
        assert_integrity(&fixture.database);
    }

    #[test]
    fn cleanup_confirmation_updates_only_terminal_runs_and_is_idempotent() {
        let fixture = fixture();
        fixture
            .database
            .create_agent_run(&fixture.project_a, &new_run("queued"))
            .unwrap();
        expect_validation(
            fixture
                .database
                .confirm_agent_run_cleanup(&fixture.project_a, "queued"),
        );
        fixture
            .database
            .finish_agent_run(
                &fixture.project_a,
                "queued",
                &finish(AgentRunStatus::Canceled, None, true),
            )
            .unwrap();

        start_run(&fixture.database, &fixture.project_a, "running");
        expect_validation(
            fixture
                .database
                .confirm_agent_run_cleanup(&fixture.project_a, "running"),
        );
        fixture
            .database
            .finish_agent_run(
                &fixture.project_a,
                "running",
                &finish(AgentRunStatus::Failed, Some("cleanup failed"), false),
            )
            .unwrap();
        assert_eq!(
            fixture
                .database
                .unconfirmed_agent_cleanup(&fixture.project_a)
                .unwrap()
                .unwrap()
                .id,
            "running"
        );
        assert!(fixture
            .database
            .unconfirmed_agent_cleanup(&fixture.project_b)
            .unwrap()
            .is_none());
        let confirmed = fixture
            .database
            .confirm_agent_run_cleanup(&fixture.project_a, "running")
            .unwrap();
        assert!(confirmed.cleanup_confirmed);
        assert_eq!(confirmed.status, AgentRunStatus::Failed);
        assert_eq!(confirmed.error.as_deref(), Some("cleanup failed"));
        let detail = fixture
            .database
            .agent_run_detail(&fixture.project_a, "running")
            .unwrap()
            .unwrap();
        assert_eq!(detail.run, confirmed);
        assert!(fixture
            .database
            .unconfirmed_agent_cleanup(&fixture.project_a)
            .unwrap()
            .is_none());
        assert_eq!(
            fixture
                .database
                .confirm_agent_run_cleanup(&fixture.project_a, "running")
                .unwrap(),
            confirmed
        );
        expect_not_found(
            fixture
                .database
                .confirm_agent_run_cleanup(&fixture.project_b, "running"),
        );
        expect_not_found(
            fixture
                .database
                .confirm_agent_run_cleanup(&fixture.project_a, "missing"),
        );
        assert_integrity(&fixture.database);
    }

    #[test]
    fn run_creation_validates_inputs_and_rejects_duplicate_ids() {
        let fixture = fixture();
        let mut unknown_runtime = new_run("run-1");
        unknown_runtime.runtime = "made-up".to_string();
        expect_validation(
            fixture
                .database
                .create_agent_run(&fixture.project_a, &unknown_runtime),
        );
        let mut blank_id = new_run("run-1");
        blank_id.id = "  ".to_string();
        expect_validation(
            fixture
                .database
                .create_agent_run(&fixture.project_a, &blank_id),
        );
        let mut padded_id = new_run("run-1");
        padded_id.id = " run-1".to_string();
        expect_validation(
            fixture
                .database
                .create_agent_run(&fixture.project_a, &padded_id),
        );
        let mut blank_prompt = new_run("run-1");
        blank_prompt.prompt = " \n ".to_string();
        expect_validation(
            fixture
                .database
                .create_agent_run(&fixture.project_a, &blank_prompt),
        );
        let mut giant_prompt = new_run("run-1");
        giant_prompt.prompt = "x".repeat(MAX_AGENT_PROMPT_BYTES + 1);
        expect_validation(
            fixture
                .database
                .create_agent_run(&fixture.project_a, &giant_prompt),
        );
        expect_not_found(
            fixture
                .database
                .create_agent_run("missing-project", &new_run("run-1")),
        );

        fixture
            .database
            .create_agent_run(&fixture.project_a, &new_run("run-1"))
            .unwrap();
        expect_validation(
            fixture
                .database
                .create_agent_run(&fixture.project_a, &new_run("run-1")),
        );
        fixture
            .database
            .finish_agent_run(
                &fixture.project_a,
                "run-1",
                &finish(AgentRunStatus::Canceled, None, true),
            )
            .unwrap();
        expect_validation(
            fixture
                .database
                .create_agent_run(&fixture.project_a, &new_run("run-1")),
        );
        fixture
            .database
            .create_agent_run(&fixture.project_a, &new_run("run-2"))
            .unwrap();
        let oversized_error = "e".repeat(MAX_AGENT_ERROR_BYTES + 1);
        expect_validation(fixture.database.finish_agent_run(
            &fixture.project_a,
            "run-2",
            &finish(AgentRunStatus::Failed, Some(&oversized_error), false),
        ));
        let whitespace_error = fixture
            .database
            .finish_agent_run(
                &fixture.project_a,
                "run-2",
                &finish(AgentRunStatus::Canceled, Some(" \t "), true),
            )
            .unwrap();
        assert!(whitespace_error.error.is_none());
    }

    #[test]
    fn projects_isolate_active_runs_and_history() {
        let fixture = fixture();
        start_run(&fixture.database, &fixture.project_a, "run-a");
        expect_validation(
            fixture
                .database
                .create_agent_run(&fixture.project_a, &new_run("run-a-2")),
        );
        start_run(&fixture.database, &fixture.project_b, "run-b");
        let active = fixture.database.active_agent_runs().unwrap();
        assert_eq!(active.len(), 2);
        assert_eq!(
            active
                .iter()
                .find(|run| run.id == "run-a")
                .unwrap()
                .project_key,
            fixture.project_a
        );
        assert_eq!(
            active
                .iter()
                .find(|run| run.id == "run-b")
                .unwrap()
                .project_key,
            fixture.project_b
        );

        fixture
            .database
            .append_agent_message(
                &fixture.project_a,
                "run-a",
                &text_message(AgentMessageRole::User, AgentMessageKind::Text, "from a"),
            )
            .unwrap();
        assert!(fixture
            .database
            .agent_run_detail(&fixture.project_a, "run-b")
            .unwrap()
            .is_none());
        assert!(fixture
            .database
            .get_agent_run(&fixture.project_b, "run-a")
            .unwrap()
            .is_none());
        expect_not_found(fixture.database.append_agent_message(
            &fixture.project_b,
            "run-a",
            &text_message(AgentMessageRole::User, AgentMessageKind::Text, "wrong"),
        ));
        let detail_a = fixture
            .database
            .agent_run_detail(&fixture.project_a, "run-a")
            .unwrap()
            .unwrap();
        let detail_b = fixture
            .database
            .agent_run_detail(&fixture.project_b, "run-b")
            .unwrap()
            .unwrap();
        assert_eq!(detail_a.messages.len(), 1);
        assert!(detail_b.messages.is_empty());
        assert_eq!(
            fixture
                .database
                .list_agent_runs(&fixture.project_a, 10)
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            fixture
                .database
                .list_agent_runs(&fixture.project_b, 10)
                .unwrap()
                .len(),
            1
        );

        fixture
            .database
            .finish_agent_run(
                &fixture.project_a,
                "run-a",
                &finish(AgentRunStatus::Succeeded, None, true),
            )
            .unwrap();
        fixture
            .database
            .create_agent_run(&fixture.project_a, &new_run("run-a-next"))
            .unwrap();
        assert_eq!(
            fixture
                .database
                .active_agent_run(&fixture.project_b)
                .unwrap()
                .unwrap()
                .id,
            "run-b"
        );
        assert_integrity(&fixture.database);
    }

    #[test]
    fn concurrent_connections_allow_only_one_active_run_per_project() {
        let fixture = fixture();
        let path = fixture.database_path.clone();
        let project_key = fixture.project_a.clone();
        drop(fixture.database);
        let barrier = Arc::new(Barrier::new(2));
        let first = {
            let path = path.clone();
            let project_key = project_key.clone();
            let barrier = Arc::clone(&barrier);
            std::thread::spawn(move || {
                let database = Database::open(&path).unwrap();
                barrier.wait();
                database.create_agent_run(&project_key, &new_run("race-a"))
            })
        };
        let second = {
            let path = path.clone();
            let project_key = project_key.clone();
            let barrier = Arc::clone(&barrier);
            std::thread::spawn(move || {
                let database = Database::open(&path).unwrap();
                barrier.wait();
                database.create_agent_run(&project_key, &new_run("race-b"))
            })
        };
        let results = [first.join().unwrap(), second.join().unwrap()];
        assert_eq!(
            results.iter().filter(|result| result.is_ok()).count(),
            1,
            "exactly one concurrent create must win: {results:?}"
        );
        assert!(results
            .iter()
            .any(|result| matches!(result, Err(WorkspaceError::Validation(_)))));
        let database = Database::open(&path).unwrap();
        let active = database.active_agent_runs().unwrap();
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].project_key, project_key);
        assert_integrity(&database);
    }

    #[test]
    fn messages_are_ordered_validated_and_round_trip_with_payloads() {
        let fixture = fixture();
        start_run(&fixture.database, &fixture.project_a, "run-1");
        let first = fixture
            .database
            .append_agent_message(
                &fixture.project_a,
                "run-1",
                &text_message(AgentMessageRole::User, AgentMessageKind::Text, "hello"),
            )
            .unwrap();
        assert_eq!(first.seq, 1);
        let mut tool = text_message(AgentMessageRole::Tool, AgentMessageKind::Tool, "");
        tool.payload_json = Some(r#"{"tool":"read","ok":true}"#.to_string());
        let second = fixture
            .database
            .append_agent_message(&fixture.project_a, "run-1", &tool)
            .unwrap();
        assert_eq!(second.seq, 2);
        assert_eq!(second.payload_json, tool.payload_json);
        let third = fixture
            .database
            .append_agent_message(
                &fixture.project_a,
                "run-1",
                &text_message(
                    AgentMessageRole::Assistant,
                    AgentMessageKind::Notice,
                    "done",
                ),
            )
            .unwrap();
        assert_eq!(third.seq, 3);

        let empty = text_message(AgentMessageRole::Assistant, AgentMessageKind::Text, "  ");
        expect_validation(fixture.database.append_agent_message(
            &fixture.project_a,
            "run-1",
            &empty,
        ));
        let mut invalid_json = text_message(AgentMessageRole::Tool, AgentMessageKind::Tool, "tool");
        invalid_json.payload_json = Some("{not json".to_string());
        expect_validation(fixture.database.append_agent_message(
            &fixture.project_a,
            "run-1",
            &invalid_json,
        ));
        let oversized = text_message(
            AgentMessageRole::Assistant,
            AgentMessageKind::Text,
            &"x".repeat(MAX_AGENT_MESSAGE_BYTES + 1),
        );
        expect_validation(fixture.database.append_agent_message(
            &fixture.project_a,
            "run-1",
            &oversized,
        ));
        expect_not_found(fixture.database.append_agent_message(
            &fixture.project_a,
            "missing",
            &text_message(AgentMessageRole::User, AgentMessageKind::Text, "hello"),
        ));

        let detail = fixture
            .database
            .agent_run_detail(&fixture.project_a, "run-1")
            .unwrap()
            .unwrap();
        assert_eq!(
            detail
                .messages
                .iter()
                .map(|message| message.seq)
                .collect::<Vec<_>>(),
            vec![1, 2, 3]
        );
        assert_eq!(detail.messages[1].payload_json, tool.payload_json);
        assert_integrity(&fixture.database);
    }

    #[test]
    fn child_row_caps_are_enforced_for_messages_permissions_and_file_changes() {
        let fixture = fixture();
        start_run(&fixture.database, &fixture.project_a, "messages-full");
        {
            let guard = fixture.database.writer_connection().unwrap();
            let connection = guard.as_ref().unwrap();
            connection.execute_batch("BEGIN IMMEDIATE").unwrap();
            {
                let mut statement = connection
                    .prepare(
                        "INSERT INTO agent_messages
                            (project_key, run_id, seq, role, kind, text, payload_json, created_at)
                         VALUES (?1, ?2, ?3, 'user', 'text', 'seed', NULL, 1)",
                    )
                    .unwrap();
                for seq in 1..=MAX_AGENT_MESSAGES_PER_RUN as i64 {
                    statement
                        .execute(params![fixture.project_a, "messages-full", seq])
                        .unwrap();
                }
            }
            connection.execute_batch("COMMIT").unwrap();
        }
        expect_validation(fixture.database.append_agent_message(
            &fixture.project_a,
            "messages-full",
            &text_message(AgentMessageRole::User, AgentMessageKind::Text, "overflow"),
        ));
        fixture
            .database
            .finish_agent_run(
                &fixture.project_a,
                "messages-full",
                &finish(AgentRunStatus::Succeeded, None, true),
            )
            .unwrap();

        start_run(&fixture.database, &fixture.project_a, "permissions-full");
        let options = serde_json::to_string(&permission_request("seed").options).unwrap();
        {
            let guard = fixture.database.writer_connection().unwrap();
            let connection = guard.as_ref().unwrap();
            connection.execute_batch("BEGIN IMMEDIATE").unwrap();
            {
                let mut statement = connection
                    .prepare(
                        "INSERT INTO agent_permission_requests
                            (project_key, run_id, seq, id, title, options_json, status,
                             selected_option_id, created_at, resolved_at)
                         VALUES (?1, ?2, ?3, ?4, 'seed', ?5, 'pending', NULL, 1, NULL)",
                    )
                    .unwrap();
                for seq in 1..=MAX_AGENT_PERMISSIONS_PER_RUN as i64 {
                    statement
                        .execute(params![
                            fixture.project_a,
                            "permissions-full",
                            seq,
                            format!("seed-{seq}"),
                            options
                        ])
                        .unwrap();
                }
            }
            connection.execute_batch("COMMIT").unwrap();
        }
        expect_validation(fixture.database.record_agent_permission_request(
            &fixture.project_a,
            "permissions-full",
            &permission_request("overflow"),
        ));
        fixture
            .database
            .finish_agent_run(
                &fixture.project_a,
                "permissions-full",
                &finish(AgentRunStatus::Canceled, None, true),
            )
            .unwrap();

        start_run(&fixture.database, &fixture.project_a, "changes-full");
        {
            let guard = fixture.database.writer_connection().unwrap();
            let connection = guard.as_ref().unwrap();
            connection.execute_batch("BEGIN IMMEDIATE").unwrap();
            {
                let mut statement = connection
                    .prepare(
                        "INSERT INTO agent_file_changes
                            (project_key, run_id, seq, id, path, old_text, new_text, status,
                             created_at, applied_at)
                         VALUES (?1, ?2, ?3, ?4, 'src/seed.rs', NULL, 'seed', 'pending', 1, NULL)",
                    )
                    .unwrap();
                for seq in 1..=MAX_AGENT_FILE_CHANGES_PER_RUN as i64 {
                    statement
                        .execute(params![
                            fixture.project_a,
                            "changes-full",
                            seq,
                            format!("seed-{seq}")
                        ])
                        .unwrap();
                }
            }
            connection.execute_batch("COMMIT").unwrap();
        }
        expect_validation(fixture.database.record_agent_file_change(
            &fixture.project_a,
            "changes-full",
            &file_change("overflow", "src/overflow.rs", None, "overflow"),
        ));
        assert_integrity(&fixture.database);
    }

    #[test]
    fn permission_requests_resolve_once_cancel_and_validate_options() {
        let fixture = fixture();
        start_run(&fixture.database, &fixture.project_a, "run-1");
        let first = fixture
            .database
            .record_agent_permission_request(
                &fixture.project_a,
                "run-1",
                &permission_request("perm-1"),
            )
            .unwrap();
        assert_eq!(first.seq, 1);
        assert_eq!(first.status, AgentPermissionStatus::Pending);
        assert!(first.selected_option_id.is_none());
        assert!(first.resolved_at.is_none());
        expect_validation(fixture.database.record_agent_permission_request(
            &fixture.project_a,
            "run-1",
            &permission_request("perm-1"),
        ));

        let mut duplicate_options = permission_request("perm-bad");
        duplicate_options.options[1].id = duplicate_options.options[0].id.clone();
        expect_validation(fixture.database.record_agent_permission_request(
            &fixture.project_a,
            "run-1",
            &duplicate_options,
        ));
        let mut empty_options = permission_request("perm-empty");
        empty_options.options.clear();
        expect_validation(fixture.database.record_agent_permission_request(
            &fixture.project_a,
            "run-1",
            &empty_options,
        ));
        expect_not_found(fixture.database.resolve_agent_permission(
            &fixture.project_b,
            "run-1",
            "perm-1",
            "allow_once",
        ));
        expect_validation(fixture.database.resolve_agent_permission(
            &fixture.project_a,
            "run-1",
            "perm-1",
            "unknown",
        ));

        let resolved = fixture
            .database
            .resolve_agent_permission(&fixture.project_a, "run-1", "perm-1", "allow_once")
            .unwrap();
        assert_eq!(resolved.status, AgentPermissionStatus::Resolved);
        assert_eq!(resolved.selected_option_id.as_deref(), Some("allow_once"));
        assert!(resolved.resolved_at.is_some());
        expect_validation(fixture.database.resolve_agent_permission(
            &fixture.project_a,
            "run-1",
            "perm-1",
            "reject_once",
        ));
        expect_validation(fixture.database.cancel_agent_permission(
            &fixture.project_a,
            "run-1",
            "perm-1",
        ));

        let second = fixture
            .database
            .record_agent_permission_request(
                &fixture.project_a,
                "run-1",
                &permission_request("perm-2"),
            )
            .unwrap();
        assert_eq!(second.seq, 2);
        let canceled = fixture
            .database
            .cancel_agent_permission(&fixture.project_a, "run-1", "perm-2")
            .unwrap();
        assert_eq!(canceled.status, AgentPermissionStatus::Canceled);
        assert!(canceled.selected_option_id.is_none());
        assert!(canceled.resolved_at.is_some());
        expect_validation(fixture.database.resolve_agent_permission(
            &fixture.project_a,
            "run-1",
            "perm-2",
            "allow_once",
        ));

        fixture
            .database
            .record_agent_permission_request(
                &fixture.project_a,
                "run-1",
                &permission_request("perm-3"),
            )
            .unwrap();
        fixture
            .database
            .finish_agent_run(
                &fixture.project_a,
                "run-1",
                &finish(AgentRunStatus::Succeeded, None, true),
            )
            .unwrap();
        let detail = fixture
            .database
            .agent_run_detail(&fixture.project_a, "run-1")
            .unwrap()
            .unwrap();
        assert_eq!(
            detail
                .permissions
                .iter()
                .map(|request| request.status)
                .collect::<Vec<_>>(),
            vec![
                AgentPermissionStatus::Resolved,
                AgentPermissionStatus::Canceled,
                AgentPermissionStatus::Canceled,
            ]
        );
        expect_validation(fixture.database.record_agent_permission_request(
            &fixture.project_a,
            "run-1",
            &permission_request("perm-4"),
        ));
        assert_integrity(&fixture.database);
    }

    #[test]
    fn file_changes_reject_unsafe_paths_and_allow_one_terminal_transition() {
        let fixture = fixture();
        start_run(&fixture.database, &fixture.project_a, "run-1");
        for path in [
            "../escape.rs",
            "/absolute.rs",
            "C:/absolute.rs",
            "src/./file.rs",
            "src/../file.rs",
            "src//file.rs",
            "src\\..\\file.rs",
            ".",
            "",
        ] {
            expect_validation(fixture.database.record_agent_file_change(
                &fixture.project_a,
                "run-1",
                &file_change("bad", path, Some("old"), "new"),
            ));
        }
        let mut oversized = file_change("big", "src/big.rs", None, &"x".repeat(10));
        oversized.new_text = "x".repeat(MAX_AGENT_FILE_TEXT_BYTES + 1);
        expect_validation(fixture.database.record_agent_file_change(
            &fixture.project_a,
            "run-1",
            &oversized,
        ));
        expect_not_found(fixture.database.record_agent_file_change(
            "missing-project",
            "run-1",
            &file_change("missing", "src/a.rs", None, "new"),
        ));

        let pending = fixture
            .database
            .record_agent_file_change(
                &fixture.project_a,
                "run-1",
                &file_change("change-1", "src/main.rs", Some("old"), "new"),
            )
            .unwrap();
        assert_eq!(pending.seq, 1);
        assert_eq!(pending.status, AgentFileChangeStatus::Pending);
        assert!(pending.applied_at.is_none());
        expect_validation(fixture.database.record_agent_file_change(
            &fixture.project_a,
            "run-1",
            &file_change("change-1", "src/other.rs", None, "new"),
        ));
        expect_not_found(fixture.database.update_agent_file_change_status(
            &fixture.project_b,
            "run-1",
            "change-1",
            AgentFileChangeStatus::Applied,
        ));
        let applied = fixture
            .database
            .update_agent_file_change_status(
                &fixture.project_a,
                "run-1",
                "change-1",
                AgentFileChangeStatus::Applied,
            )
            .unwrap();
        assert_eq!(applied.status, AgentFileChangeStatus::Applied);
        assert!(applied.applied_at.is_some());
        expect_validation(fixture.database.update_agent_file_change_status(
            &fixture.project_a,
            "run-1",
            "change-1",
            AgentFileChangeStatus::Rejected,
        ));
        expect_validation(fixture.database.update_agent_file_change_status(
            &fixture.project_a,
            "run-1",
            "change-1",
            AgentFileChangeStatus::Applied,
        ));
        expect_not_found(fixture.database.update_agent_file_change_status(
            &fixture.project_a,
            "run-1",
            "missing",
            AgentFileChangeStatus::Applied,
        ));

        let mut already_applied = file_change("change-2", "docs/readme.md", None, "");
        already_applied.status = AgentFileChangeStatus::Applied;
        let recorded = fixture
            .database
            .record_agent_file_change(&fixture.project_a, "run-1", &already_applied)
            .unwrap();
        assert_eq!(recorded.seq, 2);
        assert!(recorded.applied_at.is_some());
        assert_eq!(recorded.old_text, None);
        assert_eq!(recorded.new_text, "");

        fixture
            .database
            .record_agent_file_change(
                &fixture.project_a,
                "run-1",
                &file_change("change-3", "src/remove.rs", Some("old"), ""),
            )
            .unwrap();
        let rejected = fixture
            .database
            .update_agent_file_change_status(
                &fixture.project_a,
                "run-1",
                "change-3",
                AgentFileChangeStatus::Rejected,
            )
            .unwrap();
        assert!(rejected.applied_at.is_none());
        let detail = fixture
            .database
            .agent_run_detail(&fixture.project_a, "run-1")
            .unwrap()
            .unwrap();
        assert_eq!(
            detail
                .file_changes
                .iter()
                .map(|change| change.seq)
                .collect::<Vec<_>>(),
            vec![1, 2, 3]
        );
        assert_integrity(&fixture.database);
    }

    #[test]
    fn interruption_reconciles_active_runs_and_cancels_pending_permissions() {
        let fixture = fixture();
        start_run(&fixture.database, &fixture.project_a, "run-1");
        fixture
            .database
            .record_agent_permission_request(
                &fixture.project_a,
                "run-1",
                &permission_request("perm-1"),
            )
            .unwrap();
        fixture
            .database
            .record_agent_file_change(
                &fixture.project_a,
                "run-1",
                &file_change("change-1", "src/main.rs", None, "new"),
            )
            .unwrap();
        fixture
            .database
            .append_agent_message(
                &fixture.project_a,
                "run-1",
                &text_message(AgentMessageRole::User, AgentMessageKind::Text, "hi"),
            )
            .unwrap();

        let interrupted = fixture
            .database
            .interrupt_agent_runs(&fixture.project_a, Some("application restarted"))
            .unwrap();
        assert_eq!(interrupted, vec!["run-1".to_string()]);
        assert!(fixture
            .database
            .interrupt_agent_runs(&fixture.project_a, None)
            .unwrap()
            .is_empty());
        let detail = fixture
            .database
            .agent_run_detail(&fixture.project_a, "run-1")
            .unwrap()
            .unwrap();
        assert_eq!(detail.run.status, AgentRunStatus::Interrupted);
        assert_eq!(detail.run.error.as_deref(), Some("application restarted"));
        assert!(!detail.run.cleanup_confirmed);
        assert!(detail.run.finished_at.is_some());
        assert_eq!(
            fixture
                .database
                .unconfirmed_agent_cleanup(&fixture.project_a)
                .unwrap()
                .unwrap()
                .id,
            "run-1"
        );
        assert_eq!(
            detail.permissions[0].status,
            AgentPermissionStatus::Canceled
        );
        assert_eq!(
            detail.file_changes[0].status,
            AgentFileChangeStatus::Pending
        );
        assert_eq!(detail.messages.len(), 1);
        assert!(fixture
            .database
            .active_agent_run(&fixture.project_a)
            .unwrap()
            .is_none());
        fixture
            .database
            .confirm_agent_run_cleanup(&fixture.project_a, "run-1")
            .unwrap();
        assert!(fixture
            .database
            .unconfirmed_agent_cleanup(&fixture.project_a)
            .unwrap()
            .is_none());
        assert_integrity(&fixture.database);
    }

    #[test]
    fn history_lists_newest_first_and_survives_reopen() {
        let fixture = fixture();
        start_run(&fixture.database, &fixture.project_a, "run-1");
        fixture
            .database
            .finish_agent_run(
                &fixture.project_a,
                "run-1",
                &finish(AgentRunStatus::Succeeded, None, true),
            )
            .unwrap();
        start_run(&fixture.database, &fixture.project_a, "run-2");
        fixture
            .database
            .append_agent_message(
                &fixture.project_a,
                "run-2",
                &text_message(
                    AgentMessageRole::Assistant,
                    AgentMessageKind::Text,
                    "answer",
                ),
            )
            .unwrap();
        fixture
            .database
            .record_agent_permission_request(
                &fixture.project_a,
                "run-2",
                &permission_request("perm-1"),
            )
            .unwrap();
        fixture
            .database
            .resolve_agent_permission(&fixture.project_a, "run-2", "perm-1", "allow_once")
            .unwrap();
        fixture
            .database
            .record_agent_file_change(
                &fixture.project_a,
                "run-2",
                &file_change("change-1", "src/main.rs", Some("old"), "new"),
            )
            .unwrap();
        fixture
            .database
            .update_agent_file_change_status(
                &fixture.project_a,
                "run-2",
                "change-1",
                AgentFileChangeStatus::Applied,
            )
            .unwrap();
        fixture
            .database
            .finish_agent_run(
                &fixture.project_a,
                "run-2",
                &finish(AgentRunStatus::Succeeded, None, true),
            )
            .unwrap();
        start_run(&fixture.database, &fixture.project_a, "run-3");
        fixture
            .database
            .finish_agent_run(
                &fixture.project_a,
                "run-3",
                &finish(AgentRunStatus::Canceled, Some("user canceled"), true),
            )
            .unwrap();

        let list = fixture
            .database
            .list_agent_runs(&fixture.project_a, 2)
            .unwrap();
        assert_eq!(
            list.iter().map(|run| run.id.as_str()).collect::<Vec<_>>(),
            vec!["run-3", "run-2"]
        );
        assert!(fixture
            .database
            .list_agent_runs(&fixture.project_a, 0)
            .unwrap()
            .is_empty());
        let before = fixture
            .database
            .agent_run_detail(&fixture.project_a, "run-2")
            .unwrap()
            .unwrap();
        assert_eq!(before.messages[0].text, "answer");
        assert_eq!(
            before.permissions[0].status,
            AgentPermissionStatus::Resolved
        );
        assert_eq!(
            before.file_changes[0].status,
            AgentFileChangeStatus::Applied
        );
        drop(fixture.database);

        let reopened = Database::open(&fixture.database_path).unwrap();
        let after = reopened
            .agent_run_detail(&fixture.project_a, "run-2")
            .unwrap()
            .unwrap();
        assert_eq!(after, before);
        assert_eq!(
            reopened
                .list_agent_runs(&fixture.project_a, 10)
                .unwrap()
                .iter()
                .map(|run| run.id.as_str())
                .collect::<Vec<_>>(),
            vec!["run-3", "run-2", "run-1"]
        );
        assert_integrity(&reopened);
    }

    #[test]
    fn clear_history_requires_idle_project_and_cascades_children() {
        let fixture = fixture();
        start_run(&fixture.database, &fixture.project_a, "run-a");
        fixture
            .database
            .append_agent_message(
                &fixture.project_a,
                "run-a",
                &text_message(AgentMessageRole::User, AgentMessageKind::Text, "hi"),
            )
            .unwrap();
        fixture
            .database
            .record_agent_permission_request(
                &fixture.project_a,
                "run-a",
                &permission_request("perm-1"),
            )
            .unwrap();
        fixture
            .database
            .record_agent_file_change(
                &fixture.project_a,
                "run-a",
                &file_change("change-1", "src/main.rs", None, "new"),
            )
            .unwrap();
        expect_validation(fixture.database.clear_agent_history(&fixture.project_a));
        assert!(fixture
            .database
            .agent_run_detail(&fixture.project_a, "run-a")
            .unwrap()
            .is_some());

        start_run(&fixture.database, &fixture.project_b, "run-b");
        fixture
            .database
            .finish_agent_run(
                &fixture.project_a,
                "run-a",
                &finish(AgentRunStatus::Succeeded, None, true),
            )
            .unwrap();
        assert_eq!(
            fixture
                .database
                .clear_agent_history(&fixture.project_a)
                .unwrap(),
            1
        );
        assert_eq!(
            fixture
                .database
                .clear_agent_history(&fixture.project_a)
                .unwrap(),
            0
        );
        assert!(fixture
            .database
            .agent_run_detail(&fixture.project_a, "run-a")
            .unwrap()
            .is_none());
        let connection = fixture.database.connect().unwrap();
        for table in [
            "agent_runs",
            "agent_messages",
            "agent_permission_requests",
            "agent_file_changes",
        ] {
            let count: i64 = connection
                .query_row(
                    &format!("SELECT count(*) FROM {table} WHERE project_key = ?1"),
                    params![fixture.project_a],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(count, 0, "{table} rows must cascade-delete");
        }
        drop(connection);
        assert_eq!(
            fixture
                .database
                .active_agent_run(&fixture.project_b)
                .unwrap()
                .unwrap()
                .id,
            "run-b"
        );
        assert_integrity(&fixture.database);
    }

    #[test]
    fn read_only_database_rejects_agent_writes_but_allows_reads() {
        let fixture = fixture();
        start_run(&fixture.database, &fixture.project_a, "run-1");
        fixture
            .database
            .finish_agent_run(
                &fixture.project_a,
                "run-1",
                &finish(AgentRunStatus::Succeeded, None, true),
            )
            .unwrap();
        let read_only = Database::open_read_only(&fixture.database_path).unwrap();
        expect_database_error(read_only.create_agent_run(&fixture.project_a, &new_run("run-2")));
        expect_database_error(read_only.clear_agent_history(&fixture.project_a));
        let listed = read_only.list_agent_runs(&fixture.project_a, 10).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, "run-1");
        let detail = read_only
            .agent_run_detail(&fixture.project_a, "run-1")
            .unwrap()
            .unwrap();
        assert_eq!(detail.run.id, "run-1");
        assert_eq!(detail.run.status, AgentRunStatus::Succeeded);
    }
}
