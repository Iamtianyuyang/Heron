use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use heron_domain::{PluginManifest, Runner};
use serde::Serialize;

use crate::commands::error::{CommandError, CommandResult};
use crate::state::{AppState, PythonSetting, PythonSource};
use std::process::{Command, Stdio};

pub const MINIMUM_PYTHON: &str = "3.9";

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

#[cfg(test)]
static CLEANUP_BEFORE_DRAIN: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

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

pub fn evaluate_at(
    root: &Path,
    setting: &PythonSetting,
    candidate: Option<&Path>,
    timeout: Duration,
) -> Result<ExperimentEnvironmentView, String> {
    let path = root.join("experiments/experiment.yaml");
    let file = fs::File::open(&path).map_err(|error| error.to_string())?;
    let mut bytes = Vec::new();
    file.take(2 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    if bytes.len() > 2 * 1024 * 1024 {
        return Err("experiments/experiment.yaml exceeds 2 MiB".to_string());
    }
    let text = String::from_utf8(bytes)
        .map_err(|_| "experiments/experiment.yaml is not valid UTF-8".to_string())?;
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
    let args: Vec<&str> = dependencies.iter().map(String::as_str).collect();
    result.state = EnvironmentState::NotRunnable;
    let stdout = match bounded_probe(&python, &args, timeout) {
        Ok(stdout) => stdout,
        Err(error) => match apply_probe_error(&mut result, error) {
            Ok(message) => message,
            Err(()) => return Ok(result),
        },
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
    if !apply_report_version(&mut result, &report.version) {
        return Ok(result);
    }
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

pub fn set_interpreter(state: &AppState, python: Option<String>) -> CommandResult<()> {
    state.set_python(python).map_err(CommandError::from)
}

fn apply_probe_error(
    result: &mut ExperimentEnvironmentView,
    error: ProbeError,
) -> Result<String, ()> {
    result.state = EnvironmentState::CheckFailed;
    match error {
        ProbeError::Spawn(error) => {
            result.state = EnvironmentState::NotRunnable;
            result.failure = Some(EnvironmentFailureView {
                code: "spawn_failed".into(),
                message: error.chars().take(512).collect(),
                hint: spawn_failure_hint(&error),
            });
            Err(())
        }
        ProbeError::Timeout => {
            result.failure = Some(EnvironmentFailureView {
                code: "timeout".into(),
                message: "检查超时（10 秒）".into(),
                hint: None,
            });
            Err(())
        }
        ProbeError::Cleanup(error) => {
            result.failure = Some(cleanup_failure(error));
            Err(())
        }
        ProbeError::InvalidOutput(error) => {
            result.failure = Some(EnvironmentFailureView {
                code: "probe_invalid".into(),
                message: bounded_probe_message(&error),
                hint: None,
            });
            Err(())
        }
    }
}

#[derive(Debug)]
enum ProbeError {
    Spawn(String),
    Timeout,
    InvalidOutput(String),
    Cleanup(String),
}

fn cleanup_failure(error: String) -> EnvironmentFailureView {
    EnvironmentFailureView {
        code: "internal".into(),
        message: error.chars().take(512).collect(),
        hint: None,
    }
}

fn spawn_failure_hint(error: &str) -> Option<String> {
    if error.contains("os error 1920") {
        Some("windows_app_alias".to_string())
    } else {
        None
    }
}

fn probe_command(python: &Path, args: &[&str]) -> Command {
    probe_command_for(
        python,
        args,
        std::env::var_os("APPDIR").map(PathBuf::from).as_deref(),
        std::env::var_os("PYTHONHOME").as_deref(),
        std::env::var_os("PYTHONPATH").as_deref(),
    )
}

fn probe_command_for(
    python: &Path,
    args: &[&str],
    appdir: Option<&Path>,
    home: Option<&std::ffi::OsStr>,
    python_path: Option<&std::ffi::OsStr>,
) -> Command {
    let mut command = Command::new(python);
    heron_exec::strip_appimage_python_env_for_command(&mut command, appdir, home, python_path);
    command
        .args(["-c", "import importlib.util,json,platform,sys
r={'version':platform.python_version(),'implementation':platform.python_implementation(),'dependencies':{}}
for n in sys.argv[1:]:
 try:r['dependencies'][n]=importlib.util.find_spec(n) is not None
 except Exception:r['dependencies'][n]=False
print('HERON_PROBE_BEGIN');print(json.dumps(r));print('HERON_PROBE_END')"])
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
    use std::sync::mpsc;
    use std::thread;
    use std::time::Instant;

    // The requested timeout covers spawn/attach and the run loop. Cleanup and
    // the final reader drain get two seconds each on top of it.
    let started = Instant::now();
    #[cfg(test)]
    CLEANUP_BEFORE_DRAIN.store(false, std::sync::atomic::Ordering::Relaxed);
    let deadline = started + timeout;
    let mut child =
        heron_process::ContainedChild::spawn_bounded(&mut command, timeout).map_err(|error| {
            if error.kind() == std::io::ErrorKind::TimedOut {
                ProbeError::Timeout
            } else {
                ProbeError::Spawn(error.to_string())
            }
        })?;
    let (sender, receiver) = mpsc::channel();
    let stdout = child.take_stdout().expect("stdout piped");
    let stderr = child.take_stderr().expect("stderr piped");
    let out_sender = sender.clone();
    let out_thread = thread::spawn(move || {
        let _ = out_sender.send((true, heron_agent::read_stream_tail(stdout, 8 * 1024)));
    });
    let err_thread = thread::spawn(move || {
        let _ = sender.send((false, heron_agent::read_stream_tail(stderr, 8 * 1024)));
    });

    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(20)),
            Ok(None) => {
                let _ = child.terminate_bounded(Duration::from_secs(2));
                collect_probe_tails(&receiver, Duration::from_secs(2));
                return Err(ProbeError::Timeout);
            }
            Err(error) => {
                let _ = child.terminate_bounded(Duration::from_secs(2));
                collect_probe_tails(&receiver, Duration::from_secs(2));
                return Err(ProbeError::Spawn(error.to_string()));
            }
        }
    };
    // Cleanup descendants before waiting on readers: a descendant that keeps
    // the pipe open must not consume the reader grace first.
    if let Err(error) = child.cleanup_after_exit_bounded(Duration::from_secs(2)) {
        return Err(ProbeError::Cleanup(error));
    }
    #[cfg(test)]
    CLEANUP_BEFORE_DRAIN.store(true, std::sync::atomic::Ordering::Relaxed);
    let (out, err) = collect_probe_tails(&receiver, Duration::from_secs(2));
    let _ = out_thread.join();
    let _ = err_thread.join();
    if status.success() {
        return Ok(out.unwrap_or_default());
    }
    Err(ProbeError::InvalidOutput(err.or(out).unwrap_or_default()))
}
fn collect_probe_tails(
    receiver: &std::sync::mpsc::Receiver<(bool, String)>,
    grace: Duration,
) -> (Option<String>, Option<String>) {
    use std::sync::mpsc::RecvTimeoutError;
    let mut out = None;
    let mut err = None;
    let deadline = std::time::Instant::now() + grace;
    while out.is_none() || err.is_none() {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marker_parser_ignores_site_noise_and_preserves_dependency_order() {
        let stdout = "site noise
HERON_PROBE_BEGIN
{\"version\":\"3.12.7\",\"implementation\":\"CPython\",\"dependencies\":{\"matplotlib\":false,\"numpy\":true}}
HERON_PROBE_END
post noise";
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
    }

    fn python() -> PathBuf {
        if let Some(path) = std::env::var_os("HERON_TEST_PYTHON") {
            return PathBuf::from(path);
        }
        let output = Command::new("uv")
            .args(["python", "find"])
            .output()
            .expect("uv is required for probe tests");
        assert!(output.status.success());
        PathBuf::from(String::from_utf8(output.stdout).unwrap().trim())
    }

    static PROBE_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn probe_guard() -> std::sync::MutexGuard<'static, ()> {
        PROBE_TEST_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn descendant_gone(pid: &str) -> bool {
        if cfg!(windows) {
            let output = Command::new("tasklist")
                .args(["/FI", &format!("PID eq {pid}")])
                .output()
                .unwrap();
            !String::from_utf8_lossy(&output.stdout).contains(pid)
        } else if cfg!(unix) {
            !Command::new("kill")
                .args(["-0", pid])
                .status()
                .unwrap()
                .success()
        } else {
            let _ = pid;
            true
        }
    }

    fn read_pid(path: &Path) -> String {
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        loop {
            if let Ok(text) = fs::read_to_string(path) {
                let pid = text.trim().to_string();
                if !pid.is_empty() && pid.chars().all(|c| c.is_ascii_digit()) {
                    return pid;
                }
            }
            assert!(
                std::time::Instant::now() < deadline,
                "pid file {} stayed empty",
                path.display()
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Parent script: starts a sleeping descendant, publishes its pid, and
    /// waits (bounded) for the descendant to signal it is fully started
    /// before running `tail`. This keeps the cleanup assertion about a live
    /// process instead of one that is still initializing.
    fn descendant_parent(pidfile: &Path, ready: &Path, tail: &str) -> String {
        format!(
            "import os,subprocess,sys,time
ready = {:?}
child_code = \"import os,time\\nf=open(%r,'w')\\nf.write(str(os.getpid()))\\nf.flush()\\nos.fsync(f.fileno())\\nf.close()\\ntime.sleep(60)\\n\" % ready
p=subprocess.Popen([sys.executable,'-I','-c',child_code])
f=open({:?},'w');f.write(str(p.pid));f.flush();os.fsync(f.fileno());f.close()
deadline=time.time()+10
while not os.path.exists(ready) and time.time()<deadline: time.sleep(0.05)
{tail}",
            ready, pidfile
        )
    }

    fn assert_descendant_gone(pid: &str, context: &str) {
        let deadline = std::time::Instant::now() + Duration::from_secs(20);
        loop {
            if descendant_gone(pid) {
                return;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "descendant {pid} survived {context}"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn sitecustomize(dir: &Path, body: &str) -> Command {
        fs::write(dir.join("sitecustomize.py"), body).unwrap();
        let mut command = probe_command(&python(), &[]);
        command.env("PYTHONPATH", dir);
        command
    }

    #[test]
    fn probe_keeps_markers_in_the_bounded_tail_after_large_output() {
        let dir = tempfile::tempdir().unwrap();
        let command = sitecustomize(
            dir.path(),
            "print('x' * 9000)
",
        );
        let stdout = run_bounded_probe(command, Duration::from_secs(10)).unwrap();
        assert!(stdout.len() <= 8 * 1024);
        assert_eq!(parse_report(&stdout).unwrap().version.split('.').count(), 3);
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
    fn nonzero_exit_with_pipe_holder_cleans_before_drain_and_maps_invalid() {
        let _guard = probe_guard();
        let dir = tempfile::tempdir().unwrap();
        let pidfile = dir.path().join("pid");
        let command = sitecustomize(
            dir.path(),
            &format!(
                "import os,subprocess,sys
p=subprocess.Popen([sys.executable,'-c','import time;time.sleep(60)'])
f=open({:?},'w');f.write(str(p.pid));f.flush();os.fsync(f.fileno());f.close()
raise SystemExit(2)
",
                pidfile
            ),
        );
        // A cold CI runner can exceed the production 10 s before the child exits;
        // this test only needs the exit path, so it passes a wider test budget.
        let error = run_bounded_probe(command, Duration::from_secs(25)).unwrap_err();
        assert!(matches!(error, ProbeError::InvalidOutput(_)));
        assert!(CLEANUP_BEFORE_DRAIN.load(std::sync::atomic::Ordering::Relaxed));
        let mut view = empty_probe_view();
        assert_eq!(apply_probe_error(&mut view, error), Err(()));
        assert!(matches!(view.state, EnvironmentState::CheckFailed));
        assert_eq!(view.failure.unwrap().code, "probe_invalid");
        let pid = fs::read_to_string(pidfile).unwrap();
        #[cfg(windows)]
        {
            let output = Command::new("tasklist")
                .args(["/FI", &format!("PID eq {pid}")])
                .output()
                .unwrap();
            assert!(!String::from_utf8_lossy(&output.stdout).contains(&pid));
        }
        #[cfg(unix)]
        {
            assert!(!Command::new("kill")
                .args(["-0", &pid])
                .status()
                .unwrap()
                .success());
        }
    }

    #[test]
    fn long_invalid_output_message_is_first_line_and_bounded() {
        // The real nonzero-exit path is covered by
        // nonzero_probe_exit_maps_to_check_failed_probe_invalid. This test
        // pins the bound itself, independent of child startup latency.
        let tail = format!(
            "{}
Traceback (most recent call last):",
            "x".repeat(400)
        );
        let mut view = empty_probe_view();
        assert_eq!(
            apply_probe_error(&mut view, ProbeError::InvalidOutput(tail)),
            Err(())
        );
        assert!(matches!(view.state, EnvironmentState::CheckFailed));
        let failure = view.failure.unwrap();
        assert_eq!(failure.code, "probe_invalid");
        assert_eq!(failure.message.chars().count(), 256);
        assert!(failure.message.chars().all(|c| c == 'x'));
        assert!(!failure.message.contains("Traceback"));
    }

    #[test]
    fn probe_hard_bound_includes_spawn_and_cleanup_budget() {
        let _guard = probe_guard();
        let dir = tempfile::tempdir().unwrap();
        let command = sitecustomize(
            dir.path(),
            "import time
time.sleep(60)
",
        );
        let started = std::time::Instant::now();
        let budget = Duration::from_millis(50);
        let result = run_bounded_probe(command, budget);
        assert!(matches!(result, Err(ProbeError::Timeout)));
        assert!(
            started.elapsed() < budget + Duration::from_secs(4) + Duration::from_millis(500),
            "probe exceeded timeout + reader grace + reap"
        );
    }

    #[test]
    fn timeout_terminates_a_sleeping_sitecustomize_child() {
        let _guard = probe_guard();
        let dir = tempfile::tempdir().unwrap();
        let pidfile = dir.path().join("pid");
        let command = sitecustomize(
            dir.path(),
            &format!(
                "import os,time
f=open({:?},'w');f.write(str(os.getpid()));f.flush();os.fsync(f.fileno());f.close()
time.sleep(60)
",
                pidfile
            ),
        );
        let started = std::time::Instant::now();
        assert!(matches!(
            run_bounded_probe(command, Duration::from_millis(10000)),
            Err(ProbeError::Timeout)
        ));
        assert!(started.elapsed() < Duration::from_secs(14));
        let pid = read_pid(&pidfile);
        assert_descendant_gone(&pid, "after timeout");
    }

    #[test]
    fn timeout_with_a_pipe_holding_descendant_returns_and_kills_the_tree() {
        let _guard = probe_guard();
        let dir = tempfile::tempdir().unwrap();
        let pidfile = dir.path().join("descendant-pid");
        let ready = dir.path().join("descendant-ready");
        let command = sitecustomize(
            dir.path(),
            &descendant_parent(&pidfile, &ready, "time.sleep(60)\n"),
        );
        let started = std::time::Instant::now();
        assert!(matches!(
            run_bounded_probe(command, Duration::from_secs(25)),
            Err(ProbeError::Timeout)
        ));
        assert!(
            started.elapsed() < Duration::from_secs(30),
            "timeout joined the descendant readers"
        );
        let pid = read_pid(&pidfile);
        assert!(ready.exists(), "descendant did not signal readiness");
        assert_descendant_gone(&pid, "after timeout");
    }

    #[test]
    fn normal_exit_with_a_pipe_holding_descendant_returns_without_joining_readers() {
        let _guard = probe_guard();
        let dir = tempfile::tempdir().unwrap();
        let pidfile = dir.path().join("pid");
        let ready = dir.path().join("descendant-ready");
        let command = sitecustomize(dir.path(), &descendant_parent(&pidfile, &ready, ""));
        let started = std::time::Instant::now();
        let stdout = run_bounded_probe(command, Duration::from_secs(30)).unwrap();
        assert!(stdout.contains("HERON_PROBE_BEGIN"));
        assert!(
            CLEANUP_BEFORE_DRAIN.load(std::sync::atomic::Ordering::Relaxed),
            "cleanup must run before the reader drain"
        );
        assert!(started.elapsed() < Duration::from_secs(20));
        let pid = read_pid(&pidfile);
        assert!(ready.exists(), "descendant did not signal readiness");
        assert_descendant_gone(&pid, "after normal exit");
    }

    #[test]
    fn candidate_checks_never_persist_and_reject_relative_or_directory_paths() {
        let project = tempfile::tempdir().unwrap();
        fs::create_dir_all(project.path().join("experiments")).unwrap();
        fs::write(
            project.path().join("experiments/experiment.yaml"),
            "schema_version: \"0.1\"
id: demo
name: Demo
version: \"0.1.0\"
runner:
  kind: python
  entry: experiments/runner.py
  timeout_seconds: 30
parameters: {}
outputs: []
validation:
  checks: []
",
        )
        .unwrap();
        let data = tempfile::tempdir().unwrap();
        let state =
            AppState::new(data.path().to_path_buf(), data.path().join("plugins"), None).unwrap();
        let relative = evaluate_at(
            project.path(),
            &state.python_setting(),
            Some(Path::new("python.exe")),
            Duration::from_secs(1),
        )
        .unwrap();
        assert!(matches!(relative.state, EnvironmentState::PathInvalid));
        assert_eq!(relative.failure.unwrap().code, "path_not_absolute");
        let directory = evaluate_at(
            project.path(),
            &state.python_setting(),
            Some(project.path()),
            Duration::from_secs(1),
        )
        .unwrap();
        assert_eq!(directory.failure.unwrap().code, "path_not_file");
        assert_eq!(state.python_setting().path, None);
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
    fn non_executable_candidate_reports_spawn_failed_without_the_alias_hint() {
        let project = tempfile::tempdir().unwrap();
        fs::create_dir_all(project.path().join("experiments")).unwrap();
        fs::write(
            project.path().join("experiments/experiment.yaml"),
            "schema_version: \"0.1\"
id: demo
name: Demo
version: \"0.1.0\"
runner:
  kind: python
  entry: experiments/runner.py
  timeout_seconds: 30
parameters: {}
outputs: []
validation:
  checks: []
",
        )
        .unwrap();
        let candidate = project.path().join("not-runnable.bat");
        fs::write(&candidate, "not a program").unwrap();
        let data = tempfile::tempdir().unwrap();
        let state =
            AppState::new(data.path().to_path_buf(), data.path().join("plugins"), None).unwrap();
        let result = evaluate_at(
            project.path(),
            &state.python_setting(),
            Some(&candidate),
            Duration::from_secs(2),
        )
        .unwrap();
        assert!(matches!(result.state, EnvironmentState::NotRunnable));
        let failure = result.failure.unwrap();
        assert_eq!(failure.code, "spawn_failed");
        assert_eq!(failure.hint, None);
        #[cfg(windows)]
        {
            let exe = project.path().join("fake-python.exe");
            fs::write(&exe, "plain text").unwrap();
            let result = evaluate_at(
                project.path(),
                &state.python_setting(),
                Some(&exe),
                Duration::from_secs(2),
            )
            .unwrap();
            assert!(matches!(result.state, EnvironmentState::NotRunnable));
            let failure = result.failure.unwrap();
            assert_eq!(failure.code, "spawn_failed");
            assert_eq!(failure.hint, None);
        }
    }

    #[test]
    fn malformed_version_maps_to_check_failed_probe_invalid() {
        let mut result = ExperimentEnvironmentView {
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
        };
        assert!(!apply_report_version(&mut result, "not-a-version"));
        assert!(matches!(result.state, EnvironmentState::CheckFailed));
        assert_eq!(result.failure.as_ref().unwrap().code, "probe_invalid");
        assert!(apply_report_version(&mut result, "3.12.7"));
    }

    #[test]
    fn nonzero_probe_exit_maps_to_check_failed_probe_invalid() {
        let project = tempfile::tempdir().unwrap();
        fs::create_dir_all(project.path().join("experiments")).unwrap();
        fs::write(
            project.path().join("experiments/experiment.yaml"),
            "schema_version: \"0.1\"
id: demo
name: Demo
version: \"0.1.0\"
runner:
  kind: python
  entry: experiments/runner.py
  timeout_seconds: 30
parameters: {}
outputs: []
validation:
  checks: []
",
        )
        .unwrap();
        let data = tempfile::tempdir().unwrap();
        let state =
            AppState::new(data.path().to_path_buf(), data.path().join("plugins"), None).unwrap();
        #[cfg(windows)]
        let candidate = Path::new("C:/Windows/System32/cmd.exe");
        #[cfg(unix)]
        let candidate = Path::new("/bin/false");
        let result = evaluate_at(
            project.path(),
            &state.python_setting(),
            Some(candidate),
            Duration::from_secs(10),
        )
        .unwrap();
        assert!(matches!(result.state, EnvironmentState::CheckFailed));
        assert_eq!(result.failure.unwrap().code, "probe_invalid");
    }

    #[test]
    fn cleanup_failure_is_internal() {
        let mut result = ExperimentEnvironmentView {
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
        };
        assert_eq!(
            apply_probe_error(
                &mut result,
                ProbeError::Cleanup("cleanup unconfirmed".into())
            ),
            Err(())
        );
        assert!(matches!(result.state, EnvironmentState::CheckFailed));
        assert_eq!(result.failure.unwrap().code, "internal");
    }

    #[test]
    fn alias_hint_is_structured() {
        assert_eq!(
            spawn_failure_hint("cannot start: os error 1920").as_deref(),
            Some("windows_app_alias")
        );
        assert_eq!(spawn_failure_hint("os error 216"), None);
    }
}
