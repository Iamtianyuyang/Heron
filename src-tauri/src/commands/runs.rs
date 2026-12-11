use std::fs;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use heron_domain::protocol::{RunConfig, PROTOCOL_SCHEMA_VERSION};
use heron_exec::{RunOutcome, RunRequest, RunStatus};
use heron_store::Database;

use crate::commands::plugins::discover;
use crate::state::AppState;

#[cfg(test)]
static LAST_SPAWN_PYTHON: std::sync::Mutex<
    Option<std::collections::HashMap<String, Option<PathBuf>>>,
> = std::sync::Mutex::new(None);

const LOG_TAIL_LIMIT: usize = 64 * 1024;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, specta::Type)]
pub struct RunFailureView {
    pub code: String,
    pub message: String,
    pub missing_dependencies: Vec<String>,
    pub artifact: Option<String>,
    pub exit_code: Option<i32>,
    pub hint: Option<String>,
}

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
    pub failure: Option<RunFailureView>,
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
    let _transition = state
        .project_transition
        .lock()
        .map_err(|_| "project transition lock poisoned".to_string())?;
    state.ensure_open_for_work()?;
    let run_id = next_run_id();
    let run_dir = state.data_dir.join("runs").join(&run_id);
    heron_exec::create_run_dir(&run_dir)?;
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
    let (python, python_source) = resolve_plugin_python(state, std::env::var_os("PATH").as_deref());
    let environment = environment_summary_resolved(None, python.as_deref(), python_source);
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
    // Reserve the row before provenance is written: a duplicate id must fail
    // here instead of overwriting another run's provenance file.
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
    // The row is reserved as `queued`, and startup recovery resumes every
    // queued plugin row. Every failure after this point must abandon the row
    // so a start the user saw fail cannot run at the next launch.
    let stored = match state.db.get_run(&run_id) {
        Ok(Some(stored)) => stored,
        Ok(None) => {
            return Err(abandon_started_run(state, &run_id, "run record missing"));
        }
        Err(error) => {
            return Err(abandon_started_run(state, &run_id, &error));
        }
    };
    let provenance_write = serde_json::to_vec_pretty(&provenance)
        .map_err(|error| error.to_string())
        .and_then(|bytes| {
            fs::write(run_dir.join("provenance.json"), bytes).map_err(|error| error.to_string())
        });
    if let Err(error) = provenance_write {
        return Err(abandon_started_run(state, &run_id, &error));
    }

    let relay_dir = run_dir.clone();
    let worker = match spawn_worker(
        state,
        plugin.manifest.clone(),
        plugin.root.clone(),
        run_id.clone(),
        run_dir,
        &new_run.parameters,
        python,
    ) {
        Ok(worker) => worker,
        Err(error) => return Err(abandon_started_run(state, &run_id, &error)),
    };
    spawn_event_relay(worker, relay_dir, events);

    Ok(view(stored))
}

pub(crate) fn spawn_event_relay(
    worker: Receiver<()>,
    run_dir: PathBuf,
    channel: Option<tauri::ipc::Channel<EventView>>,
) {
    let Some(channel) = channel else {
        return;
    };
    std::thread::spawn(move || {
        let mut tail = heron_exec::EventTail::new();
        let mut next_seq = 0;
        // A worker releases its sender even if process cleanup is unconfirmed.
        let mut finished = false;
        loop {
            let (error, more) = match tail.poll(&run_dir) {
                Ok(batch) => {
                    for event in batch.events {
                        let view = event_view(event);
                        next_seq = view.seq.saturating_add(1);
                        if channel.send(view).is_err() {
                            return;
                        }
                    }
                    (batch.error, batch.more)
                }
                Err(error) => (Some(error), false),
            };
            if let Some(error) = error {
                let _ = channel.send(tail_error_event(next_seq, error));
                break;
            }
            // A poll reads one bounded budget of appended bytes; keep polling
            // until the file is drained so a finished worker's remaining
            // events are delivered before the final partial line is parsed.
            if more {
                continue;
            }
            if finished {
                match tail.finish() {
                    Ok(Some(event)) => {
                        let _ = channel.send(event_view(event));
                    }
                    Ok(None) => {}
                    Err(error) => {
                        let _ = channel.send(tail_error_event(next_seq, error));
                    }
                }
                break;
            }
            finished = matches!(
                worker.recv_timeout(Duration::from_millis(200)),
                Err(RecvTimeoutError::Disconnected)
            );
        }
    });
}

fn tail_error_event(seq: u32, message: String) -> EventView {
    EventView {
        seq,
        ts: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|elapsed| elapsed.as_secs_f64())
            .unwrap_or(0.0),
        event_type: "error".to_string(),
        progress: None,
        message: Some(format!("读取运行事件失败：{message}")),
        synthetic: true,
    }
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
        synthetic: false,
    }
}

struct RunCleanup<'a> {
    registry: Arc<std::sync::Mutex<std::collections::HashMap<String, Arc<AtomicBool>>>>,
    run_id: &'a str,
    /// Keep the run registered when its process tree could not be confirmed
    /// gone, so window close still waits for it instead of treating the run
    /// as settled.
    confirmed: bool,
}

impl Drop for RunCleanup<'_> {
    fn drop(&mut self) {
        if self.confirmed {
            if let Ok(mut registry) = self.registry.lock() {
                registry.remove(self.run_id);
            }
            return;
        }
        eprintln!("run {}: 进程清理未确认，保持运行注册", self.run_id);
    }
}

fn launch_reservation_path(data_dir: &Path, run_id: &str) -> PathBuf {
    let key = heron_store::sha256_hex(run_id.as_bytes());
    data_dir.join("plugin-launch-reservations").join(key)
}

fn reserve_launch(data_dir: &Path, run_id: &str) -> Result<(), String> {
    let path = launch_reservation_path(data_dir, run_id);
    let directory = path.parent().expect("launch reservation directory");
    fs::create_dir_all(directory)
        .and_then(|_| fs::File::create_new(&path))
        .and_then(|file| file.sync_all())
        .map_err(|error| {
            format!(
                "cannot write launch reservation {}: {error}",
                path.display()
            )
        })?;
    crate::state::sync_directory(directory)?;
    crate::state::sync_directory(data_dir)
}

fn release_launch(data_dir: &Path, run_id: &str) {
    let path = launch_reservation_path(data_dir, run_id);
    match fs::remove_file(&path) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => eprintln!(
            "cannot remove plugin launch reservation {}: {error}",
            path.display()
        ),
    }
}

fn fail_unlaunched_run(db: &Database, data_dir: &Path, run_id: &str, message: &str) {
    if let Err(error) = db.finish(run_id, "failed", None, Some(message)) {
        record_persistence_failure(
            data_dir,
            run_id,
            &format!("{message}. Cannot record the failed status: {error}"),
        );
    }
}

/// Mark a run whose start failed after its row was reserved, and return the
/// original error to report to the user.
///
/// The store update only applies while the row is still `queued`, so it cannot
/// overwrite a status another path already recorded. The update is best
/// effort: a failure to record it is logged, never returned in place of the
/// start error that the user needs to see.
fn abandon_started_run(state: &AppState, run_id: &str, error: &str) -> String {
    if let Err(marking) = state.db.fail_queued_run(run_id, error) {
        record_persistence_failure(
            &state.data_dir,
            run_id,
            &format!("{error}. Cannot record the failed status: {marking}"),
        );
    }
    error.to_string()
}

pub(crate) fn spawn_worker(
    state: &AppState,
    manifest: heron_domain::manifest::PluginManifest,
    plugin_root: std::path::PathBuf,
    run_id: String,
    run_dir: std::path::PathBuf,
    parameters_json: &str,
    python: Option<PathBuf>,
) -> Result<Receiver<()>, String> {
    #[cfg(test)]
    {
        LAST_SPAWN_PYTHON
            .lock()
            .unwrap()
            .get_or_insert_with(Default::default)
            .insert(run_id.clone(), python.clone());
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
    let data_dir = state.data_dir.clone();
    let parameters: serde_json::Map<String, serde_json::Value> =
        serde_json::from_str(parameters_json).unwrap_or_default();
    std::thread::spawn(move || {
        let _relay_lifetime = relay_lifetime;
        let mut cleanup = RunCleanup {
            registry,
            run_id: &run_id,
            confirmed: false,
        };
        let (_guard, poisoned) = crate::state::lock_run_gate(&gate);
        if poisoned {
            // A previous worker panicked while holding the gate. Its process
            // tree may still be alive, so this run must not launch on top of
            // it; record the failure and release this run's registration.
            fail_unlaunched_run(
                &db,
                &data_dir,
                &run_id,
                "cannot start run: the run gate is poisoned by a previous run, restart the application",
            );
            cleanup.confirmed = true;
            return;
        }
        if let Err(error) = reserve_launch(&data_dir, &run_id) {
            fail_unlaunched_run(&db, &data_dir, &run_id, &error);
            cleanup.confirmed = true;
            return;
        }
        if let Err(error) = db.mark_running(&run_id) {
            let error = format!("cannot mark run running: {error}");
            fail_unlaunched_run(&db, &data_dir, &run_id, &error);
            cleanup.confirmed = true;
            return;
        }
        release_launch(&data_dir, &run_id);
        let outcome = heron_exec::execute(RunRequest {
            run_id: run_id.clone(),
            manifest: &manifest,
            config: RunConfig {
                schema_version: PROTOCOL_SCHEMA_VERSION.to_string(),
                parameters,
            },
            plugin_root,
            output_dir: run_dir,
            python,
            cancel,
        });
        cleanup.confirmed = outcome.cleanup_confirmed;
        if let Err(error) = persist(&db, &run_id, &manifest.validation.checks, &outcome, None) {
            record_persistence_failure(&data_dir, &run_id, &error);
        }
    });
    Ok(worker)
}

pub fn resume_queued(state: &AppState) -> Result<(), String> {
    let report = discover(&state.plugins_root)?;
    let queued: Vec<RunView> = state
        .db
        .queued_plugin_runs()?
        .into_iter()
        .map(view)
        .collect();
    for run in queued {
        let reservation = launch_reservation_path(&state.data_dir, &run.id);
        let failure = match fs::symlink_metadata(&reservation) {
            Ok(_) => Some("previous launch reservation did not reach running".to_string()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => Some(format!(
                "cannot verify previous launch reservation: {error}"
            )),
        };
        if let Some(message) = failure {
            fail_unlaunched_run(&state.db, &state.data_dir, &run.id, &message);
            continue;
        }
        let Some(plugin) = report
            .plugins
            .iter()
            .find(|plugin| plugin.manifest.id == run.plugin_id)
        else {
            fail_unlaunched_run(
                &state.db,
                &state.data_dir,
                &run.id,
                "plugin is no longer registered",
            );
            continue;
        };
        let run_dir = std::path::PathBuf::from(&run.run_dir);
        heron_exec::create_run_dir(&run_dir)?;
        let (python, _) = resolve_plugin_python(state, std::env::var_os("PATH").as_deref());
        spawn_worker(
            state,
            plugin.manifest.clone(),
            plugin.root.clone(),
            run.id,
            run_dir,
            &run.parameters,
            python,
        )?;
    }
    Ok(())
}

pub(crate) fn record_persistence_failure(data_dir: &Path, run_id: &str, message: &str) {
    let path = data_dir.join("persistence-error.log");
    let millis = heron_store::db::now_ms();
    let line = format!("{millis} run {run_id}: {message}\n");
    let result = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .and_then(|mut file| {
            file.write_all(line.as_bytes())?;
            file.sync_all()
        })
        .map_err(|error| error.to_string())
        .and_then(|()| crate::state::sync_directory(data_dir));
    match result {
        Ok(()) => eprintln!("run {run_id}: {message}"),
        Err(error) => eprintln!(
            "run {run_id}: {message}. Cannot write {}: {error}",
            path.display()
        ),
    }
}

pub(crate) fn persist(
    db: &Database,
    run_id: &str,
    checks: &[heron_domain::manifest::CheckSpec],
    outcome: &RunOutcome,
    declared_dependencies: Option<&[String]>,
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
    let failure_view = outcome
        .failure
        .as_ref()
        .map(|failure| RunFailureView {
            code: failure.code.clone(),
            message: failure.message.clone(),
            missing_dependencies: failure.missing_dependencies.clone(),
            artifact: failure.artifact.clone(),
            exit_code: outcome.exit_code,
            hint: if failure.code == "dependency_missing"
                && failure.missing_dependencies.iter().any(|name| {
                    !declared_dependencies.is_some_and(|declared| declared.contains(name))
                }) {
                Some("undeclared_dependency".to_string())
            } else {
                None
            },
        })
        .or_else(|| {
            (outcome.status == RunStatus::Succeeded && validation == "failed").then(|| {
                RunFailureView {
                    code: "validation_failed".into(),
                    message: "指标校验未通过。".into(),
                    missing_dependencies: Vec::new(),
                    artifact: None,
                    exit_code: outcome.exit_code,
                    hint: None,
                }
            })
        });
    let failure_json = declared_dependencies
        .and_then(|_| failure_view.and_then(|failure| serde_json::to_string(&failure).ok()));
    if let Err(error) = db.finish_with_failure(
        run_id,
        status,
        outcome.exit_code,
        run_error.as_deref(),
        failure_json.as_deref(),
    ) {
        failures.push(format!("run status: {error}"));
    }
    if failures.is_empty() {
        return Ok(());
    }
    Err(format!(
        "cannot persist run record: {}",
        failures.join("; ")
    ))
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
    pub synthetic: bool,
}

pub fn events(state: &AppState, run_id: &str, from: u64) -> Result<Vec<EventView>, String> {
    let run = plugin_run(state, run_id)?;
    heron_exec::read_events(&std::path::PathBuf::from(run.run_dir), from)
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
    log_tail(&std::path::Path::new(&run.run_dir).join(name))
}

fn log_tail(path: &std::path::Path) -> Result<String, String> {
    let mut file = fs::File::open(path).map_err(|error| error.to_string())?;
    let length = file.metadata().map_err(|error| error.to_string())?.len();
    read_tail(&mut file, length, LOG_TAIL_LIMIT)
}

fn read_tail<R: Read + Seek>(reader: &mut R, length: u64, limit: usize) -> Result<String, String> {
    let start = length.saturating_sub(limit as u64);
    reader
        .seek(SeekFrom::Start(start))
        .map_err(|error| error.to_string())?;
    let mut bytes = Vec::with_capacity((length - start) as usize);
    reader
        .take(limit as u64)
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    let first = bytes
        .iter()
        .position(|byte| (byte & 0xc0) != 0x80)
        .unwrap_or(bytes.len());
    let text = String::from_utf8_lossy(&bytes[first..]);
    if text.len() <= limit {
        return Ok(text.into_owned());
    }
    // Invalid bytes expand to U+FFFD; keep the IPC payload within the same
    // byte budget while preserving the end of the stream.
    let mut start = text.len() - limit;
    while !text.is_char_boundary(start) {
        start += 1;
    }
    Ok(text[start..].to_string())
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
    let run_root = std::path::Path::new(&run.run_dir)
        .canonicalize()
        .map_err(|error| error.to_string())?;
    let path = std::path::Path::new(&run.run_dir)
        .join(&artifact.path)
        .canonicalize()
        .map_err(|_| format!("artifact `{name}` is missing"))?;
    if !path.starts_with(&run_root) || !path.is_file() {
        return Err("artifact path escapes the run directory".to_string());
    }
    let file = fs::File::open(&path).map_err(|_| format!("artifact `{name}` is missing"))?;
    let bytes = read_artifact_bytes(file, artifact.size)
        .map_err(|error| format!("artifact `{name}` cannot be read: {error}"))?;
    if bytes.len() as u64 != artifact.size || heron_store::sha256_hex(&bytes) != artifact.sha256 {
        return Err(format!(
            "artifact `{name}` does not match the recorded hash"
        ));
    }
    Ok((path, bytes))
}

/// Read an artifact without trusting its recorded size as a fact.
///
/// The read stops one byte past the recorded size, so a file that grew after
/// it was registered, or a link to an endless source, cannot be read whole.
fn read_artifact_bytes(reader: impl Read, size: u64) -> Result<Vec<u8>, String> {
    let limit = usize::try_from(size).map_err(|_| "recorded size is out of range".to_string())?;
    heron_exec::read_at_most(reader, limit).map_err(|error| error.to_string())
}

/// Inline media type for an artifact, matched without case sensitivity.
pub(crate) fn artifact_mime(path: &std::path::Path) -> &'static str {
    match path
        .extension()
        .and_then(|value| value.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("png") => "image/png",
        Some("gif") => "image/gif",
        Some("json") => "application/json",
        _ => "application/octet-stream",
    }
}

pub fn artifact(state: &AppState, run_id: &str, name: &str) -> Result<String, String> {
    use base64::Engine;
    let (path, bytes) = verified_artifact(state, run_id, name)?;
    if bytes.len() > 20 * 1024 * 1024 {
        return Err("artifact exceeds the 20 MiB inline limit".to_string());
    }
    let mime = artifact_mime(&path);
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
        failure: run
            .failure_json
            .as_deref()
            .and_then(|text| serde_json::from_str(text).ok()),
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

pub(crate) fn environment_summary(
    state: &AppState,
    interpreter: Option<&crate::commands::experiment_env::InterpreterView>,
) -> String {
    let setting = state.python_setting();
    let resolved = interpreter
        .map(|view| view.path.clone())
        .or_else(|| setting.path.as_ref().map(|path| path.display().to_string()));
    let source = interpreter
        .map(|view| match view.source {
            crate::commands::experiment_env::InterpreterSource::Stored => "stored",
            crate::commands::experiment_env::InterpreterSource::Environment => "environment",
            crate::commands::experiment_env::InterpreterSource::Candidate => "candidate",
        })
        .or_else(|| {
            setting.source.map(|source| match source {
                crate::state::PythonSource::Stored => "stored",
                crate::state::PythonSource::Environment => "environment",
            })
        });
    environment_summary_resolved(interpreter, resolved.as_deref().map(Path::new), source)
}

pub(crate) fn resolve_plugin_python(
    state: &AppState,
    path_env: Option<&std::ffi::OsStr>,
) -> (Option<PathBuf>, Option<&'static str>) {
    if let Some(path) = state.python_path() {
        let source = match state.python_setting().source {
            Some(crate::state::PythonSource::Environment) => "environment",
            _ => "stored",
        };
        return (Some(path), Some(source));
    }
    let path = path_env.and_then(find_program_on_path);
    (path, Some("path"))
}

fn find_program_on_path(path_env: &std::ffi::OsStr) -> Option<PathBuf> {
    let name = if cfg!(windows) {
        "python.exe"
    } else {
        "python"
    };
    std::env::split_paths(path_env)
        .map(|entry| entry.join(name))
        .find(|candidate| candidate.is_file())
}

pub(crate) fn environment_summary_resolved(
    interpreter: Option<&crate::commands::experiment_env::InterpreterView>,
    resolved: Option<&Path>,
    resolved_source: Option<&str>,
) -> String {
    let path = resolved.map(|path| path.display().to_string());
    let source = resolved_source;
    serde_json::json!({
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "python": path,
        "python_source": source,
        "python_version": interpreter.and_then(|view| view.version.clone()),
    })
    .to_string()
}

/// Process-wide sequence that keeps run ids unique within one millisecond.
///
/// The timestamp alone repeats when two starts land in the same millisecond,
/// so the second run would reuse the first run's directory and provenance.
static RUN_SEQUENCE: AtomicU64 = AtomicU64::new(0);

fn run_id_at(millis: u128, pid: u32, seq: u64) -> String {
    format!("{millis}-{:04}-{seq}", pid % 10000)
}

pub(crate) fn next_run_id() -> String {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or_default();
    run_id_at(
        millis,
        std::process::id(),
        RUN_SEQUENCE.fetch_add(1, Ordering::Relaxed),
    )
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

    fn insert_plugin_run(state: &AppState, id: &str, run_dir: &Path) {
        state
            .db
            .insert_run(&heron_store::NewRun {
                id: id.to_string(),
                plugin_id: "test.exec".to_string(),
                plugin_version: "0.0.1".to_string(),
                revision: "test".to_string(),
                revision_kind: "content_hash".to_string(),
                dirty: false,
                parameters: "{}".to_string(),
                input_hash: "hash".to_string(),
                environment: "{}".to_string(),
                run_dir: run_dir.display().to_string(),
                project_root: None,
                experiment_id: None,
            })
            .unwrap();
    }

    /// Link `run_dir` to something outside it and return the relative artifact
    /// path plus the link kind that ran. Windows falls back to a directory
    /// junction because a file symlink needs SeCreateSymbolicLinkPrivilege.
    fn link_outside(
        run_dir: &Path,
        outside: &Path,
        target_file: &Path,
    ) -> Result<(String, &'static str), String> {
        #[cfg(unix)]
        {
            // The Unix variant links the file directly; only the Windows
            // junction fallback needs the containing directory.
            let _ = outside;
            std::os::unix::fs::symlink(target_file, run_dir.join("preview.json"))
                .map(|()| ("preview.json".to_string(), "symlink"))
                .map_err(|error| format!("symlink: {error}"))
        }
        #[cfg(windows)]
        {
            let symlink_error =
                match std::os::windows::fs::symlink_file(target_file, run_dir.join("preview.json"))
                {
                    Ok(()) => return Ok(("preview.json".to_string(), "symlink")),
                    Err(error) => error.to_string(),
                };
            let junction = run_dir.join("escape");
            let output = std::process::Command::new("cmd")
                .arg("/C")
                .arg("mklink")
                .arg("/J")
                .arg(&junction)
                .arg(outside)
                .output()
                .map_err(|error| format!("symlink: {symlink_error}; mklink spawn: {error}"))?;
            if output.status.success() {
                Ok(("escape/secret.json".to_string(), "junction"))
            } else {
                Err(format!(
                    "symlink: {symlink_error}; mklink /J {} {} -> {}: {}{}",
                    junction.display(),
                    outside.display(),
                    output.status,
                    String::from_utf8_lossy(&output.stdout).trim(),
                    String::from_utf8_lossy(&output.stderr).trim()
                ))
            }
        }
        #[cfg(not(any(unix, windows)))]
        {
            let _ = (run_dir, outside, target_file);
            Err("no link primitive on this platform".to_string())
        }
    }

    #[test]
    fn run_ids_are_unique_within_one_millisecond() {
        let mut seen = std::collections::HashMap::new();
        for iteration in 0..10_000 {
            let id = next_run_id();
            if let Some(first) = seen.insert(id.clone(), iteration) {
                panic!("duplicate run id {id} at iterations {first} and {iteration}");
            }
        }
    }

    #[test]
    fn run_id_at_keeps_two_starts_in_one_millisecond_distinct() {
        assert_ne!(run_id_at(1234, 7, 0), run_id_at(1234, 7, 1));
        assert_eq!(run_id_at(1234, 7, 0), "1234-0007-0");
    }

    #[test]
    fn duplicate_run_id_is_rejected_before_provenance_is_replaced() {
        let (plugins, data) = fixture();
        let state = AppState::new(
            data.path().to_path_buf(),
            plugins.path().to_path_buf(),
            None,
        )
        .unwrap();
        let run_id = "duplicate-run";
        let run_dir = data.path().join("runs").join(run_id);
        heron_exec::create_run_dir(&run_dir).unwrap();
        let original = heron_store::NewRun {
            id: run_id.into(),
            plugin_id: "test.exec".into(),
            plugin_version: "0.0.1".into(),
            revision: "test".into(),
            revision_kind: "content_hash".into(),
            dirty: false,
            parameters: r#"{"mode":"ok"}"#.into(),
            input_hash: "hash-before".into(),
            environment: "{}".into(),
            run_dir: run_dir.display().to_string(),
            project_root: None,
            experiment_id: None,
        };
        state.db.insert_run(&original).unwrap();
        let provenance = br#"{"run_id":"duplicate-run","marker":"first-run"}"#;
        fs::write(run_dir.join("provenance.json"), provenance).unwrap();
        let stored_before = state.db.get_run(run_id).unwrap().unwrap();

        let duplicate = heron_store::NewRun {
            plugin_version: "9.9.9".into(),
            input_hash: "hash-after".into(),
            ..original.clone()
        };
        let error = state.db.insert_run(&duplicate).unwrap_err();
        assert!(
            error.contains("UNIQUE constraint failed: runs.id"),
            "unexpected insert error: {error}"
        );

        assert_eq!(state.db.get_run(run_id).unwrap().unwrap(), stored_before);
        assert_eq!(
            &fs::read(run_dir.join("provenance.json")).unwrap()[..],
            &provenance[..]
        );
    }

    #[test]
    fn artifact_mime_matches_extensions_without_case() {
        use std::path::Path;
        assert_eq!(artifact_mime(Path::new("Figure.PNG")), "image/png");
        assert_eq!(artifact_mime(Path::new("loop.Gif")), "image/gif");
        assert_eq!(artifact_mime(Path::new("DATA.JSON")), "application/json");
        assert_eq!(
            artifact_mime(Path::new("notes.txt")),
            "application/octet-stream"
        );
        assert_eq!(
            artifact_mime(Path::new("no-extension")),
            "application/octet-stream"
        );
    }

    #[test]
    fn keeps_a_run_registered_when_cleanup_is_unconfirmed() {
        let registry = Arc::new(std::sync::Mutex::new(std::collections::HashMap::new()));
        registry
            .lock()
            .unwrap()
            .insert("run-1".to_string(), Arc::new(AtomicBool::new(false)));
        let run_dir = tempfile::tempdir().unwrap();
        let (relay_lifetime, worker) = mpsc::channel();
        let (channel_lifetime, stopped) = mpsc::channel::<()>();
        let channel = tauri::ipc::Channel::new(move |_| {
            let _ = &channel_lifetime;
            Ok(())
        });
        spawn_event_relay(worker, run_dir.path().to_path_buf(), Some(channel));
        drop(RunCleanup {
            registry: registry.clone(),
            run_id: "run-1",
            confirmed: false,
        });
        drop(relay_lifetime);
        assert_eq!(
            stopped.recv_timeout(Duration::from_secs(5)),
            Err(RecvTimeoutError::Disconnected),
            "the event relay must stop when the worker exits"
        );
        assert!(
            registry.lock().unwrap().contains_key("run-1"),
            "unconfirmed cleanup must keep the run visible to close"
        );
        drop(RunCleanup {
            registry: registry.clone(),
            run_id: "run-1",
            confirmed: true,
        });
        assert!(
            !registry.lock().unwrap().contains_key("run-1"),
            "confirmed cleanup must release the run registration"
        );
    }

    #[test]
    fn event_relay_drains_a_burst_larger_than_one_poll_before_finishing() {
        let run_dir = tempfile::tempdir().unwrap();
        let mut text = String::new();
        for seq in 0..20_000u64 {
            text.push_str(&format!(
                "{{\"seq\":{seq},\"ts\":1.0,\"type\":\"message\",\"message\":\"event {seq}\"}}\n"
            ));
        }
        assert!(text.len() > 4 * heron_exec::EVENT_POLL_BYTES);
        // A final complete line without a trailing newline is delivered by
        // `finish` only after the whole burst has been polled.
        text.push_str("{\"seq\":20000,\"ts\":1.0,\"type\":\"message\",\"message\":\"final\"}");
        std::fs::write(run_dir.path().join("events.jsonl"), text).unwrap();

        let (relay_lifetime, worker) = mpsc::channel();
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let collected = seen.clone();
        let (channel_lifetime, stopped) = mpsc::channel::<()>();
        let channel = tauri::ipc::Channel::new(move |body| {
            let _ = &channel_lifetime;
            if let tauri::ipc::InvokeResponseBody::Json(text) = body {
                if let Ok(event) = serde_json::from_str::<EventView>(&text) {
                    collected.lock().unwrap().push(event.seq);
                }
            }
            Ok(())
        });
        spawn_event_relay(worker, run_dir.path().to_path_buf(), Some(channel));
        drop(relay_lifetime);
        assert_eq!(
            stopped.recv_timeout(Duration::from_secs(10)),
            Err(RecvTimeoutError::Disconnected),
            "the event relay must stop when the worker exits"
        );
        let seqs = seen.lock().unwrap().clone();
        assert_eq!(seqs, (0..=20_000u32).collect::<Vec<_>>());
    }

    #[test]
    fn a_poisoned_gate_fails_the_run_instead_of_panicking() {
        let (plugins, data) = fixture();
        let state = AppState::new(
            data.path().to_path_buf(),
            plugins.path().to_path_buf(),
            Some(python()),
        )
        .unwrap();
        let poisoned = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = state.gate.lock().unwrap();
            panic!("poison the run gate");
        }));
        assert!(poisoned.is_err());

        let view = start(
            &state,
            "test.exec",
            BTreeMap::from([("mode".to_string(), ParamValue::Text("ok".to_string()))]),
            None,
        )
        .unwrap();
        let finished = wait_for(&state, &view.id);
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
            !state.cancel.lock().unwrap().contains_key(&view.id),
            "a run rejected by the poisoned gate must be unregistered"
        );
        assert!(
            !launch_reservation_path(data.path(), &view.id).exists(),
            "a run rejected by the poisoned gate must not reserve a launch"
        );
        assert!(
            !std::path::PathBuf::from(&finished.run_dir)
                .join("run.json")
                .exists(),
            "a run rejected by the poisoned gate must not write run.json"
        );
    }

    #[test]
    fn cleanup_failure_is_persisted_as_a_failed_run() {
        let (plugins, data) = fixture();
        let state = AppState::new(
            data.path().to_path_buf(),
            plugins.path().to_path_buf(),
            None,
        )
        .unwrap();
        let run_id = "cleanup-failed";
        state
            .db
            .insert_run(&heron_store::NewRun {
                id: run_id.into(),
                plugin_id: "test.exec".into(),
                plugin_version: "0.0.1".into(),
                revision: "test".into(),
                revision_kind: "content_hash".into(),
                dirty: false,
                parameters: "{}".into(),
                input_hash: "hash".into(),
                environment: "{}".into(),
                run_dir: data
                    .path()
                    .join("runs/cleanup-failed")
                    .display()
                    .to_string(),
                project_root: None,
                experiment_id: None,
            })
            .unwrap();
        let outcome = RunOutcome {
            failure: None,
            status: RunStatus::Failed("job cleanup unconfirmed: access denied".into()),
            exit_code: None,
            metrics: Default::default(),
            artifacts: Vec::new(),
            cleanup_confirmed: false,
        };
        persist(&state.db, run_id, &[], &outcome, None).unwrap();
        let stored = get(&state, run_id).unwrap();
        assert_eq!(stored.status, "failed");
        assert!(stored
            .error
            .is_some_and(|error| error.contains("cleanup unconfirmed")));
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

    fn execute_sql(state: &AppState, sql: &str) {
        let output = std::process::Command::new(state.python_path().unwrap())
            .args([
                "-c",
                "import sqlite3, sys; sqlite3.connect(sys.argv[1]).executescript(sys.argv[2])",
            ])
            .arg(state.data_dir.join("heron.db"))
            .arg(sql)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    fn wait_for_worker(state: &AppState) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while state.runs_unsettled() {
            assert!(std::time::Instant::now() < deadline, "worker did not exit");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    fn wait_for_file(path: &Path) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !path.exists() {
            assert!(
                std::time::Instant::now() < deadline,
                "missing {}",
                path.display()
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    fn wait_for_heartbeat_change(
        path: &Path,
        previous: &str,
        timeout: std::time::Duration,
    ) -> String {
        let deadline = std::time::Instant::now() + timeout;
        let mut last = previous.to_string();
        while std::time::Instant::now() < deadline {
            last = fs::read_to_string(path).unwrap();
            if last != previous && !last.is_empty() {
                return last;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        panic!(
            "heartbeat {} did not change within {timeout:?}; last={last:?}",
            path.display()
        );
    }

    fn assert_heartbeat_stable(path: &Path, expected: &str, window: std::time::Duration) {
        let deadline = std::time::Instant::now() + window;
        while std::time::Instant::now() < deadline {
            assert_eq!(
                fs::read_to_string(path).unwrap(),
                expected,
                "heartbeat {} advanced after cleanup",
                path.display()
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    fn read_pid(path: &Path) -> u32 {
        fs::read_to_string(path).unwrap().trim().parse().unwrap()
    }

    #[cfg(windows)]
    fn pid_alive(pid: u32) -> bool {
        let output = std::process::Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/NH"])
            .output()
            .unwrap();
        String::from_utf8_lossy(&output.stdout).contains(&pid.to_string())
    }

    #[cfg(target_os = "linux")]
    fn pid_alive(pid: u32) -> bool {
        Path::new("/proc").join(pid.to_string()).exists()
    }

    #[test]
    fn failed_launch_reservation_is_not_retried_on_startup() {
        let (plugins, data) = fixture();
        let open_state = || {
            AppState::new(
                data.path().to_path_buf(),
                plugins.path().to_path_buf(),
                Some(python()),
            )
            .unwrap()
        };
        let state = open_state();
        execute_sql(
            &state,
            "CREATE TRIGGER reject_running BEFORE UPDATE OF status ON runs
             WHEN NEW.status = 'running'
             BEGIN SELECT RAISE(ABORT, 'running write failed'); END;
             CREATE TRIGGER reject_finish BEFORE UPDATE OF status ON runs
             WHEN NEW.status = 'failed'
             BEGIN SELECT RAISE(ABORT, 'finish write failed'); END;",
        );
        let run = start(
            &state,
            "test.exec",
            BTreeMap::from([("mode".into(), ParamValue::Text("ok".into()))]),
            None,
        )
        .unwrap();
        let run_dir = PathBuf::from(&run.run_dir);
        wait_for_worker(&state);
        assert_eq!(get(&state, &run.id).unwrap().status, "queued");
        assert!(
            launch_reservation_path(data.path(), &run.id).exists(),
            "the failed launch reservation was removed"
        );
        assert!(!run_dir.join("run.json").exists());
        let log = fs::read_to_string(data.path().join("persistence-error.log")).unwrap();
        assert!(log.contains("running write failed"), "{log}");
        assert!(log.contains("finish write failed"), "{log}");
        drop(state);

        let restarted = open_state();
        execute_sql(&restarted, "DROP TRIGGER reject_running;");
        resume_queued(&restarted).unwrap();
        wait_for_worker(&restarted);
        assert!(
            !run_dir.join("run.json").exists(),
            "startup launched a run after both reservation writes failed"
        );
        assert_eq!(get(&restarted, &run.id).unwrap().status, "queued");

        execute_sql(&restarted, "DROP TRIGGER reject_finish;");
        resume_queued(&restarted).unwrap();
        wait_for_worker(&restarted);
        let recovered = get(&restarted, &run.id).unwrap();
        assert_eq!(recovered.status, "failed");
        assert!(recovered.error.unwrap().contains("launch reservation"));
        assert!(!run_dir.join("run.json").exists());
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
        assert!(
            !launch_reservation_path(data.path(), &view.id).exists(),
            "the successful run left a launch reservation behind"
        );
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
        assert_eq!(events(&state, &view.id, 0).unwrap().len(), 3);
        let runs = list(&state, Some("test.exec")).unwrap();
        assert_eq!(runs.len(), 1);
        let provenance = std::fs::read_to_string(
            std::path::PathBuf::from(&finished.run_dir).join("provenance.json"),
        )
        .unwrap();
        let value: serde_json::Value = serde_json::from_str(&provenance).unwrap();
        let environment = value["environment"]
            .as_str()
            .map(|text| serde_json::from_str::<serde_json::Value>(text).unwrap())
            .unwrap_or_else(|| value["environment"].clone());
        let recorded = environment["python"].as_str().map(PathBuf::from);
        let spawned = LAST_SPAWN_PYTHON
            .lock()
            .unwrap()
            .as_ref()
            .and_then(|map| map.get(&finished.id).cloned().flatten());
        assert_eq!(
            recorded, spawned,
            "recorded {:?} spawned {:?}",
            recorded, spawned
        );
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
    fn plugin_artifact_through_a_link_outside_the_run_directory_is_rejected() {
        let (plugins, data) = fixture();
        let state = AppState::new(
            data.path().to_path_buf(),
            plugins.path().to_path_buf(),
            None,
        )
        .unwrap();
        let run_dir = data.path().join("runs").join("linked");
        fs::create_dir_all(&run_dir).unwrap();
        insert_plugin_run(&state, "linked", &run_dir);
        let outside = tempfile::tempdir().unwrap();
        let secret = outside.path().join("secret.json");
        fs::write(&secret, "{}").unwrap();
        let (relative, variant) =
            link_outside(&run_dir, outside.path(), &secret).unwrap_or_else(|error| {
                panic!("cannot create a link outside the run directory: {error}")
            });
        let bytes = fs::read(&secret).unwrap();
        state
            .db
            .add_artifact(&heron_store::ArtifactRecord {
                run_id: "linked".to_string(),
                name: "preview".to_string(),
                path: relative,
                size: bytes.len() as u64,
                sha256: heron_store::sha256_hex(&bytes),
            })
            .unwrap();
        assert_eq!(
            artifact(&state, "linked", "preview").unwrap_err(),
            "artifact path escapes the run directory"
        );
        assert_eq!(
            export_to(
                &state,
                "linked",
                "preview",
                &data.path().join("export.json")
            )
            .unwrap_err(),
            "artifact path escapes the run directory"
        );
        println!("PLUGIN_ARTIFACT_LINK_VARIANT={variant}");
    }

    #[cfg(unix)]
    #[test]
    fn plugin_artifact_symlink_to_an_endless_source_is_rejected_before_reading() {
        let (plugins, data) = fixture();
        let state = AppState::new(
            data.path().to_path_buf(),
            plugins.path().to_path_buf(),
            None,
        )
        .unwrap();
        let run_dir = data.path().join("runs").join("endless");
        fs::create_dir_all(&run_dir).unwrap();
        insert_plugin_run(&state, "endless", &run_dir);
        std::os::unix::fs::symlink("/dev/zero", run_dir.join("preview.json")).unwrap();
        state
            .db
            .add_artifact(&heron_store::ArtifactRecord {
                run_id: "endless".to_string(),
                name: "preview".to_string(),
                path: "preview.json".to_string(),
                size: 0,
                sha256: heron_store::sha256_hex(b""),
            })
            .unwrap();
        assert_eq!(
            artifact(&state, "endless", "preview").unwrap_err(),
            "artifact path escapes the run directory"
        );
    }

    #[test]
    fn plugin_artifact_larger_than_its_recorded_size_is_rejected() {
        let (plugins, data) = fixture();
        let state = AppState::new(
            data.path().to_path_buf(),
            plugins.path().to_path_buf(),
            None,
        )
        .unwrap();
        let run_dir = data.path().join("runs").join("grown");
        fs::create_dir_all(&run_dir).unwrap();
        insert_plugin_run(&state, "grown", &run_dir);
        fs::write(run_dir.join("preview.json"), b"0123456789").unwrap();
        state
            .db
            .add_artifact(&heron_store::ArtifactRecord {
                run_id: "grown".to_string(),
                name: "preview".to_string(),
                path: "preview.json".to_string(),
                size: 4,
                sha256: heron_store::sha256_hex(b"0123"),
            })
            .unwrap();
        assert_eq!(
            artifact(&state, "grown", "preview").unwrap_err(),
            "artifact `preview` does not match the recorded hash"
        );
    }

    #[test]
    fn failed_metric_checks_persist_validation_failed_failure() {
        let (plugins, data) = fixture();
        let state = AppState::new(
            data.path().to_path_buf(),
            plugins.path().to_path_buf(),
            None,
        )
        .unwrap();
        let run_dir = data.path().join("runs/validation-failed");
        std::fs::create_dir_all(&run_dir).unwrap();
        state
            .db
            .insert_run(&heron_store::NewRun {
                id: "validation-failed".into(),
                plugin_id: "test.exec".into(),
                plugin_version: "0.0.1".into(),
                revision: "test".into(),
                revision_kind: "content_hash".into(),
                dirty: false,
                parameters: "{}".into(),
                input_hash: "hash".into(),
                environment: "{}".into(),
                run_dir: run_dir.display().to_string(),
                project_root: None,
                experiment_id: None,
            })
            .unwrap();
        let outcome = RunOutcome {
            failure: None,
            status: RunStatus::Succeeded,
            exit_code: Some(0),
            metrics: serde_json::json!({"loss": 2.0})
                .as_object()
                .unwrap()
                .clone(),
            artifacts: Vec::new(),
            cleanup_confirmed: true,
        };
        let checks = vec![heron_domain::manifest::CheckSpec {
            metric: "loss".into(),
            op: heron_domain::manifest::CheckOp::Lte,
            value: serde_json::json!(1.0),
        }];
        persist(&state.db, "validation-failed", &checks, &outcome, Some(&[])).unwrap();
        let stored = get(&state, "validation-failed").unwrap();
        assert_eq!(stored.validation_status, "failed");
        assert_eq!(stored.failure.unwrap().code, "validation_failed");
    }

    #[test]
    fn plugin_summary_records_the_path_interpreter_that_would_run() {
        let plugins = tempfile::tempdir().unwrap();
        let data = tempfile::tempdir().unwrap();
        let bin = tempfile::tempdir().unwrap();
        let name = if cfg!(windows) {
            "python.exe"
        } else {
            "python"
        };
        let executable = bin.path().join(name);
        std::fs::write(&executable, "x").unwrap();
        let state = AppState::new(
            data.path().to_path_buf(),
            plugins.path().to_path_buf(),
            None,
        )
        .unwrap();
        let path_env = std::env::join_paths([bin.path()]).unwrap();
        let (python, source) = resolve_plugin_python(&state, Some(&path_env));
        assert_eq!(python.as_deref(), Some(executable.as_path()));
        assert_eq!(source, Some("path"));
        let summary: serde_json::Value = serde_json::from_str(&environment_summary_resolved(
            None,
            python.as_deref(),
            source,
        ))
        .unwrap();
        assert_eq!(summary["python"], executable.display().to_string());
        assert_eq!(summary["python_source"], "path");
    }

    #[test]
    fn artifact_read_stops_at_the_recorded_size() {
        let mut reader = CountingReader {
            inner: std::io::Cursor::new(vec![b'x'; 64 * 1024]),
            consumed: 0,
        };
        let bytes = read_artifact_bytes(&mut reader, 16).unwrap();
        assert_eq!(bytes.len(), 17);
        assert_eq!(reader.consumed, 17);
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
    fn resumes_a_queued_run_older_than_the_ui_listing_cap() {
        let (plugins, data) = fixture();
        let state = AppState::new(
            data.path().to_path_buf(),
            plugins.path().to_path_buf(),
            Some(python()),
        )
        .unwrap();
        let run_dir = data.path().join("runs/resume-old");
        std::fs::create_dir_all(&run_dir).unwrap();
        let parameters = serde_json::json!({"mode": "ok"}).to_string();
        state
            .db
            .insert_run(&heron_store::NewRun {
                id: "resume-old".to_string(),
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
        execute_sql(
            &state,
            "UPDATE runs SET created_at = 1 WHERE id = 'resume-old';
             WITH RECURSIVE newer(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM newer WHERE i < 120)
             INSERT INTO runs (id, plugin_id, plugin_version, revision, revision_kind, dirty,
                 parameters, input_hash, environment, status, validation_status, run_dir, created_at)
             SELECT 'settled-' || i, 'test.exec', '0.0.1', 'test', 'content_hash', 0,
                 '{}', 'hash', '{}', 'succeeded', 'passed', 'runs/settled-' || i, 1000 + i
             FROM newer;",
        );
        assert!(
            state
                .db
                .list_runs(None)
                .unwrap()
                .iter()
                .all(|run| run.id != "resume-old"),
            "the fixture must put the queued run beyond the UI listing cap"
        );

        resume_queued(&state).unwrap();
        let finished = wait_for(&state, "resume-old");
        assert_eq!(finished.status, "succeeded", "{:?}", finished.error);
        assert_eq!(finished.validation_status, "passed");
    }

    #[test]
    fn a_failed_start_is_not_resumed_at_the_next_launch() {
        let (plugins, data) = fixture();
        let state = AppState::new(
            data.path().to_path_buf(),
            plugins.path().to_path_buf(),
            Some(python()),
        )
        .unwrap();
        let run_dir = data.path().join("runs/failed-start");
        std::fs::create_dir_all(&run_dir).unwrap();
        let parameters = serde_json::json!({"mode": "ok"}).to_string();
        state
            .db
            .insert_run(&heron_store::NewRun {
                id: "failed-start".to_string(),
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
        assert_eq!(
            state.db.get_run("failed-start").unwrap().unwrap().status,
            "queued"
        );
        state
            .db
            .fail_queued_run("failed-start", "provenance.json could not be written")
            .unwrap();

        resume_queued(&state).unwrap();
        wait_for_worker(&state);
        let stored = state.db.get_run("failed-start").unwrap().unwrap();
        assert_eq!(stored.status, "failed");
        assert_eq!(
            stored.error.as_deref(),
            Some("provenance.json could not be written")
        );
        assert!(
            !run_dir.join("run.json").exists(),
            "a start that failed after reserving its row must not be resumed"
        );
    }

    #[test]
    fn abandon_started_run_marks_a_queued_row_failed() {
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
                id: "abandoned".to_string(),
                plugin_id: "test.exec".to_string(),
                plugin_version: "0.0.1".to_string(),
                revision: "test".to_string(),
                revision_kind: "content_hash".to_string(),
                dirty: false,
                parameters: "{}".to_string(),
                input_hash: "hash".to_string(),
                environment: "{}".to_string(),
                run_dir: data.path().join("runs/abandoned").display().to_string(),
                project_root: None,
                experiment_id: None,
            })
            .unwrap();

        let returned = abandon_started_run(&state, "abandoned", "run record missing");
        assert_eq!(returned, "run record missing");
        let stored = state.db.get_run("abandoned").unwrap().unwrap();
        assert_eq!(stored.status, "failed");
        assert_eq!(stored.error.as_deref(), Some("run record missing"));
        assert!(stored.finished_at.is_some());
    }

    #[test]
    fn log_returns_a_bounded_utf8_tail() {
        let (plugins, data) = fixture();
        let state = AppState::new(
            data.path().to_path_buf(),
            plugins.path().to_path_buf(),
            None,
        )
        .unwrap();
        let run_dir = data.path().join("runs/log-tail");
        std::fs::create_dir_all(&run_dir).unwrap();
        state
            .db
            .insert_run(&heron_store::NewRun {
                id: "log-tail".to_string(),
                plugin_id: "test.exec".to_string(),
                plugin_version: "0.0.1".to_string(),
                revision: "test".to_string(),
                revision_kind: "content_hash".to_string(),
                dirty: false,
                parameters: "{}".to_string(),
                input_hash: "hash".to_string(),
                environment: "{}".to_string(),
                run_dir: run_dir.display().to_string(),
                project_root: None,
                experiment_id: None,
            })
            .unwrap();
        std::fs::write(run_dir.join("stdout.log"), "中".repeat(LOG_TAIL_LIMIT)).unwrap();
        let text = log(&state, "log-tail", "stdout").unwrap();
        assert!(text.len() <= LOG_TAIL_LIMIT);
        assert!(text.chars().all(|character| character == '中'));
        assert_eq!(
            log(&state, "log-tail", "events").unwrap_err(),
            "stream must be stdout or stderr"
        );
        let expected = std::fs::read_to_string(run_dir.join("stderr.log"))
            .unwrap_err()
            .to_string();
        assert_eq!(log(&state, "log-tail", "stderr").unwrap_err(), expected);
    }

    struct CountingReader {
        inner: std::io::Cursor<Vec<u8>>,
        consumed: usize,
    }

    impl Read for CountingReader {
        fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
            let read = self.inner.read(buffer)?;
            self.consumed += read;
            Ok(read)
        }
    }

    impl Seek for CountingReader {
        fn seek(&mut self, position: SeekFrom) -> std::io::Result<u64> {
            self.inner.seek(position)
        }
    }

    #[test]
    fn log_tail_reads_only_the_end_of_the_file() {
        let bytes = "中".repeat(LOG_TAIL_LIMIT * 4).into_bytes();
        let length = bytes.len() as u64;
        let mut reader = CountingReader {
            inner: std::io::Cursor::new(bytes),
            consumed: 0,
        };
        let text = read_tail(&mut reader, length, LOG_TAIL_LIMIT).unwrap();
        assert!(text.len() <= LOG_TAIL_LIMIT);
        assert!(text.chars().all(|character| character == '中'));
        assert!(
            reader.consumed < length as usize,
            "read {} of {length} bytes",
            reader.consumed
        );
    }

    #[test]
    fn log_tail_caps_lossy_decoded_output() {
        // 0xff is never valid UTF-8, so every byte decodes to a 3-byte
        // replacement character and the decoded tail exceeds the byte limit.
        let bytes = vec![0xff; LOG_TAIL_LIMIT * 2];
        let length = bytes.len() as u64;
        let mut reader = CountingReader {
            inner: std::io::Cursor::new(bytes),
            consumed: 0,
        };
        let text = read_tail(&mut reader, length, LOG_TAIL_LIMIT).unwrap();
        assert!(text.len() <= LOG_TAIL_LIMIT, "{} bytes", text.len());
        assert!(text.chars().all(|character| character == '\u{fffd}'));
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

    #[test]
    fn mark_running_failure_fails_the_run_without_starting_it() {
        let (plugins, data) = fixture();
        let state = AppState::new(
            data.path().to_path_buf(),
            plugins.path().to_path_buf(),
            Some(python()),
        )
        .unwrap();
        execute_sql(
            &state,
            "CREATE TRIGGER reject_running BEFORE UPDATE OF status ON runs
             WHEN NEW.status = 'running'
             BEGIN SELECT RAISE(ABORT, 'running write failed'); END;",
        );
        let run = start(
            &state,
            "test.exec",
            BTreeMap::from([("mode".into(), ParamValue::Text("ok".into()))]),
            None,
        )
        .unwrap();
        wait_for_worker(&state);
        let finished = get(&state, &run.id).unwrap();
        assert!(
            !Path::new(&finished.run_dir).join("run.json").exists(),
            "execution began after mark_running failed"
        );
        assert_eq!(finished.status, "failed");
        assert_eq!(finished.exit_code, None);
        let error = finished.error.unwrap();
        assert!(error.contains("cannot mark run running"), "{error}");
        assert!(error.contains("running write failed"), "{error}");
    }

    #[cfg(any(target_os = "linux", windows))]
    #[test]
    fn persistence_failures_are_logged_outside_the_runner_output() {
        let (plugins, data) = fixture();
        let state = AppState::new(
            data.path().to_path_buf(),
            plugins.path().to_path_buf(),
            Some(python()),
        )
        .unwrap();
        execute_sql(
            &state,
            "CREATE TRIGGER reject_artifact BEFORE INSERT ON artifacts
             BEGIN SELECT RAISE(ABORT, 'artifact insert failed'); END;
             CREATE TRIGGER reject_validation BEFORE UPDATE OF validation_status ON runs
             BEGIN SELECT RAISE(ABORT, 'validation update failed'); END;
             CREATE TRIGGER reject_finish BEFORE UPDATE OF status ON runs
             WHEN NEW.status = 'succeeded'
             BEGIN SELECT RAISE(ABORT, 'status update failed'); END;",
        );
        let gate = state.gate.lock().unwrap();
        let run = start(
            &state,
            "test.exec",
            BTreeMap::from([("mode".into(), ParamValue::Text("ok".into()))]),
            None,
        )
        .unwrap();
        let output_log = Path::new(&run.run_dir).join("persistence-error.log");
        fs::write(&output_log, "runner-owned file").unwrap();
        drop(gate);
        wait_for_worker(&state);
        assert_eq!(get(&state, &run.id).unwrap().status, "running");
        assert_eq!(fs::read_to_string(output_log).unwrap(), "runner-owned file");
        let log = fs::read_to_string(data.path().join("persistence-error.log")).unwrap();
        assert!(log.contains(&run.id), "{log}");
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
        let runner_pid = read_pid(&run_dir.join("runner-pid"));
        let descendant_pid = read_pid(&run_dir.join("descendant-pid"));
        wait_for_file(&run_dir.join("runner-heartbeat"));
        wait_for_file(&run_dir.join("descendant-heartbeat"));
        assert!(pid_alive(runner_pid), "runner {runner_pid} was not alive");
        assert!(
            pid_alive(descendant_pid),
            "descendant {descendant_pid} was not alive"
        );
        let runner_heartbeat = fs::read_to_string(run_dir.join("runner-heartbeat")).unwrap();
        let descendant_heartbeat =
            fs::read_to_string(run_dir.join("descendant-heartbeat")).unwrap();
        let runner_heartbeat = wait_for_heartbeat_change(
            &run_dir.join("runner-heartbeat"),
            &runner_heartbeat,
            std::time::Duration::from_secs(5),
        );
        let descendant_heartbeat = wait_for_heartbeat_change(
            &run_dir.join("descendant-heartbeat"),
            &descendant_heartbeat,
            std::time::Duration::from_secs(5),
        );
        println!(
            "PLUGIN_CLEANUP before run_id={} status={} runner_pid={runner_pid} descendant_pid={descendant_pid} runner_heartbeat={runner_heartbeat:?} descendant_heartbeat={descendant_heartbeat:?}",
            view.id,
            get(&state, &view.id).unwrap().status
        );
        cancel(&state, &view.id).unwrap();
        let finished = wait_for(&state, &view.id);
        assert_eq!(finished.status, "canceled", "{:?}", finished.error);
        assert!(
            finished.error.is_none(),
            "canceled run reported a cleanup warning: {:?}",
            finished.error
        );
        wait_for_worker(&state);
        // Do not poll the recorded PIDs here: Windows reuses PIDs, and under a
        // parallel suite an unrelated process can take a descendant's PID
        // before this check runs. The reported outcome, the released cleanup
        // registration, the heartbeat stability below, and the release marker
        // prove the processes stopped without assuming PID identity.
        let stopped_runner = fs::read_to_string(run_dir.join("runner-heartbeat")).unwrap();
        let stopped_descendant = fs::read_to_string(run_dir.join("descendant-heartbeat")).unwrap();
        assert_heartbeat_stable(
            &run_dir.join("runner-heartbeat"),
            &stopped_runner,
            std::time::Duration::from_millis(250),
        );
        assert_heartbeat_stable(
            &run_dir.join("descendant-heartbeat"),
            &stopped_descendant,
            std::time::Duration::from_millis(250),
        );
        assert!(
            state.cancel.lock().unwrap().get(&view.id).is_none(),
            "confirmed plugin cleanup must release the cancel registration"
        );
        std::fs::write(run_dir.join("release-descendant"), "go").unwrap();
        let marker = run_dir.join("descendant-wrote");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while !marker.exists() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        println!(
            "PLUGIN_CLEANUP after run_id={} status={} runner_pid={runner_pid} descendant_pid={descendant_pid} runner_heartbeat_stopped={} descendant_heartbeat_stopped={}",
            view.id,
            finished.status,
            stopped_runner == fs::read_to_string(run_dir.join("runner-heartbeat")).unwrap(),
            stopped_descendant
                == fs::read_to_string(run_dir.join("descendant-heartbeat")).unwrap()
        );
        assert!(
            !marker.exists(),
            "the descendant survived cancellation of its plugin run"
        );
    }
}

#[cfg(test)]
mod legacy_run_view_tests {
    use super::*;

    #[test]
    fn legacy_rows_without_failure_json_serialize_null_failure() {
        let run = heron_store::RunRecord {
            id: "old".into(),
            plugin_id: "demo".into(),
            plugin_version: "0.1.0".into(),
            revision: "r".into(),
            revision_kind: "content_hash".into(),
            dirty: false,
            parameters: "{}".into(),
            input_hash: "h".into(),
            environment: "{}".into(),
            status: "success".into(),
            validation_status: "ok".into(),
            exit_code: Some(0),
            error: None,
            failure_json: None,
            run_dir: "run".into(),
            project_root: None,
            experiment_id: None,
            created_at: 1,
            started_at: Some(2),
            finished_at: Some(3),
        };
        let value = serde_json::to_value(view(run)).unwrap();
        assert!(value["failure"].is_null());
        assert_eq!(value["status"], "success");
    }
}
