use std::collections::{HashMap, HashSet};
use std::io::{BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use heron_process::ContainedChild;

use crate::launch::agent_command;
use crate::runtime_defs::{LaunchPlan, StreamFormat};
use crate::session::{SessionFailure, SessionOutcome, SessionRequest};
use crate::EventCallback;

static CLAUDE_CAPABILITIES: OnceLock<Mutex<HashMap<PathBuf, bool>>> = OnceLock::new();

#[derive(Default, Clone)]
struct CodexState {
    text: String,
    notices: Vec<String>,
    stop_reason: Option<String>,
    failure: Option<String>,
    tool_items: HashSet<String>,
    claude_message_len: usize,
}

pub async fn run(
    request: SessionRequest,
    on_event: EventCallback,
    cancel: Arc<AtomicBool>,
) -> Result<SessionOutcome, SessionFailure> {
    if request.prompt.trim().is_empty() {
        return Err(SessionFailure::confirmed("提示词不能为空"));
    }
    let label = request.runtime.def().name;
    tokio::task::spawn_blocking(move || run_blocking(request, on_event, cancel))
        .await
        .map_err(|error| SessionFailure::task_join_failure(label, error))?
}

fn run_blocking(
    request: SessionRequest,
    on_event: EventCallback,
    cancel: Arc<AtomicBool>,
) -> Result<SessionOutcome, SessionFailure> {
    let definition = request.runtime.def();
    if !matches!(
        definition.stream,
        StreamFormat::Codex | StreamFormat::Claude
    ) {
        return Err(SessionFailure::confirmed(format!(
            "运行时 {} 不是本地流",
            definition.id
        )));
    }
    let plan = (definition.build)(&request).map_err(SessionFailure::confirmed)?;
    let mut command =
        agent_command(&plan.program, &plan.args).map_err(SessionFailure::confirmed)?;
    command
        .current_dir(&request.cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = ContainedChild::spawn(&mut command)
        .map_err(|error| SessionFailure::confirmed(format!("无法启动 Agent: {error}")))?;

    let mut stdin = child
        .take_stdin()
        .ok_or_else(|| SessionFailure::unconfirmed("无法写入 Agent 标准输入"))?;
    let prompt = request.prompt.clone();
    let writer = thread::spawn(move || {
        let _ = stdin.write_all(prompt.as_bytes());
    });

    let state = Arc::new(Mutex::new(CodexState::default()));
    let reader_state = state.clone();
    let reader_events = on_event.clone();
    let runtime = request.runtime;
    let stream = runtime.def().stream;
    let runtime_name = runtime.def().name;
    let reader_failed = Arc::new(AtomicBool::new(false));
    let reader_failed_flag = reader_failed.clone();
    let stdout = child
        .take_stdout()
        .ok_or_else(|| SessionFailure::unconfirmed("无法读取 Agent 标准输出"))?;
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
                        &reader_failed_flag,
                        runtime_name,
                        "事件行超过上限",
                    );
                    break;
                }
                crate::EventLine::Failed(error) => {
                    stop_reader(
                        &reader_state,
                        &reader_events,
                        &reader_failed_flag,
                        runtime_name,
                        &format!("读取失败: {error}"),
                    );
                    break;
                }
            };
            let Ok(line) = String::from_utf8(bytes) else {
                stop_reader(
                    &reader_state,
                    &reader_events,
                    &reader_failed_flag,
                    runtime_name,
                    "事件行不是有效的 UTF-8",
                );
                break;
            };
            if line.trim().is_empty() {
                continue;
            }
            let parsed = match stream {
                StreamFormat::Claude => handle_claude_line(&line, &reader_state, &reader_events),
                _ => handle_line(&line, &reader_state, &reader_events),
            };
            if let Err(error) = parsed {
                reader_events("notice", &format!("Agent 事件解析失败: {error}"));
            }
        }
    });

    let stderr_pipe = child
        .take_stderr()
        .ok_or_else(|| SessionFailure::unconfirmed("无法读取 Agent 标准错误"))?;
    let stderr_handle =
        thread::spawn(move || crate::read_stream_tail(stderr_pipe, crate::STREAM_TAIL_LIMIT));

    let deadline = Instant::now() + Duration::from_secs(request.timeout_secs.max(1));
    let mut cancelled = false;
    let mut timed_out = false;
    let (exit_code, cleanup_error) = loop {
        if cancel.load(Ordering::Relaxed) {
            cancelled = true;
            break (None, child.terminate().err());
        }
        if reader_failed.load(Ordering::Acquire) {
            // The reader stopped at an oversized or unreadable line; end the
            // session now instead of waiting for the timeout.
            break (None, child.terminate().err());
        }
        if let Some(status) = child
            .try_wait()
            .map_err(|error| SessionFailure::unconfirmed(error.to_string()))?
        {
            break (status.code(), child.cleanup_after_exit().err());
        }
        if Instant::now() >= deadline {
            timed_out = true;
            break (None, child.terminate().err());
        }
        thread::sleep(Duration::from_millis(50));
    };
    if cleanup_error.is_some() {
        // Closing the containment is the last-resort kill-on-close path. It
        // also closes descendant-held pipes so these joins cannot wait forever.
        drop(child);
    }
    let _ = writer.join();
    let _ = reader.join();
    let stderr = stderr_handle.join().unwrap_or_default();

    let cleanup_confirmed = cleanup_error.is_none();
    if timed_out {
        let detail = cleanup_error
            .as_ref()
            .map(|error| format!("；进程树清理未确认: {error}"))
            .unwrap_or_default();
        let message = format!(
            "{} 会话超过 {} 秒{detail}",
            definition.name, request.timeout_secs
        );
        return Err(if cleanup_confirmed {
            SessionFailure::confirmed(message)
        } else {
            SessionFailure::unconfirmed(message)
        });
    }
    let mut state = match state.lock() {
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
        state.stop_reason = Some("Cancelled".to_string());
        if let Some(error) = cleanup_error {
            let notice = format!("Agent 进程树清理未确认: {error}");
            state.notices.push(notice.clone());
            on_event("notice", &notice);
        }
        let mut outcome = outcome(state);
        outcome.cleanup_confirmed = cleanup_confirmed;
        return Ok(outcome);
    }
    if let Some(error) = cleanup_error {
        return Err(SessionFailure::unconfirmed(format!(
            "Agent 进程树清理未确认: {error}"
        )));
    }
    if let Some(failure) = state.failure.take() {
        return Err(SessionFailure::confirmed(format!(
            "{} 会话失败: {failure}",
            definition.name
        )));
    }
    if exit_code != Some(0) || state.stop_reason.is_none() {
        let detail = stderr.trim();
        return Err(SessionFailure::confirmed(if detail.is_empty() {
            "Agent 会话未正常结束".to_string()
        } else {
            format!("Agent 会话未正常结束: {}", tail(detail, 4000))
        }));
    }
    Ok(outcome(state))
}

/// Stop the stdout event reader with one visible notice and signal the main
/// loop so the child is terminated instead of waiting for the timeout.
fn stop_reader(
    state: &Arc<Mutex<CodexState>>,
    on_event: &EventCallback,
    failed: &AtomicBool,
    runtime: &str,
    detail: &str,
) {
    let notice = crate::event_line_notice(runtime, crate::EVENT_LINE_LIMIT, detail);
    on_event("notice", &notice);
    if let Ok(mut state) = state.lock() {
        state.notices.push(notice.clone());
        state.failure.get_or_insert(notice);
    }
    failed.store(true, Ordering::Release);
}

pub(crate) fn codex_plan(request: &SessionRequest) -> Result<LaunchPlan, String> {
    Ok(LaunchPlan {
        program: request.program.clone(),
        args: codex_args(request),
    })
}

pub(crate) fn claude_plan(request: &SessionRequest) -> Result<LaunchPlan, String> {
    let partial = claude_supports_partial(&request.program);
    Ok(LaunchPlan {
        program: request.program.clone(),
        args: claude_args(request, partial),
    })
}

fn claude_args(request: &SessionRequest, claude_partial: bool) -> Vec<String> {
    let mut args = vec![
        "-p".into(),
        "--output-format".into(),
        "stream-json".into(),
        "--verbose".into(),
    ];
    if claude_partial {
        args.push("--include-partial-messages".into());
    }
    args.extend(request.args.iter().cloned());
    if let Some(model) = request.model.as_deref() {
        if !has_flag(&args, "--model") {
            args.push("--model".into());
            args.push(model.to_string());
        }
    }
    if request.permission != crate::PermissionPolicy::Ask {
        // The permission policy is Heron's guarantee, so an operator-provided
        // `--permission-mode` must not override it with an earlier value.
        remove_flag(&mut args, "--permission-mode");
        let mode = match request.permission {
            crate::PermissionPolicy::Auto => "acceptEdits",
            crate::PermissionPolicy::ReadOnly => "plan",
            crate::PermissionPolicy::Ask => unreachable!("handled above"),
        };
        args.push("--permission-mode".into());
        args.push(mode.to_string());
    }
    args
}

/// Remove `flag` and, when it is written as a separate token, the value that
/// follows it. `--flag=value` is removed as one token. Used to make Heron's
/// permission policy the only value on the final command line.
fn remove_flag(args: &mut Vec<String>, flag: &str) {
    let with_value = format!("{flag}=");
    let mut index = 0;
    while index < args.len() {
        if args[index] == flag {
            args.remove(index);
            if index < args.len() && !args[index].starts_with('-') {
                args.remove(index);
            }
        } else if args[index].starts_with(&with_value) {
            args.remove(index);
        } else {
            index += 1;
        }
    }
}

/// True when the operator already passed `flag`, either alone or as
/// `--flag=value`.
pub(crate) fn has_flag(args: &[String], flag: &str) -> bool {
    let with_value = format!("{flag}=");
    args.iter()
        .any(|arg| arg == flag || arg.starts_with(&with_value))
}

/// True when the operator already configured the same Codex config key,
/// either as `key=value` in one argument or as `-c key ...`.
fn has_config_key(args: &[String], key: &str) -> bool {
    args.iter()
        .any(|arg| arg == key || arg.starts_with(&format!("{key}=")))
}

fn claude_supports_partial(program: &Path) -> bool {
    let cache = CLAUDE_CAPABILITIES.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(supported) = cache
        .lock()
        .ok()
        .and_then(|cache| cache.get(program).copied())
    {
        return supported;
    }
    let supported = probe_claude_partial(program, CLAUDE_PROBE_TIMEOUT);
    if let Ok(mut cache) = cache.lock() {
        cache.insert(program.to_path_buf(), supported);
    }
    supported
}

/// Deadline for the Claude capability probe. The probe runs the operator's
/// configured program, which can be a wrapper that waits on a lock, a license
/// service, or a network update check; it must never hold the session path
/// open. A timeout, spawn failure, or read error is cached as "unsupported".
#[cfg(not(test))]
const CLAUDE_PROBE_TIMEOUT: Duration = Duration::from_secs(10);
// The unit tests would otherwise wait the full production deadline. It stays
// well above a cold `cmd.exe` + Python start (measured up to ~1 s under load)
// so tests that need a normal probe answer are not racing process startup,
// while the timeout tests run their own explicit short deadline.
#[cfg(test)]
const CLAUDE_PROBE_TIMEOUT: Duration = Duration::from_secs(3);

/// How long the probe waits for its reader threads after the process is gone.
/// A descendant that inherited stdout or stderr can keep the pipes open, and
/// the probe must not wait for it.
const PROBE_READER_GRACE: Duration = Duration::from_millis(500);

enum ProbeStream {
    Stdout,
    Stderr,
}

type ProbeCapture = Result<Vec<u8>, String>;

/// Run `program -p --help` under containment with a short deadline and a
/// bounded capture. The program never starts outside a containment boundary,
/// cancellation is not involved, and a wrapper that hangs or floods output is
/// reported as unsupported instead of blocking the session.
fn probe_claude_partial(program: &Path, timeout: Duration) -> bool {
    let Ok(mut command) = agent_command(program, &["-p".to_string(), "--help".to_string()]) else {
        return false;
    };
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let Ok(mut child) = ContainedChild::spawn(&mut command) else {
        return false;
    };
    let (Some(stdout), Some(stderr)) = (child.take_stdout(), child.take_stderr()) else {
        let _ = child.terminate();
        return false;
    };
    let (sender, receiver) = mpsc::channel();
    let stdout_sender = sender.clone();
    thread::spawn(move || {
        let capture = crate::read_stream_data(stdout, crate::STREAM_TAIL_LIMIT);
        let _ = stdout_sender.send((ProbeStream::Stdout, capture));
    });
    let stderr_sender = sender.clone();
    thread::spawn(move || {
        let capture = crate::read_stream_data(stderr, crate::STREAM_TAIL_LIMIT);
        let _ = stderr_sender.send((ProbeStream::Stderr, capture));
    });
    drop(sender);

    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(20)),
            // Timeout or wait failure: stop the tree and treat the probe as
            // unsupported. The capture threads detach if a descendant keeps a
            // pipe open past the grace.
            _ => {
                let _ = child.terminate();
                let _ = collect_probe_capture(&receiver, PROBE_READER_GRACE);
                return false;
            }
        }
    }
    let (stdout, stderr) = collect_probe_capture(&receiver, PROBE_READER_GRACE);
    // The direct child exited, but a wrapper may have left descendants; the
    // session will not own this tree, so settle it here.
    let _ = child.cleanup_after_exit();
    let supports = |capture: Option<ProbeCapture>| {
        capture.and_then(Result::ok).is_some_and(|bytes| {
            String::from_utf8_lossy(&bytes).contains("--include-partial-messages")
        })
    };
    supports(stdout) || supports(stderr)
}

/// Collect the bounded probe captures with a grace, so a pipe that a
/// descendant keeps open cannot block the probe behind a join.
fn collect_probe_capture(
    receiver: &Receiver<(ProbeStream, ProbeCapture)>,
    grace: Duration,
) -> (Option<ProbeCapture>, Option<ProbeCapture>) {
    let mut stdout = None;
    let mut stderr = None;
    let mut received = 0;
    let deadline = Instant::now() + grace;
    while received < 2 {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            break;
        }
        match receiver.recv_timeout(remaining) {
            Ok((ProbeStream::Stdout, capture)) => {
                stdout = Some(capture);
                received += 1;
            }
            Ok((ProbeStream::Stderr, capture)) => {
                stderr = Some(capture);
                received += 1;
            }
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => break,
        }
    }
    (stdout, stderr)
}

fn codex_args(request: &SessionRequest) -> Vec<String> {
    let mut args = vec![
        "exec".to_string(),
        "--json".to_string(),
        "--skip-git-repo-check".to_string(),
        "-C".to_string(),
        request.cwd.display().to_string(),
    ];
    args.extend(request.args.iter().cloned());
    // The settings permission policy is Heron's guarantee. Drop an
    // operator-saved `--sandbox` and append the policy value, so the same
    // selector has the same precedence on every runtime.
    remove_flag(&mut args, "--sandbox");
    args.push("--sandbox".to_string());
    args.push(request.permission.sandbox().to_string());
    if let Some(model) = request.model.as_deref() {
        if !has_flag(&args, "--model") {
            args.push("--model".to_string());
            args.push(model.to_string());
        }
    }
    if let Some(reasoning) = request.reasoning.as_deref() {
        let safe = reasoning
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_');
        if safe && !has_config_key(&args, "model_reasoning_effort") {
            args.push("-c".to_string());
            args.push(format!("model_reasoning_effort=\"{reasoning}\""));
        }
    }
    args.push("-".to_string());
    args
}

fn handle_claude_line(
    line: &str,
    state: &Arc<Mutex<CodexState>>,
    on_event: &EventCallback,
) -> Result<(), String> {
    let value: serde_json::Value = serde_json::from_str(line).map_err(|error| error.to_string())?;
    match value.get("type").and_then(|value| value.as_str()) {
        Some("stream_event") => {
            let Some(event) = value.get("event") else {
                return Ok(());
            };
            match event.get("type").and_then(|value| value.as_str()) {
                Some("message_start") => {
                    if let Ok(mut state) = state.lock() {
                        state.claude_message_len = 0;
                    }
                }
                Some("content_block_delta") => {
                    let Some(delta) = event.get("delta") else {
                        return Ok(());
                    };
                    if delta.get("type").and_then(|value| value.as_str()) != Some("text_delta") {
                        return Ok(());
                    }
                    let text = delta
                        .get("text")
                        .and_then(|value| value.as_str())
                        .unwrap_or_default();
                    if text.is_empty() {
                        return Ok(());
                    }
                    let rendered = {
                        let mut state = state.lock().map_err(|_| "状态锁已损坏")?;
                        let boundary = state.claude_message_len == 0
                            && !state.text.is_empty()
                            && !state.text.ends_with('\n')
                            && !text.starts_with('\n');
                        let rendered = if boundary {
                            format!("\n{text}")
                        } else {
                            text.to_string()
                        };
                        state.text.push_str(&rendered);
                        state.claude_message_len += text.len();
                        rendered
                    };
                    on_event("text", &rendered);
                }
                _ => {}
            }
        }
        Some("assistant") => {
            if let Some(blocks) = value.pointer("/message/content").and_then(|v| v.as_array()) {
                let mut full_text = String::new();
                let mut tools = Vec::new();
                for block in blocks {
                    match block.get("type").and_then(|v| v.as_str()) {
                        Some("text") => {
                            full_text.push_str(
                                block
                                    .get("text")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or_default(),
                            );
                        }
                        Some("tool_use") => {
                            let name = block.get("name").and_then(|v| v.as_str()).unwrap_or("tool");
                            tools.push(format!("agent 请求执行工具调用（{name}）"));
                        }
                        _ => {}
                    }
                }
                let (text, notices) = {
                    let mut state = state.lock().map_err(|_| "状态锁已损坏")?;
                    let streamed = state.claude_message_len;
                    let suffix = if full_text.len() > streamed {
                        full_text.get(streamed..).unwrap_or_default().to_string()
                    } else {
                        String::new()
                    };
                    let rendered = if !suffix.is_empty() {
                        let boundary = streamed == 0
                            && !state.text.is_empty()
                            && !state.text.ends_with('\n')
                            && !suffix.starts_with('\n');
                        let rendered = if boundary {
                            format!("\n{suffix}")
                        } else {
                            suffix
                        };
                        state.text.push_str(&rendered);
                        rendered
                    } else {
                        String::new()
                    };
                    state.claude_message_len = 0;
                    state.notices.extend(tools.iter().cloned());
                    (rendered, tools)
                };
                if !text.is_empty() {
                    on_event("text", &text);
                }
                for notice in notices {
                    on_event("notice", &notice);
                }
            }
        }
        Some("result") => {
            let failed = value
                .get("is_error")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let message = value
                .get("result")
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            if let Ok(mut state) = state.lock() {
                if failed {
                    state.failure = Some(message.to_string());
                } else {
                    if state.text.is_empty() && !message.is_empty() {
                        state.text = message.to_string();
                    }
                    state.stop_reason = Some("completed".to_string());
                }
            }
        }
        _ => {}
    }
    Ok(())
}

fn handle_line(
    line: &str,
    state: &Arc<Mutex<CodexState>>,
    on_event: &EventCallback,
) -> Result<(), String> {
    let value: serde_json::Value =
        serde_json::from_str(line).map_err(|error| format!("invalid JSON: {error}"))?;
    match value.get("type").and_then(|value| value.as_str()) {
        Some("item.completed") => {
            let Some(item) = value.get("item") else {
                return Ok(());
            };
            match item.get("type").and_then(|value| value.as_str()) {
                Some("agent_message") => {
                    let text = item
                        .get("text")
                        .and_then(|value| value.as_str())
                        .unwrap_or_default();
                    if text.is_empty() {
                        return Ok(());
                    }
                    let delta = {
                        let mut state = state.lock().map_err(|_| "状态锁已损坏")?;
                        let boundary = !state.text.is_empty()
                            && !state.text.ends_with('\n')
                            && !text.starts_with('\n');
                        let delta = if boundary {
                            format!("\n{text}")
                        } else {
                            text.to_string()
                        };
                        state.text.push_str(&delta);
                        delta
                    };
                    on_event("text", &delta);
                }
                Some("error") => {
                    let message = item
                        .get("message")
                        .and_then(|value| value.as_str())
                        .unwrap_or_default();
                    if message.is_empty() {
                        return Ok(());
                    }
                    if let Ok(mut state) = state.lock() {
                        state.notices.push(message.to_string());
                    }
                    on_event("notice", message);
                }
                Some(kind) if kind != "reasoning" && kind != "user_message" => {
                    let id = item
                        .get("id")
                        .and_then(|value| value.as_str())
                        .unwrap_or(kind)
                        .to_string();
                    let first = state
                        .lock()
                        .map(|mut state| state.tool_items.insert(id))
                        .unwrap_or(false);
                    if first {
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
        Some("turn.completed") => {
            if let Ok(mut state) = state.lock() {
                state.stop_reason = Some("completed".to_string());
            }
        }
        Some("turn.failed") => {
            let message = value
                .get("error")
                .and_then(|error| error.get("message"))
                .and_then(|value| value.as_str())
                .or_else(|| value.get("message").and_then(|value| value.as_str()))
                .unwrap_or("turn failed")
                .to_string();
            if let Ok(mut state) = state.lock() {
                state.stop_reason = Some("failed".to_string());
                state.failure = Some(message);
            }
        }
        _ => {}
    }
    Ok(())
}

fn outcome(state: CodexState) -> SessionOutcome {
    SessionOutcome {
        text: state.text,
        stop_reason: state.stop_reason,
        notices: state.notices,
        changes: Vec::new(),
        cleanup_confirmed: true,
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
    use std::path::PathBuf;
    use std::process::Command;

    fn state() -> Arc<Mutex<CodexState>> {
        Arc::new(Mutex::new(CodexState::default()))
    }

    fn python() -> PathBuf {
        let output = Command::new("uv")
            .args(["python", "find"])
            .output()
            .expect("uv is required for Agent process tests");
        assert!(output.status.success());
        PathBuf::from(String::from_utf8(output.stdout).unwrap().trim())
    }

    fn wait_for_pid(path: &PathBuf) -> u32 {
        // A cold, fully parallel suite can delay the launcher's Python start
        // past ten seconds. The wait is a readiness gate, not the behavior
        // under test, and the longer deadline only costs time when the setup
        // has actually failed.
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            if let Ok(text) = std::fs::read_to_string(path) {
                if let Ok(pid) = text.trim().parse() {
                    return pid;
                }
            }
            assert!(
                Instant::now() < deadline,
                "timed out waiting for descendant pid at {}",
                path.display()
            );
            thread::sleep(Duration::from_millis(20));
        }
    }

    fn assert_process_gone(pid: u32) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while process_alive(pid) {
            assert!(
                Instant::now() < deadline,
                "descendant process {pid} survived Agent cleanup"
            );
            thread::sleep(Duration::from_millis(20));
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

    fn descendant_request(temp: &std::path::Path, timeout_secs: u64) -> SessionRequest {
        let script = temp.join("fake_agent_with_descendant.py");
        std::fs::write(
            &script,
            include_str!("../tests/fixtures/fake_agent_with_descendant.py"),
        )
        .unwrap();
        let pid_file = temp.join("descendant.pid");
        #[cfg(windows)]
        let (program, args) = {
            let launcher = temp.join("fake-agent.cmd");
            std::fs::write(
                &launcher,
                format!(
                    "@echo off\r\n\"{}\" \"{}\" \"{}\"\r\n",
                    python().display(),
                    script.display(),
                    pid_file.display()
                ),
            )
            .unwrap();
            (launcher, Vec::new())
        };
        #[cfg(not(windows))]
        let (program, args) = {
            use std::os::unix::fs::PermissionsExt;
            // The Codex plan appends its own arguments, so a direct Python
            // program would treat `exec` as the script path. A launcher that
            // ignores its arguments mirrors the `.cmd` case on Windows.
            let launcher = temp.join("fake-agent");
            std::fs::write(
                &launcher,
                format!(
                    "#!/bin/sh\nexec \"{}\" \"{}\" \"{}\"\n",
                    python().display(),
                    script.display(),
                    pid_file.display()
                ),
            )
            .unwrap();
            let mut permissions = std::fs::metadata(&launcher).unwrap().permissions();
            permissions.set_mode(0o755);
            std::fs::set_permissions(&launcher, permissions).unwrap();
            (launcher, Vec::new())
        };
        SessionRequest {
            runtime: crate::Runtime::Codex,
            program,
            args,
            cwd: temp.to_path_buf(),
            prompt: "wait".to_string(),
            timeout_secs,
            model: None,
            reasoning: None,
            config: Vec::new(),
            permission: crate::PermissionPolicy::Ask,
        }
    }

    #[test]
    fn tail_keeps_utf8_boundaries() {
        assert_eq!(tail("日志中文", 7), "中文");
        assert_eq!(tail("ok", 4), "ok");
    }

    #[test]
    fn parses_real_codex_events() {
        let state = state();
        let events = Arc::new(Mutex::new(Vec::<String>::new()));
        let sink = events.clone();
        let callback: EventCallback = Arc::new(move |kind, value| {
            sink.lock().unwrap().push(format!("{kind}:{value}"));
        });
        for line in include_str!("../tests/fixtures/codex_events.jsonl").lines() {
            handle_line(line, &state, &callback).unwrap();
        }
        let state = state.lock().unwrap();
        assert_eq!(state.text, "OK");
        assert_eq!(state.stop_reason.as_deref(), Some("completed"));
        assert!(state
            .notices
            .iter()
            .any(|notice| notice.contains("ignoring")));
        let events = events.lock().unwrap();
        assert!(events.iter().any(|event| event == "text:OK"));
        assert!(events
            .iter()
            .any(|event| event.starts_with("notice:Codex is ignoring")));
    }

    #[test]
    fn ignores_user_message_items() {
        let state = state();
        let events = Arc::new(Mutex::new(Vec::<String>::new()));
        let sink = events.clone();
        let callback: EventCallback = Arc::new(move |kind, value| {
            sink.lock().unwrap().push(format!("{kind}:{value}"));
        });
        handle_line(
            r#"{"type":"item.completed","item":{"id":"item_0","type":"user_message"}}"#,
            &state,
            &callback,
        )
        .unwrap();
        assert!(state.lock().unwrap().notices.is_empty());
        assert!(events.lock().unwrap().is_empty());
    }

    #[test]
    fn builds_codex_arguments_with_the_prompt_on_stdin() {
        let request = SessionRequest {
            runtime: crate::Runtime::Codex,
            program: PathBuf::from("codex.exe"),
            args: vec!["--model".to_string(), "test".to_string()],
            cwd: PathBuf::from(r"C:\project"),
            prompt: "hello".to_string(),
            timeout_secs: 30,
            model: None,
            reasoning: None,
            config: Vec::new(),

            permission: crate::PermissionPolicy::Ask,
        };
        assert_eq!(
            codex_args(&request),
            vec![
                "exec",
                "--json",
                "--skip-git-repo-check",
                "-C",
                r"C:\project",
                "--model",
                "test",
                "--sandbox",
                "workspace-write",
                "-",
            ]
        );
    }

    #[test]
    fn parses_claude_events() {
        let state = state();
        let events = Arc::new(Mutex::new(Vec::<String>::new()));
        let sink = events.clone();
        let callback: EventCallback = Arc::new(move |kind, value| {
            sink.lock().unwrap().push(format!("{kind}:{value}"));
        });
        for line in include_str!("../tests/fixtures/claude_events.jsonl").lines() {
            handle_claude_line(line, &state, &callback).unwrap();
        }
        let state = state.lock().unwrap();
        assert_eq!(state.text, "OK");
        assert_eq!(state.stop_reason.as_deref(), Some("completed"));
        let events = events.lock().unwrap();
        let streamed: String = events
            .iter()
            .filter_map(|event| event.strip_prefix("text:"))
            .collect();
        assert_eq!(streamed, "OK");
    }

    #[test]
    fn builds_claude_arguments() {
        let request = SessionRequest {
            runtime: crate::Runtime::Claude,
            program: PathBuf::from("claude.exe"),
            args: vec!["--model".to_string(), "sonnet".to_string()],
            cwd: PathBuf::from(r"C:\project"),
            prompt: "hello".to_string(),
            timeout_secs: 30,
            model: None,
            reasoning: None,
            config: Vec::new(),

            permission: crate::PermissionPolicy::Ask,
        };
        assert_eq!(
            claude_args(&request, true),
            vec![
                "-p",
                "--output-format",
                "stream-json",
                "--verbose",
                "--include-partial-messages",
                "--model",
                "sonnet",
            ]
        );
        assert_eq!(
            claude_args(&request, false),
            vec![
                "-p",
                "--output-format",
                "stream-json",
                "--verbose",
                "--model",
                "sonnet",
            ]
        );
    }

    #[test]
    fn appends_the_selected_model_to_native_arguments() {
        let request = SessionRequest {
            runtime: crate::Runtime::Codex,
            program: PathBuf::from("codex.exe"),
            args: Vec::new(),
            cwd: PathBuf::from(r"C:\project"),
            prompt: "hello".to_string(),
            timeout_secs: 30,
            model: Some("gpt-test".to_string()),
            reasoning: None,
            config: Vec::new(),

            permission: crate::PermissionPolicy::Ask,
        };
        let args = codex_args(&request);
        assert_eq!(args[args.len() - 3], "--model");
        assert_eq!(args[args.len() - 2], "gpt-test");
        assert_eq!(args[args.len() - 1], "-");
    }

    #[test]
    fn operator_arguments_win_for_model_and_reasoning() {
        let request = SessionRequest {
            runtime: crate::Runtime::Codex,
            program: PathBuf::from("codex.exe"),
            args: vec![
                "--model".to_string(),
                "manual-model".to_string(),
                "-c".to_string(),
                "model_reasoning_effort=\"low\"".to_string(),
            ],
            cwd: PathBuf::from(r"C:\project"),
            prompt: "hello".to_string(),
            timeout_secs: 30,
            model: Some("selected-model".to_string()),
            reasoning: Some("high".to_string()),
            config: Vec::new(),
            permission: crate::PermissionPolicy::Ask,
        };
        let args = codex_args(&request);
        assert_eq!(args.iter().filter(|arg| *arg == "--model").count(), 1);
        assert!(args.iter().any(|arg| arg == "manual-model"));
        assert!(!args.iter().any(|arg| arg == "selected-model"));
        assert_eq!(
            args.iter()
                .filter(|arg| arg.contains("model_reasoning_effort"))
                .count(),
            1
        );
        assert!(args
            .iter()
            .any(|arg| arg == "model_reasoning_effort=\"low\""));
        assert!(!args
            .iter()
            .any(|arg| arg == "model_reasoning_effort=\"high\""));
    }

    #[test]
    fn equals_form_flags_count_as_operator_settings() {
        let request = SessionRequest {
            runtime: crate::Runtime::Codex,
            program: PathBuf::from("codex.exe"),
            args: vec!["--model=manual-model".to_string()],
            cwd: PathBuf::from(r"C:\project"),
            prompt: "hello".to_string(),
            timeout_secs: 30,
            model: Some("selected-model".to_string()),
            reasoning: None,
            config: Vec::new(),
            permission: crate::PermissionPolicy::Ask,
        };
        let args = codex_args(&request);
        assert!(!args.iter().any(|arg| arg == "--model"));
        assert!(!args.iter().any(|arg| arg == "selected-model"));
        assert!(args.iter().any(|arg| arg == "--model=manual-model"));
    }

    #[test]
    fn readonly_permission_applies_read_only_runtime_options() {
        let codex = SessionRequest {
            runtime: crate::Runtime::Codex,
            program: PathBuf::from("codex.exe"),
            args: Vec::new(),
            cwd: PathBuf::from(r"C:\project"),
            prompt: "hello".to_string(),
            timeout_secs: 30,
            model: None,
            reasoning: None,
            config: Vec::new(),
            permission: crate::PermissionPolicy::ReadOnly,
        };
        let args = codex_args(&codex);
        let sandbox = args.iter().position(|arg| arg == "--sandbox").unwrap();
        assert_eq!(args[sandbox + 1], "read-only");

        let claude = SessionRequest {
            runtime: crate::Runtime::Claude,
            program: PathBuf::from("claude.exe"),
            args: Vec::new(),
            cwd: PathBuf::from(r"C:\project"),
            prompt: "hello".to_string(),
            timeout_secs: 30,
            model: None,
            reasoning: None,
            config: Vec::new(),
            permission: crate::PermissionPolicy::ReadOnly,
        };
        let args = claude_args(&claude, false);
        assert!(args
            .windows(2)
            .any(|pair| pair == ["--permission-mode", "plan"]));

        let claude_auto = SessionRequest {
            permission: crate::PermissionPolicy::Auto,
            ..claude
        };
        let args = claude_args(&claude_auto, false);
        assert!(args
            .windows(2)
            .any(|pair| pair == ["--permission-mode", "acceptEdits"]));
    }

    #[test]
    fn the_permission_policy_wins_over_operator_arguments() {
        let codex = SessionRequest {
            runtime: crate::Runtime::Codex,
            program: PathBuf::from("codex.exe"),
            args: vec![
                "--sandbox".to_string(),
                "danger-full-access".to_string(),
                "--sandbox=workspace-write".to_string(),
            ],
            cwd: PathBuf::from(r"C:\project"),
            prompt: "hello".to_string(),
            timeout_secs: 30,
            model: None,
            reasoning: None,
            config: Vec::new(),
            permission: crate::PermissionPolicy::ReadOnly,
        };
        let args = codex_args(&codex);
        assert_eq!(
            args.iter().filter(|arg| *arg == "--sandbox").count(),
            1,
            "the policy flag must appear once: {args:?}"
        );
        assert!(!args.iter().any(|arg| arg == "danger-full-access"));
        assert!(!args.iter().any(|arg| arg == "--sandbox=workspace-write"));
        let sandbox = args.iter().position(|arg| arg == "--sandbox").unwrap();
        assert_eq!(args[sandbox + 1], "read-only");

        let claude = SessionRequest {
            runtime: crate::Runtime::Claude,
            program: PathBuf::from("claude.exe"),
            args: vec![
                "--permission-mode".to_string(),
                "bypassPermissions".to_string(),
            ],
            cwd: PathBuf::from(r"C:\project"),
            prompt: "hello".to_string(),
            timeout_secs: 30,
            model: None,
            reasoning: None,
            config: Vec::new(),
            permission: crate::PermissionPolicy::Auto,
        };
        let args = claude_args(&claude, false);
        assert_eq!(
            args.iter()
                .filter(|arg| *arg == "--permission-mode")
                .count(),
            1,
            "the policy flag must appear once: {args:?}"
        );
        assert!(!args.iter().any(|arg| arg == "bypassPermissions"));
        let mode = args
            .iter()
            .position(|arg| arg == "--permission-mode")
            .unwrap();
        assert_eq!(args[mode + 1], "acceptEdits");
    }

    /// A launcher that forwards its arguments to a Python fixture, so one
    /// program can answer the capability probe and the session differently.
    fn forwarding_launcher(
        temp: &std::path::Path,
        name: &str,
        script: &std::path::Path,
    ) -> PathBuf {
        #[cfg(windows)]
        {
            let launcher = temp.join(format!("{name}.cmd"));
            std::fs::write(
                &launcher,
                format!(
                    "@echo off\r\n\"{}\" \"{}\" %*\r\n",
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
            let launcher = temp.join(name);
            std::fs::write(
                &launcher,
                format!(
                    "#!/bin/sh\nexec \"{}\" \"{}\" \"$@\"\n",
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

    /// Like [`forwarding_launcher`], but the launcher appends its own argv to
    /// `invocations.txt` before starting Python. A cold Python start can pass
    /// a short probe deadline under a fully parallel suite, so tests that only
    /// need to know which invocations happened must not depend on it.
    fn logging_launcher(temp: &std::path::Path, name: &str, script: &std::path::Path) -> PathBuf {
        #[cfg(windows)]
        {
            let launcher = temp.join(format!("{name}.cmd"));
            std::fs::write(
                &launcher,
                format!(
                    "@echo off\r\n>>\"%~dp0invocations.txt\" echo %*\r\n\"{}\" \"{}\" %*\r\n",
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
            let launcher = temp.join(name);
            std::fs::write(
                &launcher,
                format!(
                    "#!/bin/sh\nprintf '%s\\n' \"$*\" >> \"$(dirname \"$0\")/invocations.txt\"\nexec \"{}\" \"{}\" \"$@\"\n",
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

    #[test]
    fn claude_probe_detects_partial_support() {
        // This test needs the probe to observe a normal exit, so its deadline
        // must never race a cold launcher start under a fully parallel suite.
        // The probe returns as soon as the child exits, so the generous bound
        // costs nothing; the timeout path is covered by the two tests below.
        const DETECTION_TIMEOUT: Duration = Duration::from_secs(30);
        let temp = tempfile::tempdir().unwrap();
        let supported_script = temp.path().join("supports.py");
        std::fs::write(
            &supported_script,
            "print('  --include-partial-messages  stream events')\n",
        )
        .unwrap();
        let supported = forwarding_launcher(temp.path(), "claude-supported", &supported_script);
        assert!(probe_claude_partial(&supported, DETECTION_TIMEOUT));

        let plain_script = temp.path().join("plain.py");
        std::fs::write(&plain_script, "print(' -p  print mode')\n").unwrap();
        let plain = forwarding_launcher(temp.path(), "claude-plain", &plain_script);
        assert!(!probe_claude_partial(&plain, DETECTION_TIMEOUT));
    }

    #[test]
    fn claude_probe_times_out_as_unsupported() {
        let temp = tempfile::tempdir().unwrap();
        let script = temp.path().join("slow.py");
        // The program would eventually answer that it supports the flag, but
        // only after a minute. A probe that exceeds its deadline must treat
        // that as unsupported instead of waiting for the answer. The bound
        // covers the deadline plus containment cleanup, not the answer.
        std::fs::write(
            &script,
            "import time\ntime.sleep(60)\nprint('  --include-partial-messages  stream events')\n",
        )
        .unwrap();
        let program = forwarding_launcher(temp.path(), "claude-slow", &script);
        let started = Instant::now();
        assert!(!probe_claude_partial(&program, Duration::from_millis(300)));
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "the probe waited for the answer instead of honoring its deadline: {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn claude_probe_detaches_from_a_descendant_that_holds_the_pipes() {
        // The fixture exits at once but leaves a sleeping grandchild holding
        // stdout and stderr. The probe's direct child is gone, so the capture
        // threads cannot finish; the probe must return within the reader grace
        // instead of waiting for that descendant's pipe to close. The bounds
        // are generous enough for a cold launcher under a parallel suite while
        // staying far below the descendant's lifetime.
        const FIXTURE: &str = r#"
import pathlib
import subprocess
import sys

here = pathlib.Path(__file__).resolve().parent
subprocess.Popen([sys.executable, "-c", "import time; time.sleep(60)"])
(here / "descendant.txt").write_text("started", encoding="utf-8")
"#;
        let temp = tempfile::tempdir().unwrap();
        let script = temp.path().join("probe_descendant.py");
        std::fs::write(&script, FIXTURE).unwrap();
        let program = forwarding_launcher(temp.path(), "claude-descendant", &script);
        let started = Instant::now();
        assert!(!probe_claude_partial(&program, Duration::from_secs(60)));
        assert!(
            temp.path().join("descendant.txt").exists(),
            "the fixture must have spawned the pipe-holding descendant"
        );
        assert!(
            started.elapsed() < Duration::from_secs(30),
            "the probe must return after the reader grace, not after the descendant: {:?}",
            started.elapsed()
        );
    }

    #[tokio::test]
    async fn claude_turn_proceeds_when_the_capability_probe_times_out() {
        // The invocation log is written by the launcher, not by the Python
        // fixture: under a fully parallel suite a cold Python start can pass
        // the probe deadline, and the test is about the turn proceeding, not
        // about how fast the fixture boots.
        const FIXTURE: &str = r#"
import pathlib
import sys
import time

here = pathlib.Path(__file__).resolve().parent
if "--help" in sys.argv:
    time.sleep(60)
else:
    sys.stdout.buffer.write((here / "events.jsonl").read_bytes())
    sys.stdout.buffer.flush()
"#;
        let temp = tempfile::tempdir().unwrap();
        std::fs::write(
            temp.path().join("events.jsonl"),
            include_str!("../tests/fixtures/claude_events.jsonl"),
        )
        .unwrap();
        let script = temp.path().join("probe_then_turn.py");
        std::fs::write(&script, FIXTURE).unwrap();
        let program = logging_launcher(temp.path(), "claude-probe-turn", &script);
        let started = Instant::now();
        let outcome = run(
            SessionRequest {
                runtime: crate::Runtime::Claude,
                program,
                args: Vec::new(),
                cwd: temp.path().to_path_buf(),
                prompt: "hello".to_string(),
                timeout_secs: 30,
                model: None,
                reasoning: None,
                config: Vec::new(),
                permission: crate::PermissionPolicy::Ask,
            },
            Arc::new(|_, _| {}),
            Arc::new(AtomicBool::new(false)),
        )
        .await
        .unwrap();
        assert_eq!(outcome.text, "OK");
        assert_eq!(outcome.stop_reason.as_deref(), Some("completed"));
        assert!(
            started.elapsed() < Duration::from_secs(30),
            "the turn must proceed after the bounded probe: {:?}",
            started.elapsed()
        );
        let invocations = std::fs::read_to_string(temp.path().join("invocations.txt")).unwrap();
        let invocations: Vec<&str> = invocations.lines().collect();
        assert_eq!(invocations.len(), 2, "{invocations:?}");
        assert!(invocations[0].contains("--help"));
        assert!(
            !invocations[1].contains("--include-partial-messages"),
            "a timed-out probe must report unsupported: {invocations:?}"
        );
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn runs_fake_claude_command() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::write(
            temp.path().join("events.jsonl"),
            include_str!("../tests/fixtures/claude_events.jsonl"),
        )
        .unwrap();
        let script = temp.path().join("fake-claude.cmd");
        std::fs::write(
            &script,
            "@echo off\r\ntype \"%~dp0events.jsonl\"\r\nexit /b 0\r\n",
        )
        .unwrap();
        let outcome = run(
            SessionRequest {
                runtime: crate::Runtime::Claude,
                program: script,
                args: Vec::new(),
                cwd: temp.path().to_path_buf(),
                prompt: "hello".to_string(),
                timeout_secs: 30,
                model: None,
                reasoning: None,
                config: Vec::new(),

                permission: crate::PermissionPolicy::Ask,
            },
            Arc::new(|_, _| {}),
            Arc::new(AtomicBool::new(false)),
        )
        .await
        .unwrap();
        assert_eq!(outcome.text, "OK");
        assert_eq!(outcome.stop_reason.as_deref(), Some("completed"));
    }

    #[cfg(windows)]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn cancel_kills_a_batch_launcher_and_its_descendant() {
        let temp = tempfile::tempdir().unwrap();
        let request = descendant_request(temp.path(), 30);
        let pid_file = temp.path().join("descendant.pid");
        let cancel = Arc::new(AtomicBool::new(false));
        let task = tokio::spawn(run(request, Arc::new(|_, _| {}), cancel.clone()));
        let pid = wait_for_pid(&pid_file);
        cancel.store(true, Ordering::Relaxed);
        let outcome = task.await.unwrap().unwrap();
        assert_eq!(outcome.stop_reason.as_deref(), Some("Cancelled"));
        assert_process_gone(pid);
    }

    #[tokio::test]
    async fn timeout_kills_the_agent_and_its_descendant() {
        let temp = tempfile::tempdir().unwrap();
        // crate::tests::wait_for_pid documents the launcher's cold start as a
        // 30-second bound; the fixture writes its descendant pid only after
        // the launcher, Python, and the descendant have started, so a shorter
        // timeout could kill the tree before the pid exists. This test now
        // runs for the full timeout.
        let request = descendant_request(temp.path(), 30);
        let pid_file = temp.path().join("descendant.pid");
        let result = run(
            request,
            Arc::new(|_, _| {}),
            Arc::new(AtomicBool::new(false)),
        )
        .await;
        let error = result.unwrap_err();
        assert!(
            error.message.contains("超过"),
            "unexpected Agent result: {error}"
        );
        let pid = wait_for_pid(&pid_file);
        assert_process_gone(pid);
    }
}
