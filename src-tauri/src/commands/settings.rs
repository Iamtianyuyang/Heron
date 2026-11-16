use std::process::Command;

use heron_domain::manifest::Runner;

use crate::commands::modules::discover;
use crate::state::AppState;

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct SettingsView {
    pub python: Option<String>,
    pub agent_program: Option<String>,
    pub agent_args: Vec<String>,
    pub data_dir: String,
    pub modules_root: String,
    pub version: String,
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct EnvCheck {
    pub python: String,
    pub python_version: Option<String>,
    pub dependencies: Vec<String>,
    pub missing: Vec<String>,
}

pub fn get(state: &AppState) -> SettingsView {
    let (agent_program, agent_args) = state.agent_config();
    SettingsView {
        python: state.python_path().map(|path| path.display().to_string()),
        agent_program: agent_program.map(|path| path.display().to_string()),
        agent_args,
        data_dir: state.data_dir.display().to_string(),
        modules_root: state.modules_root.display().to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
    }
}

pub fn update(
    state: &AppState,
    python: Option<String>,
    agent_program: Option<String>,
    agent_args: Vec<String>,
) -> Result<SettingsView, String> {
    state.set_python(python)?;
    state.set_agent(agent_program, agent_args)?;
    Ok(get(state))
}

pub fn check_python_env(state: &AppState, module_id: &str) -> Result<EnvCheck, String> {
    let python = state
        .python_path()
        .ok_or_else(|| "请先在设置中配置 Python 解释器".to_string())?;
    let report = discover(&state.modules_root)?;
    let module = report
        .modules
        .iter()
        .find(|module| module.manifest.id == module_id)
        .ok_or_else(|| format!("module `{module_id}` is not registered"))?;
    let dependencies = match &module.manifest.runner {
        Runner::Python { dependencies, .. } => dependencies.clone(),
        Runner::Executable { .. } => Vec::new(),
    };
    let python_version = run_python(&python, "import sys; print(sys.version.split()[0])")
        .ok()
        .map(|value| value.trim().to_string());
    let missing = dependencies
        .iter()
        .filter(|dependency| run_python(&python, &format!("import {dependency}")).is_err())
        .cloned()
        .collect();
    Ok(EnvCheck {
        python: python.display().to_string(),
        python_version,
        dependencies,
        missing,
    })
}

fn run_python(python: &std::path::Path, code: &str) -> Result<String, String> {
    let output = Command::new(python)
        .args(["-c", code])
        .output()
        .map_err(|error| error.to_string())?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).to_string())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn python() -> PathBuf {
        let output = Command::new("uv")
            .args(["python", "find"])
            .output()
            .expect("uv is required for settings tests");
        assert!(output.status.success());
        PathBuf::from(String::from_utf8(output.stdout).unwrap().trim())
    }

    fn modules_root() -> PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../modules")
            .canonicalize()
            .unwrap()
    }

    #[test]
    fn persists_and_validates_interpreter() {
        let temp = tempfile::tempdir().unwrap();
        let state = AppState::new(temp.path().to_path_buf(), modules_root(), None).unwrap();
        assert!(update(&state, Some("does/not/exist".to_string()), None, Vec::new()).is_err());
        let view = update(
            &state,
            Some(python().display().to_string()),
            Some(python().display().to_string()),
            vec!["-c".into(), "print(1)".into()],
        )
        .unwrap();
        assert!(view.agent_program.is_some());
        assert_eq!(view.agent_args.len(), 2);
        assert!(view.python.is_some());
        let reloaded = AppState::new(temp.path().to_path_buf(), modules_root(), None).unwrap();
        assert_eq!(reloaded.python_path(), Some(python()));
    }

    #[test]
    fn reports_missing_dependencies() {
        let temp = tempfile::tempdir().unwrap();
        let state =
            AppState::new(temp.path().to_path_buf(), modules_root(), Some(python())).unwrap();
        let check = check_python_env(&state, "acoustics.wave2d.fd2").unwrap();
        assert!(check.dependencies.contains(&"numpy".to_string()));
        assert!(
            !check.missing.contains(&"numpy".to_string())
                || check.missing.contains(&"matplotlib".to_string())
        );
        assert!(check.python_version.is_some());
    }
}
