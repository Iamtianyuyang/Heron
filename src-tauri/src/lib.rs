mod commands;
mod links;
mod memory;
mod sidecar;
mod state;

use std::path::PathBuf;

use state::{AppState, CloseReadiness};
use tauri::Manager;
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};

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
    let state = app.state::<AppState>();
    if let Err(error) = state.prepare_exit(cancel) {
        state.abort_close();
        return Err(error);
    }
    app.exit(code);
    Ok(())
}

fn close_in_background(app: tauri::AppHandle, cancel: bool, code: i32) {
    tauri::async_runtime::spawn_blocking(move || {
        if let Err(error) = close_and_exit(&app, cancel, code) {
            let mut dialog = app
                .dialog()
                .message(error)
                .title("无法退出 Heron")
                .kind(MessageDialogKind::Error);
            if let Some(window) = app.get_webview_window("main") {
                dialog = dialog.parent(&window);
            }
            dialog.show(|_| {});
        }
    });
}

fn close_prompt_message(readiness: CloseReadiness) -> &'static str {
    match readiness {
        CloseReadiness::WorkRunning => {
            "实验、Agent 或模型发现仍在运行。取消并确认清理完成后，Heron 会退出。"
        }
        CloseReadiness::AdmissionInFlight => {
            "仍有操作正在进行。取消并确认清理完成后，Heron 会退出。"
        }
        CloseReadiness::Quiescent => "确认清理完成后，Heron 会退出。",
    }
}

fn request_window_close(app: &tauri::AppHandle) {
    let state = app.state::<AppState>();
    if !state.begin_close() {
        return;
    }
    let readiness = state.close_readiness();
    if readiness == CloseReadiness::Quiescent {
        close_in_background(app.clone(), false, 0);
        return;
    }
    let Some(window) = app.get_webview_window("main") else {
        state.abort_close();
        return;
    };
    let app = app.clone();
    window
        .dialog()
        .message(close_prompt_message(readiness))
        .title("退出 Heron？")
        .buttons(MessageDialogButtons::OkCancelCustom(
            "取消并退出".into(),
            "继续运行".into(),
        ))
        .parent(&window)
        .show(move |confirmed| {
            if confirmed {
                close_in_background(app, true, 0);
            } else {
                app.state::<AppState>().abort_close();
            }
        });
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
                if state.begin_close() {
                    close_in_background(app.clone(), true, code.unwrap_or(0));
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::{close_prompt_message, CloseReadiness};

    #[test]
    fn close_prompt_names_running_work_but_not_a_bare_admission() {
        let work = close_prompt_message(CloseReadiness::WorkRunning);
        assert!(work.contains("仍在运行"), "{work}");
        let admission = close_prompt_message(CloseReadiness::AdmissionInFlight);
        assert!(admission.contains("操作正在进行"), "{admission}");
        assert!(!admission.contains("仍在运行"), "{admission}");
    }
}
