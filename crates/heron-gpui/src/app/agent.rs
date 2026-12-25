use std::ops::Range;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use gpui::{
    div, fill, point, prelude::*, px, relative, rgb, size, AnyElement, Bounds, Context,
    CursorStyle, Element, ElementId, ElementInputHandler, Entity, FocusHandle, GlobalElementId,
    InspectorElementId, IntoElement, LayoutId, MouseButton, PaintQuad, ShapedLine, SharedString,
    Style, TextRun, UTF16Selection, Window,
};
use heron_app::{
    detect_local_agents, AgentEvent, AgentRunRequest, AgentRunToken, LocalAgent, PermissionPolicy,
    Runtime, AGENT_FINISHED_EVENT, AGENT_STARTED_EVENT, RUNTIME_DEFS,
};
use heron_store::{
    AgentFileChangeRecord, AgentFileChangeStatus, AgentMessageKind, AgentMessageRecord,
    AgentMessageRole, AgentPermissionRequestRecord, AgentPermissionStatus, AgentRunDetail,
    AgentRunRecord, AgentRunStatus,
};

use super::{
    code_font, next_char_boundary, normalize_path, offset_from_utf16, offset_to_utf16,
    previous_char_boundary, HeronApp, Status, Tone, ACCENT, ACCENT_SOFT, BORDER, ERROR, FAINT,
    MUTED, OK, PANEL, SIDEBAR, TEXT, WARN,
};

const AGENT_EVENT_POLL_INTERVAL: Duration = Duration::from_millis(40);
const VISIBLE_MESSAGE_LIMIT: usize = 120;
const VISIBLE_CHANGE_PREVIEW_CHARS: usize = 280;
pub(super) const AGENT_DOCK_WIDTH: f32 = 380.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AgentField {
    Prompt,
    Program,
    Args,
    Model,
    McpReceipt,
    McpName,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AgentCloseAction {
    Allow,
    WaitForCleanup,
    BlockedCleanup,
}

#[derive(Clone)]
pub(super) struct AgentUiState {
    pub(super) open: bool,
    pub(super) config_open: bool,
    pub(super) history_open: bool,
    pub(super) active_field: Option<AgentField>,
    pub(super) cursor: usize,
    pub(super) anchor: Option<usize>,
    pub(super) marked_range: Option<Range<usize>>,
    pub(super) last_layout: Option<ShapedLine>,
    pub(super) last_bounds: Option<Bounds<gpui::Pixels>>,
    pub(super) runtime_id: String,
    pub(super) program: String,
    pub(super) args: String,
    pub(super) model: String,
    pub(super) permission: PermissionPolicy,
    pub(super) detected: Vec<LocalAgent>,
    pub(super) detected_loaded: bool,
    pub(super) prompt: String,
    pub(super) runs: Vec<AgentRunRecord>,
    pub(super) runs_loaded: bool,
    pub(super) runs_error: Option<String>,
    pub(super) list_request: u64,
    pub(super) selected_run_id: Option<String>,
    pub(super) detail: Option<AgentRunDetail>,
    pub(super) detail_for_run_id: Option<String>,
    pub(super) detail_request: u64,
    pub(super) detail_loading: bool,
    pub(super) detail_error: Option<String>,
    pub(super) active_token: Option<AgentRunToken>,
    pub(super) running: bool,
    pub(super) cleanup_run_id: Option<String>,
    pub(super) cleanup_in_memory: bool,
    pub(super) cleanup_error: Option<String>,
    pub(super) starting: bool,
    pub(super) stopping: bool,
    pub(super) permission_busy: Option<String>,
    pub(super) change_busy: Option<String>,
    pub(super) cleanup_busy: bool,
    pub(super) confirm_clear: bool,
    pub(super) confirm_cleanup_ack: bool,
    pub(super) error: Option<String>,
    pub(super) notice: Option<String>,
    pub(super) link_error: Option<String>,
}

impl Default for AgentUiState {
    fn default() -> Self {
        Self {
            open: false,
            config_open: false,
            history_open: false,
            active_field: None,
            cursor: 0,
            anchor: None,
            marked_range: None,
            last_layout: None,
            last_bounds: None,
            runtime_id: "acp".to_string(),
            program: String::new(),
            args: String::new(),
            model: String::new(),
            permission: PermissionPolicy::Ask,
            detected: Vec::new(),
            detected_loaded: false,
            prompt: String::new(),
            runs: Vec::new(),
            runs_loaded: false,
            runs_error: None,
            list_request: 0,
            selected_run_id: None,
            detail: None,
            detail_for_run_id: None,
            detail_request: 0,
            detail_loading: false,
            detail_error: None,
            active_token: None,
            running: false,
            cleanup_run_id: None,
            cleanup_in_memory: false,
            cleanup_error: None,
            starting: false,
            stopping: false,
            permission_busy: None,
            change_busy: None,
            cleanup_busy: false,
            confirm_clear: false,
            confirm_cleanup_ack: false,
            error: None,
            notice: None,
            link_error: None,
        }
    }
}

impl AgentUiState {
    pub(super) fn clear_input_focus(&mut self) {
        self.active_field = None;
        self.cursor = 0;
        self.anchor = None;
        self.marked_range = None;
        self.last_layout = None;
        self.last_bounds = None;
    }
}

pub(super) fn classify_agent_close(
    experiments_blocked: bool,
    agent_blocked: bool,
    experiments_active: bool,
    agent_running: bool,
) -> AgentCloseAction {
    if !experiments_blocked && !agent_blocked {
        return AgentCloseAction::Allow;
    }
    if experiments_active || agent_running {
        AgentCloseAction::WaitForCleanup
    } else {
        AgentCloseAction::BlockedCleanup
    }
}

pub(super) fn split_agent_args(input: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    let mut has_token = false;
    for character in input.chars() {
        if let Some(active) = quote {
            if character == active {
                quote = None;
            } else {
                current.push(character);
            }
            has_token = true;
        } else if character == '"' || character == '\'' {
            quote = Some(character);
            has_token = true;
        } else if character.is_whitespace() {
            if has_token {
                args.push(std::mem::take(&mut current));
                has_token = false;
            }
        } else {
            current.push(character);
            has_token = true;
        }
    }
    if has_token {
        args.push(current);
    }
    args
}

pub(super) fn validate_agent_external_url(url: &str) -> Result<&str, String> {
    let trimmed = url.trim();
    if trimmed.is_empty() || trimmed.len() > 2048 {
        return Err("链接为空或过长".to_string());
    }
    let lower = trimmed.to_ascii_lowercase();
    if !lower.starts_with("http://")
        && !lower.starts_with("https://")
        && !lower.starts_with("mailto:")
    {
        return Err("只支持 http/https/mailto 链接".to_string());
    }
    Ok(trimmed)
}

pub(super) fn extract_agent_external_links(text: &str) -> Vec<String> {
    let mut links = Vec::new();
    for token in text.split_whitespace() {
        let trimmed = token.trim_matches(|character: char| {
            matches!(
                character,
                '(' | ')'
                    | '['
                    | ']'
                    | '<'
                    | '>'
                    | '"'
                    | '\''
                    | ','
                    | ';'
                    | ':'
                    | '!'
                    | '?'
                    | '。'
                    | '，'
                    | '；'
                    | '：'
                    | '、'
                    | '.'
            )
        });
        if validate_agent_external_url(trimmed).is_ok() && !links.iter().any(|link| link == trimmed)
        {
            links.push(trimmed.to_string());
        }
    }
    links
}

fn launch_agent_external_url(target: &str) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    let spawned = std::process::Command::new("xdg-open").arg(target).spawn();
    #[cfg(target_os = "windows")]
    let spawned = std::process::Command::new("rundll32")
        .args(["url.dll,FileProtocolHandler", target])
        .spawn();
    #[cfg(target_os = "macos")]
    let spawned = std::process::Command::new("open").arg(target).spawn();
    spawned.map(|_| ()).map_err(|error| error.to_string())
}

fn sanitize_single_line(text: &str) -> String {
    text.chars()
        .map(|character| match character {
            '\r' | '\n' | '\t' => ' ',
            other => other,
        })
        .collect()
}

fn clamp_char_boundary(text: &str, mut index: usize) -> usize {
    index = index.min(text.len());
    while index > 0 && !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}

fn tail_chars(text: &str, limit: usize) -> String {
    let count = text.chars().count();
    if count <= limit {
        return text.to_string();
    }
    let skip = count - limit;
    format!(
        "…（前 {skip} 个字符已折叠）\n{}",
        text.chars().skip(skip).collect::<String>()
    )
}

fn agent_runtime_name(id: &str) -> &'static str {
    RUNTIME_DEFS
        .iter()
        .find(|definition| definition.id == id)
        .map(|definition| definition.name)
        .unwrap_or("Custom ACP")
}

fn agent_status_label(status: AgentRunStatus) -> &'static str {
    match status {
        AgentRunStatus::Queued => "排队中",
        AgentRunStatus::Running => "运行中",
        AgentRunStatus::Succeeded => "成功",
        AgentRunStatus::Failed => "失败",
        AgentRunStatus::Canceled => "已取消",
        AgentRunStatus::Interrupted => "已中断",
    }
}

fn agent_status_color(status: AgentRunStatus) -> u32 {
    match status {
        AgentRunStatus::Succeeded => OK,
        AgentRunStatus::Failed => ERROR,
        AgentRunStatus::Running | AgentRunStatus::Queued => ACCENT,
        AgentRunStatus::Canceled | AgentRunStatus::Interrupted => WARN,
    }
}

fn permission_policy_label(policy: PermissionPolicy) -> &'static str {
    match policy {
        PermissionPolicy::Ask => "询问",
        PermissionPolicy::Auto => "自动",
        PermissionPolicy::ReadOnly => "只读",
    }
}

fn next_permission_policy(policy: PermissionPolicy) -> PermissionPolicy {
    match policy {
        PermissionPolicy::Ask => PermissionPolicy::Auto,
        PermissionPolicy::Auto => PermissionPolicy::ReadOnly,
        PermissionPolicy::ReadOnly => PermissionPolicy::Ask,
    }
}

fn agent_field_placeholder(field: AgentField) -> String {
    match field {
        AgentField::Prompt => "询问当前代码、算法或实验…".to_string(),
        AgentField::Program => "Agent 程序路径".to_string(),
        AgentField::Args => "启动参数（支持引号）".to_string(),
        AgentField::Model => "模型（留空使用默认）".to_string(),
        AgentField::McpReceipt => "粘贴 heron_pair_desktop 返回的 JSON".to_string(),
        AgentField::McpName => "连接名称（最多 60 个字符）".to_string(),
    }
}

fn file_change_status_label(status: AgentFileChangeStatus) -> &'static str {
    match status {
        AgentFileChangeStatus::Pending => "待处理",
        AgentFileChangeStatus::Applied => "已应用",
        AgentFileChangeStatus::Rejected => "已拒绝",
        AgentFileChangeStatus::Failed => "失败",
    }
}

fn file_change_status_color(status: AgentFileChangeStatus) -> u32 {
    match status {
        AgentFileChangeStatus::Applied => OK,
        AgentFileChangeStatus::Rejected => MUTED,
        AgentFileChangeStatus::Failed => ERROR,
        AgentFileChangeStatus::Pending => ACCENT,
    }
}

impl HeronApp {
    pub(super) fn on_project_loaded_agent(&mut self, cx: &mut Context<Self>) {
        self.agent_generation = self.agent_generation.wrapping_add(1);
        let generation = self.agent_generation;
        self.agent_ui = AgentUiState::default();
        self.window_close_waiting = false;
        let Some(session) = self.session.as_ref() else {
            return;
        };
        let context = session.agent_context();
        let recovered = session.recovered_agent_runs();
        self.sync_agent_runtime_state();
        self.sync_agent_cleanup();
        if !recovered.is_empty() || self.agent_ui.cleanup_run_id.is_some() {
            self.agent_ui.open = true;
            if !recovered.is_empty() {
                self.agent_ui.notice = Some(format!(
                    "已中断 {} 个上次未完成的 Agent 会话，请确认清理",
                    recovered.len()
                ));
            }
        }
        self.refresh_agent_runs(cx);
        self.refresh_agent_detected(cx);
        let mut receiver = context.subscribe();
        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(AGENT_EVENT_POLL_INTERVAL)
                .await;
            let mut events = Vec::new();
            while let Ok(event) = receiver.try_recv() {
                events.push(event);
            }
            let keep_going = this
                .update(cx, |this, cx| {
                    if generation != this.agent_generation || this.session.is_none() {
                        return false;
                    }
                    for event in events {
                        this.handle_agent_event(event, cx);
                    }
                    true
                })
                .unwrap_or(false);
            if !keep_going {
                break;
            }
        })
        .detach();
    }

    fn refresh_agent_detected(&mut self, cx: &mut Context<Self>) {
        let generation = self.agent_generation;
        let task = cx
            .background_executor()
            .spawn(async move { detect_local_agents() });
        cx.spawn(async move |this, cx| {
            let detected = task.await;
            let _ = this.update(cx, |this, cx| {
                if generation != this.agent_generation {
                    return;
                }
                this.agent_ui.detected = detected;
                this.agent_ui.detected_loaded = true;
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn toggle_agent_dock(&mut self, cx: &mut Context<Self>) {
        self.agent_ui.open = !self.agent_ui.open;
        if self.agent_ui.open {
            self.agent_ui.config_open = self.agent_ui.program.trim().is_empty();
            self.sync_agent_runtime_state();
            self.sync_agent_cleanup();
            if let Some(token) = self.agent_ui.active_token.clone() {
                self.agent_ui.selected_run_id = Some(token.run_id.clone());
                self.load_agent_detail(token.run_id, cx);
            }
            self.refresh_agent_runs(cx);
        } else {
            self.agent_ui.history_open = false;
            self.agent_ui.confirm_clear = false;
            self.agent_ui.clear_input_focus();
        }
        cx.notify();
    }

    fn handle_agent_event(&mut self, event: AgentEvent, cx: &mut Context<Self>) {
        let Some(session) = self.session.as_ref() else {
            return;
        };
        if event.project_key != session.project_key() || event.generation != session.generation() {
            return;
        }
        match event.kind.as_str() {
            AGENT_STARTED_EVENT => {
                self.agent_ui.running = true;
                self.agent_ui.starting = false;
                self.agent_ui.active_token = Some(event.token());
                self.agent_ui.selected_run_id = Some(event.run_id.clone());
                self.refresh_agent_runs(cx);
                self.load_agent_detail(event.run_id, cx);
            }
            AGENT_FINISHED_EVENT => {
                let payload = serde_json::from_str::<serde_json::Value>(&event.value).ok();
                let status = payload
                    .as_ref()
                    .and_then(|value| value.get("status"))
                    .and_then(|value| value.as_str())
                    .unwrap_or("failed")
                    .to_string();
                let cleanup_confirmed = payload
                    .as_ref()
                    .and_then(|value| value.get("cleanup_confirmed"))
                    .and_then(|value| value.as_bool())
                    .unwrap_or(false);
                let error = payload
                    .as_ref()
                    .and_then(|value| value.get("error"))
                    .and_then(|value| value.as_str())
                    .map(str::to_string);
                self.agent_ui.running = false;
                self.agent_ui.starting = false;
                self.agent_ui.stopping = false;
                self.agent_ui.permission_busy = None;
                self.sync_agent_runtime_state();
                self.sync_agent_cleanup();
                self.agent_ui.selected_run_id = Some(event.run_id.clone());
                self.refresh_agent_runs(cx);
                self.load_agent_detail(event.run_id, cx);
                if cleanup_confirmed {
                    self.agent_ui.active_token = None;
                    self.agent_ui.error = error.clone();
                    self.agent_ui.notice =
                        Some(format!("Agent 会话{}", status_label_text(&status)));
                    self.status = Status {
                        tone: if status == "failed" {
                            Tone::Error
                        } else if status == "canceled" {
                            Tone::Warn
                        } else {
                            Tone::Success
                        },
                        message: format!("Agent 会话{}", status_label_text(&status)),
                    };
                } else {
                    self.agent_ui.open = true;
                    self.agent_ui.error = error
                        .or_else(|| Some("Agent 会话已结束，但进程树清理尚未确认".to_string()));
                    self.status = Status {
                        tone: Tone::Warn,
                        message: "Agent 清理待确认：请重试清理或确认无遗留进程".to_string(),
                    };
                }
                cx.notify();
            }
            "permission" => {
                self.agent_ui.selected_run_id = Some(event.run_id.clone());
                self.load_agent_detail(event.run_id, cx);
                cx.notify();
            }
            "text" | "notice" | "diff" | "tool"
                if self.agent_ui.selected_run_id.as_deref() == Some(event.run_id.as_str()) =>
            {
                self.load_agent_detail(event.run_id, cx);
            }
            _ => {}
        }
    }

    fn refresh_agent_runs(&mut self, cx: &mut Context<Self>) {
        let Some(context) = self.session.as_ref().map(|session| session.agent_context()) else {
            return;
        };
        let generation = self.agent_generation;
        let request = self.agent_ui.list_request.wrapping_add(1);
        self.agent_ui.list_request = request;
        let task = cx
            .background_executor()
            .spawn(async move { context.list_runs(40).map_err(|error| error.to_string()) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if generation != this.agent_generation || request != this.agent_ui.list_request {
                    return;
                }
                this.agent_ui.runs_loaded = true;
                match result {
                    Ok(runs) => {
                        this.agent_ui.runs = runs;
                        this.agent_ui.runs_error = None;
                        if this.agent_ui.selected_run_id.is_none() {
                            if let Some(token) = this.agent_ui.active_token.clone() {
                                this.agent_ui.selected_run_id = Some(token.run_id.clone());
                                this.load_agent_detail(token.run_id, cx);
                            } else if let Some(first) =
                                this.agent_ui.runs.first().map(|run| run.id.clone())
                            {
                                this.agent_ui.selected_run_id = Some(first.clone());
                                this.load_agent_detail(first, cx);
                            }
                        }
                    }
                    Err(error) => {
                        this.agent_ui.runs_error = Some(error);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn load_agent_detail(&mut self, run_id: String, cx: &mut Context<Self>) {
        let Some(context) = self.session.as_ref().map(|session| session.agent_context()) else {
            return;
        };
        let generation = self.agent_generation;
        let request = self.agent_ui.detail_request.wrapping_add(1);
        self.agent_ui.detail_request = request;
        if self.agent_ui.detail_for_run_id.as_deref() != Some(run_id.as_str()) {
            self.agent_ui.detail = None;
            self.agent_ui.detail_for_run_id = Some(run_id.clone());
        }
        self.agent_ui.detail_loading = true;
        self.agent_ui.detail_error = None;
        let task_run_id = run_id.clone();
        cx.spawn(async move |this, cx| {
            let fetched = cx
                .background_executor()
                .spawn(async move {
                    context
                        .run_detail(&task_run_id)
                        .map_err(|error| error.to_string())
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if generation != this.agent_generation
                    || request != this.agent_ui.detail_request
                    || this.agent_ui.selected_run_id.as_deref() != Some(run_id.as_str())
                {
                    return;
                }
                this.agent_ui.detail_loading = false;
                match fetched {
                    Ok(Some(detail)) => {
                        if detail.run.status.is_terminal() && !detail.run.cleanup_confirmed {
                            this.sync_agent_cleanup();
                        }
                        this.agent_ui.detail = Some(detail);
                        this.agent_ui.detail_error = None;
                    }
                    Ok(None) => {
                        this.agent_ui.detail = None;
                        this.agent_ui.detail_error = Some("Agent 会话不存在".to_string());
                    }
                    Err(error) => {
                        this.agent_ui.detail_error = Some(error);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn select_agent_run(&mut self, run_id: String, cx: &mut Context<Self>) {
        self.agent_ui.selected_run_id = Some(run_id.clone());
        self.agent_ui.history_open = false;
        self.load_agent_detail(run_id, cx);
        cx.notify();
    }

    fn sync_agent_runtime_state(&mut self) {
        let Some(context) = self.session.as_ref().map(|session| session.agent_context()) else {
            return;
        };
        let cleanup_pending = context.cleanup_pending_token();
        self.agent_ui.active_token = context.active_token();
        if cleanup_pending.is_some() {
            self.agent_ui.running = false;
            self.agent_ui.starting = false;
            self.agent_ui.stopping = false;
        } else if self.agent_ui.active_token.is_some() && self.agent_ui.starting {
            self.agent_ui.running = true;
            self.agent_ui.starting = false;
        }
    }

    fn sync_agent_cleanup(&mut self) {
        let Some(context) = self.session.as_ref().map(|session| session.agent_context()) else {
            self.agent_ui.cleanup_run_id = None;
            self.agent_ui.cleanup_in_memory = false;
            return;
        };
        if let Some(token) = context.cleanup_pending_token() {
            self.agent_ui.cleanup_run_id = Some(token.run_id);
            self.agent_ui.cleanup_in_memory = true;
            return;
        }
        self.agent_ui.cleanup_in_memory = false;
        match context.unconfirmed_cleanup_run() {
            Ok(Some(run)) => {
                self.agent_ui.cleanup_run_id = Some(run.id);
            }
            Ok(None) => {
                self.agent_ui.cleanup_run_id = None;
                self.agent_ui.confirm_cleanup_ack = false;
            }
            Err(error) => {
                self.agent_ui.cleanup_error = Some(error.to_string());
            }
        }
    }

    fn send_agent(&mut self, cx: &mut Context<Self>) {
        if self.agent_ui.starting || self.agent_ui.running {
            self.agent_ui.notice = Some("Agent 正在运行，请等待结束或先停止".to_string());
            cx.notify();
            return;
        }
        self.sync_agent_runtime_state();
        self.sync_agent_cleanup();
        if self.agent_ui.cleanup_run_id.is_some() {
            self.agent_ui.error =
                Some("上次 Agent 会话的进程树清理尚未确认，请先完成清理".to_string());
            cx.notify();
            return;
        }
        let prompt = self.agent_ui.prompt.clone();
        if prompt.trim().is_empty() {
            self.agent_ui.error = Some("请输入要发送给 Agent 的消息".to_string());
            cx.notify();
            return;
        }
        let program = self.agent_ui.program.trim().to_string();
        if program.is_empty() {
            self.agent_ui.config_open = true;
            self.agent_ui.error = Some("请先配置本地 Agent 程序".to_string());
            cx.notify();
            return;
        }
        let runtime = Runtime::parse(self.agent_ui.runtime_id.as_str()).unwrap_or(Runtime::Acp);
        let mut request = AgentRunRequest::new(runtime, PathBuf::from(&program), prompt);
        request.args = split_agent_args(&self.agent_ui.args);
        request.timeout_secs = 300;
        request.permission = self.agent_ui.permission;
        let model = self.agent_ui.model.trim();
        if !model.is_empty() {
            request.model = Some(model.to_string());
        }
        let Some(context) = self.session.as_ref().map(|session| session.agent_context()) else {
            return;
        };
        self.agent_ui.starting = true;
        self.agent_ui.error = None;
        self.agent_ui.notice = None;
        self.agent_ui.confirm_clear = false;
        match context.start_run(request) {
            Ok(token) => {
                self.agent_ui.starting = false;
                self.agent_ui.running = true;
                self.agent_ui.stopping = false;
                self.agent_ui.active_token = Some(token.clone());
                self.agent_ui.selected_run_id = Some(token.run_id.clone());
                self.agent_ui.prompt.clear();
                self.agent_ui.cursor = 0;
                self.agent_ui.anchor = None;
                self.agent_ui.marked_range = None;
                self.agent_ui.last_layout = None;
                self.agent_ui.last_bounds = None;
                self.status = Status {
                    tone: Tone::Info,
                    message: format!("Agent 已启动 · {}", token.run_id),
                };
                self.refresh_agent_runs(cx);
                self.load_agent_detail(token.run_id, cx);
            }
            Err(error) => {
                self.agent_ui.starting = false;
                let message = error.to_string();
                self.agent_ui.error = Some(message.clone());
                self.status = Status {
                    tone: Tone::Error,
                    message,
                };
            }
        }
        cx.notify();
    }

    fn stop_agent(&mut self, cx: &mut Context<Self>) {
        let Some(context) = self.session.as_ref().map(|session| session.agent_context()) else {
            return;
        };
        let Some(token) = self.agent_ui.active_token.clone() else {
            self.agent_ui.error = Some("没有正在运行的 Agent 会话".to_string());
            cx.notify();
            return;
        };
        match context.cancel_run(&token) {
            Ok(()) => {
                self.agent_ui.stopping = true;
                self.status = Status {
                    tone: Tone::Warn,
                    message: "正在取消 Agent 会话…".to_string(),
                };
            }
            Err(error) => {
                let message = error.to_string();
                self.agent_ui.error = Some(message.clone());
                self.status = Status {
                    tone: Tone::Error,
                    message,
                };
            }
        }
        cx.notify();
    }

    pub(super) fn agent_respond_permission(
        &mut self,
        token: AgentRunToken,
        permission_id: String,
        option_id: String,
        cx: &mut Context<Self>,
    ) {
        if self.agent_ui.permission_busy.is_some() {
            return;
        }
        let Some(context) = self.session.as_ref().map(|session| session.agent_context()) else {
            return;
        };
        self.agent_ui.permission_busy = Some(permission_id.clone());
        let run_id = token.run_id.clone();
        match context.respond_permission(&token, &permission_id, &option_id) {
            Ok(_) => {
                self.agent_ui.error = None;
                self.status = Status {
                    tone: Tone::Info,
                    message: "已提交权限决定".to_string(),
                };
                self.load_agent_detail(run_id, cx);
            }
            Err(error) => {
                let message = error.to_string();
                self.agent_ui.error = Some(message.clone());
                self.status = Status {
                    tone: Tone::Error,
                    message,
                };
            }
        }
        self.agent_ui.permission_busy = None;
        cx.notify();
    }

    pub(super) fn agent_apply_change(
        &mut self,
        run_id: String,
        change_id: String,
        cx: &mut Context<Self>,
    ) {
        if self.agent_ui.change_busy.is_some() {
            return;
        }
        let Some(change) = self
            .agent_ui
            .detail
            .as_ref()
            .filter(|detail| detail.run.id == run_id)
            .and_then(|detail| detail.file_changes.iter().find(|item| item.id == change_id))
        else {
            return;
        };
        if self.snapshot_has_draft_for(&change.path) {
            let message = format!("{} 有未保存的草稿，请先保存后再应用变更", change.path);
            self.agent_ui.error = Some(message.clone());
            self.status = Status {
                tone: Tone::Warn,
                message,
            };
            cx.notify();
            return;
        }
        let Some(context) = self.session.as_ref().map(|session| session.agent_context()) else {
            return;
        };
        self.agent_ui.change_busy = Some(change_id.clone());
        let result = context.apply_change(&run_id, &change_id);
        self.agent_ui.change_busy = None;
        match result {
            Ok(applied) => {
                self.agent_ui.error = None;
                self.status = Status {
                    tone: Tone::Success,
                    message: format!(
                        "已{} {}",
                        if applied.created {
                            "创建"
                        } else {
                            "应用文件变更"
                        },
                        applied.path
                    ),
                };
                if applied.created {
                    self.refresh_tree(cx);
                }
                let same_open = self.document.as_ref().is_some_and(|document| {
                    normalize_path(&document.path) == normalize_path(&applied.path)
                });
                if same_open && !self.editing && self.center_view == super::CenterView::Document {
                    let path = applied.path;
                    self.open_document(&path, cx);
                }
                self.load_agent_detail(run_id, cx);
            }
            Err(error) => {
                let message = error.to_string();
                self.agent_ui.error = Some(message.clone());
                self.status = Status {
                    tone: Tone::Error,
                    message,
                };
                self.load_agent_detail(run_id, cx);
            }
        }
        cx.notify();
    }

    pub(super) fn agent_reject_change(
        &mut self,
        run_id: String,
        change_id: String,
        cx: &mut Context<Self>,
    ) {
        if self.agent_ui.change_busy.is_some() {
            return;
        }
        let Some(context) = self.session.as_ref().map(|session| session.agent_context()) else {
            return;
        };
        self.agent_ui.change_busy = Some(change_id.clone());
        let result = context.reject_change(&run_id, &change_id);
        self.agent_ui.change_busy = None;
        match result {
            Ok(_) => {
                self.agent_ui.error = None;
                self.status = Status {
                    tone: Tone::Info,
                    message: "已拒绝文件变更".to_string(),
                };
            }
            Err(error) => {
                let message = error.to_string();
                self.agent_ui.error = Some(message.clone());
                self.status = Status {
                    tone: Tone::Error,
                    message,
                };
            }
        }
        self.load_agent_detail(run_id, cx);
        cx.notify();
    }

    fn request_clear_agent_history(&mut self, cx: &mut Context<Self>) {
        if self.agent_ui.running || self.agent_ui.starting || self.agent_ui.cleanup_run_id.is_some()
        {
            self.agent_ui.error = Some("请先停止并确认清理后再清空历史".to_string());
            cx.notify();
            return;
        }
        if !self.agent_ui.confirm_clear {
            if self.agent_ui.runs.is_empty() {
                return;
            }
            self.agent_ui.confirm_clear = true;
            cx.notify();
            return;
        }
        self.confirm_clear_agent_history(cx);
    }

    fn confirm_clear_agent_history(&mut self, cx: &mut Context<Self>) {
        let Some(context) = self.session.as_ref().map(|session| session.agent_context()) else {
            return;
        };
        self.agent_ui.confirm_clear = false;
        match context.clear_history() {
            Ok(_) => {
                self.agent_ui.runs.clear();
                self.agent_ui.detail = None;
                self.agent_ui.detail_for_run_id = None;
                self.agent_ui.selected_run_id = None;
                self.agent_ui.error = None;
                self.agent_ui.notice = Some("已清空 Agent 对话记录".to_string());
                self.status = Status {
                    tone: Tone::Success,
                    message: "已清空 Agent 对话记录".to_string(),
                };
                self.refresh_agent_runs(cx);
            }
            Err(error) => {
                let message = error.to_string();
                self.agent_ui.error = Some(message.clone());
                self.status = Status {
                    tone: Tone::Error,
                    message,
                };
            }
        }
        cx.notify();
    }

    fn retry_agent_cleanup(&mut self, cx: &mut Context<Self>) {
        if self.agent_ui.cleanup_busy {
            return;
        }
        let Some(context) = self.session.as_ref().map(|session| session.agent_context()) else {
            return;
        };
        self.agent_ui.cleanup_busy = true;
        self.agent_ui.cleanup_error = None;
        let result = context.retry_cleanup();
        self.agent_ui.cleanup_busy = false;
        self.sync_agent_runtime_state();
        self.sync_agent_cleanup();
        match result {
            Ok(()) if self.agent_ui.cleanup_run_id.is_some() => {
                self.agent_ui.cleanup_error = Some(
                    "没有可复查的内存进程句柄；请确认没有遗留进程后点击“确认无遗留进程”"
                        .to_string(),
                );
            }
            Ok(()) => {
                self.agent_ui.running = false;
                self.agent_ui.stopping = false;
                self.agent_ui.active_token = None;
                self.agent_ui.error = None;
                self.agent_ui.cleanup_error = None;
                self.agent_ui.notice = Some("进程树清理已确认".to_string());
                self.status = Status {
                    tone: Tone::Success,
                    message: "进程树清理已确认".to_string(),
                };
                if let Some(run_id) = self.agent_ui.selected_run_id.clone() {
                    self.load_agent_detail(run_id, cx);
                }
                self.refresh_agent_runs(cx);
            }
            Err(error) => {
                let message = error.to_string();
                self.agent_ui.cleanup_error = Some(message.clone());
                self.status = Status {
                    tone: Tone::Error,
                    message,
                };
            }
        }
        cx.notify();
    }

    fn acknowledge_agent_cleanup(&mut self, cx: &mut Context<Self>) {
        let Some(run_id) = self.agent_ui.cleanup_run_id.clone() else {
            return;
        };
        if self.agent_ui.cleanup_in_memory {
            self.agent_ui.cleanup_error = Some(
                "该会话仍有内存中的清理状态；请先重试清理，必要时重启应用后再确认".to_string(),
            );
            cx.notify();
            return;
        }
        if !self.agent_ui.confirm_cleanup_ack {
            self.agent_ui.confirm_cleanup_ack = true;
            cx.notify();
            return;
        }
        self.agent_ui.cleanup_busy = true;
        let result = self
            .session
            .as_ref()
            .map(|session| session.agent_context().acknowledge_cleanup(&run_id));
        self.agent_ui.cleanup_busy = false;
        self.agent_ui.confirm_cleanup_ack = false;
        match result {
            Some(Ok(_)) => {
                self.agent_ui.cleanup_error = None;
                self.agent_ui.error = None;
                self.agent_ui.notice = Some("已确认会话没有遗留进程".to_string());
                self.status = Status {
                    tone: Tone::Success,
                    message: "已确认会话没有遗留进程".to_string(),
                };
                self.sync_agent_cleanup();
                self.refresh_agent_runs(cx);
                if let Some(selected) = self.agent_ui.selected_run_id.clone() {
                    self.load_agent_detail(selected, cx);
                }
            }
            Some(Err(error)) => {
                let message = error.to_string();
                self.agent_ui.cleanup_error = Some(message.clone());
                self.status = Status {
                    tone: Tone::Error,
                    message,
                };
            }
            None => {}
        }
        cx.notify();
    }

    fn open_agent_link(&mut self, url: String, cx: &mut Context<Self>) {
        match validate_agent_external_url(&url) {
            Ok(valid) => match launch_agent_external_url(valid) {
                Ok(()) => {
                    self.agent_ui.link_error = None;
                }
                Err(error) => {
                    self.agent_ui.link_error = Some(error);
                }
            },
            Err(error) => {
                self.agent_ui.link_error = Some(error);
            }
        }
        cx.notify();
    }

    fn cycle_agent_runtime(&mut self, cx: &mut Context<Self>) {
        let current = RUNTIME_DEFS
            .iter()
            .position(|definition| definition.id == self.agent_ui.runtime_id)
            .unwrap_or(0);
        let next = (current + 1) % RUNTIME_DEFS.len();
        self.agent_ui.runtime_id = RUNTIME_DEFS[next].id.to_string();
        cx.notify();
    }

    fn cycle_agent_permission(&mut self, cx: &mut Context<Self>) {
        self.agent_ui.permission = next_permission_policy(self.agent_ui.permission);
        cx.notify();
    }

    fn select_detected_agent(&mut self, agent: LocalAgent, cx: &mut Context<Self>) {
        self.agent_ui.program = agent.path;
        if Runtime::parse(&agent.id).is_some() {
            self.agent_ui.runtime_id = agent.id;
        }
        self.agent_ui.config_open = true;
        self.agent_ui.error = None;
        cx.notify();
    }

    fn toggle_agent_config(&mut self, cx: &mut Context<Self>) {
        self.agent_ui.config_open = !self.agent_ui.config_open;
        if !self.agent_ui.config_open {
            self.agent_ui.clear_input_focus();
        }
        cx.notify();
    }

    fn toggle_agent_history(&mut self, cx: &mut Context<Self>) {
        self.agent_ui.history_open = !self.agent_ui.history_open;
        if self.agent_ui.history_open {
            self.refresh_agent_runs(cx);
        }
        cx.notify();
    }

    pub(crate) fn on_window_should_close(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.research_copy_open() {
            self.dismiss_research_copy(window, cx);
            return false;
        }
        if self.guard_window_buffers(cx)
            || self.window_close_error.is_some()
            || self.guard_preference_write(cx)
        {
            return false;
        }
        if self.window_close_confirming {
            self.cancel_window_close_confirmation(window, cx);
            return false;
        }
        if self.window_close_waiting {
            return false;
        }
        let Some(session) = self.session.as_ref() else {
            self.shutdown_mcp();
            return true;
        };
        let experiments = session.experiment_context();
        let agent = session.agent_context();
        let experiments_error = experiments
            .ensure_can_close()
            .err()
            .map(|error| error.to_string());
        let agent_error = agent
            .ensure_can_close()
            .err()
            .map(|error| error.to_string());
        let experiments_active = experiments.has_active_run();
        let agent_running =
            agent.active_token().is_some() && agent.cleanup_pending_token().is_none();
        match classify_agent_close(
            experiments_error.is_some(),
            agent_error.is_some(),
            experiments_active,
            agent_running,
        ) {
            AgentCloseAction::Allow => {
                self.shutdown_mcp();
                true
            }
            AgentCloseAction::BlockedCleanup => {
                let message = agent_error
                    .or(experiments_error)
                    .unwrap_or_else(|| "仍有清理尚未确认，不能关闭项目".to_string());
                self.agent_ui.open = true;
                self.sync_agent_runtime_state();
                self.sync_agent_cleanup();
                self.agent_ui.error = Some(message.clone());
                self.status = Status {
                    tone: Tone::Warn,
                    message: format!("无法关闭：{message}"),
                };
                cx.notify();
                false
            }
            AgentCloseAction::WaitForCleanup => {
                self.open_window_close_confirmation(window, cx);
                false
            }
        }
    }

    fn open_window_close_confirmation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.window_close_previous_focus =
            window.focused(cx).or_else(|| Some(self.root_focus.clone()));
        self.window_close_confirming = true;
        self.window_close_error = None;
        self.status = Status {
            tone: Tone::Info,
            message: "确认取消任务并退出，或继续运行".to_string(),
        };
        window.focus(&self.window_close_cancel_focus, cx);
        cx.notify();
    }

    fn cancel_window_close_confirmation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.window_close_confirming = false;
        self.window_close_attempt = self.window_close_attempt.wrapping_add(1);
        self.status = Status {
            tone: Tone::Info,
            message: "已取消退出，任务继续运行".to_string(),
        };
        self.restore_window_close_focus(window, cx);
        cx.notify();
    }

    fn restore_window_close_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let focus = self
            .window_close_previous_focus
            .take()
            .unwrap_or_else(|| self.root_focus.clone());
        window.focus(&focus, cx);
    }

    fn start_window_close_cleanup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.start_window_close_cleanup_with_timeout(
            window,
            cx,
            heron_exec::CANCEL_CLEANUP_WORST_CASE,
        );
    }

    pub(super) fn start_window_close_cleanup_with_timeout(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        timeout: Duration,
    ) {
        if self.window_close_waiting {
            return;
        }
        let Some(session) = self.session.as_ref() else {
            return;
        };
        let experiments = session.experiment_context();
        let agent = session.agent_context();
        let generation = session.generation();
        self.window_close_confirming = false;
        self.shutdown_mcp();
        self.window_close_attempt = self.window_close_attempt.wrapping_add(1);
        let attempt = self.window_close_attempt;
        self.window_close_waiting = true;
        self.window_close_error = None;
        if experiments.has_active_run() {
            experiments.cancel_all();
        }
        if agent.active_token().is_some() && agent.cleanup_pending_token().is_none() {
            let _ = agent.cancel_active();
        }
        self.sync_agent_runtime_state();
        self.sync_agent_cleanup();
        self.status = Status {
            tone: Tone::Info,
            message: "正在停止运行中的任务并等待清理…".to_string(),
        };
        window.focus(&self.window_close_dialog_focus, cx);
        cx.notify();
        let deadline = Instant::now() + timeout;
        let wait_experiments = experiments.clone();
        let wait_agent = agent.clone();
        cx.spawn_in(window, async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(50))
                .await;
            let experiments_task = wait_experiments.clone();
            let agent_task = wait_agent.clone();
            let state = cx
                .background_executor()
                .spawn(async move {
                    let experiments_error = experiments_task
                        .ensure_can_close()
                        .err()
                        .map(|error| error.to_string());
                    let agent_error = agent_task
                        .ensure_can_close()
                        .err()
                        .map(|error| error.to_string());
                    let experiments_active = experiments_task.has_active_run();
                    let agent_running = agent_task.active_token().is_some()
                        && agent_task.cleanup_pending_token().is_none();
                    (
                        experiments_error,
                        agent_error,
                        experiments_active,
                        agent_running,
                    )
                })
                .await;
            let timed_out = Instant::now() >= deadline;
            let mut outcome = 0u8;
            let _ = this.update_in(cx, |app, window, cx| {
                let same_attempt = app.window_close_attempt == attempt
                    && app
                        .session
                        .as_ref()
                        .is_some_and(|session| session.generation() == generation);
                if !same_attempt {
                    outcome = 2;
                    return;
                }
                match classify_agent_close(
                    state.0.is_some(),
                    state.1.is_some(),
                    state.2,
                    state.3,
                ) {
                    AgentCloseAction::Allow => {
                        app.window_close_waiting = false;
                        if app.guard_window_buffers(cx) {
                            outcome = 2;
                            app.restore_window_close_focus(window, cx);
                            return;
                        }
                        let close_result = app.session.as_mut().map(|session| session.close());
                        match close_result {
                            Some(Ok(())) => {
                                outcome = 1;
                                app.window_close_error = None;
                                window.remove_window();
                            }
                            Some(Err(error)) => {
                                outcome = 2;
                                let message = format!(
                                    "关闭项目失败：{error}。项目锁仍保留，Heron 将继续运行。"
                                );
                                app.window_close_error = Some(message);
                                window.focus(&app.window_close_dismiss_focus, cx);
                                app.status = Status {
                                    tone: Tone::Error,
                                    message: "清理未完成，项目仍被锁定".to_string(),
                                };
                                cx.notify();
                            }
                            None => outcome = 2,
                        }
                    }
                    AgentCloseAction::BlockedCleanup | AgentCloseAction::WaitForCleanup => {
                        if timed_out {
                            outcome = 2;
                            app.window_close_waiting = false;
                            let detail = state
                                .0
                                .or(state.1)
                                .unwrap_or_else(|| "清理尚未确认".to_string());
                            app.window_close_error = Some(format!(
                                "等待清理超过 {} 秒。{detail}。项目锁仍保留，Heron 将继续运行；请重试清理或返回应用。",
                                timeout.as_secs(),
                            ));
                            window.focus(&app.window_close_dismiss_focus, cx);
                            app.status = Status {
                                tone: Tone::Warn,
                                message: "清理未完成，项目仍被锁定".to_string(),
                            };
                            cx.notify();
                        }
                    }
                }
            });
            if outcome != 0 {
                break;
            }
        })
        .detach();
    }

    fn dismiss_window_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.window_close_waiting {
            return;
        }
        self.window_close_attempt = self.window_close_attempt.wrapping_add(1);
        self.window_close_error = None;
        self.sync_agent_runtime_state();
        self.sync_agent_cleanup();
        if self.agent_ui.cleanup_run_id.is_some() {
            self.agent_ui.open = true;
        }
        self.status = Status {
            tone: Tone::Info,
            message: "已返回应用；项目仍保持打开".to_string(),
        };
        self.restore_window_close_focus(window, cx);
        cx.notify();
    }

    pub(super) fn on_window_close_key_down(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = event.keystroke.key.to_ascii_lowercase();
        if !matches!(key.as_str(), "tab" | "escape" | "enter" | "space") {
            return;
        }
        cx.stop_propagation();
        if self.window_close_waiting {
            if key == "tab" && !self.window_close_dialog_focus.is_focused(window) {
                window.focus(&self.window_close_dialog_focus, cx);
            }
            return;
        }
        let confirming = self.window_close_confirming;
        let failed = self.window_close_error.is_some();
        if !confirming && !failed {
            return;
        }
        if key == "escape" {
            if confirming {
                self.cancel_window_close_confirmation(window, cx);
            } else {
                self.dismiss_window_close(window, cx);
            }
            return;
        }
        let (first, second) = if confirming {
            (
                self.window_close_confirm_focus.clone(),
                self.window_close_cancel_focus.clone(),
            )
        } else {
            (
                self.window_close_retry_focus.clone(),
                self.window_close_dismiss_focus.clone(),
            )
        };
        if key == "tab" {
            let target = if event.keystroke.modifiers.shift {
                if first.is_focused(window) {
                    &second
                } else {
                    &first
                }
            } else if second.is_focused(window) {
                &first
            } else {
                &second
            };
            window.focus(target, cx);
            return;
        }
        if first.is_focused(window) {
            self.start_window_close_cleanup(window, cx);
        } else if second.is_focused(window) {
            if confirming {
                self.cancel_window_close_confirmation(window, cx);
            } else {
                self.dismiss_window_close(window, cx);
            }
        }
    }

    pub(super) fn render_window_close_overlay(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.window_close_confirming
            && !self.window_close_waiting
            && self.window_close_error.is_none()
        {
            return None;
        }
        let failed = self.window_close_error.is_some();
        let confirming = self.window_close_confirming;
        let mut dialog = div()
            .id("window-close-dialog")
            .debug_selector(|| "window-close-dialog".to_string())
            .track_focus(&self.window_close_dialog_focus)
            .w(px(440.))
            .max_w(relative(0.9))
            .rounded_lg()
            .border_1()
            .border_color(rgb(if failed { 0xE4B4B4 } else { BORDER }))
            .bg(rgb(PANEL))
            .p_6()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .text_size(px(17.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(rgb(TEXT))
                    .child(if failed {
                        "无法退出 Heron"
                    } else if confirming {
                        "退出 Heron？"
                    } else {
                        "正在退出 Heron…"
                    }),
            );
        if confirming {
            dialog = dialog
                .child(
                    div()
                        .debug_selector(|| "window-close-confirmation".to_string())
                        .text_size(px(11.5))
                        .line_height(px(19.))
                        .text_color(rgb(MUTED))
                        .child("取消正在运行的工作并确认清理完成后，Heron 会退出。"),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .justify_end()
                        .gap_2()
                        .child(dialog_button(
                            "取消并退出",
                            "window-close-confirm",
                            AgentButtonKind::Danger,
                            &self.window_close_confirm_focus,
                            |this, window, cx| this.start_window_close_cleanup(window, cx),
                            cx,
                        ))
                        .child(dialog_button(
                            "继续运行",
                            "window-close-cancel",
                            AgentButtonKind::Primary,
                            &self.window_close_cancel_focus,
                            |this, window, cx| this.cancel_window_close_confirmation(window, cx),
                            cx,
                        )),
                );
        } else if let Some(error) = &self.window_close_error {
            dialog = dialog
                .child(
                    div()
                        .debug_selector(|| "window-close-error-title".to_string())
                        .text_size(px(12.))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(rgb(ERROR))
                        .child("清理未完成，项目仍被锁定"),
                )
                .child(
                    div()
                        .debug_selector(|| "window-close-error".to_string())
                        .text_size(px(11.5))
                        .line_height(px(19.))
                        .text_color(rgb(MUTED))
                        .child(error.clone()),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .justify_end()
                        .gap_2()
                        .child(dialog_button(
                            "重试清理",
                            "window-close-retry",
                            AgentButtonKind::Danger,
                            &self.window_close_retry_focus,
                            |this, window, cx| this.start_window_close_cleanup(window, cx),
                            cx,
                        ))
                        .child(dialog_button(
                            "返回应用",
                            "window-close-dismiss",
                            AgentButtonKind::Primary,
                            &self.window_close_dismiss_focus,
                            |this, window, cx| this.dismiss_window_close(window, cx),
                            cx,
                        )),
                );
        } else {
            dialog = dialog
                .child(
                    div()
                        .text_size(px(11.5))
                        .line_height(px(19.))
                        .text_color(rgb(MUTED))
                        .child("正在停止当前工作并确认进程清理，完成后会自动退出。"),
                )
                .child(
                    div()
                        .id("window-close-progress")
                        .debug_selector(|| "window-close-progress".to_string())
                        .text_size(px(11.5))
                        .text_color(rgb(ACCENT))
                        .child("正在取消并退出…"),
                );
        }
        Some(
            div()
                .id("window-close-overlay")
                .debug_selector(|| "window-close-overlay".to_string())
                .absolute()
                .top(px(0.))
                .right(px(0.))
                .bottom(px(0.))
                .left(px(0.))
                .occlude()
                .flex()
                .items_center()
                .justify_center()
                .bg(gpui::rgba(0x14203859))
                .child(dialog)
                .into_any_element(),
        )
    }

    fn agent_field_text(&self, field: AgentField) -> Option<&str> {
        match field {
            AgentField::Prompt => Some(&self.agent_ui.prompt),
            AgentField::Program => Some(&self.agent_ui.program),
            AgentField::Args => Some(&self.agent_ui.args),
            AgentField::Model => Some(&self.agent_ui.model),
            AgentField::McpReceipt => Some(&self.mcp_ui.receipt),
            AgentField::McpName => Some(&self.mcp_ui.name),
        }
    }

    fn agent_field_text_mut(&mut self, field: AgentField) -> &mut String {
        match field {
            AgentField::Prompt => &mut self.agent_ui.prompt,
            AgentField::Program => &mut self.agent_ui.program,
            AgentField::Args => &mut self.agent_ui.args,
            AgentField::Model => &mut self.agent_ui.model,
            AgentField::McpReceipt => &mut self.mcp_ui.receipt,
            AgentField::McpName => &mut self.mcp_ui.name,
        }
    }

    fn agent_selection_bytes(&self, text: &str) -> Option<Range<usize>> {
        let cursor = clamp_char_boundary(text, self.agent_ui.cursor);
        let anchor = self
            .agent_ui
            .anchor
            .map(|anchor| clamp_char_boundary(text, anchor))?;
        (anchor != cursor).then(|| anchor.min(cursor)..anchor.max(cursor))
    }

    fn agent_text_fields(&self) -> Vec<AgentField> {
        if self.agent_ui.config_open {
            let mut fields = vec![
                AgentField::Prompt,
                AgentField::Program,
                AgentField::Args,
                AgentField::Model,
            ];
            if self.mcp_ui.open {
                if self.mcp_ui.connected.is_none() && self.mcp_ui.checked.is_none() {
                    fields.push(AgentField::McpReceipt);
                }
                if self.mcp_ui.checked.is_some() && self.mcp_ui.connected.is_none() {
                    fields.push(AgentField::McpName);
                }
            }
            fields
        } else {
            vec![AgentField::Prompt]
        }
    }

    fn cycle_agent_field(&mut self, direction: isize, window: &mut Window, cx: &mut Context<Self>) {
        let fields = self.agent_text_fields();
        if fields.is_empty() {
            return;
        }
        let current = self
            .agent_ui
            .active_field
            .and_then(|active| fields.iter().position(|field| *field == active))
            .unwrap_or(0) as isize;
        let next = (current + direction).rem_euclid(fields.len() as isize) as usize;
        self.focus_agent_field(fields[next], window, cx);
    }

    fn focus_agent_field(
        &mut self,
        field: AgentField,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.agent_ui.active_field != Some(field) {
            let length = self.agent_field_text(field).map_or(0, |text| text.len());
            self.agent_ui.cursor = length;
            self.agent_ui.anchor = None;
            self.agent_ui.marked_range = None;
            self.agent_ui.last_layout = None;
            self.agent_ui.last_bounds = None;
        }
        self.agent_ui.active_field = Some(field);
        window.focus(&self.agent_focus, cx);
        window.request_virtual_keyboard();
        window.notify_text_input_changed(&self.agent_focus);
        window.notify_text_selection_changed(&self.agent_focus);
        cx.notify();
    }

    pub(super) fn agent_text_for_range(
        &self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
    ) -> Option<String> {
        let field = self.agent_ui.active_field?;
        let text = self.agent_field_text(field)?;
        let start = clamp_char_boundary(text, offset_from_utf16(text, range_utf16.start));
        let end = clamp_char_boundary(text, offset_from_utf16(text, range_utf16.end)).max(start);
        actual_range.replace(offset_to_utf16(text, start)..offset_to_utf16(text, end));
        text.get(start..end).map(str::to_string)
    }

    pub(super) fn agent_selection_for_input(&self) -> Option<UTF16Selection> {
        let field = self.agent_ui.active_field?;
        let text = self.agent_field_text(field)?;
        let cursor = clamp_char_boundary(text, self.agent_ui.cursor);
        let anchor = self
            .agent_ui
            .anchor
            .map(|anchor| clamp_char_boundary(text, anchor))
            .unwrap_or(cursor);
        let (start, end, reversed) = if anchor <= cursor {
            (anchor, cursor, false)
        } else {
            (cursor, anchor, true)
        };
        Some(UTF16Selection {
            range: offset_to_utf16(text, start)..offset_to_utf16(text, end),
            reversed,
        })
    }

    pub(super) fn agent_marked_text_range(&self) -> Option<Range<usize>> {
        let field = self.agent_ui.active_field?;
        let text = self.agent_field_text(field)?;
        self.agent_ui.marked_range.as_ref().map(|range| {
            let start = clamp_char_boundary(text, range.start);
            let end = clamp_char_boundary(text, range.end).max(start);
            offset_to_utf16(text, start)..offset_to_utf16(text, end)
        })
    }

    pub(super) fn agent_unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.agent_ui.marked_range.take().is_some() {
            window.notify_text_input_changed(&self.agent_focus);
            cx.notify();
        }
    }

    fn replace_agent_range(
        &mut self,
        start: usize,
        end: usize,
        replacement: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(field) = self.agent_ui.active_field else {
            return;
        };
        let current = self.agent_field_text(field).unwrap_or_default().to_string();
        let start = clamp_char_boundary(&current, start.min(current.len()));
        let end = clamp_char_boundary(&current, end.min(current.len())).max(start);
        let replacement = sanitize_single_line(replacement);
        self.agent_field_text_mut(field)
            .replace_range(start..end, &replacement);
        self.agent_ui.cursor = start + replacement.len();
        self.agent_ui.anchor = None;
        self.agent_ui.marked_range = None;
        self.agent_ui.error = None;
        window.notify_text_input_changed(&self.agent_focus);
        window.notify_text_selection_changed(&self.agent_focus);
        cx.notify();
    }

    pub(super) fn agent_replace_input_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(field) = self.agent_ui.active_field else {
            return;
        };
        let Some(text) = self.agent_field_text(field).map(str::to_string) else {
            return;
        };
        let (start, end) = if let Some(range) = range_utf16 {
            (
                clamp_char_boundary(&text, offset_from_utf16(&text, range.start)),
                clamp_char_boundary(&text, offset_from_utf16(&text, range.end)),
            )
        } else if let Some(marked) = self.agent_ui.marked_range.take() {
            (
                clamp_char_boundary(&text, marked.start),
                clamp_char_boundary(&text, marked.end),
            )
        } else if let Some(selection) = self.agent_selection_bytes(&text) {
            (selection.start, selection.end)
        } else {
            let cursor = clamp_char_boundary(&text, self.agent_ui.cursor);
            (cursor, cursor)
        };
        self.replace_agent_range(start, end.max(start), new_text, window, cx);
    }

    pub(super) fn agent_replace_and_mark_input_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(field) = self.agent_ui.active_field else {
            return;
        };
        let Some(text) = self.agent_field_text(field).map(str::to_string) else {
            return;
        };
        let (start, end) = if let Some(range) = range_utf16 {
            (
                clamp_char_boundary(&text, offset_from_utf16(&text, range.start)),
                clamp_char_boundary(&text, offset_from_utf16(&text, range.end)),
            )
        } else if let Some(marked) = self.agent_ui.marked_range.take() {
            (
                clamp_char_boundary(&text, marked.start),
                clamp_char_boundary(&text, marked.end),
            )
        } else if let Some(selection) = self.agent_selection_bytes(&text) {
            (selection.start, selection.end)
        } else {
            let cursor = clamp_char_boundary(&text, self.agent_ui.cursor);
            (cursor, cursor)
        };
        let sanitized = sanitize_single_line(new_text);
        self.replace_agent_range(start, end.max(start), &sanitized, window, cx);
        if !sanitized.is_empty() {
            self.agent_ui.marked_range = Some(start..start + sanitized.len());
            if let Some(selected) = new_selected_range_utf16 {
                let relative_start = offset_from_utf16(&sanitized, selected.start);
                let relative_end = offset_from_utf16(&sanitized, selected.end).max(relative_start);
                self.agent_ui.anchor = Some(start + relative_start);
                self.agent_ui.cursor = start + relative_end;
            }
            window.notify_text_input_changed(&self.agent_focus);
            window.notify_text_selection_changed(&self.agent_focus);
            cx.notify();
        }
    }

    pub(super) fn agent_bounds_for_range(
        &self,
        range_utf16: Range<usize>,
        bounds: Bounds<gpui::Pixels>,
    ) -> Option<Bounds<gpui::Pixels>> {
        let field = self.agent_ui.active_field?;
        let text = self.agent_field_text(field)?;
        let line = self.agent_ui.last_layout.as_ref()?;
        let display = sanitize_single_line(text);
        if line.text.as_ref() != display.as_str() {
            return None;
        }
        let start = clamp_char_boundary(text, offset_from_utf16(text, range_utf16.start));
        let end = clamp_char_boundary(text, offset_from_utf16(text, range_utf16.end));
        Some(Bounds::from_corners(
            point(bounds.left() + line.x_for_index(start), bounds.top()),
            point(bounds.left() + line.x_for_index(end), bounds.bottom()),
        ))
    }

    pub(super) fn agent_character_index_for_point(
        &self,
        point: gpui::Point<gpui::Pixels>,
    ) -> Option<usize> {
        let field = self.agent_ui.active_field?;
        let text = self.agent_field_text(field)?;
        let line = self.agent_ui.last_layout.as_ref()?;
        let bounds = self.agent_ui.last_bounds?;
        let point = bounds.localize(&point)?;
        let display = sanitize_single_line(text);
        if line.text.as_ref() != display.as_str() {
            return None;
        }
        let utf8_index = clamp_char_boundary(text, line.closest_index_for_x(point.x));
        Some(offset_to_utf16(text, utf8_index))
    }

    pub(super) fn agent_text_length_utf16(&self) -> usize {
        self.agent_ui
            .active_field
            .and_then(|field| self.agent_field_text(field))
            .map_or(0, |text| text.encode_utf16().count())
    }

    pub(super) fn agent_set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(field) = self.agent_ui.active_field else {
            return;
        };
        let Some(text) = self.agent_field_text(field).map(str::to_string) else {
            return;
        };
        let start = clamp_char_boundary(&text, offset_from_utf16(&text, range_utf16.start));
        let end = clamp_char_boundary(&text, offset_from_utf16(&text, range_utf16.end));
        self.agent_ui.cursor = end;
        self.agent_ui.anchor = (start != end).then_some(start);
        window.notify_text_selection_changed(&self.agent_focus);
        cx.notify();
    }

    pub(super) fn agent_accepts_text_input(&self) -> bool {
        self.agent_ui.open && self.agent_ui.active_field.is_some()
    }

    fn move_agent_cursor(
        &mut self,
        target: usize,
        extend_selection: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(field) = self.agent_ui.active_field else {
            return;
        };
        let Some(text) = self.agent_field_text(field).map(str::to_string) else {
            return;
        };
        let new_cursor = clamp_char_boundary(&text, target);
        if extend_selection {
            if self.agent_ui.anchor.is_none() {
                self.agent_ui.anchor = Some(clamp_char_boundary(&text, self.agent_ui.cursor));
            }
        } else {
            self.agent_ui.anchor = None;
        }
        self.agent_ui.cursor = new_cursor;
        self.agent_ui.marked_range = None;
        window.notify_text_selection_changed(&self.agent_focus);
        cx.notify();
    }

    pub(super) fn on_agent_key_down(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.agent_ui.active_field.is_none() || self.agent_ui.marked_range.is_some() {
            return;
        }
        let key = event.keystroke.key.to_ascii_lowercase();
        let modifiers = event.keystroke.modifiers;
        let secondary = if cx.platform_info().is_mac() {
            modifiers.platform
        } else {
            modifiers.control
        };
        if secondary && key == "a" {
            let Some(text) = self
                .agent_ui
                .active_field
                .and_then(|field| self.agent_field_text(field))
                .map(str::to_string)
            else {
                return;
            };
            self.agent_ui.anchor = Some(0);
            self.agent_ui.cursor = text.len();
            self.agent_ui.marked_range = None;
            window.notify_text_selection_changed(&self.agent_focus);
            cx.notify();
            cx.stop_propagation();
            return;
        }
        if secondary && matches!(key.as_str(), "c" | "x" | "v") {
            let Some(text) = self
                .agent_ui
                .active_field
                .and_then(|field| self.agent_field_text(field))
                .map(str::to_string)
            else {
                return;
            };
            let selection = self.agent_selection_bytes(&text);
            match key.as_str() {
                "c" => {
                    if let Some(range) = selection {
                        if let Some(selected) = text.get(range) {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                selected.to_string(),
                            ));
                        }
                    }
                }
                "x" => {
                    if let Some(range) = selection {
                        self.replace_agent_range(range.start, range.end, "", window, cx);
                    }
                }
                "v" => {
                    if let Some(pasted) = cx.read_from_clipboard().and_then(|item| item.text()) {
                        let (start, end) = selection.map_or_else(
                            || {
                                let cursor = clamp_char_boundary(&text, self.agent_ui.cursor);
                                (cursor, cursor)
                            },
                            |range| (range.start, range.end),
                        );
                        self.replace_agent_range(start, end, &pasted, window, cx);
                    }
                }
                _ => {}
            }
            cx.stop_propagation();
            return;
        }
        let Some(text) = self
            .agent_ui
            .active_field
            .and_then(|field| self.agent_field_text(field))
            .map(str::to_string)
        else {
            return;
        };
        let cursor = clamp_char_boundary(&text, self.agent_ui.cursor);
        let selection = self.agent_selection_bytes(&text);
        let extend = modifiers.shift;
        match key.as_str() {
            "escape" => {
                self.agent_ui.clear_input_focus();
                window.focus(&self.root_focus, cx);
                cx.notify();
            }
            "enter" => {
                if self.agent_ui.active_field == Some(AgentField::Prompt) {
                    self.send_agent(cx);
                } else {
                    self.agent_ui.clear_input_focus();
                    window.focus(&self.root_focus, cx);
                    cx.notify();
                }
            }
            "tab" => self.cycle_agent_field(if modifiers.shift { -1 } else { 1 }, window, cx),
            "left" => {
                let target = selection.map_or_else(
                    || previous_char_boundary(&text, cursor),
                    |range| range.start,
                );
                self.move_agent_cursor(target, extend, window, cx);
            }
            "right" => {
                let target =
                    selection.map_or_else(|| next_char_boundary(&text, cursor), |range| range.end);
                self.move_agent_cursor(target, extend, window, cx);
            }
            "home" => self.move_agent_cursor(0, extend, window, cx),
            "end" => self.move_agent_cursor(text.len(), extend, window, cx),
            "backspace" => {
                if let Some(range) = selection {
                    self.replace_agent_range(range.start, range.end, "", window, cx);
                } else if cursor > 0 {
                    let previous = previous_char_boundary(&text, cursor);
                    self.replace_agent_range(previous, cursor, "", window, cx);
                }
            }
            "delete" => {
                if let Some(range) = selection {
                    self.replace_agent_range(range.start, range.end, "", window, cx);
                } else if cursor < text.len() {
                    let next = next_char_boundary(&text, cursor);
                    self.replace_agent_range(cursor, next, "", window, cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    pub(super) fn render_agent_input(
        &self,
        field: AgentField,
        selector: String,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let active = self.agent_ui.active_field == Some(field);
        let value = self.agent_field_text(field).unwrap_or_default().to_string();
        let placeholder = agent_field_placeholder(field);
        let listener = cx.listener(move |this, _, window, cx| {
            cx.stop_propagation();
            this.focus_agent_field(field, window, cx);
        });
        let id_selector = selector.clone();
        let debug_selector = selector;
        let mut input = div()
            .id(id_selector)
            .debug_selector(move || debug_selector.clone())
            .h(px(28.))
            .w_full()
            .px_2()
            .flex()
            .items_center()
            .rounded_md()
            .border_1()
            .border_color(rgb(if active { ACCENT } else { BORDER }))
            .bg(rgb(if active { 0xFAFBFD } else { PANEL }))
            .text_size(px(11.5))
            .text_color(rgb(TEXT))
            .cursor(CursorStyle::IBeam)
            .on_mouse_down(MouseButton::Left, listener);
        if active {
            input = input
                .track_focus(&self.agent_focus)
                .on_key_down(cx.listener(Self::on_agent_key_down))
                .child(AgentInputElement {
                    app: cx.entity(),
                    field,
                });
        } else if value.is_empty() {
            input = input.child(
                div()
                    .text_size(px(10.5))
                    .text_color(rgb(FAINT))
                    .child(placeholder),
            );
        } else {
            input = input.child(
                div()
                    .min_w(px(0.))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .truncate()
                    .text_size(px(11.5))
                    .text_color(rgb(TEXT))
                    .child(sanitize_single_line(&value)),
            );
        }
        input.into_any_element()
    }

    pub(super) fn render_agent_dock(&self, cx: &mut Context<Self>) -> AnyElement {
        let running = self.agent_ui.running;
        let starting = self.agent_ui.starting;
        let configured = !self.agent_ui.program.trim().is_empty();
        let cleanup_pending = self.agent_ui.cleanup_run_id.is_some();
        let pending_permission = self.agent_ui.detail.as_ref().is_some_and(|detail| {
            detail
                .permissions
                .iter()
                .any(|permission| permission.status == AgentPermissionStatus::Pending)
        });
        let (status_label, status_color) = if cleanup_pending {
            ("清理待确认", WARN)
        } else if self.agent_ui.stopping {
            ("正在停止", WARN)
        } else if running || starting {
            ("运行中", ACCENT)
        } else if pending_permission {
            ("需要授权", ERROR)
        } else if self
            .agent_ui
            .detail
            .as_ref()
            .is_some_and(|detail| detail.run.status == AgentRunStatus::Failed)
        {
            ("失败", ERROR)
        } else if configured {
            ("就绪", OK)
        } else {
            ("未配置", MUTED)
        };

        let mut header_right: Vec<AnyElement> = Vec::new();
        header_right.push(agent_button(
            "配置",
            "agent-config-toggle",
            AgentButtonKind::Secondary,
            true,
            |this, cx| this.toggle_agent_config(cx),
            cx,
        ));
        header_right.push(agent_button(
            format!("历史 {}", self.agent_ui.runs.len()),
            "agent-history-toggle",
            AgentButtonKind::Secondary,
            true,
            |this, cx| this.toggle_agent_history(cx),
            cx,
        ));
        let can_clear = !running && !starting && !cleanup_pending && !self.agent_ui.runs.is_empty();
        header_right.push(agent_button(
            "清空",
            "agent-clear",
            AgentButtonKind::Danger,
            can_clear,
            |this, cx| this.request_clear_agent_history(cx),
            cx,
        ));
        header_right.push(agent_button(
            "×",
            "agent-close",
            AgentButtonKind::Secondary,
            true,
            |this, cx| this.toggle_agent_dock(cx),
            cx,
        ));

        let header = div()
            .id("agent-header")
            .debug_selector(|| "agent-header".to_string())
            .flex_none()
            .h(px(36.))
            .px_3()
            .flex()
            .flex_row()
            .items_center()
            .gap_2()
            .border_b_1()
            .border_color(rgb(BORDER))
            .bg(rgb(SIDEBAR))
            .child(
                div()
                    .text_size(px(12.))
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(rgb(TEXT))
                    .child("Agent"),
            )
            .child(
                div()
                    .debug_selector(|| "agent-status".to_string())
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_1()
                    .text_size(px(10.5))
                    .text_color(rgb(status_color))
                    .child(
                        div()
                            .w(px(6.))
                            .h(px(6.))
                            .rounded_full()
                            .bg(rgb(status_color)),
                    )
                    .child(status_label),
            )
            .child(div().flex_1())
            .children(header_right);

        let mut bars: Vec<AnyElement> = Vec::new();
        if self.agent_ui.confirm_clear {
            bars.push(
                div()
                    .id("agent-clear-confirm")
                    .debug_selector(|| "agent-clear-confirm".to_string())
                    .flex_none()
                    .px_3()
                    .py_2()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .border_b_1()
                    .border_color(rgb(BORDER))
                    .bg(rgb(0xFFF7F7))
                    .text_size(px(11.))
                    .text_color(rgb(TEXT))
                    .child(
                        div()
                            .flex_1()
                            .child("将删除当前项目的全部 Agent 对话记录。"),
                    )
                    .child(agent_button(
                        "清空",
                        "agent-clear-confirm-yes",
                        AgentButtonKind::Danger,
                        true,
                        |this, cx| this.confirm_clear_agent_history(cx),
                        cx,
                    ))
                    .child(agent_button(
                        "取消",
                        "agent-clear-confirm-no",
                        AgentButtonKind::Secondary,
                        true,
                        |this, cx| {
                            this.agent_ui.confirm_clear = false;
                            cx.notify();
                        },
                        cx,
                    ))
                    .into_any_element(),
            );
        }
        if let Some(run_id) = &self.agent_ui.cleanup_run_id {
            let mut cleanup_row = div()
                .id("agent-cleanup-banner")
                .debug_selector(|| "agent-cleanup-banner".to_string())
                .flex_none()
                .px_3()
                .py_2()
                .flex()
                .flex_col()
                .gap_2()
                .border_b_1()
                .border_color(rgb(0xF0D0D0))
                .bg(rgb(0xFFF7F7))
                .text_size(px(11.))
                .text_color(rgb(TEXT))
                .child(
                    div()
                        .text_color(rgb(ERROR))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(format!("清理待确认 · {run_id}")),
                )
                .child(div().text_size(px(10.5)).text_color(rgb(MUTED)).child(
                    if self.agent_ui.cleanup_in_memory {
                        "会话已停止，但进程树清理尚未确认。请先重试清理。"
                    } else {
                        "上次会话未确认清理。确认没有遗留进程后才能继续或关闭。"
                    },
                ));
            if let Some(error) = &self.agent_ui.cleanup_error {
                cleanup_row = cleanup_row.child(
                    div()
                        .debug_selector(|| "agent-cleanup-error".to_string())
                        .text_size(px(10.5))
                        .text_color(rgb(ERROR))
                        .child(error.clone()),
                );
            }
            let mut actions: Vec<AnyElement> = Vec::new();
            actions.push(agent_button(
                "重试清理",
                "agent-cleanup-retry",
                AgentButtonKind::Secondary,
                !self.agent_ui.cleanup_busy,
                |this, cx| this.retry_agent_cleanup(cx),
                cx,
            ));
            if !self.agent_ui.cleanup_in_memory {
                if self.agent_ui.confirm_cleanup_ack {
                    actions.push(agent_button(
                        "确认清理",
                        "agent-cleanup-ack-confirm",
                        AgentButtonKind::Danger,
                        !self.agent_ui.cleanup_busy,
                        |this, cx| this.acknowledge_agent_cleanup(cx),
                        cx,
                    ));
                    actions.push(agent_button(
                        "取消",
                        "agent-cleanup-ack-cancel",
                        AgentButtonKind::Secondary,
                        true,
                        |this, cx| {
                            this.agent_ui.confirm_cleanup_ack = false;
                            cx.notify();
                        },
                        cx,
                    ));
                } else {
                    actions.push(agent_button(
                        "确认无遗留进程",
                        "agent-cleanup-ack",
                        AgentButtonKind::Danger,
                        !self.agent_ui.cleanup_busy,
                        |this, cx| this.acknowledge_agent_cleanup(cx),
                        cx,
                    ));
                }
            }
            cleanup_row = cleanup_row.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .children(actions),
            );
            bars.push(cleanup_row.into_any_element());
        }
        if self.agent_ui.link_error.is_some()
            || self.agent_ui.error.is_some()
            || self.agent_ui.notice.is_some()
        {
            let (text, color) = if let Some(error) = &self.agent_ui.link_error {
                (format!("无法打开链接：{error}"), ERROR)
            } else if let Some(error) = &self.agent_ui.error {
                (error.clone(), ERROR)
            } else {
                (self.agent_ui.notice.clone().unwrap_or_default(), OK)
            };
            bars.push(
                div()
                    .debug_selector(|| "agent-message-banner".to_string())
                    .flex_none()
                    .px_3()
                    .py_2()
                    .border_b_1()
                    .border_color(rgb(BORDER))
                    .bg(rgb(0xFAFBFD))
                    .text_size(px(10.5))
                    .text_color(rgb(color))
                    .child(text)
                    .into_any_element(),
            );
        }

        let mut content_children: Vec<AnyElement> = Vec::new();
        if self.agent_ui.config_open {
            content_children.push(self.render_agent_config(cx));
        }
        if self.agent_ui.history_open {
            content_children.push(self.render_agent_history(cx));
        }
        content_children.push(self.render_agent_conversation(cx));

        let composer = self.render_agent_composer(cx);

        div()
            .id("agent-dock")
            .debug_selector(|| "agent-dock".to_string())
            .w(px(AGENT_DOCK_WIDTH))
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(rgb(PANEL))
            .border_l_1()
            .border_color(rgb(BORDER))
            .child(header)
            .children(bars)
            .children(content_children)
            .child(composer)
            .into_any_element()
    }

    fn render_agent_config(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut rows: Vec<AnyElement> = Vec::new();
        rows.push(self.render_mcp_access(cx));
        if !self.agent_ui.detected.is_empty() {
            let mut detected_rows: Vec<AnyElement> = Vec::new();
            for (index, agent) in self.agent_ui.detected.iter().enumerate() {
                let agent_value = agent.clone();
                let label = format!("{} · {}", agent.name, agent.path);
                detected_rows.push(
                    div()
                        .id(format!("agent-detected-{index}"))
                        .debug_selector(move || format!("agent-detected-{index}"))
                        .w_full()
                        .px_2()
                        .py(px(4.))
                        .rounded_md()
                        .cursor_pointer()
                        .hover(|style| style.bg(rgb(0xEEF2F7)))
                        .text_size(px(10.5))
                        .text_color(rgb(TEXT))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .truncate()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.select_detected_agent(agent_value.clone(), cx);
                        }))
                        .child(label)
                        .into_any_element(),
                );
            }
            rows.push(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_size(px(10.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(rgb(MUTED))
                            .child("本机检测到的 Agent"),
                    )
                    .children(detected_rows)
                    .into_any_element(),
            );
        } else if self.agent_ui.detected_loaded {
            rows.push(
                div()
                    .text_size(px(10.5))
                    .text_color(rgb(FAINT))
                    .child("未检测到已知命令行 Agent；请手动填写程序路径。")
                    .into_any_element(),
            );
        }

        let runtime_name = agent_runtime_name(&self.agent_ui.runtime_id);
        rows.push(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .child(agent_button(
                    format!("运行时：{runtime_name}"),
                    "agent-runtime-cycle",
                    AgentButtonKind::Secondary,
                    true,
                    |this, cx| this.cycle_agent_runtime(cx),
                    cx,
                ))
                .child(agent_button(
                    format!(
                        "权限：{}",
                        permission_policy_label(self.agent_ui.permission)
                    ),
                    "agent-permission-cycle",
                    AgentButtonKind::Secondary,
                    true,
                    |this, cx| this.cycle_agent_permission(cx),
                    cx,
                ))
                .into_any_element(),
        );
        rows.push(self.render_agent_input(AgentField::Program, "agent-program-input".into(), cx));
        rows.push(self.render_agent_input(AgentField::Args, "agent-args-input".into(), cx));
        rows.push(self.render_agent_input(AgentField::Model, "agent-model-input".into(), cx));

        div()
            .id("agent-config-panel")
            .debug_selector(|| "agent-config-panel".to_string())
            .flex_none()
            .w_full()
            .max_h(px(420.))
            .min_h(px(0.))
            .overflow_y_scroll()
            .p_3()
            .flex()
            .flex_col()
            .gap_2()
            .border_b_1()
            .border_color(rgb(BORDER))
            .bg(rgb(SIDEBAR))
            .children(rows)
            .into_any_element()
    }

    fn render_agent_history(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut rows: Vec<AnyElement> = Vec::new();
        if self.agent_ui.runs.is_empty() {
            rows.push(
                div()
                    .text_size(px(10.5))
                    .text_color(rgb(FAINT))
                    .child(if self.agent_ui.runs_loaded {
                        "暂无历史会话"
                    } else {
                        "正在读取历史…"
                    })
                    .into_any_element(),
            );
        }
        for (index, run) in self.agent_ui.runs.iter().take(30).enumerate() {
            let run_id = run.id.clone();
            let active = self.agent_ui.selected_run_id.as_deref() == Some(run.id.as_str());
            let prompt = super::truncate_text(&run.prompt.replace('\n', " "), 34);
            let id_selector = format!("agent-run-{index}");
            let debug_selector = id_selector.clone();
            rows.push(
                div()
                    .id(id_selector)
                    .debug_selector(move || debug_selector.clone())
                    .w_full()
                    .px_2()
                    .py(px(5.))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .rounded_md()
                    .cursor_pointer()
                    .bg(rgb(if active { ACCENT_SOFT } else { PANEL }))
                    .hover(|style| style.bg(rgb(0xEEF2F7)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.select_agent_run(run_id.clone(), cx);
                    }))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .text_size(px(10.))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(rgb(agent_status_color(run.status)))
                                    .child(agent_status_label(run.status)),
                            )
                            .child(
                                div()
                                    .min_w(px(0.))
                                    .flex_1()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .truncate()
                                    .text_size(px(10.5))
                                    .text_color(rgb(TEXT))
                                    .child(prompt),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(9.5))
                            .text_color(rgb(FAINT))
                            .child(run.id.clone()),
                    )
                    .into_any_element(),
            );
        }
        div()
            .id("agent-history")
            .debug_selector(|| "agent-history".to_string())
            .flex_none()
            .max_h(px(190.))
            .overflow_y_scroll()
            .p_2()
            .flex()
            .flex_col()
            .gap_1()
            .border_b_1()
            .border_color(rgb(BORDER))
            .bg(rgb(PANEL))
            .children(rows)
            .into_any_element()
    }

    fn render_agent_conversation(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut children: Vec<AnyElement> = Vec::new();
        let detail = self.agent_ui.detail.as_ref();
        if detail.is_none() {
            let message = if self.agent_ui.detail_loading {
                "正在读取会话…"
            } else if self.agent_ui.runs.is_empty() {
                "在下方输入任务，开始当前项目的 Agent 会话。"
            } else {
                "选择一条历史会话查看对话。"
            };
            children.push(
                div()
                    .debug_selector(|| "agent-empty".to_string())
                    .flex_1()
                    .p_4()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(11.5))
                    .text_color(rgb(MUTED))
                    .child(message)
                    .into_any_element(),
            );
            return div()
                .id("agent-conversation")
                .debug_selector(|| "agent-conversation".to_string())
                .flex_1()
                .min_h(px(0.))
                .w_full()
                .flex()
                .flex_col()
                .overflow_y_scroll()
                .children(children)
                .into_any_element();
        }
        let detail = detail.unwrap();
        if let Some(error) = &self.agent_ui.detail_error {
            children.push(agent_notice(error.clone(), ERROR));
        }
        let start_index = detail.messages.len().saturating_sub(VISIBLE_MESSAGE_LIMIT);
        if start_index > 0 {
            children.push(agent_notice(
                format!("更早的 {start_index} 条消息已折叠"),
                FAINT,
            ));
        }
        let mut links: Vec<String> = Vec::new();
        for message in detail.messages.iter().skip(start_index) {
            if message.kind == AgentMessageKind::Permission
                || message.kind == AgentMessageKind::Diff
            {
                continue;
            }
            let message_links = extract_agent_external_links(&message.text);
            for link in message_links {
                if !links.contains(&link) {
                    links.push(link);
                }
            }
            children.push(render_agent_message(message));
        }

        for permission in &detail.permissions {
            children.push(self.render_agent_permission(&detail.run, permission, cx));
        }
        for change in &detail.file_changes {
            children.push(self.render_agent_change(&detail.run, change, cx));
        }
        if !links.is_empty() {
            let mut link_buttons: Vec<AnyElement> = Vec::new();
            for (index, url) in links.into_iter().take(8).enumerate() {
                let url_value = url.clone();
                let selector = format!("agent-link-{index}");
                let debug_selector = selector.clone();
                link_buttons.push(
                    div()
                        .id(selector)
                        .debug_selector(move || debug_selector.clone())
                        .px_2()
                        .py(px(3.))
                        .rounded_md()
                        .border_1()
                        .border_color(rgb(BORDER))
                        .bg(rgb(PANEL))
                        .cursor_pointer()
                        .hover(|style| style.bg(rgb(ACCENT_SOFT)))
                        .text_size(px(10.5))
                        .text_color(rgb(ACCENT))
                        .child(super::truncate_text(&url_value, 44))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.open_agent_link(url_value.clone(), cx);
                        }))
                        .into_any_element(),
                );
            }
            children.push(
                div()
                    .px_3()
                    .pb_2()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_size(px(10.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(rgb(MUTED))
                            .child("消息中的链接"),
                    )
                    .children(link_buttons)
                    .into_any_element(),
            );
        }

        let showing_active = self.agent_ui.running
            && self.agent_ui.selected_run_id.as_deref() == Some(detail.run.id.as_str());
        if showing_active {
            children.push(
                div()
                    .debug_selector(|| "agent-streaming".to_string())
                    .px_3()
                    .pb_3()
                    .text_size(px(11.))
                    .text_color(rgb(ACCENT))
                    .child(if self.agent_ui.stopping {
                        "正在取消 Agent…"
                    } else {
                        "Agent 正在回复…"
                    })
                    .into_any_element(),
            );
        }

        div()
            .id("agent-conversation")
            .debug_selector(|| "agent-conversation".to_string())
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .flex()
            .flex_col()
            .gap_1()
            .overflow_y_scroll()
            .py_2()
            .children(children)
            .into_any_element()
    }

    fn render_agent_permission(
        &self,
        run: &AgentRunRecord,
        permission: &AgentPermissionRequestRecord,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut card = div()
            .debug_selector(move || format!("agent-permission-{}", permission.id))
            .mx_3()
            .my_2()
            .p_3()
            .rounded_md()
            .border_1()
            .border_color(rgb(0xE3C9C3))
            .bg(rgb(0xFBF6F5))
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .text_size(px(10.5))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(rgb(ERROR))
                    .child("需要授权"),
            )
            .child(
                div()
                    .text_size(px(11.5))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(rgb(TEXT))
                    .child(permission.title.clone()),
            );
        match permission.status {
            AgentPermissionStatus::Pending => {
                card = card.child(
                    div()
                        .text_size(px(10.5))
                        .text_color(rgb(MUTED))
                        .child("Agent 请求在项目目录内执行操作。未响应会在 120 秒后被拒绝。"),
                );
                if permission.options.is_empty() {
                    card = card.child(
                        div()
                            .text_size(px(10.5))
                            .text_color(rgb(MUTED))
                            .child("适配器没有提供可选项；不响应会在超时后被拒绝。"),
                    );
                } else {
                    let token = self.agent_ui.active_token.clone().filter(|token| {
                        token.run_id == run.id && self.agent_ui.permission_busy.is_none()
                    });
                    for (index, option) in permission.options.iter().enumerate() {
                        let enabled = token.is_some();
                        let kind = if option.kind.starts_with("allow") {
                            AgentButtonKind::Primary
                        } else if option.kind.starts_with("reject") {
                            AgentButtonKind::Danger
                        } else {
                            AgentButtonKind::Secondary
                        };
                        let label = format!("{} · {}", option.name, option.kind);
                        let selector = format!("agent-permission-{}-option-{index}", permission.id);
                        let token_value = token.clone();
                        let permission_id = permission.id.clone();
                        let option_id = option.id.clone();
                        card = card.child(agent_button_with_listener(
                            label,
                            selector,
                            kind,
                            enabled,
                            move |this, cx| {
                                if let Some(token) = token_value.clone() {
                                    this.agent_respond_permission(
                                        token,
                                        permission_id.clone(),
                                        option_id.clone(),
                                        cx,
                                    );
                                }
                            },
                            cx,
                        ));
                    }
                }
            }
            AgentPermissionStatus::Resolved => {
                let selected = permission
                    .selected_option_id
                    .as_ref()
                    .and_then(|id| permission.options.iter().find(|option| &option.id == id))
                    .map(|option| option.name.clone())
                    .or_else(|| permission.selected_option_id.clone())
                    .unwrap_or_else(|| "已处理".to_string());
                card = card.child(
                    div()
                        .text_size(px(10.5))
                        .text_color(rgb(OK))
                        .child(format!("已选择：{selected}")),
                );
            }
            AgentPermissionStatus::Canceled => {
                card = card.child(
                    div()
                        .text_size(px(10.5))
                        .text_color(rgb(WARN))
                        .child("权限请求已取消"),
                );
            }
        }
        card.into_any_element()
    }

    fn render_agent_change(
        &self,
        run: &AgentRunRecord,
        change: &AgentFileChangeRecord,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut card = div()
            .debug_selector(move || format!("agent-change-{}", change.id))
            .mx_3()
            .my_2()
            .p_3()
            .rounded_md()
            .border_1()
            .border_color(rgb(BORDER))
            .bg(rgb(0xFAFBFD))
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .min_w(px(0.))
                            .flex_1()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .truncate()
                            .font_family(code_font())
                            .text_size(px(10.5))
                            .text_color(rgb(TEXT))
                            .child(change.path.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(10.))
                            .text_color(rgb(file_change_status_color(change.status)))
                            .child(file_change_status_label(change.status)),
                    ),
            );
        if change.status == AgentFileChangeStatus::Pending {
            let run_id = run.id.clone();
            let change_id = change.id.clone();
            let enabled = self.agent_ui.change_busy.is_none();
            card = card.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(agent_button(
                        "应用",
                        format!("agent-change-{}-apply", change.id),
                        AgentButtonKind::Primary,
                        enabled,
                        move |this, cx| {
                            this.agent_apply_change(run_id.clone(), change_id.clone(), cx);
                        },
                        cx,
                    ))
                    .child({
                        let run_id = run.id.clone();
                        let change_id = change.id.clone();
                        agent_button(
                            "拒绝",
                            format!("agent-change-{}-reject", change.id),
                            AgentButtonKind::Danger,
                            enabled,
                            move |this, cx| {
                                this.agent_reject_change(run_id.clone(), change_id.clone(), cx);
                            },
                            cx,
                        )
                    }),
            );
        }
        let preview = if change.new_text.is_empty() {
            "（空内容）".to_string()
        } else {
            tail_chars(&change.new_text, VISIBLE_CHANGE_PREVIEW_CHARS)
        };
        card = card.child(
            div()
                .id(format!("agent-change-preview-{}", change.id))
                .w_full()
                .max_h(px(110.))
                .overflow_y_scroll()
                .p_2()
                .rounded_md()
                .border_1()
                .border_color(rgb(BORDER))
                .bg(rgb(PANEL))
                .font_family(code_font())
                .text_size(px(10.))
                .text_color(rgb(TEXT))
                .whitespace_normal()
                .child(preview),
        );
        card.into_any_element()
    }

    fn render_agent_composer(&self, cx: &mut Context<Self>) -> AnyElement {
        let running = self.agent_ui.running || self.agent_ui.starting;
        let prompt_enabled = !running && self.agent_ui.cleanup_run_id.is_none();
        let prompt_input =
            self.render_agent_input(AgentField::Prompt, "agent-prompt-input".into(), cx);
        let runtime_name = agent_runtime_name(&self.agent_ui.runtime_id);
        let model = self.agent_ui.model.trim();
        let meta = if model.is_empty() {
            format!("{runtime_name} · 默认模型")
        } else {
            format!("{runtime_name} · {model}")
        };
        let can_send = prompt_enabled
            && !self.agent_ui.prompt.trim().is_empty()
            && !self.agent_ui.program.trim().is_empty()
            && !self.agent_ui.running
            && !self.agent_ui.starting;
        let action = if self.agent_ui.running {
            agent_button(
                if self.agent_ui.stopping {
                    "正在停止…"
                } else {
                    "停止"
                },
                "agent-stop",
                AgentButtonKind::Danger,
                !self.agent_ui.stopping,
                |this, cx| this.stop_agent(cx),
                cx,
            )
        } else {
            agent_button(
                "发送",
                "agent-send",
                AgentButtonKind::Primary,
                can_send,
                |this, cx| this.send_agent(cx),
                cx,
            )
        };
        div()
            .id("agent-composer")
            .debug_selector(|| "agent-composer".to_string())
            .flex_none()
            .p_3()
            .flex()
            .flex_col()
            .gap_2()
            .border_t_1()
            .border_color(rgb(BORDER))
            .bg(rgb(PANEL))
            .child(prompt_input)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_1()
                            .min_w(px(0.))
                            .child(
                                div()
                                    .px_2()
                                    .py(px(2.))
                                    .rounded_md()
                                    .bg(rgb(SIDEBAR))
                                    .text_size(px(10.))
                                    .text_color(rgb(MUTED))
                                    .child(format!(
                                        "权限 {}",
                                        permission_policy_label(self.agent_ui.permission)
                                    )),
                            )
                            .child(
                                div()
                                    .min_w(px(0.))
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .truncate()
                                    .text_size(px(10.))
                                    .text_color(rgb(FAINT))
                                    .child(meta),
                            ),
                    )
                    .child(div().flex_1())
                    .child(action),
            )
            .into_any_element()
    }
}

fn status_label_text(status: &str) -> &'static str {
    match status {
        "succeeded" => "已完成",
        "failed" => "失败",
        "canceled" | "cancelled" => "已取消",
        "interrupted" => "已中断",
        _ => "已结束",
    }
}

fn render_agent_message(message: &AgentMessageRecord) -> AnyElement {
    let seq = message.seq;
    match (message.role, message.kind) {
        (AgentMessageRole::User, _) => div()
            .w_full()
            .px_3()
            .my_1()
            .flex()
            .flex_row()
            .justify_end()
            .child(
                div()
                    .debug_selector(move || format!("agent-message-{seq}"))
                    .max_w(relative(0.9))
                    .px_3()
                    .py_2()
                    .rounded_lg()
                    .bg(rgb(ACCENT_SOFT))
                    .text_size(px(11.5))
                    .text_color(rgb(TEXT))
                    .whitespace_normal()
                    .child(message.text.clone()),
            )
            .into_any_element(),
        (_, AgentMessageKind::Notice) => agent_notice(message.text.clone(), MUTED),
        (_, AgentMessageKind::Tool) => {
            let title = message
                .payload_json
                .as_deref()
                .and_then(|payload| serde_json::from_str::<serde_json::Value>(payload).ok())
                .and_then(|value| {
                    value
                        .get("title")
                        .and_then(|title| title.as_str())
                        .map(str::to_string)
                })
                .or_else(|| (!message.text.trim().is_empty()).then(|| message.text.clone()))
                .unwrap_or_else(|| "工具调用".to_string());
            div()
                .debug_selector(move || format!("agent-tool-{seq}"))
                .mx_3()
                .my_1()
                .px_2()
                .py(px(4.))
                .rounded_md()
                .border_1()
                .border_color(rgb(BORDER))
                .bg(rgb(SIDEBAR))
                .text_size(px(10.5))
                .text_color(rgb(MUTED))
                .child(format!("工具 · {}", super::truncate_text(&title, 120)))
                .into_any_element()
        }
        _ => div()
            .debug_selector(move || format!("agent-message-{seq}"))
            .mx_3()
            .my_1()
            .w_full()
            .text_size(px(11.5))
            .text_color(rgb(TEXT))
            .whitespace_normal()
            .child(message.text.clone())
            .into_any_element(),
    }
}

fn agent_notice(text: String, color: u32) -> AnyElement {
    div()
        .mx_3()
        .my_1()
        .px_2()
        .py_2()
        .rounded_md()
        .bg(rgb(SIDEBAR))
        .text_size(px(10.5))
        .text_color(rgb(color))
        .whitespace_normal()
        .child(text)
        .into_any_element()
}

#[derive(Clone, Copy)]
pub(super) enum AgentButtonKind {
    Primary,
    Secondary,
    Danger,
}

pub(super) fn agent_button(
    label: impl Into<SharedString>,
    selector: impl Into<String>,
    kind: AgentButtonKind,
    enabled: bool,
    action: impl Fn(&mut HeronApp, &mut Context<HeronApp>) + 'static,
    cx: &mut Context<HeronApp>,
) -> AnyElement {
    agent_button_with_listener(label, selector, kind, enabled, action, cx)
}

fn agent_button_with_listener(
    label: impl Into<SharedString>,
    selector: impl Into<String>,
    kind: AgentButtonKind,
    enabled: bool,
    action: impl Fn(&mut HeronApp, &mut Context<HeronApp>) + 'static,
    cx: &mut Context<HeronApp>,
) -> AnyElement {
    let label = label.into();
    let selector = selector.into();
    let id_selector = selector.clone();
    let debug_selector = selector;
    let (border, background, color) = match kind {
        AgentButtonKind::Primary => (
            if enabled { ACCENT } else { 0xCBD5E1 },
            if enabled { ACCENT } else { 0xCBD5E1 },
            PANEL,
        ),
        AgentButtonKind::Secondary => (BORDER, PANEL, if enabled { 0x374151 } else { FAINT }),
        AgentButtonKind::Danger => (
            if enabled { 0xF0D0D0 } else { BORDER },
            if enabled { 0xFFF7F7 } else { SIDEBAR },
            if enabled { ERROR } else { FAINT },
        ),
    };
    div()
        .id(id_selector)
        .debug_selector(move || debug_selector.clone())
        .px_2()
        .py(px(4.))
        .rounded_md()
        .border_1()
        .border_color(rgb(border))
        .bg(rgb(background))
        .when(enabled, |this| {
            this.cursor_pointer()
                .hover(|style| style.opacity(0.88))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    action(this, cx);
                }))
        })
        .text_size(px(11.))
        .font_weight(if matches!(kind, AgentButtonKind::Primary) {
            gpui::FontWeight::SEMIBOLD
        } else {
            gpui::FontWeight::NORMAL
        })
        .text_color(rgb(color))
        .child(label)
        .into_any_element()
}

pub(super) fn dialog_button(
    label: &'static str,
    selector: &'static str,
    kind: AgentButtonKind,
    focus: &FocusHandle,
    action: impl Fn(&mut HeronApp, &mut Window, &mut Context<HeronApp>) + 'static,
    cx: &mut Context<HeronApp>,
) -> AnyElement {
    let (border, background, color) = match kind {
        AgentButtonKind::Primary => (ACCENT, ACCENT, PANEL),
        AgentButtonKind::Secondary => (BORDER, PANEL, TEXT),
        AgentButtonKind::Danger => (0xF0D0D0, 0xFFF7F7, ERROR),
    };
    div()
        .id(selector)
        .debug_selector(|| selector.to_string())
        .track_focus(focus)
        .tab_stop(true)
        .px_3()
        .py(px(7.))
        .rounded_md()
        .border_1()
        .border_color(rgb(border))
        .focus(|style| style.border_color(rgb(ACCENT)))
        .bg(rgb(background))
        .cursor_pointer()
        .hover(|style| style.opacity(0.88))
        .on_click(cx.listener(move |this, _, window, cx| {
            cx.stop_propagation();
            action(this, window, cx);
        }))
        .text_size(px(11.))
        .font_weight(if matches!(kind, AgentButtonKind::Primary) {
            gpui::FontWeight::SEMIBOLD
        } else {
            gpui::FontWeight::NORMAL
        })
        .text_color(rgb(color))
        .child(label)
        .into_any_element()
}

struct AgentInputElement {
    app: Entity<HeronApp>,
    field: AgentField,
}

struct AgentInputPrepaint {
    line: ShapedLine,
    selection: Option<PaintQuad>,
    cursor: PaintQuad,
    scroll_x: gpui::Pixels,
}

impl Element for AgentInputElement {
    type RequestLayoutState = ();
    type PrepaintState = AgentInputPrepaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut gpui::App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = window.line_height().max(px(22.)).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<gpui::Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut gpui::App,
    ) -> Self::PrepaintState {
        let app = self.app.read(cx);
        let style = window.text_style();
        let text = app
            .agent_field_text(self.field)
            .unwrap_or_default()
            .to_string();
        let placeholder = agent_field_placeholder(self.field);
        let display_text: SharedString = if text.is_empty() {
            placeholder.into()
        } else {
            sanitize_single_line(&text).into()
        };
        let display_color = if text.is_empty() {
            rgb(FAINT).into()
        } else {
            style.color
        };
        let run = TextRun {
            len: display_text.len(),
            font: style.font(),
            color: display_color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let font_pixels = style.font_size.to_pixels(window.rem_size());
        let line = window
            .text_system()
            .shape_line(display_text, font_pixels, &[run], None);
        let cursor_index = if text.is_empty() {
            0
        } else {
            clamp_char_boundary(&text, app.agent_ui.cursor)
        };
        let cursor_x = line.x_for_index(cursor_index);
        let max_visible_x = (bounds.size.width - px(12.)).max(px(0.));
        let scroll_x = if cursor_x > max_visible_x {
            cursor_x - max_visible_x
        } else {
            px(0.)
        };
        let visible_cursor_x = (cursor_x - scroll_x).max(px(0.));
        let cursor = fill(
            Bounds::new(
                point(bounds.left() + visible_cursor_x, bounds.top() + px(2.)),
                size(px(1.5), bounds.size.height - px(4.)),
            ),
            rgb(ACCENT),
        );
        let selection = if text.is_empty() {
            None
        } else {
            app.agent_selection_bytes(&text)
                .filter(|range| range.end > range.start)
                .and_then(|range| {
                    let start_x = (line.x_for_index(range.start) - scroll_x).max(px(0.));
                    let end_x = (line.x_for_index(range.end) - scroll_x).max(start_x);
                    (end_x > start_x).then(|| {
                        fill(
                            Bounds::from_corners(
                                point(bounds.left() + start_x, bounds.top() + px(2.)),
                                point(bounds.left() + end_x, bounds.bottom() - px(2.)),
                            ),
                            gpui::rgba(0x2563EB33),
                        )
                    })
                })
        };
        AgentInputPrepaint {
            line,
            selection,
            cursor,
            scroll_x,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<gpui::Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut gpui::App,
    ) {
        let focus_handle = self.app.read(cx).agent_focus.clone();
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.app.clone()),
            cx,
        );
        if let Some(selection) = &prepaint.selection {
            window.paint_quad(selection.clone());
        }
        prepaint
            .line
            .paint(
                point(bounds.left() - prepaint.scroll_x, bounds.top()),
                bounds.size.height,
                gpui::TextAlign::Left,
                None,
                window,
                cx,
            )
            .ok();
        let focused = focus_handle.is_focused(window);
        if focused {
            window.paint_quad(prepaint.cursor.clone());
        }
        let line = prepaint.line.clone();
        self.app.update(cx, |app, _| {
            app.agent_ui.last_layout = Some(line);
            app.agent_ui.last_bounds = Some(bounds);
            if !focused && app.agent_ui.marked_range.is_some() {
                app.agent_ui.marked_range = None;
            }
        });
    }
}
