mod commands;
mod links;
mod memory;
mod navigation;
mod sidecar;
mod state;

use std::path::PathBuf;

use state::{AppState, ClosePhase, CloseReadiness};
use tauri::{Emitter, Manager};

#[cfg(all(feature = "e2e-faults", not(debug_assertions)))]
compile_error!("the e2e-faults feature is only available in debug builds");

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

fn close_and_exit(app: &tauri::AppHandle, cancel: bool, code: i32) -> Result<(), String> {
    app.state::<AppState>().prepare_exit(cancel)?;
    app.exit(code);
    Ok(())
}

fn close_in_background(app: tauri::AppHandle, cancel: bool, code: i32) {
    let worker = app.clone();
    tauri::async_runtime::spawn(async move {
        let result =
            tauri::async_runtime::spawn_blocking(move || close_and_exit(&worker, cancel, code))
                .await;
        let failure = match result {
            Ok(Ok(())) => None,
            Ok(Err(error)) => Some(error),
            Err(error) => Some(format!("关闭任务失败：{error}")),
        };
        if let Some(error) = failure {
            app.state::<AppState>().abort_close();
            app.state::<AppState>().record_close_error(error.clone());
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.emit("close-failed", error.clone());
            }
            eprintln!("close failed: {error}");
        }
    });
}

fn request_window_close(app: &tauri::AppHandle) {
    let state = app.state::<AppState>();
    match state.close_phase() {
        ClosePhase::Closing => {
            if state.cancel_close() {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.emit("close-cancelled", ());
                }
            }
            return;
        }
        ClosePhase::Cleaning | ClosePhase::Ready => return,
        ClosePhase::Idle => {}
    }
    commands::close::maybe_inject_close_fault(&state);
    let readiness = state.close_readiness();
    if readiness == CloseReadiness::Quiescent {
        if state.begin_close_and_cleanup() {
            close_in_background(app.clone(), false, 0);
        }
        return;
    }
    if !state.begin_close() {
        return;
    }
    let Some(window) = app.get_webview_window("main") else {
        state.abort_close();
        return;
    };
    let view = commands::close::CloseStateView {
        pending: true,
        phase: Some("confirm".to_string()),
        message: Some(commands::close::prompt_message(readiness).to_string()),
        error: None,
    };
    if window.emit("close-requested", view).is_err() {
        state.abort_close();
    }
}

/// Export the TypeScript bindings consumed by the frontend.
///
/// The command list includes development-only commands (`import_project_at`,
/// `create_project_at`), which are compiled only in debug builds, so this
/// export exists only there as well. Run it with
/// `cargo run -p heron-desktop --bin export_bindings`.
#[cfg(debug_assertions)]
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
            commands::close::get_close_state,
            commands::close::cancel_close,
            commands::close::confirm_close,
            commands::open_project,
            commands::open_project_at,
            commands::import_project,
            commands::import_project_at,
            commands::create_project,
            commands::create_project_at,
            commands::copy_text,
            commands::export_alignment,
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
            commands::check_experiment_environment,
            commands::set_python_interpreter,
            commands::select_python_interpreter,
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
            commands::export_project_run_artifact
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
        .plugin(navigation::guard())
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

            if let Some(window) = app.get_webview_window("main") {
                let handle = app.handle().clone();
                window.on_window_event(move |event| {
                    if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                        api.prevent_close();
                        request_window_close(&handle);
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
            commands::close::get_close_state,
            commands::close::cancel_close,
            commands::close::confirm_close,
            commands::open_project,
            commands::open_project_at,
            commands::import_project,
            #[cfg(debug_assertions)]
            commands::import_project_at,
            commands::create_project,
            #[cfg(debug_assertions)]
            commands::create_project_at,
            commands::copy_text,
            commands::export_alignment,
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
            commands::check_experiment_environment,
            commands::set_python_interpreter,
            commands::select_python_interpreter,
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
            commands::export_project_run_artifact
        ])
        .build(tauri::generate_context!())
        .expect("error while building Heron")
        .run(|app, event| {
            if let tauri::RunEvent::ExitRequested { api, code, .. } = event {
                let state = app.state::<AppState>();
                if state.exit_ready() {
                    return;
                }
                // ExitRequested is preventable. Exit is already committed by Tauri.
                api.prevent_exit();
                match state.close_phase() {
                    ClosePhase::Closing => {
                        // An OS-initiated exit closes the prompt and proceeds with
                        // cancellation; it must not block logout indefinitely.
                        // Emit only when this request actually canceled the
                        // prompt: a confirm that already moved to Cleaning must
                        // not make the dialog vanish on a phantom event.
                        if state.cancel_close() {
                            if let Some(window) = app.get_webview_window("main") {
                                let _ = window.emit("close-cancelled", ());
                            }
                        }
                        if state.begin_close_and_cleanup() {
                            close_in_background(app.clone(), true, code.unwrap_or(0));
                        }
                    }
                    ClosePhase::Cleaning => {}
                    ClosePhase::Idle => {
                        if state.begin_close_and_cleanup() {
                            close_in_background(app.clone(), true, code.unwrap_or(0));
                        }
                    }
                    ClosePhase::Ready => {}
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::CloseReadiness;
    use crate::commands::close::prompt_message;

    #[test]
    fn close_prompt_names_running_work_but_not_a_bare_admission() {
        let work = prompt_message(CloseReadiness::WorkRunning);
        assert!(work.contains("仍在运行"), "{work}");
        let admission = prompt_message(CloseReadiness::AdmissionInFlight);
        assert!(admission.contains("操作正在进行"), "{admission}");
        assert!(!admission.contains("仍在运行"), "{admission}");
    }
}
