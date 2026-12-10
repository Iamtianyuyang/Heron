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

    let mut stdin = child
        .take_stdin()
        .ok_or_else(|| SessionFailure::unconfirmed("无法写入 Codex app-server 标准输入"))?;
    let stdout = child
        .take_stdout()
        .ok_or_else(|| SessionFailure::unconfirmed("无法读取 Codex app-server 标准输出"))?;
    let stderr_pipe = child
        .take_stderr()
        .ok_or_else(|| SessionFailure::unconfirmed("无法读取 Codex app-server 标准错误"))?;

    let state = Arc::new(Mutex::new(AppServerState::default()));
    let pending: Pending = Arc::new(Mutex::new(HashMap::new()));
    let (done_tx, done_rx) = mpsc::channel();
    let reader_state = state.clone();
    let reader_events = on_event.clone();
    let reader_pending = pending.clone();
    let reader = thread::spawn(move || {
        read_loop(stdout, reader_pending, reader_state, reader_events, done_tx);
    });
    let stderr_handle =
        thread::spawn(move || crate::read_stream_tail(stderr_pipe, crate::STREAM_TAIL_LIMIT));

    let deadline = Instant::now() + Duration::from_secs(request.timeout_secs.max(1));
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
        rpc_request(
            &mut stdin,
            &pending,
            1,
            "initialize",
            initialize,
            &cancel,
            deadline,
        )?;
        notify(&mut stdin, "initialized", serde_json::json!({}))?;

        let thread = rpc_request(
            &mut stdin,
            &pending,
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
            &mut stdin,
            &pending,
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
        wait_done(&done_rx, &cancel, deadline)?;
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

    let cleanup_error = child.terminate().err();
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
) {
    let mut reader = BufReader::new(stdout);
    loop {
        let bytes = match crate::read_event_line(&mut reader, crate::EVENT_LINE_LIMIT) {
            crate::EventLine::Line(line) => line,
            crate::EventLine::Eof => break,
            crate::EventLine::Oversized => {
                fail_reader(&pending, &state, &on_event, &done, "事件行超过上限");
                break;
            }
            crate::EventLine::Failed(error) => {
                fail_reader(
                    &pending,
                    &state,
                    &on_event,
                    &done,
                    &format!("读取失败: {error}"),
                );
                break;
            }
        };
        let Ok(line) = String::from_utf8(bytes) else {
            fail_reader(&pending, &state, &on_event, &done, "事件行不是有效的 UTF-8");
            break;
        };
        if line.trim().is_empty() {
            continue;
        }
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&line) else {
            on_event("notice", "Codex app-server 输出了无法解析的事件");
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
/// response or turn completion that cannot arrive.
fn fail_reader(
    pending: &Pending,
    state: &Arc<Mutex<AppServerState>>,
    on_event: &EventCallback,
    done: &Sender<()>,
    detail: &str,
) {
    let notice = crate::event_line_notice("Codex app-server", crate::EVENT_LINE_LIMIT, detail);
    on_event("notice", &notice);
    if let Ok(mut state) = state.lock() {
        state.notices.push(notice.clone());
        state.failure.get_or_insert(notice.clone());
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
    stdin: &mut ChildStdin,
    pending: &Pending,
    id: u64,
    method: &str,
    params: serde_json::Value,
    cancel: &AtomicBool,
    deadline: Instant,
) -> Result<serde_json::Value, WaitError> {
    let (sender, receiver) = mpsc::channel();
    pending
        .lock()
        .map_err(|_| WaitError::Failed("请求锁已损坏".to_string()))?
        .insert(id, sender);
    write_json(
        stdin,
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        }),
    )?;
    loop {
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

fn wait_done(
    receiver: &Receiver<()>,
    cancel: &AtomicBool,
    deadline: Instant,
) -> Result<(), WaitError> {
    loop {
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
    stdin: &mut ChildStdin,
    method: &str,
    params: serde_json::Value,
) -> Result<(), WaitError> {
    write_json(
        stdin,
        serde_json::json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params,
        }),
    )
}

fn write_json(stdin: &mut ChildStdin, value: serde_json::Value) -> Result<(), WaitError> {
    let mut line = serde_json::to_vec(&value)
        .map_err(|error| WaitError::Failed(format!("无法编码 Codex 请求: {error}")))?;
    line.push(b'\n');
    stdin
        .write_all(&line)
        .and_then(|_| stdin.flush())
        .map_err(|error| WaitError::Failed(format!("无法写入 Codex app-server: {error}")))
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
        read_loop(source, pending, state.clone(), callback, done);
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
}
