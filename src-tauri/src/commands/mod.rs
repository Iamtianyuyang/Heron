pub mod agent;
pub mod error;
pub mod plugins;
pub mod runs;
pub mod settings;

use crate::commands::agent::{AgentAcpView, AgentEvent, AgentRunView};
use crate::commands::error::{CommandError, CommandResult};
use crate::commands::plugins::{PluginDetail, PluginList, SourceFile, SymbolSummary};
use crate::commands::runs::{
    ArtifactView, EventView, InputSelectionView, MetricView, ParamValue, RunView,
};
use crate::commands::settings::{EnvCheck, SettingsView};
use crate::state::AppState;
use std::collections::BTreeMap;

fn cmd<T>(result: Result<T, String>) -> CommandResult<T> {
    result.map_err(CommandError::from)
}

#[tauri::command]
#[specta::specta]
pub fn list_plugins(state: tauri::State<'_, AppState>) -> CommandResult<PluginList> {
    cmd(plugins::list(&state.plugins_root))
}

#[tauri::command]
#[specta::specta]
pub fn get_plugin(
    state: tauri::State<'_, AppState>,
    plugin_id: String,
) -> CommandResult<PluginDetail> {
    cmd(plugins::detail(&state.plugins_root, &plugin_id))
}

#[tauri::command]
#[specta::specta]
pub fn get_plugin_symbols(
    state: tauri::State<'_, AppState>,
    plugin_id: String,
) -> CommandResult<Vec<SymbolSummary>> {
    cmd(plugins::symbols(&state.plugins_root, &plugin_id))
}

#[tauri::command]
#[specta::specta]
pub async fn select_run_input(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    plugin_id: String,
    parameter: String,
) -> CommandResult<Option<InputSelectionView>> {
    cmd(runs::select_input(&app, &state, &plugin_id, &parameter).await)
}

#[tauri::command]
#[specta::specta]
pub fn start_run(
    state: tauri::State<'_, AppState>,
    plugin_id: String,
    parameters: BTreeMap<String, ParamValue>,
    on_event: tauri::ipc::Channel<EventView>,
) -> CommandResult<RunView> {
    cmd(runs::start(&state, &plugin_id, parameters, Some(on_event)))
}

#[tauri::command]
#[specta::specta]
pub fn get_run(state: tauri::State<'_, AppState>, run_id: String) -> CommandResult<RunView> {
    cmd(runs::get(&state, &run_id))
}

#[tauri::command]
#[specta::specta]
pub fn list_runs(
    state: tauri::State<'_, AppState>,
    plugin_id: Option<String>,
) -> CommandResult<Vec<RunView>> {
    cmd(runs::list(&state, plugin_id.as_deref()))
}

#[tauri::command]
#[specta::specta]
pub fn cancel_run(state: tauri::State<'_, AppState>, run_id: String) -> CommandResult<()> {
    cmd(runs::cancel(&state, &run_id))
}

#[tauri::command]
#[specta::specta]
pub fn get_run_events(
    state: tauri::State<'_, AppState>,
    run_id: String,
    after: u32,
) -> CommandResult<Vec<EventView>> {
    cmd(runs::events(&state, &run_id, after as u64))
}

#[tauri::command]
#[specta::specta]
pub fn list_run_artifacts(
    state: tauri::State<'_, AppState>,
    run_id: String,
) -> CommandResult<Vec<ArtifactView>> {
    cmd(runs::artifacts(&state, &run_id))
}

#[tauri::command]
#[specta::specta]
pub fn get_run_metrics(
    state: tauri::State<'_, AppState>,
    run_id: String,
) -> CommandResult<Vec<MetricView>> {
    cmd(runs::metrics(&state, &run_id))
}

#[tauri::command]
#[specta::specta]
pub fn read_run_log(
    state: tauri::State<'_, AppState>,
    run_id: String,
    stream: String,
) -> CommandResult<String> {
    cmd(runs::log(&state, &run_id, &stream))
}

#[tauri::command]
#[specta::specta]
pub fn read_artifact(
    state: tauri::State<'_, AppState>,
    run_id: String,
    name: String,
) -> CommandResult<String> {
    cmd(runs::artifact(&state, &run_id, &name))
}

#[tauri::command]
#[specta::specta]
pub async fn export_artifact(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    run_id: String,
    name: String,
) -> CommandResult<Option<String>> {
    use tauri_plugin_dialog::DialogExt;
    let (sender, receiver) = std::sync::mpsc::channel();
    app.dialog()
        .file()
        .set_file_name(&name)
        .save_file(move |path| {
            let _ = sender.send(path);
        });
    let Some(path) = receiver
        .recv()
        .map_err(|error| CommandError::from(error.to_string()))?
    else {
        return Ok(None);
    };
    let destination = path
        .into_path()
        .map_err(|error| CommandError::from(error.to_string()))?;
    runs::export_to(&state, &run_id, &name, &destination)?;
    Ok(Some(destination.display().to_string()))
}

#[tauri::command]
#[specta::specta]
pub fn confirm_close(app: tauri::AppHandle, state: tauri::State<'_, AppState>, cancel: bool) {
    if cancel {
        if let Ok(registry) = state.cancel.lock() {
            for flag in registry.values() {
                flag.store(true, std::sync::atomic::Ordering::Relaxed);
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(400));
    }
    app.exit(0);
}

#[tauri::command]
#[specta::specta]
pub fn get_settings(state: tauri::State<'_, AppState>) -> SettingsView {
    settings::get(&state)
}

#[tauri::command]
#[specta::specta]
pub fn update_settings(
    state: tauri::State<'_, AppState>,
    python: Option<String>,
    agent_program: Option<String>,
    agent_args: Vec<String>,
) -> CommandResult<SettingsView> {
    cmd(settings::update(&state, python, agent_program, agent_args))
}

#[tauri::command]
#[specta::specta]
pub fn run_agent(
    state: tauri::State<'_, AppState>,
    plugin_id: Option<String>,
    prompt: String,
) -> CommandResult<AgentRunView> {
    cmd(agent::run(&state, plugin_id.as_deref(), &prompt))
}

#[tauri::command]
#[specta::specta]
pub async fn run_agent_acp(
    state: tauri::State<'_, AppState>,
    plugin_id: Option<String>,
    prompt: String,
    on_event: tauri::ipc::Channel<AgentEvent>,
) -> CommandResult<AgentAcpView> {
    cmd(agent::run_acp(&state, plugin_id.as_deref(), &prompt, Some(on_event)).await)
}

#[tauri::command]
#[specta::specta]
pub fn respond_agent_permission(
    state: tauri::State<'_, AppState>,
    permission_id: String,
    option_id: String,
) -> CommandResult<()> {
    cmd(agent::respond_permission(
        &state,
        &permission_id,
        &option_id,
    ))
}

#[tauri::command]
#[specta::specta]
pub fn cancel_agent_acp(state: tauri::State<'_, AppState>) -> CommandResult<()> {
    cmd(agent::cancel_acp(&state))
}

#[tauri::command]
#[specta::specta]
pub fn check_python_env(
    state: tauri::State<'_, AppState>,
    plugin_id: String,
) -> CommandResult<EnvCheck> {
    cmd(settings::check_python_env(&state, &plugin_id))
}

#[tauri::command]
#[specta::specta]
pub fn read_plugin_source(
    state: tauri::State<'_, AppState>,
    plugin_id: String,
    relative_path: String,
    start_line: Option<u32>,
    end_line: Option<u32>,
) -> CommandResult<SourceFile> {
    cmd(plugins::source(
        &state.plugins_root,
        &plugin_id,
        &relative_path,
        start_line,
        end_line,
    ))
}
