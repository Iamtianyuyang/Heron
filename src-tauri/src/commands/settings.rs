use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use heron_domain::manifest::Runner;

const PYTHON_CHECK_TIMEOUT: Duration = Duration::from_secs(10);
const PYTHON_OUTPUT_TAIL: usize = 8 * 1024;
/// After the child exits or is killed, the pipe readers get this long to hand
/// over their tails. A descendant that inherited stdout/stderr can keep the
/// pipes open after the child is gone, so the check must not wait past this.
const PYTHON_READER_GRACE: Duration = Duration::from_secs(2);
/// Bound for reaping a killed check process. A child stuck in uninterruptible
/// sleep must not hold the settings call after the deadline already passed.
const CHILD_REAP_TIMEOUT: Duration = Duration::from_secs(2);

/// The stream a reader thread drained, so the collector can place its tail.
enum OutputStream {
    Stdout,
    Stderr,
}

use crate::commands::agent::{AgentConfigSelectionView, AgentRuntimeSettingsView};
use crate::commands::plugins::discover;
use crate::state::AppState;

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct SettingsView {
    pub python: Option<String>,
    pub agent_program: Option<String>,
    pub agent_runtime: String,
    pub agent_args: Vec<String>,
    pub agent_model: Option<String>,
    pub agent_permission: String,
    pub data_dir: String,
    pub plugins_root: String,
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
        agent_runtime: state.agent_runtime(),
        agent_args,
        agent_model: state.agent_model(),
        agent_permission: state.agent_permission(),
        data_dir: state.data_dir.display().to_string(),
        plugins_root: state.plugins_root.display().to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
    }
}

pub fn update_agent_runtime(state: &AppState, runtime: String) -> Result<SettingsView, String> {
    state.set_agent_runtime(runtime)?;
    Ok(get(state))
}

pub fn update_agent_permission(
    state: &AppState,
    permission: String,
) -> Result<SettingsView, String> {
    state.set_agent_permission(permission)?;
    Ok(get(state))
}

pub fn update(
    state: &AppState,
    python: Option<String>,
    agent_program: Option<String>,
    agent_args: Vec<String>,
    agent_model: Option<String>,
) -> Result<SettingsView, String> {
    state.set_python(python)?;
    state.set_agent(agent_program, agent_args, agent_model)?;
    Ok(get(state))
}

pub fn agent_settings(
    state: &AppState,
    runtime: String,
) -> Result<AgentRuntimeSettingsView, String> {
    let runtime = runtime.trim().to_ascii_lowercase();
    if heron_agent::runtime_def(&runtime).is_none() {
        return Err(format!("暂不支持的 Agent 运行时: {runtime}"));
    }
    let settings = state.agent_settings(&runtime);
    Ok(AgentRuntimeSettingsView {
        runtime,
        program: settings.program,
        args: settings.args,
        model: settings.model,
        reasoning: settings.reasoning,
        config: settings
            .config
            .into_iter()
            .map(|selection| AgentConfigSelectionView {
                option_id: selection.option_id,
                value: selection.value,
            })
            .collect(),
    })
}

pub fn update_agent_settings(
    state: &AppState,
    runtime: String,
    program: Option<String>,
    args: Vec<String>,
    model: Option<String>,
    reasoning: Option<String>,
    config: Vec<AgentConfigSelectionView>,
) -> Result<AgentRuntimeSettingsView, String> {
    state.set_agent_settings(
        runtime.clone(),
        program,
        args,
        model,
        reasoning,
        config
            .into_iter()
            .map(|selection| heron_agent::SessionConfigSelection {
                option_id: selection.option_id,
                value: selection.value,
            })
            .collect(),
    )?;
    agent_settings(state, runtime)
}

pub fn check_python_env(
    python: Option<&std::path::Path>,
    plugins_root: &std::path::Path,
    plugin_id: &str,
) -> Result<EnvCheck, String> {
    check_python_env_with_timeout(python, plugins_root, plugin_id, PYTHON_CHECK_TIMEOUT)
}

fn check_python_env_with_timeout(
    python: Option<&std::path::Path>,
    plugins_root: &std::path::Path,
    plugin_id: &str,
    timeout: Duration,
) -> Result<EnvCheck, String> {
    let python = python.ok_or_else(|| "请先在设置中配置 Python 解释器".to_string())?;
    let report = discover(plugins_root)?;
    let plugin = report
        .plugins
        .iter()
        .find(|plugin| plugin.manifest.id == plugin_id)
        .ok_or_else(|| format!("plugin `{plugin_id}` is not registered"))?;
    let dependencies = match &plugin.manifest.runner {
        Runner::Python { dependencies, .. } => dependencies.clone(),
        Runner::Executable { .. } => Vec::new(),
    };
    let python_version = match run_python_with_timeout(
        python,
        "import sys; print(sys.version.split()[0])",
        &[],
        timeout,
    ) {
        Ok(value) => Some(value.trim().to_string()),
        // A hanging interpreter must fail the check by name, not look like a
        // missing version or a missing dependency.
        Err(error) if is_python_timeout(&error) => return Err(error),
        Err(_) => None,
    };
    let mut missing = Vec::new();
    for dependency in &dependencies {
        match run_python_with_timeout(
            python,
            "import importlib.util, sys; raise SystemExit(0 if importlib.util.find_spec(sys.argv[1]) else 1)",
            &[dependency],
            timeout,
        ) {
            Ok(_) => {}
            Err(error) if is_python_timeout(&error) => return Err(error),
            Err(_) => missing.push(dependency.clone()),
        }
    }
    Ok(EnvCheck {
        python: python.display().to_string(),
        python_version,
        dependencies,
        missing,
    })
}

const PYTHON_TIMEOUT_PREFIX: &str = "Python 环境检查超时（";

fn python_timeout_message(timeout: Duration) -> String {
    format!("{PYTHON_TIMEOUT_PREFIX}{} 秒）", timeout.as_secs().max(1))
}

fn is_python_timeout(error: &str) -> bool {
    error.starts_with(PYTHON_TIMEOUT_PREFIX)
}

pub(crate) fn run_python_with_timeout(
    python: &std::path::Path,
    code: &str,
    args: &[&str],
    timeout: Duration,
) -> Result<String, String> {
    let mut command = Command::new(python);
    heron_exec::strip_appimage_python_env(&mut command);
    let mut child = command
        .args(["-c", code])
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| error.to_string())?;
    // Drain both pipes on their own threads so the child can never block on a
    // full pipe; only the tail is retained. The tails travel over a channel
    // instead of being joined directly: a descendant that inherited stdout or
    // stderr can keep the pipes open after the child is gone, and the check
    // must not wait for that descendant.
    let (sender, receiver) = mpsc::channel();
    let stdout = child.stdout.take().expect("stdout is piped");
    let stderr = child.stderr.take().expect("stderr is piped");
    let stdout_sender = sender.clone();
    let stdout_reader = thread::spawn(move || {
        let tail = heron_agent::read_stream_tail(stdout, PYTHON_OUTPUT_TAIL);
        let _ = stdout_sender.send((OutputStream::Stdout, tail));
    });
    let stderr_sender = sender.clone();
    let stderr_reader = thread::spawn(move || {
        let tail = heron_agent::read_stream_tail(stderr, PYTHON_OUTPUT_TAIL);
        let _ = stderr_sender.send((OutputStream::Stderr, tail));
    });
    drop(sender);
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(20)),
            Ok(None) => {
                let _ = child.kill();
                let _ = heron_process::wait_with_timeout(&mut child, CHILD_REAP_TIMEOUT);
                // Bounded: keep whatever tails arrived within the grace, then
                // return the timeout error; a reader still blocked on an
                // inherited pipe detaches when the pipe finally closes.
                let _ = collect_tails(&receiver, PYTHON_READER_GRACE);
                return Err(python_timeout_message(timeout));
            }
            Err(error) => {
                let _ = child.kill();
                let _ = heron_process::wait_with_timeout(&mut child, CHILD_REAP_TIMEOUT);
                let _ = collect_tails(&receiver, PYTHON_READER_GRACE);
                return Err(error.to_string());
            }
        }
    };
    let (stdout_tail, stderr_tail) = collect_tails(&receiver, PYTHON_READER_GRACE);
    let stdout_tail = finish_reader(stdout_reader, stdout_tail);
    let stderr_tail = finish_reader(stderr_reader, stderr_tail);
    if status.success() {
        Ok(stdout_tail)
    } else {
        Err(stderr_tail)
    }
}

/// Wait at most `grace` for both reader threads to deliver their tails. `None`
/// means the reader is still blocked on a pipe that a descendant kept open.
fn collect_tails(
    receiver: &Receiver<(OutputStream, String)>,
    grace: Duration,
) -> (Option<String>, Option<String>) {
    let mut stdout_tail = None;
    let mut stderr_tail = None;
    let mut received = 0;
    let deadline = Instant::now() + grace;
    while received < 2 {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            break;
        }
        match receiver.recv_timeout(remaining) {
            Ok((OutputStream::Stdout, tail)) => {
                stdout_tail = Some(tail);
                received += 1;
            }
            Ok((OutputStream::Stderr, tail)) => {
                stderr_tail = Some(tail);
                received += 1;
            }
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => break,
        }
    }
    (stdout_tail, stderr_tail)
}

/// Join a reader that already delivered its tail; drop the handle of a reader
/// that is still blocked so it detaches until the pipe closes.
fn finish_reader(handle: thread::JoinHandle<()>, tail: Option<String>) -> String {
    match tail {
        Some(tail) => {
            let _ = handle.join();
            tail
        }
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};
    use std::time::Instant;

    fn run_python(python: &Path, code: &str, args: &[&str]) -> Result<String, String> {
        run_python_with_timeout(python, code, args, PYTHON_CHECK_TIMEOUT)
    }

    fn python() -> PathBuf {
        let output = Command::new("uv")
            .args(["python", "find"])
            .output()
            .expect("uv is required for settings tests");
        assert!(output.status.success());
        PathBuf::from(String::from_utf8(output.stdout).unwrap().trim())
    }

    fn write_plugin_named(root: &Path, directory: &str, id: &str, dependencies: &[&str]) {
        let dir = root.join(directory);
        std::fs::create_dir_all(&dir).unwrap();
        let dependencies = serde_json::to_string(dependencies).unwrap();
        std::fs::write(
            dir.join("plugin.yaml"),
            format!(
                r#"
schema_version: "0.1"
id: {id}
name: Demo Plugin
version: "0.0.1"
science:
  theory: theory.md
runner:
  kind: python
  entry: runner.py
  dependencies: {dependencies}
"#
            ),
        )
        .unwrap();
        std::fs::write(dir.join("theory.md"), "# Demo\n").unwrap();
        std::fs::write(dir.join("runner.py"), "").unwrap();
    }

    fn write_plugin(root: &Path, dependencies: &[&str]) {
        write_plugin_named(root, "demo", "test.demo", dependencies);
    }

    #[cfg(windows)]
    fn venv_python(venv: &Path) -> PathBuf {
        venv.join("Scripts").join("python.exe")
    }

    #[cfg(unix)]
    fn venv_python(venv: &Path) -> PathBuf {
        venv.join("bin").join("python")
    }

    /// Build an interpreter that hangs at startup. A virtual environment gives
    /// a real `python` executable whose `sitecustomize` sleeps far past any
    /// probe deadline, so the direct child is the process under test.
    fn hanging_python(root: &Path) -> (PathBuf, PathBuf) {
        let venv = root.join("hanging-python");
        let status = Command::new(python())
            .args(["-m", "venv", "--without-pip"])
            .arg(&venv)
            .status()
            .expect("failed to create the hanging interpreter");
        assert!(status.success(), "python -m venv failed");
        let fake = venv_python(&venv);
        let site = Command::new(&fake)
            .args([
                "-c",
                "import sys; print(next(p for p in sys.path if p.endswith('site-packages')))",
            ])
            .output()
            .expect("failed to locate the fake interpreter's site-packages");
        assert!(site.status.success());
        let site = PathBuf::from(String::from_utf8(site.stdout).unwrap().trim());
        std::fs::create_dir_all(&site).unwrap();
        let pid_path = site.join("started.pid");
        std::fs::write(
            site.join("sitecustomize.py"),
            "import os, pathlib, time\npathlib.Path(__file__).with_name('started.pid').write_text(str(os.getpid()))\ntime.sleep(60)\n",
        )
        .unwrap();
        (fake, pid_path)
    }

    fn process_is_running(pid: u32) -> bool {
        #[cfg(windows)]
        {
            let output = Command::new("tasklist")
                .args(["/FI", &format!("PID eq {pid}"), "/NH", "/FO", "CSV"])
                .output()
                .expect("tasklist failed");
            String::from_utf8_lossy(&output.stdout).contains(&format!("\"{pid}\""))
        }
        #[cfg(unix)]
        {
            let status = Command::new("kill").args(["-0", &pid.to_string()]).status();
            status.map(|status| status.success()).unwrap_or(false)
        }
    }

    #[test]
    fn check_python_env_times_out_and_stops_the_interpreter() {
        let temp = tempfile::tempdir().unwrap();
        let plugins = temp.path().join("plugins");
        write_plugin(&plugins, &["sys"]);
        let (fake, pid_path) = hanging_python(temp.path());
        let started = Instant::now();
        // The deadline must outlast interpreter startup: the fixture has to
        // boot the venv Python and write its pid before it can be killed, and
        // a short deadline would race that startup and panic on the fixture
        // precondition instead of testing the bounded wait.
        let deadline = Duration::from_secs(10);
        let error = check_python_env_with_timeout(Some(&fake), &plugins, "test.demo", deadline)
            .unwrap_err();
        let elapsed = started.elapsed();

        assert_eq!(error, "Python 环境检查超时（10 秒）");
        assert!(
            elapsed < deadline + PYTHON_READER_GRACE + Duration::from_secs(3),
            "waited {elapsed:?} for a hanging interpreter"
        );
        let pid: u32 = std::fs::read_to_string(&pid_path)
            .expect("the fake interpreter did not start")
            .trim()
            .parse()
            .expect("the fake interpreter reported an invalid pid");
        assert!(
            !process_is_running(pid),
            "the timed-out interpreter {pid} is still running"
        );
    }

    #[test]
    fn check_python_env_rejects_an_over_long_dependency_list() {
        let temp = tempfile::tempdir().unwrap();
        let plugins = temp.path().join("plugins");
        let dependencies: Vec<String> = (0..257).map(|index| format!("dep{index}")).collect();
        let dependencies: Vec<&str> = dependencies.iter().map(String::as_str).collect();
        write_plugin(&plugins, &dependencies);
        let state = AppState::new(temp.path().join("data"), plugins, Some(python())).unwrap();

        let error = check_python_env(
            state.python_path().as_deref(),
            &state.plugins_root,
            "test.demo",
        )
        .unwrap_err();
        assert_eq!(error, "plugin `test.demo` is not registered");
        let report = discover(&state.plugins_root).unwrap();
        assert!(report.errors[0].message.contains("at most 256 entries"));
    }

    #[test]
    fn persists_and_validates_interpreter() {
        let temp = tempfile::tempdir().unwrap();
        let state =
            AppState::new(temp.path().to_path_buf(), temp.path().join("plugins"), None).unwrap();
        assert!(update(
            &state,
            Some("does/not/exist".to_string()),
            None,
            Vec::new(),
            None
        )
        .is_err());
        let view = update(
            &state,
            Some(python().display().to_string()),
            Some(python().display().to_string()),
            vec!["-c".into(), "print(1)".into()],
            Some("test-model".to_string()),
        )
        .unwrap();
        assert!(view.agent_program.is_some());
        assert_eq!(view.agent_args.len(), 2);
        assert_eq!(view.agent_model.as_deref(), Some("test-model"));
        assert!(view.python.is_some());
        let reloaded =
            AppState::new(temp.path().to_path_buf(), temp.path().join("plugins"), None).unwrap();
        assert_eq!(reloaded.python_path(), Some(python()));
    }

    #[test]
    fn dependency_lookup_does_not_execute_the_name() {
        let temp = tempfile::tempdir().unwrap();
        let marker = temp.path().join("payload-executed");
        let marker = marker.display().to_string().replace('\\', "/");
        let payload =
            format!("os\nimport pathlib\npathlib.Path(\"{marker}\").write_text(\"executed\")");

        let result = run_python(
            &python(),
            "import importlib.util, sys; raise SystemExit(0 if importlib.util.find_spec(sys.argv[1]) else 1)",
            &[&payload],
        );

        assert!(result.is_err());
        assert!(!temp.path().join("payload-executed").exists());
    }

    #[test]
    fn check_python_env_rejects_injection_shapes_through_the_manifest() {
        let temp = tempfile::tempdir().unwrap();
        let plugins = temp.path().join("plugins");
        let marker = temp.path().join("payload-executed");
        let marker = marker.display().to_string().replace('\\', "/");
        let payloads = [
            "os; touch PWNED".to_string(),
            "$(touch PWNED)".to_string(),
            "`touch PWNED`".to_string(),
            format!("x' ; import os; os.system(\"touch {marker}\") ; '"),
            format!("os\nimport pathlib\npathlib.Path(\"{marker}\").write_text(\"executed\")"),
        ];
        for (index, payload) in payloads.iter().enumerate() {
            write_plugin_named(
                &plugins,
                &format!("payload-{index}"),
                &format!("test.payload{index}"),
                &[payload.as_str()],
            );
        }
        const MISSING: &str = "heron_test_dependency_does_not_exist";
        write_plugin_named(&plugins, "legit", "test.legit", &["sys", MISSING]);
        let state = AppState::new(temp.path().join("data"), plugins, Some(python())).unwrap();

        for index in 0..payloads.len() {
            let error = check_python_env(
                state.python_path().as_deref(),
                &state.plugins_root,
                &format!("test.payload{index}"),
            )
            .unwrap_err();
            assert_eq!(
                error,
                format!("plugin `test.payload{index}` is not registered")
            );
        }
        assert!(!temp.path().join("payload-executed").exists());
        let report = discover(&state.plugins_root).unwrap();
        assert_eq!(report.errors.len(), payloads.len());
        assert!(report
            .errors
            .iter()
            .all(|issue| issue.message.starts_with("runner.dependencies[")));

        let check = check_python_env(
            state.python_path().as_deref(),
            &state.plugins_root,
            "test.legit",
        )
        .unwrap();
        assert_eq!(check.missing, vec![MISSING]);
    }

    #[test]
    fn rejects_plugin_with_invalid_python_dependency() {
        let temp = tempfile::tempdir().unwrap();
        let plugins = temp.path().join("plugins");
        let marker = temp.path().join("payload-executed");
        let marker = marker.display().to_string().replace('\\', "/");
        // If the name reached `python -c "import {dependency}"`, these lines would
        // create the marker file.
        let payload =
            format!("os\nimport pathlib\npathlib.Path(\"{marker}\").write_text(\"executed\")");
        write_plugin(&plugins, &[payload.as_str()]);
        let state = AppState::new(temp.path().join("data"), plugins, Some(python())).unwrap();

        let error = check_python_env(
            state.python_path().as_deref(),
            &state.plugins_root,
            "test.demo",
        )
        .unwrap_err();
        assert!(!temp.path().join("payload-executed").exists());
        assert_eq!(error, "plugin `test.demo` is not registered");
        let report = discover(&state.plugins_root).unwrap();
        assert!(report.errors[0]
            .message
            .starts_with("runner.dependencies[0]:"));
    }

    #[test]
    fn check_python_env_requires_an_interpreter_and_a_registered_plugin() {
        let temp = tempfile::tempdir().unwrap();
        let plugins = temp.path().join("plugins");
        let state = AppState::new(temp.path().join("data"), plugins, None).unwrap();

        assert_eq!(
            check_python_env(None, &state.plugins_root, "test.demo").unwrap_err(),
            "请先在设置中配置 Python 解释器"
        );
        // An unregistered id is rejected before any interpreter runs, so the
        // placeholder path proves the command does not need a real Python.
        assert_eq!(
            check_python_env(
                Some(std::path::Path::new("unused-python")),
                &state.plugins_root,
                "test.demo",
            )
            .unwrap_err(),
            "plugin `test.demo` is not registered"
        );
    }

    #[test]
    fn run_python_times_out() {
        let started = Instant::now();
        let error = run_python_with_timeout(
            &python(),
            "import time; time.sleep(30)",
            &[],
            Duration::from_millis(300),
        )
        .unwrap_err();
        assert!(error.contains("超时"), "unexpected error: {error}");
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "timeout took {:?}",
            started.elapsed()
        );
        // The killed child left nothing behind: a normal invocation still works.
        let output = run_python(&python(), "print('ok')", &[]).unwrap();
        assert_eq!(output.trim(), "ok");
    }

    fn kill_process(pid: u32) {
        #[cfg(windows)]
        let _ = Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .output();
        #[cfg(unix)]
        let _ = Command::new("kill").args(["-9", &pid.to_string()]).output();
    }

    #[test]
    fn run_python_times_out_without_waiting_for_a_piped_descendant() {
        let temp = tempfile::tempdir().unwrap();
        let pid_path = temp.path().join("grandchild.pid");
        // The parent hangs past the deadline after spawning a grandchild that
        // inherits stdout and stderr and sleeps far longer than the deadline,
        // so the pipes stay open after the parent is killed. The deadline must
        // also outlast Python startup: the fixture has to start, spawn the
        // grandchild, and write its pid before the parent is killed, and a
        // short deadline would race that startup and panic on the fixture
        // precondition instead of testing the bounded wait.
        let code = "import pathlib, subprocess, sys, time; child = subprocess.Popen([sys.executable, '-c', 'import time; time.sleep(60)'], stdout=sys.stdout, stderr=sys.stderr); pathlib.Path(sys.argv[1]).write_text(str(child.pid)); time.sleep(60)";
        let python = python();
        let deadline = Duration::from_secs(10);
        let started = Instant::now();
        let result =
            run_python_with_timeout(&python, code, &[&pid_path.display().to_string()], deadline);
        let elapsed = started.elapsed();
        let pid = std::fs::read_to_string(&pid_path)
            .expect("fixture did not report the grandchild pid")
            .trim()
            .parse::<u32>()
            .expect("fixture reported an invalid grandchild pid");
        kill_process(pid);
        let error = result.unwrap_err();
        assert!(error.contains("超时"), "unexpected error: {error}");
        assert!(
            elapsed < deadline + PYTHON_READER_GRACE + Duration::from_secs(2),
            "waited {elapsed:?} for a piped descendant instead of returning after the deadline and grace"
        );
    }

    #[test]
    fn run_python_keeps_only_an_output_tail() {
        let output = run_python(
            &python(),
            "import sys; sys.stdout.write('x' * 1048576 + 'END')",
            &[],
        )
        .unwrap();
        assert!(
            output.len() <= PYTHON_OUTPUT_TAIL,
            "kept {} bytes",
            output.len()
        );
        assert!(output.ends_with("END"));
        assert!(std::str::from_utf8(output.as_bytes()).is_ok());
    }

    #[test]
    fn run_python_reports_a_nonzero_exit() {
        let error = run_python(
            &python(),
            "import sys; sys.stderr.write('boom'); raise SystemExit(1)",
            &[],
        )
        .unwrap_err();
        assert!(error.contains("boom"), "unexpected error: {error}");
    }

    #[test]
    fn reports_plugin_dependencies() {
        const MISSING: &str = "heron_test_dependency_does_not_exist";
        let temp = tempfile::tempdir().unwrap();
        let plugins = temp.path().join("plugins");
        let dependencies = ["numpy", "sys", MISSING];
        write_plugin(&plugins, &dependencies);
        let python = python();
        // The settings tests also run with a stock Python that has no NumPy.
        let numpy_available = Command::new(&python)
            .args([
                "-c",
                "from importlib.machinery import PathFinder; raise SystemExit(PathFinder.find_spec('numpy') is None)",
            ])
            .output()
            .unwrap()
            .status
            .success();
        let state = AppState::new(temp.path().join("data"), plugins, Some(python.clone())).unwrap();
        let check = check_python_env(
            state.python_path().as_deref(),
            &state.plugins_root,
            "test.demo",
        )
        .unwrap();

        assert_eq!(check.python, python.display().to_string());
        assert!(check
            .python_version
            .is_some_and(|version| !version.is_empty()));
        assert_eq!(check.dependencies, dependencies);
        assert_eq!(
            check.missing,
            if numpy_available {
                vec![MISSING]
            } else {
                vec!["numpy", MISSING]
            },
        );
    }
}
