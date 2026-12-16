pub mod agent;
pub mod checkout;
pub mod checkpoints;
pub mod close;
pub mod code_memory;
pub mod embeddings;
pub mod error;
mod example;
pub mod experiment_env;
mod flash_example;
pub mod implementation;
pub mod knowledge;
pub mod library;
pub mod plugins;
pub mod project;
pub mod project_runs;
pub mod runs;
pub mod settings;
pub mod source_roots;
pub mod zotero;

use crate::commands::agent::{
    AgentAcpView, AgentCatalogView, AgentConfigSelectionView, AgentEvent, AgentModelView,
    AgentProbeView, AgentRuntimeSettingsView, AgentRuntimeView, LocalAgentView,
};
use crate::commands::error::{CommandError, CommandResult};
use crate::commands::plugins::{PluginDetail, PluginList, SourceFile, SymbolIndex};
use crate::commands::project::{
    AppliedAgentChange, ProjectBinaryFile, ProjectDirectory, ProjectFile, ProjectPathSearch,
    ProjectTree, ProjectView, RecentProjectView,
};
use crate::commands::project_runs::ProjectRunConfigView;
use crate::commands::runs::{
    ArtifactView, EventView, InputSelectionView, MetricView, ParamValue, RunView,
};
use crate::commands::settings::{EnvCheck, SettingsView};
use crate::links::LinksView;
use crate::memory::{MemoryObservationView, MemoryStatusView};
use crate::state::AppState;
use heron_domain::LinksFile;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

fn cmd<T>(result: Result<T, String>) -> CommandResult<T> {
    result.map_err(CommandError::from)
}

enum NetworkRequest {
    Research(String, u32),
    ZoteroRead(String),
    ZoteroChange(String),
    Embeddings {
        session: String,
        expected: String,
        input: Vec<String>,
    },
    SearchSkills(String),
    SearchMcp(String),
    ListLibrary,
    InstallSkill {
        repository: String,
        skill_path: String,
        commit: String,
    },
}

async fn call_network(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    request: NetworkRequest,
) -> CommandResult<String> {
    use tauri::Manager;
    let target_os = std::env::consts::OS;
    let executable = if cfg!(debug_assertions) {
        crate::sidecar::debug_path(std::path::Path::new(env!("CARGO_MANIFEST_DIR")), target_os)
    } else {
        crate::sidecar::resource_path(
            &app.path()
                .resource_dir()
                .map_err(|error| CommandError::from(error.to_string()))?,
            target_os,
        )
    };
    let network = state.network.clone();
    let data_dir = state.data_dir.clone();
    let result = tauri::async_runtime::spawn_blocking(move || -> Result<String, String> {
        let mut guard = network
            .lock()
            .map_err(|_| "network service lock poisoned".to_string())?;
        if guard.is_none() {
            *guard = Some(
                heron_network::NetworkService::start(&executable, &data_dir)
                    .map_err(|error| error.to_string())?,
            );
        }
        let service = guard.as_mut().unwrap();
        let response = match request {
            NetworkRequest::Research(query, offset) => service.lookup_research(&query, offset),
            NetworkRequest::ZoteroRead(query) => service.zotero_read(&query),
            NetworkRequest::ZoteroChange(change) => service.zotero_change(&change),
            NetworkRequest::Embeddings {
                session,
                expected,
                input,
            } => {
                // Check *after* waiting for other network requests. An old task
                // cannot use a subsequently revoked key or a different project.
                let root = embeddings::project(&app.state::<AppState>(), &expected)?;
                let key = app
                    .state::<crate::knowledge::credentials::Access>()
                    .credential(&root, &session)?;
                service.external_embeddings(&key, &input)
            }
            NetworkRequest::SearchSkills(query) => service.search_skills(&query),
            NetworkRequest::SearchMcp(query) => service.search_mcp(&query),
            NetworkRequest::ListLibrary => service.list_library(),
            NetworkRequest::InstallSkill {
                repository,
                skill_path,
                commit,
            } => service.install_skill(&repository, &skill_path, &commit),
        };
        match response {
            Ok(value) => Ok(value.to_string()),
            Err(error) => {
                *guard = None;
                Err(error.to_string())
            }
        }
    })
    .await
    .map_err(|error| CommandError::from(error.to_string()))?;
    cmd(result)
}

#[tauri::command]
#[specta::specta]
pub async fn lookup_research(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    query: String,
    offset: u32,
) -> CommandResult<String> {
    call_network(app, state, NetworkRequest::Research(query, offset)).await
}

#[tauri::command]
#[specta::specta]
pub async fn search_skills_market(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    query: String,
) -> CommandResult<String> {
    call_network(app, state, NetworkRequest::SearchSkills(query)).await
}

#[tauri::command]
#[specta::specta]
pub async fn search_mcp_market(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    query: String,
) -> CommandResult<String> {
    call_network(app, state, NetworkRequest::SearchMcp(query)).await
}

#[tauri::command]
#[specta::specta]
pub async fn list_library(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> CommandResult<String> {
    call_network(app, state, NetworkRequest::ListLibrary).await
}

#[tauri::command]
#[specta::specta]
pub async fn install_library_skill(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    repository: String,
    skill_path: String,
    commit: String,
) -> CommandResult<String> {
    call_network(
        app,
        state,
        NetworkRequest::InstallSkill {
            repository,
            skill_path,
            commit,
        },
    )
    .await
}

// Listing plugins walks the plugins root, loads every manifest, and hashes
// each plugin tree for its revision, so it must stay off the desktop main
// thread.
#[tauri::command]
#[specta::specta]
pub async fn list_plugins(state: tauri::State<'_, AppState>) -> CommandResult<PluginList> {
    let plugins_root = state.plugins_root.clone();
    let result = tauri::async_runtime::spawn_blocking(move || plugins::list(&plugins_root))
        .await
        .map_err(|error| CommandError::from(format!("加载插件列表失败：{error}")))?;
    cmd(result)
}

// Reading a plugin detail runs the same discovery walk as listing and then
// reads its theory file, so it must stay off the desktop main thread.
#[tauri::command]
#[specta::specta]
pub async fn get_plugin(
    state: tauri::State<'_, AppState>,
    plugin_id: String,
) -> CommandResult<PluginDetail> {
    let plugins_root = state.plugins_root.clone();
    let result =
        tauri::async_runtime::spawn_blocking(move || plugins::detail(&plugins_root, &plugin_id))
            .await
            .map_err(|error| CommandError::from(format!("读取插件详情失败：{error}")))?;
    cmd(result)
}

// Symbol indexing walks the plugin tree and parses every Python file, so it
// must stay off the desktop main thread.
#[tauri::command]
#[specta::specta]
pub async fn get_plugin_symbols(
    state: tauri::State<'_, AppState>,
    plugin_id: String,
) -> CommandResult<SymbolIndex> {
    let plugins_root = state.plugins_root.clone();
    let result =
        tauri::async_runtime::spawn_blocking(move || plugins::symbols(&plugins_root, &plugin_id))
            .await;
    cmd(result.map_err(|error| error.to_string())?)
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

// Discovery, revision hashing, input staging, provenance, and the run-row
// insert all happen before the run worker exists, so they must stay off the
// desktop main thread.
#[tauri::command]
#[specta::specta]
pub async fn start_run(
    app: tauri::AppHandle,
    plugin_id: String,
    parameters: BTreeMap<String, ParamValue>,
    on_event: tauri::ipc::Channel<EventView>,
) -> CommandResult<RunView> {
    use tauri::Manager;
    let result = tauri::async_runtime::spawn_blocking(move || {
        runs::start(
            &app.state::<AppState>(),
            &plugin_id,
            parameters,
            Some(on_event),
        )
    })
    .await
    .map_err(|error| CommandError::from(format!("启动运行失败：{error}")))?;
    cmd(result)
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
    from: u32,
) -> CommandResult<Vec<EventView>> {
    cmd(runs::events(&state, &run_id, from as u64))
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
pub async fn select_python_interpreter(app: tauri::AppHandle) -> CommandResult<Option<String>> {
    use tauri_plugin_dialog::DialogExt;
    let selection = app.dialog().file().blocking_pick_file();
    Ok(selection.map(|path| path.to_string()))
}

#[tauri::command]
#[specta::specta]
pub async fn check_experiment_environment(
    state: tauri::State<'_, AppState>,
    candidate: Option<String>,
) -> CommandResult<experiment_env::ExperimentEnvironmentView> {
    let root = state
        .project_root()
        .ok_or_else(|| CommandError::new("no_project", "没有打开的项目"))?;
    let setting = state.python_setting();
    let candidate = candidate.map(std::path::PathBuf::from);
    tauri::async_runtime::spawn_blocking(move || {
        crate::commands::experiment_env::evaluate_at(
            &root,
            &setting,
            candidate.as_deref(),
            std::time::Duration::from_secs(10),
        )
    })
    .await
    .map_err(|error| CommandError::new("internal", error.to_string()))?
    .map_err(CommandError::from)
}

#[tauri::command]
#[specta::specta]
pub fn set_python_interpreter(
    state: tauri::State<'_, AppState>,
    python: Option<String>,
) -> CommandResult<()> {
    experiment_env::set_interpreter(&state, python)
}

#[tauri::command]
#[specta::specta]
pub fn get_project_run_config(
    state: tauri::State<'_, AppState>,
) -> CommandResult<Option<ProjectRunConfigView>> {
    cmd(project_runs::config(&state))
}

#[tauri::command]
#[specta::specta]
pub async fn select_project_run_input(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    parameter: String,
) -> CommandResult<Option<InputSelectionView>> {
    cmd(project_runs::select_input(&app, &state, &parameter).await)
}

// Experiment loading, revision hashing, input staging, provenance, and the
// run-row insert all happen before the run worker exists, so they must stay
// off the desktop main thread.
#[tauri::command]
#[specta::specta]
pub async fn start_project_run(
    state: tauri::State<'_, AppState>,
    parameters: BTreeMap<String, ParamValue>,
    on_event: tauri::ipc::Channel<EventView>,
) -> CommandResult<RunView> {
    project_runs::start(&state, parameters, Some(on_event)).await
}

#[tauri::command]
#[specta::specta]
pub fn get_project_run(
    state: tauri::State<'_, AppState>,
    run_id: String,
) -> CommandResult<RunView> {
    cmd(project_runs::get(&state, &run_id))
}

#[tauri::command]
#[specta::specta]
pub fn list_project_runs(state: tauri::State<'_, AppState>) -> CommandResult<Vec<RunView>> {
    cmd(project_runs::list(&state))
}

#[tauri::command]
#[specta::specta]
pub fn cancel_project_run(state: tauri::State<'_, AppState>, run_id: String) -> CommandResult<()> {
    cmd(project_runs::cancel(&state, &run_id))
}

#[tauri::command]
#[specta::specta]
pub fn get_project_run_events(
    state: tauri::State<'_, AppState>,
    run_id: String,
    from: u32,
) -> CommandResult<Vec<EventView>> {
    cmd(project_runs::events(&state, &run_id, from as u64))
}

#[tauri::command]
#[specta::specta]
pub fn list_project_run_artifacts(
    state: tauri::State<'_, AppState>,
    run_id: String,
) -> CommandResult<Vec<ArtifactView>> {
    cmd(project_runs::artifacts(&state, &run_id))
}

#[tauri::command]
#[specta::specta]
pub fn get_project_run_metrics(
    state: tauri::State<'_, AppState>,
    run_id: String,
) -> CommandResult<Vec<MetricView>> {
    cmd(project_runs::metrics(&state, &run_id))
}

#[tauri::command]
#[specta::specta]
pub fn read_project_run_log(
    state: tauri::State<'_, AppState>,
    run_id: String,
    stream: String,
) -> CommandResult<String> {
    cmd(project_runs::log(&state, &run_id, &stream))
}

#[tauri::command]
#[specta::specta]
pub fn read_project_run_artifact(
    state: tauri::State<'_, AppState>,
    run_id: String,
    name: String,
) -> CommandResult<String> {
    cmd(project_runs::artifact(&state, &run_id, &name))
}

#[tauri::command]
#[specta::specta]
pub async fn export_project_run_artifact(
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
    project_runs::export_to(&state, &run_id, &name, &destination)?;
    Ok(Some(destination.display().to_string()))
}

#[tauri::command]
#[specta::specta]
pub fn get_settings(state: tauri::State<'_, AppState>) -> SettingsView {
    settings::get(&state)
}

#[tauri::command]
#[specta::specta]
pub async fn open_project(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> CommandResult<Option<ProjectView>> {
    use tauri_plugin_dialog::DialogExt;
    let (sender, receiver) = std::sync::mpsc::channel();
    app.dialog()
        .file()
        .set_title("打开研究项目")
        .pick_folder(move |path| {
            let _ = sender.send(path);
        });
    let Some(path) = receiver
        .recv()
        .map_err(|error| CommandError::from(error.to_string()))?
    else {
        return Ok(None);
    };
    let root = path
        .into_path()
        .map_err(|error| CommandError::from(error.to_string()))?;
    Ok(Some(project::open_at(&state, &root)?))
}

#[tauri::command]
#[specta::specta]
pub fn open_project_at(
    state: tauri::State<'_, AppState>,
    root: String,
) -> CommandResult<ProjectView> {
    cmd(project::open_recent_at(&state, std::path::Path::new(&root)))
}

#[tauri::command]
#[specta::specta]
pub async fn import_project(app: tauri::AppHandle) -> CommandResult<Option<ProjectView>> {
    cmd(
        tauri::async_runtime::spawn_blocking(move || checkout::import_directory(app))
            .await
            .map_err(|error| CommandError::from(error.to_string()))?,
    )
}

/// Development-only command used by the E2E harness. It mutates an arbitrary
/// folder by creating `project.yaml`, so release builds do not compile or
/// register it.
#[cfg(debug_assertions)]
#[tauri::command]
#[specta::specta]
pub fn import_project_at(
    state: tauri::State<'_, AppState>,
    root: String,
) -> CommandResult<ProjectView> {
    cmd(project::import_at(&state, std::path::Path::new(&root)))
}

#[tauri::command]
#[specta::specta]
pub async fn create_project(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    name: String,
) -> CommandResult<Option<ProjectView>> {
    use tauri_plugin_dialog::DialogExt;
    let (sender, receiver) = std::sync::mpsc::channel();
    app.dialog()
        .file()
        .set_title("选择新项目的位置")
        .pick_folder(move |path| {
            let _ = sender.send(path);
        });
    let Some(path) = receiver
        .recv()
        .map_err(|error| CommandError::from(error.to_string()))?
    else {
        return Ok(None);
    };
    let parent = path
        .into_path()
        .map_err(|error| CommandError::from(error.to_string()))?;
    Ok(Some(project::create_at(&state, &parent, &name)?))
}

/// Development-only command. It creates a project skeleton under any folder,
/// so release builds do not compile or register it.
#[cfg(debug_assertions)]
#[tauri::command]
#[specta::specta]
pub fn create_project_at(
    state: tauri::State<'_, AppState>,
    parent: String,
    name: String,
) -> CommandResult<ProjectView> {
    cmd(project::create_at(
        &state,
        std::path::Path::new(&parent),
        &name,
    ))
}

#[tauri::command]
#[specta::specta]
pub async fn search_project(
    state: tauri::State<'_, AppState>,
    query: String,
    limit: Option<u32>,
) -> CommandResult<Vec<project::SearchHit>> {
    let isolated = std::env::var("HERON_E2E_ISOLATED").as_deref() == Ok("1");
    if take_marker_fault(
        &state.data_dir,
        cfg!(feature = "e2e-faults"),
        isolated,
        "e2e-fail-search-project-once",
    ) {
        return cmd(Err("E2E injected search failure".to_string()));
    }
    let root = state
        .project_root()
        .ok_or_else(|| CommandError::new("no_project", "当前没有打开的项目"))?;
    let hits = tauri::async_runtime::spawn_blocking(move || {
        project::search_root(&root, &query, limit.map(|value| value as usize))
    })
    .await
    .map_err(|error| CommandError::from(error.to_string()))??;
    Ok(hits)
}

#[tauri::command]
#[specta::specta]
pub fn copy_text(app: tauri::AppHandle, text: String) -> CommandResult<()> {
    use tauri_plugin_clipboard_manager::ClipboardExt;
    app.clipboard()
        .write_text(text)
        .map_err(|error| CommandError::from(error.to_string()))?;
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn open_external_url(url: String) -> CommandResult<()> {
    let target = project::validate_external_url(&url).map_err(CommandError::from)?;
    launch_external(target)
}

// Callers validate general web links or construct a typed Zotero link.
fn launch_external(target: &str) -> CommandResult<()> {
    #[cfg(target_os = "linux")]
    let spawned = std::process::Command::new("xdg-open").arg(target).spawn();
    #[cfg(target_os = "windows")]
    let spawned = std::process::Command::new("rundll32")
        .args(["url.dll,FileProtocolHandler", target])
        .spawn();
    #[cfg(target_os = "macos")]
    let spawned = std::process::Command::new("open").arg(target).spawn();
    spawned
        .map(|_| ())
        .map_err(|error| CommandError::from(error.to_string()))
}

#[tauri::command]
#[specta::specta]
pub async fn export_alignment(
    app: tauri::AppHandle,
    default_name: String,
    contents: String,
) -> CommandResult<Option<String>> {
    use tauri_plugin_dialog::DialogExt;
    let (sender, receiver) = std::sync::mpsc::channel();
    app.dialog()
        .file()
        .set_file_name(&default_name)
        .add_filter("Markdown", &["md"])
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
    project::write_export(&destination, &contents).map_err(CommandError::from)?;
    Ok(Some(destination.display().to_string()))
}

#[tauri::command]
#[specta::specta]
pub async fn open_example_project(app: tauri::AppHandle) -> CommandResult<ProjectView> {
    use tauri::Manager;
    let result =
        tauri::async_runtime::spawn_blocking(move || example::open(&app.state::<AppState>()))
            .await
            .map_err(|error| CommandError::from(format!("打开本地示例失败：{error}")))?;
    cmd(result)
}

#[tauri::command]
#[specta::specta]
pub async fn open_flash_attention_example(app: tauri::AppHandle) -> CommandResult<ProjectView> {
    use tauri::Manager;
    let result =
        tauri::async_runtime::spawn_blocking(move || flash_example::open(&app.state::<AppState>()))
            .await
            .map_err(|error| {
                CommandError::from(format!("打开 FlashAttention 示例失败：{error}"))
            })?;
    cmd(result)
}

#[tauri::command]
#[specta::specta]
pub fn get_open_project(state: tauri::State<'_, AppState>) -> CommandResult<Option<ProjectView>> {
    cmd(project::current(&state))
}

#[tauri::command]
#[specta::specta]
pub fn apply_agent_change(
    state: tauri::State<'_, AppState>,
    project_root: String,
    relative_path: String,
    old_text: Option<String>,
    new_text: String,
) -> CommandResult<AppliedAgentChange> {
    cmd(project::apply_agent_change(
        &state,
        &project_root,
        &relative_path,
        old_text,
        new_text,
    ))
}

#[tauri::command]
#[specta::specta]
pub fn close_project(state: tauri::State<'_, AppState>) -> CommandResult<()> {
    cmd(state.close_project())
}

// The tree walk enumerates project directories and can block on a wide or
// slow folder, so it must stay off the desktop main thread.
#[tauri::command]
#[specta::specta]
pub async fn get_project_tree(state: tauri::State<'_, AppState>) -> CommandResult<ProjectTree> {
    let isolated = std::env::var("HERON_E2E_ISOLATED").as_deref() == Ok("1");
    if take_project_tree_fault(&state.data_dir, cfg!(feature = "e2e-faults"), isolated) {
        return cmd(Err("E2E injected project-tree failure".to_string()));
    }
    let root = state
        .project_root()
        .ok_or_else(|| CommandError::from("请先打开一个项目".to_string()))?;
    tauri::async_runtime::spawn_blocking(move || project::tree_at(&root))
        .await
        .map_err(|error| CommandError::from(format!("读取项目树失败：{error}")))
}

#[tauri::command]
#[specta::specta]
pub async fn get_project_directory(
    state: tauri::State<'_, AppState>,
    relative_path: String,
    offset: Option<u32>,
    limit: Option<u32>,
) -> CommandResult<ProjectDirectory> {
    let root = state
        .project_root()
        .ok_or_else(|| CommandError::from("请先打开一个项目".to_string()))?;
    let result = tauri::async_runtime::spawn_blocking(move || {
        project::directory_at(&root, &relative_path, offset, limit)
    })
    .await
    .map_err(|error| CommandError::from(format!("读取目录失败：{error}")))?;
    cmd(result)
}

#[tauri::command]
#[specta::specta]
pub async fn search_project_paths(
    state: tauri::State<'_, AppState>,
    query: String,
    directory: Option<String>,
    limit: Option<u32>,
) -> CommandResult<ProjectPathSearch> {
    if query.trim().chars().count() > 200 {
        return cmd(Err("搜索词过长".to_string()));
    }
    let root = state
        .project_root()
        .ok_or_else(|| CommandError::from("请先打开一个项目".to_string()))?;
    let result = tauri::async_runtime::spawn_blocking(move || {
        project::search_paths(
            &root,
            &query,
            directory.as_deref(),
            limit.map(|value| value as usize),
        )
    })
    .await
    .map_err(|error| CommandError::from(format!("查找文件失败：{error}")))?;
    cmd(result)
}

const TREE_FAULT_MARKER: &str = "e2e-fail-get-project-tree-once";

pub(crate) fn take_project_tree_fault(data_dir: &Path, enabled: bool, isolated: bool) -> bool {
    take_marker_fault(data_dir, enabled, isolated, TREE_FAULT_MARKER)
}

pub(crate) fn take_marker_fault(
    data_dir: &Path,
    enabled: bool,
    isolated: bool,
    marker: &str,
) -> bool {
    if !enabled || !isolated {
        return false;
    }
    fs::remove_file(data_dir.join(marker)).is_ok()
}

// A bounded read still touches the disk, and a large binary is base64
// encoded after the read, so both readers run on a blocking worker rather
// than on the desktop main thread.
#[tauri::command]
#[specta::specta]
pub async fn read_project_file(
    state: tauri::State<'_, AppState>,
    relative_path: String,
) -> CommandResult<ProjectFile> {
    let root = state
        .project_root()
        .ok_or_else(|| CommandError::from("请先打开一个项目".to_string()))?;
    let result =
        tauri::async_runtime::spawn_blocking(move || project::read_file(&root, &relative_path))
            .await
            .map_err(|error| CommandError::from(format!("读取项目文件失败：{error}")))?;
    cmd(result)
}

#[tauri::command]
#[specta::specta]
pub async fn read_project_binary_file(
    state: tauri::State<'_, AppState>,
    relative_path: String,
) -> CommandResult<ProjectBinaryFile> {
    let root = state
        .project_root()
        .ok_or_else(|| CommandError::from("请先打开一个项目".to_string()))?;
    let result = tauri::async_runtime::spawn_blocking(move || {
        project::read_binary_file(&root, &relative_path)
    })
    .await
    .map_err(|error| CommandError::from(format!("读取项目文件失败：{error}")))?;
    cmd(result)
}

#[tauri::command]
#[specta::specta]
pub fn list_recent_projects(state: tauri::State<'_, AppState>) -> Vec<RecentProjectView> {
    project::recent(&state)
}

#[tauri::command]
#[specta::specta]
pub fn update_settings(
    state: tauri::State<'_, AppState>,
    python: Option<String>,
    agent_program: Option<String>,
    agent_args: Vec<String>,
    agent_model: Option<String>,
) -> CommandResult<SettingsView> {
    cmd(settings::update(
        &state,
        python,
        agent_program,
        agent_args,
        agent_model,
    ))
}

#[tauri::command]
#[specta::specta]
pub fn update_agent_runtime(
    state: tauri::State<'_, AppState>,
    runtime: String,
) -> CommandResult<SettingsView> {
    cmd(settings::update_agent_runtime(&state, runtime))
}

#[tauri::command]
#[specta::specta]
pub fn update_agent_permission(
    state: tauri::State<'_, AppState>,
    permission: String,
) -> CommandResult<SettingsView> {
    cmd(settings::update_agent_permission(&state, permission))
}

// Scanning PATH and user directories must stay off the desktop main thread.
#[tauri::command]
#[specta::specta]
pub async fn list_local_agents(scan: bool) -> CommandResult<Vec<LocalAgentView>> {
    let result = tauri::async_runtime::spawn_blocking(move || agent::list_local_agents(scan)).await;
    cmd(result.map_err(|error| error.to_string()))
}

#[tauri::command]
#[specta::specta]
pub async fn list_agent_models(
    state: tauri::State<'_, AppState>,
    runtime: String,
    program: Option<String>,
    args: Vec<String>,
) -> CommandResult<Vec<AgentModelView>> {
    cmd(agent::list_models(&state, runtime, program, args).await)
}

#[tauri::command]
#[specta::specta]
pub fn list_runtime_capabilities() -> Vec<AgentRuntimeView> {
    agent::list_runtime_capabilities()
}

#[tauri::command]
#[specta::specta]
pub async fn list_agent_catalog(
    state: tauri::State<'_, AppState>,
    runtime: String,
    program: Option<String>,
    args: Vec<String>,
    model: Option<String>,
) -> CommandResult<AgentCatalogView> {
    cmd(agent::list_agent_catalog(&state, runtime, program, args, model).await)
}

#[tauri::command]
#[specta::specta]
pub fn get_agent_settings(
    state: tauri::State<'_, AppState>,
    runtime: String,
) -> CommandResult<AgentRuntimeSettingsView> {
    cmd(settings::agent_settings(&state, runtime))
}

#[tauri::command]
#[specta::specta]
pub fn update_agent_settings(
    state: tauri::State<'_, AppState>,
    runtime: String,
    program: Option<String>,
    args: Vec<String>,
    model: Option<String>,
    reasoning: Option<String>,
    config: Vec<AgentConfigSelectionView>,
) -> CommandResult<AgentRuntimeSettingsView> {
    cmd(settings::update_agent_settings(
        &state, runtime, program, args, model, reasoning, config,
    ))
}

#[tauri::command]
#[specta::specta]
pub async fn probe_agent(
    state: tauri::State<'_, AppState>,
    runtime: String,
    program: Option<String>,
    args: Vec<String>,
    model: Option<String>,
) -> CommandResult<AgentProbeView> {
    Ok(agent::probe(&state, runtime, program, args, model).await)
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
pub async fn run_project_agent_acp(
    state: tauri::State<'_, AppState>,
    prompt: String,
    on_event: tauri::ipc::Channel<AgentEvent>,
) -> CommandResult<AgentAcpView> {
    cmd(agent::run_project_acp(&state, &prompt, Some(on_event)).await)
}

#[tauri::command]
#[specta::specta]
pub async fn run_project_agent(
    state: tauri::State<'_, AppState>,
    prompt: String,
    fresh: Option<bool>,
    on_event: tauri::ipc::Channel<AgentEvent>,
) -> CommandResult<AgentAcpView> {
    cmd(agent::run_project_session(&state, &prompt, fresh.unwrap_or(false), Some(on_event)).await)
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
pub fn load_links(state: tauri::State<'_, AppState>) -> CommandResult<LinksView> {
    let root = state
        .project_root()
        .ok_or_else(|| CommandError::from("没有打开的项目".to_string()))?;
    cmd(crate::links::load(&root))
}

fn ensure_same_project(root: &std::path::Path, project_root: &str) -> CommandResult<()> {
    let display = crate::state::display_path(root);
    if project_root != display {
        return Err(CommandError::from("项目已切换，关联未保存".to_string()));
    }
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn save_links(
    state: tauri::State<'_, AppState>,
    project_root: String,
    file: LinksFile,
    expected_hash: Option<String>,
) -> CommandResult<LinksView> {
    let root = state
        .project_root()
        .ok_or_else(|| CommandError::from("没有打开的项目".to_string()))?;
    // The public project root is display-normalized; preserve the backend's
    // canonical identity rather than re-parsing that display path.
    ensure_same_project(&root, &project_root)?;
    cmd(crate::links::save(&root, file, expected_hash))
}

// Engram subprocess and HTTP waits must stay off the desktop main thread.
#[tauri::command]
#[specta::specta]
pub async fn memory_status(state: tauri::State<'_, AppState>) -> CommandResult<MemoryStatusView> {
    let root = state.project_root();
    let result =
        tauri::async_runtime::spawn_blocking(move || crate::memory::status(root.as_deref())).await;
    cmd(Ok(result.map_err(|error| error.to_string())?))
}

#[tauri::command]
#[specta::specta]
pub async fn memory_start(state: tauri::State<'_, AppState>) -> CommandResult<MemoryStatusView> {
    let root = state.project_root();
    let result =
        tauri::async_runtime::spawn_blocking(move || crate::memory::start(root.as_deref())).await;
    cmd(result.map_err(|error| error.to_string())?)
}

#[tauri::command]
#[specta::specta]
pub async fn memory_stop(state: tauri::State<'_, AppState>) -> CommandResult<MemoryStatusView> {
    let root = state.project_root();
    let result =
        tauri::async_runtime::spawn_blocking(move || crate::memory::stop(root.as_deref())).await;
    cmd(result.map_err(|error| error.to_string())?)
}

#[tauri::command]
#[specta::specta]
pub async fn memory_recent(
    state: tauri::State<'_, AppState>,
    limit: Option<u32>,
) -> CommandResult<Vec<MemoryObservationView>> {
    let root = state.project_root();
    let result = tauri::async_runtime::spawn_blocking(move || {
        crate::memory::recent(root.as_deref(), limit.unwrap_or(20))
    })
    .await;
    cmd(result.map_err(|error| error.to_string())?)
}

#[tauri::command]
#[specta::specta]
pub async fn memory_search(
    state: tauri::State<'_, AppState>,
    query: String,
    limit: Option<u32>,
) -> CommandResult<Vec<MemoryObservationView>> {
    let root = state.project_root();
    let result = tauri::async_runtime::spawn_blocking(move || {
        crate::memory::search(root.as_deref(), &query, limit.unwrap_or(20))
    })
    .await;
    cmd(result.map_err(|error| error.to_string())?)
}

#[tauri::command]
#[specta::specta]
pub async fn memory_install_pi() -> CommandResult<String> {
    let result = tauri::async_runtime::spawn_blocking(crate::memory::install_pi).await;
    cmd(result.map_err(|error| error.to_string())?)
}

#[tauri::command]
#[specta::specta]
pub fn reset_agent_session(state: tauri::State<'_, AppState>) -> CommandResult<bool> {
    cmd(agent::reset_project_session(&state))
}

#[tauri::command]
#[specta::specta]
pub fn cancel_agent_acp(state: tauri::State<'_, AppState>) -> CommandResult<()> {
    cmd(agent::cancel_acp(&state))
}

// Each dependency check spawns a bounded Python subprocess, so the whole
// environment probe must stay off the desktop main thread.
#[tauri::command]
#[specta::specta]
pub async fn check_python_env(
    state: tauri::State<'_, AppState>,
    plugin_id: String,
) -> CommandResult<EnvCheck> {
    let python = state.python_path();
    let plugins_root = state.plugins_root.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        settings::check_python_env(python.as_deref(), &plugins_root, &plugin_id)
    })
    .await;
    cmd(result.map_err(|error| error.to_string())?)
}

// Reading a plugin source file also runs the plugin discovery walk, so it
// must stay off the desktop main thread.
#[tauri::command]
#[specta::specta]
pub async fn read_plugin_source(
    state: tauri::State<'_, AppState>,
    plugin_id: String,
    relative_path: String,
    start_line: Option<u32>,
    end_line: Option<u32>,
) -> CommandResult<SourceFile> {
    let plugins_root = state.plugins_root.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        plugins::source(
            &plugins_root,
            &plugin_id,
            &relative_path,
            start_line,
            end_line,
        )
    })
    .await
    .map_err(|error| CommandError::from(format!("读取插件源码失败：{error}")))?;
    cmd(result)
}

#[cfg(test)]
mod project_root_tests {
    use super::{ensure_same_project, take_project_tree_fault};
    use std::fs;

    #[test]
    fn theory_links_wire_contract() {
        use crate::links::{load, save};
        use serde_json::{from_str, from_value, to_value, Value};

        // The frontend sends this same file through the generated saveLinks call.
        let case: Value = from_str(include_str!(
            "../../../frontend/src/lib/__tests__/fixtures/theory-links.contract.json"
        ))
        .unwrap();
        let project = tempfile::tempdir().unwrap();
        let root = project.path();
        let empty = super::cmd(load(root)).unwrap();
        assert_eq!(to_value(empty).unwrap(), case["empty"]);

        let input = from_value(case["file"].clone()).expect("save_links request file");
        let saved = super::cmd(save(root, input, None)).unwrap();
        assert!(saved.exists && !saved.hash.is_empty());
        assert_eq!(to_value(&saved.file).unwrap(), case["file"]);
        let stale = super::cmd(save(root, Default::default(), Some("stale".into()))).unwrap_err();
        assert_eq!(to_value(stale).unwrap(), case["conflict"]);
        let reloaded = super::cmd(load(root)).unwrap();
        assert_eq!(to_value(reloaded).unwrap(), to_value(saved).unwrap());
    }

    #[test]
    fn accepts_display_root_for_a_canonical_windows_project() {
        let root = std::path::Path::new(r"\\?\C:\projects\demo");
        assert!(ensure_same_project(root, r"C:\projects\demo").is_ok());
        assert!(ensure_same_project(root, r"C:\projects\other").is_err());
    }

    #[test]
    fn tree_fault_requires_feature_isolation_and_a_consumable_marker() {
        let temp = tempfile::tempdir().unwrap();
        let marker = temp.path().join("e2e-fail-get-project-tree-once");
        assert!(!take_project_tree_fault(temp.path(), false, true));
        assert!(!take_project_tree_fault(temp.path(), true, false));
        assert!(!take_project_tree_fault(temp.path(), true, true));
        fs::write(&marker, "once").unwrap();
        assert!(take_project_tree_fault(temp.path(), true, true));
        assert!(!marker.exists());
        assert!(!take_project_tree_fault(temp.path(), true, true));
    }
}
