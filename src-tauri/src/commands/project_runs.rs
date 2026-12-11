use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;

use sha2::{Digest, Sha256};

use heron_domain::manifest::PluginManifest;
use heron_domain::protocol::{RunConfig, PROTOCOL_SCHEMA_VERSION};
use heron_domain::{project_manifest_id, ProjectExperimentManifest, EXPERIMENT_PATH};
use heron_exec::RunRequest;

use crate::commands::plugins::{parameter_views, ParameterView};
use crate::commands::runs::{
    environment_summary, event_view, next_run_id, parameter_json, persist,
    record_persistence_failure, spawn_event_relay, stage_file_parameters, view, ArtifactView,
    EventView, InputSelectionView, MetricView, ParamValue, RunView,
};
use crate::state::{ActiveProjectRun, AppState};

const MAX_EXPERIMENT_BYTES: u64 = 256 * 1024;
const MAX_LOG_BYTES: usize = 64 * 1024;
const MAX_INLINE_ARTIFACT: u64 = 20 * 1024 * 1024;
const MAX_RESULT_BYTES: u64 = 1024 * 1024;

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct ProjectRunOutputView {
    pub name: String,
    pub format: String,
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct ProjectRunConfigView {
    pub experiment_id: String,
    pub experiment_name: String,
    pub runner_kind: String,
    pub entry: String,
    pub timeout_seconds: u32,
    pub parameters: Vec<ParameterView>,
    pub outputs: Vec<ProjectRunOutputView>,
}

struct LoadedExperiment {
    root: PathBuf,
    identity: String,
    experiment: ProjectExperimentManifest,
    plugin: PluginManifest,
    manifest_source: PathBuf,
    manifest_sha256: String,
}

fn project_identity(state: &AppState) -> Result<(PathBuf, String), String> {
    let root = state
        .project_root()
        .ok_or_else(|| "没有打开的项目".to_string())?;
    let canonical = root.canonicalize().map_err(|error| error.to_string())?;
    let identity = canonical.to_string_lossy().to_string();
    Ok((canonical, identity))
}

fn owned_run(state: &AppState, run_id: &str) -> Result<(heron_store::RunRecord, PathBuf), String> {
    let (root, _) = project_identity(state)?;
    let run = state
        .db
        .get_run(run_id)?
        .ok_or_else(|| format!("run `{run_id}` not found"))?;
    let stored = run
        .project_root
        .as_deref()
        .ok_or_else(|| format!("run `{run_id}` is not a project run"))?;
    let stored_root = Path::new(stored)
        .canonicalize()
        .map_err(|_| format!("run `{run_id}` project is unavailable"))?;
    if stored_root != root {
        return Err(format!("run `{run_id}` belongs to another project"));
    }
    Ok((run, root))
}

fn load_experiment(state: &AppState) -> Result<Option<LoadedExperiment>, String> {
    let (root, identity) = project_identity(state)?;
    let path = root.join(EXPERIMENT_PATH);
    if !path.is_file() {
        return Ok(None);
    }
    let canonical = path.canonicalize().map_err(|error| error.to_string())?;
    if !canonical.starts_with(&root) {
        return Err("experiments/experiment.yaml escapes the project root".to_string());
    }
    let file = fs::File::open(&canonical).map_err(|error| error.to_string())?;
    let bytes = heron_exec::read_at_most(file, MAX_EXPERIMENT_BYTES as usize)
        .map_err(|error| error.to_string())?;
    if bytes.len() as u64 > MAX_EXPERIMENT_BYTES {
        return Err("experiments/experiment.yaml exceeds 256 KiB".to_string());
    }
    let text = String::from_utf8(bytes).map_err(|error| error.to_string())?;
    let manifest_sha256 = heron_store::sha256_hex(text.as_bytes());
    let experiment = ProjectExperimentManifest::parse(&text)?;
    let plugin = experiment.as_plugin_manifest();
    let runner_path = match &plugin.runner {
        heron_domain::Runner::Python { entry, .. } => root.join(entry),
        heron_domain::Runner::Executable { path, .. } => root.join(path),
    }
    .canonicalize()
    .map_err(|_| "experiment runner entry is missing".to_string())?;
    if !runner_path.starts_with(&root) || !runner_path.is_file() {
        return Err("experiment runner entry escapes the project root".to_string());
    }
    Ok(Some(LoadedExperiment {
        root,
        identity,
        experiment,
        plugin,
        manifest_source: canonical,
        manifest_sha256,
    }))
}

fn config_view(loaded: &LoadedExperiment) -> ProjectRunConfigView {
    ProjectRunConfigView {
        experiment_id: loaded.experiment.id.clone(),
        experiment_name: loaded.experiment.name.clone(),
        runner_kind: loaded.experiment.runner_kind().to_string(),
        entry: loaded.experiment.entry().to_string(),
        timeout_seconds: loaded.experiment.runner.timeout_seconds() as u32,
        parameters: parameter_views(&loaded.plugin),
        outputs: loaded
            .experiment
            .outputs
            .iter()
            .map(|output| ProjectRunOutputView {
                name: output.name.clone(),
                format: output.format.clone(),
            })
            .collect(),
    }
}

pub fn config(state: &AppState) -> Result<Option<ProjectRunConfigView>, String> {
    Ok(load_experiment(state)?.as_ref().map(config_view))
}

pub async fn select_input(
    app: &tauri::AppHandle,
    state: &AppState,
    parameter: &str,
) -> Result<Option<InputSelectionView>, String> {
    use heron_domain::parameters::ParameterSpec;
    use tauri_plugin_dialog::DialogExt;
    let loaded = load_experiment(state)?
        .ok_or_else(|| "项目没有 experiments/experiment.yaml 运行配置".to_string())?;
    let ParameterSpec::File(spec) = loaded
        .plugin
        .parameters
        .get(parameter)
        .ok_or_else(|| format!("未知文件参数 `{parameter}`"))?
    else {
        return Err(format!("参数 `{parameter}` 不是文件参数"));
    };
    let extension = spec
        .format
        .trim()
        .trim_start_matches('.')
        .to_ascii_lowercase();
    let (sender, receiver) = std::sync::mpsc::channel();
    app.dialog()
        .file()
        .add_filter(spec.format.as_str(), &[extension.as_str()])
        .pick_file(move |path| {
            let _ = sender.send(path);
        });
    let Some(path) = receiver.recv().map_err(|error| error.to_string())? else {
        return Ok(None);
    };
    let path = path.into_path().map_err(|error| error.to_string())?;
    let metadata = fs::metadata(&path).map_err(|error| error.to_string())?;
    if !metadata.is_file() {
        return Err("请选择文件".to_string());
    }
    const MAX_INPUT: u64 = 50 * 1024 * 1024;
    if metadata.len() > MAX_INPUT {
        return Err("输入文件不得超过 50 MB".to_string());
    }
    let file_name = path
        .file_name()
        .and_then(|value| value.to_str())
        .ok_or_else(|| "文件名不可用".to_string())?
        .to_string();
    let bytes = fs::read(&path).map_err(|error| error.to_string())?;
    let sha256 = heron_store::sha256_hex(&bytes);
    let value = format!("{sha256}/{file_name}");
    let destination = state.data_dir.join("inputs").join(&value);
    if !destination.is_file() {
        fs::create_dir_all(destination.parent().unwrap()).map_err(|error| error.to_string())?;
        fs::write(&destination, &bytes).map_err(|error| error.to_string())?;
    }
    Ok(Some(InputSelectionView {
        value,
        file_name,
        sha256,
        size: metadata.len() as f64,
    }))
}

pub async fn start(
    state: &AppState,
    parameters: BTreeMap<String, ParamValue>,
    events: Option<tauri::ipc::Channel<EventView>>,
) -> crate::commands::error::CommandResult<RunView> {
    state.ensure_open_for_work()?;
    let loaded = load_experiment(state)?
        .ok_or_else(|| "项目没有 experiments/experiment.yaml 运行配置".to_string())?;
    let probe_root = loaded.root.clone();
    let probe_setting = state.python_setting();
    let preflight = tauri::async_runtime::spawn_blocking(move || {
        crate::commands::experiment_env::evaluate_at(
            &probe_root,
            &probe_setting,
            None,
            std::time::Duration::from_secs(10),
        )
    })
    .await
    .map_err(|error| crate::commands::error::CommandError::new("internal", error.to_string()))??;
    let _transition = state
        .project_transition
        .lock()
        .map_err(|_| "project transition lock poisoned".to_string())?;
    ensure_current_project(state.project_root().as_deref(), &loaded.root)?;
    if !matches!(
        preflight.state,
        crate::commands::experiment_env::EnvironmentState::Ready
            | crate::commands::experiment_env::EnvironmentState::NotApplicable
    ) {
        return Err(crate::commands::error::CommandError::new(
            "experiment_environment_not_ready",
            "运行环境未就绪，无法启动实验",
        )
        .with_details(crate::commands::error::CommandErrorDetails {
            environment: preflight,
        }));
    }
    let parameters = parameters
        .into_iter()
        .map(|(name, value)| {
            let json = parameter_json(&loaded.plugin, &name, value);
            (name, json)
        })
        .collect();
    let config = RunConfig {
        schema_version: PROTOCOL_SCHEMA_VERSION.to_string(),
        parameters,
    };
    let mut validated = loaded
        .plugin
        .validate_run_config(&config)
        .map_err(|issues| {
            issues
                .iter()
                .map(|issue| format!("{}: {}", issue.field, issue.message))
                .collect::<Vec<_>>()
                .join("; ")
        })?;
    let run_id = format!("project-{}", next_run_id());
    state.try_begin_project_run(&run_id, loaded.root.clone())?;
    let mut row_inserted = false;
    let mut marker_created = false;
    let result: Result<RunView, String> = (|| {
        let run_dir = state.data_dir.join("runs").join(&run_id);
        heron_exec::create_run_dir(&run_dir)?;
        fs::copy(&loaded.manifest_source, run_dir.join("experiment.yaml"))
            .map_err(|error| error.to_string())?;
        let input_files = stage_file_parameters(
            &state.data_dir,
            &run_dir,
            &loaded.plugin,
            &mut validated.parameters,
        )?;
        let parameters_json =
            serde_json::to_string(&validated.parameters).map_err(|error| error.to_string())?;
        let revision = heron_store::project_revision(&loaded.root)?;
        let revision_kind = match revision.kind {
            heron_store::RevisionKind::Git => "git",
            heron_store::RevisionKind::ContentHash => "content_hash",
        };
        let environment = environment_summary(state, preflight.interpreter.as_ref());
        let input_hash = heron_store::sha256_hex(
            serde_json::json!({ "parameters": &validated.parameters, "files": &input_files })
                .to_string()
                .as_bytes(),
        );
        let provenance = serde_json::json!({
            "run_id": run_id,
            "project_root": loaded.identity,
            "experiment_id": loaded.experiment.id,
            "manifest_id": project_manifest_id(&loaded.experiment.id),
            "manifest_sha256": loaded.manifest_sha256,
            "runner_entry": loaded.experiment.entry(),
            "revision": revision.id,
            "revision_kind": revision_kind,
            "dirty": revision.dirty,
            "parameters": validated.parameters,
            "input_files": input_files,
            "input_hash": input_hash,
            "environment": environment,
        });
        // Reserve the row before provenance is written: a duplicate id must
        // fail here instead of overwriting another run's provenance file.
        let new_run = heron_store::NewRun {
            id: run_id.clone(),
            plugin_id: project_manifest_id(&loaded.experiment.id),
            plugin_version: if loaded.experiment.version.trim().is_empty() {
                "0.1.0".to_string()
            } else {
                loaded.experiment.version.clone()
            },
            revision: revision.id,
            revision_kind: revision_kind.to_string(),
            dirty: revision.dirty,
            parameters: parameters_json,
            input_hash,
            environment,
            run_dir: run_dir.display().to_string(),
            project_root: Some(loaded.identity.clone()),
            experiment_id: Some(loaded.experiment.id.clone()),
        };
        state.db.insert_run(&new_run)?;
        row_inserted = true;
        let stored = state
            .db
            .get_run(&run_id)?
            .ok_or_else(|| "run record missing".to_string())?;
        fs::write(
            run_dir.join("provenance.json"),
            serde_json::to_vec_pretty(&provenance).map_err(|error| error.to_string())?,
        )
        .map_err(|error| error.to_string())?;
        crate::state::mark_project_run(&state.data_dir, &loaded.root, &run_id)?;
        marker_created = true;
        let relay_dir = run_dir.clone();
        let worker = spawn_worker(
            state,
            loaded.plugin.clone(),
            preflight_python(&preflight),
            loaded.root.clone(),
            run_id.clone(),
            run_dir,
            &new_run.parameters,
        )?;
        spawn_event_relay(worker, relay_dir, events);
        Ok(view(stored))
    })();
    if let Err(error) = &result {
        let message = if marker_created {
            match crate::state::clear_project_run_marker(&state.data_dir, &loaded.root, &run_id) {
                Ok(()) => error.clone(),
                Err(cleanup) => {
                    let combined = format!("{error}; 清理标记未解除: {cleanup}");
                    let _ = state.db.fail_queued_run(&run_id, &combined);
                    return Err(crate::commands::error::CommandError::from(combined));
                }
            }
        } else {
            error.clone()
        };
        if row_inserted {
            let _ = state.db.fail_queued_run(&run_id, &message);
        }
        state.finish_project_run(&run_id);
    }
    result.map_err(crate::commands::error::CommandError::from)
}

fn ensure_current_project(
    current: Option<&Path>,
    loaded: &Path,
) -> Result<(), crate::commands::error::CommandError> {
    if current != Some(loaded) {
        return Err(crate::commands::error::CommandError::new(
            "project_switched",
            "项目已切换，运行未启动",
        ));
    }
    Ok(())
}

fn preflight_python(
    view: &crate::commands::experiment_env::ExperimentEnvironmentView,
) -> Option<PathBuf> {
    view.interpreter
        .as_ref()
        .map(|view| PathBuf::from(&view.path))
}

struct WorkerCleanup {
    registry: Arc<std::sync::Mutex<std::collections::HashMap<String, Arc<AtomicBool>>>>,
    active: Arc<std::sync::Mutex<Option<ActiveProjectRun>>>,
    run_id: String,
    root: PathBuf,
    data_dir: PathBuf,
    confirmed: bool,
}

impl Drop for WorkerCleanup {
    fn drop(&mut self) {
        if let Ok(mut registry) = self.registry.lock() {
            registry.remove(&self.run_id);
        }
        // The durable receipt distinguishes "cleanup confirmed, marker removal
        // interrupted" from "cleanup never confirmed". A run's recorded status
        // always keeps the execution outcome; lock release never rewrites it.
        if !self.confirmed {
            eprintln!("project run {}: 进程清理未确认，项目保持锁定", self.run_id);
            return;
        }
        if let Err(error) =
            crate::state::finish_project_run_cleanup(&self.data_dir, &self.root, &self.run_id)
        {
            eprintln!(
                "project run {}: 清理已确认但标记未解除，项目保持锁定（重启后可恢复）: {error}",
                self.run_id
            );
            return;
        }
        if let Ok(mut active) = self.active.lock() {
            if active
                .as_ref()
                .is_some_and(|current| current.run_id == self.run_id)
            {
                *active = None;
            }
        }
    }
}

fn spawn_worker(
    state: &AppState,
    manifest: PluginManifest,
    python: Option<PathBuf>,
    root: PathBuf,
    run_id: String,
    run_dir: PathBuf,
    parameters_json: &str,
) -> Result<Receiver<()>, String> {
    if matches!(manifest.runner, heron_domain::Runner::Python { .. }) && python.is_none() {
        return Err("未配置可用的 Python 解释器".to_string());
    }
    let (relay_lifetime, worker) = mpsc::channel();
    let cancel = Arc::new(AtomicBool::new(false));
    state
        .cancel
        .lock()
        .map_err(|_| "cancel registry is poisoned".to_string())?
        .insert(run_id.clone(), cancel.clone());
    let gate = state.gate.clone();
    let db = state.db.clone();
    let registry = state.cancel.clone();
    let active = state.project_run.clone();
    let data_dir = state.data_dir.clone();
    let checks = manifest.validation.checks.clone();
    let parameters: serde_json::Map<String, serde_json::Value> =
        serde_json::from_str(parameters_json).unwrap_or_default();
    let worker_run = run_id.clone();
    std::thread::spawn(move || {
        let _relay_lifetime = relay_lifetime;
        let mut cleanup = WorkerCleanup {
            registry: registry.clone(),
            active: active.clone(),
            run_id: worker_run.clone(),
            root: root.clone(),
            data_dir,
            confirmed: false,
        };
        let (_guard, poisoned) = crate::state::lock_run_gate(&gate);
        if poisoned {
            // A previous worker panicked while holding the gate. No process
            // was launched here, so the failed status and a confirmed cleanup
            // release this run's marker instead of locking the project.
            let _ = db.finish(
                &worker_run,
                "failed",
                None,
                Some("cannot start run: the run gate is poisoned by a previous run, restart the application"),
            );
            cleanup.confirmed = true;
            return;
        }
        if cancel.load(Ordering::Relaxed) {
            let _ = db.finish(&worker_run, "canceled", None, None);
            cleanup.confirmed = true;
            return;
        }
        if let Err(error) = db.mark_running(&worker_run) {
            // No process was launched, so releasing the project is safe.
            let _ = db.finish(
                &worker_run,
                "failed",
                None,
                Some(&format!("cannot mark run running: {error}")),
            );
            cleanup.confirmed = true;
            return;
        }
        let declared_dependencies = match &manifest.runner {
            heron_domain::Runner::Python { dependencies, .. } => dependencies.clone(),
            _ => Vec::new(),
        };
        let outcome = heron_exec::execute(RunRequest {
            run_id: worker_run.clone(),
            manifest: &manifest,
            config: RunConfig {
                schema_version: PROTOCOL_SCHEMA_VERSION.to_string(),
                parameters,
            },
            plugin_root: root,
            output_dir: run_dir,
            python,
            cancel,
        });
        cleanup.confirmed = outcome.cleanup_confirmed;
        if let Err(error) = persist(
            &db,
            &worker_run,
            &checks,
            &outcome,
            Some(&declared_dependencies),
        ) {
            record_persistence_failure(&cleanup.data_dir, &worker_run, &error);
        }
    });
    Ok(worker)
}

/// Test-only one-shot read fault for the isolated E2E harness (#142).
#[cfg(feature = "e2e-faults")]
fn take_project_run_read_fault(data_dir: &std::path::Path) -> bool {
    if std::env::var("HERON_E2E_ISOLATED").as_deref() != Ok("1") {
        return false;
    }
    let marker = data_dir.join("e2e-fail-get-project-run-once");
    if marker.exists() {
        let _ = fs::remove_file(marker);
        return true;
    }
    false
}

pub fn get(state: &AppState, run_id: &str) -> Result<RunView, String> {
    #[cfg(feature = "e2e-faults")]
    if take_project_run_read_fault(&state.data_dir) {
        return Err("E2E injected project-run read failure".to_string());
    }
    owned_run(state, run_id).map(|(run, _)| view(run))
}

pub fn list(state: &AppState) -> Result<Vec<RunView>, String> {
    let (_, identity) = project_identity(state)?;
    state
        .db
        .list_project_runs(&identity)
        .map(|runs| runs.into_iter().map(view).collect())
}

pub fn cancel(state: &AppState, run_id: &str) -> Result<(), String> {
    let (run, _) = owned_run(state, run_id)?;
    if !matches!(run.status.as_str(), "queued" | "running") {
        return Ok(());
    }
    let registry = state
        .cancel
        .lock()
        .map_err(|_| "cancel registry is poisoned".to_string())?;
    match registry.get(run_id) {
        Some(flag) => {
            flag.store(true, Ordering::Relaxed);
            Ok(())
        }
        None => Err(format!("run `{run_id}` is not active")),
    }
}

pub fn events(state: &AppState, run_id: &str, from: u64) -> Result<Vec<EventView>, String> {
    let (run, _) = owned_run(state, run_id)?;
    heron_exec::read_events(&PathBuf::from(run.run_dir), from)
        .map(|events| events.into_iter().map(event_view).collect())
}

pub fn artifacts(state: &AppState, run_id: &str) -> Result<Vec<ArtifactView>, String> {
    owned_run(state, run_id)?;
    state.db.artifacts(run_id).map(|artifacts| {
        artifacts
            .into_iter()
            .map(|artifact| ArtifactView {
                name: artifact.name,
                path: artifact.path,
                size: artifact.size as f64,
                sha256: artifact.sha256,
            })
            .collect()
    })
}

pub fn metrics(state: &AppState, run_id: &str) -> Result<Vec<MetricView>, String> {
    let (run, _) = owned_run(state, run_id)?;
    let path = Path::new(&run.run_dir).join("result.json");
    let file = match fs::File::open(&path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.to_string()),
    };
    let bytes = heron_exec::read_at_most(file, MAX_RESULT_BYTES as usize)
        .map_err(|error| error.to_string())?;
    if bytes.len() as u64 > MAX_RESULT_BYTES {
        return Err("result.json exceeds 1 MiB".to_string());
    }
    let text = String::from_utf8(bytes).map_err(|error| error.to_string())?;
    let result: heron_domain::ResultManifest =
        serde_json::from_str(&text).map_err(|error| format!("invalid result.json: {error}"))?;
    let mut metrics: Vec<MetricView> = result
        .metrics
        .into_iter()
        .map(|(name, value)| MetricView {
            name,
            value: match value {
                serde_json::Value::String(value) => value,
                value => value.to_string(),
            },
        })
        .collect();
    metrics.sort_by(|left, right| left.name.cmp(&right.name));
    Ok(metrics)
}

fn log_tail(path: &Path) -> Result<String, String> {
    let mut file = fs::File::open(path).map_err(|error| error.to_string())?;
    let length = file.metadata().map_err(|error| error.to_string())?.len();
    let start = length.saturating_sub(MAX_LOG_BYTES as u64);
    file.seek(SeekFrom::Start(start))
        .map_err(|error| error.to_string())?;
    let mut bytes = Vec::with_capacity((length - start) as usize);
    file.take(MAX_LOG_BYTES as u64)
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    let first = bytes
        .iter()
        .position(|byte| (byte & 0xc0) != 0x80)
        .unwrap_or(bytes.len());
    let text = String::from_utf8_lossy(&bytes[first..]);
    if text.len() <= MAX_LOG_BYTES {
        return Ok(text.into_owned());
    }
    // Invalid bytes expand to U+FFFD; keep the IPC payload within the same
    // byte budget while preserving the end of the stream.
    let mut start = text.len() - MAX_LOG_BYTES;
    while !text.is_char_boundary(start) {
        start += 1;
    }
    Ok(text[start..].to_string())
}

pub fn log(state: &AppState, run_id: &str, stream: &str) -> Result<String, String> {
    let (run, _) = owned_run(state, run_id)?;
    let name = match stream {
        "stdout" => "stdout.log",
        "stderr" => "stderr.log",
        _ => return Err("stream must be stdout or stderr".to_string()),
    };
    log_tail(&Path::new(&run.run_dir).join(name))
}

fn hash_file(path: &Path) -> Result<String, String> {
    let mut file = fs::File::open(path).map_err(|error| error.to_string())?;
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer).map_err(|error| error.to_string())?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

fn verified_artifact(state: &AppState, run_id: &str, name: &str) -> Result<(PathBuf, u64), String> {
    let (run, _) = owned_run(state, run_id)?;
    let artifact = state
        .db
        .artifacts(run_id)?
        .into_iter()
        .find(|artifact| artifact.name == name)
        .ok_or_else(|| format!("artifact `{name}` is not registered"))?;
    if !heron_domain::is_safe_relative(&artifact.path) {
        return Err("artifact path is not safe".to_string());
    }
    let run_root = Path::new(&run.run_dir)
        .canonicalize()
        .map_err(|error| error.to_string())?;
    let path = Path::new(&run.run_dir)
        .join(&artifact.path)
        .canonicalize()
        .map_err(|_| format!("artifact `{name}` is missing"))?;
    if !path.starts_with(&run_root) || !path.is_file() {
        return Err("artifact path escapes the run directory".to_string());
    }
    let size = fs::metadata(&path)
        .map_err(|error| error.to_string())?
        .len();
    if size != artifact.size || hash_file(&path)? != artifact.sha256 {
        return Err(format!(
            "artifact `{name}` does not match the recorded hash"
        ));
    }
    Ok((path, size))
}

pub fn artifact(state: &AppState, run_id: &str, name: &str) -> Result<String, String> {
    use base64::Engine;
    let (path, size) = verified_artifact(state, run_id, name)?;
    if size > MAX_INLINE_ARTIFACT {
        return Err("artifact exceeds the 20 MiB inline limit".to_string());
    }
    let bytes = fs::read(&path).map_err(|error| error.to_string())?;
    let mime = crate::commands::runs::artifact_mime(&path);
    Ok(format!(
        "data:{mime};base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    ))
}

pub fn export_to(
    state: &AppState,
    run_id: &str,
    name: &str,
    destination: &Path,
) -> Result<(), String> {
    let (path, _) = verified_artifact(state, run_id, name)?;
    fs::copy(path, destination)
        .map(|_| ())
        .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn start_sync(
        state: &AppState,
        parameters: BTreeMap<String, ParamValue>,
        events: Option<tauri::ipc::Channel<EventView>>,
    ) -> crate::commands::error::CommandResult<RunView> {
        tauri::async_runtime::block_on(start(state, parameters, events))
    }
    use heron_store::NewRun;

    const FAKE: &str = include_str!("../../../crates/heron-exec/tests/fixtures/fake_runner.py");
    const MANIFEST: &str = r#"
schema_version: "0.1"
id: test-project
name: Project Test
version: "0.1.0"
runner:
  kind: python
  entry: experiments/runner.py
  timeout_seconds: 30
parameters:
  mode: { type: string, required: true, default: ok }
outputs:
  - { name: preview, format: json }
validation:
  checks:
    - { metric: ok, op: eq, value: 1 }
"#;

    fn python() -> PathBuf {
        if let Some(path) = std::env::var_os("HERON_TEST_PYTHON") {
            return PathBuf::from(path);
        }
        let output = std::process::Command::new("uv")
            .args(["python", "find"])
            .output()
            .expect("uv is required for project run tests");
        assert!(output.status.success());
        PathBuf::from(String::from_utf8(output.stdout).unwrap().trim())
    }

    fn fixture() -> (tempfile::TempDir, tempfile::TempDir) {
        let projects = tempfile::tempdir().unwrap();
        let project = projects.path().join("project");
        fs::create_dir_all(project.join("experiments")).unwrap();
        fs::write(project.join(EXPERIMENT_PATH), MANIFEST).unwrap();
        fs::write(project.join("experiments/runner.py"), FAKE).unwrap();
        (projects, tempfile::tempdir().unwrap())
    }

    fn make_state(projects: &tempfile::TempDir, data: &tempfile::TempDir) -> AppState {
        AppState::new(
            data.path().to_path_buf(),
            projects.path().join("plugins"),
            Some(python()),
        )
        .unwrap()
    }

    fn wait(state: &AppState, id: &str) -> RunView {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        loop {
            let run = get(state, id).unwrap();
            if matches!(
                run.status.as_str(),
                "succeeded" | "failed" | "canceled" | "interrupted"
            ) {
                return run;
            }
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }

    // The terminal run status is persisted before the worker's cleanup drop
    // releases the project, and the drop clears the pending marker before it
    // clears the active-run slot. Wait for both observables within one
    // deadline so a loaded machine cannot expose the gap between them.
    fn wait_for_run_release(state: &AppState, data: &Path, root: &Path) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        loop {
            let marker_gone = !pending_marker(data, root).exists();
            let active_cleared = state.project_run.lock().unwrap().is_none();
            if marker_gone && active_cleared {
                return;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "the finished run kept {}",
                match (marker_gone, active_cleared) {
                    (false, false) => "the project marker and the project active",
                    (false, true) => "the project marker",
                    _ => "the project active",
                }
            );
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
    }

    #[test]
    fn environment_preflight_refuses_without_creating_run_state() {
        let (projects, data) = fixture();
        let project = projects.path().join("project");
        let state = AppState::new(
            data.path().to_path_buf(),
            projects.path().join("plugins"),
            None,
        )
        .unwrap();
        state
            .open_project(project.canonicalize().unwrap(), "Project")
            .unwrap();
        let error = start_sync(&state, BTreeMap::new(), None).unwrap_err();
        assert_eq!(error.code, "experiment_environment_not_ready");
        assert!(state
            .db
            .list_project_runs(&state.project_root().unwrap().display().to_string())
            .unwrap()
            .is_empty());
        assert!(
            !state.data_dir.join("runs").exists()
                || fs::read_dir(state.data_dir.join("runs"))
                    .unwrap()
                    .next()
                    .is_none()
        );
        assert!(!pending_marker(data.path(), &project.canonicalize().unwrap()).exists());
    }

    #[test]
    fn ddpm_manifest_declares_exact_import_dependencies() {
        let text = fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../examples/ddpm-2d/experiments/experiment.yaml"
        ))
        .unwrap();
        let manifest = ProjectExperimentManifest::parse(&text).unwrap();
        match manifest.as_plugin_manifest().runner {
            heron_domain::Runner::Python { dependencies, .. } => {
                assert_eq!(dependencies, vec!["matplotlib", "numpy"])
            }
            _ => panic!("expected python runner"),
        }
    }

    #[test]
    fn executable_runner_is_not_applicable_without_python() {
        let (projects, data) = fixture();
        let project = projects.path().join("project");
        fs::write(
            project.join(EXPERIMENT_PATH),
            MANIFEST
                .replace("kind: python", "kind: executable")
                .replace(
                    "entry: experiments/runner.py",
                    "path: experiments/runner.py",
                ),
        )
        .unwrap();
        let state = AppState::new(
            data.path().to_path_buf(),
            projects.path().join("plugins"),
            None,
        )
        .unwrap();
        state
            .open_project(project.canonicalize().unwrap(), "Project")
            .unwrap();
        let view = crate::commands::experiment_env::evaluate_at(
            &state.project_root().unwrap(),
            &state.python_setting(),
            None,
            std::time::Duration::from_secs(1),
        )
        .unwrap();
        assert!(matches!(
            view.state,
            crate::commands::experiment_env::EnvironmentState::NotApplicable
        ));
    }

    #[test]
    fn declared_missing_dependency_refusal_carries_environment_details() {
        let (projects, data) = fixture();
        let project = projects.path().join("project");
        fs::write(
            project.join(EXPERIMENT_PATH),
            MANIFEST.replace(
                "timeout_seconds: 30",
                "timeout_seconds: 30
  dependencies: [\"definitely_missing_heron_dep\"]",
            ),
        )
        .unwrap();
        let state = make_state(&projects, &data);
        state
            .open_project(project.canonicalize().unwrap(), "Project")
            .unwrap();
        let error = start_sync(&state, BTreeMap::new(), None).unwrap_err();
        assert_eq!(error.code, "experiment_environment_not_ready");
        assert!(error.details.is_some());
    }

    #[test]
    fn no_stored_python_refuses_before_any_run_row_or_directory() {
        let (projects, data) = fixture();
        let project = projects.path().join("project");
        let state = AppState::new(
            data.path().to_path_buf(),
            projects.path().join("plugins"),
            None,
        )
        .unwrap();
        state
            .open_project(project.canonicalize().unwrap(), "Project")
            .unwrap();
        assert_eq!(state.python_setting().path, None);
        let error = start_sync(&state, BTreeMap::new(), None).unwrap_err();
        assert_eq!(error.code, "experiment_environment_not_ready");
        assert!(matches!(
            error.details.unwrap().environment.state,
            crate::commands::experiment_env::EnvironmentState::NotConfigured
        ));
        assert!(state.db.list_runs(None).unwrap().is_empty());
        assert!(!data
            .path()
            .join("runs")
            .read_dir()
            .map(|mut entries| entries.next().is_some())
            .unwrap_or(false));
        assert!(!pending_marker(data.path(), &project.canonicalize().unwrap()).exists());
    }

    #[test]
    fn empty_dependency_list_is_ready_and_the_evaluated_path_is_the_spawn_path() {
        let (projects, data) = fixture();
        let project = projects.path().join("project");
        let state = make_state(&projects, &data);
        state
            .open_project(project.canonicalize().unwrap(), "Project")
            .unwrap();
        let view = crate::commands::experiment_env::evaluate_at(
            &state.project_root().unwrap(),
            &state.python_setting(),
            Some(&python()),
            std::time::Duration::from_secs(10),
        )
        .unwrap();
        assert!(matches!(
            view.state,
            crate::commands::experiment_env::EnvironmentState::Ready
        ));
        assert!(view.required_dependencies.is_empty());
        assert_eq!(preflight_python(&view), Some(python()));
        let run = start_sync(&state, BTreeMap::new(), None).unwrap();
        let provenance: serde_json::Value = serde_json::from_str(
            &fs::read_to_string(PathBuf::from(&run.run_dir).join("provenance.json")).unwrap(),
        )
        .unwrap();
        let environment: serde_json::Value =
            serde_json::from_str(provenance["environment"].as_str().unwrap()).unwrap();
        assert_eq!(
            environment["python"].as_str(),
            Some(python().display().to_string().as_str())
        );
        wait_for_run_release(&state, data.path(), &project.canonicalize().unwrap());
    }

    #[test]
    fn stale_loaded_root_is_not_applied() {
        let temp = tempfile::tempdir().unwrap();
        let loaded = temp.path().join("a");
        let current = temp.path().join("b");
        let error = ensure_current_project(Some(&current), &loaded).unwrap_err();
        assert_eq!(error.code, "project_switched");
        ensure_current_project(Some(&loaded), &loaded).unwrap();
    }

    #[test]
    fn starts_and_exposes_a_project_run() {
        let (projects, data) = fixture();
        let state = make_state(&projects, &data);
        let project = projects.path().join("project");
        state
            .open_project(project.canonicalize().unwrap(), "Project")
            .unwrap();
        let config = config(&state).unwrap().unwrap();
        assert_eq!(config.experiment_id, "test-project");
        let run = start_sync(&state, BTreeMap::new(), None).unwrap();
        assert_eq!(run.status, "queued");
        let finished = wait(&state, &run.id);
        assert_eq!(finished.status, "succeeded", "{:?}", finished.error);
        assert_eq!(finished.validation_status, "passed");
        assert_eq!(list(&state).unwrap().len(), 1);
        assert_eq!(artifacts(&state, &run.id).unwrap().len(), 1);
        assert!(artifact(&state, &run.id, "preview")
            .unwrap()
            .starts_with("data:application/json;base64,"));
        cancel(&state, &run.id).unwrap();
        let run_dir = Path::new(&finished.run_dir);
        assert!(run_dir.join("experiment.yaml").is_file());
        let provenance = fs::read_to_string(run_dir.join("provenance.json")).unwrap();
        assert!(provenance.contains("manifest_sha256"));
        assert!(provenance.contains("runner_entry"));
    }

    #[test]
    fn rejects_an_experiment_manifest_over_the_size_cap() {
        let (projects, data) = fixture();
        let state = make_state(&projects, &data);
        let root = projects.path().join("project").canonicalize().unwrap();
        state.open_project(root.clone(), "Project").unwrap();
        let manifest_path = root.join(EXPERIMENT_PATH);
        let mut text = fs::read_to_string(&manifest_path).unwrap();
        text.push_str(&"#".repeat(MAX_EXPERIMENT_BYTES as usize));
        fs::write(&manifest_path, text).unwrap();
        assert_eq!(
            config(&state).unwrap_err(),
            "experiments/experiment.yaml exceeds 256 KiB"
        );
    }

    #[test]
    fn metrics_reads_result_json_under_the_size_cap() {
        let (projects, data) = fixture();
        let state = make_state(&projects, &data);
        let root = projects.path().join("project").canonicalize().unwrap();
        state.open_project(root.clone(), "Project").unwrap();
        insert_run(&state, &root, "metrics-bounds", false);
        let run_dir = state.data_dir.join("runs").join("metrics-bounds");

        assert!(metrics(&state, "metrics-bounds").unwrap().is_empty());

        fs::create_dir_all(&run_dir).unwrap();
        let mut text = String::from("{\"metrics\":{\"ok\":1}}");
        text.push_str(&" ".repeat(MAX_RESULT_BYTES as usize - text.len()));
        assert_eq!(text.len() as u64, MAX_RESULT_BYTES);
        fs::write(run_dir.join("result.json"), &text).unwrap();
        let at_limit = metrics(&state, "metrics-bounds").unwrap();
        assert_eq!(at_limit.len(), 1);
        assert_eq!(at_limit[0].name, "ok");
        assert_eq!(at_limit[0].value, "1");

        text.push(' ');
        fs::write(run_dir.join("result.json"), &text).unwrap();
        assert_eq!(
            metrics(&state, "metrics-bounds").unwrap_err(),
            "result.json exceeds 1 MiB"
        );
    }

    #[test]
    fn enforces_one_active_run_and_project_ownership() {
        let (projects, data) = fixture();
        let state = make_state(&projects, &data);
        let project_a = projects.path().join("project");
        state
            .open_project(project_a.canonicalize().unwrap(), "A")
            .unwrap();
        let run = start_sync(
            &state,
            BTreeMap::from([("mode".to_string(), ParamValue::Text("sleep".into()))]),
            None,
        )
        .unwrap();
        assert!(start_sync(&state, BTreeMap::new(), None).is_err());
        let project_b = projects.path().join("other");
        fs::create_dir_all(project_b.join("experiments")).unwrap();
        fs::write(project_b.join(EXPERIMENT_PATH), MANIFEST).unwrap();
        fs::write(project_b.join("experiments/runner.py"), FAKE).unwrap();
        assert!(state
            .open_project(project_b.canonicalize().unwrap(), "B")
            .is_err());
        assert!(state.close_project().is_err());
        let ready = Path::new(&run.run_dir).join("events.jsonl");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !ready.exists() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(ready.exists(), "runner did not start");
        cancel(&state, &run.id).unwrap();
        let _ = wait(&state, &run.id);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while state.project_run.lock().unwrap().is_some() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        state
            .open_project(project_b.canonicalize().unwrap(), "B")
            .unwrap();
        assert!(get(&state, &run.id).is_err());
        assert!(list(&state).unwrap().is_empty());
        assert!(cancel(&state, &run.id).is_err());
    }

    #[test]
    fn concurrent_start_and_project_switch_keep_run_with_its_project() {
        let (projects, data) = fixture();
        let state = Arc::new(make_state(&projects, &data));
        let first = projects.path().join("project").canonicalize().unwrap();
        let second = projects.path().join("other");
        fs::create_dir_all(second.join("experiments")).unwrap();
        fs::write(second.join(EXPERIMENT_PATH), MANIFEST).unwrap();
        fs::write(second.join("experiments/runner.py"), FAKE).unwrap();
        let second = second.canonicalize().unwrap();
        state.open_project(first.clone(), "A").unwrap();
        let barrier = Arc::new(std::sync::Barrier::new(3));
        let run_state = state.clone();
        let run_barrier = barrier.clone();
        let run_thread = std::thread::spawn(move || {
            run_barrier.wait();
            start_sync(
                &run_state,
                BTreeMap::from([("mode".into(), ParamValue::Text("sleep".into()))]),
                None,
            )
        });
        let switch_state = state.clone();
        let switch_barrier = barrier.clone();
        let switch_root = second.clone();
        let switch_thread = std::thread::spawn(move || {
            switch_barrier.wait();
            switch_state.open_project(switch_root, "B")
        });
        barrier.wait();
        let started = run_thread.join().unwrap();
        let switched = switch_thread.join().unwrap();
        let active_root = state.project_root().unwrap();
        assert_eq!(active_root, if switched.is_ok() { second } else { first });
        if let Ok(run) = started {
            let stored = state.db.get_run(&run.id).unwrap().unwrap();
            assert_eq!(PathBuf::from(stored.project_root.unwrap()), active_root);
            cancel(&state, &run.id).unwrap();
            let _ = wait(&state, &run.id);
        } else {
            assert!(
                switched.is_ok(),
                "start may only refuse because the project switched"
            );
        }
    }

    #[test]
    fn cancel_while_waiting_for_gate_never_starts_runner() {
        let (projects, data) = fixture();
        let state = make_state(&projects, &data);
        state
            .open_project(
                projects.path().join("project").canonicalize().unwrap(),
                "Project",
            )
            .unwrap();
        let gate = state.gate.lock().unwrap();
        let run = start_sync(&state, BTreeMap::new(), None).unwrap();
        cancel(&state, &run.id).unwrap();
        drop(gate);
        let finished = wait(&state, &run.id);
        assert_eq!(finished.status, "canceled");
        assert!(
            !Path::new(&finished.run_dir).join("run.json").exists(),
            "canceled queued runner was started"
        );
    }

    #[test]
    fn a_poisoned_gate_fails_the_project_run_and_releases_the_marker() {
        let (projects, data) = fixture();
        let state = make_state(&projects, &data);
        let root = projects.path().join("project").canonicalize().unwrap();
        state.open_project(root.clone(), "Project").unwrap();
        let poisoned = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = state.gate.lock().unwrap();
            panic!("poison the run gate");
        }));
        assert!(poisoned.is_err());

        let run = start_sync(&state, BTreeMap::new(), None).unwrap();
        let finished = wait(&state, &run.id);
        assert_eq!(finished.status, "failed");
        assert!(
            finished
                .error
                .as_deref()
                .is_some_and(|error| error.contains("run gate is poisoned")),
            "{:?}",
            finished.error
        );
        assert!(
            !Path::new(&finished.run_dir).join("run.json").exists(),
            "a run rejected by the poisoned gate must not start the runner"
        );
        wait_for_run_release(&state, data.path(), &root);
        assert!(
            state.project_run.lock().unwrap().is_none(),
            "the failed run kept the project active"
        );
    }

    fn insert_run(state: &AppState, root: &Path, id: &str, running: bool) {
        state
            .db
            .insert_run(&NewRun {
                id: id.to_string(),
                plugin_id: "project-test-project".to_string(),
                plugin_version: "0.1.0".to_string(),
                revision: "test".to_string(),
                revision_kind: "content_hash".to_string(),
                dirty: false,
                parameters: "{}".to_string(),
                input_hash: "hash".to_string(),
                environment: "{}".to_string(),
                run_dir: state.data_dir.join("runs").join(id).display().to_string(),
                project_root: Some(root.to_string_lossy().to_string()),
                experiment_id: Some("test-project".to_string()),
            })
            .unwrap();
        if running {
            state.db.mark_running(id).unwrap();
        }
    }

    fn pending_marker(data: &Path, root: &Path) -> PathBuf {
        let key = heron_store::sha256_hex(root.to_string_lossy().as_bytes());
        data.join("run-markers").join(format!("{key}.pending"))
    }

    fn receipt_marker(data: &Path, root: &Path) -> PathBuf {
        let key = heron_store::sha256_hex(root.to_string_lossy().as_bytes());
        data.join("run-markers").join(format!("{key}.cleaned"))
    }

    #[test]
    fn unconfirmed_cleanup_keeps_project_blocked_after_restart() {
        let (projects, data) = fixture();
        let root = projects.path().join("project").canonicalize().unwrap();
        let state = make_state(&projects, &data);
        state.open_project(root.clone(), "Project").unwrap();
        state
            .try_begin_project_run("unconfirmed", root.clone())
            .unwrap();
        insert_run(&state, &root, "unconfirmed", true);
        crate::state::mark_project_run(data.path(), &root, "unconfirmed").unwrap();
        #[cfg(target_os = "linux")]
        {
            // No live scope exists in this fixture. Write a legacy marker
            // without a unit so startup keeps the run blocked rather than
            // asking the real user manager about a unit that never existed.
            fs::write(pending_marker(data.path(), &root), "unconfirmed").unwrap();
        }
        drop(WorkerCleanup {
            registry: state.cancel.clone(),
            active: state.project_run.clone(),
            run_id: "unconfirmed".into(),
            root: root.clone(),
            data_dir: data.path().to_path_buf(),
            confirmed: false,
        });
        assert!(state.close_project().is_err());
        drop(state);
        let restarted = make_state(&projects, &data);
        let error = restarted.open_project(root.clone(), "Project").unwrap_err();
        assert!(error.contains("清理尚未确认"), "{error}");
        crate::state::clear_project_run_marker(data.path(), &root, "unconfirmed").unwrap();
        restarted.open_project(root, "Project").unwrap();
    }

    #[test]
    fn confirmed_cleanup_releases_project_marker() {
        let (projects, data) = fixture();
        let root = projects.path().join("project").canonicalize().unwrap();
        let state = make_state(&projects, &data);
        state.open_project(root.clone(), "Project").unwrap();
        state
            .try_begin_project_run("confirmed", root.clone())
            .unwrap();
        insert_run(&state, &root, "confirmed", true);
        crate::state::mark_project_run(data.path(), &root, "confirmed").unwrap();
        drop(WorkerCleanup {
            registry: state.cancel.clone(),
            active: state.project_run.clone(),
            run_id: "confirmed".into(),
            root,
            data_dir: data.path().to_path_buf(),
            confirmed: true,
        });
        state.close_project().unwrap();
    }

    #[test]
    fn marker_removal_failure_keeps_active_without_rewriting_run_status() {
        let (projects, data) = fixture();
        let root = projects.path().join("project").canonicalize().unwrap();
        let state = make_state(&projects, &data);
        state.open_project(root.clone(), "Project").unwrap();
        state
            .try_begin_project_run("mismatch", root.clone())
            .unwrap();
        insert_run(&state, &root, "mismatch", true);
        state
            .db
            .finish("mismatch", "succeeded", Some(0), None)
            .unwrap();
        crate::state::mark_project_run(data.path(), &root, "mismatch").unwrap();
        fs::write(pending_marker(data.path(), &root), "another-run").unwrap();
        drop(WorkerCleanup {
            registry: state.cancel.clone(),
            active: state.project_run.clone(),
            run_id: "mismatch".into(),
            root: root.clone(),
            data_dir: data.path().to_path_buf(),
            confirmed: true,
        });
        assert!(state.close_project().is_err(), "active marker was released");
        let stored = state.db.get_run("mismatch").unwrap().unwrap();
        assert_eq!(stored.status, "succeeded");
        assert_eq!(stored.error, None);
        assert!(pending_marker(data.path(), &root).exists());
    }

    #[test]
    fn startup_without_marker_storage_keeps_run_active_and_blocks_open() {
        let (projects, data) = fixture();
        let root = projects.path().join("project").canonicalize().unwrap();
        let state = make_state(&projects, &data);
        insert_run(&state, &root, "unmarked", true);
        // Occupy the marker directory path with a file so no marker can be written.
        fs::write(data.path().join("run-markers"), "blocked").unwrap();
        drop(state);
        let restarted = make_state(&projects, &data);
        assert_eq!(
            restarted.db.get_run("unmarked").unwrap().unwrap().status,
            "running",
            "a run without recovery evidence must not be interrupted"
        );
        let error = restarted.open_project(root.clone(), "Project").unwrap_err();
        assert!(error.contains("清理尚未确认"), "{error}");
        fs::remove_file(data.path().join("run-markers")).unwrap();
        drop(restarted);
        let reopened = make_state(&projects, &data);
        assert!(reopened
            .open_project(root.clone(), "Project")
            .unwrap_err()
            .contains("清理尚未确认"));
        crate::state::clear_project_run_marker(data.path(), &root, "unmarked").unwrap();
        reopened.open_project(root, "Project").unwrap();
    }

    #[test]
    fn missing_project_root_is_recoverable_after_recreation() {
        let (projects, data) = fixture();
        let state = make_state(&projects, &data);
        let root = projects.path().join("gone");
        assert!(!root.exists());
        insert_run(&state, &root, "missing-root", true);
        drop(state);
        let restarted = make_state(&projects, &data);
        assert_eq!(
            restarted
                .db
                .get_run("missing-root")
                .unwrap()
                .unwrap()
                .status,
            "interrupted"
        );
        fs::create_dir_all(&root).unwrap();
        let error = restarted.open_project(root.clone(), "Project").unwrap_err();
        assert!(error.contains("清理尚未确认"), "{error}");
        assert!(pending_marker(data.path(), &root).exists());
        crate::state::clear_project_run_marker(data.path(), &root, "missing-root").unwrap();
        restarted.open_project(root, "Project").unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn read_only_project_root_does_not_change_run_recovery() {
        use std::os::unix::fs::PermissionsExt;
        let (projects, data) = fixture();
        let root = projects.path().join("project").canonicalize().unwrap();
        let state = make_state(&projects, &data);
        state.open_project(root.clone(), "Project").unwrap();
        fs::set_permissions(&root, fs::Permissions::from_mode(0o555)).unwrap();
        let run = start_sync(&state, BTreeMap::new(), None).unwrap();
        let finished = wait(&state, &run.id);
        fs::set_permissions(&root, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(finished.status, "succeeded", "{:?}", finished.error);
        wait_for_run_release(&state, data.path(), &root);
        state.close_project().unwrap();
    }

    #[test]
    fn restart_clears_marker_left_between_queue_and_launch() {
        let (projects, data) = fixture();
        let root = projects.path().join("project").canonicalize().unwrap();
        let state = make_state(&projects, &data);
        insert_run(&state, &root, "not-launched", false);
        crate::state::mark_project_run(data.path(), &root, "not-launched").unwrap();
        drop(state);
        let restarted = make_state(&projects, &data);
        restarted.open_project(root.clone(), "Project").unwrap();
        assert!(!root.join(".heron.run-pending").exists());
        assert_eq!(
            restarted
                .db
                .get_run("not-launched")
                .unwrap()
                .unwrap()
                .status,
            "interrupted"
        );
    }

    #[test]
    fn restart_resolves_confirmed_cleanup_receipt() {
        let (projects, data) = fixture();
        let root = projects.path().join("project").canonicalize().unwrap();
        let state = make_state(&projects, &data);
        insert_run(&state, &root, "cleaned", true);
        crate::state::mark_project_run(data.path(), &root, "cleaned").unwrap();
        crate::state::confirm_project_run_cleanup(data.path(), &root, "cleaned").unwrap();
        drop(state);
        let restarted = make_state(&projects, &data);
        restarted.open_project(root.clone(), "Project").unwrap();
        assert!(!pending_marker(data.path(), &root).exists());
        assert!(!receipt_marker(data.path(), &root).exists());
    }

    #[test]
    fn bounds_utf8_log_tail() {
        let (_, data) = fixture();
        let path = data.path().join("large.log");
        let mut text = "x".repeat(MAX_LOG_BYTES);
        text.push('界');
        fs::write(&path, text).unwrap();
        let tail = log_tail(&path).unwrap();
        assert!(tail.ends_with('界'));
        assert!(tail.len() <= MAX_LOG_BYTES + 3);
    }

    #[test]
    fn bounds_lossy_decoded_log_tail() {
        let (_, data) = fixture();
        let path = data.path().join("binary.log");
        // 0xff is never valid UTF-8, so each byte decodes to a 3-byte
        // replacement character and the decoded tail exceeds the byte limit.
        fs::write(&path, vec![0xff; MAX_LOG_BYTES * 2]).unwrap();
        let tail = log_tail(&path).unwrap();
        assert!(tail.len() <= MAX_LOG_BYTES, "{} bytes", tail.len());
        assert!(tail.chars().all(|character| character == '\u{fffd}'));
    }

    #[test]
    fn startup_interrupts_project_runs_and_does_not_resume_them() {
        let (projects, data) = fixture();
        let project = projects.path().join("project");
        let run_dir = data.path().join("runs/stale");
        fs::create_dir_all(&run_dir).unwrap();
        let state = make_state(&projects, &data);
        state
            .open_project(project.canonicalize().unwrap(), "Project")
            .unwrap();
        state
            .db
            .insert_run(&NewRun {
                id: "stale".to_string(),
                plugin_id: "project-test-project".to_string(),
                plugin_version: "0.1.0".to_string(),
                revision: "test".to_string(),
                revision_kind: "content_hash".to_string(),
                dirty: false,
                parameters: "{}".to_string(),
                input_hash: "hash".to_string(),
                environment: "{}".to_string(),
                run_dir: run_dir.display().to_string(),
                project_root: Some(
                    project
                        .canonicalize()
                        .unwrap()
                        .to_string_lossy()
                        .to_string(),
                ),
                experiment_id: Some("test-project".to_string()),
            })
            .unwrap();
        state.db.mark_running("stale").unwrap();
        drop(state);
        let restarted = make_state(&projects, &data);
        let root = project.canonicalize().unwrap();
        assert!(restarted
            .open_project(root.clone(), "Project")
            .unwrap_err()
            .contains("清理尚未确认"));
        crate::state::clear_project_run_marker(data.path(), &root, "stale").unwrap();
        restarted.open_project(root, "Project").unwrap();
        let stored = restarted.db.get_run("stale").unwrap().unwrap();
        assert_eq!(stored.status, "interrupted");
        assert_eq!(list(&restarted).unwrap().len(), 1);
        assert!(!restarted.runs_unsettled());
    }
}
