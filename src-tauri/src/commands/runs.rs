use std::fs;
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use heron_domain::protocol::{RunConfig, PROTOCOL_SCHEMA_VERSION};
use heron_exec::{RunOutcome, RunRequest, RunStatus};

use crate::commands::plugins::discover;
use crate::state::AppState;

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct RunView {
    pub id: String,
    pub plugin_id: String,
    pub plugin_version: String,
    pub revision: String,
    pub revision_kind: String,
    pub dirty: bool,
    pub parameters: String,
    pub input_hash: String,
    pub environment: String,
    pub status: String,
    pub validation_status: String,
    pub exit_code: Option<i32>,
    pub error: Option<String>,
    pub run_dir: String,
    pub created_at: f64,
    pub started_at: Option<f64>,
    pub finished_at: Option<f64>,
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct ArtifactView {
    pub name: String,
    pub path: String,
    pub size: f64,
    pub sha256: String,
}

#[derive(Debug, Clone, serde::Deserialize, specta::Type)]
#[serde(untagged)]
pub enum ParamValue {
    Number(f64),
    Boolean(bool),
    Text(String),
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct InputSelectionView {
    pub value: String,
    pub file_name: String,
    pub sha256: String,
    pub size: f64,
}

pub async fn select_input(
    app: &tauri::AppHandle,
    state: &AppState,
    plugin_id: &str,
    parameter: &str,
) -> Result<Option<InputSelectionView>, String> {
    use heron_domain::parameters::ParameterSpec;
    use tauri_plugin_dialog::DialogExt;
    let report = discover(&state.plugins_root)?;
    let plugin = report
        .plugins
        .iter()
        .find(|plugin| plugin.manifest.id == plugin_id)
        .ok_or_else(|| format!("plugin `{plugin_id}` is not registered"))?;
    let ParameterSpec::File(spec) = plugin
        .manifest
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

pub fn start(
    state: &AppState,
    plugin_id: &str,
    parameters: std::collections::BTreeMap<String, ParamValue>,
    events: Option<tauri::ipc::Channel<EventView>>,
) -> Result<RunView, String> {
    let report = discover(&state.plugins_root)?;
    let plugin = report
        .plugins
        .iter()
        .find(|plugin| plugin.manifest.id == plugin_id)
        .ok_or_else(|| format!("plugin `{plugin_id}` is not registered"))?;
    let parameters = parameters
        .into_iter()
        .map(|(name, value)| {
            let json = parameter_json(&plugin.manifest, &name, value);
            (name, json)
        })
        .collect();
    let config = RunConfig {
        schema_version: PROTOCOL_SCHEMA_VERSION.to_string(),
        parameters,
    };
    let mut validated = plugin
        .manifest
        .validate_run_config(&config)
        .map_err(|issues| {
            issues
                .iter()
                .map(|issue| format!("{}: {}", issue.field, issue.message))
                .collect::<Vec<_>>()
                .join("; ")
        })?;
    let run_id = next_run_id();
    let run_dir = state.data_dir.join("runs").join(&run_id);
    fs::create_dir_all(&run_dir).map_err(|error| error.to_string())?;
    let input_files = stage_file_parameters(
        &state.data_dir,
        &run_dir,
        &plugin.manifest,
        &mut validated.parameters,
    )?;
    let parameters_json =
        serde_json::to_string(&validated.parameters).map_err(|error| error.to_string())?;
    let revision = heron_store::revision(&plugin.root)?;
    let revision_kind = match revision.kind {
        heron_store::RevisionKind::Git => "git",
        heron_store::RevisionKind::ContentHash => "content_hash",
    };
    let environment = environment_summary(state);
    let input_hash = heron_store::sha256_hex(
        serde_json::json!({ "parameters": &validated.parameters, "files": &input_files })
            .to_string()
            .as_bytes(),
    );
    let provenance = serde_json::json!({
        "run_id": run_id,
        "plugin_id": plugin_id,
        "plugin_version": plugin.manifest.version,
        "revision": revision.id,
        "revision_kind": revision_kind,
        "dirty": revision.dirty,
        "parameters": validated.parameters,
        "input_files": input_files,
        "input_hash": input_hash,
        "environment": environment,
    });
    fs::write(
        run_dir.join("provenance.json"),
        serde_json::to_vec_pretty(&provenance).map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())?;

    let new_run = heron_store::NewRun {
        id: run_id.clone(),
        plugin_id: plugin.manifest.id.clone(),
        plugin_version: plugin.manifest.version.clone(),
        revision: revision.id.clone(),
        revision_kind: revision_kind.to_string(),
        dirty: revision.dirty,
        parameters: parameters_json,
        input_hash,
        environment,
        run_dir: run_dir.display().to_string(),
        project_root: None,
        experiment_id: None,
    };
    state.db.insert_run(&new_run)?;
    let stored = state
        .db
        .get_run(&run_id)?
        .ok_or_else(|| "run record missing".to_string())?;

    let relay_dir = run_dir.clone();
    spawn_worker(
        state,
        plugin.manifest.clone(),
        plugin.root.clone(),
        run_id.clone(),
        run_dir,
        &new_run.parameters,
    )?;
    if let Some(channel) = events {
        let registry = state.cancel.clone();
        let run_id = run_id.clone();
        std::thread::spawn(move || {
            let mut cursor = 0_u64;
            loop {
                if let Ok(batch) = heron_exec::tail_events(&relay_dir, cursor) {
                    for event in batch {
                        cursor = event.seq;
                        let _ = channel.send(event_view(event));
                    }
                }
                let active = registry
                    .lock()
                    .map(|registry| registry.contains_key(&run_id))
                    .unwrap_or(false);
                if !active {
                    if let Ok(batch) = heron_exec::tail_events(&relay_dir, cursor) {
                        for event in batch {
                            let _ = channel.send(event_view(event));
                        }
                    }
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
        });
    }

    Ok(view(stored))
}

pub(crate) fn event_view(event: heron_domain::protocol::EventLine) -> EventView {
    EventView {
        seq: event.seq as u32,
        ts: event.ts,
        event_type: match event.event_type {
            heron_domain::protocol::EventType::Progress => "progress",
            heron_domain::protocol::EventType::Message => "message",
            heron_domain::protocol::EventType::Warning => "warning",
            heron_domain::protocol::EventType::Error => "error",
        }
        .to_string(),
        progress: event.progress,
        message: event.message,
    }
}

pub(crate) trait RunPersistence {
    fn mark_running(&self, run_id: &str) -> Result<(), String>;
    fn add_artifact(&self, artifact: &heron_store::ArtifactRecord) -> Result<(), String>;
    fn set_validation(&self, run_id: &str, validation_status: &str) -> Result<(), String>;
    fn finish(
        &self,
        run_id: &str,
        status: &str,
        exit_code: Option<i32>,
        error: Option<&str>,
    ) -> Result<(), String>;
}

impl RunPersistence for heron_store::Database {
    fn mark_running(&self, run_id: &str) -> Result<(), String> {
        heron_store::Database::mark_running(self, run_id)
    }

    fn add_artifact(&self, artifact: &heron_store::ArtifactRecord) -> Result<(), String> {
        heron_store::Database::add_artifact(self, artifact)
    }

    fn set_validation(&self, run_id: &str, validation_status: &str) -> Result<(), String> {
        heron_store::Database::set_validation(self, run_id, validation_status)
    }

    fn finish(
        &self,
        run_id: &str,
        status: &str,
        exit_code: Option<i32>,
        error: Option<&str>,
    ) -> Result<(), String> {
        heron_store::Database::finish(self, run_id, status, exit_code, error)
    }
}

struct RunCleanup {
    registry: Arc<std::sync::Mutex<std::collections::HashMap<String, Arc<AtomicBool>>>>,
    run_id: String,
}

impl Drop for RunCleanup {
    fn drop(&mut self) {
        if let Ok(mut registry) = self.registry.lock() {
            registry.remove(&self.run_id);
        }
    }
}

struct WorkerJob<'a> {
    manifest: &'a heron_domain::manifest::PluginManifest,
    plugin_root: std::path::PathBuf,
    run_dir: std::path::PathBuf,
    parameters: serde_json::Map<String, serde_json::Value>,
    checks: &'a [heron_domain::manifest::CheckSpec],
    python: Option<std::path::PathBuf>,
    cancel: Arc<AtomicBool>,
}

pub(crate) fn spawn_worker(
    state: &AppState,
    manifest: heron_domain::manifest::PluginManifest,
    plugin_root: std::path::PathBuf,
    run_id: String,
    run_dir: std::path::PathBuf,
    parameters_json: &str,
) -> Result<(), String> {
    let cancel = Arc::new(AtomicBool::new(false));
    state
        .cancel
        .lock()
        .map_err(|_| "cancel registry is poisoned".to_string())?
        .insert(run_id.clone(), cancel.clone());
    let gate = state.gate.clone();
    let db = state.db.clone();
    let registry = state.cancel.clone();
    let python = state.python_path();
    let checks = manifest.validation.checks.clone();
    let worker_parameters: serde_json::Map<String, serde_json::Value> =
        serde_json::from_str(parameters_json).unwrap_or_default();
    std::thread::spawn(move || {
        let _guard = gate.lock().expect("run gate poisoned");
        run_worker(
            &db,
            registry,
            &run_id,
            WorkerJob {
                manifest: &manifest,
                plugin_root,
                run_dir,
                parameters: worker_parameters,
                checks: &checks,
                python,
                cancel,
            },
        );
    });
    Ok(())
}

fn run_worker(
    db: &impl RunPersistence,
    registry: Arc<std::sync::Mutex<std::collections::HashMap<String, Arc<AtomicBool>>>>,
    run_id: &str,
    job: WorkerJob<'_>,
) {
    let _cleanup = RunCleanup {
        registry,
        run_id: run_id.to_string(),
    };
    if let Err(error) = db.mark_running(run_id) {
        let message = format!("cannot mark run running: {error}");
        if let Err(failure) = db.finish(run_id, "failed", None, Some(&message)) {
            record_persistence_failure(
                &job.run_dir,
                &format!("{message}; cannot record the failed status: {failure}"),
            );
        }
        return;
    }
    let outcome = heron_exec::execute(RunRequest {
        manifest: job.manifest,
        config: RunConfig {
            schema_version: PROTOCOL_SCHEMA_VERSION.to_string(),
            parameters: job.parameters,
        },
        plugin_root: job.plugin_root,
        output_dir: job.run_dir.clone(),
        python: job.python,
        cancel: job.cancel,
        require_cleanup: true,
    });
    if let Err(error) = persist(db, &job.run_dir, run_id, job.checks, &outcome) {
        eprintln!("run {run_id}: {error}");
    }
}

pub fn resume_queued(state: &AppState) -> Result<(), String> {
    let report = discover(&state.plugins_root)?;
    let queued: Vec<RunView> = state
        .db
        .list_runs(None)?
        .into_iter()
        .filter(|run| run.status == "queued" && run.project_root.is_none())
        .map(view)
        .collect();
    for run in queued {
        let Some(plugin) = report
            .plugins
            .iter()
            .find(|plugin| plugin.manifest.id == run.plugin_id)
        else {
            let _ = state.db.finish(
                &run.id,
                "failed",
                None,
                Some("plugin is no longer registered"),
            );
            continue;
        };
        let run_dir = std::path::PathBuf::from(&run.run_dir);
        std::fs::create_dir_all(&run_dir).map_err(|error| error.to_string())?;
        spawn_worker(
            state,
            plugin.manifest.clone(),
            plugin.root.clone(),
            run.id,
            run_dir,
            &run.parameters,
        )?;
    }
    Ok(())
}

fn record_persistence_failure(run_dir: &std::path::Path, message: &str) {
    eprintln!("run persistence: {message}");
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or_default();
    let path = run_dir.join("persistence-error.log");
    let line = format!("{millis} {message}\n");
    let result = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .and_then(|mut file| file.write_all(line.as_bytes()));
    if let Err(error) = result {
        eprintln!("cannot write {}: {error}", path.display());
    }
}

pub(crate) fn persist(
    db: &impl RunPersistence,
    run_dir: &std::path::Path,
    run_id: &str,
    checks: &[heron_domain::manifest::CheckSpec],
    outcome: &RunOutcome,
) -> Result<(), String> {
    let (status, run_error) = match &outcome.status {
        RunStatus::Succeeded => ("succeeded", None),
        RunStatus::Failed(message) => ("failed", Some(message.clone())),
        RunStatus::Canceled => ("canceled", None),
        RunStatus::Queued => ("queued", None),
        RunStatus::Running => ("running", None),
        RunStatus::Interrupted => ("interrupted", None),
    };
    let validation = if outcome.status == RunStatus::Succeeded {
        if checks.iter().all(|check| check.evaluate(&outcome.metrics)) {
            "passed"
        } else {
            "failed"
        }
    } else {
        "not_run"
    };
    let mut failures = Vec::new();
    if outcome.status == RunStatus::Succeeded {
        for artifact in &outcome.artifacts {
            let result = db.add_artifact(&heron_store::ArtifactRecord {
                run_id: run_id.to_string(),
                name: artifact.name.clone(),
                path: artifact.path.clone(),
                size: artifact.size,
                sha256: artifact.sha256.clone(),
            });
            if let Err(error) = result {
                failures.push(format!("artifact `{}`: {error}", artifact.name));
            }
        }
    }
    if let Err(error) = db.set_validation(run_id, validation) {
        failures.push(format!("validation status: {error}"));
    }
    if let Err(error) = db.finish(run_id, status, outcome.exit_code, run_error.as_deref()) {
        failures.push(format!("run status: {error}"));
    }
    if failures.is_empty() {
        return Ok(());
    }
    let message = format!("cannot persist run record: {}", failures.join("; "));
    record_persistence_failure(run_dir, &message);
    Err(message)
}

fn plugin_run(state: &AppState, run_id: &str) -> Result<heron_store::RunRecord, String> {
    state
        .db
        .get_run(run_id)?
        .filter(|run| run.project_root.is_none())
        .ok_or_else(|| format!("run `{run_id}` not found"))
}

pub fn get(state: &AppState, run_id: &str) -> Result<RunView, String> {
    plugin_run(state, run_id).map(view)
}

pub fn list(state: &AppState, plugin_id: Option<&str>) -> Result<Vec<RunView>, String> {
    state
        .db
        .list_runs(plugin_id)
        .map(|runs| runs.into_iter().map(view).collect())
}

pub fn artifacts(state: &AppState, run_id: &str) -> Result<Vec<ArtifactView>, String> {
    plugin_run(state, run_id)?;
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

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, specta::Type)]
pub struct EventView {
    pub seq: u32,
    pub ts: f64,
    pub event_type: String,
    pub progress: Option<f64>,
    pub message: Option<String>,
}

pub fn events(state: &AppState, run_id: &str, after: u64) -> Result<Vec<EventView>, String> {
    let run = plugin_run(state, run_id)?;
    heron_exec::read_events(&std::path::PathBuf::from(run.run_dir), after)
        .map(|events| events.into_iter().map(event_view).collect())
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct MetricView {
    pub name: String,
    pub value: String,
}

pub fn metrics(state: &AppState, run_id: &str) -> Result<Vec<MetricView>, String> {
    let run = plugin_run(state, run_id)?;
    let path = std::path::Path::new(&run.run_dir).join("result.json");
    let Ok(text) = fs::read_to_string(path) else {
        return Ok(Vec::new());
    };
    let result: heron_domain::protocol::ResultManifest =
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

pub fn log(state: &AppState, run_id: &str, stream: &str) -> Result<String, String> {
    let run = plugin_run(state, run_id)?;
    let name = match stream {
        "stdout" => "stdout.log",
        "stderr" => "stderr.log",
        _ => return Err("stream must be stdout or stderr".to_string()),
    };
    let text = fs::read_to_string(std::path::Path::new(&run.run_dir).join(name))
        .map_err(|error| error.to_string())?;
    const LIMIT: usize = 64 * 1024;
    Ok(if text.len() > LIMIT {
        text[text.len() - LIMIT..].to_string()
    } else {
        text
    })
}

pub(crate) fn verified_artifact(
    state: &AppState,
    run_id: &str,
    name: &str,
) -> Result<(std::path::PathBuf, Vec<u8>), String> {
    let run = plugin_run(state, run_id)?;
    let artifact = state
        .db
        .artifacts(run_id)?
        .into_iter()
        .find(|artifact| artifact.name == name)
        .ok_or_else(|| format!("artifact `{name}` is not registered"))?;
    if !heron_domain::is_safe_relative(&artifact.path) {
        return Err("artifact path is not safe".to_string());
    }
    let path = std::path::Path::new(&run.run_dir).join(&artifact.path);
    let bytes = fs::read(&path).map_err(|_| format!("artifact `{name}` is missing"))?;
    if bytes.len() as u64 != artifact.size || heron_store::sha256_hex(&bytes) != artifact.sha256 {
        return Err(format!(
            "artifact `{name}` does not match the recorded hash"
        ));
    }
    Ok((path, bytes))
}

pub fn artifact(state: &AppState, run_id: &str, name: &str) -> Result<String, String> {
    use base64::Engine;
    let (path, bytes) = verified_artifact(state, run_id, name)?;
    if bytes.len() > 20 * 1024 * 1024 {
        return Err("artifact exceeds the 20 MiB inline limit".to_string());
    }
    let mime = match path.extension().and_then(|value| value.to_str()) {
        Some("png") => "image/png",
        Some("gif") => "image/gif",
        Some("json") => "application/json",
        _ => "application/octet-stream",
    };
    let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
    Ok(format!("data:{mime};base64,{encoded}"))
}

pub fn export_to(
    state: &AppState,
    run_id: &str,
    name: &str,
    destination: &std::path::Path,
) -> Result<(), String> {
    let (_, bytes) = verified_artifact(state, run_id, name)?;
    fs::write(destination, bytes).map_err(|error| error.to_string())
}

pub fn cancel(state: &AppState, run_id: &str) -> Result<(), String> {
    plugin_run(state, run_id)?;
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

pub(crate) fn view(run: heron_store::RunRecord) -> RunView {
    RunView {
        id: run.id,
        plugin_id: run.plugin_id,
        plugin_version: run.plugin_version,
        revision: run.revision,
        revision_kind: run.revision_kind,
        dirty: run.dirty,
        parameters: run.parameters,
        input_hash: run.input_hash,
        environment: run.environment,
        status: run.status,
        validation_status: run.validation_status,
        exit_code: run.exit_code,
        error: run.error,
        run_dir: run.run_dir,
        created_at: run.created_at as f64,
        started_at: run.started_at.map(|value| value as f64),
        finished_at: run.finished_at.map(|value| value as f64),
    }
}

pub(crate) fn stage_file_parameters(
    data_dir: &std::path::Path,
    run_dir: &std::path::Path,
    manifest: &heron_domain::manifest::PluginManifest,
    parameters: &mut serde_json::Map<String, serde_json::Value>,
) -> Result<Vec<serde_json::Value>, String> {
    use heron_domain::parameters::ParameterSpec;
    let store = data_dir.join("inputs");
    let mut files = Vec::new();
    for (name, spec) in &manifest.parameters {
        let ParameterSpec::File(file_spec) = spec else {
            continue;
        };
        let Some(serde_json::Value::String(value)) = parameters.get(name) else {
            continue;
        };
        let value = value.clone();
        let (sha, file_name) = value
            .split_once('/')
            .filter(|(sha, file_name)| {
                sha.len() == 64
                    && sha.chars().all(|c| c.is_ascii_hexdigit())
                    && !file_name.is_empty()
                    && std::path::Path::new(file_name).file_name()
                        == Some(std::ffi::OsStr::new(file_name))
            })
            .ok_or_else(|| format!("{name}: 文件参数必须是已选择的输入文件"))?;
        let expected = file_spec
            .format
            .trim()
            .trim_start_matches('.')
            .to_ascii_lowercase();
        if std::path::Path::new(file_name)
            .extension()
            .and_then(|value| value.to_str())
            .map(|value| value.to_ascii_lowercase())
            != Some(expected)
        {
            return Err(format!("{name}: 文件格式需要为 {}", file_spec.format));
        }
        let source = store.join(&value);
        let canonical = source
            .canonicalize()
            .map_err(|_| format!("{name}: 输入文件不存在或已被删除"))?;
        let root = store
            .canonicalize()
            .map_err(|_| "输入文件目录不可用".to_string())?;
        if !canonical.starts_with(&root) || !canonical.is_file() {
            return Err(format!("{name}: 输入文件越界"));
        }
        let bytes = fs::read(&canonical).map_err(|error| error.to_string())?;
        if heron_store::sha256_hex(&bytes) != sha {
            return Err(format!("{name}: 输入文件哈希不匹配"));
        }
        let staged_name = format!("{name}-{file_name}");
        let relative = format!("inputs/{staged_name}");
        let destination = run_dir.join("inputs").join(&staged_name);
        fs::create_dir_all(destination.parent().unwrap()).map_err(|error| error.to_string())?;
        fs::write(&destination, &bytes).map_err(|error| error.to_string())?;
        parameters.insert(name.clone(), serde_json::Value::String(relative.clone()));
        files.push(serde_json::json!({
            "parameter": name,
            "sha256": sha,
            "size": bytes.len() as u64,
            "path": relative,
        }));
    }
    Ok(files)
}

pub(crate) fn parameter_json(
    manifest: &heron_domain::manifest::PluginManifest,
    name: &str,
    value: ParamValue,
) -> serde_json::Value {
    use heron_domain::parameters::ParameterSpec;
    match value {
        ParamValue::Number(value) => match manifest.parameters.get(name) {
            Some(ParameterSpec::Integer(_)) if value.is_finite() && value.fract() == 0.0 => {
                (value as i64).into()
            }
            _ => serde_json::Number::from_f64(value)
                .map(serde_json::Value::Number)
                .unwrap_or(serde_json::Value::Null),
        },
        ParamValue::Boolean(value) => value.into(),
        ParamValue::Text(value) => value.into(),
    }
}

pub(crate) fn environment_summary(state: &AppState) -> String {
    serde_json::json!({
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "python": state.python_path().map(|path| path.display().to_string()),
    })
    .to_string()
}

pub(crate) fn next_run_id() -> String {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or_default();
    format!("{millis}-{:04}", std::process::id() % 10000)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::AppState;
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    const FAKE: &str = include_str!("../../../crates/heron-exec/tests/fixtures/fake_runner.py");

    const MANIFEST: &str = r#"
schema_version: "0.1"
id: test.exec
name: Exec Test
version: "0.0.1"
science:
  theory: theory.md
runner:
  kind: python
  entry: fake_runner.py
  timeout_seconds: 30
  dependencies: []
parameters:
  mode: { type: string, required: true }
outputs:
  - { name: preview, format: json }
validation:
  checks:
    - { metric: ok, op: eq, value: 1 }
"#;

    fn python() -> PathBuf {
        let output = std::process::Command::new("uv")
            .args(["python", "find"])
            .output()
            .expect("uv is required for run integration tests");
        assert!(output.status.success());
        PathBuf::from(String::from_utf8(output.stdout).unwrap().trim())
    }

    fn fixture() -> (tempfile::TempDir, tempfile::TempDir) {
        let plugins = tempfile::tempdir().unwrap();
        let plugin = plugins.path().join("test-exec");
        std::fs::create_dir_all(&plugin).unwrap();
        std::fs::write(plugin.join("plugin.yaml"), MANIFEST).unwrap();
        std::fs::write(plugin.join("theory.md"), "# Theory").unwrap();
        std::fs::write(plugin.join("fake_runner.py"), FAKE).unwrap();
        (plugins, tempfile::tempdir().unwrap())
    }

    fn wait_for(state: &AppState, run_id: &str) -> RunView {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        loop {
            let view = get(state, run_id).unwrap();
            if matches!(
                view.status.as_str(),
                "succeeded" | "failed" | "canceled" | "interrupted"
            ) {
                return view;
            }
            assert!(std::time::Instant::now() < deadline, "run did not finish");
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }

    #[test]
    fn runs_plugin_and_records_evidence() {
        let (plugins, data) = fixture();
        let state = AppState::new(
            data.path().to_path_buf(),
            plugins.path().to_path_buf(),
            Some(python()),
        )
        .unwrap();
        let captured = std::sync::Arc::new(std::sync::Mutex::new(Vec::<EventView>::new()));
        let sink = captured.clone();
        let channel = tauri::ipc::Channel::new(move |body| {
            if let tauri::ipc::InvokeResponseBody::Json(text) = body {
                if let Ok(event) = serde_json::from_str::<EventView>(&text) {
                    if let Ok(mut buffer) = sink.lock() {
                        buffer.push(event);
                    }
                }
            }
            Ok(())
        });
        let view = start(
            &state,
            "test.exec",
            BTreeMap::from([("mode".to_string(), ParamValue::Text("ok".to_string()))]),
            Some(channel),
        )
        .unwrap();
        assert_eq!(view.status, "queued");
        let finished = wait_for(&state, &view.id);
        assert_eq!(finished.status, "succeeded", "{:?}", finished.error);
        assert_eq!(finished.validation_status, "passed");
        assert_eq!(finished.exit_code, Some(0));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            assert!(
                std::time::Instant::now() < deadline,
                "channel did not receive progress events"
            );
            if captured
                .lock()
                .map(|buffer| !buffer.is_empty())
                .unwrap_or(false)
            {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let artifacts = artifacts(&state, &view.id).unwrap();
        assert_eq!(artifacts.len(), 1);
        assert_eq!(artifacts[0].sha256.len(), 64);
        assert_eq!(events(&state, &view.id, 0).unwrap().len(), 2);
        let runs = list(&state, Some("test.exec")).unwrap();
        assert_eq!(runs.len(), 1);
        let provenance = std::fs::read_to_string(
            std::path::PathBuf::from(&finished.run_dir).join("provenance.json"),
        )
        .unwrap();
        assert!(provenance.contains("input_hash"));
    }

    #[test]
    fn stages_selected_file_input_and_verifies_hash() {
        let (plugins, data) = fixture();
        let plugin = plugins.path().join("file-exec");
        std::fs::create_dir_all(&plugin).unwrap();
        std::fs::write(
            plugin.join("plugin.yaml"),
            MANIFEST.replace("id: test.exec", "id: test.file").replace(
                "mode: { type: string, required: true }",
                "dataset: { type: file, format: csv, required: true }",
            ),
        )
        .unwrap();
        std::fs::write(plugin.join("theory.md"), "# Theory").unwrap();
        std::fs::write(plugin.join("fake_runner.py"), FAKE).unwrap();
        let state = AppState::new(
            data.path().to_path_buf(),
            plugins.path().to_path_buf(),
            Some(python()),
        )
        .unwrap();
        let bytes = b"a,b\n1,2\n";
        let sha = heron_store::sha256_hex(bytes);
        let stored = data.path().join("inputs").join(&sha).join("sample.csv");
        std::fs::create_dir_all(stored.parent().unwrap()).unwrap();
        std::fs::write(&stored, bytes).unwrap();
        let value = format!("{sha}/sample.csv");
        let view = start(
            &state,
            "test.file",
            BTreeMap::from([("dataset".to_string(), ParamValue::Text(value))]),
            None,
        )
        .unwrap();
        let finished = wait_for(&state, &view.id);
        assert_eq!(finished.status, "succeeded", "{:?}", finished.error);
        let run_dir = std::path::PathBuf::from(&finished.run_dir);
        let config = std::fs::read_to_string(run_dir.join("run.json")).unwrap();
        assert!(config.contains("inputs/dataset-sample.csv"));
        assert_eq!(
            std::fs::read(run_dir.join("inputs/dataset-sample.csv")).unwrap(),
            bytes
        );
        let provenance = std::fs::read_to_string(run_dir.join("provenance.json")).unwrap();
        assert!(provenance.contains(&sha));
        std::fs::write(&stored, b"tampered").unwrap();
        let error = start(
            &state,
            "test.file",
            BTreeMap::from([(
                "dataset".to_string(),
                ParamValue::Text(format!("{sha}/sample.csv")),
            )]),
            None,
        )
        .unwrap_err();
        assert!(error.contains("哈希不匹配"), "{error}");
    }

    #[test]
    fn exports_verified_artifact() {
        let (plugins, data) = fixture();
        let state = AppState::new(
            data.path().to_path_buf(),
            plugins.path().to_path_buf(),
            Some(python()),
        )
        .unwrap();
        let view = start(
            &state,
            "test.exec",
            BTreeMap::from([("mode".to_string(), ParamValue::Text("ok".to_string()))]),
            None,
        )
        .unwrap();
        let finished = wait_for(&state, &view.id);
        assert_eq!(finished.status, "succeeded");
        let destination = data.path().join("export.json");
        export_to(&state, &view.id, "preview", &destination).unwrap();
        assert_eq!(std::fs::read_to_string(destination).unwrap(), "{}");
        let tampered = data.path().join("tampered.json");
        std::fs::write(&tampered, "x").unwrap();
        assert!(export_to(&state, &view.id, "preview", &tampered).is_ok());
        let artifact_path = std::path::Path::new(&finished.run_dir).join("artifacts/data.json");
        std::fs::write(artifact_path, "corrupted").unwrap();
        assert!(export_to(&state, &view.id, "preview", &data.path().join("bad.json")).is_err());
    }

    #[test]
    fn resumes_queued_runs_on_startup() {
        let (plugins, data) = fixture();
        let state = AppState::new(
            data.path().to_path_buf(),
            plugins.path().to_path_buf(),
            Some(python()),
        )
        .unwrap();
        let run_dir = data.path().join("runs/resume-1");
        std::fs::create_dir_all(&run_dir).unwrap();
        let parameters = serde_json::json!({"mode": "ok"}).to_string();
        state
            .db
            .insert_run(&heron_store::NewRun {
                id: "resume-1".to_string(),
                plugin_id: "test.exec".to_string(),
                plugin_version: "0.0.1".to_string(),
                revision: "test".to_string(),
                revision_kind: "content_hash".to_string(),
                dirty: false,
                parameters: parameters.clone(),
                input_hash: heron_store::sha256_hex(parameters.as_bytes()),
                environment: "{}".to_string(),
                run_dir: run_dir.display().to_string(),
                project_root: None,
                experiment_id: None,
            })
            .unwrap();
        resume_queued(&state).unwrap();
        let finished = wait_for(&state, "resume-1");
        assert_eq!(finished.status, "succeeded", "{:?}", finished.error);
        assert_eq!(finished.validation_status, "passed");
    }

    #[test]
    fn plugin_run_apis_do_not_expose_project_runs() {
        let (plugins, data) = fixture();
        let state = AppState::new(
            data.path().to_path_buf(),
            plugins.path().to_path_buf(),
            None,
        )
        .unwrap();
        state
            .db
            .insert_run(&heron_store::NewRun {
                id: "project-run".into(),
                plugin_id: "project-demo".into(),
                plugin_version: "0.1".into(),
                revision: "test".into(),
                revision_kind: "content_hash".into(),
                dirty: false,
                parameters: "{}".into(),
                input_hash: "hash".into(),
                environment: "{}".into(),
                run_dir: data.path().join("run").display().to_string(),
                project_root: Some("/private/project".into()),
                experiment_id: Some("demo".into()),
            })
            .unwrap();
        assert!(list(&state, None).unwrap().is_empty());
        assert!(get(&state, "project-run").is_err());
        assert!(events(&state, "project-run", 0).is_err());
        assert!(metrics(&state, "project-run").is_err());
        assert!(log(&state, "project-run", "stdout").is_err());
        assert!(artifacts(&state, "project-run").is_err());
        assert!(artifact(&state, "project-run", "x").is_err());
        assert!(export_to(&state, "project-run", "x", &data.path().join("out")).is_err());
        assert!(cancel(&state, "project-run").is_err());
    }

    #[test]
    fn rejects_unknown_parameters_before_starting() {
        let (plugins, data) = fixture();
        let state = AppState::new(
            data.path().to_path_buf(),
            plugins.path().to_path_buf(),
            Some(python()),
        )
        .unwrap();
        let error = start(
            &state,
            "test.exec",
            BTreeMap::from([
                ("mode".to_string(), ParamValue::Text("ok".to_string())),
                ("extra".to_string(), ParamValue::Number(1.0)),
            ]),
            None,
        )
        .unwrap_err();
        assert!(error.contains("extra"));
        assert!(list(&state, None).unwrap().is_empty());
    }

    type FinishedRun = (String, Option<i32>, Option<String>);

    #[derive(Default)]
    struct FakeStore {
        mark_running_error: Option<&'static str>,
        add_artifact_error: Option<&'static str>,
        set_validation_error: Option<&'static str>,
        finish_error: Option<&'static str>,
        finished: std::sync::Mutex<Vec<FinishedRun>>,
    }

    impl RunPersistence for FakeStore {
        fn mark_running(&self, _run_id: &str) -> Result<(), String> {
            self.mark_running_error
                .map_or(Ok(()), |error| Err(error.to_string()))
        }

        fn add_artifact(&self, _artifact: &heron_store::ArtifactRecord) -> Result<(), String> {
            self.add_artifact_error
                .map_or(Ok(()), |error| Err(error.to_string()))
        }

        fn set_validation(&self, _run_id: &str, _validation_status: &str) -> Result<(), String> {
            self.set_validation_error
                .map_or(Ok(()), |error| Err(error.to_string()))
        }

        fn finish(
            &self,
            _run_id: &str,
            status: &str,
            exit_code: Option<i32>,
            error: Option<&str>,
        ) -> Result<(), String> {
            self.finished.lock().unwrap().push((
                status.to_string(),
                exit_code,
                error.map(str::to_string),
            ));
            self.finish_error
                .map_or(Ok(()), |error| Err(error.to_string()))
        }
    }

    #[test]
    fn mark_running_failure_fails_the_run_without_starting_it() {
        let (plugins, data) = fixture();
        let report = discover(plugins.path()).unwrap();
        let plugin = report
            .plugins
            .iter()
            .find(|plugin| plugin.manifest.id == "test.exec")
            .unwrap();
        let run_dir = data.path().join("runs/mark-failed");
        std::fs::create_dir_all(&run_dir).unwrap();
        let registry = Arc::new(std::sync::Mutex::new(std::collections::HashMap::new()));
        let cancel = Arc::new(AtomicBool::new(false));
        registry
            .lock()
            .unwrap()
            .insert("mark-failed".to_string(), cancel.clone());
        let store = FakeStore {
            mark_running_error: Some("database is locked"),
            ..FakeStore::default()
        };
        run_worker(
            &store,
            registry.clone(),
            "mark-failed",
            WorkerJob {
                manifest: &plugin.manifest,
                plugin_root: plugin.root.clone(),
                run_dir: run_dir.clone(),
                parameters: serde_json::Map::new(),
                checks: &plugin.manifest.validation.checks,
                python: None,
                cancel,
            },
        );
        assert!(
            !run_dir.join("run.json").exists(),
            "the runner started after mark_running failed"
        );
        let finished = store.finished.lock().unwrap();
        assert_eq!(finished.len(), 1);
        assert_eq!(finished[0].0, "failed");
        assert_eq!(finished[0].1, None);
        let error = finished[0].2.as_deref().unwrap();
        assert!(error.contains("cannot mark run running"), "{error}");
        assert!(error.contains("database is locked"), "{error}");
        assert!(
            registry.lock().unwrap().is_empty(),
            "the failed run stayed in the cancellation registry"
        );
    }

    #[test]
    fn persistence_failures_are_reported_and_logged() {
        let run_dir = tempfile::tempdir().unwrap();
        let store = FakeStore {
            add_artifact_error: Some("artifact insert failed"),
            set_validation_error: Some("validation update failed"),
            finish_error: Some("status update failed"),
            ..FakeStore::default()
        };
        let outcome = RunOutcome {
            status: RunStatus::Succeeded,
            exit_code: Some(0),
            metrics: Default::default(),
            artifacts: vec![heron_exec::ArtifactInfo {
                name: "preview".to_string(),
                path: "artifacts/data.json".to_string(),
                size: 2,
                sha256: "digest".to_string(),
            }],
            cleanup_confirmed: true,
        };
        let error = persist(&store, run_dir.path(), "run-1", &[], &outcome).unwrap_err();
        for expected in [
            "artifact insert failed",
            "validation update failed",
            "status update failed",
        ] {
            assert!(error.contains(expected), "{error}");
        }
        let log = std::fs::read_to_string(run_dir.path().join("persistence-error.log")).unwrap();
        for expected in [
            "artifact insert failed",
            "validation update failed",
            "status update failed",
        ] {
            assert!(log.contains(expected), "{log}");
        }
    }

    #[cfg(any(target_os = "linux", windows))]
    #[test]
    fn canceling_plugin_run_stops_runner_and_descendant() {
        let (plugins, data) = fixture();
        let state = AppState::new(
            data.path().to_path_buf(),
            plugins.path().to_path_buf(),
            Some(python()),
        )
        .unwrap();
        let view = start(
            &state,
            "test.exec",
            BTreeMap::from([(
                "mode".to_string(),
                ParamValue::Text("tree-cancel".to_string()),
            )]),
            None,
        )
        .unwrap();
        let run_dir = PathBuf::from(&view.run_dir);
        let ready = run_dir.join("descendant-ready");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while !ready.exists() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(ready.exists(), "the descendant did not start");
        cancel(&state, &view.id).unwrap();
        let finished = wait_for(&state, &view.id);
        assert_eq!(finished.status, "canceled", "{:?}", finished.error);
        std::fs::write(run_dir.join("release-descendant"), "go").unwrap();
        let marker = run_dir.join("descendant-wrote");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while !marker.exists() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(
            !marker.exists(),
            "the descendant survived cancellation of its plugin run"
        );
    }
}
