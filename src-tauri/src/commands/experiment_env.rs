use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use heron_domain::{PluginManifest, Runner};
use serde::Serialize;

use crate::commands::error::{CommandError, CommandResult};
use crate::commands::settings::run_python_with_timeout;
use crate::state::{AppState, PythonSetting, PythonSource};

pub const MINIMUM_PYTHON: &str = "3.9";
const PROBE_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum EnvironmentState {
    NotConfigured,
    PathInvalid,
    NotRunnable,
    VersionUnsupported,
    DependenciesMissing,
    Ready,
    CheckFailed,
    NotApplicable,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum InterpreterSource {
    Stored,
    Environment,
    Candidate,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct InterpreterView {
    pub path: String,
    pub source: InterpreterSource,
    pub version: Option<String>,
    pub implementation: Option<String>,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct DependencyStatusView {
    pub name: String,
    pub present: Option<bool>,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct EnvironmentFailureView {
    pub code: String,
    pub message: String,
    pub hint: Option<String>,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct ExperimentEnvironmentView {
    pub experiment_id: String,
    pub runner_kind: String,
    pub state: EnvironmentState,
    pub interpreter: Option<InterpreterView>,
    pub required_dependencies: Vec<DependencyStatusView>,
    pub missing_dependencies: Vec<String>,
    pub minimum_python: String,
    pub checked_at: f64,
    pub fingerprint: String,
    pub failure: Option<EnvironmentFailureView>,
}

struct ProbeReport {
    version: String,
    implementation: String,
    dependencies: Vec<(String, bool)>,
}

fn now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as f64)
        .unwrap_or(0.0)
}

fn view(
    manifest: &PluginManifest,
    source: InterpreterSource,
    path: Option<PathBuf>,
) -> ExperimentEnvironmentView {
    let (runner_kind, dependencies) = match &manifest.runner {
        Runner::Python { dependencies, .. } => ("python", dependencies.clone()),
        Runner::Executable { .. } => ("executable", Vec::new()),
    };
    ExperimentEnvironmentView {
        experiment_id: manifest.id.clone(),
        runner_kind: runner_kind.to_string(),
        state: if runner_kind == "executable" {
            EnvironmentState::NotApplicable
        } else {
            EnvironmentState::NotConfigured
        },
        interpreter: path.map(|path| InterpreterView {
            path: path.display().to_string(),
            source,
            version: None,
            implementation: None,
        }),
        required_dependencies: dependencies
            .into_iter()
            .map(|name| DependencyStatusView {
                name,
                present: None,
            })
            .collect(),
        missing_dependencies: Vec::new(),
        minimum_python: MINIMUM_PYTHON.to_string(),
        checked_at: now_ms(),
        fingerprint: String::new(),
        failure: None,
    }
}

fn parse_report(stdout: &str) -> Result<ProbeReport, String> {
    let begin = stdout
        .rfind("HERON_PROBE_BEGIN")
        .ok_or_else(|| "检查返回了无法识别的结果".to_string())?;
    let end = stdout[begin..]
        .find("HERON_PROBE_END")
        .map(|i| begin + i)
        .ok_or_else(|| "检查返回了无法识别的结果".to_string())?;
    let body = stdout[begin + "HERON_PROBE_BEGIN".len()..end].trim();
    let value: serde_json::Value =
        serde_json::from_str(body).map_err(|_| "检查返回了无法识别的结果".to_string())?;
    let version = value
        .get("version")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "检查返回了无法识别的结果".to_string())?
        .to_string();
    let implementation = value
        .get("implementation")
        .and_then(|v| v.as_str())
        .unwrap_or("Python")
        .to_string();
    let mut dependencies = Vec::new();
    if let Some(map) = value.get("dependencies").and_then(|v| v.as_object()) {
        for (name, present) in map {
            dependencies.push((name.clone(), present.as_bool().unwrap_or(false)));
        }
    }
    Ok(ProbeReport {
        version,
        implementation,
        dependencies,
    })
}

fn version_supported(version: &str) -> bool {
    let mut parts = version
        .split('.')
        .filter_map(|part| part.parse::<u32>().ok());
    let major = parts.next().unwrap_or(0);
    let minor = parts.next().unwrap_or(0);
    major > 3 || (major == 3 && minor >= 9)
}

pub fn evaluate_at(
    root: &Path,
    setting: &PythonSetting,
    candidate: Option<&Path>,
    timeout: Duration,
) -> Result<ExperimentEnvironmentView, String> {
    let path = root.join("experiments/experiment.yaml");
    let text = fs::read_to_string(&path).map_err(|error| error.to_string())?;
    let experiment = heron_domain::experiment::ProjectExperimentManifest::parse(&text)?;
    let manifest = experiment.as_plugin_manifest();
    let (source, selected) = match candidate {
        Some(path) => (InterpreterSource::Candidate, Some(path.to_path_buf())),
        None => match (setting.path.clone(), setting.source) {
            (Some(path), Some(PythonSource::Stored)) => (InterpreterSource::Stored, Some(path)),
            (Some(path), Some(PythonSource::Environment)) => {
                (InterpreterSource::Environment, Some(path))
            }
            _ => (InterpreterSource::Stored, None),
        },
    };
    let mut result = view(&manifest, source.clone(), selected.clone());
    if result.runner_kind == "executable" {
        return Ok(result);
    }
    let Some(python) = selected else {
        return Ok(result);
    };
    result.state = EnvironmentState::PathInvalid;
    if !python.is_absolute() {
        result.failure = Some(EnvironmentFailureView {
            code: "path_not_absolute".into(),
            message: "解释器路径必须是绝对路径".into(),
            hint: None,
        });
        return Ok(result);
    }
    if !python.exists() {
        result.failure = Some(EnvironmentFailureView {
            code: "path_missing".into(),
            message: "解释器路径不存在".into(),
            hint: None,
        });
        return Ok(result);
    }
    if !python.is_file() {
        result.failure = Some(EnvironmentFailureView {
            code: "path_not_file".into(),
            message: "解释器路径不是文件".into(),
            hint: None,
        });
        return Ok(result);
    }
    let dependencies = match &manifest.runner {
        Runner::Python { dependencies, .. } => dependencies.clone(),
        _ => Vec::new(),
    };
    let script = "import importlib.util,json,platform,sys\nr={'version':platform.python_version(),'implementation':platform.python_implementation(),'dependencies':{}}\nfor n in sys.argv[1:]:\n try:r['dependencies'][n]=importlib.util.find_spec(n) is not None\n except Exception:r['dependencies'][n]=False\nprint('HERON_PROBE_BEGIN');print(json.dumps(r));print('HERON_PROBE_END')";
    let args: Vec<&str> = dependencies.iter().map(String::as_str).collect();
    result.state = EnvironmentState::NotRunnable;
    let stdout = match run_python_with_timeout(&python, script, &args, timeout) {
        Ok(stdout) => stdout,
        Err(error) => {
            let (state, code, hint) = if error.starts_with("Python 环境检查超时") {
                (EnvironmentState::CheckFailed, "timeout", None)
            } else if error.contains("os error 1920") {
                (
                    EnvironmentState::NotRunnable,
                    "spawn_failed",
                    Some("windows_app_alias".to_string()),
                )
            } else {
                (EnvironmentState::NotRunnable, "spawn_failed", None)
            };
            result.state = state;
            result.failure = Some(EnvironmentFailureView {
                code: code.into(),
                message: error.chars().take(512).collect(),
                hint,
            });
            return Ok(result);
        }
    };
    let report = match parse_report(&stdout) {
        Ok(report) => report,
        Err(error) => {
            result.failure = Some(EnvironmentFailureView {
                code: "probe_invalid".into(),
                message: error,
                hint: None,
            });
            return Ok(result);
        }
    };
    result.interpreter = Some(InterpreterView {
        path: python.display().to_string(),
        source,
        version: Some(report.version.clone()),
        implementation: Some(report.implementation),
    });
    for dep in &mut result.required_dependencies {
        dep.present = report
            .dependencies
            .iter()
            .find(|(name, _)| name == &dep.name)
            .map(|(_, present)| *present);
    }
    result.missing_dependencies = result
        .required_dependencies
        .iter()
        .filter(|dep| dep.present == Some(false))
        .map(|dep| dep.name.clone())
        .collect();
    result.checked_at = now_ms();
    result.fingerprint = heron_store::sha256_hex(
        format!("{}|{}|{}", python.display(), text, dependencies.join(",")).as_bytes(),
    );
    if !version_supported(&report.version) {
        result.state = EnvironmentState::VersionUnsupported;
        result.failure = Some(EnvironmentFailureView {
            code: "version_unsupported".into(),
            message: format!("需要 {MINIMUM_PYTHON} 或更高（当前 {}）", report.version),
            hint: None,
        });
    } else if !result.missing_dependencies.is_empty() {
        result.state = EnvironmentState::DependenciesMissing;
    } else {
        result.state = EnvironmentState::Ready;
    }
    Ok(result)
}

pub fn evaluate(
    state: &AppState,
    candidate: Option<&Path>,
) -> Result<ExperimentEnvironmentView, String> {
    let root = state
        .project_root()
        .ok_or_else(|| "没有打开的项目".to_string())?;
    evaluate_at(&root, &state.python_setting(), candidate, PROBE_TIMEOUT)
}

pub fn check(
    state: &AppState,
    candidate: Option<String>,
) -> CommandResult<ExperimentEnvironmentView> {
    let candidate = candidate.map(PathBuf::from);
    evaluate(state, candidate.as_deref()).map_err(CommandError::from)
}

pub fn set_interpreter(state: &AppState, python: Option<String>) -> CommandResult<()> {
    state.set_python(python).map_err(CommandError::from)
}
