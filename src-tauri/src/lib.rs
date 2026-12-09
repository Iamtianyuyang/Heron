mod commands;
mod links;
mod memory;
mod sidecar;
mod state;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use state::AppState;
use tauri::{Emitter, Manager};

fn default_paths(app: &tauri::AppHandle) -> Result<(PathBuf, PathBuf, Option<PathBuf>), String> {
    let data_dir = match std::env::var_os("HERON_DATA_DIR") {
        Some(path) => PathBuf::from(path),
        None if cfg!(debug_assertions) => PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../data"),
        None => app
            .path()
            .app_data_dir()
            .map_err(|error| format!("cannot resolve app data directory: {error}"))?,
    };
    let plugins_root = match std::env::var_os("HERON_PLUGINS_DIR") {
        Some(path) => PathBuf::from(path),
        None if cfg!(debug_assertions) => {
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../plugins")
        }
        None => data_dir.join("plugins"),
    };
    let python = std::env::var_os("HERON_PYTHON").map(PathBuf::from);
    Ok((data_dir, plugins_root, python))
}

#[derive(serde::Serialize, specta::Type)]
pub struct AppInfo {
    pub name: String,
    pub version: String,
}

#[tauri::command]
#[specta::specta]
fn get_app_info() -> AppInfo {
    AppInfo {
        name: "Heron".to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
    }
}

pub fn export_bindings() {
    tauri_specta::Builder::<tauri::Wry>::new()
        .commands(tauri_specta::collect_commands![
            get_app_info,
            commands::search_skills_market,
            commands::search_mcp_market,
            commands::list_library,
            commands::install_library_skill,
            commands::list_plugins,
            commands::get_plugin,
            commands::get_plugin_symbols,
            commands::read_plugin_source,
            commands::select_run_input,
            commands::start_run,
            commands::get_run,
            commands::list_runs,
            commands::cancel_run,
            commands::get_run_events,
            commands::list_run_artifacts,
            commands::get_run_metrics,
            commands::read_run_log,
            commands::read_artifact,
            commands::get_settings,
            commands::update_settings,
            commands::update_agent_runtime,
            commands::update_agent_permission,
            commands::check_python_env,
            commands::open_project,
            commands::open_project_at,
            commands::import_project,
            commands::import_project_at,
            commands::create_project,
            commands::create_project_at,
            commands::copy_text,
            commands::export_alignment,
            commands::export_alignment_at,
            commands::open_external_url,
            commands::search_project,
            commands::open_example_project,
            commands::apply_agent_change,
            commands::get_open_project,
            commands::close_project,
            commands::get_project_tree,
            commands::read_project_file,
            commands::read_project_binary_file,
            commands::list_recent_projects,
            commands::list_local_agents,
            commands::list_agent_models,
            commands::list_runtime_capabilities,
            commands::list_agent_catalog,
            commands::get_agent_settings,
            commands::update_agent_settings,
            commands::probe_agent,
            commands::run_agent,
            commands::run_agent_acp,
            commands::run_project_agent_acp,
            commands::run_project_agent,
            commands::reset_agent_session,
            commands::memory_status,
            commands::memory_start,
            commands::memory_stop,
            commands::memory_install_pi,
            commands::memory_recent,
            commands::memory_search,
            commands::load_links,
            commands::save_links,
            commands::cancel_agent_acp,
            commands::respond_agent_permission,
            commands::export_artifact,
            commands::get_project_run_config,
            commands::select_project_run_input,
            commands::start_project_run,
            commands::get_project_run,
            commands::list_project_runs,
            commands::cancel_project_run,
            commands::get_project_run_events,
            commands::list_project_run_artifacts,
            commands::get_project_run_metrics,
            commands::read_project_run_log,
            commands::read_project_run_artifact,
            commands::export_project_run_artifact,
            commands::confirm_close
        ])
        .export(
            specta_typescript::Typescript::default(),
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../frontend/src/lib/bindings.ts"
            ),
        )
        .expect("failed to export TypeScript bindings");
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.set_focus();
            }
        }))
        .setup(|app| {
            let (data_dir, plugins_root, python) =
                default_paths(app.handle()).map_err(Box::<dyn std::error::Error>::from)?;
            let state = AppState::new(data_dir, plugins_root, python)
                .map_err(Box::<dyn std::error::Error>::from)?;
            let _ = commands::runs::resume_queued(&state);
            app.manage(state);

            let handle = app.handle().clone();
            if let Some(window) = app.get_webview_window("main") {
                let event_handle = handle.clone();
                window.on_window_event(move |event| {
                    if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                        let state = event_handle.state::<AppState>();
                        if state.has_active_runs() {
                            api.prevent_close();
                            let _ = event_handle.emit("close-blocked", ());
                        }
                    }
                });
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_app_info,
            commands::search_skills_market,
            commands::search_mcp_market,
            commands::list_library,
            commands::install_library_skill,
            commands::list_plugins,
            commands::get_plugin,
            commands::get_plugin_symbols,
            commands::read_plugin_source,
            commands::select_run_input,
            commands::start_run,
            commands::get_run,
            commands::list_runs,
            commands::cancel_run,
            commands::get_run_events,
            commands::list_run_artifacts,
            commands::get_run_metrics,
            commands::read_run_log,
            commands::read_artifact,
            commands::get_settings,
            commands::update_settings,
            commands::update_agent_runtime,
            commands::update_agent_permission,
            commands::check_python_env,
            commands::open_project,
            commands::open_project_at,
            commands::import_project,
            commands::import_project_at,
            commands::create_project,
            commands::create_project_at,
            commands::copy_text,
            commands::export_alignment,
            commands::export_alignment_at,
            commands::open_external_url,
            commands::search_project,
            commands::open_example_project,
            commands::apply_agent_change,
            commands::get_open_project,
            commands::close_project,
            commands::get_project_tree,
            commands::read_project_file,
            commands::read_project_binary_file,
            commands::list_recent_projects,
            commands::list_local_agents,
            commands::list_agent_models,
            commands::list_runtime_capabilities,
            commands::list_agent_catalog,
            commands::get_agent_settings,
            commands::update_agent_settings,
            commands::probe_agent,
            commands::run_agent,
            commands::run_agent_acp,
            commands::run_project_agent_acp,
            commands::run_project_agent,
            commands::reset_agent_session,
            commands::memory_status,
            commands::memory_start,
            commands::memory_stop,
            commands::memory_install_pi,
            commands::memory_recent,
            commands::memory_search,
            commands::load_links,
            commands::save_links,
            commands::cancel_agent_acp,
            commands::respond_agent_permission,
            commands::export_artifact,
            commands::get_project_run_config,
            commands::select_project_run_input,
            commands::start_project_run,
            commands::get_project_run,
            commands::list_project_runs,
            commands::cancel_project_run,
            commands::get_project_run_events,
            commands::list_project_run_artifacts,
            commands::get_project_run_metrics,
            commands::read_project_run_log,
            commands::read_project_run_artifact,
            commands::export_project_run_artifact,
            commands::confirm_close
        ])
        .build(tauri::generate_context!())
        .expect("error while building Heron")
        .run({
            let agent_exit_started = Arc::new(AtomicBool::new(false));
            move |app, event| match event {
                tauri::RunEvent::ExitRequested { api, code, .. } => {
                    let state = app.state::<AppState>();
                    if agent_exit_started.swap(true, Ordering::SeqCst) || !state.has_active_agents()
                    {
                        return;
                    }
                    api.prevent_exit();
                    let handle = app.clone();
                    std::thread::spawn(move || {
                        let state = handle.state::<AppState>();
                        if let Err(error) =
                            state.cancel_agents_and_wait(std::time::Duration::from_secs(15))
                        {
                            eprintln!("Heron exit left an Agent process tree unconfirmed: {error}");
                            let _ = handle.emit("agent-cleanup-unconfirmed", error);
                        }
                        handle.exit(code.unwrap_or(0));
                    });
                }
                tauri::RunEvent::Exit => {
                    let state = app.state::<AppState>();
                    state.cancel_all_and_wait(std::time::Duration::from_secs(15));
                    if let Err(error) = state.close_project() {
                        eprintln!("Heron exit left the project open: {error}");
                    }
                }
                _ => {}
            }
        });
}
