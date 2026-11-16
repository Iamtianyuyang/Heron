use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::commands::plugins::discover;
use crate::state::AppState;

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct AgentRunView {
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub timed_out: bool,
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct AgentAcpView {
    pub text: String,
    pub stop_reason: Option<String>,
    pub notices: Vec<String>,
    pub changes: Vec<AgentChange>,
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct AgentChange {
    pub path: String,
    pub old_text: Option<String>,
    pub new_text: String,
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct AgentEvent {
    pub kind: String,
    pub value: String,
}

struct AgentRunGuard<'a>(&'a Mutex<Option<Arc<AtomicBool>>>);

impl Drop for AgentRunGuard<'_> {
    fn drop(&mut self) {
        if let Ok(mut active) = self.0.lock() {
            *active = None;
        }
    }
}

struct PermissionGuard<'a>(&'a Mutex<Option<heron_agent::PermissionBroker>>);

impl Drop for PermissionGuard<'_> {
    fn drop(&mut self) {
        if let Ok(mut active) = self.0.lock() {
            *active = None;
        }
    }
}

pub fn respond_permission(state: &AppState, id: &str, option_id: &str) -> Result<(), String> {
    let broker = state
        .agent_permissions
        .lock()
        .map_err(|error| error.to_string())?
        .clone()
        .ok_or_else(|| "没有正在运行的 ACP 会话".to_string())?;
    if broker.respond(id, option_id) {
        Ok(())
    } else {
        Err("权限请求不存在或已处理".to_string())
    }
}

pub fn cancel_acp(state: &AppState) -> Result<(), String> {
    let active = state
        .agent_cancel
        .lock()
        .map_err(|error| error.to_string())?;
    let cancel = active
        .as_ref()
        .ok_or_else(|| "没有正在运行的 ACP 会话".to_string())?;
    cancel.store(true, Ordering::Relaxed);
    Ok(())
}

pub async fn run_acp(
    state: &AppState,
    plugin_id: Option<&str>,
    prompt: &str,
    on_event: Option<tauri::ipc::Channel<AgentEvent>>,
) -> Result<AgentAcpView, String> {
    let cwd = match plugin_id {
        Some(plugin_id) => {
            let report = discover(&state.plugins_root)?;
            report
                .plugins
                .iter()
                .find(|plugin| plugin.manifest.id == plugin_id)
                .map(|plugin| plugin.root.clone())
                .ok_or_else(|| format!("plugin `{plugin_id}` is not registered"))?
        }
        None => state.data_dir.clone(),
    };
    run_acp_at(state, cwd, prompt, on_event).await
}

pub async fn run_project_acp(
    state: &AppState,
    prompt: &str,
    on_event: Option<tauri::ipc::Channel<AgentEvent>>,
) -> Result<AgentAcpView, String> {
    let cwd = state
        .project_root()
        .ok_or_else(|| "请先打开一个项目".to_string())?;
    run_acp_at(state, cwd, prompt, on_event).await
}

async fn run_acp_at(
    state: &AppState,
    cwd: PathBuf,
    prompt: &str,
    on_event: Option<tauri::ipc::Channel<AgentEvent>>,
) -> Result<AgentAcpView, String> {
    let (program, args) = state.agent_config();
    let program = program.ok_or_else(|| "请先在设置中配置 ACP 适配器程序与参数".to_string())?;
    let cancel = Arc::new(AtomicBool::new(false));
    {
        let mut active = state
            .agent_cancel
            .lock()
            .map_err(|error| error.to_string())?;
        if active.is_some() {
            return Err("已有 ACP 会话正在运行".to_string());
        }
        *active = Some(cancel.clone());
    }
    let _guard = AgentRunGuard(&state.agent_cancel);
    let permissions = heron_agent::PermissionBroker::default();
    {
        let mut active = state
            .agent_permissions
            .lock()
            .map_err(|error| error.to_string())?;
        *active = Some(permissions.clone());
    }
    let _permission_guard = PermissionGuard(&state.agent_permissions);
    if let Some(channel) = &on_event {
        let _ = channel.send(AgentEvent {
            kind: "started".to_string(),
            value: String::new(),
        });
    }
    let outcome = heron_agent::run_prompt(
        heron_agent::AcpRequest {
            program,
            args,
            cwd,
            prompt: prompt.to_string(),
            timeout_secs: 300,
        },
        std::sync::Arc::new(move |kind, value| {
            if let Some(channel) = &on_event {
                let _ = channel.send(AgentEvent {
                    kind: kind.to_string(),
                    value: value.to_string(),
                });
            }
        }),
        cancel,
        permissions,
    )
    .await?;
    Ok(AgentAcpView {
        text: outcome.text,
        stop_reason: outcome.stop_reason,
        notices: outcome.notices,
        changes: outcome
            .changes
            .into_iter()
            .map(|change| AgentChange {
                path: change.path,
                old_text: change.old_text,
                new_text: change.new_text,
            })
            .collect(),
    })
}

pub fn run(
    state: &AppState,
    plugin_id: Option<&str>,
    prompt: &str,
) -> Result<AgentRunView, String> {
    if prompt.trim().is_empty() {
        return Err("提示词不能为空".to_string());
    }
    let (program, templates) = state.agent_config();
    let program = program.ok_or_else(|| "请先在设置中配置 Agent 程序与参数".to_string())?;
    let cwd = match plugin_id {
        Some(plugin_id) => {
            let report = discover(&state.plugins_root)?;
            report
                .plugins
                .iter()
                .find(|plugin| plugin.manifest.id == plugin_id)
                .map(|plugin| plugin.root.clone())
                .ok_or_else(|| format!("plugin `{plugin_id}` is not registered"))?
        }
        None => state.data_dir.clone(),
    };
    let mut replaced = false;
    let mut args: Vec<String> = templates
        .iter()
        .map(|arg| {
            if arg.contains("{prompt}") {
                replaced = true;
                arg.replace("{prompt}", prompt)
            } else {
                arg.clone()
            }
        })
        .collect();
    if !replaced {
        args.push(prompt.to_string());
    }
    let mut child = Command::new(&program)
        .args(&args)
        .current_dir(cwd)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("无法启动 Agent: {error}"))?;
    let read_pipe = |mut pipe: Box<dyn Read + Send>| {
        thread::spawn(move || {
            let mut bytes = Vec::new();
            let _ = pipe.read_to_end(&mut bytes);
            String::from_utf8_lossy(&bytes).to_string()
        })
    };
    let stdout_handle = child.stdout.take().map(|pipe| read_pipe(Box::new(pipe)));
    let stderr_handle = child.stderr.take().map(|pipe| read_pipe(Box::new(pipe)));
    let deadline = Instant::now() + Duration::from_secs(180);
    let mut timed_out = false;
    let exit_code = loop {
        if let Some(status) = child.try_wait().map_err(|error| error.to_string())? {
            break status.code();
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            timed_out = true;
            break None;
        }
        thread::sleep(Duration::from_millis(100));
    };
    let stdout = stdout_handle
        .and_then(|handle| handle.join().ok())
        .unwrap_or_default();
    let stderr = stderr_handle
        .and_then(|handle| handle.join().ok())
        .unwrap_or_default();
    let trim = |value: String| {
        const LIMIT: usize = 200_000;
        if value.len() > LIMIT {
            value[value.len() - LIMIT..].to_string()
        } else {
            value
        }
    };
    Ok(AgentRunView {
        exit_code,
        stdout: trim(stdout),
        stderr: trim(stderr),
        timed_out,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    const FAKE: &str = r#"
import sys
prompt = sys.argv[1] if len(sys.argv) > 1 else ""
print(f"echo:{prompt}")
"#;

    fn python() -> PathBuf {
        let output = Command::new("uv")
            .args(["python", "find"])
            .output()
            .expect("uv is required for agent tests");
        assert!(output.status.success());
        PathBuf::from(String::from_utf8(output.stdout).unwrap().trim())
    }

    #[test]
    fn runs_configured_program_with_prompt() {
        let temp = tempfile::tempdir().unwrap();
        let script = temp.path().join("fake_agent.py");
        std::fs::write(&script, FAKE).unwrap();
        let state =
            AppState::new(temp.path().to_path_buf(), temp.path().to_path_buf(), None).unwrap();
        state
            .set_agent(
                Some(python().display().to_string()),
                vec![script.display().to_string(), "{prompt}".to_string()],
            )
            .unwrap();
        let result = run(&state, None, "explain this code").unwrap();
        assert_eq!(result.exit_code, Some(0));
        assert!(result.stdout.contains("explain this code"));
        assert!(run(&state, None, "   ").is_err());
    }

    #[test]
    fn runs_acp_session_against_fake_agent() {
        const FAKE: &str =
            include_str!("../../../crates/heron-agent/tests/fixtures/fake_acp_agent.py");
        let temp = tempfile::tempdir().unwrap();
        let script = temp.path().join("fake_acp_agent.py");
        std::fs::write(&script, FAKE).unwrap();
        let state =
            AppState::new(temp.path().to_path_buf(), temp.path().to_path_buf(), None).unwrap();
        state
            .set_agent(
                Some(python().display().to_string()),
                vec![script.display().to_string()],
            )
            .unwrap();
        let outcome = tauri::async_runtime::block_on(run_acp(&state, None, "hello", None)).unwrap();
        assert_eq!(outcome.text, "stub reply: hello");
        assert!(outcome.stop_reason.is_some());
    }

    #[test]
    fn responds_to_permission_through_app_state() {
        const FAKE: &str =
            include_str!("../../../crates/heron-agent/tests/fixtures/fake_acp_agent.py");
        let temp = tempfile::tempdir().unwrap();
        let script = temp.path().join("fake_acp_agent.py");
        std::fs::write(&script, FAKE).unwrap();
        let state = std::sync::Arc::new(
            AppState::new(temp.path().to_path_buf(), temp.path().to_path_buf(), None).unwrap(),
        );
        state
            .set_agent(
                Some(python().display().to_string()),
                vec![script.display().to_string()],
            )
            .unwrap();
        let events = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let sink = events.clone();
        let channel = tauri::ipc::Channel::new(move |body| {
            if let tauri::ipc::InvokeResponseBody::Json(text) = body {
                sink.lock().unwrap().push(text);
            }
            Ok(())
        });
        let run_state = state.clone();
        let handle = std::thread::spawn(move || {
            tauri::async_runtime::block_on(run_acp(
                &run_state,
                None,
                "ask permission",
                Some(channel),
            ))
        });
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut responded = false;
        while Instant::now() < deadline && !responded {
            let ids: Vec<String> = events
                .lock()
                .unwrap()
                .iter()
                .filter_map(|text| serde_json::from_str::<serde_json::Value>(text).ok())
                .filter(|event| event["kind"] == "permission")
                .filter_map(|event| {
                    serde_json::from_str::<serde_json::Value>(event["value"].as_str()?)
                        .ok()?
                        .get("id")?
                        .as_str()
                        .map(str::to_string)
                })
                .collect();
            for id in ids {
                responded = respond_permission(&state, &id, "allow_once").is_ok();
            }
            if !responded {
                thread::sleep(Duration::from_millis(50));
            }
        }
        assert!(responded, "permission request was not delivered");
        let outcome = handle.join().unwrap().unwrap();
        assert_eq!(outcome.text, "permission: allow_once");
        assert_eq!(outcome.changes.len(), 1);
    }

    #[test]
    fn runs_project_session_inside_the_open_project() {
        const FAKE: &str =
            include_str!("../../../crates/heron-agent/tests/fixtures/fake_acp_agent.py");
        let temp = tempfile::tempdir().unwrap();
        let project = temp.path().join("project");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::write(
            project.join("project.yaml"),
            "schema_version: \"0.1\"\nname: Demo\n",
        )
        .unwrap();
        let script = temp.path().join("fake_acp_agent.py");
        std::fs::write(&script, FAKE).unwrap();
        let state =
            AppState::new(temp.path().join("data"), temp.path().join("plugins"), None).unwrap();
        let root = project.canonicalize().unwrap();
        state.open_project(root, "Demo").unwrap();
        state
            .set_agent(
                Some(python().display().to_string()),
                vec![script.display().to_string()],
            )
            .unwrap();
        let outcome =
            tauri::async_runtime::block_on(run_project_acp(&state, "hello", None)).unwrap();
        assert_eq!(outcome.text, "stub reply: hello");
        state.close_project().unwrap();
        assert!(tauri::async_runtime::block_on(run_project_acp(&state, "hello", None)).is_err());
    }
}
