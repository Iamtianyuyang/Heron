use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::sleep;
use std::time::{Duration, Instant};

use heron_domain::manifest::{PluginManifest, Runner};
use heron_domain::protocol::{EventLine, ResultManifest, RunConfig};
use sha2::{Digest, Sha256};

const POLL_INTERVAL: Duration = Duration::from_millis(50);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunStatus {
    Queued,
    Running,
    Succeeded,
    Failed(String),
    Canceled,
    Interrupted,
}

#[derive(Debug, Clone)]
pub struct ArtifactInfo {
    pub name: String,
    pub path: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Debug, Clone)]
pub struct RunOutcome {
    pub status: RunStatus,
    pub exit_code: Option<i32>,
    pub metrics: serde_json::Map<String, serde_json::Value>,
    pub artifacts: Vec<ArtifactInfo>,
}

pub struct RunRequest<'a> {
    pub manifest: &'a PluginManifest,
    pub config: RunConfig,
    pub plugin_root: PathBuf,
    pub output_dir: PathBuf,
    pub python: Option<PathBuf>,
    pub cancel: Arc<AtomicBool>,
}

pub fn execute(request: RunRequest<'_>) -> RunOutcome {
    match run(request) {
        Ok(outcome) => outcome,
        Err(error) => RunOutcome {
            status: RunStatus::Failed(error),
            exit_code: None,
            metrics: Default::default(),
            artifacts: Vec::new(),
        },
    }
}

fn run(request: RunRequest<'_>) -> Result<RunOutcome, String> {
    fs::create_dir_all(&request.output_dir).map_err(|error| error.to_string())?;
    let config_path = request.output_dir.join("run.json");
    fs::write(
        &config_path,
        serde_json::to_vec_pretty(&request.config).map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())?;

    let (mut command, _cwd) = runner_command(
        &request.manifest.runner,
        &request.plugin_root,
        &config_path,
        &request.output_dir,
        request.python.as_deref(),
    )?;
    let stdout = File::create(request.output_dir.join("stdout.log")).map_err(|e| e.to_string())?;
    let stderr = File::create(request.output_dir.join("stderr.log")).map_err(|e| e.to_string())?;
    command
        .current_dir(&request.plugin_root)
        .stdout(Stdio::from(stdout))
        .stderr(Stdio::from(stderr));

    let mut child = command
        .spawn()
        .map_err(|error| format!("cannot start runner: {error}"))?;
    let timeout = Duration::from_secs(request.manifest.runner.timeout_seconds());
    let deadline = Instant::now() + timeout;

    let status = loop {
        if request.cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            return Ok(outcome(RunStatus::Canceled, None));
        }
        if let Some(status) = child.try_wait().map_err(|error| error.to_string())? {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Ok(outcome(
                RunStatus::Failed(format!("timed out after {} seconds", timeout.as_secs())),
                None,
            ));
        }
        sleep(POLL_INTERVAL);
    };

    let exit_code = status.code();
    if !status.success() {
        let stderr = read_tail(&request.output_dir.join("stderr.log"), 2000);
        let message = if stderr.is_empty() {
            format!("runner exited with status {exit_code:?}")
        } else {
            format!("runner exited with status {exit_code:?}: {stderr}")
        };
        return Ok(RunOutcome {
            status: RunStatus::Failed(message),
            exit_code,
            ..empty_outcome()
        });
    }

    verify_results(request.manifest, &request.output_dir, exit_code)
}

fn verify_results(
    manifest: &PluginManifest,
    output_dir: &Path,
    exit_code: Option<i32>,
) -> Result<RunOutcome, String> {
    let result_text = fs::read_to_string(output_dir.join("result.json"))
        .map_err(|_| "result.json is missing".to_string())?;
    let result: ResultManifest = serde_json::from_str(&result_text)
        .map_err(|error| format!("invalid result.json: {error}"))?;
    let issues = result.validate_outputs(&manifest.outputs);
    if !issues.is_empty() {
        return Ok(RunOutcome {
            status: RunStatus::Failed(
                issues
                    .iter()
                    .map(|issue| format!("{}: {}", issue.field, issue.message))
                    .collect::<Vec<_>>()
                    .join("; "),
            ),
            exit_code,
            metrics: result.metrics,
            artifacts: Vec::new(),
        });
    }

    let root = output_dir
        .canonicalize()
        .map_err(|error| format!("cannot resolve output directory: {error}"))?;
    let mut artifacts = Vec::new();
    for reference in &result.artifacts {
        let canonical = output_dir
            .join(&reference.path)
            .canonicalize()
            .map_err(|_| format!("artifact `{}` is missing", reference.name))?;
        if !canonical.starts_with(&root) || !canonical.is_file() {
            return Ok(RunOutcome {
                status: RunStatus::Failed(format!(
                    "artifact `{}` escapes the run directory",
                    reference.name
                )),
                exit_code,
                metrics: result.metrics,
                artifacts: Vec::new(),
            });
        }
        let metadata = fs::metadata(&canonical).map_err(|error| error.to_string())?;
        artifacts.push(ArtifactInfo {
            name: reference.name.clone(),
            path: reference.path.clone(),
            size: metadata.len(),
            sha256: hash_file(&canonical)?,
        });
    }
    Ok(RunOutcome {
        status: RunStatus::Succeeded,
        exit_code,
        metrics: result.metrics,
        artifacts,
    })
}

pub fn tail_events(output_dir: &Path, after: u64) -> Result<Vec<EventLine>, String> {
    let path = output_dir.join("events.jsonl");
    if !path.is_file() {
        return Ok(Vec::new());
    }
    let text = fs::read_to_string(path).map_err(|error| error.to_string())?;
    let lines: Vec<&str> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    let mut events = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        match serde_json::from_str::<EventLine>(line) {
            Ok(event) => events.push(event),
            Err(_) if index + 1 == lines.len() => break,
            Err(error) => return Err(format!("invalid event line {}: {error}", index + 1)),
        }
    }
    heron_domain::validate_event_sequence(&events)?;
    Ok(events
        .into_iter()
        .filter(|event| event.seq > after)
        .collect())
}

pub fn read_events(output_dir: &Path, after: u64) -> Result<Vec<EventLine>, String> {
    let path = output_dir.join("events.jsonl");
    if !path.is_file() {
        return Ok(Vec::new());
    }
    let text = fs::read_to_string(path).map_err(|error| error.to_string())?;
    let mut events = Vec::new();
    for (index, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let event: EventLine = serde_json::from_str(line)
            .map_err(|error| format!("invalid event line {}: {error}", index + 1))?;
        events.push(event);
    }
    heron_domain::validate_event_sequence(&events)?;
    Ok(events
        .into_iter()
        .filter(|event| event.seq > after)
        .collect())
}

fn runner_command(
    runner: &Runner,
    plugin_root: &Path,
    config: &Path,
    output: &Path,
    python: Option<&Path>,
) -> Result<(Command, PathBuf), String> {
    match runner {
        Runner::Python { entry, .. } => {
            let program = python.unwrap_or(Path::new("python"));
            let mut command = Command::new(program);
            command
                .arg(plugin_root.join(entry))
                .arg("--config")
                .arg(config)
                .arg("--output")
                .arg(output);
            Ok((command, plugin_root.to_path_buf()))
        }
        Runner::Executable { path, args, .. } => {
            let program = plugin_root.join(path);
            if !program.is_file() {
                return Err(format!("runner executable `{path}` is missing"));
            }
            let mut command = Command::new(program);
            for argument in args {
                command.arg(
                    argument
                        .replace("{config}", &config.display().to_string())
                        .replace("{output}", &output.display().to_string())
                        .replace("{plugin_root}", &plugin_root.display().to_string()),
                );
            }
            Ok((command, plugin_root.to_path_buf()))
        }
    }
}

fn read_tail(path: &Path, limit: usize) -> String {
    let Ok(text) = fs::read_to_string(path) else {
        return String::new();
    };
    let trimmed = text.trim();
    if trimmed.len() <= limit {
        trimmed.to_string()
    } else {
        trimmed[trimmed.len() - limit..].to_string()
    }
}

fn hash_file(path: &Path) -> Result<String, String> {
    let mut file = File::open(path).map_err(|error| error.to_string())?;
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

fn outcome(status: RunStatus, exit_code: Option<i32>) -> RunOutcome {
    RunOutcome {
        status,
        exit_code,
        ..empty_outcome()
    }
}

fn empty_outcome() -> RunOutcome {
    RunOutcome {
        status: RunStatus::Running,
        exit_code: None,
        metrics: Default::default(),
        artifacts: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;

    const FAKE: &str = include_str!("../tests/fixtures/fake_runner.py");

    fn python() -> PathBuf {
        let output = Command::new("uv")
            .args(["python", "find"])
            .output()
            .expect("uv is required to run execution tests");
        assert!(output.status.success(), "uv python find failed");
        PathBuf::from(String::from_utf8(output.stdout).unwrap().trim())
    }

    fn manifest(timeout_seconds: u64) -> PluginManifest {
        serde_norway::from_str(&format!(
            r#"
schema_version: "0.1"
id: test.exec
name: Exec Test
version: "0.0.1"
science:
  theory: theory.md
runner:
  kind: python
  entry: fake_runner.py
  timeout_seconds: {timeout_seconds}
  dependencies: []
outputs:
  - {{ name: preview, format: json }}
"#
        ))
        .unwrap()
    }

    fn request<'a>(
        manifest: &'a PluginManifest,
        root: &Path,
        output: &Path,
        mode: &str,
        cancel: Arc<AtomicBool>,
    ) -> RunRequest<'a> {
        RunRequest {
            manifest,
            config: serde_json::from_value(serde_json::json!({
                "schema_version": "0.1",
                "parameters": {"mode": mode}
            }))
            .unwrap(),
            plugin_root: root.to_path_buf(),
            output_dir: output.to_path_buf(),
            python: Some(python()),
            cancel,
        }
    }

    fn fixture_root() -> tempfile::TempDir {
        let directory = tempfile::tempdir().unwrap();
        fs::write(directory.path().join("fake_runner.py"), FAKE).unwrap();
        directory
    }

    #[test]
    fn succeeds_and_verifies_artifacts() {
        let root = fixture_root();
        let output = tempfile::tempdir().unwrap();
        let outcome = execute(request(
            &manifest(30),
            root.path(),
            output.path(),
            "ok",
            Arc::new(AtomicBool::new(false)),
        ));
        assert_eq!(outcome.status, RunStatus::Succeeded, "{:?}", outcome);
        assert_eq!(outcome.exit_code, Some(0));
        assert_eq!(outcome.metrics["ok"], 1);
        assert_eq!(outcome.artifacts.len(), 1);
        assert_eq!(outcome.artifacts[0].sha256.len(), 64);
        assert_eq!(read_events(output.path(), u64::MAX).unwrap().len(), 0);
        let events = read_events(output.path(), 1).unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].seq, 2);
        let all = read_events(output.path(), 0).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].seq, 1);
    }

    #[test]
    fn fails_when_artifact_is_missing() {
        let root = fixture_root();
        let output = tempfile::tempdir().unwrap();
        let outcome = execute(request(
            &manifest(30),
            root.path(),
            output.path(),
            "missing",
            Arc::new(AtomicBool::new(false)),
        ));
        assert!(matches!(outcome.status, RunStatus::Failed(_)));
    }

    #[test]
    fn fails_on_nonzero_exit() {
        let root = fixture_root();
        let output = tempfile::tempdir().unwrap();
        let outcome = execute(request(
            &manifest(30),
            root.path(),
            output.path(),
            "fail",
            Arc::new(AtomicBool::new(false)),
        ));
        assert!(matches!(outcome.status, RunStatus::Failed(_)));
        assert_eq!(outcome.exit_code, Some(2));
    }

    #[test]
    fn cancels_running_process() {
        let root = fixture_root();
        let output = tempfile::tempdir().unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        std::thread::spawn(move || {
            sleep(Duration::from_millis(400));
            flag.store(true, Ordering::Relaxed);
        });
        let started = Instant::now();
        let outcome = execute(request(
            &manifest(30),
            root.path(),
            output.path(),
            "sleep",
            cancel,
        ));
        assert_eq!(outcome.status, RunStatus::Canceled);
        assert!(started.elapsed() < Duration::from_secs(8));
    }

    #[test]
    fn times_out_slow_process() {
        let root = fixture_root();
        let output = tempfile::tempdir().unwrap();
        let started = Instant::now();
        let outcome = execute(request(
            &manifest(1),
            root.path(),
            output.path(),
            "sleep",
            Arc::new(AtomicBool::new(false)),
        ));
        assert!(matches!(outcome.status, RunStatus::Failed(_)));
        assert!(started.elapsed() < Duration::from_secs(8));
    }
}
