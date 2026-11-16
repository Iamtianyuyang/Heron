mod commands;
mod state;

use std::path::{Path, PathBuf};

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
    let modules_root = match std::env::var_os("HERON_MODULES_DIR") {
        Some(path) => PathBuf::from(path),
        None if cfg!(debug_assertions) => {
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../modules")
        }
        None => data_dir.join("modules"),
    };
    let python = std::env::var_os("HERON_PYTHON").map(PathBuf::from);
    Ok((data_dir, modules_root, python))
}

const SEED_MODULE: &str = "ddpm-2d";

fn seed_modules(data_dir: &Path, resource_dir: &Path) -> Result<(), String> {
    let destination = data_dir.join("modules");
    if destination.symlink_metadata().is_ok() {
        return Ok(());
    }
    std::fs::create_dir_all(data_dir).map_err(|error| error.to_string())?;
    let staging = tempfile::Builder::new()
        .prefix("heron-modules-")
        .tempdir_in(data_dir)
        .map_err(|error| error.to_string())?;
    for relative in [
        "module.yaml",
        "theory.md",
        "src/ddpm.py",
        "src/runner.py",
        "tests/test_ddpm.py",
    ] {
        let target = staging.path().join(SEED_MODULE).join(relative);
        std::fs::create_dir_all(target.parent().unwrap()).map_err(|error| error.to_string())?;
        std::fs::copy(
            resource_dir.join("seed").join(SEED_MODULE).join(relative),
            target,
        )
        .map_err(|error| format!("无法播种示例模块 {relative}: {error}"))?;
    }
    if destination.symlink_metadata().is_ok() {
        return Ok(());
    }
    std::fs::rename(staging.path(), &destination).map_err(|error| error.to_string())?;
    Ok(())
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
            commands::list_modules,
            commands::get_module,
            commands::get_module_symbols,
            commands::read_module_source,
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
            commands::check_python_env,
            commands::run_agent,
            commands::run_agent_acp,
            commands::cancel_agent_acp,
            commands::respond_agent_permission,
            commands::export_artifact,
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
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.set_focus();
            }
        }))
        .setup(|app| {
            let (data_dir, modules_root, python) =
                default_paths(app.handle()).map_err(Box::<dyn std::error::Error>::from)?;
            if !cfg!(debug_assertions) && std::env::var_os("HERON_MODULES_DIR").is_none() {
                let resources = app.path().resource_dir()?;
                seed_modules(&data_dir, &resources).map_err(Box::<dyn std::error::Error>::from)?;
            }
            let state = AppState::new(data_dir, modules_root, python)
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
            commands::list_modules,
            commands::get_module,
            commands::get_module_symbols,
            commands::read_module_source,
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
            commands::check_python_env,
            commands::run_agent,
            commands::run_agent_acp,
            commands::cancel_agent_acp,
            commands::respond_agent_permission,
            commands::export_artifact,
            commands::confirm_close
        ])
        .run(tauri::generate_context!())
        .expect("error while running Heron");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seeds_once_and_preserves_existing_modules() {
        let temp = tempfile::tempdir().unwrap();
        let resources = temp.path().join("resources");
        let source = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../modules")
            .join(SEED_MODULE);
        let config: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let bundled = config["bundle"]["resources"].as_object().unwrap();
        for relative in [
            "module.yaml",
            "theory.md",
            "src/ddpm.py",
            "src/runner.py",
            "tests/test_ddpm.py",
        ] {
            assert_eq!(
                bundled
                    .get(&format!("../modules/{SEED_MODULE}/{relative}"))
                    .and_then(|value| value.as_str()),
                Some(format!("seed/{SEED_MODULE}/{relative}").as_str())
            );
            let target = resources.join("seed").join(SEED_MODULE).join(relative);
            std::fs::create_dir_all(target.parent().unwrap()).unwrap();
            std::fs::copy(source.join(relative), target).unwrap();
        }
        let data = temp.path().join("data");
        seed_modules(&data, &resources).unwrap();
        let manifest = data.join("modules").join(SEED_MODULE).join("module.yaml");
        assert!(manifest.is_file());
        assert!(data
            .join("modules")
            .join(SEED_MODULE)
            .join("src/runner.py")
            .is_file());
        std::fs::write(&manifest, "user change").unwrap();
        seed_modules(&data, &temp.path().join("missing-resources")).unwrap();
        assert_eq!(std::fs::read_to_string(manifest).unwrap(), "user change");
    }

    #[test]
    fn failed_seed_does_not_leave_modules_directory() {
        let temp = tempfile::tempdir().unwrap();
        assert!(seed_modules(temp.path(), &temp.path().join("missing")).is_err());
        assert!(!temp.path().join("modules").exists());
    }
}
