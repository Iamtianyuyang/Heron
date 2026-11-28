use std::io::{BufRead, BufReader, Read, Write};
use std::process::{ChildStdin, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::launch::agent_command;
use crate::runtime_defs::LaunchPlan;
use crate::session::{PermissionPolicy, SessionOutcome, SessionRequest};
use crate::EventCallback;

const SESSION_DIR: &str = ".heron/agent/pi";
const SESSION_ID: &str = "heron";

/// Pi's RPC transport keeps the conversation in a project-owned session file.
/// Each prompt runs in a fresh process that resumes that file; the process
/// stays available for abort and extension dialogs until the turn settles.
pub(crate) fn plan(request: &SessionRequest) -> Result<LaunchPlan, String> {
    let mut args: Vec<String> = vec![
        "--mode".into(),
        "rpc".into(),
        "--session-dir".into(),
        SESSION_DIR.into(),
        "--session-id".into(),
        SESSION_ID.into(),
        // RPC cannot show Pi's project-trust prompt; deny project resources
        // instead of silently trusting them.
        "--no-approve".into(),
    ];
    args.extend(request.args.iter().cloned());
    if let Some(model) = request.model.as_deref() {
        args.push("--model".into());
        args.push(model.to_string());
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
}

pub async fn run(
    request: SessionRequest,
    on_event: EventCallback,
    cancel: Arc<AtomicBool>,
) -> Result<SessionOutcome, String> {
    if request.prompt.trim().is_empty() {
        return Err("提示词不能为空".to_string());
    }
    tokio::task::spawn_blocking(move || run_blocking(request, on_event, cancel))
        .await
        .map_err(|error| format!("Pi 会话失败: {error}"))?
}

fn run_blocking(
    request: SessionRequest,
    on_event: EventCallback,
    cancel: Arc<AtomicBool>,
) -> Result<SessionOutcome, String> {
    let plan = plan(&request)?;
    let session_dir = request.cwd.join(SESSION_DIR);
    std::fs::create_dir_all(&session_dir)
        .map_err(|error| format!("无法创建 Pi 会话目录: {error}"))?;

    let mut command = agent_command(&plan.program, &plan.args)?;
    command
        .current_dir(&request.cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command
        .spawn()
        .map_err(|error| format!("无法启动 Pi: {error}"))?;

    let stdin = child
        .stdin
        .take()
        .ok_or_else(|| "无法写入 Pi 标准输入".to_string())?;
    let writer = Arc::new(Mutex::new(stdin));
    write_command(
        &writer,
        &serde_json::json!({
            "id": "prompt-1",
            "type": "prompt",
            "message": request.prompt,
        }),
    )?;

    let state = Arc::new(Mutex::new(RpcState::default()));
    let done = Arc::new(AtomicBool::new(false));
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "无法读取 Pi 标准输出".to_string())?;
    let reader_state = state.clone();
    let reader_events = on_event.clone();
    let reader_writer = writer.clone();
    let reader_done = done.clone();
    let reader = thread::spawn(move || {
        let reader = BufReader::new(stdout);
        for line in reader.lines() {
            let Ok(line) = line else {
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

    let mut stderr_pipe = child
        .stderr
        .take()
        .ok_or_else(|| "无法读取 Pi 标准错误".to_string())?;
    let stderr_handle = thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = stderr_pipe.read_to_end(&mut bytes);
        String::from_utf8_lossy(&bytes).to_string()
    });

    let deadline = Instant::now() + Duration::from_secs(request.timeout_secs.max(1));
    let mut cancelled = false;
    let mut timed_out = false;
    let mut exit_code = None;
    loop {
        if done.load(Ordering::Relaxed) {
            break;
        }
        if cancel.load(Ordering::Relaxed) {
            cancelled = true;
            let _ = write_command(&writer, &serde_json::json!({ "type": "abort" }));
            let stop = Instant::now() + Duration::from_secs(5);
            while !done.load(Ordering::Relaxed) && Instant::now() < stop {
                thread::sleep(Duration::from_millis(50));
            }
            if !done.load(Ordering::Relaxed) {
                let _ = child.kill();
            }
            break;
        }
        if Instant::now() >= deadline {
            timed_out = true;
            let _ = child.kill();
            break;
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                exit_code = status.code();
                break;
            }
            Ok(None) => {}
            Err(error) => return Err(format!("Pi 进程状态读取失败: {error}")),
        }
        thread::sleep(Duration::from_millis(50));
    }

    // Closing stdin asks Pi to shut down after the current turn.
    drop(writer);
    let _ = reader.join();
    let _ = child.wait();
    let stderr = stderr_handle.join().unwrap_or_default();

    if timed_out {
        return Err(format!("Pi 会话超过 {} 秒", request.timeout_secs));
    }
    let state = state
        .lock()
        .map_err(|_| "会话状态锁已损坏".to_string())?
        .clone();
    if cancelled {
        return Ok(SessionOutcome {
            text: state.text,
            stop_reason: Some("Cancelled".to_string()),
            notices: state.notices,
            changes: Vec::new(),
        });
    }
    if let Some(failure) = state.failure {
        return Err(format!("Pi 会话失败: {failure}"));
    }
    if !state.settled && exit_code != Some(0) {
        let detail = stderr.trim();
        return Err(if detail.is_empty() {
            "Pi 会话未正常结束".to_string()
        } else {
            format!("Pi 会话未正常结束: {}", tail(detail, 4000))
        });
    }
    Ok(SessionOutcome {
        text: state.text,
        stop_reason: state.stop_reason.or(Some("completed".to_string())),
        notices: state.notices,
        changes: Vec::new(),
    })
}

fn write_command(writer: &Arc<Mutex<ChildStdin>>, value: &serde_json::Value) -> Result<(), String> {
    let mut stdin = writer
        .lock()
        .map_err(|_| "无法写入 Pi 标准输入".to_string())?;
    let mut line = serde_json::to_vec(value).map_err(|error| error.to_string())?;
    line.push(b'\n');
    stdin.write_all(&line).map_err(|error| error.to_string())
}

/// Handle one RPC record. Returns true when the turn is settled.
fn handle_event(
    value: &serde_json::Value,
    state: &Arc<Mutex<RpcState>>,
    on_event: &EventCallback,
    writer: Option<&Arc<Mutex<ChildStdin>>>,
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
        Some("tool_execution_start") => {
            emit_tool(value, "running", state, on_event);
        }
        Some("tool_execution_update") => {
            emit_tool(value, "running", state, on_event);
        }
        Some("tool_execution_end") => {
            let status = if value
                .get("isError")
                .and_then(|value| value.as_bool())
                .unwrap_or(false)
            {
                "error"
            } else {
                "done"
            };
            emit_tool(value, status, state, on_event);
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
        value[value.len() - limit..].to_string()
    } else {
        value.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn callback() -> (EventCallback, Arc<Mutex<Vec<(String, String)>>>) {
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
