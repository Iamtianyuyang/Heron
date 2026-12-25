use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use heron_domain::parameters::ParameterSpec;
use heron_domain::protocol::{EventLine, ResultManifest, RunConfig, PROTOCOL_SCHEMA_VERSION};
use heron_domain::{project_manifest_id, ProjectExperimentManifest, Runner, EXPERIMENT_PATH};
use heron_exec::environment::{EnvironmentState, ExperimentEnvironmentView};
use heron_store::{
    ArtifactRecord, Database, NewRun, RevisionKind, RunFinish, RunLifecycleError, RunRecord,
    WorkspaceError,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::error::AppError;

pub const MAX_EXPERIMENT_BYTES: u64 = 256 * 1024;
pub const MAX_LOG_BYTES: usize = 64 * 1024;
pub const MAX_INPUT_FILE_BYTES: u64 = 50 * 1024 * 1024;
pub const MAX_ARTIFACT_BYTES: u64 = 20 * 1024 * 1024;

const ENVIRONMENT_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_MARKER_BYTES: u64 = 16 * 1024;
const MAX_METRIC_BYTES: usize = 1024 * 1024;
static RUN_SEQUENCE: AtomicU64 = AtomicU64::new(1);
static INPUT_SEQUENCE: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExperimentParameterView {
    pub name: String,
    pub spec: ParameterSpec,
    pub required: bool,
    pub default: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExperimentOutputView {
    pub name: String,
    pub format: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExperimentConfigView {
    pub experiment_id: String,
    pub experiment_name: String,
    pub runner_kind: String,
    pub entry: String,
    pub timeout_seconds: u64,
    pub parameters: Vec<ExperimentParameterView>,
    pub outputs: Vec<ExperimentOutputView>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExperimentFailureView {
    pub code: String,
    pub message: String,
    #[serde(default)]
    pub artifact: Option<String>,
    #[serde(default)]
    pub missing_dependencies: Vec<String>,
    #[serde(default)]
    pub exit_code: Option<i32>,
    #[serde(default)]
    pub hint: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExperimentRunView {
    pub id: String,
    pub plugin_id: String,
    pub plugin_version: String,
    pub revision: String,
    pub revision_kind: String,
    pub dirty: bool,
    pub parameters: Value,
    pub input_hash: String,
    pub environment: Value,
    pub status: String,
    pub validation_status: String,
    pub exit_code: Option<i32>,
    pub error: Option<String>,
    pub failure: Option<ExperimentFailureView>,
    pub run_dir: String,
    pub created_at: i64,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExperimentEventView {
    pub seq: u64,
    pub ts: f64,
    #[serde(rename = "type")]
    pub event_type: heron_domain::EventType,
    #[serde(default)]
    pub progress: Option<f64>,
    #[serde(default)]
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExperimentArtifactView {
    pub name: String,
    pub path: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExperimentArtifactData {
    pub name: String,
    pub path: String,
    pub size: u64,
    pub sha256: String,
    #[serde(skip)]
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExperimentMetricView {
    pub name: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExperimentInputSelection {
    pub value: String,
    pub file_name: String,
    pub sha256: String,
    pub size: u64,
}

#[derive(Debug, Default)]
struct LifecycleState {
    closed: bool,
    pending_starts: usize,
    cancels: HashMap<String, Arc<AtomicBool>>,
}

#[derive(Debug, Default)]
struct ExperimentLifecycle {
    state: Mutex<LifecycleState>,
}

impl ExperimentLifecycle {
    fn lock(&self) -> std::sync::MutexGuard<'_, LifecycleState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn reserve_start(self: &Arc<Self>) -> Result<StartReservation, AppError> {
        let mut state = self.lock();
        if state.closed {
            return Err(AppError::Validation("项目会话已关闭".to_string()));
        }
        if state.pending_starts > 0 || !state.cancels.is_empty() {
            return Err(AppError::Validation(
                "项目已有实验正在启动或运行，请等待结束或先取消".to_string(),
            ));
        }
        state.pending_starts = 1;
        Ok(StartReservation {
            lifecycle: Arc::clone(self),
            pending: true,
        })
    }

    fn activate_run(&self, run_id: &str, cancel: Arc<AtomicBool>) {
        let mut state = self.lock();
        state.pending_starts = state.pending_starts.saturating_sub(1);
        state.cancels.insert(run_id.to_string(), cancel);
    }

    fn release_pending(&self) {
        let mut state = self.lock();
        state.pending_starts = state.pending_starts.saturating_sub(1);
    }

    fn finish_run(&self, run_id: &str) {
        self.lock().cancels.remove(run_id);
    }

    fn cancel(&self, run_id: &str) -> bool {
        let state = self.lock();
        if let Some(flag) = state.cancels.get(run_id) {
            flag.store(true, Ordering::Relaxed);
            true
        } else {
            false
        }
    }

    fn ensure_can_close(&self) -> Result<(), AppError> {
        let state = self.lock();
        if state.pending_starts > 0 || !state.cancels.is_empty() {
            return Err(AppError::Validation(
                "实验正在启动或运行，请取消并等待结束后再关闭项目".to_string(),
            ));
        }
        Ok(())
    }

    fn has_active_run(&self) -> bool {
        let state = self.lock();
        state.pending_starts > 0 || !state.cancels.is_empty()
    }

    fn cancel_all(&self) {
        let state = self.lock();
        for flag in state.cancels.values() {
            flag.store(true, Ordering::Relaxed);
        }
    }

    fn shutdown(&self) {
        let mut state = self.lock();
        state.closed = true;
        for flag in state.cancels.values() {
            flag.store(true, Ordering::Relaxed);
        }
    }

    fn is_closed(&self) -> bool {
        self.lock().closed
    }
}

struct StartReservation {
    lifecycle: Arc<ExperimentLifecycle>,
    pending: bool,
}

impl StartReservation {
    fn activate(mut self, run_id: &str, cancel: Arc<AtomicBool>) {
        self.lifecycle.activate_run(run_id, cancel);
        self.pending = false;
    }
}

impl Drop for StartReservation {
    fn drop(&mut self) {
        if self.pending {
            self.lifecycle.release_pending();
        }
    }
}

struct ActiveRunGuard {
    lifecycle: Arc<ExperimentLifecycle>,
    run_id: String,
}

impl Drop for ActiveRunGuard {
    fn drop(&mut self) {
        self.lifecycle.finish_run(&self.run_id);
    }
}

#[derive(Clone)]
pub struct ExperimentContext {
    root: PathBuf,
    root_text: String,
    data_dir: PathBuf,
    database: Database,
    project_key: String,
    generation: u64,
    lifecycle: Arc<ExperimentLifecycle>,
}

struct LoadedExperiment {
    experiment: ProjectExperimentManifest,
    plugin: heron_domain::PluginManifest,
    manifest_source: PathBuf,
    manifest_sha256: String,
}

struct StagedFile {
    relative: String,
    bytes: Vec<u8>,
    sha256: String,
    size: u64,
    parameter: String,
}

#[derive(Serialize, Deserialize)]
struct RunMarker {
    run_id: String,
    project_root: String,
}

impl ExperimentContext {
    pub(crate) fn new(
        root: PathBuf,
        data_dir: PathBuf,
        database: Database,
        project_key: String,
        generation: u64,
    ) -> Self {
        let root_text = root.to_string_lossy().to_string();
        Self {
            root,
            root_text,
            data_dir,
            database,
            project_key,
            generation,
            lifecycle: Arc::new(ExperimentLifecycle::default()),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub fn project_key(&self) -> &str {
        &self.project_key
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn config(&self) -> Result<Option<ExperimentConfigView>, AppError> {
        Ok(load_experiment(&self.root)?.as_ref().map(config_view))
    }

    pub fn evaluate_environment(
        &self,
        python: Option<&Path>,
        timeout: Duration,
    ) -> Result<ExperimentEnvironmentView, AppError> {
        self.evaluate_environment_with_setting(python, timeout)
    }

    pub fn stored_python_path(&self) -> Result<Option<PathBuf>, AppError> {
        crate::settings::stored_python_path(&self.data_dir)
    }

    pub fn set_python_interpreter(&self, python: Option<&Path>) -> Result<(), AppError> {
        crate::settings::set_python_interpreter(&self.data_dir, python)
    }

    pub fn stage_file_parameter(
        &self,
        name: &str,
        source: &Path,
    ) -> Result<ExperimentInputSelection, AppError> {
        let loaded = load_experiment(&self.root)?.ok_or_else(|| {
            AppError::Validation("项目没有 experiments/experiment.yaml 运行配置".into())
        })?;
        let ParameterSpec::File(spec) = loaded
            .plugin
            .parameters
            .get(name)
            .ok_or_else(|| AppError::Validation(format!("未知文件参数 `{name}`")))?
        else {
            return Err(AppError::Validation(format!("参数 `{name}` 不是文件参数")));
        };
        let metadata = fs::metadata(source).map_err(|error| {
            AppError::Validation(format!(
                "输入文件不存在或无法读取：{}: {error}",
                source.display()
            ))
        })?;
        if !metadata.is_file() {
            return Err(AppError::Validation("请选择文件".to_string()));
        }
        if metadata.len() > MAX_INPUT_FILE_BYTES {
            return Err(AppError::Validation("输入文件不得超过 50 MB".to_string()));
        }
        let file_name = source
            .file_name()
            .and_then(|value| value.to_str())
            .ok_or_else(|| AppError::Validation("文件名不可用".to_string()))?
            .to_string();
        let expected = spec
            .format
            .trim()
            .trim_start_matches('.')
            .to_ascii_lowercase();
        if Path::new(&file_name)
            .extension()
            .and_then(|value| value.to_str())
            .map(|value| value.to_ascii_lowercase())
            .as_deref()
            != Some(expected.as_str())
        {
            return Err(AppError::Validation(format!(
                "文件格式需要为 {}",
                spec.format
            )));
        }
        let file = File::open(source).map_err(|error| AppError::Io(error.to_string()))?;
        let bytes = heron_exec::read_at_most(
            file,
            usize::try_from(MAX_INPUT_FILE_BYTES).unwrap_or(usize::MAX),
        )
        .map_err(|error| AppError::Io(error.to_string()))?;
        if bytes.len() as u64 > MAX_INPUT_FILE_BYTES {
            return Err(AppError::Validation("输入文件不得超过 50 MB".to_string()));
        }
        if bytes.len() as u64 != metadata.len() {
            return Err(AppError::Validation(
                "输入文件在读取时发生了变化".to_string(),
            ));
        }
        let sha256 = heron_store::sha256_hex(&bytes);
        let value = format!("{sha256}/{file_name}");
        store_selected_input(&self.data_dir, &sha256, &file_name, &bytes)?;
        Ok(ExperimentInputSelection {
            value,
            file_name,
            sha256,
            size: bytes.len() as u64,
        })
    }

    fn evaluate_environment_with_setting(
        &self,
        python: Option<&Path>,
        timeout: Duration,
    ) -> Result<ExperimentEnvironmentView, AppError> {
        let setting = crate::settings::python_setting(&self.data_dir)?;
        let candidate = python.filter(|path| setting.path.as_deref() != Some(*path));
        heron_exec::evaluate_experiment_environment_with_setting(
            &self.root, &setting, candidate, timeout,
        )
        .map_err(AppError::Validation)
    }

    pub fn list_runs(&self) -> Result<Vec<ExperimentRunView>, AppError> {
        let runs = self
            .database
            .list_project_runs(&self.root_text)
            .map_err(db_error)?;
        Ok(runs.into_iter().map(run_view).collect())
    }

    pub fn get_run(&self, run_id: &str) -> Result<ExperimentRunView, AppError> {
        self.owned_run(run_id).map(run_view)
    }

    pub fn active_run(&self) -> Result<Option<ExperimentRunView>, AppError> {
        self.database
            .active_project_run(&self.root_text)
            .map_err(lifecycle_error)
            .map(|run| run.map(run_view))
    }

    pub fn events(&self, run_id: &str, from: u64) -> Result<Vec<ExperimentEventView>, AppError> {
        let run = self.owned_run(run_id)?;
        let run_dir = self.verified_run_dir(&run)?;
        let events = heron_exec::read_events(&run_dir, from).map_err(AppError::Validation)?;
        Ok(events.into_iter().map(event_view).collect())
    }

    pub fn log(&self, run_id: &str, stream: &str) -> Result<String, AppError> {
        let run = self.owned_run(run_id)?;
        let run_dir = self.verified_run_dir(&run)?;
        let name = match stream {
            "stdout" => "stdout.log",
            "stderr" => "stderr.log",
            _ => {
                return Err(AppError::Validation(
                    "stream must be stdout or stderr".into(),
                ))
            }
        };
        let path = checked_run_file(&run_dir, name)?;
        read_log_tail(&path)
    }

    pub fn metrics(&self, run_id: &str) -> Result<Vec<ExperimentMetricView>, AppError> {
        let run = self.owned_run(run_id)?;
        let run_dir = self.verified_run_dir(&run)?;
        let path = checked_run_file(&run_dir, "result.json")?;
        let file = match File::open(&path) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(AppError::Io(error.to_string())),
        };
        let metadata = file
            .metadata()
            .map_err(|error| AppError::Io(error.to_string()))?;
        if metadata.len() > MAX_METRIC_BYTES as u64 {
            return Err(AppError::Validation("result.json 超过 1 MiB 限制".into()));
        }
        let bytes = heron_exec::read_at_most(&file, MAX_METRIC_BYTES)
            .map_err(|error| AppError::Io(error.to_string()))?;
        if bytes.len() > MAX_METRIC_BYTES {
            return Err(AppError::Validation("result.json 超过 1 MiB 限制".into()));
        }
        let result: ResultManifest = serde_json::from_slice(&bytes)
            .map_err(|error| AppError::Validation(format!("invalid result.json: {error}")))?;
        let mut metrics: Vec<_> = result
            .metrics
            .into_iter()
            .map(|(name, value)| ExperimentMetricView {
                name,
                value: match value {
                    Value::String(value) => value,
                    value => value.to_string(),
                },
            })
            .collect();
        metrics.sort_by(|left, right| left.name.cmp(&right.name));
        Ok(metrics)
    }

    pub fn artifacts(&self, run_id: &str) -> Result<Vec<ExperimentArtifactView>, AppError> {
        let artifacts = self
            .database
            .project_run_artifacts(run_id, &self.root_text)
            .map_err(lifecycle_error)?;
        Ok(artifacts
            .into_iter()
            .map(|artifact| ExperimentArtifactView {
                name: artifact.name,
                path: artifact.path,
                size: artifact.size,
                sha256: artifact.sha256,
            })
            .collect())
    }

    pub fn read_artifact(
        &self,
        run_id: &str,
        name: &str,
    ) -> Result<ExperimentArtifactData, AppError> {
        let run = self.owned_run(run_id)?;
        let artifact = self
            .database
            .project_run_artifacts(run_id, &self.root_text)
            .map_err(lifecycle_error)?
            .into_iter()
            .find(|artifact| artifact.name == name)
            .ok_or_else(|| AppError::Validation(format!("artifact `{name}` is not registered")))?;
        let run_dir = self.verified_run_dir(&run)?;
        let path = checked_run_file(&run_dir, &artifact.path)?;
        if artifact.size > MAX_ARTIFACT_BYTES {
            return Err(AppError::Validation(format!(
                "artifact `{name}` exceeds the 20 MiB inline limit"
            )));
        }
        let file = File::open(&path).map_err(|error| AppError::Io(error.to_string()))?;
        let metadata = file
            .metadata()
            .map_err(|error| AppError::Io(error.to_string()))?;
        if !metadata.is_file() || metadata.len() != artifact.size {
            return Err(AppError::Validation(format!(
                "artifact `{name}` does not match the recorded size"
            )));
        }
        let bytes = heron_exec::read_at_most(
            &file,
            usize::try_from(MAX_ARTIFACT_BYTES).unwrap_or(usize::MAX),
        )
        .map_err(|error| AppError::Io(error.to_string()))?;
        if bytes.len() as u64 > MAX_ARTIFACT_BYTES {
            return Err(AppError::Validation(format!(
                "artifact `{name}` exceeds the 20 MiB inline limit"
            )));
        }
        if bytes.len() as u64 != artifact.size || heron_store::sha256_hex(&bytes) != artifact.sha256
        {
            return Err(AppError::Validation(format!(
                "artifact `{name}` does not match the recorded hash"
            )));
        }
        Ok(ExperimentArtifactData {
            name: artifact.name,
            path: artifact.path,
            size: artifact.size,
            sha256: artifact.sha256,
            bytes,
        })
    }

    pub fn cancel(&self, run_id: &str) -> Result<(), AppError> {
        let run = self.owned_run(run_id)?;
        if !matches!(run.status.as_str(), "queued" | "running") {
            return Ok(());
        }
        if self.lifecycle.cancel(run_id) {
            Ok(())
        } else {
            Err(AppError::Validation(format!(
                "run `{run_id}` is active but has no cancellation handle in this session"
            )))
        }
    }

    pub fn start_experiment(
        &self,
        parameters: Map<String, Value>,
        python: Option<&Path>,
    ) -> Result<ExperimentRunView, AppError> {
        let reservation = self.lifecycle.reserve_start()?;
        let pending_marker = marker_path(&self.data_dir, &self.project_key);
        if pending_marker.exists() {
            return Err(AppError::Validation(format!(
                "上次实验运行的进程清理尚未确认；确认没有遗留进程后删除 {} 并重新打开项目",
                pending_marker.display()
            )));
        }
        let loaded = load_experiment(&self.root)?.ok_or_else(|| {
            AppError::Validation("项目没有 experiments/experiment.yaml 运行配置".into())
        })?;
        let environment = self.evaluate_environment_with_setting(python, ENVIRONMENT_TIMEOUT)?;
        if !matches!(
            environment.state,
            EnvironmentState::Ready | EnvironmentState::NotApplicable
        ) {
            return Err(AppError::Validation(format!(
                "运行环境未就绪：{}",
                environment
                    .failure
                    .as_ref()
                    .map(|failure| failure.message.as_str())
                    .unwrap_or("无法启动实验")
            )));
        }
        if self.lifecycle.is_closed() {
            return Err(AppError::Validation("项目会话已关闭".to_string()));
        }
        let config = RunConfig {
            schema_version: PROTOCOL_SCHEMA_VERSION.to_string(),
            parameters,
        };
        let mut validated = loaded
            .plugin
            .validate_run_config(&config)
            .map_err(|issues| {
                AppError::Validation(
                    issues
                        .iter()
                        .map(|issue| format!("{}: {}", issue.field, issue.message))
                        .collect::<Vec<_>>()
                        .join("; "),
                )
            })?;
        let input_files =
            prepare_file_parameters(&self.data_dir, &loaded.plugin, &mut validated.parameters)?;
        let run_id = next_run_id();
        let run_dir = self.data_dir.join("runs").join(&run_id);
        let parameters_json = serde_json::to_string(&validated.parameters)
            .map_err(|error| AppError::Io(error.to_string()))?;
        let revision = heron_store::project_revision(&self.root).map_err(AppError::Validation)?;
        let revision_kind = match revision.kind {
            RevisionKind::Git => "git",
            RevisionKind::ContentHash => "content_hash",
        };
        let environment_json =
            serde_json::to_string(&environment).map_err(|error| AppError::Io(error.to_string()))?;
        let input_hash = heron_store::sha256_hex(
            json!({
                "parameters": &validated.parameters,
                "files": input_files.iter().map(|file| json!({
                    "parameter": file.parameter,
                    "sha256": file.sha256,
                    "size": file.size,
                    "path": file.relative,
                })).collect::<Vec<_>>()
            })
            .to_string()
            .as_bytes(),
        );
        let new_run = NewRun {
            id: run_id.clone(),
            plugin_id: project_manifest_id(&loaded.experiment.id),
            plugin_version: if loaded.experiment.version.trim().is_empty() {
                "0.1.0".to_string()
            } else {
                loaded.experiment.version.clone()
            },
            revision: revision.id.clone(),
            revision_kind: revision_kind.to_string(),
            dirty: revision.dirty,
            parameters: parameters_json.clone(),
            input_hash: input_hash.clone(),
            environment: environment_json.clone(),
            run_dir: run_dir.to_string_lossy().to_string(),
            project_root: Some(self.root_text.clone()),
            experiment_id: Some(loaded.experiment.id.clone()),
        };
        let claimed = self
            .database
            .claim_project_run(&new_run)
            .map_err(lifecycle_error)?;
        let result = (|| -> Result<(), AppError> {
            prepare_run_directory(&self.data_dir, &run_dir, &run_id)?;
            let manifest_bytes = fs::read(&loaded.manifest_source)
                .map_err(|error| AppError::Io(error.to_string()))?;
            write_new_file(&run_dir.join("experiment.yaml"), &manifest_bytes)?;
            for file in &input_files {
                let destination = run_dir.join(&file.relative);
                if let Some(parent) = destination.parent() {
                    fs::create_dir_all(parent).map_err(|error| AppError::Io(error.to_string()))?;
                }
                write_new_file(&destination, &file.bytes)?;
            }
            let provenance = json!({
                "run_id": run_id,
                "project_root": self.root_text,
                "experiment_id": loaded.experiment.id,
                "manifest_id": project_manifest_id(&loaded.experiment.id),
                "manifest_sha256": loaded.manifest_sha256,
                "runner_entry": loaded.experiment.entry(),
                "revision": revision.id,
                "revision_kind": revision_kind,
                "dirty": revision.dirty,
                "parameters": validated.parameters,
                "input_files": input_files.iter().map(|file| json!({
                    "parameter": file.parameter,
                    "sha256": file.sha256,
                    "size": file.size,
                    "path": file.relative,
                })).collect::<Vec<_>>(),
                "input_hash": input_hash,
                "environment": environment,
            });
            write_new_file(
                &run_dir.join("provenance.json"),
                &serde_json::to_vec_pretty(&provenance)
                    .map_err(|error| AppError::Io(error.to_string()))?,
            )?;
            write_marker(&self.data_dir, &self.project_key, &run_id, &self.root_text)?;
            let cancel = Arc::new(AtomicBool::new(false));
            reservation.activate(&run_id, Arc::clone(&cancel));
            let python_path = environment
                .interpreter
                .as_ref()
                .map(|interpreter| PathBuf::from(&interpreter.path));
            let worker_context = self.clone();
            let worker_run_id = run_id.clone();
            let worker_manifest = loaded.plugin.clone();
            let worker_run_dir = run_dir.clone();
            let worker_parameters = validated.parameters.clone();
            let worker_cancel = Arc::clone(&cancel);
            let spawn_result = thread::Builder::new()
                .name(format!("heron-experiment-{run_id}"))
                .spawn(move || {
                    run_experiment_worker(
                        worker_context,
                        worker_run_id,
                        worker_manifest,
                        worker_parameters,
                        python_path,
                        worker_run_dir,
                        worker_cancel,
                    );
                });
            if let Err(error) = spawn_result {
                self.lifecycle.finish_run(&run_id);
                return Err(AppError::Io(format!(
                    "cannot start experiment worker: {error}"
                )));
            }
            Ok(())
        })();
        if let Err(error) = result {
            let message = error.to_string();
            let _ = finish_experiment_run(
                &self.database,
                &self.data_dir,
                &self.project_key,
                &self.root_text,
                &run_id,
                &RunFinish {
                    status: "failed".to_string(),
                    exit_code: None,
                    error: Some(message.clone()),
                    failure_json: None,
                    validation_status: "not_run".to_string(),
                    artifacts: Vec::new(),
                },
                CleanupMarkerOutcome::Remove,
            );
            return Err(error);
        }
        Ok(run_view(claimed))
    }

    pub fn ensure_can_close(&self) -> Result<(), AppError> {
        self.lifecycle.ensure_can_close()?;
        let pending = marker_path(&self.data_dir, &self.project_key);
        if pending.exists() {
            return Err(AppError::Validation(format!(
                "实验运行的进程清理尚未确认，不能关闭项目；确认没有遗留进程后删除 {} 并重新打开项目",
                pending.display()
            )));
        }
        Ok(())
    }

    pub fn cleanup_pending(&self) -> bool {
        marker_path(&self.data_dir, &self.project_key).exists()
    }

    pub fn has_active_run(&self) -> bool {
        self.lifecycle.has_active_run()
    }

    pub fn cancel_all(&self) {
        self.lifecycle.cancel_all();
    }

    pub fn shutdown(&self) {
        self.lifecycle.shutdown();
    }

    fn owned_run(&self, run_id: &str) -> Result<RunRecord, AppError> {
        match self.database.get_project_run(run_id, &self.root_text) {
            Ok(Some(run)) => Ok(run),
            Ok(None) => Err(AppError::Validation(format!("run `{run_id}` not found"))),
            Err(error) => Err(lifecycle_error(error)),
        }
    }

    fn verified_run_dir(&self, run: &RunRecord) -> Result<PathBuf, AppError> {
        let runs_root = fs::canonicalize(self.data_dir.join("runs"))
            .map_err(|_| AppError::Validation("运行目录不可用".to_string()))?;
        let run_dir = fs::canonicalize(&run.run_dir)
            .map_err(|_| AppError::Validation("运行目录不存在".to_string()))?;
        if !run_dir.starts_with(&runs_root) || !run_dir.is_dir() {
            return Err(AppError::Validation("运行目录越出数据目录".to_string()));
        }
        Ok(run_dir)
    }
}

pub(crate) fn recover_project_runs(
    database: &Database,
    root: &Path,
    data_dir: &Path,
    project_key: &str,
) -> Result<(), AppError> {
    let root_text = root.to_string_lossy().to_string();
    let active = database.active_project_runs().map_err(db_error)?;
    let pending = marker_path(data_dir, project_key);
    let receipt = receipt_path(data_dir, project_key);
    for (run_id, stored_root, status) in active {
        if stored_root != root_text {
            continue;
        }
        let receipt_matches =
            read_receipt(data_dir, project_key).as_deref() == Some(run_id.as_str());
        let marker_matches = read_marker(data_dir, project_key)
            .map(|marker| marker.run_id == run_id && marker.project_root == root_text)
            .unwrap_or(false);
        let marker_absent = !pending.exists();
        #[allow(unused_mut)]
        let mut settled = status == "queued" || receipt_matches || marker_absent;
        if !settled && marker_matches {
            #[cfg(target_os = "linux")]
            {
                if heron_exec::stop_previous_scope(&heron_exec::scope_unit_for_run(&run_id)).is_ok()
                {
                    settled = true;
                }
            }
        }
        if !settled {
            return Err(AppError::Validation(format!(
                "上次实验运行 `{run_id}` 的进程清理尚未确认；确认没有遗留进程后删除 {} 并重新打开项目",
                pending.display()
            )));
        }
        database.interrupt_project_run(&run_id).map_err(db_error)?;
        remove_marker_if_matches(data_dir, project_key, &run_id).map_err(AppError::Validation)?;
        if !pending.exists() {
            let _ = fs::remove_file(&receipt);
        }
    }
    if pending.exists() {
        match read_marker(data_dir, project_key) {
            Ok(marker)
                if read_receipt(data_dir, project_key).as_deref()
                    == Some(marker.run_id.as_str()) =>
            {
                let _ = fs::remove_file(&pending);
                let _ = fs::remove_file(&receipt);
            }
            Ok(marker) => {
                return Err(AppError::Validation(format!(
                    "实验运行 `{}` 的进程清理尚未确认；确认没有遗留进程后删除 {} 并重新打开项目",
                    marker.run_id,
                    pending.display()
                )));
            }
            Err(error) => {
                return Err(AppError::Validation(format!(
                    "实验运行清理标记不可读：{error}；确认没有遗留进程后删除 {} 并重新打开项目",
                    pending.display()
                )));
            }
        }
    } else {
        let _ = fs::remove_file(&receipt);
    }
    Ok(())
}

fn run_experiment_worker(
    context: ExperimentContext,
    run_id: String,
    manifest: heron_domain::PluginManifest,
    parameters: Map<String, Value>,
    python: Option<PathBuf>,
    run_dir: PathBuf,
    cancel: Arc<AtomicBool>,
) {
    let _guard = ActiveRunGuard {
        lifecycle: Arc::clone(&context.lifecycle),
        run_id: run_id.clone(),
    };
    if let Err(error) = context
        .database
        .mark_project_running(&run_id, &context.root_text)
    {
        let message = format!("cannot mark run running: {error}");
        let _ = finish_experiment_run(
            &context.database,
            &context.data_dir,
            &context.project_key,
            &context.root_text,
            &run_id,
            &RunFinish {
                status: "failed".to_string(),
                exit_code: None,
                error: Some(message),
                failure_json: None,
                validation_status: "not_run".to_string(),
                artifacts: Vec::new(),
            },
            CleanupMarkerOutcome::Remove,
        );
        return;
    }
    let outcome = heron_exec::execute(heron_exec::RunRequest {
        run_id: run_id.clone(),
        manifest: &manifest,
        config: RunConfig {
            schema_version: PROTOCOL_SCHEMA_VERSION.to_string(),
            parameters,
        },
        plugin_root: context.root.clone(),
        output_dir: run_dir,
        python,
        cancel,
    });
    let finish = finish_from_outcome(&run_id, &manifest, &outcome);
    let marker_outcome = if outcome.cleanup_confirmed {
        CleanupMarkerOutcome::Confirm
    } else {
        CleanupMarkerOutcome::Keep
    };
    if let Err(error) = finish_experiment_run(
        &context.database,
        &context.data_dir,
        &context.project_key,
        &context.root_text,
        &run_id,
        &finish,
        marker_outcome,
    ) {
        let path = context.data_dir.join("run-persistence-errors.log");
        if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(file, "{run_id}: {error}");
        }
    }
}

fn finish_from_outcome(
    run_id: &str,
    manifest: &heron_domain::PluginManifest,
    outcome: &heron_exec::RunOutcome,
) -> RunFinish {
    let (status, error) = match &outcome.status {
        heron_exec::RunStatus::Succeeded => ("succeeded", None),
        heron_exec::RunStatus::Failed(message) => ("failed", Some(message.clone())),
        heron_exec::RunStatus::Canceled => ("canceled", None),
        heron_exec::RunStatus::Interrupted => ("interrupted", None),
        heron_exec::RunStatus::Queued | heron_exec::RunStatus::Running => (
            "failed",
            Some("runner returned a non-terminal status".to_string()),
        ),
    };
    let validation_status = if outcome.status == heron_exec::RunStatus::Succeeded {
        if manifest
            .validation
            .checks
            .iter()
            .all(|check| check.evaluate(&outcome.metrics))
        {
            "passed"
        } else {
            "failed"
        }
    } else {
        "not_run"
    };
    let declared_dependencies = match &manifest.runner {
        Runner::Python { dependencies, .. } => dependencies.clone(),
        Runner::Executable { .. } => Vec::new(),
    };
    let mut artifacts = Vec::new();
    if outcome.status == heron_exec::RunStatus::Succeeded {
        for artifact in &outcome.artifacts {
            artifacts.push(ArtifactRecord {
                run_id: run_id.to_string(),
                name: artifact.name.clone(),
                path: artifact.path.clone(),
                size: artifact.size,
                sha256: artifact.sha256.clone(),
            });
        }
    }
    let failure = outcome
        .failure
        .as_ref()
        .map(|failure| ExperimentFailureView {
            code: failure.code.clone(),
            message: failure.message.clone(),
            artifact: failure.artifact.clone(),
            missing_dependencies: failure.missing_dependencies.clone(),
            exit_code: outcome.exit_code,
            hint: if failure.code == "dependency_missing"
                && failure
                    .missing_dependencies
                    .iter()
                    .any(|name| !declared_dependencies.contains(name))
            {
                Some("undeclared_dependency".to_string())
            } else {
                None
            },
        })
        .or_else(|| {
            (outcome.status == heron_exec::RunStatus::Succeeded && validation_status == "failed")
                .then(|| ExperimentFailureView {
                    code: "validation_failed".into(),
                    message: "指标校验未通过。".into(),
                    artifact: None,
                    missing_dependencies: Vec::new(),
                    exit_code: outcome.exit_code,
                    hint: None,
                })
        });
    let failure_json = failure.and_then(|failure| serde_json::to_string(&failure).ok());
    RunFinish {
        status: status.to_string(),
        exit_code: outcome.exit_code,
        error,
        failure_json,
        validation_status: validation_status.to_string(),
        artifacts,
    }
}

fn load_experiment(root: &Path) -> Result<Option<LoadedExperiment>, AppError> {
    let root = fs::canonicalize(root)
        .map_err(|error| AppError::Io(format!("cannot resolve project root: {error}")))?;
    if !root.is_dir() {
        return Err(AppError::Validation("项目路径不是目录".into()));
    }
    let mut path = root.clone();
    for component in ["experiments", "experiment.yaml"] {
        path.push(component);
        let metadata = match fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(AppError::Io(error.to_string())),
        };
        if is_link_or_reparse(&metadata) {
            return Err(AppError::Validation(format!(
                "{} escapes the project root",
                EXPERIMENT_PATH
            )));
        }
    }
    let metadata = fs::symlink_metadata(&path).map_err(|error| AppError::Io(error.to_string()))?;
    if !metadata.is_file() {
        return Err(AppError::Validation(format!(
            "{EXPERIMENT_PATH} is not a regular file"
        )));
    }
    if metadata.len() > MAX_EXPERIMENT_BYTES {
        return Err(AppError::Validation(format!(
            "{EXPERIMENT_PATH} exceeds 256 KiB"
        )));
    }
    let canonical = fs::canonicalize(&path).map_err(|error| AppError::Io(error.to_string()))?;
    if !canonical.starts_with(&root) {
        return Err(AppError::Validation(format!(
            "{EXPERIMENT_PATH} escapes the project root"
        )));
    }
    let file = File::open(&canonical).map_err(|error| AppError::Io(error.to_string()))?;
    let bytes = heron_exec::read_at_most(&file, MAX_EXPERIMENT_BYTES as usize)
        .map_err(|error| AppError::Io(error.to_string()))?;
    if bytes.len() as u64 > MAX_EXPERIMENT_BYTES {
        return Err(AppError::Validation(format!(
            "{EXPERIMENT_PATH} exceeds 256 KiB"
        )));
    }
    let text = String::from_utf8(bytes)
        .map_err(|_| AppError::Validation(format!("{EXPERIMENT_PATH} is not valid UTF-8")))?;
    let manifest_sha256 = heron_store::sha256_hex(text.as_bytes());
    let experiment = ProjectExperimentManifest::parse(&text).map_err(AppError::Validation)?;
    let plugin = experiment.as_plugin_manifest();
    let runner_path = match &plugin.runner {
        Runner::Python { entry, .. } => root.join(entry),
        Runner::Executable { path, .. } => root.join(path),
    };
    let runner_path = fs::canonicalize(&runner_path)
        .map_err(|_| AppError::Validation("experiment runner entry is missing".to_string()))?;
    if !runner_path.starts_with(&root) || !runner_path.is_file() {
        return Err(AppError::Validation(
            "experiment runner entry escapes the project root".to_string(),
        ));
    }
    Ok(Some(LoadedExperiment {
        experiment,
        plugin,
        manifest_source: canonical,
        manifest_sha256,
    }))
}

fn config_view(loaded: &LoadedExperiment) -> ExperimentConfigView {
    let parameters = loaded
        .plugin
        .parameters
        .iter()
        .map(|(name, spec)| ExperimentParameterView {
            name: name.clone(),
            required: spec.is_required(),
            default: spec.default_value(),
            spec: spec.clone(),
        })
        .collect();
    ExperimentConfigView {
        experiment_id: loaded.experiment.id.clone(),
        experiment_name: loaded.experiment.name.clone(),
        runner_kind: loaded.experiment.runner_kind().to_string(),
        entry: loaded.experiment.entry().to_string(),
        timeout_seconds: loaded.experiment.runner.timeout_seconds(),
        parameters,
        outputs: loaded
            .experiment
            .outputs
            .iter()
            .map(|output| ExperimentOutputView {
                name: output.name.clone(),
                format: output.format.clone(),
            })
            .collect(),
    }
}

fn prepare_file_parameters(
    data_dir: &Path,
    manifest: &heron_domain::PluginManifest,
    parameters: &mut Map<String, Value>,
) -> Result<Vec<StagedFile>, AppError> {
    let store = data_dir.join("inputs");
    let mut staged = Vec::new();
    for (name, spec) in &manifest.parameters {
        let ParameterSpec::File(file_spec) = spec else {
            continue;
        };
        let Some(Value::String(value)) = parameters.get(name) else {
            continue;
        };
        let value = value.clone();
        let (sha, file_name) = value
            .split_once('/')
            .filter(|(sha, file_name)| {
                sha.len() == 64
                    && sha.chars().all(|c| c.is_ascii_hexdigit())
                    && !file_name.is_empty()
                    && Path::new(file_name).file_name() == Some(std::ffi::OsStr::new(file_name))
            })
            .ok_or_else(|| {
                AppError::Validation(format!("{name}: 文件参数必须是已选择的输入文件"))
            })?;
        let expected = file_spec
            .format
            .trim()
            .trim_start_matches('.')
            .to_ascii_lowercase();
        if Path::new(file_name)
            .extension()
            .and_then(|value| value.to_str())
            .map(|value| value.to_ascii_lowercase())
            != Some(expected)
        {
            return Err(AppError::Validation(format!(
                "{name}: 文件格式需要为 {}",
                file_spec.format
            )));
        }
        let canonical_store = fs::canonicalize(&store)
            .map_err(|_| AppError::Validation("输入文件目录不可用".to_string()))?;
        let source = store.join(&value);
        let canonical = source
            .canonicalize()
            .map_err(|_| AppError::Validation(format!("{name}: 输入文件不存在或已被删除")))?;
        if !canonical.starts_with(&canonical_store) || !canonical.is_file() {
            return Err(AppError::Validation(format!("{name}: 输入文件越界")));
        }
        let file = File::open(&canonical).map_err(|error| AppError::Io(error.to_string()))?;
        let metadata = file
            .metadata()
            .map_err(|error| AppError::Io(error.to_string()))?;
        if metadata.len() > MAX_INPUT_FILE_BYTES {
            return Err(AppError::Validation(format!(
                "{name}: 输入文件不得超过 50 MB"
            )));
        }
        let bytes = heron_exec::read_at_most(&file, MAX_INPUT_FILE_BYTES as usize)
            .map_err(|error| AppError::Io(error.to_string()))?;
        if bytes.len() as u64 > MAX_INPUT_FILE_BYTES {
            return Err(AppError::Validation(format!(
                "{name}: 输入文件不得超过 50 MB"
            )));
        }
        if bytes.len() as u64 != metadata.len() {
            return Err(AppError::Validation(format!(
                "{name}: 输入文件在读取时发生了变化"
            )));
        }
        if heron_store::sha256_hex(&bytes) != sha {
            return Err(AppError::Validation(format!("{name}: 输入文件哈希不匹配")));
        }
        let relative = format!("inputs/{name}-{file_name}");
        if !heron_domain::is_safe_relative(&relative) {
            return Err(AppError::Validation(format!("{name}: 输入文件路径不安全")));
        }
        let size = bytes.len() as u64;
        parameters.insert(name.clone(), Value::String(relative.clone()));
        staged.push(StagedFile {
            relative,
            bytes,
            sha256: sha.to_string(),
            size,
            parameter: name.clone(),
        });
    }
    Ok(staged)
}

fn store_selected_input(
    data_dir: &Path,
    sha256: &str,
    file_name: &str,
    bytes: &[u8],
) -> Result<(), AppError> {
    if sha256.len() != 64 || !sha256.chars().all(|value| value.is_ascii_hexdigit()) {
        return Err(AppError::Validation("输入文件哈希无效".to_string()));
    }
    if file_name.is_empty()
        || Path::new(file_name).file_name() != Some(std::ffi::OsStr::new(file_name))
    {
        return Err(AppError::Validation("输入文件名不安全".to_string()));
    }
    let inputs_root = data_dir.join("inputs");
    fs::create_dir_all(&inputs_root).map_err(|error| AppError::Io(error.to_string()))?;
    let digest_dir = inputs_root.join(sha256);
    match fs::symlink_metadata(&digest_dir) {
        Ok(metadata) => {
            if metadata.file_type().is_symlink() || !metadata.is_dir() {
                return Err(AppError::Validation("输入文件目录不安全".to_string()));
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            if let Err(error) = fs::create_dir(&digest_dir) {
                if error.kind() != std::io::ErrorKind::AlreadyExists {
                    return Err(AppError::Io(error.to_string()));
                }
                let metadata = fs::symlink_metadata(&digest_dir)
                    .map_err(|error| AppError::Io(error.to_string()))?;
                if metadata.file_type().is_symlink() || !metadata.is_dir() {
                    return Err(AppError::Validation("输入文件目录不安全".to_string()));
                }
            }
        }
        Err(error) => return Err(AppError::Io(error.to_string())),
    }
    let destination = digest_dir.join(file_name);
    if let Ok(metadata) = fs::symlink_metadata(&destination) {
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            return Err(AppError::Validation("输入文件目标不安全".to_string()));
        }
        if fs::read(&destination).is_ok_and(|existing| existing == bytes) {
            return Ok(());
        }
        fs::remove_file(&destination).map_err(|error| AppError::Io(error.to_string()))?;
    }
    let sequence = INPUT_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let temporary = digest_dir.join(format!(
        ".{file_name}.{}.{}.tmp",
        std::process::id(),
        sequence
    ));
    let write_result = (|| -> Result<(), AppError> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
            .map_err(|error| AppError::Io(error.to_string()))?;
        file.write_all(bytes)
            .map_err(|error| AppError::Io(error.to_string()))?;
        file.sync_all()
            .map_err(|error| AppError::Io(error.to_string()))?;
        drop(file);
        fs::rename(&temporary, &destination).map_err(|error| AppError::Io(error.to_string()))
    })();
    if write_result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    write_result
}

fn prepare_run_directory(data_dir: &Path, run_dir: &Path, run_id: &str) -> Result<(), AppError> {
    if run_id.is_empty()
        || !run_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
    {
        return Err(AppError::Validation("run id is not safe".into()));
    }
    let runs_root = data_dir.join("runs");
    fs::create_dir_all(&runs_root).map_err(|error| AppError::Io(error.to_string()))?;
    let canonical_root =
        fs::canonicalize(&runs_root).map_err(|error| AppError::Io(error.to_string()))?;
    if run_dir.exists() {
        return Err(AppError::Validation("run directory already exists".into()));
    }
    heron_exec::create_run_dir(run_dir).map_err(AppError::Validation)?;
    let canonical_run =
        fs::canonicalize(run_dir).map_err(|error| AppError::Io(error.to_string()))?;
    if !canonical_run.starts_with(&canonical_root) || !canonical_run.is_dir() {
        return Err(AppError::Validation(
            "run directory escapes data directory".into(),
        ));
    }
    Ok(())
}

fn write_new_file(path: &Path, bytes: &[u8]) -> Result<(), AppError> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| AppError::Io(error.to_string()))?;
    file.write_all(bytes)
        .and_then(|_| file.sync_data())
        .map_err(|error| AppError::Io(error.to_string()))
}

fn marker_directory(data_dir: &Path) -> PathBuf {
    data_dir.join("run-markers")
}

fn marker_path(data_dir: &Path, project_key: &str) -> PathBuf {
    marker_directory(data_dir).join(format!("{project_key}.json"))
}

fn receipt_path(data_dir: &Path, project_key: &str) -> PathBuf {
    marker_directory(data_dir).join(format!("{project_key}.cleaned.json"))
}

fn write_marker(
    data_dir: &Path,
    project_key: &str,
    run_id: &str,
    root_text: &str,
) -> Result<(), AppError> {
    let directory = marker_directory(data_dir);
    fs::create_dir_all(&directory).map_err(|error| AppError::Io(error.to_string()))?;
    let marker = serde_json::to_vec(&RunMarker {
        run_id: run_id.to_string(),
        project_root: root_text.to_string(),
    })
    .map_err(|error| AppError::Io(error.to_string()))?;
    write_new_file(&marker_path(data_dir, project_key), &marker)
}

fn read_marker(data_dir: &Path, project_key: &str) -> Result<RunMarker, String> {
    let path = marker_path(data_dir, project_key);
    let file = File::open(&path).map_err(|error| error.to_string())?;
    let metadata = file.metadata().map_err(|error| error.to_string())?;
    if metadata.len() > MAX_MARKER_BYTES {
        return Err("run marker exceeds 16 KiB".into());
    }
    let bytes = heron_exec::read_at_most(&file, MAX_MARKER_BYTES as usize)
        .map_err(|error| error.to_string())?;
    if bytes.len() as u64 > MAX_MARKER_BYTES {
        return Err("run marker exceeds 16 KiB".into());
    }
    let marker: RunMarker = serde_json::from_slice(&bytes).map_err(|error| error.to_string())?;
    if marker.run_id.trim().is_empty() {
        return Err("run marker has an empty run id".into());
    }
    Ok(marker)
}

fn read_receipt(data_dir: &Path, project_key: &str) -> Option<String> {
    let path = receipt_path(data_dir, project_key);
    let file = File::open(path).ok()?;
    let metadata = file.metadata().ok()?;
    if metadata.len() > MAX_MARKER_BYTES {
        return None;
    }
    let bytes = heron_exec::read_at_most(&file, MAX_MARKER_BYTES as usize).ok()?;
    let value: Value = serde_json::from_slice(&bytes).ok()?;
    value.get("run_id")?.as_str().map(str::to_string)
}

fn remove_marker_if_matches(
    data_dir: &Path,
    project_key: &str,
    run_id: &str,
) -> Result<(), String> {
    if let Ok(marker) = read_marker(data_dir, project_key) {
        if marker.run_id == run_id {
            fs::remove_file(marker_path(data_dir, project_key)).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

fn release_cleanup_marker(data_dir: &Path, project_key: &str, run_id: &str) {
    let directory = marker_directory(data_dir);
    if fs::create_dir_all(&directory).is_err() {
        return;
    }
    let receipt = receipt_path(data_dir, project_key);
    let payload = match serde_json::to_vec(&json!({ "run_id": run_id })) {
        Ok(payload) => payload,
        Err(_) => return,
    };
    if fs::write(&receipt, payload).is_err() {
        return;
    }
    if remove_marker_if_matches(data_dir, project_key, run_id).is_ok() {
        let _ = fs::remove_file(&receipt);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CleanupMarkerOutcome {
    Keep,
    Remove,
    Confirm,
}

fn finish_experiment_run(
    database: &Database,
    data_dir: &Path,
    project_key: &str,
    root_text: &str,
    run_id: &str,
    finish: &RunFinish,
    marker_outcome: CleanupMarkerOutcome,
) -> Result<RunRecord, RunLifecycleError> {
    let result = database.finish_project_run(run_id, root_text, finish);
    if result.is_ok() {
        match marker_outcome {
            CleanupMarkerOutcome::Keep => {}
            CleanupMarkerOutcome::Remove => {
                let _ = remove_marker_if_matches(data_dir, project_key, run_id);
            }
            CleanupMarkerOutcome::Confirm => {
                release_cleanup_marker(data_dir, project_key, run_id);
            }
        }
    }
    result
}

fn next_run_id() -> String {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or_default();
    format!(
        "project-{}-{:04}-{}",
        millis,
        std::process::id() % 10_000,
        RUN_SEQUENCE.fetch_add(1, Ordering::Relaxed)
    )
}

fn checked_run_file(run_dir: &Path, relative: &str) -> Result<PathBuf, AppError> {
    if !heron_domain::is_safe_relative(relative) {
        return Err(AppError::Validation("run file path is not safe".into()));
    }
    let path = run_dir.join(relative);
    let metadata = match fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(path),
        Err(error) => return Err(AppError::Io(error.to_string())),
    };
    if is_link_or_reparse(&metadata) {
        return Err(AppError::Validation("run file must not be a link".into()));
    }
    let canonical = fs::canonicalize(&path).map_err(|error| AppError::Io(error.to_string()))?;
    if !canonical.starts_with(run_dir) {
        return Err(AppError::Validation(
            "run file escapes the run directory".into(),
        ));
    }
    Ok(canonical)
}

fn read_log_tail(path: &Path) -> Result<String, AppError> {
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(String::new()),
        Err(error) => return Err(AppError::Io(error.to_string())),
    };
    let length = file
        .metadata()
        .map_err(|error| AppError::Io(error.to_string()))?
        .len();
    let start = length.saturating_sub(MAX_LOG_BYTES as u64);
    file.seek(SeekFrom::Start(start))
        .map_err(|error| AppError::Io(error.to_string()))?;
    let bytes = heron_exec::read_at_most(&mut file, MAX_LOG_BYTES)
        .map_err(|error| AppError::Io(error.to_string()))?;
    let first = bytes
        .iter()
        .position(|byte| (byte & 0xc0) != 0x80)
        .unwrap_or(bytes.len());
    let text = String::from_utf8_lossy(&bytes[first..]);
    if text.len() <= MAX_LOG_BYTES {
        return Ok(text.into_owned());
    }
    let mut boundary = text.len() - MAX_LOG_BYTES;
    while !text.is_char_boundary(boundary) {
        boundary += 1;
    }
    Ok(text[boundary..].to_string())
}

fn run_view(run: RunRecord) -> ExperimentRunView {
    ExperimentRunView {
        id: run.id,
        plugin_id: run.plugin_id,
        plugin_version: run.plugin_version,
        revision: run.revision,
        revision_kind: run.revision_kind,
        dirty: run.dirty,
        parameters: serde_json::from_str(&run.parameters).unwrap_or(Value::Null),
        input_hash: run.input_hash,
        environment: serde_json::from_str(&run.environment)
            .unwrap_or(Value::String(run.environment)),
        status: run.status,
        validation_status: run.validation_status,
        exit_code: run.exit_code,
        error: run.error,
        failure: run
            .failure_json
            .as_deref()
            .and_then(|text| serde_json::from_str(text).ok()),
        run_dir: run.run_dir,
        created_at: run.created_at,
        started_at: run.started_at,
        finished_at: run.finished_at,
    }
}

fn event_view(event: EventLine) -> ExperimentEventView {
    ExperimentEventView {
        seq: event.seq,
        ts: event.ts,
        event_type: event.event_type,
        progress: event.progress,
        message: event.message,
    }
}

fn is_link_or_reparse(metadata: &fs::Metadata) -> bool {
    if metadata.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    {
        false
    }
}

fn db_error(error: String) -> AppError {
    AppError::Workspace(WorkspaceError::Database(error))
}

fn lifecycle_error(error: RunLifecycleError) -> AppError {
    match error {
        RunLifecycleError::Database(message) => db_error(message),
        other => AppError::Validation(other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_data_dir(label: &str) -> PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "heron-app-exp-{label}-{}-{stamp}",
            std::process::id()
        ));
        fs::create_dir_all(&path).unwrap();
        path
    }

    fn seed_run(data_dir: &Path, root: &Path, run_id: &str) -> Database {
        let database = Database::open(data_dir.join("heron.db")).unwrap();
        let root_text = root.to_string_lossy().to_string();
        database
            .claim_project_run(&NewRun {
                id: run_id.to_string(),
                plugin_id: "project-test".into(),
                plugin_version: "0.1.0".into(),
                revision: "rev".into(),
                revision_kind: "content_hash".into(),
                dirty: false,
                parameters: "{}".into(),
                input_hash: "hash".into(),
                environment: "{}".into(),
                run_dir: data_dir.join("runs").join(run_id).display().to_string(),
                project_root: Some(root_text),
                experiment_id: Some("test".into()),
            })
            .unwrap();
        database
    }

    #[test]
    fn recovery_interrupts_queued_run_and_clears_matching_marker() {
        let base = temp_data_dir("queued");
        let project = base.join("project");
        let data = base.join("data");
        fs::create_dir_all(&project).unwrap();
        fs::create_dir_all(&data).unwrap();
        let root = fs::canonicalize(&project).unwrap();
        let key = heron_store::sha256_hex(root.to_string_lossy().as_bytes());
        let db = seed_run(&data, &root, "project-queued");
        write_marker(&data, &key, "project-queued", &root.to_string_lossy()).unwrap();
        recover_project_runs(&db, &root, &data, &key).unwrap();
        assert!(db
            .active_project_run(&root.to_string_lossy())
            .unwrap()
            .is_none());
        assert!(!marker_path(&data, &key).exists());
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn recovery_blocks_unconfirmed_running_marker_without_receipt() {
        let base = temp_data_dir("blocked");
        let project = base.join("project");
        let data = base.join("data");
        fs::create_dir_all(&project).unwrap();
        fs::create_dir_all(&data).unwrap();
        let root = fs::canonicalize(&project).unwrap();
        let key = heron_store::sha256_hex(root.to_string_lossy().as_bytes());
        let db = seed_run(&data, &root, "project-running");
        db.mark_project_running("project-running", &root.to_string_lossy())
            .unwrap();
        write_marker(&data, &key, "project-running", &root.to_string_lossy()).unwrap();
        let error = recover_project_runs(&db, &root, &data, &key).unwrap_err();
        assert!(error.to_string().contains("进程清理尚未确认"));
        assert!(marker_path(&data, &key).exists());
        assert!(db
            .active_project_run(&root.to_string_lossy())
            .unwrap()
            .is_some());
        fs::write(
            receipt_path(&data, &key),
            serde_json::to_vec(&json!({ "run_id": "project-running" })).unwrap(),
        )
        .unwrap();
        recover_project_runs(&db, &root, &data, &key).unwrap();
        assert!(db
            .active_project_run(&root.to_string_lossy())
            .unwrap()
            .is_none());
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn recovery_accepts_explicit_marker_removal_as_cleanup_confirmation() {
        let base = temp_data_dir("manual-confirm");
        let project = base.join("project");
        let data = base.join("data");
        fs::create_dir_all(&project).unwrap();
        fs::create_dir_all(&data).unwrap();
        let root = fs::canonicalize(&project).unwrap();
        let key = heron_store::sha256_hex(root.to_string_lossy().as_bytes());
        let db = seed_run(&data, &root, "project-abandoned");
        db.mark_project_running("project-abandoned", &root.to_string_lossy())
            .unwrap();
        write_marker(&data, &key, "project-abandoned", &root.to_string_lossy()).unwrap();
        let error = recover_project_runs(&db, &root, &data, &key).unwrap_err();
        assert!(error.to_string().contains("进程清理尚未确认"));
        fs::remove_file(marker_path(&data, &key)).unwrap();
        recover_project_runs(&db, &root, &data, &key).unwrap();
        assert!(db
            .active_project_run(&root.to_string_lossy())
            .unwrap()
            .is_none());
        assert!(!marker_path(&data, &key).exists());
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn close_is_blocked_until_pending_cleanup_marker_is_resolved() {
        let base = temp_data_dir("close-marker");
        let project = base.join("project");
        let data = base.join("data");
        fs::create_dir_all(&project).unwrap();
        fs::create_dir_all(&data).unwrap();
        let root = fs::canonicalize(&project).unwrap();
        let root_text = root.to_string_lossy().to_string();
        let key = heron_store::sha256_hex(root_text.as_bytes());
        let db = seed_run(&data, &root, "project-close-marker");
        let context = ExperimentContext::new(root, data.clone(), db.clone(), key.clone(), 1);
        write_marker(&data, &key, "project-close-marker", &root_text).unwrap();
        let error = context.ensure_can_close().unwrap_err().to_string();
        assert!(error.contains("清理尚未确认"), "{error}");
        remove_marker_if_matches(&data, &key, "project-close-marker").unwrap();
        context.ensure_can_close().unwrap();
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn shutdown_keeps_active_run_waitable_and_stops_on_marker_only() {
        let base = temp_data_dir("close-waitability");
        let project = base.join("project");
        let data = base.join("data");
        fs::create_dir_all(&project).unwrap();
        fs::create_dir_all(&data).unwrap();
        let root = fs::canonicalize(&project).unwrap();
        let root_text = root.to_string_lossy().to_string();
        let key = heron_store::sha256_hex(root_text.as_bytes());
        let db = Database::open(data.join("heron.db")).unwrap();
        let context = ExperimentContext::new(root, data.clone(), db, key.clone(), 1);
        let reservation = context.lifecycle.reserve_start().unwrap();
        assert!(context.has_active_run());
        context.shutdown();
        assert!(context.has_active_run());
        assert!(context.ensure_can_close().is_err());
        drop(reservation);
        assert!(!context.has_active_run());
        context.ensure_can_close().unwrap();

        write_marker(&data, &key, "project-marker-only", &root_text).unwrap();
        assert!(!context.has_active_run());
        assert!(context.cleanup_pending());
        assert!(context.ensure_can_close().is_err());
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn failed_terminal_persistence_keeps_cleanup_marker_and_blocks_recovery() {
        let base = temp_data_dir("finish-failure");
        let project = base.join("project");
        let data = base.join("data");
        fs::create_dir_all(&project).unwrap();
        fs::create_dir_all(&data).unwrap();
        let root = fs::canonicalize(&project).unwrap();
        let root_text = root.to_string_lossy().to_string();
        let key = heron_store::sha256_hex(root_text.as_bytes());
        let db = seed_run(&data, &root, "project-finish-failure");
        db.mark_project_running("project-finish-failure", &root_text)
            .unwrap();
        write_marker(&data, &key, "project-finish-failure", &root_text).unwrap();

        let invalid = RunFinish {
            status: "running".to_string(),
            exit_code: None,
            error: None,
            failure_json: None,
            validation_status: "not_run".to_string(),
            artifacts: Vec::new(),
        };
        assert!(finish_experiment_run(
            &db,
            &data,
            &key,
            &root_text,
            "project-finish-failure",
            &invalid,
            CleanupMarkerOutcome::Confirm,
        )
        .is_err());
        assert!(marker_path(&data, &key).exists());
        assert!(!receipt_path(&data, &key).exists());
        assert!(db.active_project_run(&root_text).unwrap().is_some());
        let error = recover_project_runs(&db, &root, &data, &key).unwrap_err();
        assert!(error.to_string().contains("进程清理尚未确认"));

        let valid = RunFinish {
            status: "succeeded".to_string(),
            ..invalid
        };
        finish_experiment_run(
            &db,
            &data,
            &key,
            &root_text,
            "project-finish-failure",
            &valid,
            CleanupMarkerOutcome::Confirm,
        )
        .unwrap();
        assert!(!marker_path(&data, &key).exists());
        assert!(!receipt_path(&data, &key).exists());
        assert!(db.active_project_run(&root_text).unwrap().is_none());
        let _ = fs::remove_dir_all(base);
    }
}
