use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use crate::launch::agent_command;
use crate::runtime_defs::{LaunchPlan, StreamFormat};
use crate::session::{SessionOutcome, SessionRequest};
use crate::EventCallback;

static CLAUDE_CAPABILITIES: OnceLock<Mutex<HashMap<PathBuf, bool>>> = OnceLock::new();

#[derive(Default, Clone)]
struct CodexState {
    text: String,
    notices: Vec<String>,
    stop_reason: Option<String>,
    failure: Option<String>,
    tool_items: HashSet<String>,
    pi_message_len: usize,
    claude_message_len: usize,
}

pub async fn run(
    request: SessionRequest,
    on_event: EventCallback,
    cancel: Arc<AtomicBool>,
) -> Result<SessionOutcome, String> {
    if request.prompt.trim().is_empty() {
        return Err("提示词不能为空".to_string());
    }
    let label = request.runtime.def().name;
    tokio::task::spawn_blocking(move || run_blocking(request, on_event, cancel))
        .await
        .map_err(|error| format!("{label} 会话失败: {error}"))?
}

fn run_blocking(
    request: SessionRequest,
    on_event: EventCallback,
    cancel: Arc<AtomicBool>,
) -> Result<SessionOutcome, String> {
    let definition = request.runtime.def();
    if !matches!(
        definition.stream,
        StreamFormat::Codex | StreamFormat::Claude | StreamFormat::Pi
    ) {
        return Err(format!("运行时 {} 不是本地流", definition.id));
    }
    let plan = (definition.build)(&request)?;
    let mut command = agent_command(&plan.program, &plan.args)?;
    command
        .current_dir(&request.cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command
        .spawn()
        .map_err(|error| format!("无法启动 Agent: {error}"))?;

    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| "无法写入 Agent 标准输入".to_string())?;
    let prompt = request.prompt.clone();
    let writer = thread::spawn(move || {
        let _ = stdin.write_all(prompt.as_bytes());
    });

    let state = Arc::new(Mutex::new(CodexState::default()));
    let reader_state = state.clone();
    let reader_events = on_event.clone();
    let runtime = request.runtime;
    let stream = runtime.def().stream;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "无法读取 Agent 标准输出".to_string())?;
    let reader = thread::spawn(move || {
        let reader = BufReader::new(stdout);
        for line in reader.lines() {
            let Ok(line) = line else {
                break;
            };
            if line.trim().is_empty() {
                continue;
            }
            let parsed = match stream {
                StreamFormat::Claude => handle_claude_line(&line, &reader_state, &reader_events),
                StreamFormat::Pi => handle_pi_line(&line, &reader_state, &reader_events),
                _ => handle_line(&line, &reader_state, &reader_events),
            };
            if let Err(error) = parsed {
                reader_events("notice", &format!("Agent 事件解析失败: {error}"));
            }
        }
    });

    let mut stderr_pipe = child
        .stderr
        .take()
        .ok_or_else(|| "无法读取 Agent 标准错误".to_string())?;
    let stderr_handle = thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = stderr_pipe.read_to_end(&mut bytes);
        String::from_utf8_lossy(&bytes).to_string()
    });

    let deadline = Instant::now() + Duration::from_secs(request.timeout_secs.max(1));
    let mut cancelled = false;
    let mut timed_out = false;
    let exit_code = loop {
        if cancel.load(Ordering::Relaxed) {
            cancelled = true;
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        if let Some(status) = child.try_wait().map_err(|error| error.to_string())? {
            break status.code();
        }
        if Instant::now() >= deadline {
            // shortcut: killing the CLI does not end tools it started; add a job object when timeout cleanup must be complete.
            timed_out = true;
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        thread::sleep(Duration::from_millis(50));
    };
    let _ = writer.join();
    let _ = reader.join();
    let stderr = stderr_handle.join().unwrap_or_default();

    if timed_out {
        return Err(format!(
            "{} 会话超过 {} 秒",
            definition.name, request.timeout_secs
        ));
    }
    let mut state = state
        .lock()
        .map_err(|_| "会话状态锁已损坏".to_string())?
        .clone();
    if cancelled {
        state.stop_reason = Some("Cancelled".to_string());
        return Ok(outcome(state));
    }
    if let Some(failure) = state.failure.take() {
        return Err(format!("{} 会话失败: {failure}", definition.name));
    }
    if exit_code != Some(0) || state.stop_reason.is_none() {
        let detail = stderr.trim();
        return Err(if detail.is_empty() {
            "Agent 会话未正常结束".to_string()
        } else {
            format!("Agent 会话未正常结束: {}", tail(detail, 4000))
        });
    }
    Ok(outcome(state))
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

pub(crate) fn pi_plan(request: &SessionRequest) -> Result<LaunchPlan, String> {
    Ok(LaunchPlan {
        program: request.program.clone(),
        args: pi_args(request),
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
        args.push("--model".into());
        args.push(model.to_string());
    }
    match request.permission {
        crate::PermissionPolicy::Auto => {
            args.push("--permission-mode".into());
            args.push("acceptEdits".into());
        }
        crate::PermissionPolicy::ReadOnly => {
            args.push("--permission-mode".into());
            args.push("plan".into());
        }
        crate::PermissionPolicy::Ask => {}
    }
    args
}

fn pi_args(request: &SessionRequest) -> Vec<String> {
    let mut args = vec!["-p".into(), "--mode".into(), "json".into()];
    args.extend(request.args.iter().cloned());
    if let Some(model) = request.model.as_deref() {
        args.push("--model".into());
        args.push(model.to_string());
    }
    if request.permission == crate::PermissionPolicy::ReadOnly {
        args.push("--no-tools".into());
    }
    args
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
    let supported = agent_command(program, &["-p".to_string(), "--help".to_string()])
        .ok()
        .and_then(|mut command| command.output().ok())
        .is_some_and(|output| {
            let stdout = String::from_utf8_lossy(&output.stdout);
            let stderr = String::from_utf8_lossy(&output.stderr);
            stdout.contains("--include-partial-messages")
                || stderr.contains("--include-partial-messages")
        });
    if let Ok(mut cache) = cache.lock() {
        cache.insert(program.to_path_buf(), supported);
    }
    supported
}

fn codex_args(request: &SessionRequest) -> Vec<String> {
    let mut args = vec![
        "exec".to_string(),
        "--json".to_string(),
        "--skip-git-repo-check".to_string(),
        "--sandbox".to_string(),
        request.permission.sandbox().to_string(),
        "-C".to_string(),
        request.cwd.display().to_string(),
    ];
    args.extend(request.args.iter().cloned());
    if let Some(model) = request.model.as_deref() {
        args.push("--model".to_string());
        args.push(model.to_string());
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

fn handle_pi_line(
    line: &str,
    state: &Arc<Mutex<CodexState>>,
    on_event: &EventCallback,
) -> Result<(), String> {
    let value: serde_json::Value = serde_json::from_str(line).map_err(|error| error.to_string())?;
    match value.get("type").and_then(|value| value.as_str()) {
        Some("message_start") => {
            if let Ok(mut state) = state.lock() {
                state.pi_message_len = 0;
            }
        }
        Some("message_update") => {
            let Some(event) = value.get("assistantMessageEvent") else {
                return Ok(());
            };
            if event.get("type").and_then(|value| value.as_str()) != Some("text_delta") {
                return Ok(());
            }
            let delta = event
                .get("delta")
                .and_then(|value| value.as_str())
                .unwrap_or_default();
            if delta.is_empty() {
                return Ok(());
            }
            let rendered = {
                let mut state = state.lock().map_err(|_| "状态锁已损坏")?;
                let boundary = state.pi_message_len == 0
                    && !state.text.is_empty()
                    && !state.text.ends_with('\n')
                    && !delta.starts_with('\n');
                let rendered = if boundary {
                    format!("\n{delta}")
                } else {
                    delta.to_string()
                };
                state.text.push_str(&rendered);
                state.pi_message_len += delta.len();
                rendered
            };
            on_event("text", &rendered);
        }
        Some("message_end") => {
            let Some(message) = value.get("message") else {
                return Ok(());
            };
            if message.get("role").and_then(|value| value.as_str()) != Some("assistant") {
                return Ok(());
            }
            let Some(blocks) = message.get("content").and_then(|value| value.as_array()) else {
                return Ok(());
            };
            let mut full_text = String::new();
            let mut tools = Vec::new();
            for block in blocks {
                match block.get("type").and_then(|value| value.as_str()) {
                    Some("text") => {
                        full_text.push_str(
                            block
                                .get("text")
                                .and_then(|value| value.as_str())
                                .unwrap_or_default(),
                        );
                    }
                    Some("toolCall") | Some("tool_use") | Some("toolUse") => {
                        let name = block
                            .get("name")
                            .and_then(|value| value.as_str())
                            .unwrap_or("tool");
                        tools.push(format!("agent 请求执行工具调用（{name}）"));
                    }
                    _ => {}
                }
            }
            let (text, notices) = {
                let mut state = state.lock().map_err(|_| "状态锁已损坏")?;
                let streamed = state.pi_message_len;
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
                state.pi_message_len = 0;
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
        Some("agent_settled") => {
            let aborted = value
                .get("aborted")
                .and_then(|value| value.as_bool())
                .unwrap_or(false);
            if let Ok(mut state) = state.lock() {
                if aborted {
                    state.failure = Some("agent 已中止".to_string());
                } else {
                    state.stop_reason = Some("completed".to_string());
                }
            }
        }
        Some("error") => {
            let message = value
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
    }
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

    fn state() -> Arc<Mutex<CodexState>> {
        Arc::new(Mutex::new(CodexState::default()))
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

            permission: crate::PermissionPolicy::Ask,
        };
        assert_eq!(
            codex_args(&request),
            vec![
                "exec",
                "--json",
                "--skip-git-repo-check",
                "--sandbox",
                "workspace-write",
                "-C",
                r"C:\project",
                "--model",
                "test",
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
    fn parses_pi_events() {
        let state = state();
        let events = Arc::new(Mutex::new(Vec::<String>::new()));
        let sink = events.clone();
        let callback: EventCallback = Arc::new(move |kind, value| {
            sink.lock().unwrap().push(format!("{kind}:{value}"));
        });
        for line in include_str!("../tests/fixtures/pi_events.jsonl").lines() {
            handle_pi_line(line, &state, &callback).unwrap();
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
    fn builds_pi_arguments() {
        let request = SessionRequest {
            runtime: crate::Runtime::Pi,
            program: PathBuf::from("pi.exe"),
            args: vec!["--model".to_string(), "test".to_string()],
            cwd: PathBuf::from(r"C:\project"),
            prompt: "hello".to_string(),
            timeout_secs: 30,
            model: None,

            permission: crate::PermissionPolicy::Ask,
        };
        assert_eq!(
            pi_args(&request),
            vec!["-p", "--mode", "json", "--model", "test"]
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

            permission: crate::PermissionPolicy::Ask,
        };
        let args = codex_args(&request);
        assert_eq!(args[args.len() - 3], "--model");
        assert_eq!(args[args.len() - 2], "gpt-test");
        assert_eq!(args[args.len() - 1], "-");

        let request = SessionRequest {
            runtime: crate::Runtime::Pi,
            program: PathBuf::from("pi.exe"),
            args: Vec::new(),
            cwd: PathBuf::from(r"C:\project"),
            prompt: "hello".to_string(),
            timeout_secs: 30,
            model: Some("provider/model".to_string()),

            permission: crate::PermissionPolicy::Ask,
        };
        assert_eq!(
            pi_args(&request),
            vec!["-p", "--mode", "json", "--model", "provider/model"]
        );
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

        let pi = SessionRequest {
            runtime: crate::Runtime::Pi,
            program: PathBuf::from("pi.exe"),
            args: Vec::new(),
            cwd: PathBuf::from(r"C:\project"),
            prompt: "hello".to_string(),
            timeout_secs: 30,
            model: None,
            permission: crate::PermissionPolicy::ReadOnly,
        };
        assert!(pi_args(&pi).iter().any(|arg| arg == "--no-tools"));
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
}
