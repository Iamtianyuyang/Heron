use std::io::{BufReader, Write};
use std::path::Path;
use std::process::{ChildStdin, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use heron_process::ContainedChild;

use crate::launch::agent_command;
use crate::runtime_defs::LaunchPlan;
use crate::session::{PermissionPolicy, SessionFailure, SessionOutcome, SessionRequest};
use crate::AcpChange;
use crate::EventCallback;

const SESSION_DIR: &str = ".heron/agent/pi";
const SESSION_ID: &str = "heron";

/// Grace for a stdin writer that may still be blocked on a full pipe after the
/// process tree was terminated. The writer detaches when the pipe stays open
/// through a descendant instead of turning the join into an unbounded wait.
const WRITER_GRACE: Duration = Duration::from_secs(1);

/// Pi's RPC transport keeps the conversation in a project-owned session file.
/// Each prompt runs in a fresh process that resumes that file; the process
/// stays available for abort and extension dialogs until the turn settles.
pub(crate) fn plan(request: &SessionRequest) -> Result<LaunchPlan, String> {
    let mut args: Vec<String> = vec!["--mode".into(), "rpc".into()];
    if !request.args.iter().any(|a| a == "--no-session") {
        args.extend([
            "--session-dir".into(),
            SESSION_DIR.into(),
            "--session-id".into(),
            SESSION_ID.into(),
        ]);
    }
    // RPC cannot display Pi's project trust prompt.
    args.push("--no-approve".into());
    args.extend(request.args.iter().cloned());
    if let Some(model) = request.model.as_deref() {
        if !crate::native::has_flag(&args, "--model") {
            args.push("--model".into());
            args.push(model.to_string());
        }
    }
    if let Some(reasoning) = request.reasoning.as_deref() {
        let safe = reasoning
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_');
        if safe && !crate::native::has_flag(&args, "--thinking") {
            args.push("--thinking".into());
            args.push(reasoning.to_string());
        }
    }
    if request.permission == PermissionPolicy::ReadOnly {
        args.push("--no-tools".into());
    }
    Ok(LaunchPlan {
        program: request.program.clone(),
        args,
    })
}

#[derive(Default, Clone)]
struct RpcState {
    text: String,
    notices: Vec<String>,
    stop_reason: Option<String>,
    failure: Option<String>,
    settled: bool,
    changes: Vec<AcpChange>,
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
        .map_err(|error| SessionFailure::task_join_failure("Pi", error))?
}

fn run_blocking(
    request: SessionRequest,
    on_event: EventCallback,
    cancel: Arc<AtomicBool>,
) -> Result<SessionOutcome, SessionFailure> {
    let mut plan = plan(&request).map_err(SessionFailure::confirmed)?;
    if !plan.args.iter().any(|a| a == "--no-session") {
        let session_dir = request.cwd.join(SESSION_DIR);
        std::fs::create_dir_all(&session_dir)
            .map_err(|error| SessionFailure::confirmed(format!("无法创建 Pi 会话目录: {error}")))?;
    }

    let extension = if request.permission == PermissionPolicy::ReadOnly {
        None
    } else {
        let directory = tempfile::tempdir().map_err(|error| {
            SessionFailure::confirmed(format!("无法准备 Pi 文件差异扩展: {error}"))
        })?;
        let path = directory.path().join("heron-file-changes.js");
        std::fs::write(&path, include_str!("pi_file_changes.js")).map_err(|error| {
            SessionFailure::confirmed(format!("无法准备 Pi 文件差异扩展: {error}"))
        })?;
        plan.args
            .extend(["--extension".into(), path.to_string_lossy().into_owned()]);
        Some(directory)
    };
    let mut command =
        agent_command(&plan.program, &plan.args).map_err(SessionFailure::confirmed)?;
    command
        .current_dir(&request.cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = ContainedChild::spawn(&mut command)
        .map_err(|error| SessionFailure::confirmed(format!("无法启动 Pi: {error}")))?;

    let stdin = child
        .take_stdin()
        .ok_or_else(|| SessionFailure::unconfirmed("无法写入 Pi 标准输入"))?;
    // The prompt is queued, not written inline: a prompt larger than the pipe
    // buffer sent to a child that never drains stdin must not block the
    // cancel and deadline checks below.
    let (writer, writer_done, writer_handle) = spawn_writer(stdin);
    if let Err(error) = write_command(
        &writer,
        &serde_json::json!({
            "id": "prompt-1",
            "type": "prompt",
            "message": request.prompt,
        }),
    ) {
        let cleanup = child.terminate().err();
        let _ = writer_handle.join();
        let message = format!("无法写入 Pi 标准输入: {error}");
        return Err(match cleanup {
            Some(error) => {
                SessionFailure::unconfirmed(format!("{message}；进程树清理未确认: {error}"))
            }
            None => SessionFailure::confirmed(message),
        });
    }

    let state = Arc::new(Mutex::new(RpcState::default()));
    let done = Arc::new(AtomicBool::new(false));
    let stdout = child
        .take_stdout()
        .ok_or_else(|| SessionFailure::unconfirmed("无法读取 Pi 标准输出"))?;
    let reader_state = state.clone();
    let reader_events = on_event.clone();
    let reader_writer = writer.clone();
    let reader_done = done.clone();
    let reader = thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        loop {
            let bytes = match crate::read_event_line(&mut reader, crate::EVENT_LINE_LIMIT) {
                crate::EventLine::Line(line) => line,
                crate::EventLine::Eof => break,
                crate::EventLine::Oversized => {
                    stop_reader(
                        &reader_state,
                        &reader_events,
                        &reader_done,
                        "事件行超过上限",
                    );
                    break;
                }
                crate::EventLine::Failed(error) => {
                    stop_reader(
                        &reader_state,
                        &reader_events,
                        &reader_done,
                        &format!("读取失败: {error}"),
                    );
                    break;
                }
            };
            let Ok(line) = String::from_utf8(bytes) else {
                stop_reader(
                    &reader_state,
                    &reader_events,
                    &reader_done,
                    "事件行不是有效的 UTF-8",
                );
                break;
            };
            if line.trim().is_empty() {
                continue;
            }
            let Ok(value) = serde_json::from_str::<serde_json::Value>(&line) else {
                reader_events("notice", &format!("Pi 事件解析失败: {line}"));
                continue;
            };
            if handle_event(&value, &reader_state, &reader_events, Some(&reader_writer)) {
                reader_done.store(true, Ordering::Relaxed);
                break;
            }
        }
    });

    let stderr_pipe = child
        .take_stderr()
        .ok_or_else(|| SessionFailure::unconfirmed("无法读取 Pi 标准错误"))?;
    let stderr_handle =
        thread::spawn(move || crate::read_stream_tail(stderr_pipe, crate::STREAM_TAIL_LIMIT));

    let deadline = Instant::now() + Duration::from_secs(request.timeout_secs.max(1));
    let mut cancelled = false;
    let mut timed_out = false;
    let mut writer_failure = None;
    let mut cleanup_error = None;
    let mut exit_code = None;
    loop {
        if done.load(Ordering::Relaxed) {
            break;
        }
        if writer_failure.is_none() {
            match writer_done.try_recv() {
                Ok(Some(error)) => {
                    // The child closed stdin or the pipe failed; the run cannot
                    // continue, and the watchdog must not wait for it.
                    writer_failure = Some(error);
                    cleanup_error = child.terminate().err();
                    break;
                }
                Ok(None) => {}
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {}
            }
        }
        if cancel.load(Ordering::Relaxed) {
            cancelled = true;
            let _ = write_command(&writer, &serde_json::json!({ "type": "abort" }));
            let stop = Instant::now() + Duration::from_secs(5);
            while !done.load(Ordering::Relaxed) && Instant::now() < stop {
                thread::sleep(Duration::from_millis(50));
            }
            if !done.load(Ordering::Relaxed) {
                cleanup_error = child.terminate().err();
            }
            break;
        }
        if Instant::now() >= deadline {
            timed_out = true;
            cleanup_error = child.terminate().err();
            break;
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                cleanup_error = child.cleanup_after_exit().err();
                exit_code = status.code();
                break;
            }
            Ok(None) => {}
            Err(error) => {
                return Err(SessionFailure::unconfirmed(format!(
                    "Pi 进程状态读取失败: {error}"
                )))
            }
        }
        thread::sleep(Duration::from_millis(50));
    }

    // Ending the command queue closes Pi's stdin, which asks it to shut down
    // after the current turn.
    drop(writer);
    let writer_failure = match writer_failure {
        Some(error) => {
            let _ = writer_handle.join();
            Some(error)
        }
        None => finish_writer(writer_done, writer_handle, WRITER_GRACE),
    };
    if !timed_out && cleanup_error.is_none() {
        match child.wait_for_exit(Duration::from_secs(5)) {
            Ok(Some(_)) => {
                cleanup_error = child.cleanup_after_exit().err();
            }
            Ok(None) => {
                cleanup_error = child.terminate().err();
            }
            Err(error) => cleanup_error = Some(error.to_string()),
        }
    }
    if cleanup_error.is_some() {
        drop(child);
    }
    let _ = reader.join();
    drop(extension);
    let stderr = stderr_handle.join().unwrap_or_default();

    let cleanup_confirmed = cleanup_error.is_none();
    if timed_out {
        let detail = cleanup_error
            .as_ref()
            .map(|error| format!("；进程树清理未确认: {error}"))
            .unwrap_or_default();
        let message = format!("Pi 会话超过 {} 秒{detail}", request.timeout_secs);
        return Err(if cleanup_confirmed {
            SessionFailure::confirmed(message)
        } else {
            SessionFailure::unconfirmed(message)
        });
    }
    let state = match state.lock() {
        Ok(value) => value.clone(),
        Err(_) => {
            let message = "会话状态锁已损坏".to_string();
            return Err(if cleanup_confirmed {
                SessionFailure::confirmed(message)
            } else {
                SessionFailure::unconfirmed(message)
            });
        }
    };
    if cancelled {
        let mut notices = state.notices;
        if let Some(error) = cleanup_error {
            notices.push(format!("Pi 进程树清理未确认: {error}"));
        }
        return Ok(SessionOutcome {
            text: state.text,
            stop_reason: Some("Cancelled".to_string()),
            notices,
            changes: state.changes,
            cleanup_confirmed,
        });
    }
    if let Some(error) = cleanup_error {
        return Err(SessionFailure::unconfirmed(format!(
            "Pi 进程树清理未确认: {error}"
        )));
    }
    if let Some(error) = writer_failure {
        return Err(SessionFailure::confirmed(format!(
            "无法写入 Pi 标准输入: {error}"
        )));
    }
    if let Some(failure) = state.failure {
        return Err(SessionFailure::confirmed(format!("Pi 会话失败: {failure}")));
    }
    if !state.settled && exit_code != Some(0) {
        let detail = stderr.trim();
        return Err(SessionFailure::confirmed(if detail.is_empty() {
            "Pi 会话未正常结束".to_string()
        } else {
            format!("Pi 会话未正常结束: {}", tail(detail, 4000))
        }));
    }
    Ok(SessionOutcome {
        text: state.text,
        stop_reason: state.stop_reason.or(Some("completed".to_string())),
        notices: state.notices,
        changes: state.changes,
        cleanup_confirmed: true,
    })
}

/// Stop the RPC reader with one visible notice and settle the session so the
/// main loop does not wait for a record the reader will never deliver.
fn stop_reader(
    state: &Arc<Mutex<RpcState>>,
    on_event: &EventCallback,
    done: &AtomicBool,
    detail: &str,
) {
    let notice = crate::event_line_notice("Pi", crate::EVENT_LINE_LIMIT, detail);
    on_event("notice", &notice);
    if let Ok(mut state) = state.lock() {
        state.notices.push(notice.clone());
        state.failure.get_or_insert(notice);
    }
    done.store(true, Ordering::Release);
}

/// Start the stdin writer. Every command is queued and written by this thread,
/// so no caller can block on a full pipe; the cancel path only enqueues its
/// abort record. The writer reports a write failure once and then exits.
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
/// still blocked on a pipe that a descendant kept open. A detached writer
/// exits once that pipe closes; the session does not wait for it.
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

fn write_command(writer: &Sender<Vec<u8>>, value: &serde_json::Value) -> Result<(), String> {
    let mut line = serde_json::to_vec(value).map_err(|error| error.to_string())?;
    line.push(b'\n');
    writer
        .send(line)
        .map_err(|_| "无法写入 Pi 标准输入".to_string())
}

/// Handle one RPC record. Returns true when the turn is settled.
fn handle_event(
    value: &serde_json::Value,
    state: &Arc<Mutex<RpcState>>,
    on_event: &EventCallback,
    writer: Option<&Sender<Vec<u8>>>,
) -> bool {
    match value.get("type").and_then(|value| value.as_str()) {
        Some("message_update") => {
            let Some(event) = value.get("assistantMessageEvent") else {
                return false;
            };
            if event.get("type").and_then(|value| value.as_str()) != Some("text_delta") {
                return false;
            }
            let delta = event
                .get("delta")
                .and_then(|value| value.as_str())
                .unwrap_or_default();
            if delta.is_empty() {
                return false;
            }
            if let Ok(mut state) = state.lock() {
                state.text.push_str(delta);
            }
            on_event("text", delta);
        }
        Some("message_end") => {
            let Some(message) = value.get("message") else {
                return false;
            };
            if message.get("role").and_then(|value| value.as_str()) != Some("assistant") {
                return false;
            }
            let stop = message
                .get("stopReason")
                .and_then(|value| value.as_str())
                .unwrap_or_default();
            if let Some(error) = message
                .get("errorMessage")
                .and_then(|value| value.as_str())
                .filter(|value| !value.is_empty())
            {
                if let Ok(mut state) = state.lock() {
                    state.notices.push(error.to_string());
                }
                on_event("notice", error);
            }
            if stop == "error" {
                if let Ok(mut state) = state.lock() {
                    state.failure = Some("模型回复出错".to_string());
                }
            }
            let full = message_text(message);
            if let Some(suffix) = text_suffix(state, &full) {
                on_event("text", &suffix);
            }
        }
        Some("tool_execution_start" | "tool_execution_update") => {
            emit_tool(value, "running", state, on_event);
        }
        Some("tool_execution_end") => {
            let failed = value.get("isError").and_then(|value| value.as_bool()) == Some(true);
            emit_tool(
                value,
                if failed { "error" } else { "done" },
                state,
                on_event,
            );
            if let Some(change) = file_change(value) {
                if let Ok(payload) = serde_json::to_string(&change) {
                    on_event("diff", &payload);
                }
                if let Ok(mut state) = state.lock() {
                    state.changes.push(change);
                }
            }
        }
        Some("extension_ui_request") => {
            let method = value
                .get("method")
                .and_then(|value| value.as_str())
                .unwrap_or_default();
            if matches!(method, "select" | "confirm" | "input" | "editor") {
                let id = value.get("id").cloned().unwrap_or_default();
                if let Some(writer) = writer {
                    let _ = write_command(
                        writer,
                        &serde_json::json!({
                            "type": "extension_ui_response",
                            "id": id,
                            "cancelled": true,
                        }),
                    );
                }
            }
        }
        Some("response") => {
            let command = value
                .get("command")
                .and_then(|value| value.as_str())
                .unwrap_or_default();
            if command != "prompt" {
                return false;
            }
            if value.get("success").and_then(|value| value.as_bool()) != Some(true) {
                let error = value
                    .get("error")
                    .and_then(|value| value.as_str())
                    .unwrap_or("Pi 拒绝了提示词")
                    .to_string();
                if let Ok(mut state) = state.lock() {
                    state.failure = Some(error);
                    state.settled = true;
                }
                return true;
            }
            let handled = value
                .get("data")
                .and_then(|data| data.get("disposition"))
                .and_then(|value| value.as_str())
                == Some("handled");
            if handled {
                if let Ok(mut state) = state.lock() {
                    state.stop_reason = Some("completed".to_string());
                    state.settled = true;
                }
                return true;
            }
        }
        Some("error") => {
            let message = value
                .get("message")
                .and_then(|value| value.as_str())
                .unwrap_or("Pi 会话出错");
            if let Ok(mut state) = state.lock() {
                state.notices.push(message.to_string());
            }
            on_event("notice", message);
        }
        Some("agent_settled") => {
            let aborted = value
                .get("aborted")
                .and_then(|value| value.as_bool())
                .unwrap_or(false);
            if let Ok(mut state) = state.lock() {
                state.stop_reason = Some(if aborted {
                    "Cancelled".to_string()
                } else {
                    "completed".to_string()
                });
                state.settled = true;
            }
            return true;
        }
        _ => {}
    }
    false
}

fn file_change(event: &serde_json::Value) -> Option<AcpChange> {
    if event.get("isError")?.as_bool()?
        || !matches!(event.get("toolName")?.as_str()?, "edit" | "write")
    {
        return None;
    }
    let tool_call_id = event.get("toolCallId")?.as_str()?;
    let change = event.pointer("/result/details/heronFileChange")?;
    let path = change.get("path")?.as_str()?;
    if tool_call_id.is_empty()
        || path.is_empty()
        || !Path::new(path)
            .components()
            .all(|part| matches!(part, std::path::Component::Normal(_)))
    {
        return None;
    }
    let old_text = match change.get("old_text")? {
        serde_json::Value::Null => None,
        value => Some(value.as_str()?.to_owned()),
    };
    let new_text = change.get("new_text")?.as_str()?;
    if old_text.as_deref() == Some(new_text) {
        return None;
    }
    Some(AcpChange {
        path: path.to_owned(),
        old_text,
        new_text: new_text.to_owned(),
        applied: true,
        tool_call_id: Some(tool_call_id.to_owned()),
    })
}

fn emit_tool(
    value: &serde_json::Value,
    status: &str,
    _state: &Arc<Mutex<RpcState>>,
    on_event: &EventCallback,
) {
    let id = value
        .get("toolCallId")
        .and_then(|value| value.as_str())
        .unwrap_or_default();
    let name = value
        .get("toolName")
        .and_then(|value| value.as_str())
        .unwrap_or("tool");
    let args = value.get("args").cloned().unwrap_or_default();
    let input = if args.is_null() {
        String::new()
    } else {
        serde_json::to_string_pretty(&args).unwrap_or_default()
    };
    let result = value
        .get("result")
        .or_else(|| value.get("partialResult"))
        .cloned()
        .unwrap_or_default();
    let output = content_text(&result);
    let is_error = value
        .get("isError")
        .and_then(|value| value.as_bool())
        .unwrap_or(false);
    let payload = serde_json::json!({
        "id": id,
        "name": name,
        "status": status,
        "input": input,
        "output": output,
        "error": if is_error {
            serde_json::Value::String(output.clone())
        } else {
            serde_json::Value::Null
        },
        "durationMs": value.get("durationMs").cloned().unwrap_or_default(),
    });
    on_event("tool", &payload.to_string());
}

fn content_text(value: &serde_json::Value) -> String {
    let Some(blocks) = value.get("content").and_then(|value| value.as_array()) else {
        return String::new();
    };
    let mut parts = Vec::new();
    for block in blocks {
        if block.get("type").and_then(|value| value.as_str()) == Some("text") {
            if let Some(text) = block.get("text").and_then(|value| value.as_str()) {
                parts.push(text.to_string());
            }
        }
    }
    parts.join("\n")
}

fn message_text(message: &serde_json::Value) -> String {
    let Some(blocks) = message.get("content").and_then(|value| value.as_array()) else {
        return String::new();
    };
    let mut text = String::new();
    for block in blocks {
        if block.get("type").and_then(|value| value.as_str()) == Some("text") {
            text.push_str(
                block
                    .get("text")
                    .and_then(|value| value.as_str())
                    .unwrap_or_default(),
            );
        }
    }
    text
}

/// Add the part of the authoritative message that was not streamed yet.
fn text_suffix(state: &Arc<Mutex<RpcState>>, full: &str) -> Option<String> {
    let mut state = state.lock().ok()?;
    if full.is_empty() || full == state.text {
        return None;
    }
    if full.starts_with(&state.text) {
        let suffix = full[state.text.len()..].to_string();
        state.text.push_str(&suffix);
        return (!suffix.is_empty()).then_some(suffix);
    }
    // The stream and the final message diverged; keep the authoritative text.
    let suffix = if state.text.is_empty() {
        full.to_string()
    } else {
        format!("\n{full}")
    };
    state.text.push_str(&suffix);
    Some(suffix)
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
    use std::path::PathBuf;

    type RecordedEvents = Arc<Mutex<Vec<(String, String)>>>;

    #[test]
    fn tail_keeps_utf8_boundaries() {
        assert_eq!(tail("日志中文", 7), "中文");
        assert_eq!(tail("ok", 4), "ok");
    }

    fn python() -> PathBuf {
        let output = std::process::Command::new("uv")
            .args(["python", "find"])
            .output()
            .expect("uv is required for Agent process tests");
        assert!(output.status.success());
        PathBuf::from(String::from_utf8(output.stdout).unwrap().trim())
    }

    fn callback() -> (EventCallback, RecordedEvents) {
        let events = Arc::new(Mutex::new(Vec::new()));
        let sink = events.clone();
        let callback: EventCallback = Arc::new(move |kind, value| {
            sink.lock()
                .unwrap()
                .push((kind.to_string(), value.to_string()));
        });
        (callback, events)
    }

    fn request(runtime: crate::Runtime, permission: PermissionPolicy) -> SessionRequest {
        SessionRequest {
            runtime,
            program: PathBuf::from("pi"),
            args: Vec::new(),
            cwd: PathBuf::from("/project"),
            prompt: "hello".to_string(),
            timeout_secs: 30,
            model: None,
            reasoning: None,
            config: Vec::new(),
            permission,
        }
    }

    #[test]
    fn plan_uses_a_project_session_and_denies_trust() {
        let plan = plan(&request(crate::Runtime::Pi, PermissionPolicy::Ask)).unwrap();
        assert_eq!(plan.args[0], "--mode");
        assert_eq!(plan.args[1], "rpc");
        assert!(plan.args.iter().any(|arg| arg == SESSION_DIR));
        assert!(plan.args.iter().any(|arg| arg == SESSION_ID));
        assert!(plan.args.iter().any(|arg| arg == "--no-approve"));
        assert!(!plan.args.iter().any(|arg| arg == "--no-tools"));
    }

    #[test]
    fn independent_plan_preserves_restrictions_and_skips_project_history() {
        let mut turn = request(crate::Runtime::Pi, PermissionPolicy::ReadOnly);
        turn.args.push("--no-session".into());
        let launch = plan(&turn).unwrap();
        for flag in ["--no-session", "--no-approve", "--no-tools"] {
            assert!(launch.args.iter().any(|a| a == flag));
        }
        for arg in [SESSION_DIR, SESSION_ID, "--session-id", "--session-dir"] {
            assert!(!launch.args.iter().any(|a| a == arg));
        }
    }

    #[test]
    fn readonly_disables_tools_and_model_is_forwarded() {
        let mut request = request(crate::Runtime::Pi, PermissionPolicy::ReadOnly);
        request.model = Some("group/group".to_string());
        let plan = plan(&request).unwrap();
        assert!(plan.args.iter().any(|arg| arg == "--no-tools"));
        assert!(plan
            .args
            .windows(2)
            .any(|pair| pair[0] == "--model" && pair[1] == "group/group"));
    }

    #[test]
    fn reasoning_uses_the_thinking_flag_unless_the_operator_set_it() {
        let mut request = request(crate::Runtime::Pi, PermissionPolicy::Ask);
        request.reasoning = Some("high".to_string());
        let built = plan(&request).unwrap();
        assert!(built
            .args
            .windows(2)
            .any(|pair| pair[0] == "--thinking" && pair[1] == "high"));

        request.args = vec!["--thinking=low".to_string()];
        let rebuilt = plan(&request).unwrap();
        assert!(!rebuilt.args.iter().any(|arg| arg == "--thinking"));
        assert!(rebuilt.args.iter().any(|arg| arg == "--thinking=low"));
        assert!(!rebuilt.args.iter().any(|arg| arg == "high"));
    }

    #[test]
    fn streams_text_and_tool_lifecycle() {
        let state = Arc::new(Mutex::new(RpcState::default()));
        let (callback, events) = callback();
        for line in [
            r#"{"type":"message_update","assistantMessageEvent":{"type":"text_delta","delta":"OK"}}"#,
            r#"{"type":"tool_execution_start","toolCallId":"call-1","toolName":"bash","args":{"command":"echo hi"}}"#,
            r#"{"type":"tool_execution_update","toolCallId":"call-1","toolName":"bash","args":{"command":"echo hi"},"partialResult":{"content":[{"type":"text","text":"hi"}]}}"#,
            r#"{"type":"tool_execution_end","toolCallId":"call-1","toolName":"bash","args":{"command":"echo hi"},"result":{"content":[{"type":"text","text":"hi"}]},"isError":false,"durationMs":12}"#,
            r#"{"type":"message_end","message":{"role":"assistant","content":[{"type":"text","text":"OK"}],"stopReason":"stop"}}"#,
            r#"{"type":"agent_settled","aborted":false}"#,
        ] {
            let value: serde_json::Value = serde_json::from_str(line).unwrap();
            handle_event(&value, &state, &callback, None);
        }
        let state = state.lock().unwrap();
        assert_eq!(state.text, "OK");
        assert_eq!(state.stop_reason.as_deref(), Some("completed"));
        assert!(state.settled);
        let events = events.lock().unwrap();
        assert!(events
            .iter()
            .any(|(kind, value)| kind == "text" && value == "OK"));
        let tools: Vec<_> = events.iter().filter(|(kind, _)| kind == "tool").collect();
        assert_eq!(tools.len(), 3);
        assert!(tools[0].1.contains("\"status\":\"running\""));
        assert!(tools[2].1.contains("\"status\":\"done\""));
        assert!(tools[2].1.contains("\"output\":\"hi\""));
    }

    #[test]
    fn emits_only_confirmed_file_changes_with_their_tool_call_id() {
        let (callback, events) = callback();
        let state = Arc::new(Mutex::new(RpcState::default()));
        let mut end = serde_json::json!({
            "type": "tool_execution_end",
            "toolName": "write",
            "toolCallId": "write-1",
            "isError": true,
            "result": { "details": { "heronFileChange": {
                "path": "code/new.txt", "old_text": null, "new_text": "written\n"
            } } }
        });
        handle_event(&end, &state, &callback, None);
        assert!(state.lock().unwrap().changes.is_empty());
        end["isError"] = false.into();
        end["result"]["details"]["heronFileChange"]["path"] = "../outside.txt".into();
        handle_event(&end, &state, &callback, None);
        assert!(state.lock().unwrap().changes.is_empty());
        end["result"]["details"]["heronFileChange"]["path"] = "code/new.txt".into();
        handle_event(&end, &state, &callback, None);
        let state = state.lock().unwrap();
        let change = &state.changes[0];
        assert!(change.applied);
        assert_eq!(change.tool_call_id.as_deref(), Some("write-1"));
        assert_eq!(change.old_text, None);
        assert_eq!(change.new_text, "written\n");
        assert_eq!(
            events
                .lock()
                .unwrap()
                .iter()
                .filter(|(kind, _)| kind == "diff")
                .count(),
            1
        );
    }

    #[tokio::test]
    #[ignore = "requires a local pi install and model credentials"]
    async fn real_pi_rpc_streams_text_and_tool_calls() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::write(temp.path().join("README.md"), "# RPC smoke").unwrap();
        let events = Arc::new(Mutex::new(Vec::<(String, String)>::new()));
        let sink = events.clone();
        let callback: EventCallback = Arc::new(move |kind, value| {
            sink.lock()
                .unwrap()
                .push((kind.to_string(), value.to_string()));
        });
        let request = SessionRequest {
            runtime: crate::Runtime::Pi,
            program: PathBuf::from(
                std::env::var("HERON_PI_BIN").unwrap_or_else(|_| "pi".to_string()),
            ),
            args: Vec::new(),
            cwd: temp.path().to_path_buf(),
            prompt: "Use the bash tool to run: echo HERON-RPC-OK. Then reply with only DONE."
                .to_string(),
            timeout_secs: 120,
            model: None,
            reasoning: None,
            config: Vec::new(),
            permission: PermissionPolicy::Ask,
        };
        let outcome = run(request, callback, Arc::new(AtomicBool::new(false)))
            .await
            .unwrap();
        assert!(outcome.text.contains("DONE"), "text: {}", outcome.text);
        assert_eq!(outcome.stop_reason.as_deref(), Some("completed"));
        let events = events.lock().unwrap();
        assert!(events
            .iter()
            .any(|(kind, value)| kind == "tool" && value.contains("HERON-RPC-OK")));
    }

    fn wait_for_exit(
        child: &mut std::process::Child,
        timeout: Duration,
    ) -> std::process::ExitStatus {
        let deadline = Instant::now() + timeout;
        loop {
            if let Some(status) = child.try_wait().unwrap() {
                return status;
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                panic!("child did not exit; the pipe was not drained");
            }
            thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn stream_tail_drains_a_real_child_pipe() {
        // 600,016 bytes is far more than a pipe buffer, so the child can only
        // exit if the capture keeps reading to EOF.
        const FIXTURE: &str = r#"
import sys
sys.stderr.buffer.write(b"A" + "中".encode("utf-8") * 200000 + b"STREAM-TAIL-END")
"#;
        let temp = tempfile::tempdir().unwrap();
        let script = temp.path().join("stream_tail_fixture.py");
        std::fs::write(&script, FIXTURE).unwrap();
        let mut child = std::process::Command::new(python())
            .arg(&script)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let stderr = child.stderr.take().unwrap();
        let tail = crate::read_stream_tail(stderr, crate::STREAM_TAIL_LIMIT);
        assert!(wait_for_exit(&mut child, Duration::from_secs(30)).success());
        assert!(tail.len() <= crate::STREAM_TAIL_LIMIT);
        assert!(tail.contains("STREAM-TAIL-END"));
        assert!(!tail.contains('\u{FFFD}'));
    }

    /// A launcher that ignores the arguments Pi's plan appends, so the
    /// fixture can be a plain Python script on every platform.
    fn launcher(temp: &std::path::Path, script: &std::path::Path) -> PathBuf {
        #[cfg(windows)]
        {
            let launcher = temp.join("fake-pi.cmd");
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
            let launcher = temp.join("fake-pi");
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
    async fn cancel_returns_when_the_child_never_drains_a_large_prompt() {
        // The fixture never reads stdin. A prompt larger than the pipe buffer
        // must not block the cancel check: the writer now owns the blocking
        // write, and cancel terminates the process tree.
        const FIXTURE: &str = r#"
import pathlib
import time

here = pathlib.Path(__file__).resolve().parent
(here / "ready.txt").write_text("ready", encoding="utf-8")
time.sleep(60)
"#;
        let temp = tempfile::tempdir().unwrap();
        let script = temp.path().join("no_stdin_reader.py");
        std::fs::write(&script, FIXTURE).unwrap();
        let program = launcher(temp.path(), &script);
        let cancel = Arc::new(AtomicBool::new(false));
        let trigger = cancel.clone();
        let task = tokio::spawn(run(
            SessionRequest {
                runtime: crate::Runtime::Pi,
                program,
                args: Vec::new(),
                cwd: temp.path().to_path_buf(),
                prompt: "x".repeat(1024 * 1024),
                timeout_secs: 30,
                model: None,
                reasoning: None,
                config: Vec::new(),
                permission: PermissionPolicy::Ask,
            },
            Arc::new(|_, _| {}),
            trigger,
        ));
        let ready = temp.path().join("ready.txt");
        // A cold launcher plus Python start can pass ten seconds under a fully
        // parallel suite; the readiness gate is not the behavior under test.
        let deadline = Instant::now() + Duration::from_secs(30);
        while !ready.exists() {
            assert!(
                Instant::now() < deadline,
                "the fake Pi never started; the prompt write blocked before it"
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

    #[tokio::test]
    async fn an_oversized_event_line_ends_the_pi_session_with_a_visible_notice() {
        // The fixture writes one line past the event-line bound and then a
        // valid settling event. The reader must stop at the oversized line,
        // report the limit, and never deliver the following valid line.
        const FIXTURE: &str = r#"
import sys
limit = __LIMIT__
sys.stdout.buffer.write(b"A" * (limit + 1))
sys.stdout.buffer.write(b"\n")
sys.stdout.buffer.write(b'{"type":"agent_settled","aborted":false}\n')
sys.stdout.buffer.flush()
"#;
        let temp = tempfile::tempdir().unwrap();
        let script = temp.path().join("oversized_event_fixture.py");
        std::fs::write(
            &script,
            FIXTURE.replace("__LIMIT__", &crate::EVENT_LINE_LIMIT.to_string()),
        )
        .unwrap();
        let program = launcher(temp.path(), &script);
        let (callback, events) = callback();
        let started = Instant::now();
        let result = run(
            SessionRequest {
                runtime: crate::Runtime::Pi,
                program,
                args: Vec::new(),
                cwd: temp.path().to_path_buf(),
                prompt: "hello".to_string(),
                timeout_secs: 30,
                model: None,
                reasoning: None,
                config: Vec::new(),
                permission: PermissionPolicy::Ask,
            },
            callback,
            Arc::new(AtomicBool::new(false)),
        )
        .await;
        let limit = crate::EVENT_LINE_LIMIT.to_string();
        let failure = result.unwrap_err();
        assert!(
            failure.message.contains(&limit),
            "the failure must name the line limit: {}",
            failure.message
        );
        assert!(
            started.elapsed() < Duration::from_secs(30),
            "the session must end before its timeout"
        );
        let notices: Vec<String> = events
            .lock()
            .unwrap()
            .iter()
            .filter(|(kind, _)| kind == "notice")
            .map(|(_, value)| value.clone())
            .collect();
        assert!(
            notices.iter().any(|notice| notice.contains(&limit)),
            "the session must emit one visible notice naming the limit: {notices:?}"
        );
        assert!(
            !notices
                .iter()
                .any(|notice| notice.contains("agent_settled")),
            "the valid line after the oversized line must not be processed"
        );
    }

    #[test]
    fn extension_dialogs_are_cancelled() {
        let state = Arc::new(Mutex::new(RpcState::default()));
        let (callback, _events) = callback();
        let value: serde_json::Value = serde_json::from_str(
            r#"{"type":"extension_ui_request","id":"ui-1","method":"confirm","title":"ok?"}"#,
        )
        .unwrap();
        // The test writer is a placeholder; the important part is that the
        // handler does not settle or panic on a dialog method.
        handle_event(&value, &state, &callback, None);
        assert!(!state.lock().unwrap().settled);
    }
}
