use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use encoding_rs::{Encoding, UTF_16BE, UTF_16LE, UTF_8};
use heron_agent::{
    run_session, AcpChange, EventCallback, PermissionBroker, PermissionRespondError,
    SessionFailure, SessionOutcome, SessionRequest,
};
pub use heron_agent::{
    runtime_def, LocalAgent, PermissionPolicy, Runtime, RuntimeDef, SessionConfigSelection,
    RUNTIME_DEFS,
};
use heron_domain::paths::is_safe_relative;
use heron_process::Containment;
use heron_store::{
    AgentFileChangeRecord, AgentFileChangeStatus, AgentFinish, AgentMessageKind, AgentMessageRole,
    AgentPermissionOption, AgentPermissionPolicy, AgentPermissionRequestRecord, AgentRunDetail,
    AgentRunRecord, AgentRunStatus, Database, NewAgentFileChange, NewAgentMessage,
    NewAgentPermissionRequest, NewAgentRun, WorkspaceError, MAX_AGENT_FILE_CHANGES_PER_RUN,
    MAX_AGENT_FILE_PATH_BYTES, MAX_AGENT_FILE_TEXT_BYTES, MAX_AGENT_MESSAGE_BYTES,
    MAX_AGENT_PROMPT_BYTES,
};
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};

use crate::error::AppError;

pub const AGENT_FINISHED_EVENT: &str = "finished";
pub const AGENT_STARTED_EVENT: &str = "started";
pub const MAX_AGENT_TEXT_FILE_BYTES: u64 = 16 * 1024 * 1024;
const BINARY_SAMPLE_BYTES: usize = 8 * 1024;
const BINARY_CONTROL_PERCENT: usize = 10;

static NEXT_GENERATION: AtomicU64 = AtomicU64::new(1);
static NEXT_RUN_SEQUENCE: AtomicU64 = AtomicU64::new(1);
static NEXT_TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(1);
const RECOVERY_REASON: &str = "application restarted before the agent session finished";

pub fn detect_local_agents() -> Vec<LocalAgent> {
    heron_agent::detect_local_agents(false)
}

/// Stable identity of one Agent run inside one project generation.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AgentRunToken {
    pub project_key: String,
    pub run_id: String,
    pub generation: u64,
}

/// One ordered Agent event. Consumers must reject events whose token does not
/// match the project, run, or generation they are currently showing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentEvent {
    pub project_key: String,
    pub run_id: String,
    pub generation: u64,
    pub kind: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppliedAgentChange {
    pub path: String,
    pub created: bool,
}

impl AgentEvent {
    pub fn token(&self) -> AgentRunToken {
        AgentRunToken {
            project_key: self.project_key.clone(),
            run_id: self.run_id.clone(),
            generation: self.generation,
        }
    }
}

/// Runtime configuration for one run. The working directory is always the
/// project root owned by [`AgentContext`].
#[derive(Debug, Clone)]
pub struct AgentRunRequest {
    pub runtime: Runtime,
    pub program: PathBuf,
    pub args: Vec<String>,
    pub prompt: String,
    pub timeout_secs: u64,
    pub model: Option<String>,
    pub reasoning: Option<String>,
    pub config: Vec<SessionConfigSelection>,
    pub permission: PermissionPolicy,
}

impl AgentRunRequest {
    pub fn new(runtime: Runtime, program: impl Into<PathBuf>, prompt: impl Into<String>) -> Self {
        Self {
            runtime,
            program: program.into(),
            args: Vec::new(),
            prompt: prompt.into(),
            timeout_secs: 300,
            model: None,
            reasoning: None,
            config: Vec::new(),
            permission: PermissionPolicy::Ask,
        }
    }

    fn validate(&self) -> Result<(), AppError> {
        if self.prompt.trim().is_empty() {
            return Err(AppError::Validation("提示词不能为空".to_string()));
        }
        if self.prompt.len() > MAX_AGENT_PROMPT_BYTES {
            return Err(AppError::Validation(format!(
                "提示词超过 {MAX_AGENT_PROMPT_BYTES} 字节上限"
            )));
        }
        if self.timeout_secs == 0 {
            return Err(AppError::Validation(
                "Agent 超时时间必须大于 0 秒".to_string(),
            ));
        }
        if !self.program.is_file() {
            return Err(AppError::Validation(format!(
                "Agent 程序不存在: {}",
                self.program.display()
            )));
        }
        for selection in &self.config {
            if selection.option_id.trim().is_empty() || selection.value.trim().is_empty() {
                return Err(AppError::Validation(
                    "Agent 配置项 id 和值都不能为空".to_string(),
                ));
            }
        }
        Ok(())
    }
}

impl From<SessionRequest> for AgentRunRequest {
    fn from(request: SessionRequest) -> Self {
        Self {
            runtime: request.runtime,
            program: request.program,
            args: request.args,
            prompt: request.prompt,
            timeout_secs: request.timeout_secs,
            model: request.model,
            reasoning: request.reasoning,
            config: request.config,
            permission: request.permission,
        }
    }
}

struct ActiveRun {
    token: AgentRunToken,
    cancel: Arc<AtomicBool>,
    permissions: PermissionBroker,
    running: bool,
    cleanup_confirmed: bool,
    retained: Option<Containment>,
    pending_finish: Option<AgentFinish>,
    diffs: Vec<AcpChange>,
}

#[derive(Default)]
struct LifecycleState {
    closed: bool,
    active: Option<ActiveRun>,
    last_completed: Option<AgentRunToken>,
}

fn terminal_matches_finish(run: &AgentRunRecord, finish: &AgentFinish) -> bool {
    let expected_error = finish
        .error
        .as_deref()
        .filter(|value| !value.trim().is_empty());
    run.status == finish.status
        && run.error.as_deref() == expected_error
        && run.cleanup_confirmed == finish.cleanup_confirmed
}

struct AgentInner {
    root: PathBuf,
    data_dir: PathBuf,
    database: Database,
    project_key: String,
    generation: u64,
    runtime_handle: tokio::runtime::Handle,
    events: Mutex<Vec<UnboundedSender<AgentEvent>>>,
    lifecycle: Mutex<LifecycleState>,
    apply_lock: Mutex<()>,
    recovered_runs: Mutex<Vec<String>>,
}

struct RuntimeOwner {
    runtime: Option<tokio::runtime::Runtime>,
}

impl Drop for RuntimeOwner {
    fn drop(&mut self) {
        let Some(runtime) = self.runtime.take() else {
            return;
        };
        if tokio::runtime::Handle::try_current().is_ok() {
            let _ = std::thread::Builder::new()
                .name("heron-agent-shutdown".to_string())
                .spawn(move || drop(runtime));
        } else {
            drop(runtime);
        }
    }
}

impl Drop for AgentInner {
    fn drop(&mut self) {
        let state = self
            .lifecycle
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(active) = state.active.as_ref() {
            active.cancel.store(true, Ordering::Relaxed);
        }
    }
}

/// Application service for Agent runs in one project generation.
#[derive(Clone)]
pub struct AgentContext {
    inner: Arc<AgentInner>,
    _runtime: Option<Arc<RuntimeOwner>>,
}

impl AgentContext {
    /// Open the project database, allocate a fresh generation, and reconcile
    /// runs left active by a previous process.
    pub fn open(root: &Path, data_dir: &Path) -> Result<Self, AppError> {
        let root = fs::canonicalize(root)
            .map_err(|error| AppError::Io(format!("cannot resolve project root: {error}")))?;
        if !root.is_dir() {
            return Err(AppError::Validation(format!(
                "项目路径不是目录：{}",
                root.display()
            )));
        }
        fs::create_dir_all(data_dir)?;
        let data_dir = fs::canonicalize(data_dir)?;
        let database =
            Database::open(data_dir.join("heron.db")).map_err(WorkspaceError::Database)?;
        let state = database.ensure_project(&root)?;
        let generation = NEXT_GENERATION.fetch_add(1, Ordering::SeqCst);
        let context = Self::build(root, data_dir, database, state.project_key, generation)?;
        context.recover_interrupted_runs()?;
        Ok(context)
    }

    /// Build a context around an existing database handle and generation.
    ///
    /// Callers that own a project session should pass its generation and
    /// database so stale background events can be rejected. Startup recovery
    /// is explicit through [`Self::recover_interrupted_runs`].
    pub fn new(
        root: PathBuf,
        data_dir: PathBuf,
        database: Database,
        project_key: String,
        generation: u64,
    ) -> Result<Self, AppError> {
        let root = fs::canonicalize(&root)
            .map_err(|error| AppError::Io(format!("cannot resolve project root: {error}")))?;
        if !root.is_dir() {
            return Err(AppError::Validation(format!(
                "项目路径不是目录：{}",
                root.display()
            )));
        }
        let state = database.ensure_project(&root)?;
        if state.project_key != project_key {
            return Err(AppError::Validation(
                "项目身份与数据库记录不一致".to_string(),
            ));
        }
        fs::create_dir_all(&data_dir)?;
        let data_dir = fs::canonicalize(data_dir)?;
        Self::build(root, data_dir, database, project_key, generation)
    }

    fn build(
        root: PathBuf,
        data_dir: PathBuf,
        database: Database,
        project_key: String,
        generation: u64,
    ) -> Result<Self, AppError> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .map_err(|error| AppError::Io(format!("cannot start Agent runtime: {error}")))?;
        let runtime_handle = runtime.handle().clone();
        Ok(Self {
            inner: Arc::new(AgentInner {
                root,
                data_dir,
                database,
                project_key,
                generation,
                runtime_handle,
                events: Mutex::new(Vec::new()),
                lifecycle: Mutex::new(LifecycleState::default()),
                apply_lock: Mutex::new(()),
                recovered_runs: Mutex::new(Vec::new()),
            }),
            _runtime: Some(Arc::new(RuntimeOwner {
                runtime: Some(runtime),
            })),
        })
    }

    pub fn root(&self) -> &Path {
        &self.inner.root
    }

    pub fn data_dir(&self) -> &Path {
        &self.inner.data_dir
    }

    pub fn project_key(&self) -> &str {
        &self.inner.project_key
    }

    pub fn generation(&self) -> u64 {
        self.inner.generation
    }

    pub fn accept_generation(&self, generation: u64) -> Result<(), AppError> {
        if generation == self.inner.generation {
            Ok(())
        } else {
            Err(AppError::StaleGeneration {
                expected: generation,
                current: self.inner.generation,
            })
        }
    }

    pub fn recovered_runs(&self) -> Vec<String> {
        self.inner
            .recovered_runs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// Subscribe to ordered events for all runs in this project generation.
    /// Each event carries its project, run, and generation token.
    pub fn subscribe(&self) -> UnboundedReceiver<AgentEvent> {
        let (sender, receiver) = mpsc::unbounded_channel();
        self.inner
            .events
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(sender);
        receiver
    }

    pub fn start_run(&self, request: AgentRunRequest) -> Result<AgentRunToken, AppError> {
        self.start_run_for_generation(self.inner.generation, request)
    }

    pub fn start_run_for_generation(
        &self,
        expected_generation: u64,
        request: AgentRunRequest,
    ) -> Result<AgentRunToken, AppError> {
        self.accept_generation(expected_generation)?;
        request.validate()?;
        let token = AgentRunToken {
            project_key: self.inner.project_key.clone(),
            run_id: next_run_id(),
            generation: self.inner.generation,
        };
        let cancel = Arc::new(AtomicBool::new(false));
        let permissions = PermissionBroker::default();
        let mut state = self.lifecycle();
        if state.closed {
            return Err(AppError::Validation("项目会话已关闭".to_string()));
        }
        if let Some(active) = state.active.as_ref() {
            return if active.running {
                Err(AppError::Validation(format!(
                    "已有 Agent 会话正在运行（{}）",
                    active.token.run_id
                )))
            } else {
                Err(AppError::Validation(format!(
                    "上次 Agent 会话（{}）的进程树清理尚未确认；请先重试清理",
                    active.token.run_id
                )))
            };
        }
        if let Some(run) = self
            .inner
            .database
            .unconfirmed_agent_cleanup(&self.inner.project_key)?
        {
            return Err(AppError::Validation(format!(
                "上次 Agent 会话（{}）的进程树清理尚未确认；请先确认清理",
                run.id
            )));
        }
        let new_run = NewAgentRun {
            id: token.run_id.clone(),
            runtime: request.runtime.as_str().to_string(),
            permission_policy: store_permission_policy(request.permission),
            prompt: request.prompt.clone(),
        };
        let run = self
            .inner
            .database
            .create_agent_run(&self.inner.project_key, &new_run)?;
        let prepared = (|| -> Result<(), AppError> {
            self.inner.database.append_agent_message(
                &self.inner.project_key,
                &token.run_id,
                &NewAgentMessage {
                    role: AgentMessageRole::User,
                    kind: AgentMessageKind::Text,
                    text: run.prompt.clone(),
                    payload_json: None,
                },
            )?;
            self.inner
                .database
                .mark_agent_run_running(&self.inner.project_key, &token.run_id)?;
            Ok(())
        })();
        if let Err(error) = prepared {
            let message = error.to_string();
            let _ = self.inner.database.finish_agent_run(
                &self.inner.project_key,
                &token.run_id,
                &AgentFinish {
                    status: AgentRunStatus::Failed,
                    error: Some(message),
                    cleanup_confirmed: true,
                },
            );
            return Err(error);
        }
        state.last_completed = None;
        state.active = Some(ActiveRun {
            token: token.clone(),
            cancel: Arc::clone(&cancel),
            permissions: permissions.clone(),
            running: true,
            cleanup_confirmed: false,
            retained: None,
            pending_finish: None,
            diffs: Vec::new(),
        });
        drop(state);
        self.emit_current(&token, AGENT_STARTED_EVENT, String::new());
        let weak = Arc::downgrade(&self.inner);
        let worker_token = token.clone();
        self.inner.runtime_handle.spawn(async move {
            run_worker(weak, worker_token, request, cancel, permissions).await;
        });
        Ok(token)
    }

    /// Start a run from a core [`SessionRequest`]. Its working directory must
    /// resolve to this context's project root.
    pub fn start_session(&self, request: SessionRequest) -> Result<AgentRunToken, AppError> {
        let cwd = fs::canonicalize(&request.cwd)
            .map_err(|error| AppError::Io(format!("cannot resolve Agent cwd: {error}")))?;
        if cwd != self.inner.root {
            return Err(AppError::Validation(
                "Agent 会话工作目录与当前项目不一致".to_string(),
            ));
        }
        self.start_run(request.into())
    }

    pub fn respond_permission(
        &self,
        token: &AgentRunToken,
        permission_id: &str,
        option_id: &str,
    ) -> Result<AgentPermissionRequestRecord, AppError> {
        self.validate_token(token)?;
        let state = self.lifecycle();
        if state.closed {
            return Err(AppError::Validation("项目会话已关闭".to_string()));
        }
        let active = state
            .active
            .as_ref()
            .filter(|active| active.token == *token && active.running)
            .ok_or_else(|| AppError::Validation("权限请求所属的 Agent 会话未在运行".to_string()))?;
        let broker = active.permissions.clone();
        let detail = self
            .inner
            .database
            .agent_run_detail(&self.inner.project_key, &token.run_id)?
            .ok_or_else(|| AppError::Validation("Agent 会话不存在".to_string()))?;
        let request = detail
            .permissions
            .iter()
            .find(|request| request.id == permission_id)
            .ok_or_else(|| AppError::Validation("权限请求不存在".to_string()))?;
        if !request.options.iter().any(|option| option.id == option_id) {
            return Err(AppError::Validation(format!(
                "权限选项 `{option_id}` 不属于该请求"
            )));
        }
        let mut resolved = None;
        broker
            .respond_with(permission_id, option_id, || -> Result<(), AppError> {
                resolved = Some(self.inner.database.resolve_agent_permission(
                    &self.inner.project_key,
                    &token.run_id,
                    permission_id,
                    option_id,
                )?);
                Ok(())
            })
            .map_err(|error| match error {
                PermissionRespondError::NotPending => {
                    AppError::Validation("权限请求不存在、已处理或会话已取消".to_string())
                }
                PermissionRespondError::Persist(error) => error,
                PermissionRespondError::ReceiverClosed => {
                    AppError::Validation("Agent 会话已结束，权限响应未能送达".to_string())
                }
            })?;
        drop(state);
        resolved.ok_or_else(|| AppError::Validation("权限响应未能写入数据库".to_string()))
    }

    pub fn respond_to_active_permission(
        &self,
        permission_id: &str,
        option_id: &str,
    ) -> Result<AgentPermissionRequestRecord, AppError> {
        let token = self
            .active_token()
            .ok_or_else(|| AppError::Validation("没有正在运行的 Agent 会话".to_string()))?;
        self.respond_permission(&token, permission_id, option_id)
    }

    pub fn cancel_run(&self, token: &AgentRunToken) -> Result<(), AppError> {
        self.validate_token(token)?;
        let state = self.lifecycle();
        let active = state
            .active
            .as_ref()
            .filter(|active| active.token == *token)
            .ok_or_else(|| AppError::Validation("没有与 token 匹配的 Agent 会话".to_string()))?;
        if !active.running {
            return Err(AppError::Validation(
                "Agent 会话已结束，进程树清理尚未确认".to_string(),
            ));
        }
        active.cancel.store(true, Ordering::Relaxed);
        Ok(())
    }

    pub fn cancel_active(&self) -> Result<(), AppError> {
        let token = self
            .active_token()
            .ok_or_else(|| AppError::Validation("没有正在运行的 Agent 会话".to_string()))?;
        self.cancel_run(&token)
    }

    pub fn active_token(&self) -> Option<AgentRunToken> {
        self.lifecycle()
            .active
            .as_ref()
            .map(|active| active.token.clone())
    }

    pub fn cleanup_pending_token(&self) -> Option<AgentRunToken> {
        self.lifecycle().active.as_ref().and_then(|active| {
            (!active.running && !active.cleanup_confirmed).then(|| active.token.clone())
        })
    }

    pub fn list_runs(&self, limit: usize) -> Result<Vec<AgentRunRecord>, AppError> {
        Ok(self
            .inner
            .database
            .list_agent_runs(&self.inner.project_key, limit)?)
    }

    pub fn get_run(&self, run_id: &str) -> Result<Option<AgentRunRecord>, AppError> {
        Ok(self
            .inner
            .database
            .get_agent_run(&self.inner.project_key, run_id)?)
    }

    pub fn run_detail(&self, run_id: &str) -> Result<Option<AgentRunDetail>, AppError> {
        Ok(self
            .inner
            .database
            .agent_run_detail(&self.inner.project_key, run_id)?)
    }

    pub fn wait_for_run(
        &self,
        token: &AgentRunToken,
        timeout: Duration,
    ) -> Result<AgentRunDetail, AppError> {
        self.validate_token(token)?;
        let deadline = Instant::now() + timeout;
        loop {
            let run = self
                .inner
                .database
                .get_agent_run(&self.inner.project_key, &token.run_id)?
                .ok_or_else(|| AppError::Validation("Agent 会话不存在".to_string()))?;
            if run.status.is_terminal() {
                return self
                    .inner
                    .database
                    .agent_run_detail(&self.inner.project_key, &token.run_id)?
                    .ok_or_else(|| AppError::Validation("Agent 会话不存在".to_string()));
            }
            if Instant::now() >= deadline {
                return Err(AppError::Validation(format!(
                    "等待 Agent 会话 `{}` 结束超时",
                    token.run_id
                )));
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    pub fn clear_history(&self) -> Result<usize, AppError> {
        let state = self.lifecycle();
        if state.closed {
            return Err(AppError::Validation("项目会话已关闭".to_string()));
        }
        if let Some(active) = state.active.as_ref() {
            return Err(AppError::Validation(format!(
                "Agent 会话 `{}` 尚未完全结束，不能清空历史",
                active.token.run_id
            )));
        }
        if let Some(run) = self
            .inner
            .database
            .unconfirmed_agent_cleanup(&self.inner.project_key)?
        {
            return Err(AppError::Validation(format!(
                "Agent 会话 `{}` 的进程树清理尚未确认，不能清空历史",
                run.id
            )));
        }
        drop(state);
        Ok(self
            .inner
            .database
            .clear_agent_history(&self.inner.project_key)?)
    }

    /// Apply one recorded Agent file change to the project and mark it
    /// applied. A retry after a successful file write whose database update
    /// failed is idempotent when the target already contains `new_text`.
    pub fn apply_change(
        &self,
        run_id: &str,
        change_id: &str,
    ) -> Result<AppliedAgentChange, AppError> {
        let _apply = self
            .inner
            .apply_lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if self.lifecycle().closed {
            return Err(AppError::Validation("项目会话已关闭".to_string()));
        }
        let detail = self
            .inner
            .database
            .agent_run_detail(&self.inner.project_key, run_id)?
            .ok_or_else(|| AppError::Validation("Agent 会话不存在".to_string()))?;
        let change = detail
            .file_changes
            .into_iter()
            .find(|change| change.id == change_id)
            .ok_or_else(|| AppError::Validation(format!("文件变更 `{change_id}` 不存在")))?;
        match change.status {
            AgentFileChangeStatus::Applied => {
                return Ok(AppliedAgentChange {
                    path: change.path,
                    created: change.old_text.is_none(),
                });
            }
            AgentFileChangeStatus::Rejected | AgentFileChangeStatus::Failed => {
                return Err(AppError::Validation(format!(
                    "文件变更 `{change_id}` 状态为 `{}`，不能应用",
                    change.status.as_str()
                )));
            }
            AgentFileChangeStatus::Pending => {}
        }
        let applied = apply_agent_change_with_options(
            &self.inner.root,
            &change.path,
            change.old_text.as_deref(),
            &change.new_text,
            true,
        )?;
        match self.inner.database.update_agent_file_change_status(
            &self.inner.project_key,
            run_id,
            change_id,
            AgentFileChangeStatus::Applied,
        ) {
            Ok(_) => Ok(applied),
            Err(error) => {
                let already_applied = self
                    .inner
                    .database
                    .agent_run_detail(&self.inner.project_key, run_id)?
                    .and_then(|detail| {
                        detail
                            .file_changes
                            .into_iter()
                            .find(|change| change.id == change_id)
                    })
                    .is_some_and(|change| change.status == AgentFileChangeStatus::Applied);
                if already_applied {
                    Ok(applied)
                } else {
                    Err(error.into())
                }
            }
        }
    }

    pub fn apply_change_for_token(
        &self,
        token: &AgentRunToken,
        change_id: &str,
    ) -> Result<AppliedAgentChange, AppError> {
        self.validate_token(token)?;
        self.apply_change(&token.run_id, change_id)
    }

    pub fn reject_change(
        &self,
        run_id: &str,
        change_id: &str,
    ) -> Result<AgentFileChangeRecord, AppError> {
        let _apply = self
            .inner
            .apply_lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if self.lifecycle().closed {
            return Err(AppError::Validation("项目会话已关闭".to_string()));
        }
        let detail = self
            .inner
            .database
            .agent_run_detail(&self.inner.project_key, run_id)?
            .ok_or_else(|| AppError::Validation("Agent 会话不存在".to_string()))?;
        let change = detail
            .file_changes
            .into_iter()
            .find(|change| change.id == change_id)
            .ok_or_else(|| AppError::Validation(format!("文件变更 `{change_id}` 不存在")))?;
        match change.status {
            AgentFileChangeStatus::Rejected => Ok(change),
            AgentFileChangeStatus::Applied | AgentFileChangeStatus::Failed => {
                Err(AppError::Validation(format!(
                    "文件变更 `{change_id}` 状态为 `{}`，不能拒绝",
                    change.status.as_str()
                )))
            }
            AgentFileChangeStatus::Pending => {
                Ok(self.inner.database.update_agent_file_change_status(
                    &self.inner.project_key,
                    run_id,
                    change_id,
                    AgentFileChangeStatus::Rejected,
                )?)
            }
        }
    }

    pub fn reject_change_for_token(
        &self,
        token: &AgentRunToken,
        change_id: &str,
    ) -> Result<AgentFileChangeRecord, AppError> {
        self.validate_token(token)?;
        self.reject_change(&token.run_id, change_id)
    }

    /// Reconcile runs left active by a previous process. Refuses to touch an
    /// in-memory live or retained session owned by this context.
    pub fn recover_interrupted_runs(&self) -> Result<Vec<String>, AppError> {
        let state = self.lifecycle();
        if state.closed {
            return Err(AppError::Validation("项目会话已关闭".to_string()));
        }
        if state.active.is_some() {
            return Err(AppError::Validation(
                "当前会话仍有 Agent 运行或待确认清理，不能执行启动恢复".to_string(),
            ));
        }
        let recovered = self
            .inner
            .database
            .interrupt_agent_runs(&self.inner.project_key, Some(RECOVERY_REASON))?;
        *self
            .inner
            .recovered_runs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = recovered.clone();
        drop(state);
        Ok(recovered)
    }

    /// Refuse close while a run is active or its process tree cleanup is not
    /// confirmed. A retained `Containment` can be re-checked with
    /// [`Self::retry_cleanup`] before retrying close.
    pub fn ensure_can_close(&self) -> Result<(), AppError> {
        let state = self.lifecycle();
        self.check_can_close_locked(&state)
    }

    fn check_can_close_locked(&self, state: &LifecycleState) -> Result<(), AppError> {
        if let Some(active) = state.active.as_ref() {
            if active.running {
                return Err(AppError::Validation(
                    "Agent 会话正在运行，请取消并等待结束后再关闭项目".to_string(),
                ));
            }
            if !active.cleanup_confirmed {
                return Err(AppError::Validation(if active.pending_finish.is_some() {
                    format!(
                        "Agent 会话 `{}` 的终态尚未写入数据库，不能关闭项目",
                        active.token.run_id
                    )
                } else {
                    format!(
                        "Agent 会话 `{}` 的进程树清理尚未确认，不能关闭项目",
                        active.token.run_id
                    )
                }));
            }
        }
        if let Some(run) = self
            .inner
            .database
            .active_agent_run(&self.inner.project_key)?
        {
            return Err(AppError::Validation(format!(
                "Agent 会话 `{}` 仍在运行，不能关闭项目",
                run.id
            )));
        }
        if let Some(run) = self
            .inner
            .database
            .unconfirmed_agent_cleanup(&self.inner.project_key)?
        {
            return Err(AppError::Validation(format!(
                "Agent 会话 `{}` 的进程树清理尚未确认，不能关闭项目",
                run.id
            )));
        }
        Ok(())
    }

    /// Return the newest terminal run whose cleanup still needs an explicit
    /// acknowledgement or containment re-check.
    pub fn unconfirmed_cleanup_run(&self) -> Result<Option<AgentRunRecord>, AppError> {
        Ok(self
            .inner
            .database
            .unconfirmed_agent_cleanup(&self.inner.project_key)?)
    }

    /// Explicitly confirm that an interrupted or previously unconfirmed run
    /// has no surviving processes. Runs that still have an in-memory
    /// `Containment` must use [`Self::retry_cleanup`] instead.
    pub fn acknowledge_cleanup(&self, run_id: &str) -> Result<AgentRunRecord, AppError> {
        let state = self.lifecycle();
        if state.closed {
            return Err(AppError::Validation("项目会话已关闭".to_string()));
        }
        if let Some(active) = state.active.as_ref() {
            if active.token.run_id == run_id {
                return Err(AppError::Validation(format!(
                    "Agent 会话 `{run_id}` 仍有内存中的清理状态；请先重试清理"
                )));
            }
            return Err(AppError::Validation(format!(
                "Agent 会话 `{}` 尚未完成，不能确认其他会话清理",
                active.token.run_id
            )));
        }
        drop(state);
        let run = self
            .inner
            .database
            .get_agent_run(&self.inner.project_key, run_id)?
            .ok_or_else(|| AppError::Validation("Agent 会话不存在".to_string()))?;
        if !run.status.is_terminal() {
            return Err(AppError::Validation(format!(
                "Agent 会话 `{run_id}` 仍在运行，不能确认清理"
            )));
        }
        if run.cleanup_confirmed {
            return Ok(run);
        }
        Ok(self
            .inner
            .database
            .confirm_agent_run_cleanup(&self.inner.project_key, run_id)?)
    }

    /// Re-check an unconfirmed cleanup boundary. Releases the session only
    /// after the retained containment reports empty; a backend without a
    /// retained handle stays blocked and returns a clear error.
    pub fn retry_cleanup(&self) -> Result<(), AppError> {
        let mut state = self.lifecycle();
        let Some(active) = state.active.as_mut() else {
            return Ok(());
        };
        if active.running {
            return Err(AppError::Validation(
                "Agent 会话仍在运行，不能确认进程树清理".to_string(),
            ));
        }
        if active.cleanup_confirmed {
            return Ok(());
        }
        if let Some(finish) = active.pending_finish.clone() {
            let run_id = active.token.run_id.clone();
            if let Err(error) =
                self.inner
                    .database
                    .finish_agent_run(&self.inner.project_key, &run_id, &finish)
            {
                let existing = self
                    .inner
                    .database
                    .get_agent_run(&self.inner.project_key, &run_id)?;
                match existing {
                    Some(run)
                        if run.status.is_terminal() && terminal_matches_finish(&run, &finish) => {}
                    Some(run) if run.status.is_terminal() => {
                        return Err(AppError::Validation(format!(
                            "Agent 会话 `{run_id}` 的数据库终态为 `{}`（cleanup_confirmed={}），与待落库结果不一致",
                            run.status.as_str(),
                            run.cleanup_confirmed
                        )));
                    }
                    _ => return Err(error.into()),
                }
            }
            active.pending_finish = None;
            if finish.cleanup_confirmed {
                let token = active.token.clone();
                active.retained = None;
                active.cleanup_confirmed = true;
                state.active = None;
                state.last_completed = Some(token);
                return Ok(());
            }
        }
        let Some(containment) = active.retained.as_ref() else {
            return Err(AppError::Validation(format!(
                "Agent 会话 `{}` 没有可复查的 Containment 句柄，进程树清理仍未确认",
                active.token.run_id
            )));
        };
        let terminate_error = containment.terminate().err();
        let empty = match containment.is_empty() {
            Ok(true) => Ok(true),
            Ok(false) => containment
                .wait_for_empty(Duration::from_millis(250))
                .map(|()| true)
                .map_err(|error| error.to_string()),
            Err(error) => Err(error.to_string()),
        };
        match empty {
            Ok(true) => {
                self.inner
                    .database
                    .confirm_agent_run_cleanup(&self.inner.project_key, &active.token.run_id)?;
                let token = active.token.clone();
                active.retained = None;
                active.cleanup_confirmed = true;
                state.active = None;
                state.last_completed = Some(token);
                Ok(())
            }
            Ok(false) => Err(AppError::Validation(format!(
                "Agent 会话 `{}` 的进程树仍包含活动进程",
                active.token.run_id
            ))),
            Err(error) => {
                let terminate_detail = terminate_error
                    .map(|error| format!("；终止请求失败：{error}"))
                    .unwrap_or_default();
                Err(AppError::Validation(format!(
                    "无法确认 Agent 会话 `{}` 的进程树清理：{error}{terminate_detail}",
                    active.token.run_id
                )))
            }
        }
    }

    pub fn shutdown(&self) {
        let mut state = self.lifecycle();
        state.closed = true;
        if let Some(active) = state.active.as_ref() {
            active.cancel.store(true, Ordering::Relaxed);
        }
    }

    pub fn close(&self) -> Result<(), AppError> {
        let mut state = self.lifecycle();
        self.check_can_close_locked(&state)?;
        state.closed = true;
        if let Some(active) = state.active.as_ref() {
            active.cancel.store(true, Ordering::Relaxed);
        }
        Ok(())
    }

    pub fn is_closed(&self) -> bool {
        self.lifecycle().closed
    }

    fn lifecycle(&self) -> MutexGuard<'_, LifecycleState> {
        self.inner
            .lifecycle
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn validate_token(&self, token: &AgentRunToken) -> Result<(), AppError> {
        if token.generation != self.inner.generation {
            return Err(AppError::StaleGeneration {
                expected: token.generation,
                current: self.inner.generation,
            });
        }
        if token.project_key != self.inner.project_key {
            return Err(AppError::Validation(
                "Agent token 不属于当前项目".to_string(),
            ));
        }
        Ok(())
    }

    fn emit_current(&self, token: &AgentRunToken, kind: &str, value: String) {
        if token.generation != self.inner.generation || token.project_key != self.inner.project_key
        {
            return;
        }
        let current = {
            let state = self.lifecycle();
            state
                .active
                .as_ref()
                .is_some_and(|active| active.token == *token)
                || state.last_completed.as_ref() == Some(token)
        };
        if !current {
            return;
        }
        self.emit(token, kind, value);
    }

    fn emit(&self, token: &AgentRunToken, kind: &str, value: String) {
        let event = AgentEvent {
            project_key: token.project_key.clone(),
            run_id: token.run_id.clone(),
            generation: token.generation,
            kind: kind.to_string(),
            value,
        };
        let mut senders = self
            .inner
            .events
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        senders.retain(|sender| sender.send(event.clone()).is_ok());
    }

    fn active_running(&self, token: &AgentRunToken) -> bool {
        self.lifecycle().active.as_ref().is_some_and(|active| {
            active.token == *token
                && active.running
                && active.token.generation == self.inner.generation
        })
    }

    fn append_message(
        &self,
        token: &AgentRunToken,
        role: AgentMessageRole,
        kind: AgentMessageKind,
        text: &str,
        payload_json: Option<String>,
    ) {
        let _ = self.inner.database.append_agent_message(
            &self.inner.project_key,
            &token.run_id,
            &NewAgentMessage {
                role,
                kind,
                text: text.to_string(),
                payload_json,
            },
        );
    }

    fn append_text(
        &self,
        token: &AgentRunToken,
        role: AgentMessageRole,
        kind: AgentMessageKind,
        text: &str,
    ) {
        if text.is_empty() {
            return;
        }
        for chunk in split_utf8_chunks(text, MAX_AGENT_MESSAGE_BYTES) {
            self.append_message(token, role, kind, chunk, None);
        }
    }

    fn publish_notice(&self, token: &AgentRunToken, text: &str) {
        if text.is_empty() || !self.active_running(token) {
            return;
        }
        self.append_text(
            token,
            AgentMessageRole::System,
            AgentMessageKind::Notice,
            text,
        );
        self.emit_current(token, "notice", text.to_string());
    }

    fn handle_event(&self, token: &AgentRunToken, kind: &str, value: &str) {
        if !self.active_running(token) {
            return;
        }
        match kind {
            "text" => {
                if value.is_empty() {
                    return;
                }
                self.append_text(
                    token,
                    AgentMessageRole::Assistant,
                    AgentMessageKind::Text,
                    value,
                );
                self.emit_current(token, kind, value.to_string());
            }
            "notice" => {
                if value.is_empty() {
                    return;
                }
                self.append_text(
                    token,
                    AgentMessageRole::System,
                    AgentMessageKind::Notice,
                    value,
                );
                self.emit_current(token, kind, value.to_string());
            }
            "permission" => match serde_json::from_str::<PermissionEventPayload>(value) {
                Ok(payload) => {
                    let title = payload.title.clone();
                    let options = payload.options.clone();
                    let request = NewAgentPermissionRequest {
                        id: payload.id.clone(),
                        title: title.clone(),
                        options,
                    };
                    match self.inner.database.record_agent_permission_request(
                        &self.inner.project_key,
                        &token.run_id,
                        &request,
                    ) {
                        Ok(_) => {
                            let payload_json = serde_json::to_string(&payload).ok();
                            self.append_message(
                                token,
                                AgentMessageRole::Tool,
                                AgentMessageKind::Permission,
                                &title,
                                payload_json,
                            );
                            self.emit_current(token, kind, value.to_string());
                        }
                        Err(error) => {
                            self.publish_notice(token, &format!("无法记录权限请求：{error}"));
                            if let Some(reject) = payload
                                .options
                                .iter()
                                .find(|option| option.kind.starts_with("reject"))
                            {
                                if let Some(active) = self.lifecycle().active.as_ref() {
                                    let _ = active.permissions.respond(&payload.id, &reject.id);
                                }
                            }
                        }
                    }
                }
                Err(error) => {
                    self.publish_notice(token, &format!("Agent 返回了无法解析的权限请求：{error}"));
                }
            },
            "diff" => match serde_json::from_str::<ChangePayload>(value) {
                Ok(payload) => {
                    let mut change: AcpChange = payload.into();
                    change.path = normalize_change_path(&self.inner.root, &change.path);
                    let payload = match serde_json::to_string(&ChangePayload::from(&change)) {
                        Ok(payload) => payload,
                        Err(_) => return,
                    };
                    {
                        let mut state = self.lifecycle();
                        let Some(active) = state
                            .active
                            .as_mut()
                            .filter(|active| active.token == *token && active.running)
                        else {
                            return;
                        };
                        active.diffs.retain(|existing| {
                            !(existing.path == change.path
                                && existing.tool_call_id == change.tool_call_id)
                        });
                        active.diffs.push(change);
                    }
                    self.append_message(
                        token,
                        AgentMessageRole::Tool,
                        AgentMessageKind::Diff,
                        "",
                        Some(payload.clone()),
                    );
                    self.emit_current(token, kind, payload);
                }
                Err(_) => self.emit_current(token, kind, value.to_string()),
            },
            "tool" => {
                let payload = serde_json::from_str::<serde_json::Value>(value)
                    .ok()
                    .map(|_| value.to_string());
                let text = if payload.is_some() { "" } else { value };
                self.append_message(
                    token,
                    AgentMessageRole::Tool,
                    AgentMessageKind::Tool,
                    text,
                    payload,
                );
                self.emit_current(token, kind, value.to_string());
            }
            _ => self.emit_current(token, kind, value.to_string()),
        }
    }

    fn current_diffs(&self, token: &AgentRunToken) -> Vec<AcpChange> {
        self.lifecycle()
            .active
            .as_ref()
            .filter(|active| active.token == *token)
            .map(|active| active.diffs.clone())
            .unwrap_or_default()
    }

    fn persist_changes(&self, token: &AgentRunToken, changes: &[AcpChange]) {
        let existing_ids: Vec<String> = self
            .inner
            .database
            .agent_run_detail(&self.inner.project_key, &token.run_id)
            .ok()
            .flatten()
            .map(|detail| {
                detail
                    .file_changes
                    .into_iter()
                    .map(|change| change.id)
                    .collect()
            })
            .unwrap_or_default();
        for (index, change) in changes.iter().enumerate() {
            if index >= MAX_AGENT_FILE_CHANGES_PER_RUN {
                self.publish_notice(
                    token,
                    &format!("文件变更超过 {MAX_AGENT_FILE_CHANGES_PER_RUN} 条上限，其余未记录"),
                );
                break;
            }
            let id = format!("change-{}", index + 1);
            if existing_ids.contains(&id) {
                continue;
            }
            if !database_safe_path(&change.path) {
                self.publish_notice(
                    token,
                    &format!("文件变更不在项目安全路径内，未记录：{}", change.path),
                );
                continue;
            }
            if change.path.len() > MAX_AGENT_FILE_PATH_BYTES
                || change.new_text.len() > MAX_AGENT_FILE_TEXT_BYTES
                || change
                    .old_text
                    .as_ref()
                    .is_some_and(|text| text.len() > MAX_AGENT_FILE_TEXT_BYTES)
            {
                self.publish_notice(
                    token,
                    &format!("文件变更超过存储上限，未记录：{}", change.path),
                );
                continue;
            }
            let record = NewAgentFileChange {
                id,
                path: change.path.clone(),
                old_text: change.old_text.clone(),
                new_text: change.new_text.clone(),
                status: if change.applied {
                    AgentFileChangeStatus::Applied
                } else {
                    AgentFileChangeStatus::Pending
                },
            };
            if let Err(error) = self.inner.database.record_agent_file_change(
                &self.inner.project_key,
                &token.run_id,
                &record,
            ) {
                self.publish_notice(token, &format!("无法记录文件变更：{error}"));
            }
        }
    }

    fn persist_outcome_messages(&self, token: &AgentRunToken, text: &str, notices: &[String]) {
        let existing = self
            .inner
            .database
            .agent_run_detail(&self.inner.project_key, &token.run_id)
            .ok()
            .flatten();
        let has_assistant_text = existing.as_ref().is_some_and(|detail| {
            detail.messages.iter().any(|message| {
                message.role == AgentMessageRole::Assistant
                    && message.kind == AgentMessageKind::Text
            })
        });
        let mut notice_counts = HashMap::<String, usize>::new();
        if let Some(detail) = existing {
            for message in detail.messages {
                if message.kind == AgentMessageKind::Notice {
                    *notice_counts.entry(message.text).or_default() += 1;
                }
            }
        }
        if !has_assistant_text && !text.is_empty() {
            self.append_text(
                token,
                AgentMessageRole::Assistant,
                AgentMessageKind::Text,
                text,
            );
        }
        for notice in notices {
            if let Some(count) = notice_counts.get_mut(notice) {
                if *count > 0 {
                    *count -= 1;
                    continue;
                }
            }
            self.append_text(
                token,
                AgentMessageRole::System,
                AgentMessageKind::Notice,
                notice,
            );
        }
    }

    fn finish_worker(
        &self,
        token: AgentRunToken,
        cancel: Arc<AtomicBool>,
        result: Result<SessionOutcome, SessionFailure>,
        retained: Option<Containment>,
    ) {
        let was_cancelled = cancel.load(Ordering::Relaxed);
        let fallback_changes = self.current_diffs(&token);
        let (status, error, cleanup_confirmed, stop_reason, text, notices, changes) = match result {
            Ok(outcome) => {
                let cancelled = was_cancelled
                    || outcome.stop_reason.as_deref().is_some_and(|reason| {
                        reason.eq_ignore_ascii_case("cancelled")
                            || reason.eq_ignore_ascii_case("canceled")
                    });
                let status = if cancelled {
                    AgentRunStatus::Canceled
                } else {
                    AgentRunStatus::Succeeded
                };
                let changes = normalize_changes(&self.inner.root, &outcome.changes);
                (
                    status,
                    None,
                    outcome.cleanup_confirmed,
                    outcome.stop_reason,
                    outcome.text,
                    outcome.notices,
                    changes,
                )
            }
            Err(failure) => {
                let status = if was_cancelled {
                    AgentRunStatus::Canceled
                } else {
                    AgentRunStatus::Failed
                };
                (
                    status,
                    Some(failure.message),
                    failure.cleanup_confirmed,
                    None,
                    String::new(),
                    Vec::new(),
                    fallback_changes,
                )
            }
        };
        self.persist_outcome_messages(&token, &text, &notices);
        self.persist_changes(&token, &changes);
        let (finish_error, finish) = {
            let mut state = self.lifecycle();
            let finish = AgentFinish {
                status,
                error: error.clone(),
                cleanup_confirmed,
            };
            let finish_error = self
                .inner
                .database
                .finish_agent_run(&self.inner.project_key, &token.run_id, &finish)
                .err();
            if let Some(active) = state.active.as_mut().filter(|active| active.token == token) {
                active.running = false;
                active.retained = retained;
                active.diffs.clear();
                if finish_error.is_none() {
                    active.pending_finish = None;
                    active.cleanup_confirmed = cleanup_confirmed;
                    if cleanup_confirmed {
                        state.active = None;
                    }
                    state.last_completed = Some(token.clone());
                } else {
                    active.cleanup_confirmed = false;
                    active.pending_finish = Some(finish.clone());
                }
            }
            (finish_error, finish)
        };
        let confirmed = finish.cleanup_confirmed && finish_error.is_none();
        if let Some(finish_error) = finish_error {
            let message = format!("无法写入 Agent 会话终态：{finish_error}");
            self.append_text(
                &token,
                AgentMessageRole::System,
                AgentMessageKind::Notice,
                &message,
            );
            self.emit_current(&token, "notice", message);
        }
        let payload = serde_json::json!({
            "run_id": token.run_id,
            "status": status.as_str(),
            "error": error,
            "cleanup_confirmed": confirmed,
            "stop_reason": stop_reason,
            "text": text,
            "notices": notices,
            "changes": changes,
        });
        self.emit_current(&token, AGENT_FINISHED_EVENT, payload.to_string());
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct PermissionEventPayload {
    id: String,
    title: String,
    options: Vec<AgentPermissionOption>,
}

#[derive(Debug, Serialize, Deserialize)]
struct ChangePayload {
    path: String,
    old_text: Option<String>,
    new_text: String,
    #[serde(default)]
    applied: bool,
    #[serde(default)]
    tool_call_id: Option<String>,
}

impl From<ChangePayload> for AcpChange {
    fn from(payload: ChangePayload) -> Self {
        Self {
            path: payload.path,
            old_text: payload.old_text,
            new_text: payload.new_text,
            applied: payload.applied,
            tool_call_id: payload.tool_call_id,
        }
    }
}

impl From<&AcpChange> for ChangePayload {
    fn from(change: &AcpChange) -> Self {
        Self {
            path: change.path.clone(),
            old_text: change.old_text.clone(),
            new_text: change.new_text.clone(),
            applied: change.applied,
            tool_call_id: change.tool_call_id.clone(),
        }
    }
}

async fn run_worker(
    weak: Weak<AgentInner>,
    token: AgentRunToken,
    request: AgentRunRequest,
    cancel: Arc<AtomicBool>,
    permissions: PermissionBroker,
) {
    let Some(inner) = weak.upgrade() else {
        return;
    };
    let root = inner.root.clone();
    drop(inner);
    let session_request = SessionRequest {
        runtime: request.runtime,
        program: request.program,
        args: request.args,
        cwd: root,
        prompt: request.prompt,
        timeout_secs: request.timeout_secs,
        model: request.model,
        reasoning: request.reasoning,
        config: request.config,
        permission: request.permission,
    };
    let event_weak = weak.clone();
    let event_token = token.clone();
    let on_event: EventCallback = Arc::new(move |kind, value| {
        let Some(inner) = event_weak.upgrade() else {
            return;
        };
        let context = AgentContext {
            inner,
            _runtime: None,
        };
        context.handle_event(&event_token, kind, value);
    });
    let mut retained = None;
    let result = run_session(
        session_request,
        on_event,
        Arc::clone(&cancel),
        permissions,
        &mut retained,
    )
    .await;
    let Some(inner) = weak.upgrade() else {
        return;
    };
    let context = AgentContext {
        inner,
        _runtime: None,
    };
    context.finish_worker(token, cancel, result, retained);
}

fn next_run_id() -> String {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or_default();
    let sequence = NEXT_RUN_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    format!("agent-{millis}-{sequence}")
}

fn store_permission_policy(policy: PermissionPolicy) -> AgentPermissionPolicy {
    match policy {
        PermissionPolicy::Ask => AgentPermissionPolicy::Ask,
        PermissionPolicy::Auto => AgentPermissionPolicy::Auto,
        PermissionPolicy::ReadOnly => AgentPermissionPolicy::ReadOnly,
    }
}

fn normalize_changes(root: &Path, changes: &[AcpChange]) -> Vec<AcpChange> {
    let mut normalized = Vec::new();
    for change in changes {
        let mut change = change.clone();
        change.path = normalize_change_path(root, &change.path);
        normalized.retain(|existing: &AcpChange| {
            !(existing.path == change.path && existing.tool_call_id == change.tool_call_id)
        });
        normalized.push(change);
    }
    normalized
}

fn database_safe_path(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= MAX_AGENT_FILE_PATH_BYTES
        && is_safe_relative(path)
        && !Path::new(path).is_absolute()
        && !path.chars().any(char::is_control)
        && path
            .split(['/', '\\'])
            .all(|part| !part.is_empty() && part != "." && part != "..")
}

#[derive(Clone, Copy)]
struct AgentTextFormat {
    encoding: &'static Encoding,
    bom: bool,
}

impl Default for AgentTextFormat {
    fn default() -> Self {
        Self {
            encoding: UTF_8,
            bom: false,
        }
    }
}

#[derive(Clone, Copy)]
enum AgentLineEnding {
    Lf,
    CrLf,
    Cr,
}

impl AgentLineEnding {
    fn detect(text: &str) -> Self {
        if text.as_bytes().windows(2).any(|pair| pair == b"\r\n") {
            Self::CrLf
        } else if text.contains('\n') {
            Self::Lf
        } else if text.contains('\r') {
            Self::Cr
        } else {
            Self::Lf
        }
    }

    fn apply(self, text: &str) -> String {
        let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
        match self {
            Self::Lf => normalized,
            Self::CrLf => normalized.replace('\n', "\r\n"),
            Self::Cr => normalized.replace('\n', "\r"),
        }
    }
}

struct DecodedAgentText {
    text: String,
    format: AgentTextFormat,
    line_ending: AgentLineEnding,
}

struct ExistingAgentFile {
    text: String,
    format: AgentTextFormat,
    line_ending: AgentLineEnding,
    bytes: Vec<u8>,
    canonical: PathBuf,
}

/// Apply one Agent-proposed edit directly to a file inside `root`.
///
/// Path traversal, protected project metadata, symlink/reparse targets,
/// conflicting file content, binary files, and edits over 16 MiB are
/// rejected. Existing files keep their encoding, BOM, and line-ending style.
pub fn apply_agent_change(
    root: &Path,
    relative_path: &str,
    old_text: Option<&str>,
    new_text: &str,
) -> Result<AppliedAgentChange, AppError> {
    apply_agent_change_with_options(root, relative_path, old_text, new_text, false)
}

fn apply_agent_change_with_options(
    root: &Path,
    relative_path: &str,
    old_text: Option<&str>,
    new_text: &str,
    allow_identical_existing: bool,
) -> Result<AppliedAgentChange, AppError> {
    let root = fs::canonicalize(root)
        .map_err(|error| AppError::Io(format!("cannot resolve project root: {error}")))?;
    if !root.is_dir() {
        return Err(AppError::Validation(format!(
            "项目路径不是目录：{}",
            root.display()
        )));
    }
    let normalized = relative_path.replace('\\', "/");
    let components: Vec<&str> = normalized.split('/').collect();
    let drive_prefixed = normalized.len() >= 2
        && normalized.as_bytes()[0].is_ascii_alphabetic()
        && normalized.as_bytes()[1] == b':';
    let unsafe_path = normalized.is_empty()
        || normalized.starts_with('/')
        || drive_prefixed
        || Path::new(&normalized).is_absolute()
        || !is_safe_relative(&normalized)
        || components.is_empty()
        || components.iter().any(|part| {
            part.is_empty()
                || *part == "."
                || *part == ".."
                || part.chars().any(char::is_control)
                || is_protected_component(part)
        });
    if unsafe_path {
        return Err(AppError::Validation(
            "Agent 修改路径不可写入项目内该位置".to_string(),
        ));
    }
    if new_text.len() as u64 > MAX_AGENT_TEXT_FILE_BYTES
        || old_text.is_some_and(|text| text.len() as u64 > MAX_AGENT_TEXT_FILE_BYTES)
    {
        return Err(AppError::Validation(format!(
            "Agent 修改超过 {}，未应用",
            size_limit_text()
        )));
    }
    let file_name = *components
        .last()
        .ok_or_else(|| AppError::Validation("Agent 修改缺少文件名".to_string()))?;
    let parent_components = &components[..components.len() - 1];
    let parent = resolve_change_parent(&root, parent_components)?;
    let target = parent.join(file_name);
    let existing = match fs::symlink_metadata(&target) {
        Ok(metadata) => {
            if is_link_or_reparse(&metadata) {
                return Err(AppError::Validation("拒绝写入符号链接目标".to_string()));
            }
            if !metadata.is_file() {
                return Err(AppError::Validation(
                    "Agent 修改目标不是普通文件".to_string(),
                ));
            }
            let canonical = fs::canonicalize(&target).map_err(|error| {
                AppError::Io(format!("无法解析目标文件 {}: {error}", target.display()))
            })?;
            if !canonical.starts_with(&root) {
                return Err(AppError::Validation(
                    "Agent 修改目标越出了项目目录".to_string(),
                ));
            }
            if canonical_target_protected(&root, &canonical) {
                return Err(AppError::Validation(
                    "Agent 修改目标解析为受保护的项目文件".to_string(),
                ));
            }
            if metadata.len() > MAX_AGENT_TEXT_FILE_BYTES {
                return Err(AppError::Validation(format!(
                    "目标文件超过 {}，未应用",
                    size_limit_text()
                )));
            }
            let bytes = read_agent_file_bytes(&canonical)?;
            let decoded = decode_agent_text(&bytes).map_err(AppError::Validation)?;
            Some(ExistingAgentFile {
                text: decoded.text,
                format: decoded.format,
                line_ending: decoded.line_ending,
                bytes,
                canonical,
            })
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => {
            return Err(AppError::Io(format!(
                "无法检查目标文件 {}: {error}",
                target.display()
            )));
        }
    };
    let format = existing
        .as_ref()
        .map(|file| file.format)
        .unwrap_or_default();
    let converted = existing
        .as_ref()
        .map(|file| file.line_ending.apply(new_text))
        .unwrap_or_else(|| new_text.to_string());
    if let Some(current) = existing.as_ref() {
        if current.text == converted {
            if old_text.is_some() {
                return Ok(AppliedAgentChange {
                    path: normalized,
                    created: false,
                });
            }
            if allow_identical_existing {
                return Ok(AppliedAgentChange {
                    path: normalized,
                    created: true,
                });
            }
        }
    }
    match (&existing, old_text) {
        (Some(current), Some(expected)) if current.text == expected => {}
        (Some(_), None) => {
            return Err(AppError::Validation(
                "目标文件已存在，不能按新建文件应用".to_string(),
            ));
        }
        (Some(_), Some(_)) => {
            return Err(AppError::Validation(
                "文件内容已变化，未应用；请重新读取并核对".to_string(),
            ));
        }
        (None, Some(_)) => {
            return Err(AppError::Validation(
                "目标文件不存在，无法按旧文本应用".to_string(),
            ));
        }
        (None, None) => {}
    }
    let encoded = encode_agent_text(&converted, format).map_err(AppError::Validation)?;
    if encoded.len() as u64 > MAX_AGENT_TEXT_FILE_BYTES {
        return Err(AppError::Validation(format!(
            "修改后文件超过 {}，未应用",
            size_limit_text()
        )));
    }
    let (temp, mut file) = create_agent_temp_file(&parent)?;
    if let Err(error) = file.write_all(&encoded).and_then(|_| file.sync_all()) {
        drop(file);
        let _ = fs::remove_file(&temp);
        return Err(AppError::Io(format!("无法写入临时文件: {error}")));
    }
    drop(file);
    #[cfg(unix)]
    if existing.is_some() {
        use std::os::unix::fs::PermissionsExt;
        let permissions = match fs::metadata(&target) {
            Ok(metadata) => fs::Permissions::from_mode(metadata.permissions().mode()),
            Err(error) => {
                let _ = fs::remove_file(&temp);
                return Err(AppError::Io(format!("无法读取目标文件权限: {error}")));
            }
        };
        if let Err(error) = fs::set_permissions(&temp, permissions) {
            let _ = fs::remove_file(&temp);
            return Err(AppError::Io(format!("无法保留目标文件权限: {error}")));
        }
    }
    let publish_result = (|| -> Result<(), AppError> {
        let current_parent = resolve_change_parent(&root, parent_components)?;
        if current_parent != parent {
            return Err(AppError::Validation(
                "目标父目录在应用前发生变化，未应用".to_string(),
            ));
        }
        match existing.as_ref() {
            Some(current) => {
                publish_agent_replace(&temp, &target, &current.canonical, &current.bytes, &root)
            }
            None => publish_agent_new(&temp, &target),
        }
    })();
    if publish_result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    publish_result?;
    Ok(AppliedAgentChange {
        path: normalized,
        created: existing.is_none(),
    })
}

fn size_limit_text() -> String {
    format!("{} MiB", MAX_AGENT_TEXT_FILE_BYTES / (1024 * 1024))
}

fn resolve_change_parent(root: &Path, components: &[&str]) -> Result<PathBuf, AppError> {
    let root_metadata = fs::symlink_metadata(root)
        .map_err(|error| AppError::Io(format!("项目目录不可用: {error}")))?;
    if is_link_or_reparse(&root_metadata) || !root_metadata.is_dir() {
        return Err(AppError::Validation(
            "项目目录在应用前发生变化，未应用".to_string(),
        ));
    }
    let canonical_root =
        fs::canonicalize(root).map_err(|error| AppError::Io(format!("项目目录不可用: {error}")))?;
    if canonical_root != root {
        return Err(AppError::Validation(
            "项目目录在应用前发生变化，未应用".to_string(),
        ));
    }
    let mut current = root.to_path_buf();
    for component in components {
        current.push(component);
        let metadata = match fs::symlink_metadata(&current) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Err(AppError::Validation("目标文件的父目录不存在".to_string()));
            }
            Err(error) => {
                return Err(AppError::Io(format!(
                    "无法检查目标父目录 {}: {error}",
                    current.display()
                )));
            }
        };
        if is_link_or_reparse(&metadata) {
            return Err(AppError::Validation(
                "拒绝写入符号链接或重解析点目录".to_string(),
            ));
        }
        if !metadata.is_dir() {
            return Err(AppError::Validation("目标文件的父目录不是目录".to_string()));
        }
    }
    let canonical = fs::canonicalize(&current)
        .map_err(|error| AppError::Io(format!("目标父目录不可用: {error}")))?;
    if !canonical.starts_with(root) {
        return Err(AppError::Validation(
            "Agent 修改路径越出了项目目录".to_string(),
        ));
    }
    Ok(canonical)
}

fn canonical_target_protected(root: &Path, canonical: &Path) -> bool {
    let Ok(relative) = canonical.strip_prefix(root) else {
        return true;
    };
    let mut has_component = false;
    for component in relative.components() {
        match component {
            Component::Normal(name) => {
                has_component = true;
                if is_protected_component(&name.to_string_lossy()) {
                    return true;
                }
            }
            _ => return true,
        }
    }
    !has_component
}

fn is_link_or_reparse(metadata: &fs::Metadata) -> bool {
    if metadata.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    {
        false
    }
}

fn is_protected_component(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower == "project.yaml"
        || lower == ".git"
        || lower == ".heron"
        || lower == ".heron-ref"
        || lower == ".heron.lock"
        || lower.starts_with(".heron-")
        || platform_name_conflicts(name)
}

#[cfg(windows)]
fn platform_name_conflicts(name: &str) -> bool {
    if name.contains(':') || name.ends_with('.') || name.ends_with(' ') {
        return true;
    }
    let base = name
        .split('.')
        .next()
        .unwrap_or(name)
        .trim_end_matches(['.', ' '])
        .to_ascii_uppercase();
    matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (base.len() == 4
            && (base.starts_with("COM") || base.starts_with("LPT"))
            && matches!(base.as_bytes()[3], b'1'..=b'9'))
}

#[cfg(not(windows))]
fn platform_name_conflicts(_name: &str) -> bool {
    false
}

fn read_agent_file_bytes(path: &Path) -> Result<Vec<u8>, AppError> {
    let file =
        fs::File::open(path).map_err(|error| AppError::Io(format!("无法读取目标文件: {error}")))?;
    let metadata = file
        .metadata()
        .map_err(|error| AppError::Io(format!("无法读取目标文件: {error}")))?;
    if !metadata.is_file() {
        return Err(AppError::Validation("目标不是普通文件".to_string()));
    }
    if metadata.len() > MAX_AGENT_TEXT_FILE_BYTES {
        return Err(AppError::Validation(format!(
            "目标文件超过 {}，未应用",
            size_limit_text()
        )));
    }
    let mut bytes = Vec::new();
    file.take(MAX_AGENT_TEXT_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| AppError::Io(format!("无法读取目标文件: {error}")))?;
    if bytes.len() as u64 > MAX_AGENT_TEXT_FILE_BYTES {
        return Err(AppError::Validation(format!(
            "目标文件超过 {}，未应用",
            size_limit_text()
        )));
    }
    Ok(bytes)
}

fn looks_binary(bytes: &[u8]) -> bool {
    let sample = &bytes[..bytes.len().min(BINARY_SAMPLE_BYTES)];
    if sample.contains(&0) {
        return true;
    }
    if sample.is_empty() {
        return false;
    }
    let control = sample
        .iter()
        .filter(|byte| {
            **byte < 0x20 && !matches!(**byte, b'\t' | b'\n' | b'\r' | 0x0b | 0x0c | 0x1b)
        })
        .count();
    control.saturating_mul(100) > sample.len().saturating_mul(BINARY_CONTROL_PERCENT)
}

fn decode_agent_text(bytes: &[u8]) -> Result<DecodedAgentText, String> {
    let (text, format) = if let Some((encoding, bom_len)) = Encoding::for_bom(bytes) {
        let (text, had_errors) = encoding.decode_without_bom_handling(&bytes[bom_len..]);
        if had_errors {
            return Err("文件内容不是可识别的文本编码".to_string());
        }
        (
            text.into_owned(),
            AgentTextFormat {
                encoding,
                bom: true,
            },
        )
    } else {
        if looks_binary(bytes) {
            return Err("这是二进制文件，不能以文本方式打开".to_string());
        }
        if let Ok(text) = std::str::from_utf8(bytes) {
            (text.to_string(), AgentTextFormat::default())
        } else {
            let mut detector =
                chardetng::EncodingDetector::new(chardetng::Iso2022JpDetection::Deny);
            detector.feed(bytes, true);
            let encoding = detector.guess(None, chardetng::Utf8Detection::Deny);
            if std::ptr::eq(encoding, UTF_8)
                || std::ptr::eq(encoding, UTF_16LE)
                || std::ptr::eq(encoding, UTF_16BE)
                || encoding == encoding_rs::REPLACEMENT
            {
                return Err("文件内容不是可识别的文本编码".to_string());
            }
            let (text, had_errors) = encoding.decode_without_bom_handling(bytes);
            if had_errors {
                return Err("文件内容不是可识别的文本编码".to_string());
            }
            (
                text.into_owned(),
                AgentTextFormat {
                    encoding,
                    bom: false,
                },
            )
        }
    };
    let line_ending = AgentLineEnding::detect(&text);
    Ok(DecodedAgentText {
        text,
        format,
        line_ending,
    })
}

fn encode_agent_text(text: &str, format: AgentTextFormat) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::with_capacity(text.len() + 3);
    if format.bom {
        if std::ptr::eq(format.encoding, UTF_8) {
            bytes.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
        } else if std::ptr::eq(format.encoding, UTF_16LE) {
            bytes.extend_from_slice(&[0xFF, 0xFE]);
        } else if std::ptr::eq(format.encoding, UTF_16BE) {
            bytes.extend_from_slice(&[0xFE, 0xFF]);
        }
    }
    if std::ptr::eq(format.encoding, UTF_16LE) {
        for unit in text.encode_utf16() {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
    } else if std::ptr::eq(format.encoding, UTF_16BE) {
        for unit in text.encode_utf16() {
            bytes.extend_from_slice(&unit.to_be_bytes());
        }
    } else {
        let (encoded, _, had_errors) = format.encoding.encode(text);
        if had_errors {
            return Err(format!(
                "当前文件编码（{}）无法表示修改后的字符，未保存",
                format.encoding.name()
            ));
        }
        bytes.extend_from_slice(&encoded);
    }
    Ok(bytes)
}

fn create_agent_temp_file(parent: &Path) -> Result<(PathBuf, fs::File), AppError> {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or_default();
    for _ in 0..32 {
        let sequence = NEXT_TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let path = parent.join(format!(
            ".heron-apply-{}-{millis}-{sequence}",
            std::process::id()
        ));
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(file) => return Ok((path, file)),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => {
                return Err(AppError::Io(format!("无法创建临时文件: {error}")));
            }
        }
    }
    Err(AppError::Io("无法创建唯一的临时文件".to_string()))
}

fn publish_agent_replace(
    temp: &Path,
    target: &Path,
    expected_canonical: &Path,
    expected_bytes: &[u8],
    root: &Path,
) -> Result<(), AppError> {
    let metadata = fs::symlink_metadata(target)
        .map_err(|_| AppError::Validation("目标文件在应用前发生变化，未应用".to_string()))?;
    if is_link_or_reparse(&metadata) || !metadata.is_file() {
        return Err(AppError::Validation(
            "目标文件在应用前发生变化，未应用".to_string(),
        ));
    }
    let canonical = fs::canonicalize(target)
        .map_err(|_| AppError::Validation("目标文件在应用前发生变化，未应用".to_string()))?;
    if canonical != expected_canonical
        || !canonical.starts_with(root)
        || canonical_target_protected(root, &canonical)
    {
        return Err(AppError::Validation(
            "目标文件在应用前发生变化，未应用".to_string(),
        ));
    }
    let bytes = read_agent_file_bytes(&canonical).map_err(|_| {
        AppError::Validation("文件内容已变化，未应用；请重新读取并核对".to_string())
    })?;
    if bytes != expected_bytes {
        return Err(AppError::Validation(
            "文件内容已变化，未应用；请重新读取并核对".to_string(),
        ));
    }
    rename_with_retry(temp, target)
        .map_err(|error| AppError::Io(format!("无法替换目标文件: {error}")))
}

fn publish_agent_new(temp: &Path, target: &Path) -> Result<(), AppError> {
    match fs::symlink_metadata(target) {
        Ok(_) => {
            return Err(AppError::Validation("目标文件已出现，未应用".to_string()));
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(AppError::Io(format!(
                "无法复查新文件目标 {}: {error}",
                target.display()
            )));
        }
    }
    match fs::hard_link(temp, target) {
        Ok(()) => {
            let _ = fs::remove_file(temp);
            Ok(())
        }
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            Err(AppError::Validation("目标文件已出现，未应用".to_string()))
        }
        Err(link_error) => {
            let mut target_file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(target)
                .map_err(|error| {
                    if error.kind() == std::io::ErrorKind::AlreadyExists {
                        AppError::Validation("目标文件已出现，未应用".to_string())
                    } else {
                        AppError::Io(format!(
                            "无法发布新文件（硬链接失败: {link_error}）: {error}"
                        ))
                    }
                })?;
            let mut source = fs::File::open(temp)
                .map_err(|error| AppError::Io(format!("无法读取临时文件: {error}")))?;
            let result =
                std::io::copy(&mut source, &mut target_file).and_then(|_| target_file.sync_all());
            drop(target_file);
            if let Err(error) = result {
                let _ = fs::remove_file(target);
                return Err(AppError::Io(format!("无法写入新文件: {error}")));
            }
            let _ = fs::remove_file(temp);
            Ok(())
        }
    }
}

fn rename_with_retry(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut last = None;
    for attempt in 0..3 {
        match fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(error) => {
                last = Some(error);
                if attempt < 2 {
                    std::thread::sleep(Duration::from_millis(40));
                }
            }
        }
    }
    Err(last.expect("rename attempted at least once"))
}

/// Convert an adapter-reported path to a project-relative `/` path when it
/// names a location inside `root`. Paths outside the root remain normalized
/// with `/` so the UI can show why they are not writable.
pub fn normalize_change_path(root: &Path, path: &str) -> String {
    fn forward(value: &str) -> String {
        value.replace('\\', "/")
    }
    fn strip_verbatim(value: &str) -> &str {
        value
            .strip_prefix("//?/")
            .or_else(|| value.strip_prefix("//./"))
            .unwrap_or(value)
    }
    fn windows_style(value: &str) -> bool {
        let bytes = value.as_bytes();
        (bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':')
            || value.starts_with("//")
    }

    let raw = forward(path);
    if !raw.starts_with('/')
        && !(raw.len() >= 2 && raw.as_bytes()[0].is_ascii_alphabetic() && raw.as_bytes()[1] == b':')
    {
        return raw;
    }
    let path_clean = strip_verbatim(&raw).to_string();
    let root_clean =
        strip_verbatim(forward(&root.to_string_lossy()).trim_end_matches('/')).to_string();
    let case_insensitive = windows_style(&root_clean) || windows_style(&path_clean);
    let (root_cmp, path_cmp) = if case_insensitive {
        (
            root_clean.to_ascii_lowercase(),
            path_clean.to_ascii_lowercase(),
        )
    } else {
        (root_clean.clone(), path_clean.clone())
    };
    if path_cmp == root_cmp {
        return String::new();
    }
    let prefix = format!("{root_cmp}/");
    if path_cmp.starts_with(&prefix) {
        return path_clean[prefix.len()..]
            .trim_start_matches('/')
            .to_string();
    }
    path_clean
}

fn split_utf8_chunks(text: &str, max_bytes: usize) -> Vec<&str> {
    if text.len() <= max_bytes {
        return vec![text];
    }
    let mut chunks = Vec::new();
    let mut start = 0;
    while start < text.len() {
        let mut end = (start + max_bytes).min(text.len());
        while end > start && !text.is_char_boundary(end) {
            end -= 1;
        }
        if end == start {
            break;
        }
        chunks.push(&text[start..end]);
        start = end;
    }
    chunks
}

#[cfg(test)]
mod tests {
    use std::process::{Command, Stdio};

    use super::*;

    fn python_for_tests() -> PathBuf {
        let mut candidates = Vec::new();
        for key in ["HERON_TEST_PYTHON", "HERON_PYTHON"] {
            if let Some(value) = std::env::var_os(key) {
                candidates.push(PathBuf::from(value));
            }
        }
        if let Some(found) = heron_exec::find_python_on_path() {
            candidates.push(found);
        }
        for name in ["python3", "python"] {
            candidates.push(PathBuf::from(name));
        }
        if let Ok(output) = Command::new("uv").args(["python", "find"]).output() {
            if output.status.success() {
                let found = String::from_utf8_lossy(&output.stdout).trim().to_string();
                if !found.is_empty() {
                    candidates.push(PathBuf::from(found));
                }
            }
        }
        for candidate in candidates {
            if Command::new(&candidate)
                .args([
                    "-c",
                    "import sys; raise SystemExit(0 if sys.version_info >= (3, 9) else 1)",
                ])
                .output()
                .is_ok_and(|output| output.status.success())
            {
                return candidate;
            }
        }
        panic!("real Python 3.9+ is required for Agent tests; set HERON_TEST_PYTHON");
    }

    fn retained_sleeper() -> (std::process::Child, Containment) {
        let mut command = Command::new(python_for_tests());
        command
            .args(["-c", "import time; time.sleep(60)"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        Containment::prepare(&mut command);
        let child = command.spawn().expect("spawn sleep child");
        let containment = Containment::attach(child.id()).expect("attach containment");
        (child, containment)
    }

    #[test]
    fn unconfirmed_retained_cleanup_blocks_close_until_boundary_is_empty() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("project");
        let data = temp.path().join("data");
        fs::create_dir_all(&root).unwrap();
        let context = AgentContext::open(&root, &data).unwrap();
        let (mut child, containment) = retained_sleeper();
        context
            .inner
            .database
            .create_agent_run(
                &context.inner.project_key,
                &NewAgentRun {
                    id: "retained-run".to_string(),
                    runtime: "acp".to_string(),
                    permission_policy: AgentPermissionPolicy::Ask,
                    prompt: "retained cleanup".to_string(),
                },
            )
            .unwrap();
        context
            .inner
            .database
            .finish_agent_run(
                &context.inner.project_key,
                "retained-run",
                &AgentFinish {
                    status: AgentRunStatus::Failed,
                    error: Some("cleanup unconfirmed".to_string()),
                    cleanup_confirmed: false,
                },
            )
            .unwrap();
        let token = AgentRunToken {
            project_key: context.project_key().to_string(),
            run_id: "retained-run".to_string(),
            generation: context.generation(),
        };
        context.lifecycle().active = Some(ActiveRun {
            token: token.clone(),
            cancel: Arc::new(AtomicBool::new(false)),
            permissions: PermissionBroker::default(),
            running: false,
            cleanup_confirmed: false,
            retained: Some(containment),
            pending_finish: None,
            diffs: Vec::new(),
        });
        assert_eq!(context.cleanup_pending_token(), Some(token.clone()));
        assert!(context.ensure_can_close().is_err());
        assert!(context.acknowledge_cleanup("retained-run").is_err());
        assert!(context
            .start_run(AgentRunRequest::new(
                Runtime::Acp,
                python_for_tests(),
                "blocked until cleanup",
            ))
            .is_err());

        context.retry_cleanup().unwrap();
        let _ = child.wait();
        assert!(context.cleanup_pending_token().is_none());
        assert!(
            context
                .get_run("retained-run")
                .unwrap()
                .unwrap()
                .cleanup_confirmed
        );
        context.ensure_can_close().unwrap();
        context.close().unwrap();
    }

    #[test]
    fn unconfirmed_cleanup_without_retained_handle_stays_blocked() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("project");
        let data = temp.path().join("data");
        fs::create_dir_all(&root).unwrap();
        let context = AgentContext::open(&root, &data).unwrap();
        let token = AgentRunToken {
            project_key: context.project_key().to_string(),
            run_id: "unretained-run".to_string(),
            generation: context.generation(),
        };
        context.lifecycle().active = Some(ActiveRun {
            token: token.clone(),
            cancel: Arc::new(AtomicBool::new(false)),
            permissions: PermissionBroker::default(),
            running: false,
            cleanup_confirmed: false,
            retained: None,
            pending_finish: None,
            diffs: Vec::new(),
        });
        let error = context.retry_cleanup().unwrap_err().to_string();
        assert!(error.contains("Containment"), "{error}");
        assert!(context.ensure_can_close().is_err());
        assert_eq!(context.cleanup_pending_token(), Some(token));
    }

    #[test]
    fn closed_context_still_blocks_on_database_active_run() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("project");
        let data = temp.path().join("data");
        fs::create_dir_all(&root).unwrap();
        let context = AgentContext::open(&root, &data).unwrap();
        context
            .inner
            .database
            .create_agent_run(
                &context.inner.project_key,
                &NewAgentRun {
                    id: "db-active".to_string(),
                    runtime: "acp".to_string(),
                    permission_policy: AgentPermissionPolicy::Ask,
                    prompt: "still active in database".to_string(),
                },
            )
            .unwrap();
        context.shutdown();
        assert!(context.is_closed());
        assert!(context.ensure_can_close().is_err());
        context
            .inner
            .database
            .finish_agent_run(
                &context.inner.project_key,
                "db-active",
                &AgentFinish {
                    status: AgentRunStatus::Canceled,
                    error: None,
                    cleanup_confirmed: true,
                },
            )
            .unwrap();
        context.ensure_can_close().unwrap();
    }

    #[test]
    fn finish_persistence_failure_keeps_session_blocked_and_event_unconfirmed() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("project");
        let data = temp.path().join("data");
        fs::create_dir_all(&root).unwrap();
        let context = AgentContext::open(&root, &data).unwrap();
        let run_id = "finish-persist-fails";
        context
            .inner
            .database
            .create_agent_run(
                &context.inner.project_key,
                &NewAgentRun {
                    id: run_id.to_string(),
                    runtime: "acp".to_string(),
                    permission_policy: AgentPermissionPolicy::Ask,
                    prompt: "finish persistence failure".to_string(),
                },
            )
            .unwrap();
        context
            .inner
            .database
            .mark_agent_run_running(&context.inner.project_key, run_id)
            .unwrap();
        context
            .inner
            .database
            .finish_agent_run(
                &context.inner.project_key,
                run_id,
                &AgentFinish {
                    status: AgentRunStatus::Failed,
                    error: Some("already terminal".to_string()),
                    cleanup_confirmed: false,
                },
            )
            .unwrap();
        let token = AgentRunToken {
            project_key: context.project_key().to_string(),
            run_id: run_id.to_string(),
            generation: context.generation(),
        };
        context.lifecycle().active = Some(ActiveRun {
            token: token.clone(),
            cancel: Arc::new(AtomicBool::new(false)),
            permissions: PermissionBroker::default(),
            running: true,
            cleanup_confirmed: false,
            retained: None,
            pending_finish: None,
            diffs: Vec::new(),
        });
        let mut events = context.subscribe();
        context.finish_worker(
            token.clone(),
            Arc::new(AtomicBool::new(false)),
            Ok(SessionOutcome {
                text: "finished".to_string(),
                stop_reason: Some("end_turn".to_string()),
                notices: Vec::new(),
                changes: Vec::new(),
                cleanup_confirmed: true,
            }),
            None,
        );
        assert_eq!(context.cleanup_pending_token(), Some(token));
        let error = context.ensure_can_close().unwrap_err().to_string();
        assert!(error.contains("终态尚未写入数据库"), "{error}");
        let mut finished = None;
        while let Ok(event) = events.try_recv() {
            if event.kind == AGENT_FINISHED_EVENT {
                finished = Some(event);
            }
        }
        let event = finished.expect("finished event");
        let payload: serde_json::Value = serde_json::from_str(&event.value).unwrap();
        assert_eq!(payload["cleanup_confirmed"], serde_json::json!(false));
        let state = context.lifecycle();
        let active = state.active.as_ref().expect("active session retained");
        assert!(!active.running);
        assert!(!active.cleanup_confirmed);
        assert!(active.pending_finish.is_some());
    }

    #[test]
    fn retry_cleanup_persists_pending_terminal_state_before_releasing() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("project");
        let data = temp.path().join("data");
        fs::create_dir_all(&root).unwrap();
        let context = AgentContext::open(&root, &data).unwrap();
        let run_id = "pending-terminal";
        context
            .inner
            .database
            .create_agent_run(
                &context.inner.project_key,
                &NewAgentRun {
                    id: run_id.to_string(),
                    runtime: "acp".to_string(),
                    permission_policy: AgentPermissionPolicy::Ask,
                    prompt: "pending terminal persistence".to_string(),
                },
            )
            .unwrap();
        context
            .inner
            .database
            .mark_agent_run_running(&context.inner.project_key, run_id)
            .unwrap();
        let token = AgentRunToken {
            project_key: context.project_key().to_string(),
            run_id: run_id.to_string(),
            generation: context.generation(),
        };
        context.lifecycle().active = Some(ActiveRun {
            token: token.clone(),
            cancel: Arc::new(AtomicBool::new(false)),
            permissions: PermissionBroker::default(),
            running: false,
            cleanup_confirmed: false,
            retained: None,
            pending_finish: Some(AgentFinish {
                status: AgentRunStatus::Failed,
                error: Some("worker failed".to_string()),
                cleanup_confirmed: true,
            }),
            diffs: Vec::new(),
        });
        assert!(context.ensure_can_close().is_err());
        context.retry_cleanup().unwrap();
        let run = context.get_run(run_id).unwrap().unwrap();
        assert_eq!(run.status, AgentRunStatus::Failed);
        assert!(run.cleanup_confirmed);
        assert_eq!(run.error.as_deref(), Some("worker failed"));
        assert!(context.cleanup_pending_token().is_none());
        context.ensure_can_close().unwrap();
        context.close().unwrap();
    }

    #[test]
    fn retry_cleanup_accepts_matching_terminal_state_after_lost_commit_ack() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("project");
        let data = temp.path().join("data");
        fs::create_dir_all(&root).unwrap();
        let context = AgentContext::open(&root, &data).unwrap();
        let run_id = "lost-commit-ack";
        context
            .inner
            .database
            .create_agent_run(
                &context.inner.project_key,
                &NewAgentRun {
                    id: run_id.to_string(),
                    runtime: "acp".to_string(),
                    permission_policy: AgentPermissionPolicy::Ask,
                    prompt: "lost commit acknowledgement".to_string(),
                },
            )
            .unwrap();
        context
            .inner
            .database
            .mark_agent_run_running(&context.inner.project_key, run_id)
            .unwrap();
        let finish = AgentFinish {
            status: AgentRunStatus::Failed,
            error: Some("worker failed".to_string()),
            cleanup_confirmed: true,
        };
        context
            .inner
            .database
            .finish_agent_run(&context.inner.project_key, run_id, &finish)
            .unwrap();
        let token = AgentRunToken {
            project_key: context.project_key().to_string(),
            run_id: run_id.to_string(),
            generation: context.generation(),
        };
        context.lifecycle().active = Some(ActiveRun {
            token: token.clone(),
            cancel: Arc::new(AtomicBool::new(false)),
            permissions: PermissionBroker::default(),
            running: false,
            cleanup_confirmed: false,
            retained: None,
            pending_finish: Some(finish),
            diffs: Vec::new(),
        });
        assert!(context.ensure_can_close().is_err());
        context.retry_cleanup().unwrap();
        let run = context.get_run(run_id).unwrap().unwrap();
        assert_eq!(run.status, AgentRunStatus::Failed);
        assert!(run.cleanup_confirmed);
        assert!(context.cleanup_pending_token().is_none());
        assert!(context.unconfirmed_cleanup_run().unwrap().is_none());
        context.ensure_can_close().unwrap();
        context.close().unwrap();
    }

    #[test]
    fn retry_cleanup_rejects_conflicting_terminal_state() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("project");
        let data = temp.path().join("data");
        fs::create_dir_all(&root).unwrap();
        let context = AgentContext::open(&root, &data).unwrap();
        let run_id = "conflicting-terminal";
        context
            .inner
            .database
            .create_agent_run(
                &context.inner.project_key,
                &NewAgentRun {
                    id: run_id.to_string(),
                    runtime: "acp".to_string(),
                    permission_policy: AgentPermissionPolicy::Ask,
                    prompt: "conflicting terminal state".to_string(),
                },
            )
            .unwrap();
        context
            .inner
            .database
            .mark_agent_run_running(&context.inner.project_key, run_id)
            .unwrap();
        context
            .inner
            .database
            .finish_agent_run(
                &context.inner.project_key,
                run_id,
                &AgentFinish {
                    status: AgentRunStatus::Canceled,
                    error: None,
                    cleanup_confirmed: true,
                },
            )
            .unwrap();
        let token = AgentRunToken {
            project_key: context.project_key().to_string(),
            run_id: run_id.to_string(),
            generation: context.generation(),
        };
        context.lifecycle().active = Some(ActiveRun {
            token,
            cancel: Arc::new(AtomicBool::new(false)),
            permissions: PermissionBroker::default(),
            running: false,
            cleanup_confirmed: false,
            retained: None,
            pending_finish: Some(AgentFinish {
                status: AgentRunStatus::Failed,
                error: Some("worker failed".to_string()),
                cleanup_confirmed: true,
            }),
            diffs: Vec::new(),
        });
        let error = context.retry_cleanup().unwrap_err().to_string();
        assert!(error.contains("不一致"), "{error}");
        assert!(context.cleanup_pending_token().is_some());
        assert!(context.ensure_can_close().is_err());
    }

    #[test]
    fn retry_cleanup_persists_pending_state_before_confirming_containment() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("project");
        let data = temp.path().join("data");
        fs::create_dir_all(&root).unwrap();
        let context = AgentContext::open(&root, &data).unwrap();
        let run_id = "pending-with-containment";
        context
            .inner
            .database
            .create_agent_run(
                &context.inner.project_key,
                &NewAgentRun {
                    id: run_id.to_string(),
                    runtime: "acp".to_string(),
                    permission_policy: AgentPermissionPolicy::Ask,
                    prompt: "pending containment".to_string(),
                },
            )
            .unwrap();
        context
            .inner
            .database
            .mark_agent_run_running(&context.inner.project_key, run_id)
            .unwrap();
        let (mut child, containment) = retained_sleeper();
        let token = AgentRunToken {
            project_key: context.project_key().to_string(),
            run_id: run_id.to_string(),
            generation: context.generation(),
        };
        context.lifecycle().active = Some(ActiveRun {
            token,
            cancel: Arc::new(AtomicBool::new(false)),
            permissions: PermissionBroker::default(),
            running: false,
            cleanup_confirmed: false,
            retained: Some(containment),
            pending_finish: Some(AgentFinish {
                status: AgentRunStatus::Canceled,
                error: None,
                cleanup_confirmed: false,
            }),
            diffs: Vec::new(),
        });
        context.retry_cleanup().unwrap();
        let _ = child.wait();
        let run = context.get_run(run_id).unwrap().unwrap();
        assert_eq!(run.status, AgentRunStatus::Canceled);
        assert!(run.cleanup_confirmed);
        assert!(context.cleanup_pending_token().is_none());
        context.ensure_can_close().unwrap();
        context.close().unwrap();
    }
}
