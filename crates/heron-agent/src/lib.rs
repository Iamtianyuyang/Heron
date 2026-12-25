use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::oneshot;

use agent_client_protocol::schema::ProtocolVersion;
use agent_client_protocol::v1::schema::{
    CancelNotification, ContentBlock, ContentChunk, InitializeRequest, NewSessionRequest,
    PromptRequest, RequestPermissionOutcome, RequestPermissionRequest, RequestPermissionResponse,
    SelectedPermissionOutcome, SessionConfigKind, SessionConfigOption, SessionConfigOptionCategory,
    SessionConfigOptionValue, SessionConfigSelectOptions, SessionId, SessionNotification,
    SessionUpdate, SetSessionConfigOptionRequest, TextContent,
};
use agent_client_protocol::v1::schema::{PermissionOption, PermissionOptionKind};
use agent_client_protocol::v1::ConnectionTo;
use agent_client_protocol::{Agent, ByteStreams, Client};
use heron_process::Containment;

mod acp_process;
mod codex_app;
mod detect;
mod launch;
mod native;
mod pi_rpc;
mod runtime_defs;
mod session;
use acp_process::{AcpProcess, BoundedLineReader};
pub use detect::{detect_local_agents, LocalAgent};
pub use launch::{agent_command, is_batch_program, resolve_acp_program, resolve_node_shim};
pub use runtime_defs::{
    launch_plan, runtime_def, CapabilityState, CapabilitySupport, LaunchPlan, ModelCapability,
    ModelSource, ReasoningCapability, ReasoningSource, RuntimeCapabilities, RuntimeDef,
    StreamFormat, RUNTIME_DEFS,
};
pub use session::{
    run_session, PermissionPolicy, Runtime, SessionConfigSelection, SessionFailure, SessionOutcome,
    SessionRequest,
};

/// Stream capture limit for Agent child streams, in bytes. Matches the
/// documented single-CLI output contract.
pub const STREAM_TAIL_LIMIT: usize = 200_000;

/// Capture limit for a complete Agent output document, in bytes. Catalog
/// output is parsed whole, so it must never be silently truncated.
pub const STREAM_DATA_LIMIT: usize = 16 * 1024 * 1024;

/// Append `chunk` to `tail`, keeping only its last `limit` bytes so the
/// retention buffer never holds more than the capture bound.
fn push_tail(tail: &mut Vec<u8>, chunk: &[u8], limit: usize) {
    tail.extend_from_slice(chunk);
    if tail.len() > limit {
        let excess = tail.len() - limit;
        tail.drain(..excess);
    }
}

/// Read `reader` to end so the child never blocks on a full pipe, keeping
/// only its last `limit` bytes. The returned string is a lossy UTF-8 tail
/// that starts on a character boundary and is at most `limit` bytes.
pub fn read_stream_tail(mut reader: impl std::io::Read, limit: usize) -> String {
    let mut tail = Vec::new();
    let mut chunk = [0u8; 8 * 1024];
    loop {
        match reader.read(&mut chunk) {
            Ok(0) => break,
            Ok(read) => push_tail(&mut tail, &chunk[..read], limit),
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
    // A cut inside a multibyte character leaves continuation bytes at the
    // front; start the lossy conversion at the next character.
    let start = tail
        .iter()
        .position(|byte| byte & 0xC0 != 0x80)
        .unwrap_or(tail.len());
    let tail = String::from_utf8_lossy(&tail[start..]).to_string();
    // Each invalid byte becomes a 3-byte replacement character, so re-check
    // the decoded length before returning a byte-bounded payload.
    if tail.len() > limit {
        let mut start = tail.len() - limit;
        while !tail.is_char_boundary(start) {
            start += 1;
        }
        tail[start..].to_string()
    } else {
        tail
    }
}

/// Read `reader` to end, returning its complete contents while they fit
/// within `limit` bytes. An oversized stream is still drained, but its bytes
/// are not kept; the result is an error naming the limit instead of a
/// truncated document. A read failure returns an error instead of a partial
/// document.
pub fn read_stream_data(mut reader: impl std::io::Read, limit: usize) -> Result<Vec<u8>, String> {
    let mut data = Vec::new();
    let mut exceeded = false;
    let mut failure = None;
    let mut chunk = [0u8; 8 * 1024];
    loop {
        match reader.read(&mut chunk) {
            Ok(0) => break,
            Ok(read) => {
                if !exceeded {
                    data.extend_from_slice(&chunk[..read]);
                    if data.len() > limit {
                        exceeded = true;
                        data = Vec::new();
                    }
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(error) => {
                failure = Some(error);
                break;
            }
        }
    }
    if let Some(error) = failure {
        return Err(format!("读取输出失败: {error}"));
    }
    if exceeded {
        Err(format!("输出超过 {limit} 字节的数据上限"))
    } else {
        Ok(data)
    }
}

/// Maximum bytes kept for one Agent stdout event line, excluding the line
/// terminator. A longer line ends that reader with a visible notice instead
/// of buffering the whole line without bound.
pub const EVENT_LINE_LIMIT: usize = 8 * 1024 * 1024;

/// Outcome of reading one bounded stdout event line.
#[derive(Debug)]
pub enum EventLine {
    /// One complete line, without its `\n` or `\r\n` terminator.
    Line(Vec<u8>),
    /// The stream ended cleanly before the next line began.
    Eof,
    /// The next line is longer than the limit. The reader must stop; the
    /// stream is not resynchronized to any following line.
    Oversized,
    /// The stream returned an error.
    Failed(std::io::Error),
}

/// Read one line with a hard bound on buffered content. Normal input matches
/// `BufRead::lines`: the terminator is stripped, a blank line yields an empty
/// line, and an unterminated final line is returned at EOF. At most `limit`
/// content bytes plus the terminator are kept, so an endless line cannot grow
/// memory; it yields [`EventLine::Oversized`] instead. A `\r` that may be the
/// first half of a `\r\n` terminator is retained until the next fill decides.
pub fn read_event_line(reader: &mut impl std::io::BufRead, limit: usize) -> EventLine {
    let mut line = Vec::new();
    loop {
        let available = match reader.fill_buf() {
            Ok(available) => available,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) => return EventLine::Failed(error),
        };
        if available.is_empty() {
            // Without a `\n`, a trailing `\r` is content, not a terminator.
            return if line.len() > limit {
                EventLine::Oversized
            } else if line.is_empty() {
                EventLine::Eof
            } else {
                EventLine::Line(strip_line_ending(line))
            };
        }
        if let Some(index) = available.iter().position(|byte| *byte == b'\n') {
            // The `\r` of a `\r\n` terminator is not content, even when a
            // fill boundary left it at the end of `line`.
            let has_cr = if index > 0 {
                available[index - 1] == b'\r'
            } else {
                line.last() == Some(&b'\r')
            };
            let content_len = line.len() + index - usize::from(has_cr);
            if content_len > limit {
                return EventLine::Oversized;
            }
            line.reserve_exact(index + 1);
            line.extend_from_slice(&available[..=index]);
            reader.consume(index + 1);
            return EventLine::Line(strip_line_ending(line));
        }
        // No terminator in this fill. The content may fill the bound exactly,
        // and one extra buffered byte is allowed only because it may be the
        // `\r` of a `\r\n` terminator whose `\n` is still in the stream.
        let room = limit.saturating_add(1) - line.len();
        if room == 0 {
            return EventLine::Oversized;
        }
        let take = available.len().min(room);
        line.reserve_exact(take);
        line.extend_from_slice(&available[..take]);
        let continued = take < available.len();
        reader.consume(take);
        if continued || (line.len() > limit && line.last() != Some(&b'\r')) {
            return EventLine::Oversized;
        }
    }
}

fn strip_line_ending(mut line: Vec<u8>) -> Vec<u8> {
    if line.last() == Some(&b'\n') {
        line.pop();
        if line.last() == Some(&b'\r') {
            line.pop();
        }
    }
    line
}

/// The one notice emitted when a stdout event reader stops on an oversized or
/// unreadable line. It names the runtime and the line limit so the cause is
/// visible in the session transcript.
pub fn event_line_notice(runtime: &str, limit: usize, detail: &str) -> String {
    format!("{runtime} 事件读取已停止（单行上限 {limit} 字节）：{detail}")
}

#[derive(Debug, Clone)]
pub struct AcpRequest {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub prompt: String,
    pub timeout_secs: u64,
    pub model: Option<String>,
    /// Native reasoning transport value (unused by ACP; ACP uses `config`).
    pub reasoning: Option<String>,
    /// ACP configuration selections keyed by protocol option id.
    pub config: Vec<SessionConfigSelection>,
    pub permission: PermissionPolicy,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct AcpModel {
    pub id: String,
    pub name: String,
    pub current: bool,
}

/// A model plus the reasoning choices advertised for the session it was read
/// from. `default_reasoning` is only populated for the current model.
#[derive(Debug, Clone, serde::Serialize)]
pub struct AcpModelInfo {
    pub id: String,
    pub name: String,
    pub current: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_reasoning: Option<String>,
    pub reasoning_values: Vec<AcpConfigValue>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct AcpConfigValue {
    pub value: String,
    pub name: String,
}

/// One non-model ACP session configuration option, as advertised by
/// `NewSessionResponse`. Unknown categories keep their protocol name.
#[derive(Debug, Clone, serde::Serialize)]
pub struct AcpConfigOption {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current: Option<String>,
    pub values: Vec<AcpConfigValue>,
}

#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct AcpCatalog {
    pub models: Vec<AcpModelInfo>,
    pub config_options: Vec<AcpConfigOption>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct AcpChange {
    pub path: String,
    pub old_text: Option<String>,
    pub new_text: String,
    /// True when the agent already wrote the file (Pi tools do this).
    pub applied: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
}

#[derive(Debug, Clone)]
pub struct AcpOutcome {
    pub text: String,
    pub stop_reason: Option<String>,
    pub notices: Vec<String>,
    pub changes: Vec<AcpChange>,
    /// False when the adapter process tree could not be confirmed gone.
    pub cleanup_confirmed: bool,
}

pub type EventCallback = Arc<dyn Fn(&str, &str) + Send + Sync>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PermissionRespondError<E> {
    NotPending,
    Persist(E),
    ReceiverClosed,
}

#[derive(Clone)]
pub struct PermissionBroker {
    pending: Arc<Mutex<HashMap<u64, oneshot::Sender<String>>>>,
    next: Arc<AtomicU64>,
    timeout: Duration,
}

impl Default for PermissionBroker {
    fn default() -> Self {
        Self::with_timeout(Duration::from_secs(120))
    }
}

impl PermissionBroker {
    pub fn with_timeout(timeout: Duration) -> Self {
        Self {
            pending: Arc::new(Mutex::new(HashMap::new())),
            next: Arc::new(AtomicU64::new(0)),
            timeout,
        }
    }

    pub fn respond(&self, id: &str, option_id: &str) -> bool {
        matches!(
            self.respond_with(id, option_id, || Ok::<(), ()>(())),
            Ok(())
        )
    }

    /// Remove the pending request, run `persist`, and only deliver the
    /// decision to the waiting Agent after persistence succeeds. If
    /// persistence fails, the sender is dropped so the Agent receives a
    /// cancelled outcome instead of a permission grant.
    pub fn respond_with<E>(
        &self,
        id: &str,
        option_id: &str,
        persist: impl FnOnce() -> Result<(), E>,
    ) -> Result<(), PermissionRespondError<E>> {
        let Some(id) = id.parse::<u64>().ok() else {
            return Err(PermissionRespondError::NotPending);
        };
        let sender = self
            .pending
            .lock()
            .ok()
            .and_then(|mut pending| pending.remove(&id))
            .ok_or(PermissionRespondError::NotPending)?;
        match persist() {
            Ok(()) => sender
                .send(option_id.to_string())
                .map_err(|_| PermissionRespondError::ReceiverClosed),
            Err(error) => Err(PermissionRespondError::Persist(error)),
        }
    }

    async fn ask(
        &self,
        title: String,
        options: Vec<serde_json::Value>,
        on_event: &EventCallback,
        cancel: &AtomicBool,
    ) -> Option<String> {
        let id = self.next.fetch_add(1, Ordering::Relaxed) + 1;
        let (sender, receiver) = oneshot::channel();
        if let Ok(mut pending) = self.pending.lock() {
            pending.insert(id, sender);
        } else {
            return None;
        }
        let payload =
            serde_json::json!({ "id": id.to_string(), "title": title, "options": options });
        on_event("permission", &payload.to_string());
        let decision = tokio::select! {
            result = tokio::time::timeout(self.timeout, receiver) => {
                result.ok().and_then(|result| result.ok())
            }
            _ = wait_for_cancel(cancel) => None,
        };
        if let Ok(mut pending) = self.pending.lock() {
            pending.remove(&id);
        }
        decision
    }
}

/// Run one ACP prompt.
///
/// `retained` receives the process boundary when cleanup could not be
/// confirmed. The caller must keep it registered so a later close can
/// re-check the tree; dropping it here would leave the session registered
/// with no handle that could ever confirm cleanup.
pub async fn run_prompt(
    request: AcpRequest,
    on_event: EventCallback,
    cancel: Arc<AtomicBool>,
    permissions: PermissionBroker,
    retained: &mut Option<Containment>,
) -> Result<AcpOutcome, SessionFailure> {
    if request.prompt.trim().is_empty() {
        return Err(SessionFailure::confirmed("提示词不能为空"));
    }
    let mut process =
        AcpProcess::spawn(&request.program, &request.args, &request.cwd, retained).await?;
    let stdin = match process.take_stdin() {
        Ok(stdin) => stdin,
        Err(error) => {
            return Err(terminate_after_failure(&mut process, error, retained).await);
        }
    };
    let stdout = match process.take_stdout() {
        Ok(stdout) => stdout,
        Err(error) => {
            drop(stdin);
            return Err(terminate_after_failure(&mut process, error, retained).await);
        }
    };
    let transport = ByteStreams::new(stdin, BoundedLineReader::new(stdout, EVENT_LINE_LIMIT));
    let text = Arc::new(Mutex::new(String::new()));
    let notices = Arc::new(Mutex::new(Vec::new()));
    let changes = Arc::new(Mutex::new(Vec::<AcpChange>::new()));
    let stop_reason = Arc::new(Mutex::new(None));

    let cleanup_events = on_event.clone();
    let notify_event = on_event.clone();
    let request_event = on_event;
    let permission_events = notify_event.clone();
    let permission_cancel = cancel.clone();
    let text_callback = text.clone();
    let changes_notify = changes.clone();
    let notices_notify = notices.clone();
    let notices_request = notices.clone();
    let text_connect = text.clone();
    let stop_connect = stop_reason.clone();
    let prompt = request.prompt.clone();
    let cwd = request.cwd.clone();
    let cancel_session = cancel.clone();
    let model = request.model.clone();
    let config = request.config.clone();
    let config_notices = notices.clone();
    let permission_policy = request.permission;

    let run = Client
        .v1()
        .name("heron")
        .on_receive_notification(
            async move |notification: SessionNotification, _cx| {
                if let Some(chunk) = chunk_text(&notification.update) {
                    notify_event("text", &chunk);
                    if let Ok(mut buffer) = text_callback.lock() {
                        buffer.push_str(&chunk);
                    }
                } else if matches!(
                    &notification.update,
                    SessionUpdate::ToolCall(_) | SessionUpdate::ToolCallUpdate(_)
                ) {
                    notify_event("notice", "agent 请求执行工具调用");
                    if let Ok(mut buffer) = notices_notify.lock() {
                        buffer.push("agent 请求执行工具调用".to_string());
                    }
                    for change in tool_changes(&notification.update) {
                        if let Ok(payload) = serde_json::to_string(&change) {
                            notify_event("diff", &payload);
                        }
                        if let Ok(mut buffer) = changes_notify.lock() {
                            // A later update from the same tool call replaces
                            // its earlier diff. Two different tool calls that
                            // touch one path are separate changes.
                            buffer.retain(|existing| {
                                !(existing.path == change.path
                                    && existing.tool_call_id == change.tool_call_id)
                            });
                            buffer.push(change);
                        }
                    }
                }
                Ok(())
            },
            agent_client_protocol::on_receive_notification!(),
        )
        .on_receive_request(
            async move |request: RequestPermissionRequest, responder, _cx| {
                let title = request
                    .tool_call
                    .fields
                    .title
                    .clone()
                    .unwrap_or_else(|| "未提供操作名称".to_string());
                let options: Vec<serde_json::Value> = request
                    .options
                    .iter()
                    .map(|option| {
                        serde_json::json!({
                            "id": option.option_id.0.to_string(),
                            "name": option.name,
                            "kind": serde_json::to_value(option.kind).unwrap_or_default(),
                        })
                    })
                    .collect();
                let decision = match permission_policy {
                    PermissionPolicy::Ask => {
                        permissions
                            .ask(
                                title.clone(),
                                options,
                                &permission_events,
                                &permission_cancel,
                            )
                            .await
                    }
                    PermissionPolicy::Auto => match permission_option(&request.options, true) {
                        Some(option_id) => Some(option_id),
                        None => {
                            permissions
                                .ask(
                                    title.clone(),
                                    options,
                                    &permission_events,
                                    &permission_cancel,
                                )
                                .await
                        }
                    },
                    PermissionPolicy::ReadOnly => permission_option(&request.options, false),
                };
                let auto_decided = permission_policy != PermissionPolicy::Ask
                    && (decision.is_some() || permission_policy == PermissionPolicy::ReadOnly);
                let selected_reject = decision
                    .as_deref()
                    .and_then(|option_id| {
                        request
                            .options
                            .iter()
                            .find(|option| option.option_id.0.as_ref() == option_id)
                    })
                    .is_some_and(|option| {
                        matches!(
                            option.kind,
                            PermissionOptionKind::RejectOnce | PermissionOptionKind::RejectAlways
                        )
                    });
                let outcome = decision
                    .map(|option_id| {
                        RequestPermissionOutcome::Selected(SelectedPermissionOutcome::new(
                            option_id,
                        ))
                    })
                    .unwrap_or(RequestPermissionOutcome::Cancelled);
                let notice = if outcome == RequestPermissionOutcome::Cancelled || selected_reject {
                    format!("已拒绝权限请求：{title}")
                } else {
                    format!("已授权权限请求：{title}")
                };
                request_event("notice", &notice);
                if let Ok(mut buffer) = notices_request.lock() {
                    buffer.push(notice);
                }
                if auto_decided {
                    let policy_notice = match permission_policy {
                        PermissionPolicy::Auto => format!("权限设置：自动允许 {title}"),
                        PermissionPolicy::ReadOnly => format!("权限设置：只读拒绝 {title}"),
                        PermissionPolicy::Ask => String::new(),
                    };
                    if !policy_notice.is_empty() {
                        request_event("notice", &policy_notice);
                        if let Ok(mut buffer) = notices_request.lock() {
                            buffer.push(policy_notice);
                        }
                    }
                }
                responder.respond(RequestPermissionResponse::new(outcome))
            },
            agent_client_protocol::on_receive_request!(),
        )
        .connect_with(transport, |connection: ConnectionTo<Agent>| async move {
            connection
                .send_request(InitializeRequest::new(ProtocolVersion::V1))
                .block_task()
                .await?;
            let session = connection
                .send_request(NewSessionRequest::new(&cwd))
                .block_task()
                .await?;
            let mut options = session.config_options.clone().unwrap_or_default();
            if let Some(model) = &model {
                options = apply_model(&connection, &session.session_id, &options, model).await?;
            }
            for selection in &config {
                let (name, updated) =
                    apply_config(&connection, &session.session_id, &options, selection).await?;
                options = updated;
                let notice = format!("已应用配置：{name} = {}", selection.value);
                if let Ok(mut buffer) = config_notices.lock() {
                    buffer.push(notice);
                }
            }
            if cancel_session.load(Ordering::Relaxed) {
                if let Ok(mut slot) = stop_connect.lock() {
                    *slot = Some("Cancelled".to_string());
                }
                return Ok(());
            }
            let response = connection
                .send_request(PromptRequest::new(
                    session.session_id.clone(),
                    vec![ContentBlock::Text(TextContent::new(&prompt))],
                ))
                .block_task();
            tokio::pin!(response);
            let response = tokio::select! {
                result = &mut response => result?,
                _ = wait_for_cancel(&cancel_session) => {
                    connection.send_notification(CancelNotification::new(session.session_id))?;
                    response.await?
                }
            };
            if let Ok(mut slot) = stop_connect.lock() {
                *slot = Some(format!("{:?}", response.stop_reason));
            }
            Ok(())
        });

    let run_result = tokio::select! {
        result = tokio::time::timeout(Duration::from_secs(request.timeout_secs), run) => {
            match result {
                Err(_) => Err(format!("ACP 会话超过 {} 秒", request.timeout_secs)),
                Ok(result) => result.map_err(|error| format!("ACP 会话失败: {error}")),
            }
        }
        _ = async {
            wait_for_cancel(&cancel).await;
            tokio::time::sleep(Duration::from_secs(5)).await;
        } => Err("ACP 适配器未及时响应取消请求，会话已断开".to_string()),
    };
    let cleanup_error = process.terminate().await.err();
    let cleanup_confirmed = cleanup_error.is_none();
    if !cleanup_confirmed {
        // Keep the boundary re-checkable instead of dropping it with the
        // process handle; the caller stores it until the tree empties.
        *retained = process.take_containment();
    }
    let stderr = process.stderr();
    if let Err(message) = run_result {
        let failure = acp_failure(message, &stderr, cleanup_error);
        return Err(if cleanup_confirmed {
            SessionFailure::confirmed(failure)
        } else {
            SessionFailure::unconfirmed(failure)
        });
    }

    let text = text_connect
        .lock()
        .map(|value| value.clone())
        .unwrap_or_default();
    let mut notices = notices
        .lock()
        .map(|value| value.clone())
        .unwrap_or_default();
    if let Some(error) = cleanup_error {
        let notice = format!("ACP 适配器进程树清理未确认: {error}");
        cleanup_events("notice", &notice);
        notices.push(notice);
    }
    let stop_reason = stop_reason.lock().ok().and_then(|value| value.clone());
    let changes = changes
        .lock()
        .map(|value| value.clone())
        .unwrap_or_default();
    Ok(AcpOutcome {
        text,
        stop_reason,
        notices,
        changes,
        cleanup_confirmed,
    })
}

fn tool_changes(update: &SessionUpdate) -> Vec<AcpChange> {
    use agent_client_protocol::v1::schema::ToolCallContent;
    let (tool_call_id, content) = match update {
        SessionUpdate::ToolCall(call) => (Some(call.tool_call_id.to_string()), &call.content),
        SessionUpdate::ToolCallUpdate(update) => {
            let tool_call_id = Some(update.tool_call_id.to_string());
            match &update.fields.content {
                Some(content) => (tool_call_id, content),
                None => return Vec::new(),
            }
        }
        _ => return Vec::new(),
    };
    content
        .iter()
        .filter_map(|item| match item {
            ToolCallContent::Diff(diff) => Some(AcpChange {
                path: diff.path.display().to_string(),
                old_text: diff.old_text.clone(),
                new_text: diff.new_text.clone(),
                applied: false,
                tool_call_id: tool_call_id.clone(),
            }),
            _ => None,
        })
        .collect()
}

async fn wait_for_cancel(cancel: &AtomicBool) {
    while !cancel.load(Ordering::Relaxed) {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

fn acp_failure(message: String, stderr: &str, cleanup: Option<String>) -> String {
    let stderr = stderr.trim();
    let message = if stderr.is_empty() {
        message
    } else {
        let count = stderr.chars().count();
        let tail: String = if count > 4000 {
            stderr.chars().skip(count - 4000).collect()
        } else {
            stderr.to_string()
        };
        format!("{message}: {tail}")
    };
    match cleanup {
        Some(error) => format!("{message}; ACP 适配器进程树清理未确认: {error}"),
        None => message,
    }
}

fn chunk_text(update: &SessionUpdate) -> Option<String> {
    match update {
        SessionUpdate::AgentMessageChunk(chunk) => content_text(chunk),
        SessionUpdate::AgentThoughtChunk(_) => None,
        _ => None,
    }
}

fn content_text(chunk: &ContentChunk) -> Option<String> {
    match &chunk.content {
        ContentBlock::Text(text) => Some(text.text.clone()),
        _ => None,
    }
}

fn permission_option(options: &[PermissionOption], allow: bool) -> Option<String> {
    let preferred = if allow {
        PermissionOptionKind::AllowOnce
    } else {
        PermissionOptionKind::RejectOnce
    };
    let fallback = if allow {
        PermissionOptionKind::AllowAlways
    } else {
        PermissionOptionKind::RejectAlways
    };
    options
        .iter()
        .find(|option| option.kind == preferred)
        .or_else(|| options.iter().find(|option| option.kind == fallback))
        .map(|option| option.option_id.0.to_string())
}

#[cfg(test)]
fn model_option(options: Option<&Vec<SessionConfigOption>>) -> Option<&SessionConfigOption> {
    model_option_in(options?)
}

fn model_option_in(options: &[SessionConfigOption]) -> Option<&SessionConfigOption> {
    options.iter().find(|option| {
        matches!(option.category, Some(SessionConfigOptionCategory::Model))
            || option.id.0.as_ref() == "model"
    })
}

fn config_option_in<'a>(
    options: &'a [SessionConfigOption],
    id: &str,
) -> Option<&'a SessionConfigOption> {
    options.iter().find(|option| option.id.0.as_ref() == id)
}

fn category_name(category: Option<&SessionConfigOptionCategory>) -> Option<String> {
    match category {
        Some(SessionConfigOptionCategory::Mode) => Some("mode".to_string()),
        Some(SessionConfigOptionCategory::Model) => Some("model".to_string()),
        Some(SessionConfigOptionCategory::ModelConfig) => Some("model_config".to_string()),
        Some(SessionConfigOptionCategory::ThoughtLevel) => Some("thought_level".to_string()),
        Some(SessionConfigOptionCategory::Other(value)) => Some(value.clone()),
        None => None,
        _ => None,
    }
}

fn kind_name(kind: &SessionConfigKind) -> &'static str {
    match kind {
        SessionConfigKind::Select(_) => "select",
        SessionConfigKind::Boolean(_) => "boolean",
        _ => "unknown",
    }
}

fn config_current(option: &SessionConfigOption) -> Option<String> {
    match &option.kind {
        SessionConfigKind::Select(select) => Some(select.current_value.0.to_string()),
        SessionConfigKind::Boolean(boolean) => Some(boolean.current_value.to_string()),
        _ => None,
    }
}

fn config_option_view(option: &SessionConfigOption) -> AcpConfigOption {
    AcpConfigOption {
        id: option.id.0.to_string(),
        name: option.name.clone(),
        description: option.description.clone(),
        category: category_name(option.category.as_ref()),
        kind: kind_name(&option.kind).to_string(),
        current: config_current(option),
        values: model_values(option)
            .into_iter()
            .map(|(value, name)| AcpConfigValue { value, name })
            .collect(),
    }
}

fn catalog_from_options(options: Option<&Vec<SessionConfigOption>>) -> AcpCatalog {
    let Some(options) = options else {
        return AcpCatalog::default();
    };
    let reasoning = reasoning_option_in(options);
    let reasoning_values: Vec<AcpConfigValue> = reasoning
        .map(|option| {
            model_values(option)
                .into_iter()
                .map(|(value, name)| AcpConfigValue { value, name })
                .collect()
        })
        .unwrap_or_default();
    let reasoning_current = reasoning.and_then(config_current);
    let models = model_option_in(options)
        .map(|option| {
            let current = model_current(option);
            model_values(option)
                .into_iter()
                .map(|(id, name)| {
                    let selected = current.as_deref() == Some(id.as_str());
                    AcpModelInfo {
                        id,
                        name,
                        current: selected,
                        default_reasoning: selected.then(|| reasoning_current.clone()).flatten(),
                        reasoning_values: reasoning_values.clone(),
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    let config_options = options
        .iter()
        .filter(|option| model_option_in(std::slice::from_ref(option)).is_none())
        .map(config_option_view)
        .collect();
    AcpCatalog {
        models,
        config_options,
    }
}

/// The generic reasoning option an ACP agent advertises. ACP agents usually
/// call it `thought_level`; older/custom agents use a plain id, so fall back to
/// the well-known ids instead of inventing a capability.
fn reasoning_option_in(options: &[SessionConfigOption]) -> Option<&SessionConfigOption> {
    options
        .iter()
        .find(|option| {
            matches!(
                option.category,
                Some(SessionConfigOptionCategory::ThoughtLevel)
            )
        })
        .or_else(|| {
            options.iter().find(|option| {
                matches!(
                    option.id.0.as_ref(),
                    "thought_level" | "reasoning" | "reasoning_effort"
                )
            })
        })
}

fn model_values(option: &SessionConfigOption) -> Vec<(String, String)> {
    let SessionConfigKind::Select(select) = &option.kind else {
        return Vec::new();
    };
    match &select.options {
        SessionConfigSelectOptions::Ungrouped(options) => options
            .iter()
            .map(|option| (option.value.0.to_string(), option.name.clone()))
            .collect(),
        SessionConfigSelectOptions::Grouped(groups) => groups
            .iter()
            .flat_map(|group| group.options.iter())
            .map(|option| (option.value.0.to_string(), option.name.clone()))
            .collect(),
        _ => Vec::new(),
    }
}

fn model_current(option: &SessionConfigOption) -> Option<String> {
    match &option.kind {
        SessionConfigKind::Select(select) => Some(select.current_value.0.to_string()),
        _ => None,
    }
}

async fn apply_model(
    connection: &ConnectionTo<Agent>,
    session_id: &SessionId,
    options: &[SessionConfigOption],
    model: &str,
) -> Result<Vec<SessionConfigOption>, agent_client_protocol::Error> {
    let Some(option) = model_option_in(options) else {
        return Err(agent_client_protocol::Error::new(
            agent_client_protocol::ErrorCode::INVALID_PARAMS,
            "该 Agent 不支持模型选择",
        ));
    };
    if !model_values(option).iter().any(|(value, _)| value == model) {
        return Err(agent_client_protocol::Error::new(
            agent_client_protocol::ErrorCode::INVALID_PARAMS,
            format!("模型不在该 Agent 可选列表中：{model}"),
        ));
    }
    let response = connection
        .send_request(SetSessionConfigOptionRequest::new(
            session_id.clone(),
            option.id.clone(),
            model,
        ))
        .block_task()
        .await?;
    Ok(response.config_options)
}

/// Apply one non-model ACP configuration selection by protocol option id.
/// The agent returns the full updated option set, which reflects model-dependent
/// values (for example a thought level that disappears for some models).
async fn apply_config(
    connection: &ConnectionTo<Agent>,
    session_id: &SessionId,
    options: &[SessionConfigOption],
    selection: &SessionConfigSelection,
) -> Result<(String, Vec<SessionConfigOption>), agent_client_protocol::Error> {
    let Some(option) = config_option_in(options, &selection.option_id) else {
        return Err(agent_client_protocol::Error::new(
            agent_client_protocol::ErrorCode::INVALID_PARAMS,
            format!("该 Agent 不支持配置项：{}", selection.option_id),
        ));
    };
    let value = match &option.kind {
        SessionConfigKind::Select(_) => {
            if !model_values(option)
                .iter()
                .any(|(value, _)| value == &selection.value)
            {
                return Err(agent_client_protocol::Error::new(
                    agent_client_protocol::ErrorCode::INVALID_PARAMS,
                    format!("配置项 {} 不支持取值：{}", option.name, selection.value),
                ));
            }
            SessionConfigOptionValue::value_id(selection.value.clone())
        }
        SessionConfigKind::Boolean(_) => {
            let parsed = selection.value.parse::<bool>().map_err(|_| {
                agent_client_protocol::Error::new(
                    agent_client_protocol::ErrorCode::INVALID_PARAMS,
                    format!("配置项 {} 需要布尔值：{}", option.name, selection.value),
                )
            })?;
            SessionConfigOptionValue::boolean(parsed)
        }
        _ => {
            return Err(agent_client_protocol::Error::new(
                agent_client_protocol::ErrorCode::INVALID_PARAMS,
                format!("配置项 {} 的类型不受支持", option.name),
            ))
        }
    };
    let response = connection
        .send_request(SetSessionConfigOptionRequest::new(
            session_id.clone(),
            option.id.clone(),
            value,
        ))
        .block_task()
        .await?;
    Ok((option.name.clone(), response.config_options))
}

pub async fn list_models(request: AcpRequest) -> Result<Vec<AcpModel>, String> {
    list_catalog(request, Arc::new(AtomicBool::new(false)))
        .await
        .map(|catalog| {
            catalog
                .models
                .into_iter()
                .map(|model| AcpModel {
                    id: model.id,
                    name: model.name,
                    current: model.current,
                })
                .collect()
        })
        .map_err(|failure| failure.message)
}

/// Open one ACP session and read both the model list and every non-model
/// configuration option. No prompt is sent. When a model is supplied it is
/// applied first, so model-dependent options (for example thought levels) are
/// read for that model. Cancellation terminates the adapter; the error reports
/// whether its process tree was confirmed gone.
pub async fn list_catalog(
    request: AcpRequest,
    cancel: Arc<AtomicBool>,
) -> Result<AcpCatalog, SessionFailure> {
    list_catalog_with_retention(request, cancel, &mut None).await
}

/// Read the model catalog and, when cleanup is unconfirmed, hand the
/// containment boundary to the caller through `retained`. A caller with a
/// close path can then re-check the tree later instead of retaining a probe
/// with no way to ever confirm it.
pub async fn list_catalog_with_retention(
    request: AcpRequest,
    cancel: Arc<AtomicBool>,
    retained: &mut Option<Containment>,
) -> Result<AcpCatalog, SessionFailure> {
    if cancel.load(Ordering::Relaxed) {
        return Err(SessionFailure::confirmed("模型列表读取已取消"));
    }
    let mut process =
        AcpProcess::spawn(&request.program, &request.args, &request.cwd, retained).await?;
    let stdin = match process.take_stdin() {
        Ok(stdin) => stdin,
        Err(error) => {
            return Err(terminate_after_failure(&mut process, error, retained).await);
        }
    };
    let stdout = match process.take_stdout() {
        Ok(stdout) => stdout,
        Err(error) => {
            drop(stdin);
            return Err(terminate_after_failure(&mut process, error, retained).await);
        }
    };
    let transport = ByteStreams::new(stdin, BoundedLineReader::new(stdout, EVENT_LINE_LIMIT));
    let cwd = request.cwd.clone();
    let catalog = Arc::new(Mutex::new(AcpCatalog::default()));
    let sink = catalog.clone();
    let model = request.model.clone();
    let run = Client.v1().name("heron").connect_with(
        transport,
        |connection: ConnectionTo<Agent>| async move {
            connection
                .send_request(InitializeRequest::new(ProtocolVersion::V1))
                .block_task()
                .await?;
            let session = connection
                .send_request(NewSessionRequest::new(&cwd))
                .block_task()
                .await?;
            let mut options = session.config_options.clone().unwrap_or_default();
            if let Some(model) = model {
                options = apply_model(&connection, &session.session_id, &options, &model).await?;
            }
            if let Ok(mut sink) = sink.lock() {
                *sink = catalog_from_options(Some(&options));
            }
            Ok(())
        },
    );
    let run_result = tokio::select! {
        result = tokio::time::timeout(Duration::from_secs(request.timeout_secs.max(1)), run) => {
            match result {
                Err(_) => Err(format!("读取模型列表超过 {} 秒", request.timeout_secs)),
                Ok(result) => result.map_err(|error| format!("ACP 模型列表失败: {error}")),
            }
        }
        _ = wait_for_cancel(&cancel) => Err("模型列表读取已取消".to_string()),
    };
    let cleanup_error = process.terminate().await.err();
    let cleanup_confirmed = cleanup_error.is_none();
    if !cleanup_confirmed {
        *retained = process.take_containment();
    }
    let stderr = process.stderr();
    let run_result = match run_result {
        Ok(()) => match cleanup_error {
            Some(error) => Err(acp_failure(
                "ACP 模型列表会话已结束".to_string(),
                &stderr,
                Some(error),
            )),
            None => Ok(()),
        },
        Err(error) => Err(acp_failure(error, &stderr, cleanup_error)),
    };
    if let Err(message) = run_result {
        return Err(if cleanup_confirmed {
            SessionFailure::confirmed(message)
        } else {
            SessionFailure::unconfirmed(message)
        });
    }
    Ok(catalog
        .lock()
        .map(|value| value.clone())
        .unwrap_or_default())
}

/// Terminate an adapter whose pipes could not be taken. The caller keeps the
/// containment when cleanup is unconfirmed so a close path can retry it.
async fn terminate_after_failure(
    process: &mut AcpProcess,
    message: String,
    retained: &mut Option<Containment>,
) -> SessionFailure {
    match process.terminate().await {
        Ok(()) => SessionFailure::confirmed(message),
        Err(error) => {
            *retained = process.take_containment();
            SessionFailure::unconfirmed(format!("{message}; ACP 适配器进程树清理未确认: {error}"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use agent_client_protocol::v1::schema::{
        Diff, NewSessionResponse, SessionConfigSelectOption, ToolCall, ToolCallContent,
        ToolCallUpdate, ToolCallUpdateFields,
    };
    use std::io::BufRead;
    use std::io::Read;
    use std::path::Path;

    const FAKE: &str = include_str!("../tests/fixtures/fake_acp_agent.py");

    #[test]
    fn tool_changes_keep_tool_call_ids() {
        let call =
            ToolCall::new("call-create", "create file").content(vec![ToolCallContent::Diff(
                Diff::new("src/agent_created.py", "print('new')\n"),
            )]);
        let changes = tool_changes(&SessionUpdate::ToolCall(call));
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].tool_call_id.as_deref(), Some("call-create"));

        let update = ToolCallUpdate::new(
            "call-edit",
            ToolCallUpdateFields::new().content(vec![ToolCallContent::Diff(
                Diff::new("src/numerics.py", "a = 2\n").old_text("a = 1\n".to_string()),
            )]),
        );
        let changes = tool_changes(&SessionUpdate::ToolCallUpdate(update));
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].tool_call_id.as_deref(), Some("call-edit"));
    }

    fn python() -> PathBuf {
        let output = std::process::Command::new("uv")
            .args(["python", "find"])
            .output()
            .expect("uv is required for ACP tests");
        assert!(output.status.success());
        PathBuf::from(String::from_utf8(output.stdout).unwrap().trim())
    }

    /// Write an ACP adapter that emits one line over the event limit and then
    /// stays alive, so a bounded transport must fail instead of waiting for
    /// its session timeout.
    fn oversized_adapter_script(dir: &Path) -> PathBuf {
        let script = dir.join("noisy_adapter.py");
        std::fs::write(
            &script,
            format!(
                r#"
import sys
import time

sys.stdout.buffer.write(b"A" * ({limit} + 1))
sys.stdout.buffer.flush()
time.sleep(60)
"#,
                limit = EVENT_LINE_LIMIT
            ),
        )
        .unwrap();
        script
    }

    struct CountingReader {
        inner: std::io::Cursor<Vec<u8>>,
        consumed: usize,
    }

    impl Read for CountingReader {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let read = self.inner.read(buf)?;
            self.consumed += read;
            Ok(read)
        }
    }

    #[test]
    fn stream_tail_keeps_only_the_last_bytes() {
        let mut bytes = vec![b'A'; 699_999];
        bytes.push(b'Z');
        let total = bytes.len();
        let mut reader = CountingReader {
            inner: std::io::Cursor::new(bytes),
            consumed: 0,
        };
        let tail = read_stream_tail(&mut reader, 200_000);
        assert_eq!(reader.consumed, total, "the helper must drain to EOF");
        assert_eq!(tail.len(), 200_000);
        assert!(tail.ends_with('Z'));
        assert!(tail[..tail.len() - 1].bytes().all(|byte| byte == b'A'));
    }

    #[test]
    fn stream_tail_cuts_on_a_utf8_boundary() {
        let mut bytes = vec![b'A'];
        for _ in 0..70_000 {
            bytes.extend_from_slice("中".as_bytes());
        }
        let tail = read_stream_tail(std::io::Cursor::new(bytes), 200_000);
        assert!(tail.len() <= 200_000);
        assert!(!tail.contains('\u{FFFD}'));
        assert!(tail.chars().all(|character| character == '中'));
    }

    #[test]
    fn stream_tail_keeps_a_short_stream_intact() {
        let stream = "short 中文 tail";
        assert_eq!(
            read_stream_tail(std::io::Cursor::new(stream.as_bytes()), 200_000),
            stream
        );
    }

    #[test]
    fn stream_tail_retention_never_exceeds_the_limit() {
        let mut tail = Vec::new();
        let chunk = [b'x'; 8 * 1024];
        for _ in 0..50 {
            push_tail(&mut tail, &chunk, 200_000);
            assert!(
                tail.len() <= 200_000,
                "retention buffer grew past the capture limit"
            );
        }
        push_tail(&mut tail, &vec![b'y'; 250_000], 200_000);
        assert_eq!(tail.len(), 200_000);
        assert!(tail.iter().all(|byte| *byte == b'y'));
    }

    #[test]
    fn stream_tail_caps_the_decoded_length() {
        let tail = read_stream_tail(std::io::Cursor::new(vec![0xFF_u8; 1_000]), 1_000);
        assert!(tail.len() <= 1_000);
        assert!(!tail.is_empty());
        assert!(tail.chars().all(|character| character == '\u{FFFD}'));
    }

    #[test]
    fn data_capture_keeps_a_complete_stream() {
        let data = vec![b'{'; 300_000];
        assert_eq!(
            read_stream_data(std::io::Cursor::new(data.clone()), 1_000_000).unwrap(),
            data
        );
    }

    #[test]
    fn data_capture_rejects_an_oversized_stream_after_draining() {
        let mut reader = CountingReader {
            inner: std::io::Cursor::new(vec![b'{'; 2_000]),
            consumed: 0,
        };
        let error = read_stream_data(&mut reader, 1_000).unwrap_err();
        assert_eq!(
            reader.consumed, 2_000,
            "an oversized stream must still drain to EOF"
        );
        assert!(error.contains("1000"), "unexpected error: {error}");
    }

    struct FailingReader {
        reads: usize,
    }

    impl Read for FailingReader {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            self.reads += 1;
            if self.reads == 1 {
                buf[..3].copy_from_slice(b"abc");
                Ok(3)
            } else {
                Err(std::io::Error::other("fixture read failure"))
            }
        }
    }

    #[test]
    fn data_capture_reports_a_read_failure_instead_of_a_partial_document() {
        let error = read_stream_data(FailingReader { reads: 0 }, 1_000_000).unwrap_err();
        assert!(
            error.contains("读取输出失败") && error.contains("fixture read failure"),
            "unexpected error: {error}"
        );
    }

    /// A reader that hands out one queued chunk per fill, so a test can place
    /// a fill boundary exactly where a terminator may be split.
    struct ChunkedReader {
        chunks: std::collections::VecDeque<Vec<u8>>,
        current: Vec<u8>,
        position: usize,
    }

    impl ChunkedReader {
        fn new(chunks: &[&[u8]]) -> Self {
            Self {
                chunks: chunks.iter().map(|chunk| chunk.to_vec()).collect(),
                current: Vec::new(),
                position: 0,
            }
        }
    }

    impl Read for ChunkedReader {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let available = self.fill_buf()?;
            let take = available.len().min(buf.len());
            buf[..take].copy_from_slice(&available[..take]);
            self.consume(take);
            Ok(take)
        }
    }

    impl std::io::BufRead for ChunkedReader {
        fn fill_buf(&mut self) -> std::io::Result<&[u8]> {
            while self.position >= self.current.len() {
                match self.chunks.pop_front() {
                    Some(chunk) => {
                        self.current = chunk;
                        self.position = 0;
                    }
                    None => return Ok(&[]),
                }
            }
            Ok(&self.current[self.position..])
        }

        fn consume(&mut self, amount: usize) {
            self.position += amount;
        }
    }

    #[test]
    fn event_line_reads_short_lines() {
        let mut reader = std::io::Cursor::new(b"hello\nworld\n".to_vec());
        assert!(
            matches!(read_event_line(&mut reader, 16), EventLine::Line(line) if line == b"hello")
        );
        assert!(
            matches!(read_event_line(&mut reader, 16), EventLine::Line(line) if line == b"world")
        );
        assert!(matches!(read_event_line(&mut reader, 16), EventLine::Eof));
    }

    #[test]
    fn event_line_accepts_a_line_exactly_at_the_limit() {
        let mut reader = std::io::Cursor::new(b"abcd\nnext\n".to_vec());
        assert!(
            matches!(read_event_line(&mut reader, 4), EventLine::Line(line) if line == b"abcd")
        );
        assert!(
            matches!(read_event_line(&mut reader, 4), EventLine::Line(line) if line == b"next")
        );
    }

    #[test]
    fn event_line_accepts_both_terminators_at_exactly_the_limit() {
        // The terminator is not content: `abcd\n` and `abcd\r\n` must both fit
        // a 4-byte bound, including when a fill boundary splits the content
        // from the `\r` or the `\r` from the `\n`.
        for source in [&b"abcd\n"[..], &b"abcd\r\n"[..]] {
            for capacity in 1..=6 {
                let mut reader = std::io::BufReader::with_capacity(
                    capacity,
                    std::io::Cursor::new(source.to_vec()),
                );
                let EventLine::Line(line) = read_event_line(&mut reader, 4) else {
                    panic!("expected a complete line for {source:?} with capacity {capacity}");
                };
                assert_eq!(
                    line, b"abcd",
                    "unexpected content for {source:?} with capacity {capacity}"
                );
            }
        }
    }

    #[test]
    fn event_line_keeps_a_pending_cr_until_the_next_fill_decides() {
        // The `\r` may arrive in its own fill after a line already at the
        // limit; it stays pending so an `\n` in the next fill completes the
        // CRLF terminator instead of counting against the bound.
        for chunks in [
            &[&b"abcd"[..], &b"\r"[..], &b"\nnext\n"[..]][..],
            &[&b"abcd"[..], &b"\r\n"[..], &b"next\n"[..]][..],
            &[&b"abcd\r"[..], &b"\nnext\n"[..]][..],
        ] {
            let mut reader = ChunkedReader::new(chunks);
            let EventLine::Line(line) = read_event_line(&mut reader, 4) else {
                panic!("expected a complete LIMIT-byte line for {chunks:?}");
            };
            assert_eq!(line, b"abcd", "unexpected content for {chunks:?}");
            let EventLine::Line(line) = read_event_line(&mut reader, 4) else {
                panic!("expected the following line for {chunks:?}");
            };
            assert_eq!(line, b"next", "unexpected following line for {chunks:?}");
            assert!(matches!(read_event_line(&mut reader, 4), EventLine::Eof));
        }

        // When the next fill does not begin with `\n`, the pending `\r` was
        // content and the line is over the limit.
        let mut reader = ChunkedReader::new(&[&b"abcd"[..], &b"\r"[..], &b"x\n"[..]]);
        assert!(matches!(
            read_event_line(&mut reader, 4),
            EventLine::Oversized
        ));
    }

    #[test]
    fn event_line_keeps_a_lone_cr_as_content() {
        // A `\r` that never gets its `\n` is content: it is retained at EOF
        // and it makes a line at the limit oversized instead of terminating.
        let mut at_eof = std::io::Cursor::new(b"abc\r".to_vec());
        let EventLine::Line(line) = read_event_line(&mut at_eof, 4) else {
            panic!("expected an unterminated line with its trailing CR");
        };
        assert_eq!(line, b"abc\r");

        let mut over = std::io::Cursor::new(b"abcd\r".to_vec());
        assert!(matches!(
            read_event_line(&mut over, 4),
            EventLine::Oversized
        ));
    }

    #[test]
    fn event_line_reports_a_lone_cr_over_the_eight_mib_limit_without_growing() {
        // The real limit still fires when the only byte past it is a `\r`
        // with no following `\n`; the reader stops after that pending byte.
        let mut source = vec![b'A'; EVENT_LINE_LIMIT];
        source.push(b'\r');
        let mut reader = std::io::Cursor::new(source);
        assert!(matches!(
            read_event_line(&mut reader, EVENT_LINE_LIMIT),
            EventLine::Oversized
        ));
        assert_eq!(reader.position() as usize, EVENT_LINE_LIMIT + 1);
    }

    #[test]
    fn event_line_rejects_one_byte_over_the_limit_for_both_terminators() {
        for source in [&b"abcde\n"[..], &b"abcde\r\n"[..]] {
            for capacity in 1..=7 {
                let mut reader = std::io::BufReader::with_capacity(
                    capacity,
                    std::io::Cursor::new(source.to_vec()),
                );
                assert!(
                    matches!(read_event_line(&mut reader, 4), EventLine::Oversized),
                    "expected Oversized for {source:?} with capacity {capacity}"
                );
            }
        }
    }

    #[test]
    fn event_line_rejects_a_line_over_the_limit_without_a_newline() {
        let mut reader = std::io::Cursor::new(b"abcde".to_vec());
        assert!(matches!(
            read_event_line(&mut reader, 4),
            EventLine::Oversized
        ));
    }

    #[test]
    fn event_line_stops_an_endless_line_at_the_limit() {
        // An infinite stream proves the helper stops at the bound instead of
        // waiting for a line terminator that never arrives.
        let mut reader = std::io::BufReader::new(std::io::repeat(b'A'));
        assert!(matches!(
            read_event_line(&mut reader, 1_024),
            EventLine::Oversized
        ));
    }

    #[test]
    fn event_line_keeps_multibyte_characters_whole_across_chunks() {
        let mut source = Vec::new();
        source.extend_from_slice("中文".as_bytes());
        source.push(b'\n');
        // A two-byte buffer splits every 3-byte character across fills.
        let mut reader = std::io::BufReader::with_capacity(2, std::io::Cursor::new(source));
        let EventLine::Line(line) = read_event_line(&mut reader, 6) else {
            panic!("expected a complete line");
        };
        assert_eq!(String::from_utf8(line).unwrap(), "中文");
    }

    #[test]
    fn an_oversized_line_ends_the_reader_before_the_next_line() {
        // Chosen policy: an oversized line stops the reader; later lines are
        // not resynchronized or delivered.
        fn collect(reader: &mut impl std::io::BufRead, limit: usize) -> (Vec<String>, bool) {
            let mut lines = Vec::new();
            loop {
                match read_event_line(reader, limit) {
                    EventLine::Line(line) => lines.push(String::from_utf8(line).unwrap()),
                    EventLine::Eof => return (lines, false),
                    EventLine::Oversized => return (lines, true),
                    EventLine::Failed(error) => panic!("unexpected read failure: {error}"),
                }
            }
        }
        let mut reader = std::io::Cursor::new(b"12345\nok\n".to_vec());
        let (lines, stopped) = collect(&mut reader, 4);
        assert!(stopped);
        assert!(
            lines.is_empty(),
            "the valid line after an oversized line must not be delivered: {lines:?}"
        );
        // The same stream under the limit delivers both lines.
        let mut reader = std::io::Cursor::new(b"12345\nok\n".to_vec());
        let (lines, stopped) = collect(&mut reader, 5);
        assert!(!stopped);
        assert_eq!(lines, vec!["12345".to_string(), "ok".to_string()]);
    }

    fn wait_for_pid(path: &Path) -> u32 {
        // A cold, fully parallel suite can delay the launcher's Python start
        // past ten seconds; the wait is setup, not the behavior under test.
        let deadline = std::time::Instant::now() + Duration::from_secs(30);
        loop {
            if let Ok(text) = std::fs::read_to_string(path) {
                if let Ok(pid) = text.trim().parse() {
                    return pid;
                }
            }
            assert!(
                std::time::Instant::now() < deadline,
                "timed out waiting for descendant pid at {}",
                path.display()
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn assert_process_gone(pid: u32) {
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while process_alive(pid) {
            assert!(
                std::time::Instant::now() < deadline,
                "descendant process {pid} survived ACP cleanup"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[cfg(unix)]
    fn assert_process_reaped(pid: u32) {
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while process_alive(pid) {
            assert!(
                std::time::Instant::now() < deadline,
                "ACP direct child {pid} was not reaped"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[cfg(windows)]
    fn process_alive(pid: u32) -> bool {
        use windows_sys::Win32::Foundation::{CloseHandle, STILL_ACTIVE};
        use windows_sys::Win32::System::Threading::{
            GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
        };

        // SAFETY: the returned handle is checked and closed below.
        let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if handle.is_null() {
            return false;
        }
        let mut code = 0;
        // SAFETY: handle is live and code is writable.
        let ok = unsafe { GetExitCodeProcess(handle, &mut code) };
        // SAFETY: handle came from OpenProcess and is owned here.
        unsafe {
            CloseHandle(handle);
        }
        ok != 0 && code == STILL_ACTIVE as u32
    }

    #[cfg(unix)]
    fn process_alive(pid: u32) -> bool {
        // SAFETY: signal 0 only checks existence and permission.
        unsafe { libc::kill(pid as i32, 0) == 0 }
    }

    #[tokio::test]
    async fn keeps_one_change_per_tool_call_on_a_shared_path() {
        let temp = tempfile::tempdir().unwrap();
        let script = temp.path().join("fake_acp_agent.py");
        std::fs::write(&script, FAKE).unwrap();
        let outcome = run_prompt(
            AcpRequest {
                program: python(),
                args: vec![script.display().to_string()],
                cwd: temp.path().to_path_buf(),
                prompt: "two edits one path".to_string(),
                timeout_secs: 15,
                model: None,
                reasoning: None,
                config: Vec::new(),
                permission: PermissionPolicy::Ask,
            },
            Arc::new(|_, _| {}),
            Arc::new(AtomicBool::new(false)),
            PermissionBroker::default(),
            &mut None,
        )
        .await
        .unwrap();
        assert_eq!(
            outcome.changes.len(),
            2,
            "two tool calls on one path must both keep their change: {:?}",
            outcome.changes
        );
        assert!(outcome
            .changes
            .iter()
            .all(|change| change.path == "src/shared.py"));
        let ids: Vec<_> = outcome
            .changes
            .iter()
            .filter_map(|change| change.tool_call_id.as_deref())
            .collect();
        assert!(ids.contains(&"tool-edit-one"), "{ids:?}");
        assert!(ids.contains(&"tool-edit-two"), "{ids:?}");
    }

    #[tokio::test]
    async fn collapses_repeated_streaming_updates_for_one_tool_call() {
        let temp = tempfile::tempdir().unwrap();
        let script = temp.path().join("fake_acp_agent.py");
        std::fs::write(&script, FAKE).unwrap();
        let outcome = run_prompt(
            AcpRequest {
                program: python(),
                args: vec![script.display().to_string()],
                cwd: temp.path().to_path_buf(),
                prompt: "repeat edit one path".to_string(),
                timeout_secs: 15,
                model: None,
                reasoning: None,
                config: Vec::new(),
                permission: PermissionPolicy::Ask,
            },
            Arc::new(|_, _| {}),
            Arc::new(AtomicBool::new(false)),
            PermissionBroker::default(),
            &mut None,
        )
        .await
        .unwrap();
        assert_eq!(
            outcome.changes.len(),
            1,
            "a repeated streaming update for one tool call must collapse: {:?}",
            outcome.changes
        );
        assert_eq!(outcome.changes[0].path, "src/repeated.py");
        assert_eq!(
            outcome.changes[0].new_text, "# final streaming edit\nVALUE = 2\n",
            "the surviving change must be the latest update"
        );
        assert_eq!(
            outcome.changes[0].tool_call_id.as_deref(),
            Some("tool-edit-repeat")
        );
    }

    #[tokio::test]
    async fn cancels_active_session_with_protocol_notification() {
        let temp = tempfile::tempdir().unwrap();
        let script = temp.path().join("fake_acp_agent.py");
        std::fs::write(&script, FAKE).unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        let callback_cancel = cancel.clone();
        let outcome = run_prompt(
            AcpRequest {
                program: python(),
                args: vec![script.display().to_string()],
                cwd: temp.path().to_path_buf(),
                prompt: "wait for cancel".to_string(),
                timeout_secs: 15,
                model: None,
                reasoning: None,
                config: Vec::new(),
                permission: PermissionPolicy::Ask,
            },
            Arc::new(move |kind, _| {
                if kind == "text" {
                    callback_cancel.store(true, Ordering::Relaxed);
                }
            }),
            cancel,
            PermissionBroker::default(),
            &mut None,
        )
        .await
        .unwrap();
        assert_eq!(outcome.stop_reason.as_deref(), Some("Cancelled"));
        assert!(outcome.text.contains("stub reply"));
    }

    #[tokio::test]
    async fn cancel_kills_a_descendant_started_by_the_acp_adapter() {
        let temp = tempfile::tempdir().unwrap();
        let script = temp.path().join("fake_acp_agent.py");
        std::fs::write(&script, FAKE).unwrap();
        let wrapper = temp.path().join("fake_acp_wrapper.py");
        std::fs::write(
            &wrapper,
            r#"
import os
import runpy
import sys

os.environ["FAKE_ACP_DESCENDANT_PID_FILE"] = sys.argv[2]
sys.argv = [sys.argv[1]]
runpy.run_path(sys.argv[0], run_name="__main__")
"#,
        )
        .unwrap();
        let pid_file = temp.path().join("descendant.pid");
        let cancel = Arc::new(AtomicBool::new(false));
        let callback_cancel = cancel.clone();
        let outcome = run_prompt(
            AcpRequest {
                program: python(),
                args: vec![
                    wrapper.display().to_string(),
                    script.display().to_string(),
                    pid_file.display().to_string(),
                ],
                cwd: temp.path().to_path_buf(),
                prompt: "wait for cancel".to_string(),
                timeout_secs: 15,
                model: None,
                reasoning: None,
                config: Vec::new(),
                permission: PermissionPolicy::Ask,
            },
            Arc::new(move |kind, _| {
                if kind == "text" {
                    callback_cancel.store(true, Ordering::Relaxed);
                }
            }),
            cancel,
            PermissionBroker::default(),
            &mut None,
        )
        .await
        .unwrap();
        assert_eq!(outcome.stop_reason.as_deref(), Some("Cancelled"));
        assert_process_gone(wait_for_pid(&pid_file));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn reaps_the_direct_acp_child_after_terminate() {
        let temp = tempfile::tempdir().unwrap();
        let script = temp.path().join("fake_acp_agent.py");
        std::fs::write(&script, FAKE).unwrap();
        let wrapper = temp.path().join("fake_acp_wrapper.py");
        std::fs::write(
            &wrapper,
            r#"
import os
import pathlib
import runpy
import sys

os.environ["FAKE_ACP_DESCENDANT_PID_FILE"] = sys.argv[2]
pathlib.Path(sys.argv[3]).write_text(str(os.getpid()), encoding="utf-8")
sys.argv = [sys.argv[1]]
runpy.run_path(sys.argv[0], run_name="__main__")
"#,
        )
        .unwrap();
        let descendant_pid_file = temp.path().join("descendant.pid");
        let direct_pid_file = temp.path().join("direct.pid");
        let cancel = Arc::new(AtomicBool::new(false));
        let callback_cancel = cancel.clone();
        let outcome = run_prompt(
            AcpRequest {
                program: python(),
                args: vec![
                    wrapper.display().to_string(),
                    script.display().to_string(),
                    descendant_pid_file.display().to_string(),
                    direct_pid_file.display().to_string(),
                ],
                cwd: temp.path().to_path_buf(),
                prompt: "wait for cancel".to_string(),
                timeout_secs: 15,
                model: None,
                reasoning: None,
                config: Vec::new(),
                permission: PermissionPolicy::Ask,
            },
            Arc::new(move |kind, _| {
                if kind == "text" {
                    callback_cancel.store(true, Ordering::Relaxed);
                }
            }),
            cancel,
            PermissionBroker::default(),
            &mut None,
        )
        .await
        .unwrap();
        assert_eq!(outcome.stop_reason.as_deref(), Some("Cancelled"));
        assert!(
            outcome.notices.is_empty(),
            "cleanup was not confirmed: {:?}",
            outcome.notices
        );
        assert!(outcome.cleanup_confirmed);
        assert_process_gone(wait_for_pid(&descendant_pid_file));
        assert_process_reaped(wait_for_pid(&direct_pid_file));
    }

    #[tokio::test]
    async fn disconnects_when_agent_ignores_cancellation() {
        let temp = tempfile::tempdir().unwrap();
        let script = temp.path().join("fake_acp_agent.py");
        std::fs::write(&script, FAKE).unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        let callback_cancel = cancel.clone();
        let result = run_prompt(
            AcpRequest {
                program: python(),
                args: vec![script.display().to_string()],
                cwd: temp.path().to_path_buf(),
                prompt: "ignore cancel".to_string(),
                timeout_secs: 15,
                model: None,
                reasoning: None,
                config: Vec::new(),
                permission: PermissionPolicy::Ask,
            },
            Arc::new(move |kind, _| {
                if kind == "text" {
                    callback_cancel.store(true, Ordering::Relaxed);
                }
            }),
            cancel,
            PermissionBroker::default(),
            &mut None,
        )
        .await;
        assert!(result.unwrap_err().message.contains("未及时响应取消请求"));
    }

    #[tokio::test]
    async fn resolves_permission_through_broker() {
        let temp = tempfile::tempdir().unwrap();
        let script = temp.path().join("fake_acp_agent.py");
        std::fs::write(&script, FAKE).unwrap();
        let broker = PermissionBroker::default();
        let responder = broker.clone();
        let outcome = run_prompt(
            AcpRequest {
                program: python(),
                args: vec![script.display().to_string()],
                cwd: temp.path().to_path_buf(),
                prompt: "ask permission".to_string(),
                timeout_secs: 15,
                model: None,
                reasoning: None,
                config: Vec::new(),
                permission: PermissionPolicy::Ask,
            },
            Arc::new(move |kind, value| {
                if kind == "permission" {
                    let prompt: serde_json::Value = serde_json::from_str(value).unwrap();
                    let id = prompt["id"].as_str().unwrap();
                    assert_eq!(prompt["title"], "Edit numerics.py");
                    assert_eq!(prompt["options"][0]["kind"], "allow_once");
                    assert!(responder.respond(id, "allow_once"));
                }
            }),
            Arc::new(AtomicBool::new(false)),
            broker,
            &mut None,
        )
        .await
        .unwrap();
        assert_eq!(outcome.text, "permission: allow_once");
        assert!(outcome
            .notices
            .iter()
            .any(|notice| notice.contains("已授权")));
        assert_eq!(outcome.changes.len(), 1);
        assert!(outcome.changes[0].path.ends_with("numerics.py"));
        assert_eq!(outcome.changes[0].new_text, "a = 2\n");
    }

    #[tokio::test]
    async fn permission_is_not_delivered_when_persistence_fails() {
        let temp = tempfile::tempdir().unwrap();
        let script = temp.path().join("fake_acp_agent.py");
        std::fs::write(&script, FAKE).unwrap();
        let broker = PermissionBroker::default();
        let responder = broker.clone();
        let outcome = run_prompt(
            AcpRequest {
                program: python(),
                args: vec![script.display().to_string()],
                cwd: temp.path().to_path_buf(),
                prompt: "ask permission".to_string(),
                timeout_secs: 15,
                model: None,
                reasoning: None,
                config: Vec::new(),
                permission: PermissionPolicy::Ask,
            },
            Arc::new(move |kind, value| {
                if kind == "permission" {
                    let prompt: serde_json::Value = serde_json::from_str(value).unwrap();
                    let id = prompt["id"].as_str().unwrap();
                    let error = responder
                        .respond_with(id, "allow_once", || Err::<(), &'static str>("db down"))
                        .unwrap_err();
                    assert_eq!(error, PermissionRespondError::Persist("db down"));
                }
            }),
            Arc::new(AtomicBool::new(false)),
            broker,
            &mut None,
        )
        .await
        .unwrap();
        assert!(!outcome.text.contains("permission: allow_once"));
        assert!(outcome
            .notices
            .iter()
            .any(|notice| notice.contains("已拒绝权限请求")));
    }

    #[tokio::test]
    async fn denies_permission_when_user_does_not_respond() {
        let temp = tempfile::tempdir().unwrap();
        let script = temp.path().join("fake_acp_agent.py");
        std::fs::write(&script, FAKE).unwrap();
        let outcome = run_prompt(
            AcpRequest {
                program: python(),
                args: vec![script.display().to_string()],
                cwd: temp.path().to_path_buf(),
                prompt: "ask permission".to_string(),
                timeout_secs: 15,
                model: None,
                reasoning: None,
                config: Vec::new(),
                permission: PermissionPolicy::Ask,
            },
            Arc::new(|_, _| {}),
            Arc::new(AtomicBool::new(false)),
            PermissionBroker::with_timeout(Duration::from_millis(200)),
            &mut None,
        )
        .await
        .unwrap();
        assert_eq!(outcome.text, "permission: cancelled");
        assert!(outcome
            .notices
            .iter()
            .any(|notice| notice.contains("已拒绝")));
    }

    #[tokio::test]
    async fn auto_permission_policy_approves_without_a_user_decision() {
        let temp = tempfile::tempdir().unwrap();
        let script = temp.path().join("fake_acp_agent.py");
        std::fs::write(&script, FAKE).unwrap();
        let events = Arc::new(Mutex::new(Vec::<String>::new()));
        let sink = events.clone();
        let outcome = run_prompt(
            AcpRequest {
                program: python(),
                args: vec![script.display().to_string()],
                cwd: temp.path().to_path_buf(),
                prompt: "ask permission".to_string(),
                timeout_secs: 15,
                model: None,
                reasoning: None,
                config: Vec::new(),
                permission: PermissionPolicy::Auto,
            },
            Arc::new(move |kind, value| {
                sink.lock().unwrap().push(format!("{kind}:{value}"));
            }),
            Arc::new(AtomicBool::new(false)),
            PermissionBroker::default(),
            &mut None,
        )
        .await
        .unwrap();
        assert_eq!(outcome.text, "permission: allow_once");
        assert!(outcome
            .notices
            .iter()
            .any(|notice| notice.contains("已授权权限请求")));
        assert!(outcome
            .notices
            .iter()
            .any(|notice| notice.contains("权限设置：自动允许")));
        assert!(!events
            .lock()
            .unwrap()
            .iter()
            .any(|event| event.starts_with("permission:")));
    }

    #[tokio::test]
    async fn readonly_permission_policy_rejects_without_a_user_decision() {
        let temp = tempfile::tempdir().unwrap();
        let script = temp.path().join("fake_acp_agent.py");
        std::fs::write(&script, FAKE).unwrap();
        let outcome = run_prompt(
            AcpRequest {
                program: python(),
                args: vec![script.display().to_string()],
                cwd: temp.path().to_path_buf(),
                prompt: "ask permission".to_string(),
                timeout_secs: 15,
                model: None,
                reasoning: None,
                config: Vec::new(),
                permission: PermissionPolicy::ReadOnly,
            },
            Arc::new(|_, _| {}),
            Arc::new(AtomicBool::new(false)),
            PermissionBroker::default(),
            &mut None,
        )
        .await
        .unwrap();
        assert_eq!(outcome.text, "permission: reject_once");
        assert!(outcome
            .notices
            .iter()
            .any(|notice| notice.contains("已拒绝权限请求")));
        assert!(outcome
            .notices
            .iter()
            .any(|notice| notice.contains("权限设置：只读拒绝")));
    }

    #[test]
    fn reads_model_options_from_a_session() {
        let option = SessionConfigOption::select(
            "model",
            "Model",
            "a",
            vec![
                SessionConfigSelectOption::new("a", "Alpha"),
                SessionConfigSelectOption::new("b", "Beta"),
            ],
        );
        let session = NewSessionResponse::new("session").config_options(vec![option]);
        let found = model_option(session.config_options.as_ref()).unwrap();
        assert_eq!(
            model_values(found),
            vec![
                ("a".to_string(), "Alpha".to_string()),
                ("b".to_string(), "Beta".to_string())
            ]
        );
        assert_eq!(model_current(found).as_deref(), Some("a"));
    }

    #[test]
    fn maps_non_model_config_categories() {
        let model = SessionConfigOption::select(
            "model",
            "Model",
            "fast",
            vec![
                SessionConfigSelectOption::new("fast", "Fast"),
                SessionConfigSelectOption::new("slow", "Slow"),
            ],
        );
        let mut thought = SessionConfigOption::select(
            "thought_level",
            "Thought level",
            "medium",
            vec![
                SessionConfigSelectOption::new("low", "Low"),
                SessionConfigSelectOption::new("high", "High"),
            ],
        );
        thought.category = Some(SessionConfigOptionCategory::ThoughtLevel);
        let mut custom = SessionConfigOption::select(
            "custom_flag",
            "Custom flag",
            "off",
            vec![SessionConfigSelectOption::new("off", "Off")],
        );
        custom.category = Some(SessionConfigOptionCategory::Other("_custom".to_string()));
        let toggle = SessionConfigOption::boolean("fast_mode", "Fast mode", false);
        let catalog = catalog_from_options(Some(&vec![model, thought, custom, toggle]));
        assert_eq!(catalog.models.len(), 2);
        assert_eq!(catalog.models[0].id, "fast");
        assert!(catalog.models[0].current);
        assert_eq!(catalog.config_options.len(), 3);
        assert_eq!(
            catalog.config_options[0].category.as_deref(),
            Some("thought_level")
        );
        assert_eq!(
            catalog.config_options[1].category.as_deref(),
            Some("_custom")
        );
        assert_eq!(catalog.config_options[2].kind, "boolean");
        assert_eq!(catalog.config_options[2].current.as_deref(), Some("false"));
        assert!(catalog.config_options[2].values.is_empty());
    }

    #[tokio::test]
    async fn applies_model_and_generic_config_by_protocol_id() {
        let temp = tempfile::tempdir().unwrap();
        let script = temp.path().join("fake_acp_agent.py");
        std::fs::write(&script, FAKE).unwrap();
        let outcome = run_prompt(
            AcpRequest {
                program: python(),
                args: vec![script.display().to_string()],
                cwd: temp.path().to_path_buf(),
                prompt: "hello config".to_string(),
                timeout_secs: 15,
                model: Some("fast".to_string()),
                reasoning: None,
                config: vec![SessionConfigSelection {
                    option_id: "thought_level".to_string(),
                    value: "high".to_string(),
                }],
                permission: PermissionPolicy::Ask,
            },
            Arc::new(|_, _| {}),
            Arc::new(AtomicBool::new(false)),
            PermissionBroker::default(),
            &mut None,
        )
        .await
        .unwrap();
        assert_eq!(outcome.text, "stub reply: hello config");
        assert!(outcome
            .notices
            .iter()
            .any(|notice| notice == "已应用配置：Thought level = high"));
    }

    #[tokio::test]
    async fn rejects_reasoning_value_removed_by_model_switch() {
        let temp = tempfile::tempdir().unwrap();
        let script = temp.path().join("fake_acp_agent.py");
        std::fs::write(&script, FAKE).unwrap();
        let result = run_prompt(
            AcpRequest {
                program: python(),
                args: vec![script.display().to_string()],
                cwd: temp.path().to_path_buf(),
                prompt: "hello stale".to_string(),
                timeout_secs: 15,
                model: Some("slow".to_string()),
                reasoning: None,
                config: vec![SessionConfigSelection {
                    option_id: "thought_level".to_string(),
                    value: "high".to_string(),
                }],
                permission: PermissionPolicy::Ask,
            },
            Arc::new(|_, _| {}),
            Arc::new(AtomicBool::new(false)),
            PermissionBroker::default(),
            &mut None,
        )
        .await;
        let error = result.unwrap_err();
        assert!(
            error
                .message
                .contains("配置项 Thought level 不支持取值：high"),
            "{error}"
        );
    }

    #[tokio::test]
    async fn rejects_unknown_config_option_id() {
        let temp = tempfile::tempdir().unwrap();
        let script = temp.path().join("fake_acp_agent.py");
        std::fs::write(&script, FAKE).unwrap();
        let result = run_prompt(
            AcpRequest {
                program: python(),
                args: vec![script.display().to_string()],
                cwd: temp.path().to_path_buf(),
                prompt: "hello unknown".to_string(),
                timeout_secs: 15,
                model: None,
                reasoning: None,
                config: vec![SessionConfigSelection {
                    option_id: "nope".to_string(),
                    value: "x".to_string(),
                }],
                permission: PermissionPolicy::Ask,
            },
            Arc::new(|_, _| {}),
            Arc::new(AtomicBool::new(false)),
            PermissionBroker::default(),
            &mut None,
        )
        .await;
        let error = result.unwrap_err();
        assert!(
            error.message.contains("该 Agent 不支持配置项：nope"),
            "{error}"
        );
    }

    #[tokio::test]
    async fn oversized_adapter_line_ends_the_acp_session_with_the_limit() {
        let temp = tempfile::tempdir().unwrap();
        let script = oversized_adapter_script(temp.path());
        let started = std::time::Instant::now();
        let result = run_prompt(
            AcpRequest {
                program: python(),
                args: vec![script.display().to_string()],
                cwd: temp.path().to_path_buf(),
                prompt: "hello".to_string(),
                timeout_secs: 20,
                model: None,
                reasoning: None,
                config: Vec::new(),
                permission: PermissionPolicy::Ask,
            },
            Arc::new(|_, _| {}),
            Arc::new(AtomicBool::new(false)),
            PermissionBroker::default(),
            &mut None,
        )
        .await;
        let failure = result.unwrap_err();
        assert!(
            failure.message.contains(&EVENT_LINE_LIMIT.to_string()),
            "the failure must name the {EVENT_LINE_LIMIT}-byte line limit: {}",
            failure.message
        );
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "the session must end promptly instead of waiting for its timeout: {:?}",
            started.elapsed()
        );
        assert!(failure.cleanup_confirmed, "{}", failure.message);
    }

    #[tokio::test]
    async fn oversized_adapter_line_ends_the_catalog_probe_with_the_limit() {
        let temp = tempfile::tempdir().unwrap();
        let script = oversized_adapter_script(temp.path());
        let started = std::time::Instant::now();
        let result = list_catalog(
            AcpRequest {
                program: python(),
                args: vec![script.display().to_string()],
                cwd: temp.path().to_path_buf(),
                prompt: String::new(),
                timeout_secs: 20,
                model: None,
                reasoning: None,
                config: Vec::new(),
                permission: PermissionPolicy::Ask,
            },
            Arc::new(AtomicBool::new(false)),
        )
        .await;
        let failure = result.unwrap_err();
        assert!(
            failure.message.contains("ACP 模型列表失败"),
            "the catalog probe must keep its own failure prefix: {}",
            failure.message
        );
        assert!(
            failure.message.contains(&EVENT_LINE_LIMIT.to_string()),
            "the failure must name the {EVENT_LINE_LIMIT}-byte line limit: {}",
            failure.message
        );
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "the probe must end promptly instead of waiting for its timeout: {:?}",
            started.elapsed()
        );
        assert!(failure.cleanup_confirmed, "{}", failure.message);
    }

    #[tokio::test]
    async fn catalog_reads_models_and_non_model_options() {
        let temp = tempfile::tempdir().unwrap();
        let script = temp.path().join("fake_acp_agent.py");
        std::fs::write(&script, FAKE).unwrap();
        let catalog = list_catalog(
            AcpRequest {
                program: python(),
                args: vec![script.display().to_string()],
                cwd: temp.path().to_path_buf(),
                prompt: String::new(),
                timeout_secs: 15,
                model: None,
                reasoning: None,
                config: Vec::new(),
                permission: PermissionPolicy::Ask,
            },
            Arc::new(AtomicBool::new(false)),
        )
        .await
        .unwrap();
        assert_eq!(catalog.models.len(), 2);
        assert!(catalog.models.iter().any(|model| model.current));
        let thought = catalog
            .config_options
            .iter()
            .find(|option| option.id == "thought_level")
            .unwrap();
        assert_eq!(thought.category.as_deref(), Some("thought_level"));
        assert_eq!(thought.values.len(), 3);
        assert!(catalog
            .config_options
            .iter()
            .all(|option| option.id != "model"));
    }

    #[tokio::test]
    async fn catalog_cancelled_before_start_spawns_nothing() {
        let temp = tempfile::tempdir().unwrap();
        let cancel = Arc::new(AtomicBool::new(true));
        let failure = list_catalog(
            AcpRequest {
                program: temp.path().join("missing-agent"),
                args: Vec::new(),
                cwd: temp.path().to_path_buf(),
                prompt: String::new(),
                timeout_secs: 15,
                model: None,
                reasoning: None,
                config: Vec::new(),
                permission: PermissionPolicy::Ask,
            },
            cancel,
        )
        .await
        .unwrap_err();
        assert!(failure.message.contains("已取消"), "{}", failure.message);
        assert!(failure.cleanup_confirmed);
    }

    #[tokio::test]
    async fn catalog_cancellation_terminates_the_adapter() {
        let temp = tempfile::tempdir().unwrap();
        let script = temp.path().join("sleeping_acp_agent.py");
        std::fs::write(&script, "import time\ntime.sleep(60)\n").unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        let trigger = cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(300)).await;
            trigger.store(true, Ordering::Relaxed);
        });
        let failure = list_catalog(
            AcpRequest {
                program: python(),
                args: vec![script.display().to_string()],
                cwd: temp.path().to_path_buf(),
                prompt: String::new(),
                timeout_secs: 15,
                model: None,
                reasoning: None,
                config: Vec::new(),
                permission: PermissionPolicy::Ask,
            },
            cancel,
        )
        .await
        .unwrap_err();
        assert!(failure.message.contains("已取消"), "{}", failure.message);
        assert!(
            failure.cleanup_confirmed,
            "the cancelled adapter tree must be gone: {}",
            failure.message
        );
    }

    #[tokio::test]
    async fn runs_one_shot_session_against_fake_agent() {
        let temp = tempfile::tempdir().unwrap();
        let script = temp.path().join("fake_acp_agent.py");
        std::fs::write(&script, FAKE).unwrap();
        let request = AcpRequest {
            program: python(),
            args: vec![script.display().to_string()],
            cwd: temp.path().to_path_buf(),
            prompt: "hello acp".to_string(),
            timeout_secs: 30,
            model: None,
            reasoning: None,
            config: Vec::new(),
            permission: PermissionPolicy::Ask,
        };
        let events = Arc::new(Mutex::new(Vec::new()));
        let received = events.clone();
        let outcome = run_prompt(
            request,
            Arc::new(move |kind, value| {
                received
                    .lock()
                    .unwrap()
                    .push((kind.to_string(), value.to_string()));
            }),
            Arc::new(AtomicBool::new(false)),
            PermissionBroker::default(),
            &mut None,
        )
        .await
        .unwrap();
        assert_eq!(
            events
                .lock()
                .unwrap()
                .iter()
                .map(|(_, text)| text.as_str())
                .collect::<String>(),
            "stub reply: hello acp"
        );
        assert_eq!(outcome.text, "stub reply: hello acp");
        assert!(outcome.stop_reason.is_some());
        assert!(Path::new(temp.path()).exists());
    }
}
