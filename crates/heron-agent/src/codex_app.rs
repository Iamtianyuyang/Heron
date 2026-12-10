use std::collections::{HashMap, HashSet};
use std::io::{BufReader, Read, Write};
use std::process::{ChildStdin, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use heron_process::ContainedChild;

use crate::launch::agent_command;
use crate::runtime_defs::LaunchPlan;
use crate::session::{SessionFailure, SessionOutcome, SessionRequest};
use crate::EventCallback;

const APPROVAL_POLICY: &str = "never";
const REASONING_SUMMARY: &str = "detailed";

/// Grace for a stdin writer that may still be blocked on a full pipe after the
/// process tree was terminated. A writer that does not deliver detaches.
const WRITER_GRACE: Duration = Duration::from_secs(1);

#[derive(Default, Clone)]
struct AppServerState {
    text: String,
    notices: Vec<String>,
    stop_reason: Option<String>,
    failure: Option<String>,
    tool_items: HashSet<String>,
    message_item: Option<String>,
}

type Pending = Arc<Mutex<HashMap<u64, Sender<Result<serde_json::Value, String>>>>>;
/// The reason the reader stopped, kept after the reader thread is gone so a
/// request issued in the meantime fails immediately instead of waiting for the
/// session deadline.
type Closed = Arc<Mutex<Option<String>>>;

/// The write and response side of one app-server session, grouped so request
/// helpers stay readable as cleanup state grows.
struct RpcContext<'a> {
    writer: &'a Sender<Vec<u8>>,
    writer_done: &'a Receiver<Option<String>>,
    pending: &'a Pending,
    closed: &'a Closed,
}

enum WaitError {
    Cancelled,
    TimedOut,
    Failed(String),
}

pub async fn run(
    request: SessionRequest,
    on_event: EventCallback,
    cancel: Arc<AtomicBool>,
) -> Result<SessionOutcome, SessionFailure> {
    if request.prompt.trim().is_empty() {
        return Err(SessionFailure::confirmed("提示词不能为空"));
    }
    tokio::task::spawn_blocking(move || run_blocking(request, on_event, cancel))
        .await
        .map_err(|error| SessionFailure::task_join_failure("Codex app-server", error))?
}

fn run_blocking(
    request: SessionRequest,
    on_event: EventCallback,
    cancel: Arc<AtomicBool>,
) -> Result<SessionOutcome, SessionFailure> {
    let plan = (request.runtime.def().build)(&request).map_err(SessionFailure::confirmed)?;
    let mut command =
        agent_command(&plan.program, &plan.args).map_err(SessionFailure::confirmed)?;
    command
        .current_dir(&request.cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = ContainedChild::spawn(&mut command).map_err(|error| {
        SessionFailure::confirmed(format!("无法启动 Codex app-server: {error}"))
    })?;

    let stdin = child
        .take_stdin()
        .ok_or_else(|| SessionFailure::unconfirmed("无法写入 Codex app-server 标准输入"))?;
    // The handshake writes are queued, not written inline: `turn/start`
    // carries the full prompt, which can be larger than the pipe buffer, and
    // a child that is not draining stdin must not block cancel or the deadline.
    let (writer, writer_done, writer_handle) = spawn_writer(stdin);
    let stdout = child
        .take_stdout()
        .ok_or_else(|| SessionFailure::unconfirmed("无法读取 Codex app-server 标准输出"))?;
    let stderr_pipe = child
        .take_stderr()
        .ok_or_else(|| SessionFailure::unconfirmed("无法读取 Codex app-server 标准错误"))?;

    let state = Arc::new(Mutex::new(AppServerState::default()));
    let pending: Pending = Arc::new(Mutex::new(HashMap::new()));
    // The reader records why it stopped, so a request started after EOF is
    // rejected instead of waiting for its own deadline.
    let closed: Closed = Arc::new(Mutex::new(None));
    let (done_tx, done_rx) = mpsc::channel();
    let reader_state = state.clone();
    let reader_events = on_event.clone();
    let reader_pending = pending.clone();
    let reader_closed = closed.clone();
    let reader = thread::spawn(move || {
        read_loop(
            stdout,
            reader_pending,
            reader_state,
            reader_events,
            done_tx,
            reader_closed,
        );
    });
    let stderr_handle =
        thread::spawn(move || crate::read_stream_tail(stderr_pipe, crate::STREAM_TAIL_LIMIT));

    let deadline = Instant::now() + Duration::from_secs(request.timeout_secs.max(1));
    let rpc = RpcContext {
        writer: &writer,
        writer_done: &writer_done,
        pending: &pending,
        closed: &closed,
    };
    let result = (|| -> Result<SessionOutcome, WaitError> {
        let initialize = serde_json::json!({
            "clientInfo": {
                "name": "heron",
                "title": "Heron",
                "version": env!("CARGO_PKG_VERSION"),
            },
            "capabilities": {
                "experimentalApi": false,
                "requestAttestation": false,
            },
        });
        rpc_request(&rpc, 1, "initialize", initialize, &cancel, deadline)?;
        notify(&writer, "initialized", serde_json::json!({}))?;

        let thread = rpc_request(
            &rpc,
            2,
            "thread/start",
            serde_json::json!({
                "cwd": request.cwd.display().to_string(),
                "sandbox": request.permission.sandbox(),
                "approvalPolicy": APPROVAL_POLICY,
            }),
            &cancel,
            deadline,
        )?;
        let thread_id = thread
            .pointer("/thread/id")
            .and_then(|value| value.as_str())
            .ok_or_else(|| WaitError::Failed("Codex app-server 没有返回 thread id".to_string()))?
            .to_string();

        rpc_request(
            &rpc,
            3,
            "turn/start",
            serde_json::json!({
                "threadId": thread_id,
                "input": [{
                    "type": "text",
                    "text": request.prompt,
                    "text_elements": [],
                }],
                "summary": REASONING_SUMMARY,
            }),
            &cancel,
            deadline,
        )?;
        wait_done(&done_rx, &writer_done, &cancel, deadline)?;
        let snapshot = state
            .lock()
            .map_err(|_| WaitError::Failed("状态锁已损坏".to_string()))?
            .clone();
        if let Some(failure) = snapshot.failure.clone() {
            return Err(WaitError::Failed(format!(
                "Codex app-server 会话失败: {failure}"
            )));
        }
        Ok(outcome(snapshot))
    })();

    drop(writer);
    let cleanup_error = child.terminate().err();
    // Termination closed the pipes the writer could reach; a write still
    // blocked through a descendant's inherited handle detaches after the grace.
    let _ = finish_writer(writer_done, writer_handle, WRITER_GRACE);
    let cleanup_confirmed = cleanup_error.is_none();
    if cleanup_error.is_some() {
        drop(child);
    }
    let _ = reader.join();
    let stderr = stderr_handle.join().unwrap_or_default();

    match result {
        Ok(mut outcome) => {
            if let Some(error) = cleanup_error {
                let notice = format!("Codex app-server 进程树清理未确认: {error}");
                eprintln!("{notice}");
                outcome.notices.push(notice);
            }
            outcome.cleanup_confirmed = cleanup_confirmed;
            Ok(outcome)
        }
        Err(WaitError::Cancelled) => {
            let mut state = match state.lock() {
                Ok(value) => value.clone(),
                Err(_) => {
                    let message = "状态锁已损坏".to_string();
                    return Err(if cleanup_confirmed {
                        SessionFailure::confirmed(message)
                    } else {
                        SessionFailure::unconfirmed(message)
                    });
                }
            };
            state.stop_reason = Some("Cancelled".to_string());
            if let Some(error) = cleanup_error {
                state
                    .notices
                    .push(format!("Codex app-server 进程树清理未确认: {error}"));
            }
            let mut outcome = outcome(state);
            outcome.cleanup_confirmed = cleanup_confirmed;
            Ok(outcome)
        }
        Err(WaitError::TimedOut) => {
            let detail = cleanup_error
                .as_ref()
                .map(|error| format!("；进程树清理未确认: {error}"))
                .unwrap_or_default();
            let message = format!(
                "Codex app-server 会话超过 {} 秒{detail}",
                request.timeout_secs
            );
            Err(if cleanup_confirmed {
                SessionFailure::confirmed(message)
            } else {
                SessionFailure::unconfirmed(message)
            })
        }
        Err(WaitError::Failed(message)) => {
            let detail = cleanup_error
                .as_ref()
                .map(|error| format!("；进程树清理未确认: {error}"))
                .unwrap_or_default();
            let message = with_stderr(format!("{message}{detail}"), &stderr);
            Err(if cleanup_confirmed {
                SessionFailure::confirmed(message)
            } else {
                SessionFailure::unconfirmed(message)
            })
        }
    }
}

pub(crate) fn app_server_plan(request: &SessionRequest) -> Result<LaunchPlan, String> {
    let mut program = request.program.clone();
    let mut extra = request.args.clone();
    let mut args = Vec::new();
    if let Some((node, script)) = crate::launch::resolve_node_shim(&request.program) {
        program = node;
        args.push(script.display().to_string());
    } else if program
        .file_name()
        .is_some_and(|name| name.to_string_lossy().eq_ignore_ascii_case("node.exe"))
        && extra
            .first()
            .is_some_and(|arg| arg.to_ascii_lowercase().ends_with(".js"))
    {
        args.push(extra.remove(0));
    }
    args.push("app-server".to_string());
    args.push("--stdio".to_string());
    args.extend(extra);
    if let Some(model) = request.model.as_deref() {
        if model.contains('"') || model.contains('\\') || model.chars().any(char::is_control) {
            return Err("Agent 模型名称无效".to_string());
        }
        args.push("-c".to_string());
        args.push(format!("model=\"{model}\""));
    }
    Ok(LaunchPlan { program, args })
}

fn read_loop(
    stdout: impl Read,
    pending: Pending,
    state: Arc<Mutex<AppServerState>>,
    on_event: EventCallback,
    done: Sender<()>,
    closed: Closed,
) {
    let mut reader = BufReader::new(stdout);
    loop {
        let bytes = match crate::read_event_line(&mut reader, crate::EVENT_LINE_LIMIT) {
            crate::EventLine::Line(line) => line,
            crate::EventLine::Eof => {
                // EOF during the handshake is the most likely failure. Wake
                // every in-flight request with the exit instead of leaving it
                // to wait for the session deadline.
                end_reader(&pending, &state, &on_event, &done, &closed);
                break;
            }
            crate::EventLine::Oversized => {
                fail_reader(
                    &pending,
                    &state,
                    &on_event,
                    &done,
                    &closed,
                    crate::event_line_notice(
                        "Codex app-server",
                        crate::EVENT_LINE_LIMIT,
                        "事件行超过上限",
                    ),
                );
                break;
            }
            crate::EventLine::Failed(error) => {
                fail_reader(
                    &pending,
                    &state,
                    &on_event,
                    &done,
                    &closed,
                    crate::event_line_notice(
                        "Codex app-server",
                        crate::EVENT_LINE_LIMIT,
                        &format!("读取失败: {error}"),
                    ),
                );
                break;
            }
        };
        let Ok(line) = String::from_utf8(bytes) else {
            fail_reader(
                &pending,
                &state,
                &on_event,
                &done,
                &closed,
                crate::event_line_notice(
                    "Codex app-server",
                    crate::EVENT_LINE_LIMIT,
                    "事件行不是有效的 UTF-8",
                ),
            );
            break;
        };
        if line.trim().is_empty() {
            continue;
        }
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&line) else {
            let notice = "Codex app-server 输出了无法解析的事件";
            on_event("notice", notice);
            if let Ok(mut state) = state.lock() {
                state.notices.push(notice.to_string());
            }
            continue;
        };
        if let Some(id) = value.get("id").and_then(|value| value.as_u64()) {
            if value.get("method").is_none() {
                let sender = pending
                    .lock()
                    .ok()
                    .and_then(|mut pending| pending.remove(&id));
                if let Some(sender) = sender {
                    let response = match value.get("error") {
                        Some(error) => Err(error_text(error)),
                        None => Ok(value
                            .get("result")
                            .cloned()
                            .unwrap_or(serde_json::Value::Null)),
                    };
                    let _ = sender.send(response);
                }
                continue;
            }
        }
        let Some(method) = value.get("method").and_then(|value| value.as_str()) else {
            continue;
        };
        handle_notification(
            method,
            value.get("params").unwrap_or(&serde_json::Value::Null),
            &state,
            &on_event,
            &done,
        );
    }
}

/// Stop the reader with one visible notice. In-flight RPC requests receive
/// the notice as their response and the done channel is woken, so the session
/// reports the failure and terminates the child instead of waiting for a
/// response or turn completion that cannot arrive. The reason is recorded so a
/// request started after this point is rejected at once.
fn fail_reader(
    pending: &Pending,
    state: &Arc<Mutex<AppServerState>>,
    on_event: &EventCallback,
    done: &Sender<()>,
    closed: &Closed,
    notice: String,
) {
    on_event("notice", &notice);
    if let Ok(mut state) = state.lock() {
        state.notices.push(notice.clone());
        state.failure.get_or_insert(notice.clone());
    }
    close_reader(pending, done, closed, notice);
}

/// Handle EOF at the app-server. The exit is reported only while the turn has
/// not settled: an app-server that closes stdout right after `turn/completed`
/// is a finished turn, not a failure. In-flight requests are woken with the
/// exit message either way.
fn end_reader(
    pending: &Pending,
    state: &Arc<Mutex<AppServerState>>,
    on_event: &EventCallback,
    done: &Sender<()>,
    closed: &Closed,
) {
    let notice = "Codex app-server 已退出".to_string();
    let settled = state
        .lock()
        .map(|state| state.stop_reason.is_some())
        .unwrap_or(false);
    if !settled {
        on_event("notice", &notice);
        if let Ok(mut state) = state.lock() {
            state.notices.push(notice.clone());
            state.failure.get_or_insert(notice.clone());
        }
    }
    close_reader(pending, done, closed, notice);
}

fn close_reader(pending: &Pending, done: &Sender<()>, closed: &Closed, notice: String) {
    if let Ok(mut slot) = closed.lock() {
        *slot = Some(notice.clone());
    }
    if let Ok(mut pending) = pending.lock() {
        for (_, sender) in pending.drain() {
            let _ = sender.send(Err(notice.clone()));
        }
    }
    let _ = done.send(());
}

fn handle_notification(
    method: &str,
    params: &serde_json::Value,
    state: &Arc<Mutex<AppServerState>>,
    on_event: &EventCallback,
    done: &Sender<()>,
) {
    match method {
        "item/agentMessage/delta" => {
            let delta = params
                .get("delta")
                .and_then(|value| value.as_str())
                .unwrap_or_default();
            if delta.is_empty() {
                return;
            }
            let item = params
                .get("itemId")
                .and_then(|value| value.as_str())
                .unwrap_or_default()
                .to_string();
            let rendered = {
                let Ok(mut state) = state.lock() else {
                    return;
                };
                let boundary = state.message_item.as_deref() != Some(item.as_str())
                    && !state.text.is_empty()
                    && !state.text.ends_with('\n');
                let rendered = if boundary {
                    format!("\n{delta}")
                } else {
                    delta.to_string()
                };
                state.text.push_str(&rendered);
                state.message_item = Some(item);
                rendered
            };
            on_event("text", &rendered);
        }
        "turn/completed" => {
            let status = params
                .pointer("/turn/status")
                .and_then(|value| value.as_str())
                .unwrap_or("failed");
            if let Ok(mut state) = state.lock() {
                match status {
                    "completed" => state.stop_reason = Some("completed".to_string()),
                    "interrupted" => state.stop_reason = Some("Cancelled".to_string()),
                    _ => {
                        let message = params
                            .pointer("/turn/error/message")
                            .and_then(|value| value.as_str())
                            .unwrap_or("turn failed");
                        state.failure = Some(message.to_string());
                        state.stop_reason = Some("failed".to_string());
                    }
                }
            }
            let _ = done.send(());
        }
        "error" => {
            let message = params
                .pointer("/error/message")
                .and_then(|value| value.as_str())
                .unwrap_or_default();
            if message.is_empty() {
                return;
            }
            let will_retry = params
                .get("willRetry")
                .and_then(|value| value.as_bool())
                .unwrap_or(false);
            let message = if will_retry {
                format!("Codex 重试中: {message}")
            } else {
                message.to_string()
            };
            if let Ok(mut state) = state.lock() {
                state.notices.push(message.clone());
            }
            on_event("notice", &message);
        }
        "warning" => {
            let message = params
                .get("message")
                .and_then(|value| value.as_str())
                .unwrap_or_default();
            if !message.is_empty() {
                if let Ok(mut state) = state.lock() {
                    state.notices.push(message.to_string());
                }
                on_event("notice", message);
            }
        }
        "item/started" | "item/completed" => {
            let Some(item) = params.get("item") else {
                return;
            };
            let kind = item
                .get("type")
                .and_then(|value| value.as_str())
                .unwrap_or("tool");
            if matches!(kind, "agentMessage" | "reasoning" | "userMessage") {
                return;
            }
            let id = item
                .get("id")
                .and_then(|value| value.as_str())
                .unwrap_or(kind)
                .to_string();
            let first = state
                .lock()
                .map(|mut state| state.tool_items.insert(id))
                .unwrap_or(false);
            if first && method == "item/started" {
                let notice = format!("agent 请求执行工具调用（{kind}）");
                if let Ok(mut state) = state.lock() {
                    state.notices.push(notice.clone());
                }
                on_event("notice", &notice);
            }
        }
        _ => {}
    }
}

fn rpc_request(
    rpc: &RpcContext<'_>,
    id: u64,
    method: &str,
    params: serde_json::Value,
    cancel: &AtomicBool,
    deadline: Instant,
) -> Result<serde_json::Value, WaitError> {
    if let Some(message) = closed_message(rpc.closed) {
        return Err(WaitError::Failed(message));
    }
    let (sender, receiver) = mpsc::channel();
    rpc.pending
        .lock()
        .map_err(|_| WaitError::Failed("请求锁已损坏".to_string()))?
        .insert(id, sender);
    // The reader records its stop reason before it drains `pending`. Re-check
    // after the insert so an EOF between the first check and the insert cannot
    // leave this request waiting for the full deadline.
    if let Some(message) = closed_message(rpc.closed) {
        if let Ok(mut pending) = rpc.pending.lock() {
            pending.remove(&id);
        }
        return Err(WaitError::Failed(message));
    }
    if let Err(error) = write_json(
        rpc.writer,
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        }),
    ) {
        if let Ok(mut pending) = rpc.pending.lock() {
            pending.remove(&id);
        }
        return Err(error);
    }
    loop {
        if let Some(error) = take_writer_failure(rpc.writer_done) {
            // The app-server stopped reading stdin (or the pipe broke) while
            // this request was queued. Report the write failure now instead of
            // waiting out the session deadline.
            if let Ok(mut pending) = rpc.pending.lock() {
                pending.remove(&id);
            }
            return Err(WaitError::Failed(format!(
                "无法写入 Codex app-server: {error}"
            )));
        }
        if cancel.load(Ordering::Relaxed) {
            return Err(WaitError::Cancelled);
        }
        match receiver.recv_timeout(Duration::from_millis(50)) {
            Ok(Ok(value)) => return Ok(value),
            Ok(Err(error)) => return Err(WaitError::Failed(error)),
            Err(RecvTimeoutError::Timeout) => {
                if Instant::now() >= deadline {
                    return Err(WaitError::TimedOut);
                }
            }
            Err(RecvTimeoutError::Disconnected) => {
                return Err(WaitError::Failed(
                    "Codex app-server 在响应前退出".to_string(),
                ));
            }
        }
    }
}

fn closed_message(closed: &Closed) -> Option<String> {
    closed.lock().ok().and_then(|slot| slot.clone())
}

/// Take a write failure reported by the stdin writer, if one has arrived. The
/// writer reports at most once; a disconnected channel means the writer
/// already ended cleanly (or its failure was consumed), so both quiet states
/// are `None`.
fn take_writer_failure(writer_done: &Receiver<Option<String>>) -> Option<String> {
    writer_done.try_recv().unwrap_or_default()
}

fn wait_done(
    receiver: &Receiver<()>,
    writer_done: &Receiver<Option<String>>,
    cancel: &AtomicBool,
    deadline: Instant,
) -> Result<(), WaitError> {
    loop {
        if let Some(error) = take_writer_failure(writer_done) {
            return Err(WaitError::Failed(format!(
                "无法写入 Codex app-server: {error}"
            )));
        }
        if cancel.load(Ordering::Relaxed) {
            return Err(WaitError::Cancelled);
        }
        match receiver.recv_timeout(Duration::from_millis(50)) {
            Ok(()) => return Ok(()),
            Err(RecvTimeoutError::Timeout) => {
                if Instant::now() >= deadline {
                    return Err(WaitError::TimedOut);
                }
            }
            Err(RecvTimeoutError::Disconnected) => {
                return Err(WaitError::Failed(
                    "Codex app-server 在回合完成前退出".to_string(),
                ));
            }
        }
    }
}

fn notify(
    writer: &Sender<Vec<u8>>,
    method: &str,
    params: serde_json::Value,
) -> Result<(), WaitError> {
    write_json(
        writer,
        serde_json::json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params,
        }),
    )
}

/// Queue one JSON line for the stdin writer. The caller never waits on the
/// pipe, so a prompt larger than the pipe buffer cannot block cancel or the
/// deadline checks. A closed writer surfaces as a write failure.
fn write_json(writer: &Sender<Vec<u8>>, value: serde_json::Value) -> Result<(), WaitError> {
    let mut line = serde_json::to_vec(&value)
        .map_err(|error| WaitError::Failed(format!("无法编码 Codex 请求: {error}")))?;
    line.push(b'\n');
    writer
        .send(line)
        .map_err(|_| WaitError::Failed("无法写入 Codex app-server: 标准输入已关闭".to_string()))
}

/// Start the stdin writer. Every JSON-RPC line is queued and written by this
/// thread, preserving the handshake order without letting a full pipe block
/// the session loop.
fn spawn_writer(
    mut stdin: ChildStdin,
) -> (
    Sender<Vec<u8>>,
    Receiver<Option<String>>,
    thread::JoinHandle<()>,
) {
    let (commands, receiver) = mpsc::channel::<Vec<u8>>();
    let (finished, done) = mpsc::channel::<Option<String>>();
    let handle = thread::spawn(move || {
        let mut failure = None;
        while let Ok(line) = receiver.recv() {
            if let Err(error) = stdin.write_all(&line).and_then(|()| stdin.flush()) {
                failure = Some(error.to_string());
                break;
            }
        }
        let _ = finished.send(failure);
    });
    (commands, done, handle)
}

/// Wait a bounded time for the writer to finish, then detach it when it is
/// still blocked on a pipe that a descendant kept open.
fn finish_writer(
    done: Receiver<Option<String>>,
    handle: thread::JoinHandle<()>,
    grace: Duration,
) -> Option<String> {
    match done.recv_timeout(grace) {
        Ok(result) => {
            let _ = handle.join();
            result
        }
        Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => None,
    }
}

fn error_text(error: &serde_json::Value) -> String {
    error
        .get("message")
        .and_then(|value| value.as_str())
        .map(str::to_string)
        .unwrap_or_else(|| error.to_string())
}

fn outcome(state: AppServerState) -> SessionOutcome {
    SessionOutcome {
        text: state.text,
        stop_reason: state.stop_reason,
        notices: state.notices,
        changes: Vec::new(),
        cleanup_confirmed: true,
    }
}

fn with_stderr(message: String, stderr: &str) -> String {
    let stderr = stderr.trim();
    if stderr.is_empty() {
        message
    } else {
        format!("{message}: {}", tail(stderr, 4000))
    }
}

fn tail(value: &str, limit: usize) -> String {
    if value.len() > limit {
        let mut start = value.len() - limit;
        while !value.is_char_boundary(start) {
            start += 1;
        }
        value[start..].to_string()
    } else {
        value.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tail_keeps_utf8_boundaries() {
        assert_eq!(tail("日志中文", 7), "中文");
        assert_eq!(tail("ok", 4), "ok");
    }

    #[test]
    fn streams_agent_message_deltas() {
        let state = Arc::new(Mutex::new(AppServerState::default()));
        let events = Arc::new(Mutex::new(Vec::<String>::new()));
        let sink = events.clone();
        let callback: EventCallback = Arc::new(move |kind, value| {
            sink.lock().unwrap().push(format!("{kind}:{value}"));
        });
        let (done, _receiver) = mpsc::channel();
        for (item, delta) in [("item_1", "O"), ("item_1", "K")] {
            handle_notification(
                "item/agentMessage/delta",
                &serde_json::json!({ "delta": delta, "itemId": item }),
                &state,
                &callback,
                &done,
            );
        }
        assert_eq!(state.lock().unwrap().text, "OK");
        assert_eq!(
            events
                .lock()
                .unwrap()
                .iter()
                .filter(|event| event.starts_with("text:"))
                .count(),
            2
        );

        handle_notification(
            "turn/completed",
            &serde_json::json!({ "turn": { "status": "completed" } }),
            &state,
            &callback,
            &done,
        );
        assert_eq!(
            state.lock().unwrap().stop_reason.as_deref(),
            Some("completed")
        );
    }

    #[test]
    fn adds_the_selected_model_to_the_app_server_command() {
        let request = SessionRequest {
            runtime: crate::Runtime::CodexAppServer,
            program: std::path::PathBuf::from("codex.exe"),
            args: Vec::new(),
            cwd: std::path::PathBuf::from(r"C:\project"),
            prompt: "hello".to_string(),
            timeout_secs: 30,
            model: Some("gpt-test".to_string()),
            reasoning: None,
            config: Vec::new(),
            permission: crate::PermissionPolicy::Ask,
        };
        let plan = app_server_plan(&request).unwrap();
        assert_eq!(
            plan.args,
            vec![
                "app-server".to_string(),
                "--stdio".to_string(),
                "-c".to_string(),
                "model=\"gpt-test\"".to_string()
            ]
        );
    }

    #[test]
    fn ignores_user_message_items() {
        let state = Arc::new(Mutex::new(AppServerState::default()));
        let events = Arc::new(Mutex::new(Vec::<String>::new()));
        let sink = events.clone();
        let callback: EventCallback = Arc::new(move |kind, value| {
            sink.lock().unwrap().push(format!("{kind}:{value}"));
        });
        let (done, _receiver) = mpsc::channel();
        handle_notification(
            "item/started",
            &serde_json::json!({ "item": { "id": "item_0", "type": "userMessage" } }),
            &state,
            &callback,
            &done,
        );
        assert!(state.lock().unwrap().notices.is_empty());
        assert!(events.lock().unwrap().is_empty());
    }

    /// Generates `remaining` bytes without allocating them, then serves the
    /// tail. Used to exercise the real event-line bound in a unit test.
    struct OversizedThenTail {
        remaining: usize,
        tail: std::io::Cursor<Vec<u8>>,
    }

    impl Read for OversizedThenTail {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            if self.remaining > 0 {
                let take = buf.len().min(self.remaining);
                buf[..take].fill(b'A');
                self.remaining -= take;
                return Ok(take);
            }
            self.tail.read(buf)
        }
    }

    #[test]
    fn read_loop_stops_at_an_oversized_line_and_reports_the_limit() {
        let tail = std::io::Cursor::new(
            b"\n{\"method\":\"turn/completed\",\"params\":{\"turn\":{\"status\":\"completed\"}}}\n"
                .to_vec(),
        );
        let source = OversizedThenTail {
            remaining: crate::EVENT_LINE_LIMIT + 1,
            tail,
        };
        let state = Arc::new(Mutex::new(AppServerState::default()));
        let events = Arc::new(Mutex::new(Vec::<String>::new()));
        let sink = events.clone();
        let callback: EventCallback = Arc::new(move |kind, value| {
            sink.lock().unwrap().push(format!("{kind}:{value}"));
        });
        let (done, receiver) = mpsc::channel();
        let pending: Pending = Arc::new(Mutex::new(HashMap::new()));
        let (request_tx, request_rx) = mpsc::channel();
        pending.lock().unwrap().insert(7, request_tx);
        let closed: Closed = Arc::new(Mutex::new(None));
        read_loop(source, pending, state.clone(), callback, done, closed);
        assert!(
            receiver.try_recv().is_ok(),
            "the oversized line must wake the session"
        );
        let limit = crate::EVENT_LINE_LIMIT.to_string();
        let response = request_rx
            .recv_timeout(Duration::from_secs(1))
            .expect("an in-flight RPC request must be woken");
        assert!(response.unwrap_err().contains(&limit));
        let state = state.lock().unwrap();
        assert_eq!(
            state.stop_reason, None,
            "the valid line after the oversized line must not be processed"
        );
        assert!(state
            .failure
            .as_deref()
            .unwrap_or_default()
            .contains(&limit));
        assert!(state.notices.iter().any(|notice| notice.contains(&limit)));
        assert!(events
            .lock()
            .unwrap()
            .iter()
            .any(|event| event.starts_with("notice:") && event.contains(&limit)));
    }

    #[test]
    fn an_eof_wakes_an_in_flight_request_and_names_the_exit() {
        let state = Arc::new(Mutex::new(AppServerState::default()));
        let events = Arc::new(Mutex::new(Vec::<String>::new()));
        let sink = events.clone();
        let callback: EventCallback = Arc::new(move |kind, value| {
            sink.lock().unwrap().push(format!("{kind}:{value}"));
        });
        let (done, done_rx) = mpsc::channel();
        let pending: Pending = Arc::new(Mutex::new(HashMap::new()));
        let (request_tx, request_rx) = mpsc::channel();
        pending.lock().unwrap().insert(1, request_tx);
        let closed: Closed = Arc::new(Mutex::new(None));
        read_loop(
            std::io::Cursor::new(Vec::new()),
            pending,
            state.clone(),
            callback,
            done,
            closed.clone(),
        );
        let response = request_rx
            .recv_timeout(Duration::from_secs(1))
            .expect("the in-flight request must be woken by EOF");
        let error = response.unwrap_err();
        assert!(error.contains("已退出"), "unexpected error: {error}");
        assert!(done_rx.try_recv().is_ok(), "EOF must wake the turn wait");
        assert_eq!(
            closed.lock().unwrap().as_deref(),
            Some("Codex app-server 已退出")
        );
        let state = state.lock().unwrap();
        assert!(state
            .failure
            .as_deref()
            .unwrap_or_default()
            .contains("已退出"));
        assert!(events
            .lock()
            .unwrap()
            .iter()
            .any(|event| event.starts_with("notice:") && event.contains("已退出")));
    }

    #[test]
    fn eof_after_a_completed_turn_keeps_the_successful_result() {
        let state = Arc::new(Mutex::new(AppServerState::default()));
        let events = Arc::new(Mutex::new(Vec::<String>::new()));
        let sink = events.clone();
        let callback: EventCallback = Arc::new(move |kind, value| {
            sink.lock().unwrap().push(format!("{kind}:{value}"));
        });
        let (done, _done_rx) = mpsc::channel();
        let pending: Pending = Arc::new(Mutex::new(HashMap::new()));
        let closed: Closed = Arc::new(Mutex::new(None));
        let source = std::io::Cursor::new(
            b"{\"method\":\"turn/completed\",\"params\":{\"turn\":{\"status\":\"completed\"}}}\n"
                .to_vec(),
        );
        read_loop(source, pending, state.clone(), callback, done, closed);
        let state = state.lock().unwrap();
        assert_eq!(state.stop_reason.as_deref(), Some("completed"));
        assert!(
            state.failure.is_none(),
            "a normal app-server exit after the turn must not fail it: {:?}",
            state.failure
        );
    }

    #[test]
    fn an_unparseable_event_is_stored_in_the_outcome() {
        let state = Arc::new(Mutex::new(AppServerState::default()));
        let events = Arc::new(Mutex::new(Vec::<String>::new()));
        let sink = events.clone();
        let callback: EventCallback = Arc::new(move |kind, value| {
            sink.lock().unwrap().push(format!("{kind}:{value}"));
        });
        let (done, _done_rx) = mpsc::channel();
        let pending: Pending = Arc::new(Mutex::new(HashMap::new()));
        let closed: Closed = Arc::new(Mutex::new(None));
        let source = std::io::Cursor::new(
            b"not json\n{\"method\":\"turn/completed\",\"params\":{\"turn\":{\"status\":\"completed\"}}}\n"
                .to_vec(),
        );
        read_loop(source, pending, state.clone(), callback, done, closed);
        let state = state.lock().unwrap();
        assert_eq!(state.stop_reason.as_deref(), Some("completed"));
        assert!(
            state
                .notices
                .iter()
                .any(|notice| notice.contains("无法解析的事件")),
            "the parse notice must survive in the outcome: {:?}",
            state.notices
        );
    }

    #[test]
    fn rpc_request_fails_immediately_when_the_reader_has_closed() {
        let (writer, _writer_rx) = mpsc::channel();
        let (_writer_done_tx, writer_done) = mpsc::channel::<Option<String>>();
        let pending: Pending = Arc::new(Mutex::new(HashMap::new()));
        let closed: Closed = Arc::new(Mutex::new(Some("Codex app-server 已退出".to_string())));
        let started = Instant::now();
        let rpc = RpcContext {
            writer: &writer,
            writer_done: &writer_done,
            pending: &pending,
            closed: &closed,
        };
        let error = rpc_request(
            &rpc,
            1,
            "initialize",
            serde_json::json!({}),
            &AtomicBool::new(false),
            Instant::now() + Duration::from_secs(300),
        )
        .unwrap_err();
        assert!(
            matches!(error, WaitError::Failed(message) if message.contains("已退出")),
            "unexpected wait result"
        );
        assert!(pending.lock().unwrap().is_empty());
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    fn python() -> std::path::PathBuf {
        let output = std::process::Command::new("uv")
            .args(["python", "find"])
            .output()
            .expect("uv is required for Codex app-server tests");
        assert!(output.status.success());
        std::path::PathBuf::from(String::from_utf8(output.stdout).unwrap().trim())
    }

    fn launcher(temp: &std::path::Path, script: &std::path::Path) -> std::path::PathBuf {
        #[cfg(windows)]
        {
            let launcher = temp.join("fake-app-server.cmd");
            std::fs::write(
                &launcher,
                format!(
                    "@echo off\r\n\"{}\" \"{}\"\r\n",
                    python().display(),
                    script.display()
                ),
            )
            .unwrap();
            launcher
        }
        #[cfg(not(windows))]
        {
            use std::os::unix::fs::PermissionsExt;
            let launcher = temp.join("fake-app-server");
            std::fs::write(
                &launcher,
                format!(
                    "#!/bin/sh\nexec \"{}\" \"{}\"\n",
                    python().display(),
                    script.display()
                ),
            )
            .unwrap();
            let mut permissions = std::fs::metadata(&launcher).unwrap().permissions();
            permissions.set_mode(0o755);
            std::fs::set_permissions(&launcher, permissions).unwrap();
            launcher
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn exit_during_the_handshake_is_reported_promptly() {
        // The fake reads the first request and exits without answering. The
        // session must name the exit instead of waiting out the 300 s deadline.
        const FIXTURE: &str = r#"
import sys

sys.stdin.readline()
"#;
        let temp = tempfile::tempdir().unwrap();
        let script = temp.path().join("exiting_app_server.py");
        std::fs::write(&script, FIXTURE).unwrap();
        let program = launcher(temp.path(), &script);
        let started = Instant::now();
        let error = run(
            SessionRequest {
                runtime: crate::Runtime::CodexAppServer,
                program,
                args: Vec::new(),
                cwd: temp.path().to_path_buf(),
                prompt: "hello".to_string(),
                timeout_secs: 300,
                model: None,
                reasoning: None,
                config: Vec::new(),
                permission: crate::PermissionPolicy::Ask,
            },
            Arc::new(|_, _| {}),
            Arc::new(AtomicBool::new(false)),
        )
        .await
        .unwrap_err();
        assert!(
            error.message.contains("已退出"),
            "the error must name the exit: {}",
            error.message
        );
        assert!(
            !error.message.contains("超过"),
            "the error must not report the session timeout: {}",
            error.message
        );
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "the handshake failure must arrive promptly: {:?}",
            started.elapsed()
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn cancel_returns_when_the_child_never_drains_a_large_prompt() {
        // The fake answers initialize and thread/start, then stops reading
        // stdin. `turn/start` carries a prompt larger than the pipe buffer;
        // cancel must still be observed and the tree terminated.
        const FIXTURE: &str = r#"
import json
import pathlib
import sys
import time

here = pathlib.Path(__file__).resolve().parent


def read_message():
    line = sys.stdin.readline()
    if not line:
        return None
    return json.loads(line)


def send(payload):
    sys.stdout.write(json.dumps(payload) + "\n")
    sys.stdout.flush()


while True:
    message = read_message()
    if message is None:
        break
    method = message.get("method")
    if method == "initialize":
        send({"jsonrpc": "2.0", "id": message["id"], "result": {}})
    elif method == "thread/start":
        send({
            "jsonrpc": "2.0",
            "id": message["id"],
            "result": {"thread": {"id": "thread-1"}},
        })
        (here / "thread_started.txt").write_text("ready", encoding="utf-8")
        time.sleep(60)
        break
"#;
        let temp = tempfile::tempdir().unwrap();
        let script = temp.path().join("stalled_app_server.py");
        std::fs::write(&script, FIXTURE).unwrap();
        let program = launcher(temp.path(), &script);
        let cancel = Arc::new(AtomicBool::new(false));
        let trigger = cancel.clone();
        let task = tokio::spawn(run(
            SessionRequest {
                runtime: crate::Runtime::CodexAppServer,
                program,
                args: Vec::new(),
                cwd: temp.path().to_path_buf(),
                prompt: "x".repeat(1024 * 1024),
                timeout_secs: 30,
                model: None,
                reasoning: None,
                config: Vec::new(),
                permission: crate::PermissionPolicy::Ask,
            },
            Arc::new(|_, _| {}),
            trigger,
        ));
        let ready = temp.path().join("thread_started.txt");
        // A cold launcher plus Python start can pass ten seconds under a fully
        // parallel suite; the readiness gate is not the behavior under test.
        let deadline = Instant::now() + Duration::from_secs(30);
        while !ready.exists() {
            assert!(
                Instant::now() < deadline,
                "the fake app-server never answered thread/start"
            );
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let started = Instant::now();
        cancel.store(true, Ordering::Relaxed);
        let outcome = tokio::time::timeout(Duration::from_secs(30), task)
            .await
            .expect("cancel must return promptly instead of waiting for the prompt write")
            .unwrap()
            .unwrap();
        assert_eq!(outcome.stop_reason.as_deref(), Some("Cancelled"));
        assert!(
            started.elapsed() < Duration::from_secs(15),
            "cancel took too long: {:?}",
            started.elapsed()
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_lost_write_fails_the_request_instead_of_waiting_for_the_deadline() {
        // The fake answers thread/start, then stops reading stdin and exits
        // while a descendant keeps stdout open, so the reader never sees EOF.
        // The queued turn/start write fails with a broken pipe; that failure
        // must end the request promptly instead of leaving it to the 300 s
        // session deadline.
        const FIXTURE: &str = r#"
import json
import subprocess
import sys
import time


def read_message():
    line = sys.stdin.readline()
    if not line:
        return None
    return json.loads(line)


def send(payload):
    sys.stdout.write(json.dumps(payload) + "\n")
    sys.stdout.flush()


while True:
    message = read_message()
    if message is None:
        break
    method = message.get("method")
    if method == "initialize":
        send({"jsonrpc": "2.0", "id": message["id"], "result": {}})
    elif method == "thread/start":
        send({
            "jsonrpc": "2.0",
            "id": message["id"],
            "result": {"thread": {"id": "thread-1"}},
        })
        subprocess.Popen(
            [sys.executable, "-c", "import time; time.sleep(60)"],
            stdin=subprocess.DEVNULL,
        )
        time.sleep(0.2)
        break
"#;
        let temp = tempfile::tempdir().unwrap();
        let script = temp.path().join("broken_pipe_app_server.py");
        std::fs::write(&script, FIXTURE).unwrap();
        let program = launcher(temp.path(), &script);
        let started = Instant::now();
        let task = tokio::spawn(run(
            SessionRequest {
                runtime: crate::Runtime::CodexAppServer,
                program,
                args: Vec::new(),
                cwd: temp.path().to_path_buf(),
                prompt: "x".repeat(1024 * 1024),
                timeout_secs: 300,
                model: None,
                reasoning: None,
                config: Vec::new(),
                permission: crate::PermissionPolicy::Ask,
            },
            Arc::new(|_, _| {}),
            Arc::new(AtomicBool::new(false)),
        ));
        let error = tokio::time::timeout(Duration::from_secs(60), task)
            .await
            .expect("a lost write must fail the request promptly, not wait for the deadline")
            .unwrap()
            .unwrap_err();
        assert!(
            error.message.contains("无法写入 Codex app-server"),
            "the error must name the write failure: {}",
            error.message
        );
        assert!(
            !error.message.contains("超过"),
            "the error must not report the session timeout: {}",
            error.message
        );
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "the write failure must arrive promptly: {:?}",
            started.elapsed()
        );
    }
}
