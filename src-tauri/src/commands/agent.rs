use std::collections::HashSet;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use heron_agent::{agent_command, ModelSource, PermissionPolicy, Runtime, SessionRequest};
use heron_process::ContainedChild;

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
    pub applied: bool,
    pub tool_call_id: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct AgentEvent {
    pub kind: String,
    pub value: String,
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct LocalAgentView {
    pub id: String,
    pub name: String,
    pub command: String,
    pub path: String,
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct AgentModelView {
    pub id: String,
    pub name: String,
    pub current: bool,
    pub default_reasoning: Option<String>,
    pub reasoning_levels: Vec<AgentReasoningValueView>,
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct AgentReasoningValueView {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct AgentReasoningView {
    pub state: String,
    pub source: String,
    pub model_dependent: bool,
    pub option_id: Option<String>,
    pub values: Vec<AgentReasoningValueView>,
    pub default: Option<String>,
    pub detail: String,
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct AgentCapabilityView {
    pub state: String,
    pub detail: String,
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct AgentConfigOptionView {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub category: Option<String>,
    pub kind: String,
    pub current: Option<String>,
    pub values: Vec<AgentReasoningValueView>,
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct AgentRuntimeView {
    pub runtime: String,
    pub name: String,
    /// Launch flags the backend appends itself; the settings UI shows them so
    /// the definition has a single source of truth.
    pub flags: Vec<String>,
    pub model: AgentCapabilityView,
    pub reasoning: AgentReasoningView,
    pub tools: AgentCapabilityView,
    pub plugins: AgentCapabilityView,
    pub mcp: AgentCapabilityView,
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct AgentCatalogView {
    pub models: Vec<AgentModelView>,
    pub config_options: Vec<AgentConfigOptionView>,
    pub discovery_error: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct AgentRuntimeSettingsView {
    pub runtime: String,
    pub program: Option<String>,
    pub args: Vec<String>,
    pub model: Option<String>,
    pub reasoning: Option<String>,
    pub config: Vec<AgentConfigSelectionView>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, specta::Type)]
pub struct AgentConfigSelectionView {
    pub option_id: String,
    pub value: String,
}

pub fn list_local_agents(scan: bool) -> Vec<LocalAgentView> {
    heron_agent::detect_local_agents(scan)
        .into_iter()
        .map(|agent| LocalAgentView {
            id: agent.id,
            name: agent.name,
            command: agent.command,
            path: agent.path,
        })
        .collect()
}

pub fn list_runtime_capabilities() -> Vec<AgentRuntimeView> {
    heron_agent::RUNTIME_DEFS
        .iter()
        .filter(|definition| !definition.id.is_empty())
        .map(|definition| {
            let capabilities = &definition.capabilities;
            AgentRuntimeView {
                runtime: definition.id.to_string(),
                name: definition.name.to_string(),
                flags: definition
                    .flags
                    .iter()
                    .map(|flag| flag.to_string())
                    .collect(),
                model: AgentCapabilityView {
                    state: capabilities.model.state.as_str().to_string(),
                    detail: capabilities.model.detail.to_string(),
                },
                reasoning: AgentReasoningView {
                    state: capabilities.reasoning.state.as_str().to_string(),
                    source: capabilities.reasoning.source.as_str().to_string(),
                    model_dependent: capabilities.reasoning.model_dependent,
                    option_id: capabilities.reasoning.option_id.map(str::to_string),
                    values: capabilities
                        .reasoning
                        .values
                        .iter()
                        .map(|value| AgentReasoningValueView {
                            id: (*value).to_string(),
                            name: (*value).to_string(),
                        })
                        .collect(),
                    default: capabilities.reasoning.default.map(str::to_string),
                    detail: capabilities.reasoning.detail.to_string(),
                },
                tools: AgentCapabilityView {
                    state: capabilities.tools.state.as_str().to_string(),
                    detail: capabilities.tools.detail.to_string(),
                },
                plugins: AgentCapabilityView {
                    state: capabilities.plugins.state.as_str().to_string(),
                    detail: capabilities.plugins.detail.to_string(),
                },
                mcp: AgentCapabilityView {
                    state: capabilities.mcp.state.as_str().to_string(),
                    detail: capabilities.mcp.detail.to_string(),
                },
            }
        })
        .collect()
}

pub async fn list_models(
    state: &AppState,
    runtime: String,
    program: Option<String>,
    args: Vec<String>,
) -> Result<Vec<AgentModelView>, String> {
    let (parsed, definition, program) = catalog_program(state, &runtime, program)?;
    Ok(load_catalog(state, parsed, definition, program, args, None)
        .await?
        .models)
}

pub async fn list_agent_catalog(
    state: &AppState,
    runtime: String,
    program: Option<String>,
    args: Vec<String>,
    model: Option<String>,
) -> Result<AgentCatalogView, String> {
    let (parsed, definition, program) = catalog_program(state, &runtime, program)?;
    match load_catalog(state, parsed, definition, program, args, model).await {
        Ok(catalog) => Ok(catalog),
        Err(error) => Ok(AgentCatalogView {
            models: Vec::new(),
            config_options: Vec::new(),
            discovery_error: Some(error),
        }),
    }
}

fn catalog_program(
    state: &AppState,
    runtime: &str,
    program: Option<String>,
) -> Result<(Runtime, &'static heron_agent::RuntimeDef, PathBuf), String> {
    let Some(parsed) = Runtime::parse(runtime.trim()) else {
        return Err(format!("未知 Agent 运行时: {runtime}"));
    };
    let definition = parsed.def();
    let program = match program {
        Some(value) if !value.trim().is_empty() => {
            let path = PathBuf::from(value);
            if !path.is_file() {
                return Err(format!("Agent 程序不存在: {}", path.display()));
            }
            path
        }
        _ => state
            .agent_config_for(definition.id)
            .0
            .ok_or_else(|| "请先选择 Agent 程序".to_string())?,
    };
    Ok((parsed, definition, program))
}

/// Launch inputs for one catalog probe. Grouped so the probe function keeps a
/// readable argument list as cleanup state is added.
struct CatalogLaunch {
    program: PathBuf,
    args: Vec<String>,
    model: Option<String>,
}

async fn load_catalog(
    state: &AppState,
    parsed: Runtime,
    definition: &'static heron_agent::RuntimeDef,
    program: PathBuf,
    args: Vec<String>,
    model: Option<String>,
) -> Result<AgentCatalogView, String> {
    let cancel = Arc::new(AtomicBool::new(false));
    let id = {
        // Register under the project transition so a close attempt either
        // waits for this discovery or refuses it, never misses it.
        let _transition = state
            .project_transition
            .lock()
            .map_err(|_| "project transition lock is poisoned".to_string())?;
        state.ensure_open_for_work()?;
        state.begin_catalog_probe(cancel.clone())?
    };
    let mut guard = CatalogProbeGuard {
        state,
        id,
        // Stay fail-closed if the discovery future itself unwinds before it
        // can report cleanup. The guard then hands over any boundary that was
        // already captured instead of dropping the only re-checkable handle.
        retain: true,
        retained: None,
    };
    let result = load_catalog_inner(
        state,
        parsed,
        definition,
        CatalogLaunch {
            program,
            args,
            model,
        },
        cancel,
        &mut guard.retained,
    )
    .await;
    guard.retain = retains_catalog_probe(&result);
    result.map_err(|failure| failure.message)
}

/// A probe must stay registered when its cleanup is unconfirmed. The retained
/// containment (when the adapter could hand one over) lets a later close
/// re-check the tree instead of blocking exit forever.
fn retains_catalog_probe(result: &Result<AgentCatalogView, heron_agent::SessionFailure>) -> bool {
    matches!(result, Err(failure) if !failure.cleanup_confirmed)
}

/// An Agent session must stay registered when its cleanup is unconfirmed,
/// whether it returned an outcome or a failure.
fn retains_agent_session(
    result: &Result<heron_agent::SessionOutcome, heron_agent::SessionFailure>,
) -> bool {
    match result {
        Ok(outcome) => !outcome.cleanup_confirmed,
        Err(failure) => !failure.cleanup_confirmed,
    }
}

async fn load_catalog_inner(
    state: &AppState,
    parsed: Runtime,
    definition: &'static heron_agent::RuntimeDef,
    launch: CatalogLaunch,
    cancel: Arc<AtomicBool>,
    retained: &mut Option<heron_process::Containment>,
) -> Result<AgentCatalogView, heron_agent::SessionFailure> {
    let CatalogLaunch {
        program,
        args,
        model,
    } = launch;
    // ACP session/new can perform a provider round trip before it returns the
    // model list; OpenCode took 13 to 36 seconds in local measurements. Match
    // the 120-second wait the settings panel uses, so a slow provider is
    // reported as an error instead of a timeout.
    const CATALOG_TIMEOUT_SECS: u64 = 120;
    let permission =
        PermissionPolicy::parse(&state.agent_permission()).unwrap_or(PermissionPolicy::Ask);
    let mut catalog = AgentCatalogView {
        models: Vec::new(),
        config_options: Vec::new(),
        discovery_error: None,
    };
    match definition.models {
        ModelSource::Acp => {
            let cwd = state
                .project_root()
                .unwrap_or_else(|| state.data_dir.clone());
            let request = SessionRequest {
                runtime: parsed,
                program: program.clone(),
                args: args.clone(),
                cwd: cwd.clone(),
                prompt: String::new(),
                timeout_secs: CATALOG_TIMEOUT_SECS,
                model: model.clone(),
                reasoning: None,
                config: Vec::new(),
                permission,
            };
            let plan = heron_agent::launch_plan(definition, &request)
                .map_err(heron_agent::SessionFailure::confirmed)?;
            let program = heron_agent::resolve_acp_program(&plan.program)
                .map_err(heron_agent::SessionFailure::confirmed)?;
            let discovered = heron_agent::list_catalog_with_retention(
                heron_agent::AcpRequest {
                    program,
                    args: plan.args,
                    cwd,
                    prompt: String::new(),
                    timeout_secs: CATALOG_TIMEOUT_SECS,
                    model,
                    reasoning: None,
                    config: Vec::new(),
                    permission,
                },
                cancel.clone(),
                retained,
            )
            .await?;
            catalog.models = discovered
                .models
                .into_iter()
                .map(|model| AgentModelView {
                    id: model.id,
                    name: model.name,
                    current: model.current,
                    default_reasoning: model.default_reasoning,
                    reasoning_levels: model
                        .reasoning_values
                        .into_iter()
                        .map(|value| AgentReasoningValueView {
                            id: value.value,
                            name: value.name,
                        })
                        .collect(),
                })
                .collect();
            catalog.config_options = discovered
                .config_options
                .into_iter()
                .map(|option| AgentConfigOptionView {
                    id: option.id,
                    name: option.name,
                    description: option.description,
                    category: option.category,
                    kind: option.kind,
                    current: option.current,
                    values: option
                        .values
                        .into_iter()
                        .map(|value| AgentReasoningValueView {
                            id: value.value,
                            name: value.name,
                        })
                        .collect(),
                })
                .collect();
        }
        ModelSource::CodexCatalog => {
            let (program, args) = codex_list_command(&program, &args);
            let output =
                run_capture(program, args, state.data_dir.clone(), 30, cancel.clone()).await?;
            catalog.models =
                parse_codex_models(&output).map_err(heron_agent::SessionFailure::confirmed)?;
        }
        ModelSource::PiList => {
            let output = run_capture(
                program,
                vec!["--list-models".to_string()],
                state.data_dir.clone(),
                30,
                cancel.clone(),
            )
            .await?;
            catalog.models = parse_pi_models(&output);
        }
        ModelSource::None => {}
    }
    Ok(catalog)
}

fn codex_list_command(program: &std::path::Path, args: &[String]) -> (PathBuf, Vec<String>) {
    if let Some((node, script)) = heron_agent::resolve_node_shim(program) {
        return (
            node,
            vec![
                script.display().to_string(),
                "debug".to_string(),
                "models".to_string(),
            ],
        );
    }
    if program
        .file_name()
        .is_some_and(|name| name.to_string_lossy().eq_ignore_ascii_case("node.exe"))
        && args
            .first()
            .is_some_and(|arg| arg.to_ascii_lowercase().ends_with(".js"))
    {
        return (
            program.to_path_buf(),
            vec![args[0].clone(), "debug".to_string(), "models".to_string()],
        );
    }
    (
        program.to_path_buf(),
        vec!["debug".to_string(), "models".to_string()],
    )
}

fn parse_codex_models(output: &str) -> Result<Vec<AgentModelView>, String> {
    let value: serde_json::Value = serde_json::from_str(output.trim())
        .map_err(|error| format!("无法解析 Codex 模型目录: {error}"))?;
    let models = value
        .get("models")
        .and_then(|value| value.as_array())
        .ok_or_else(|| "Codex 模型目录缺少 models 字段".to_string())?;
    let mut seen = HashSet::new();
    Ok(models
        .iter()
        .filter(|model| model.get("visibility").and_then(|value| value.as_str()) == Some("list"))
        .filter_map(|model| {
            let id = model.get("slug").and_then(|value| value.as_str())?;
            if !seen.insert(id.to_string()) {
                return None;
            }
            let name = model
                .get("display_name")
                .and_then(|value| value.as_str())
                .unwrap_or(id);
            let default_reasoning = model
                .get("default_reasoning_level")
                .and_then(|value| value.as_str())
                .map(str::to_string);
            let reasoning_levels = model
                .get("supported_reasoning_levels")
                .and_then(|value| value.as_array())
                .map(|levels| {
                    levels
                        .iter()
                        .filter_map(|level| {
                            let id = level.get("effort").and_then(|value| value.as_str())?;
                            let name = level
                                .get("description")
                                .and_then(|value| value.as_str())
                                .filter(|value| !value.trim().is_empty())
                                .unwrap_or(id);
                            Some(AgentReasoningValueView {
                                id: id.to_string(),
                                name: name.to_string(),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            Some(AgentModelView {
                id: id.to_string(),
                name: name.to_string(),
                current: false,
                default_reasoning,
                reasoning_levels,
            })
        })
        .collect())
}

fn parse_pi_models(output: &str) -> Vec<AgentModelView> {
    let mut seen = HashSet::new();
    output
        .lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let provider = parts.next()?;
            let model = parts.next()?;
            if provider == "provider" || provider.starts_with('[') || model == "model" {
                return None;
            }
            let id = format!("{provider}/{model}");
            if !seen.insert(id.clone()) {
                return None;
            }
            Some(AgentModelView {
                id,
                name: model.to_string(),
                current: false,
                default_reasoning: None,
                reasoning_levels: Vec::new(),
            })
        })
        .collect()
}

async fn run_capture(
    program: PathBuf,
    args: Vec<String>,
    cwd: PathBuf,
    timeout_secs: u64,
    cancel: Arc<AtomicBool>,
) -> Result<String, heron_agent::SessionFailure> {
    tauri::async_runtime::spawn_blocking(move || {
        run_capture_blocking(&program, &args, &cwd, timeout_secs, &cancel)
    })
    .await
    .map_err(|error| {
        // The blocking task owned the child process, so a panic or runtime
        // shutdown leaves its cleanup unconfirmed.
        heron_agent::SessionFailure::unconfirmed(format!("读取模型列表任务异常结束: {error}"))
    })?
}

fn run_capture_blocking(
    program: &std::path::Path,
    args: &[String],
    cwd: &std::path::Path,
    timeout_secs: u64,
    cancel: &AtomicBool,
) -> Result<String, heron_agent::SessionFailure> {
    let mut command =
        agent_command(program, args).map_err(heron_agent::SessionFailure::confirmed)?;
    let mut child = ContainedChild::spawn(
        command
            .current_dir(cwd)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped()),
    )
    .map_err(|error| heron_agent::SessionFailure::confirmed(format!("无法启动 Agent: {error}")))?;
    // Catalog stdout is a complete document that is parsed whole, so it uses
    // the data cap and fails clearly instead of being truncated. Stderr is
    // only a display tail.
    let stdout_handle = child.take_stdout().map(|pipe| {
        thread::spawn(move || heron_agent::read_stream_data(pipe, heron_agent::STREAM_DATA_LIMIT))
    });
    let stderr_handle = child.take_stderr().map(|pipe| {
        thread::spawn(move || heron_agent::read_stream_tail(pipe, heron_agent::STREAM_TAIL_LIMIT))
    });
    let deadline = Instant::now() + Duration::from_secs(timeout_secs.max(1));
    let mut cancelled = false;
    let (status, cleanup_error) = loop {
        if let Some(status) = child.try_wait().map_err(|error| {
            heron_agent::SessionFailure::unconfirmed(format!("无法等待 Agent 退出: {error}"))
        })? {
            break (Some(status), child.cleanup_after_exit().err());
        }
        if cancel.load(Ordering::Relaxed) {
            cancelled = true;
            break (None, child.terminate().err());
        }
        if Instant::now() >= deadline {
            break (None, child.terminate().err());
        }
        thread::sleep(Duration::from_millis(50));
    };
    if cleanup_error.is_some() {
        drop(child);
    }
    // Keep the three reader outcomes distinct: a completed capture, a
    // capture that reported an internal error, and a reader thread that
    // panicked. The last two must fail the catalog instead of surfacing as
    // an empty model list.
    let stdout = stdout_handle.map(|handle| handle.join());
    let stderr = stderr_handle
        .and_then(|handle| handle.join().ok())
        .unwrap_or_default();
    if let Some(error) = cleanup_error {
        let message = if cancelled {
            "读取模型列表已取消".to_string()
        } else if status.is_none() {
            format!("读取模型列表超过 {timeout_secs} 秒")
        } else {
            "读取模型列表会话已结束".to_string()
        };
        return Err(heron_agent::SessionFailure::unconfirmed(format!(
            "{message}；进程树清理未确认: {error}"
        )));
    }
    if cancelled {
        return Err(heron_agent::SessionFailure::confirmed("读取模型列表已取消"));
    }
    if status.is_none() {
        return Err(heron_agent::SessionFailure::confirmed(format!(
            "读取模型列表超过 {timeout_secs} 秒"
        )));
    }
    let status = status.expect("timeout returned above");
    if status.success() {
        match stdout {
            Some(Ok(Ok(bytes))) => Ok(String::from_utf8_lossy(&bytes).to_string()),
            Some(Ok(Err(error))) => Err(heron_agent::SessionFailure::confirmed(format!(
                "读取模型列表失败: {error}"
            ))),
            Some(Err(join_error)) => Err(heron_agent::SessionFailure::confirmed(format!(
                "读取模型列表失败: {join_error:?}"
            ))),
            None => Ok(String::new()),
        }
    } else {
        Err(heron_agent::SessionFailure::confirmed(format!(
            "读取模型列表失败: {}",
            stderr.trim().chars().take(500).collect::<String>()
        )))
    }
}

struct AgentRunGuard<'a> {
    state: &'a AppState,
    /// Set while `run_session` is executing. A panic at that time must keep
    /// the session registered and hand over any captured boundary, because
    /// the process may still be running and no result will report it.
    running: bool,
    /// Keep the session registered when its process tree could not be
    /// confirmed gone. The next close attempt then still sees it and refuses
    /// to exit, instead of releasing the project while an Agent may still be
    /// running in it.
    retain: bool,
    /// The containment boundary handed over by an ACP session whose cleanup
    /// was unconfirmed. The guard owns it so a panic still hands it to
    /// `AppState` for a later close to re-check.
    retained: Option<heron_process::Containment>,
}

impl Drop for AgentRunGuard<'_> {
    fn drop(&mut self) {
        if self.retain || self.running {
            if let Some(containment) = self.retained.take() {
                self.state.retain_agent_cleanup(containment);
            }
            eprintln!("Agent 会话进程树清理未确认，保持会话注册");
            return;
        }
        if let Ok(mut active) = self.state.agent_cancel.lock() {
            *active = None;
        }
    }
}

struct CatalogProbeGuard<'a> {
    state: &'a AppState,
    id: u64,
    /// Keep the probe registered when its process tree could not be
    /// confirmed gone. The next close attempt then still sees it and refuses
    /// to exit, instead of releasing the project while a discovery process
    /// may still be running in it.
    retain: bool,
    /// The containment boundary handed over by an ACP probe whose cleanup is
    /// unconfirmed. The guard owns it so a panic still hands it to `AppState`
    /// for a later close to re-check.
    retained: Option<heron_process::Containment>,
}

impl Drop for CatalogProbeGuard<'_> {
    fn drop(&mut self) {
        if self.retain {
            if let Some(containment) = self.retained.take() {
                self.state.retain_catalog_cleanup(self.id, containment);
            }
            eprintln!("模型发现进程树清理未确认，保持探测注册");
            return;
        }
        self.state.finish_catalog_probe(self.id);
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
    run_at(state, Runtime::Acp, cwd, prompt, on_event).await
}

pub async fn run_project_acp(
    state: &AppState,
    prompt: &str,
    on_event: Option<tauri::ipc::Channel<AgentEvent>>,
) -> Result<AgentAcpView, String> {
    let cwd = state
        .project_root()
        .ok_or_else(|| "请先打开一个项目".to_string())?;
    run_at(state, Runtime::Acp, cwd, prompt, on_event).await
}

pub async fn run_project_session(
    state: &AppState,
    prompt: &str,
    on_event: Option<tauri::ipc::Channel<AgentEvent>>,
) -> Result<AgentAcpView, String> {
    let cwd = state
        .project_root()
        .ok_or_else(|| "请先打开一个项目".to_string())?;
    let configured = state.agent_runtime();
    let runtime =
        Runtime::parse(&configured).ok_or_else(|| format!("未知 Agent 运行时: {configured}"))?;
    run_at(state, runtime, cwd, prompt, on_event).await
}

const PROBE_PROMPT: &str = "Reply with exactly OK.";

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct AgentProbeView {
    pub ok: bool,
    pub runtime: String,
    pub text: String,
    pub stop_reason: Option<String>,
    pub error: Option<String>,
}

pub async fn probe(
    state: &AppState,
    runtime: String,
    program: Option<String>,
    args: Vec<String>,
    model: Option<String>,
) -> AgentProbeView {
    let runtime_name = runtime.clone();
    let Some(parsed) = Runtime::parse(runtime.trim()) else {
        return probe_failure(runtime_name, format!("未知 Agent 运行时: {runtime}"));
    };
    let (program, args) = match program {
        Some(value) if !value.trim().is_empty() => {
            let path = PathBuf::from(value);
            if !path.is_file() {
                return probe_failure(
                    runtime_name,
                    format!("Agent 程序不存在: {}", path.display()),
                );
            }
            (path, args)
        }
        _ => {
            let (program, args) = state.agent_config_for(parsed.def().id);
            let Some(program) = program else {
                return probe_failure(runtime_name, "请先选择 Agent 程序".to_string());
            };
            (program, args)
        }
    };
    let settings = state.agent_settings(parsed.def().id);
    match run_at_with(
        state,
        parsed,
        program,
        args,
        state.data_dir.clone(),
        PROBE_PROMPT,
        60,
        model.or_else(|| settings.model.clone()),
        settings.reasoning.clone(),
        settings.config.clone(),
        None,
    )
    .await
    {
        Ok(outcome) if !outcome.text.trim().is_empty() => AgentProbeView {
            ok: true,
            runtime: runtime_name,
            text: outcome.text,
            stop_reason: outcome.stop_reason,
            error: None,
        },
        Ok(outcome) => AgentProbeView {
            ok: false,
            runtime: runtime_name,
            text: outcome.text,
            stop_reason: outcome.stop_reason,
            error: Some("Agent 没有返回文本".to_string()),
        },
        Err(error) => probe_failure(runtime_name, error),
    }
}

fn probe_failure(runtime: String, error: String) -> AgentProbeView {
    AgentProbeView {
        ok: false,
        runtime,
        text: String::new(),
        stop_reason: None,
        error: Some(error),
    }
}

fn normalize_project_change_path(root: &Path, path: &str) -> String {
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

async fn run_at(
    state: &AppState,
    runtime: Runtime,
    cwd: PathBuf,
    prompt: &str,
    on_event: Option<tauri::ipc::Channel<AgentEvent>>,
) -> Result<AgentAcpView, String> {
    let settings = state.agent_settings(runtime.as_str());
    let program = settings
        .program
        .clone()
        .map(PathBuf::from)
        .ok_or_else(|| "请先在设置中配置 Agent 程序与参数".to_string())?;
    run_at_with(
        state,
        runtime,
        program,
        settings.args.clone(),
        cwd,
        prompt,
        300,
        settings.model.clone(),
        settings.reasoning.clone(),
        settings.config.clone(),
        on_event,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn run_at_with(
    state: &AppState,
    runtime: Runtime,
    program: PathBuf,
    args: Vec<String>,
    cwd: PathBuf,
    prompt: &str,
    timeout_secs: u64,
    model: Option<String>,
    reasoning: Option<String>,
    config: Vec<heron_agent::SessionConfigSelection>,
    on_event: Option<tauri::ipc::Channel<AgentEvent>>,
) -> Result<AgentAcpView, String> {
    if !program.is_file() {
        return Err(format!("Agent 程序不存在: {}", program.display()));
    }
    let event_root = cwd.clone();
    let result_root = cwd.clone();
    let cancel = Arc::new(AtomicBool::new(false));
    {
        // Register under the project transition so a close attempt either
        // waits for this session or refuses it, never misses it.
        let _transition = state
            .project_transition
            .lock()
            .map_err(|_| "project transition lock is poisoned".to_string())?;
        state.ensure_open_for_work()?;
        let mut active = state
            .agent_cancel
            .lock()
            .map_err(|error| error.to_string())?;
        if active.is_some() {
            return Err("已有 Agent 会话正在运行".to_string());
        }
        *active = Some(cancel.clone());
    }
    let mut guard = AgentRunGuard {
        state,
        running: false,
        retain: false,
        retained: None,
    };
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
    guard.running = true;
    let result = heron_agent::run_session(
        SessionRequest {
            runtime,
            program,
            args,
            cwd,
            prompt: prompt.to_string(),
            timeout_secs,
            model,
            reasoning,
            config,
            permission: PermissionPolicy::parse(&state.agent_permission())
                .unwrap_or(PermissionPolicy::Ask),
        },
        std::sync::Arc::new(move |kind, value| {
            if let Some(channel) = &on_event {
                let value = if kind == "diff" {
                    match serde_json::from_str::<serde_json::Value>(value) {
                        Ok(mut payload) => {
                            if let Some(path) = payload.get("path").and_then(|item| item.as_str()) {
                                payload["path"] = serde_json::Value::String(
                                    normalize_project_change_path(&event_root, path),
                                );
                            }
                            payload.to_string()
                        }
                        Err(_) => value.to_string(),
                    }
                } else {
                    value.to_string()
                };
                let _ = channel.send(AgentEvent {
                    kind: kind.to_string(),
                    value,
                });
            }
        }),
        cancel,
        permissions,
        &mut guard.retained,
    )
    .await;
    guard.running = false;
    guard.retain = retains_agent_session(&result);
    let outcome = result.map_err(|failure| failure.message)?;
    Ok(AgentAcpView {
        text: outcome.text,
        stop_reason: outcome.stop_reason,
        notices: outcome.notices,
        changes: outcome
            .changes
            .into_iter()
            .map(|change| AgentChange {
                path: normalize_project_change_path(&result_root, &change.path),
                old_text: change.old_text,
                new_text: change.new_text,
                applied: change.applied,
                tool_call_id: change.tool_call_id,
            })
            .collect(),
    })
}

/// Remove the Pi session owned by the open project so the next turn starts
/// without prior agent context. The UI transcript is stored separately.
pub fn reset_project_session(state: &AppState) -> Result<bool, String> {
    let Some(root) = state.project_root() else {
        return Ok(false);
    };
    clear_pi_session(&root)
}

fn clear_pi_session(root: &Path) -> Result<bool, String> {
    let root = root
        .canonicalize()
        .map_err(|error| format!("无法读取项目目录: {error}"))?;
    let directory = root.join(".heron").join("agent").join("pi");
    if !directory.exists() {
        return Ok(false);
    }
    let target = directory
        .canonicalize()
        .map_err(|error| format!("无法读取 Pi 会话目录: {error}"))?;
    if !target.starts_with(&root) {
        return Err("拒绝清理项目目录之外的 Pi 会话".to_string());
    }
    std::fs::remove_dir_all(&target).map_err(|error| format!("无法清理 Pi 会话: {error}"))?;
    Ok(true)
}

pub fn run(
    state: &AppState,
    plugin_id: Option<&str>,
    prompt: &str,
) -> Result<AgentRunView, String> {
    run_with_timeout(state, plugin_id, prompt, 180)
}

fn run_with_timeout(
    state: &AppState,
    plugin_id: Option<&str>,
    prompt: &str,
    timeout_secs: u64,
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
    let mut command = agent_command(&program, &args)?;
    let mut child = ContainedChild::spawn(
        command
            .current_dir(cwd)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped()),
    )
    .map_err(|error| format!("无法启动 Agent: {error}"))?;
    let read_pipe = |pipe: Box<dyn Read + Send>| {
        thread::spawn(move || heron_agent::read_stream_tail(pipe, heron_agent::STREAM_TAIL_LIMIT))
    };
    let stdout_handle = child.take_stdout().map(|pipe| read_pipe(Box::new(pipe)));
    let stderr_handle = child.take_stderr().map(|pipe| read_pipe(Box::new(pipe)));
    let deadline = Instant::now() + Duration::from_secs(timeout_secs.max(1));
    let (exit_code, timed_out, cleanup_error) = loop {
        if let Some(status) = child.try_wait().map_err(|error| error.to_string())? {
            break (status.code(), false, child.cleanup_after_exit().err());
        }
        if Instant::now() >= deadline {
            break (None, true, child.terminate().err());
        }
        thread::sleep(Duration::from_millis(100));
    };
    if cleanup_error.is_some() {
        drop(child);
    }
    let stdout = stdout_handle
        .and_then(|handle| handle.join().ok())
        .unwrap_or_default();
    if let Some(error) = cleanup_error {
        return Err(format!("Agent 进程树清理未确认: {error}"));
    }
    let stderr = stderr_handle
        .and_then(|handle| handle.join().ok())
        .unwrap_or_default();
    let trim = |value: String| {
        const LIMIT: usize = heron_agent::STREAM_TAIL_LIMIT;
        if value.len() > LIMIT {
            let mut start = value.len() - LIMIT;
            while !value.is_char_boundary(start) {
                start += 1;
            }
            value[start..].to_string()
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
    use std::process::Command;

    const FAKE: &str = r#"
import sys
prompt = sys.argv[1] if len(sys.argv) > 1 else ""
print(f"echo:{prompt}")
"#;

    #[test]
    fn normalizes_absolute_agent_paths_within_the_project() {
        let root = Path::new(r"C:\work\proj");
        assert_eq!(
            normalize_project_change_path(root, r"C:\work\proj\src\a.py"),
            "src/a.py"
        );
        assert_eq!(
            normalize_project_change_path(Path::new(r"C:\work\proj\"), r"src\a.py"),
            "src/a.py"
        );
        assert_eq!(
            normalize_project_change_path(Path::new(r"C:\work\proj\"), r"C:\work\proj\src\a.py"),
            "src/a.py"
        );
        assert_eq!(
            normalize_project_change_path(root, r"c:\WORK\PROJ\src\a.py"),
            "src/a.py"
        );
        assert_eq!(
            normalize_project_change_path(Path::new(r"\\?\C:\work\proj"), r"C:\work\proj\src\a.py"),
            "src/a.py"
        );
        assert_eq!(
            normalize_project_change_path(root, r"\\?\C:\work\proj\src\a.py"),
            "src/a.py"
        );
        assert_eq!(
            normalize_project_change_path(Path::new("/tmp/proj"), "/tmp/proj/src/a.py"),
            "src/a.py"
        );
    }

    #[test]
    fn keeps_outside_and_sibling_paths_absolute_and_rejectable() {
        let root = Path::new(r"C:\work\proj");
        assert_eq!(
            normalize_project_change_path(root, r"C:\work\proj-extra\a.py"),
            "C:/work/proj-extra/a.py"
        );
        assert_eq!(
            normalize_project_change_path(root, r"D:\other\a.py"),
            "D:/other/a.py"
        );
        assert_eq!(
            normalize_project_change_path(root, r"..\outside\a.py"),
            "../outside/a.py"
        );
    }

    fn python() -> PathBuf {
        let output = Command::new("uv")
            .args(["python", "find"])
            .output()
            .expect("uv is required for agent tests");
        assert!(output.status.success());
        PathBuf::from(String::from_utf8(output.stdout).unwrap().trim())
    }

    /// A portable child that stays alive until its containment is terminated.
    fn sleeper_command() -> Command {
        #[cfg(windows)]
        {
            let mut command = Command::new("cmd");
            command.args(["/C", "ping -n 60 127.0.0.1 > NUL"]);
            command
        }
        #[cfg(unix)]
        {
            let mut command = Command::new("sh");
            command.args(["-c", "sleep 60"]);
            command
        }
    }

    fn wait_for_pid(path: &Path) -> u32 {
        // A cold, fully parallel suite can delay the launcher's Python start
        // past ten seconds; the wait is setup, not the behavior under test.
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
                "descendant process {pid} survived Agent probe cleanup"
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

    fn descendant_launcher(temp: &Path, pid_file: &Path) -> (PathBuf, Vec<String>) {
        let script = temp.join("fake_agent_with_descendant.py");
        std::fs::write(
            &script,
            include_str!(
                "../../../crates/heron-agent/tests/fixtures/fake_agent_with_descendant.py"
            ),
        )
        .unwrap();
        #[cfg(windows)]
        {
            let launcher = temp.join("fake-probe.cmd");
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
        }
        #[cfg(not(windows))]
        {
            (
                python(),
                vec![script.display().to_string(), pid_file.display().to_string()],
            )
        }
    }

    #[test]
    fn runtime_capability_command_exposes_actual_states() {
        let runtimes = list_runtime_capabilities();
        for (id, plugins, mcp) in [
            ("acp", "not_integrated", "not_integrated"),
            ("codex", "runtime_managed", "runtime_managed"),
            ("codex-app-server", "runtime_managed", "runtime_managed"),
        ] {
            let runtime = runtimes.iter().find(|item| item.runtime == id).unwrap();
            assert_eq!(runtime.tools.state, "session_events");
            assert_eq!(runtime.plugins.state, plugins);
            assert_eq!(runtime.mcp.state, mcp);
            assert!(runtime.tools.detail.contains("类型识别有限"));
        }
    }

    #[test]
    fn clears_the_project_pi_session() {
        let temp = tempfile::tempdir().unwrap();
        let session = temp.path().join(".heron/agent/pi");
        std::fs::create_dir_all(&session).unwrap();
        std::fs::write(session.join("heron.jsonl"), "{}").unwrap();
        assert!(clear_pi_session(temp.path()).unwrap());
        assert!(!session.exists());
        assert!(!clear_pi_session(temp.path()).unwrap());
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
                None,
            )
            .unwrap();
        let result = run(&state, None, "explain this code").unwrap();
        assert_eq!(result.exit_code, Some(0));
        assert!(result.stdout.contains("explain this code"));
        assert!(run(&state, None, "   ").is_err());
    }

    #[test]
    fn trims_agent_output_at_a_utf8_boundary() {
        const FAKE: &str = r#"
import sys
sys.stdout.buffer.write(b"A" + "中".encode("utf-8") * 70000)
"#;
        let temp = tempfile::tempdir().unwrap();
        let script = temp.path().join("fake_large_agent.py");
        std::fs::write(&script, FAKE).unwrap();
        let state =
            AppState::new(temp.path().to_path_buf(), temp.path().to_path_buf(), None).unwrap();
        state
            .set_agent(
                Some(python().display().to_string()),
                vec![script.display().to_string()],
                None,
            )
            .unwrap();
        let result = run(&state, None, "large").unwrap();
        assert!(result.stdout.len() <= 200_000);
        // Lossy decoding would introduce U+FFFD if the pipe bytes were not UTF-8.
        assert!(!result.stdout.contains('\u{FFFD}'));
        assert!(result.stdout.starts_with('中'));
        assert!(result.stdout.chars().all(|character| character == '中'));
    }

    #[test]
    fn keeps_a_large_model_catalog_whole() {
        const FAKE: &str = r#"
import json, sys
models = [
    {
        "slug": f"model-{index}",
        "display_name": f"Model {index} " + "x" * 2000,
        "visibility": "list",
        "default_reasoning_level": "medium",
        "supported_reasoning_levels": [{"effort": "medium", "description": "balanced"}],
    }
    for index in range(150)
]
json.dump({"models": models}, sys.stdout)
"#;
        let temp = tempfile::tempdir().unwrap();
        let script = temp.path().join("fake_large_catalog.py");
        std::fs::write(&script, FAKE).unwrap();
        let cancel = AtomicBool::new(false);
        let output = run_capture_blocking(
            &python(),
            &[script.display().to_string()],
            temp.path(),
            30,
            &cancel,
        )
        .unwrap();
        assert!(output.len() > 200_000, "fixture is not over the tail bound");
        let models = parse_codex_models(&output).unwrap();
        assert_eq!(models.len(), 150);
        assert_eq!(models[0].id, "model-0");
    }

    #[test]
    fn rejects_a_model_catalog_over_the_data_cap() {
        const FAKE: &str = r#"
import sys
sys.stdout.write("x" * (17 * 1024 * 1024))
"#;
        let temp = tempfile::tempdir().unwrap();
        let script = temp.path().join("fake_oversized_catalog.py");
        std::fs::write(&script, FAKE).unwrap();
        let cancel = AtomicBool::new(false);
        let error = run_capture_blocking(
            &python(),
            &[script.display().to_string()],
            temp.path(),
            30,
            &cancel,
        )
        .unwrap_err();
        let limit = heron_agent::STREAM_DATA_LIMIT.to_string();
        assert!(
            error.message.contains("数据上限") && error.message.contains(&limit),
            "unexpected error: {}",
            error.message
        );
        assert!(error.cleanup_confirmed, "{}", error.message);
    }

    #[test]
    fn model_probe_timeout_kills_the_launcher_child_tree() {
        let temp = tempfile::tempdir().unwrap();
        let pid_file = temp.path().join("descendant.pid");
        let (program, args) = descendant_launcher(temp.path(), &pid_file);
        let cancel = Arc::new(AtomicBool::new(false));
        // The launcher writes its descendant pid only after a cold Python
        // start. Match wait_for_pid's 30-second cold-start bound so the probe
        // cannot time out before there is a descendant to prove gone. Each
        // timeout test runs for the full timeout; the two timeout tests run
        // in parallel, so together they cost one timeout.
        let error = run_capture_blocking(&program, &args, temp.path(), 30, &cancel).unwrap_err();
        assert!(error.message.contains("超过"), "{}", error.message);
        assert!(error.cleanup_confirmed, "{}", error.message);
        assert_process_gone(wait_for_pid(&pid_file));
    }

    #[test]
    fn model_probe_cancellation_kills_the_launcher_child_tree() {
        let temp = tempfile::tempdir().unwrap();
        let pid_file = temp.path().join("descendant.pid");
        let (program, args) = descendant_launcher(temp.path(), &pid_file);
        let cancel = Arc::new(AtomicBool::new(false));
        std::thread::scope(|scope| {
            let trigger = cancel.clone();
            let ready = pid_file.clone();
            scope.spawn(move || {
                // Cancel only after the launcher has written a parseable
                // descendant pid, so the test observes a live tree being
                // terminated. wait_for_pid also rejects the empty file that
                // write_text creates before it writes the pid. Readiness is
                // setup, not the behavior under test, so it uses the same
                // 30-second cold-start bound.
                wait_for_pid(&ready);
                trigger.store(true, Ordering::Relaxed);
            });
            let error =
                run_capture_blocking(&program, &args, temp.path(), 30, &cancel).unwrap_err();
            assert!(error.message.contains("取消"), "{}", error.message);
            assert!(error.cleanup_confirmed, "{}", error.message);
        });
        assert_process_gone(wait_for_pid(&pid_file));
    }

    #[test]
    fn legacy_agent_timeout_kills_the_launcher_child_tree() {
        let temp = tempfile::tempdir().unwrap();
        let pid_file = temp.path().join("descendant.pid");
        let (program, args) = descendant_launcher(temp.path(), &pid_file);
        let state =
            AppState::new(temp.path().to_path_buf(), temp.path().to_path_buf(), None).unwrap();
        state
            .set_agent(Some(program.display().to_string()), args, None)
            .unwrap();
        // As in the model-probe timeout above, match wait_for_pid's
        // 30-second cold-start bound so the descendant exists before the
        // timeout fires. It runs for the full timeout, in parallel with the
        // model-probe timeout test.
        let result = run_with_timeout(&state, None, "wait", 30).unwrap();
        assert!(result.timed_out);
        assert_process_gone(wait_for_pid(&pid_file));
    }

    #[test]
    fn refuses_agent_start_while_closing() {
        let temp = tempfile::tempdir().unwrap();
        let state =
            AppState::new(temp.path().to_path_buf(), temp.path().to_path_buf(), None).unwrap();
        assert!(state.begin_close());
        let error = tauri::async_runtime::block_on(run_at_with(
            &state,
            Runtime::Acp,
            python(),
            Vec::new(),
            temp.path().to_path_buf(),
            "prompt",
            1,
            None,
            None,
            Vec::new(),
            None,
        ))
        .unwrap_err();
        assert!(error.contains("正在关闭"), "{error}");
        assert!(!state.has_active_agents());
    }

    #[test]
    fn keeps_the_agent_session_registered_when_cleanup_is_unconfirmed() {
        let temp = tempfile::tempdir().unwrap();
        let state =
            AppState::new(temp.path().to_path_buf(), temp.path().to_path_buf(), None).unwrap();
        *state.agent_cancel.lock().unwrap() = Some(Arc::new(AtomicBool::new(false)));
        drop(AgentRunGuard {
            state: &state,
            running: false,
            retain: true,
            retained: None,
        });
        assert!(
            state.has_active_agents(),
            "unconfirmed cleanup must keep the session visible to close"
        );
        drop(AgentRunGuard {
            state: &state,
            running: false,
            retain: false,
            retained: None,
        });
        assert!(
            !state.has_active_agents(),
            "confirmed cleanup must release the session slot"
        );
    }

    #[test]
    fn a_panic_during_the_session_keeps_it_registered() {
        let temp = tempfile::tempdir().unwrap();
        let state =
            AppState::new(temp.path().to_path_buf(), temp.path().to_path_buf(), None).unwrap();
        *state.agent_cancel.lock().unwrap() = Some(Arc::new(AtomicBool::new(false)));
        // An unwind inside run_session reaches Drop without a result, so the
        // running flag must keep the session visible to close.
        drop(AgentRunGuard {
            state: &state,
            running: true,
            retain: false,
            retained: None,
        });
        assert!(
            state.has_active_agents(),
            "a panicking session must stay registered"
        );
    }

    #[test]
    fn unconfirmed_agent_cleanup_hands_its_boundary_to_app_state() {
        let temp = tempfile::tempdir().unwrap();
        let state =
            AppState::new(temp.path().to_path_buf(), temp.path().to_path_buf(), None).unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        *state.agent_cancel.lock().unwrap() = Some(cancel.clone());

        // The boundary an ACP session would have retained.
        let mut command = sleeper_command();
        heron_process::Containment::prepare(&mut command);
        let mut child = command.spawn().unwrap();
        let containment = heron_process::Containment::attach(child.id()).unwrap();
        drop(AgentRunGuard {
            state: &state,
            running: false,
            retain: true,
            retained: Some(containment),
        });
        assert!(
            state.runs_unsettled(),
            "the session must stay registered for close to re-check"
        );

        std::thread::scope(|scope| {
            // Reap the killed direct child so a Unix zombie does not keep the
            // process group non-empty while close checks it.
            scope.spawn(|| {
                let _ = child.wait();
            });
            state.prepare_exit(true).unwrap();
        });
        assert!(cancel.load(Ordering::Relaxed));
        assert!(!state.has_active_agents());
        assert!(state.exit_ready());
    }

    #[test]
    fn refuses_catalog_load_while_closing() {
        let temp = tempfile::tempdir().unwrap();
        let state =
            AppState::new(temp.path().to_path_buf(), temp.path().to_path_buf(), None).unwrap();
        let (parsed, definition, program) =
            catalog_program(&state, "claude", Some(python().display().to_string())).unwrap();
        assert!(state.begin_close());
        let error = tauri::async_runtime::block_on(load_catalog(
            &state,
            parsed,
            definition,
            program,
            Vec::new(),
            None,
        ))
        .unwrap_err();
        assert!(error.contains("正在关闭"), "{error}");
        assert!(!state.runs_unsettled());
    }

    #[test]
    fn keeps_the_catalog_probe_registered_when_cleanup_is_unconfirmed() {
        let temp = tempfile::tempdir().unwrap();
        let state =
            AppState::new(temp.path().to_path_buf(), temp.path().to_path_buf(), None).unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        let id = state.begin_catalog_probe(cancel.clone()).unwrap();
        drop(CatalogProbeGuard {
            state: &state,
            id,
            retain: true,
            retained: None,
        });
        assert!(
            state.runs_unsettled(),
            "unconfirmed cleanup must keep the probe visible to close"
        );
        drop(CatalogProbeGuard {
            state: &state,
            id,
            retain: false,
            retained: None,
        });
        assert!(
            !state.runs_unsettled(),
            "confirmed cleanup must release the probe registration"
        );
        assert!(!cancel.load(Ordering::Relaxed));
    }

    #[test]
    fn catalog_probe_retention_follows_cleanup_confirmation() {
        let confirmed: Result<AgentCatalogView, heron_agent::SessionFailure> =
            Err(heron_agent::SessionFailure::confirmed("failed"));
        assert!(!retains_catalog_probe(&confirmed));
        let unconfirmed: Result<AgentCatalogView, heron_agent::SessionFailure> =
            Err(heron_agent::SessionFailure::unconfirmed("failed"));
        assert!(retains_catalog_probe(&unconfirmed));
        let ready: Result<AgentCatalogView, heron_agent::SessionFailure> = Ok(AgentCatalogView {
            models: Vec::new(),
            config_options: Vec::new(),
            discovery_error: None,
        });
        assert!(!retains_catalog_probe(&ready));
    }

    #[test]
    fn agent_session_retention_follows_cleanup_confirmation() {
        let confirmed_failure: Result<heron_agent::SessionOutcome, heron_agent::SessionFailure> =
            Err(heron_agent::SessionFailure::confirmed("failed"));
        assert!(!retains_agent_session(&confirmed_failure));
        let unconfirmed_failure: Result<heron_agent::SessionOutcome, heron_agent::SessionFailure> =
            Err(heron_agent::SessionFailure::unconfirmed("failed"));
        assert!(retains_agent_session(&unconfirmed_failure));

        let mut outcome = heron_agent::SessionOutcome {
            text: String::new(),
            stop_reason: None,
            notices: Vec::new(),
            changes: Vec::new(),
            cleanup_confirmed: true,
        };
        assert!(!retains_agent_session(&Ok(outcome.clone())));
        outcome.cleanup_confirmed = false;
        assert!(retains_agent_session(&Ok(outcome)));
    }

    #[test]
    fn unconfirmed_catalog_cleanup_hands_its_boundary_to_app_state() {
        let temp = tempfile::tempdir().unwrap();
        let state =
            AppState::new(temp.path().to_path_buf(), temp.path().to_path_buf(), None).unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        let id = state.begin_catalog_probe(cancel.clone()).unwrap();

        // The boundary a failed ACP probe would have retained.
        let mut command = sleeper_command();
        heron_process::Containment::prepare(&mut command);
        let mut child = command.spawn().unwrap();
        let containment = heron_process::Containment::attach(child.id()).unwrap();
        drop(CatalogProbeGuard {
            state: &state,
            id,
            retain: true,
            retained: Some(containment),
        });
        assert!(
            state.runs_unsettled(),
            "the probe must stay registered for close to re-check"
        );

        std::thread::scope(|scope| {
            // Reap the killed direct child so a Unix zombie does not keep the
            // process group non-empty while close checks it.
            scope.spawn(|| {
                let _ = child.wait();
            });
            state.prepare_exit(true).unwrap();
        });
        assert!(!state.runs_unsettled());
        assert!(state.exit_ready());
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
                None,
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
                None,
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
                None,
            )
            .unwrap();
        let outcome =
            tauri::async_runtime::block_on(run_project_acp(&state, "hello", None)).unwrap();
        assert_eq!(outcome.text, "stub reply: hello");
        state.close_project().unwrap();
        assert!(tauri::async_runtime::block_on(run_project_acp(&state, "hello", None)).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn runs_cmd_agent_without_argument_injection() {
        let temp = tempfile::tempdir().unwrap();
        let marker = temp.path().join("injected.txt");
        let bin = temp.path().join("with space");
        std::fs::create_dir_all(&bin).unwrap();
        let script = bin.join("fake-agent.cmd");
        std::fs::write(&script, "@echo off\r\nexit /b 7\r\n").unwrap();
        let state =
            AppState::new(temp.path().join("data"), temp.path().join("plugins"), None).unwrap();
        state
            .set_agent(
                Some(script.display().to_string()),
                vec!["{prompt}".to_string()],
                None,
            )
            .unwrap();
        let prompt = format!("hello & echo hacked > \"{}\"", marker.display());
        let result = run(&state, None, &prompt).unwrap();
        assert_eq!(result.exit_code, Some(7));
        assert!(!marker.exists());
    }

    #[test]
    fn probes_acp_agent_with_a_message() {
        const FAKE: &str =
            include_str!("../../../crates/heron-agent/tests/fixtures/fake_acp_agent.py");
        let temp = tempfile::tempdir().unwrap();
        let script = temp.path().join("fake_acp_agent.py");
        std::fs::write(&script, FAKE).unwrap();
        let state =
            AppState::new(temp.path().join("data"), temp.path().join("plugins"), None).unwrap();
        let view = tauri::async_runtime::block_on(probe(
            &state,
            "acp".to_string(),
            Some(python().display().to_string()),
            vec![script.display().to_string()],
            None,
        ));
        assert!(view.ok, "{:?}", view.error);
        assert!(view.text.contains("stub reply"));
    }

    #[test]
    fn rejects_batch_program_for_acp() {
        let temp = tempfile::tempdir().unwrap();
        let script = temp.path().join("fake-agent.cmd");
        std::fs::write(&script, "@echo off\r\n").unwrap();
        let state =
            AppState::new(temp.path().join("data"), temp.path().join("plugins"), None).unwrap();
        state
            .set_agent(Some(script.display().to_string()), Vec::new(), None)
            .unwrap();
        let error =
            tauri::async_runtime::block_on(run_acp(&state, None, "hello", None)).unwrap_err();
        assert!(error.contains(".cmd"));
    }

    #[test]
    fn parses_codex_model_catalog() {
        let models = parse_codex_models(
            r#"{"models":[
                {"slug":"group/cheap","display_name":"Cheap","visibility":"list","default_reasoning_level":"high","supported_reasoning_levels":[{"effort":"high","description":""},{"effort":"max"}]},
                {"slug":"hidden/model","display_name":"Hidden","visibility":"hide"},
                {"slug":"group/cheap","display_name":"Duplicate","visibility":"list"},
                {"slug":"gpt-test","display_name":"GPT Test","visibility":"list"}
            ]}"#,
        )
        .unwrap();
        assert_eq!(models.len(), 2);
        assert_eq!(models[0].id, "group/cheap");
        assert_eq!(models[0].name, "Cheap");
        assert_eq!(models[0].default_reasoning.as_deref(), Some("high"));
        assert_eq!(models[0].reasoning_levels[0].name, "high");
        assert_eq!(models[0].reasoning_levels[1].name, "max");
        assert_eq!(models[1].id, "gpt-test");
        assert!(models.iter().all(|model| !model.current));
    }

    #[test]
    fn parses_pi_model_table() {
        let models = parse_pi_models(
            "provider     model          context\nclip  gpt-5.5   272K\nclip  gpt-5.6  272K\n",
        );
        assert_eq!(models.len(), 2);
        assert_eq!(models[0].id, "clip/gpt-5.5");
        assert_eq!(models[1].name, "gpt-5.6");
    }
}
