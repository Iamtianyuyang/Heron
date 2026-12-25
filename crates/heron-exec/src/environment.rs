use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use heron_domain::{PluginManifest, ProjectExperimentManifest, Runner};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const MINIMUM_PYTHON: &str = "3.9";
pub const MAX_MANIFEST_BYTES: usize = 256 * 1024;
pub const MAX_PROBE_TIMEOUT: Duration = Duration::from_secs(60);

const PROBE_OUTPUT_LIMIT: usize = 8 * 1024;
const PROBE_CLEANUP_GRACE: Duration = Duration::from_secs(2);
const PROBE_READER_GRACE: Duration = Duration::from_secs(2);
const PROBE_POLL_INTERVAL: Duration = Duration::from_millis(20);
const PROBE_SCRIPT: &str = r#"import importlib.util,json,platform,sys
r={'version':platform.python_version(),'implementation':platform.python_implementation(),'dependencies':{}}
for n in sys.argv[1:]:
 try:r['dependencies'][n]=importlib.util.find_spec(n) is not None
 except Exception:r['dependencies'][n]=False
print('HERON_PROBE_BEGIN');print(json.dumps(r));print('HERON_PROBE_END')
"#;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PythonSource {
    Stored,
    Environment,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PythonSetting {
    pub path: Option<PathBuf>,
    pub source: Option<PythonSource>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InterpreterSource {
    Stored,
    Environment,
    Candidate,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InterpreterView {
    pub path: String,
    pub source: InterpreterSource,
    pub version: Option<String>,
    pub implementation: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DependencyStatusView {
    pub name: String,
    pub present: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnvironmentFailureView {
    pub code: String,
    pub message: String,
    pub hint: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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

#[derive(Debug)]
struct ProbeReport {
    version: String,
    implementation: String,
    dependencies: Vec<(String, bool)>,
}

#[derive(Debug)]
enum ProbeError {
    Spawn(String),
    Timeout,
    InvalidOutput(String),
    Cleanup(String),
}

pub fn find_python_on_path() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("HERON_PYTHON") {
        return Some(PathBuf::from(path));
    }
    std::env::var_os("PATH").and_then(|value| find_python_in_path(&value))
}

fn find_python_in_path(value: &OsStr) -> Option<PathBuf> {
    let names: &[&str] = if cfg!(windows) {
        &["python.exe", "python3.exe"]
    } else {
        &["python3", "python"]
    };
    for directory in std::env::split_paths(value).filter(|path| path.is_absolute()) {
        for name in names {
            let candidate = directory.join(name);
            if is_executable_file(&candidate) {
                return Some(candidate);
            }
        }
    }
    None
}

#[cfg(unix)]
fn is_executable_file(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path)
        .is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_executable_file(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|metadata| metadata.is_file())
}

pub fn evaluate(
    root: &Path,
    python: Option<&Path>,
    timeout: Duration,
) -> Result<ExperimentEnvironmentView, String> {
    let setting = PythonSetting {
        path: python.map(Path::to_path_buf),
        source: python.map(|_| PythonSource::Stored),
    };
    evaluate_with_setting(root, &setting, None, timeout)
}

pub fn evaluate_with_setting(
    root: &Path,
    setting: &PythonSetting,
    candidate: Option<&Path>,
    timeout: Duration,
) -> Result<ExperimentEnvironmentView, String> {
    let (text, experiment) = load_experiment(root)?;
    let plugin = experiment.as_plugin_manifest();
    let (source, selected) = select_interpreter(setting, candidate);
    let mut result = view(&plugin, source, selected.clone());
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
    let dependencies = match &plugin.runner {
        Runner::Python { dependencies, .. } => dependencies.clone(),
        Runner::Executable { .. } => Vec::new(),
    };
    let args: Vec<&str> = dependencies.iter().map(String::as_str).collect();
    result.state = EnvironmentState::NotRunnable;
    let stdout = match bounded_probe(&python, &args, timeout) {
        Ok(stdout) => stdout,
        Err(error) => {
            apply_probe_error(&mut result, error);
            return Ok(result);
        }
    };
    let report = match parse_report(&stdout) {
        Ok(report) => report,
        Err(error) => {
            result.state = EnvironmentState::CheckFailed;
            result.failure = Some(EnvironmentFailureView {
                code: "probe_invalid".into(),
                message: error,
                hint: None,
            });
            return Ok(result);
        }
    };
    finalize_report(&mut result, &report, &python, source, &text, &dependencies);
    Ok(result)
}

fn select_interpreter(
    setting: &PythonSetting,
    candidate: Option<&Path>,
) -> (InterpreterSource, Option<PathBuf>) {
    if let Some(path) = candidate {
        return (InterpreterSource::Candidate, Some(path.to_path_buf()));
    }
    match (&setting.path, setting.source) {
        (Some(path), Some(PythonSource::Environment)) => {
            (InterpreterSource::Environment, Some(path.clone()))
        }
        (Some(path), _) => (InterpreterSource::Stored, Some(path.clone())),
        (None, _) => (InterpreterSource::Stored, None),
    }
}

fn finalize_report(
    result: &mut ExperimentEnvironmentView,
    report: &ProbeReport,
    python: &Path,
    source: InterpreterSource,
    manifest_text: &str,
    dependencies: &[String],
) {
    if !apply_report_version(result, &report.version) {
        return;
    }
    result.interpreter = Some(InterpreterView {
        path: python.display().to_string(),
        source,
        version: Some(report.version.clone()),
        implementation: Some(report.implementation.clone()),
    });
    for dependency in &mut result.required_dependencies {
        dependency.present = report
            .dependencies
            .iter()
            .find(|(name, _)| name == &dependency.name)
            .map(|(_, present)| *present);
    }
    result.missing_dependencies = result
        .required_dependencies
        .iter()
        .filter(|dependency| dependency.present == Some(false))
        .map(|dependency| dependency.name.clone())
        .collect();
    result.checked_at = now_ms();
    result.fingerprint = sha256_hex(
        format!(
            "{}|{}|{}",
            python.display(),
            manifest_text,
            dependencies.join(",")
        )
        .as_bytes(),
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
}

fn load_experiment(root: &Path) -> Result<(String, ProjectExperimentManifest), String> {
    let root =
        fs::canonicalize(root).map_err(|error| format!("cannot resolve project root: {error}"))?;
    if !root.is_dir() {
        return Err("project root is not a directory".into());
    }
    let mut path = root.clone();
    for component in ["experiments", "experiment.yaml"] {
        path.push(component);
        let metadata = fs::symlink_metadata(&path)
            .map_err(|error| format!("cannot inspect experiments/experiment.yaml: {error}"))?;
        if is_link_or_reparse(&metadata) {
            return Err("experiments/experiment.yaml escapes the project root".into());
        }
    }
    let metadata = fs::symlink_metadata(&path)
        .map_err(|error| format!("cannot inspect experiments/experiment.yaml: {error}"))?;
    if !metadata.is_file() {
        return Err("experiments/experiment.yaml is not a regular file".into());
    }
    if metadata.len() > MAX_MANIFEST_BYTES as u64 {
        return Err("experiments/experiment.yaml exceeds 256 KiB".into());
    }
    let canonical = fs::canonicalize(&path)
        .map_err(|error| format!("cannot resolve experiments/experiment.yaml: {error}"))?;
    if !canonical.starts_with(&root) {
        return Err("experiments/experiment.yaml escapes the project root".into());
    }
    let mut file = File::open(&canonical)
        .map_err(|error| format!("cannot open experiments/experiment.yaml: {error}"))?;
    let opened = file
        .metadata()
        .map_err(|error| format!("cannot inspect experiments/experiment.yaml: {error}"))?;
    if !opened.is_file() {
        return Err("experiments/experiment.yaml is not a regular file".into());
    }
    if opened.len() > MAX_MANIFEST_BYTES as u64 {
        return Err("experiments/experiment.yaml exceeds 256 KiB".into());
    }
    let bytes = crate::read_at_most(&mut file, MAX_MANIFEST_BYTES)
        .map_err(|error| format!("cannot read experiments/experiment.yaml: {error}"))?;
    if bytes.len() > MAX_MANIFEST_BYTES {
        return Err("experiments/experiment.yaml exceeds 256 KiB".into());
    }
    let text = String::from_utf8(bytes)
        .map_err(|_| "experiments/experiment.yaml is not valid UTF-8".to_string())?;
    let manifest = ProjectExperimentManifest::parse(&text)?;
    Ok((text, manifest))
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
        .map(|index| begin + index)
        .ok_or_else(|| "检查返回了无法识别的结果".to_string())?;
    let body = stdout[begin + "HERON_PROBE_BEGIN".len()..end].trim();
    let value: serde_json::Value =
        serde_json::from_str(body).map_err(|_| "检查返回了无法识别的结果".to_string())?;
    let version = value
        .get("version")
        .and_then(|value| value.as_str())
        .ok_or_else(|| "检查返回了无法识别的结果".to_string())?
        .to_string();
    let implementation = value
        .get("implementation")
        .and_then(|value| value.as_str())
        .unwrap_or("Python")
        .to_string();
    let mut dependencies = Vec::new();
    if let Some(map) = value
        .get("dependencies")
        .and_then(|value| value.as_object())
    {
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

fn apply_probe_error(result: &mut ExperimentEnvironmentView, error: ProbeError) {
    result.state = EnvironmentState::CheckFailed;
    match error {
        ProbeError::Spawn(error) => {
            result.state = EnvironmentState::NotRunnable;
            result.failure = Some(EnvironmentFailureView {
                code: "spawn_failed".into(),
                message: error.chars().take(512).collect(),
                hint: spawn_failure_hint(&error),
            });
        }
        ProbeError::Timeout => {
            result.failure = Some(EnvironmentFailureView {
                code: "timeout".into(),
                message: "检查超时（10 秒）".into(),
                hint: None,
            });
        }
        ProbeError::Cleanup(error) => {
            result.failure = Some(EnvironmentFailureView {
                code: "internal".into(),
                message: error.chars().take(512).collect(),
                hint: None,
            });
        }
        ProbeError::InvalidOutput(error) => {
            result.failure = Some(EnvironmentFailureView {
                code: "probe_invalid".into(),
                message: bounded_probe_message(&error),
                hint: None,
            });
        }
    }
}

fn spawn_failure_hint(error: &str) -> Option<String> {
    if error.contains("os error 1920") {
        Some("windows_app_alias".to_string())
    } else {
        None
    }
}

fn bounded_probe_message(value: &str) -> String {
    value
        .lines()
        .next()
        .unwrap_or(value)
        .chars()
        .take(256)
        .collect()
}

fn apply_report_version(result: &mut ExperimentEnvironmentView, version: &str) -> bool {
    if version_well_formed(version) {
        return true;
    }
    result.state = EnvironmentState::CheckFailed;
    result.failure = Some(EnvironmentFailureView {
        code: "probe_invalid".into(),
        message: "检查返回了无法识别的版本".into(),
        hint: None,
    });
    false
}

fn version_well_formed(version: &str) -> bool {
    let parts: Vec<_> = version.split('.').collect();
    parts.len() >= 2 && parts.iter().take(2).all(|part| part.parse::<u32>().is_ok())
}

fn version_supported(version: &str) -> bool {
    let mut parts = version
        .split('.')
        .filter_map(|part| part.parse::<u32>().ok());
    let major = parts.next().unwrap_or(0);
    let minor = parts.next().unwrap_or(0);
    major > 3 || (major == 3 && minor >= 9)
}

fn probe_command(python: &Path, args: &[&str]) -> Command {
    let appdir = std::env::var_os("APPDIR").map(PathBuf::from);
    let home = std::env::var_os("PYTHONHOME");
    let python_path = std::env::var_os("PYTHONPATH");
    probe_command_for(
        python,
        args,
        appdir.as_deref(),
        home.as_deref(),
        python_path.as_deref(),
    )
}

fn probe_command_for(
    python: &Path,
    args: &[&str],
    appdir: Option<&Path>,
    home: Option<&OsStr>,
    python_path: Option<&OsStr>,
) -> Command {
    let mut command = Command::new(python);
    crate::strip_appimage_python_env_for_command(&mut command, appdir, home, python_path);
    command
        .args(["-c", PROBE_SCRIPT])
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

fn bounded_probe(python: &Path, args: &[&str], timeout: Duration) -> Result<String, ProbeError> {
    run_bounded_probe(probe_command(python, args), timeout)
}

fn run_bounded_probe(mut command: Command, timeout: Duration) -> Result<String, ProbeError> {
    let timeout = timeout.min(MAX_PROBE_TIMEOUT);
    let started = Instant::now();
    #[cfg(test)]
    CLEANUP_BEFORE_DRAIN.store(false, std::sync::atomic::Ordering::Relaxed);
    let Some(deadline) = started.checked_add(timeout) else {
        return Err(ProbeError::Spawn(
            "probe timeout exceeds the supported clock range".into(),
        ));
    };
    let mut child =
        heron_process::ContainedChild::spawn_bounded(&mut command, timeout).map_err(|error| {
            if error.kind() == std::io::ErrorKind::TimedOut {
                ProbeError::Timeout
            } else {
                ProbeError::Spawn(error.to_string())
            }
        })?;
    let Some(stdout) = child.take_stdout() else {
        let _ = child.terminate_bounded(PROBE_CLEANUP_GRACE);
        return Err(ProbeError::Spawn("probe stdout was not captured".into()));
    };
    let Some(stderr) = child.take_stderr() else {
        let _ = child.terminate_bounded(PROBE_CLEANUP_GRACE);
        return Err(ProbeError::Spawn("probe stderr was not captured".into()));
    };
    let (sender, receiver) = mpsc::channel();
    let out_sender = sender.clone();
    let out_thread = thread::spawn(move || {
        let _ = out_sender.send((true, read_stream_tail(stdout, PROBE_OUTPUT_LIMIT)));
    });
    let err_thread = thread::spawn(move || {
        let _ = sender.send((false, read_stream_tail(stderr, PROBE_OUTPUT_LIMIT)));
    });
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => thread::sleep(PROBE_POLL_INTERVAL),
            Ok(None) => {
                let cleanup = child.terminate_bounded(PROBE_CLEANUP_GRACE);
                let _ = collect_probe_tails(&receiver, PROBE_READER_GRACE);
                if let Err(error) = cleanup {
                    return Err(ProbeError::Cleanup(error));
                }
                return Err(ProbeError::Timeout);
            }
            Err(error) => {
                let cleanup = child.terminate_bounded(PROBE_CLEANUP_GRACE);
                let _ = collect_probe_tails(&receiver, PROBE_READER_GRACE);
                if let Err(cleanup_error) = cleanup {
                    return Err(ProbeError::Cleanup(cleanup_error));
                }
                return Err(ProbeError::Spawn(error.to_string()));
            }
        }
    };
    if let Err(error) = child.cleanup_after_exit_bounded(PROBE_CLEANUP_GRACE) {
        return Err(ProbeError::Cleanup(error));
    }
    #[cfg(test)]
    CLEANUP_BEFORE_DRAIN.store(true, std::sync::atomic::Ordering::Relaxed);
    let (out, err) = collect_probe_tails(&receiver, PROBE_READER_GRACE);
    if out.is_some() {
        let _ = out_thread.join();
    } else {
        drop(out_thread);
    }
    if err.is_some() {
        let _ = err_thread.join();
    } else {
        drop(err_thread);
    }
    if status.success() {
        return Ok(out.unwrap_or_default());
    }
    let message = err
        .filter(|value| !value.trim().is_empty())
        .or_else(|| out.filter(|value| !value.trim().is_empty()))
        .unwrap_or_default();
    Err(ProbeError::InvalidOutput(message))
}

fn collect_probe_tails(
    receiver: &mpsc::Receiver<(bool, String)>,
    grace: Duration,
) -> (Option<String>, Option<String>) {
    let mut out = None;
    let mut err = None;
    let deadline = Instant::now() + grace;
    while out.is_none() || err.is_none() {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        match receiver.recv_timeout(left) {
            Ok((true, tail)) => out = Some(tail),
            Ok((false, tail)) => err = Some(tail),
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => break,
        }
    }
    (out, err)
}

fn read_stream_tail(mut reader: impl Read, limit: usize) -> String {
    let mut tail = Vec::new();
    let mut chunk = [0u8; 8 * 1024];
    loop {
        match reader.read(&mut chunk) {
            Ok(0) => break,
            Ok(read) => {
                tail.extend_from_slice(&chunk[..read]);
                if tail.len() > limit {
                    let excess = tail.len() - limit;
                    tail.drain(..excess);
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
    let start = tail
        .iter()
        .position(|byte| byte & 0xC0 != 0x80)
        .unwrap_or(tail.len());
    let tail = String::from_utf8_lossy(&tail[start..]).to_string();
    if tail.len() > limit {
        let mut start = tail.len() - limit;
        while !tail.is_char_boundary(start) {
            start += 1;
        }
        tail[start..].to_string()
    } else {
        tail
    }
}

fn now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as f64)
        .unwrap_or(0.0)
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut output = String::with_capacity(digest.len() * 2);
    for byte in digest {
        output.push_str(&format!("{byte:02x}"));
    }
    output
}

#[cfg(test)]
static CLEANUP_BEFORE_DRAIN: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;

    const PYTHON_MANIFEST: &str = r#"schema_version: "0.1"
id: demo
name: Demo
version: "0.1.0"
runner:
  kind: python
  entry: experiments/runner.py
  timeout_seconds: 30
parameters: {}
outputs: []
validation:
  checks: []
"#;

    fn manifest_with_dependencies(dependencies: &[&str]) -> String {
        let list = dependencies
            .iter()
            .map(|name| format!("\"{name}\""))
            .collect::<Vec<_>>()
            .join(", ");
        PYTHON_MANIFEST.replace(
            "  timeout_seconds: 30\n",
            &format!("  timeout_seconds: 30\n  dependencies: [{list}]\n"),
        )
    }

    fn write_manifest(root: &Path, text: &str) {
        fs::create_dir_all(root.join("experiments")).unwrap();
        fs::write(root.join("experiments/experiment.yaml"), text).unwrap();
    }

    fn python() -> PathBuf {
        if let Some(path) = std::env::var_os("HERON_TEST_PYTHON") {
            return PathBuf::from(path);
        }
        let output = Command::new("uv")
            .args(["python", "find"])
            .output()
            .expect("uv is required for environment probe tests");
        assert!(output.status.success(), "uv python find failed");
        PathBuf::from(String::from_utf8(output.stdout).unwrap().trim())
    }

    fn sitecustomize(dir: &Path, body: &str) -> Command {
        fs::write(dir.join("sitecustomize.py"), body).unwrap();
        let mut command = probe_command(&python(), &[]);
        command.env("PYTHONPATH", dir);
        command
    }

    fn descendant_parent(pidfile: &Path, ready: &Path, tail: &str) -> String {
        format!(
            "import os,subprocess,sys,time
ready = {ready:?}
child_code = \"import os,time\\nf=open(%r,'w')\\nf.write(str(os.getpid()))\\nf.flush()\\nos.fsync(f.fileno())\\nf.close()\\ntime.sleep(60)\\n\" % ready
p=subprocess.Popen([sys.executable,'-I','-c',child_code])
f=open({pidfile:?},'w');f.write(str(p.pid));f.flush();os.fsync(f.fileno());f.close()
deadline=time.time()+10
while not os.path.exists(ready) and time.time()<deadline: time.sleep(0.05)
{tail}",
            ready = ready.display().to_string(),
            pidfile = pidfile.display().to_string(),
            tail = tail,
        )
    }

    fn read_pid(path: &Path) -> String {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Ok(text) = fs::read_to_string(path) {
                let pid = text.trim().to_string();
                if !pid.is_empty() && pid.chars().all(|character| character.is_ascii_digit()) {
                    return pid;
                }
            }
            assert!(
                Instant::now() < deadline,
                "pid file {} stayed empty",
                path.display()
            );
            thread::sleep(Duration::from_millis(50));
        }
    }

    fn descendant_gone(pid: &str) -> bool {
        #[cfg(windows)]
        {
            let output = Command::new("tasklist")
                .args(["/FI", &format!("PID eq {pid}")])
                .output()
                .unwrap();
            !String::from_utf8_lossy(&output.stdout).contains(pid)
        }
        #[cfg(unix)]
        {
            !Command::new("kill")
                .args(["-0", pid])
                .status()
                .unwrap()
                .success()
        }
        #[cfg(not(any(unix, windows)))]
        {
            let _ = pid;
            true
        }
    }

    fn assert_descendant_gone(pid: &str, context: &str) {
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            if descendant_gone(pid) {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "descendant {pid} survived {context}"
            );
            thread::sleep(Duration::from_millis(50));
        }
    }

    fn empty_probe_view() -> ExperimentEnvironmentView {
        ExperimentEnvironmentView {
            experiment_id: "demo".into(),
            runner_kind: "python".into(),
            state: EnvironmentState::NotRunnable,
            interpreter: None,
            required_dependencies: Vec::new(),
            missing_dependencies: Vec::new(),
            minimum_python: MINIMUM_PYTHON.into(),
            checked_at: 0.0,
            fingerprint: String::new(),
            failure: None,
        }
    }

    #[test]
    fn marker_parser_ignores_site_noise_and_preserves_dependencies() {
        let stdout = "site noise\nHERON_PROBE_BEGIN\n{\"version\":\"3.12.7\",\"implementation\":\"CPython\",\"dependencies\":{\"matplotlib\":false,\"numpy\":true}}\nHERON_PROBE_END\npost noise";
        let report = parse_report(stdout).unwrap();
        assert_eq!(report.version, "3.12.7");
        assert_eq!(
            report.dependencies,
            vec![
                ("matplotlib".to_string(), false),
                ("numpy".to_string(), true)
            ]
        );
    }

    #[test]
    fn marker_parser_rejects_missing_markers_and_supports_versions() {
        assert!(parse_report("no markers").is_err());
        assert!(version_supported("3.9.0"));
        assert!(!version_supported("3.8.9"));
        assert!(!version_supported("bad"));
        assert!(version_well_formed("3.12.7"));
        assert!(!version_well_formed("3"));
    }

    #[test]
    fn evaluate_reports_ready_configured_interpreter_and_stable_fingerprint() {
        let project = tempfile::tempdir().unwrap();
        write_manifest(project.path(), &manifest_with_dependencies(&["json"]));
        let interpreter = python();
        let first = evaluate(project.path(), Some(&interpreter), Duration::from_secs(10)).unwrap();
        let second = evaluate(project.path(), Some(&interpreter), Duration::from_secs(10)).unwrap();
        assert_eq!(first.state, EnvironmentState::Ready);
        assert_eq!(first.runner_kind, "python");
        let view = first.interpreter.as_ref().unwrap();
        assert_eq!(view.path, interpreter.display().to_string());
        assert_eq!(view.source, InterpreterSource::Stored);
        assert!(view
            .version
            .as_ref()
            .is_some_and(|version| version.starts_with("3.")));
        assert_eq!(first.required_dependencies[0].present, Some(true));
        assert!(first.missing_dependencies.is_empty());
        assert_eq!(first.fingerprint.len(), 64);
        assert_eq!(first.fingerprint, second.fingerprint);
        assert!(first.checked_at > 0.0);
    }

    #[test]
    fn evaluate_reports_missing_dependencies() {
        let project = tempfile::tempdir().unwrap();
        write_manifest(
            project.path(),
            &manifest_with_dependencies(&["heron_missing_dependency_9f3a"]),
        );
        let result = evaluate(project.path(), Some(&python()), Duration::from_secs(10)).unwrap();
        assert_eq!(result.state, EnvironmentState::DependenciesMissing);
        assert_eq!(
            result.missing_dependencies,
            vec!["heron_missing_dependency_9f3a".to_string()]
        );
        assert_eq!(result.required_dependencies[0].present, Some(false));
    }

    #[test]
    fn evaluate_reports_not_configured_and_invalid_paths() {
        let project = tempfile::tempdir().unwrap();
        write_manifest(project.path(), PYTHON_MANIFEST);
        let unconfigured = evaluate(project.path(), None, Duration::from_secs(1)).unwrap();
        assert_eq!(unconfigured.state, EnvironmentState::NotConfigured);
        assert!(unconfigured.interpreter.is_none());

        let relative = evaluate(
            project.path(),
            Some(Path::new("python.exe")),
            Duration::from_secs(1),
        )
        .unwrap();
        assert_eq!(relative.state, EnvironmentState::PathInvalid);
        assert_eq!(relative.failure.unwrap().code, "path_not_absolute");

        let directory =
            evaluate(project.path(), Some(project.path()), Duration::from_secs(1)).unwrap();
        assert_eq!(directory.state, EnvironmentState::PathInvalid);
        assert_eq!(directory.failure.unwrap().code, "path_not_file");

        let missing_path = project.path().join("missing-python");
        let missing =
            evaluate(project.path(), Some(&missing_path), Duration::from_secs(1)).unwrap();
        assert_eq!(missing.state, EnvironmentState::PathInvalid);
        assert_eq!(missing.failure.unwrap().code, "path_missing");
    }

    #[test]
    fn evaluate_marks_executable_runner_not_applicable() {
        let project = tempfile::tempdir().unwrap();
        let manifest = PYTHON_MANIFEST.replace(
            "  kind: python\n  entry: experiments/runner.py\n",
            "  kind: executable\n  path: experiments/runner\n",
        );
        write_manifest(project.path(), &manifest);
        let result = evaluate(
            project.path(),
            Some(Path::new("not-a-python")),
            Duration::from_secs(1),
        )
        .unwrap();
        assert_eq!(result.runner_kind, "executable");
        assert_eq!(result.state, EnvironmentState::NotApplicable);
        assert!(result.failure.is_none());
    }

    #[test]
    fn evaluate_with_setting_preserves_environment_and_candidate_sources() {
        let project = tempfile::tempdir().unwrap();
        write_manifest(project.path(), PYTHON_MANIFEST);
        let interpreter = python();
        let environment = PythonSetting {
            path: Some(interpreter.clone()),
            source: Some(PythonSource::Environment),
        };
        let from_environment =
            evaluate_with_setting(project.path(), &environment, None, Duration::from_secs(10))
                .unwrap();
        assert_eq!(from_environment.state, EnvironmentState::Ready);
        assert_eq!(
            from_environment.interpreter.unwrap().source,
            InterpreterSource::Environment
        );
        let from_candidate = evaluate_with_setting(
            project.path(),
            &PythonSetting::default(),
            Some(&interpreter),
            Duration::from_secs(10),
        )
        .unwrap();
        assert_eq!(from_candidate.state, EnvironmentState::Ready);
        assert_eq!(
            from_candidate.interpreter.unwrap().source,
            InterpreterSource::Candidate
        );
    }

    #[test]
    fn unsupported_python_version_maps_to_version_unsupported() {
        let project = tempfile::tempdir().unwrap();
        write_manifest(project.path(), PYTHON_MANIFEST);
        let dir = tempfile::tempdir().unwrap();
        let command = sitecustomize(
            dir.path(),
            "import platform\nplatform.python_version = lambda: '3.8.9'\n",
        );
        let stdout = run_bounded_probe(command, Duration::from_secs(10)).unwrap();
        let report = parse_report(&stdout).unwrap();
        assert_eq!(report.version, "3.8.9");
        let (text, manifest) = load_experiment(project.path()).unwrap();
        let plugin = manifest.as_plugin_manifest();
        let interpreter = python();
        let mut view = view(
            &plugin,
            InterpreterSource::Stored,
            Some(interpreter.clone()),
        );
        finalize_report(
            &mut view,
            &report,
            &interpreter,
            InterpreterSource::Stored,
            &text,
            &[],
        );
        assert_eq!(view.state, EnvironmentState::VersionUnsupported);
        assert_eq!(view.failure.unwrap().code, "version_unsupported");
    }

    #[test]
    fn manifest_limit_and_path_escape_are_rejected() {
        let project = tempfile::tempdir().unwrap();
        write_manifest(project.path(), PYTHON_MANIFEST);
        fs::write(
            project.path().join("experiments/experiment.yaml"),
            vec![b'#'; MAX_MANIFEST_BYTES + 1],
        )
        .unwrap();
        let error = evaluate(project.path(), None, Duration::from_secs(1)).unwrap_err();
        assert!(error.contains("256 KiB"), "{error}");

        let outside = tempfile::tempdir().unwrap();
        write_manifest(outside.path(), PYTHON_MANIFEST);
        let linked = tempfile::tempdir().unwrap();
        let link_path = linked.path().join("experiments");
        let created = {
            #[cfg(unix)]
            {
                std::os::unix::fs::symlink(outside.path(), &link_path).is_ok()
            }
            #[cfg(windows)]
            {
                std::os::windows::fs::symlink_dir(outside.path(), &link_path).is_ok()
            }
            #[cfg(not(any(unix, windows)))]
            {
                let _ = &link_path;
                false
            }
        };
        if created {
            let error = evaluate(linked.path(), None, Duration::from_secs(1)).unwrap_err();
            assert!(error.contains("escapes the project root"), "{error}");
        }
    }

    #[test]
    fn non_executable_candidate_reports_spawn_failed_without_alias_hint() {
        let project = tempfile::tempdir().unwrap();
        write_manifest(project.path(), PYTHON_MANIFEST);
        let candidate = if cfg!(windows) {
            project.path().join("fake-python.exe")
        } else {
            project.path().join("not-runnable")
        };
        fs::write(&candidate, "plain text").unwrap();
        let result = evaluate(project.path(), Some(&candidate), Duration::from_secs(2)).unwrap();
        assert_eq!(result.state, EnvironmentState::NotRunnable);
        let failure = result.failure.unwrap();
        assert_eq!(failure.code, "spawn_failed");
        assert_eq!(failure.hint, None);
    }

    #[test]
    fn probe_output_keeps_markers_in_the_bounded_tail() {
        let dir = tempfile::tempdir().unwrap();
        let command = sitecustomize(dir.path(), "print('x' * 9000)\n");
        let stdout = run_bounded_probe(command, Duration::from_secs(10)).unwrap();
        assert!(stdout.len() <= PROBE_OUTPUT_LIMIT);
        assert!(parse_report(&stdout).is_ok());
    }

    #[test]
    fn normal_exit_cleans_a_pipe_holding_descendant_before_drain() {
        let dir = tempfile::tempdir().unwrap();
        let pidfile = dir.path().join("pid");
        let ready = dir.path().join("descendant-ready");
        let command = sitecustomize(dir.path(), &descendant_parent(&pidfile, &ready, ""));
        let started = Instant::now();
        let stdout = run_bounded_probe(command, Duration::from_secs(20)).unwrap();
        assert!(stdout.contains("HERON_PROBE_BEGIN"));
        assert!(CLEANUP_BEFORE_DRAIN.load(Ordering::Relaxed));
        assert!(
            started.elapsed() < Duration::from_secs(15),
            "cleanup waited on reader threads"
        );
        let pid = read_pid(&pidfile);
        assert!(ready.exists());
        assert_descendant_gone(&pid, "after normal exit");
    }

    #[test]
    fn timeout_cleans_a_pipe_holding_descendant_tree() {
        let dir = tempfile::tempdir().unwrap();
        let pidfile = dir.path().join("descendant-pid");
        let ready = dir.path().join("descendant-ready");
        let command = sitecustomize(
            dir.path(),
            &descendant_parent(&pidfile, &ready, "time.sleep(60)\n"),
        );
        let started = Instant::now();
        let result = run_bounded_probe(command, Duration::from_secs(5));
        assert!(matches!(result, Err(ProbeError::Timeout)));
        assert!(
            started.elapsed() < Duration::from_secs(12),
            "timeout exceeded its cleanup budget: {:?}",
            started.elapsed()
        );
        let pid = read_pid(&pidfile);
        assert!(ready.exists());
        assert_descendant_gone(&pid, "after timeout");
    }

    #[test]
    fn short_timeout_is_honored_without_unbounded_wait() {
        let dir = tempfile::tempdir().unwrap();
        let command = sitecustomize(dir.path(), "import time\ntime.sleep(60)\n");
        let started = Instant::now();
        let result = run_bounded_probe(command, Duration::from_millis(50));
        assert!(matches!(result, Err(ProbeError::Timeout)));
        assert!(
            started.elapsed() < Duration::from_secs(4),
            "short timeout blocked for {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn probe_command_uses_the_appimage_environment_seam() {
        let appdir = Path::new("/opt/heron.AppDir");
        let kept = Path::new("/usr/lib");
        let path = std::env::join_paths([appdir.join("usr/lib"), kept.to_path_buf()]).unwrap();
        let command = probe_command_for(
            &python(),
            &[],
            Some(appdir),
            Some(appdir.join("usr").as_os_str()),
            Some(&path),
        );
        let envs: Vec<_> = command.get_envs().collect();
        assert!(envs
            .iter()
            .any(|(key, value)| *key == "PYTHONHOME" && value.is_none()));
        let cleaned = command
            .get_envs()
            .find(|(key, _)| *key == "PYTHONPATH")
            .and_then(|(_, value)| value)
            .unwrap();
        assert_eq!(
            std::env::split_paths(cleaned).collect::<Vec<_>>(),
            vec![kept.to_path_buf()]
        );
    }

    #[test]
    fn dependency_names_arrive_as_single_argv_elements() {
        let command = probe_command(&python(), &["my-package", "_module2"]);
        let args: Vec<_> = command
            .get_args()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        assert_eq!(&args[args.len() - 2..], ["my-package", "_module2"]);
    }

    #[test]
    fn path_discovery_finds_executable_and_skips_relative_or_empty_entries() {
        let dir = tempfile::tempdir().unwrap();
        let name = if cfg!(windows) {
            "python.exe"
        } else {
            "python3"
        };
        let executable = dir.path().join(name);
        fs::write(&executable, b"").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&executable, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let value = std::env::join_paths([dir.path()]).unwrap();
        assert_eq!(find_python_in_path(&value), Some(executable));
        assert_eq!(find_python_in_path(OsStr::new("")), None);
        assert_eq!(find_python_in_path(OsStr::new("relative/bin")), None);
    }

    #[test]
    fn failure_mapping_is_bounded_and_structured() {
        let mut invalid = empty_probe_view();
        apply_report_version(&mut invalid, "not-a-version");
        assert_eq!(invalid.state, EnvironmentState::CheckFailed);
        assert_eq!(invalid.failure.as_ref().unwrap().code, "probe_invalid");

        let mut timed_out = empty_probe_view();
        apply_probe_error(&mut timed_out, ProbeError::Timeout);
        assert_eq!(timed_out.state, EnvironmentState::CheckFailed);
        assert_eq!(timed_out.failure.unwrap().code, "timeout");

        let mut cleanup = empty_probe_view();
        apply_probe_error(
            &mut cleanup,
            ProbeError::Cleanup("cleanup unconfirmed".into()),
        );
        assert_eq!(cleanup.state, EnvironmentState::CheckFailed);
        assert_eq!(cleanup.failure.unwrap().code, "internal");

        let mut alias = empty_probe_view();
        apply_probe_error(
            &mut alias,
            ProbeError::Spawn("cannot start: os error 1920".into()),
        );
        assert_eq!(alias.state, EnvironmentState::NotRunnable);
        let failure = alias.failure.unwrap();
        assert_eq!(failure.code, "spawn_failed");
        assert_eq!(failure.hint.as_deref(), Some("windows_app_alias"));
        assert_eq!(spawn_failure_hint("os error 216"), None);

        let long_tail = format!("{}\nTraceback", "x".repeat(400));
        let mut output = empty_probe_view();
        apply_probe_error(&mut output, ProbeError::InvalidOutput(long_tail));
        let failure = output.failure.unwrap();
        assert_eq!(failure.code, "probe_invalid");
        assert_eq!(failure.message.chars().count(), 256);
        assert!(failure.message.chars().all(|character| character == 'x'));
    }

    #[test]
    fn probe_stream_tail_keeps_utf8_boundaries() {
        let source = "中".repeat(5000);
        let tail = read_stream_tail(source.as_bytes(), 100);
        assert!(tail.len() <= 100);
        assert!(tail.chars().all(|character| character == '中'));
    }
}
