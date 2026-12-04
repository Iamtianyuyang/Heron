use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::sleep;
use std::time::{Duration, Instant};

use heron_domain::manifest::{PluginManifest, Runner};
use heron_domain::protocol::{EventLine, ResultManifest, RunConfig};
use sha2::{Digest, Sha256};

#[cfg(target_os = "linux")]
mod linux_scope;
#[cfg(windows)]
mod windows_job;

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
    /// False means the caller must retain ownership until cleanup is confirmed.
    pub cleanup_confirmed: bool,
}

pub struct RunRequest<'a> {
    pub manifest: &'a PluginManifest,
    pub config: RunConfig,
    pub plugin_root: PathBuf,
    pub output_dir: PathBuf,
    pub python: Option<PathBuf>,
    pub cancel: Arc<AtomicBool>,
    /// Project runs require an isolated, verifiably stopped process scope.
    pub require_cleanup: bool,
}

pub fn execute(request: RunRequest<'_>) -> RunOutcome {
    match run(request) {
        Ok(outcome) => outcome,
        Err(error) => RunOutcome {
            status: RunStatus::Failed(error),
            exit_code: None,
            metrics: Default::default(),
            artifacts: Vec::new(),
            cleanup_confirmed: true,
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
    if request.require_cleanup {
        #[cfg(target_os = "linux")]
        {
            return linux_scope::run(command, request, stdout, stderr);
        }
        #[cfg(windows)]
        {
            return windows_job::run(command, request, stdout, stderr);
        }
        #[cfg(not(any(target_os = "linux", windows)))]
        {
            return Err("verified project process cleanup is unavailable on this platform".into());
        }
    }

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
            cleanup_confirmed: true,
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
                cleanup_confirmed: true,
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
        cleanup_confirmed: true,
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

pub(crate) fn strip_appimage_python_env(command: &mut Command) {
    let Some(appdir) = std::env::var_os("APPDIR").map(PathBuf::from) else {
        return;
    };
    if std::env::var_os("PYTHONHOME").is_some_and(|home| Path::new(&home).starts_with(&appdir)) {
        command.env_remove("PYTHONHOME");
    }
    if let Some(path) = std::env::var_os("PYTHONPATH") {
        match python_path_without_appdir(&path, &appdir) {
            None => command.env_remove("PYTHONPATH"),
            Some(cleaned) => command.env("PYTHONPATH", cleaned),
        };
    }
}

fn python_path_without_appdir(value: &OsStr, appdir: &Path) -> Option<OsString> {
    let entries: Vec<_> = std::env::split_paths(value).collect();
    let kept: Vec<_> = entries
        .iter()
        .filter(|entry| !entry.starts_with(appdir))
        .cloned()
        .collect();
    if kept.len() == entries.len() {
        return Some(value.to_os_string());
    }
    if kept.is_empty() {
        return None;
    }
    std::env::join_paths(kept).ok()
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
            strip_appimage_python_env(&mut command);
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
            strip_appimage_python_env(&mut command);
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
    let Ok(mut file) = File::open(path) else {
        return String::new();
    };
    let Ok(length) = file.metadata().map(|metadata| metadata.len()) else {
        return String::new();
    };
    tail_from(&mut file, length, limit)
}

fn tail_from<R: Read + Seek>(reader: &mut R, length: u64, limit: usize) -> String {
    // Read a margin past the limit so trimming trailing whitespace does not
    // consume the whole tail.
    const MARGIN: u64 = 64 * 1024;
    let window = (limit as u64).saturating_add(MARGIN).min(length);
    let start = length - window;
    if reader.seek(SeekFrom::Start(start)).is_err() {
        return String::new();
    }
    let mut bytes = Vec::with_capacity(window as usize);
    if reader.take(window).read_to_end(&mut bytes).is_err() {
        return String::new();
    }
    let first = bytes
        .iter()
        .position(|byte| (byte & 0xc0) != 0x80)
        .unwrap_or(bytes.len());
    let text = String::from_utf8_lossy(&bytes[first..]);
    let text = text.trim();
    if text.len() <= limit {
        return text.to_string();
    }
    let mut start = text.len() - limit;
    while !text.is_char_boundary(start) {
        start += 1;
    }
    text[start..].to_string()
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
        cleanup_confirmed: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Read, Seek, SeekFrom};
    use std::sync::atomic::AtomicBool;

    const FAKE: &str = include_str!("../tests/fixtures/fake_runner.py");

    struct CountingReader {
        inner: Cursor<Vec<u8>>,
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
    fn read_tail_keeps_utf8_boundaries() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("stderr.log");
        std::fs::write(&path, "中".repeat(800)).unwrap();
        let text = read_tail(&path, 2000);
        assert!(text.len() <= 2000);
        assert!(text.chars().all(|character| character == '中'));
        assert_eq!(read_tail(&directory.path().join("missing.log"), 2000), "");
    }

    #[test]
    fn read_tail_trims_text_and_keeps_the_limit() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("stderr.log");
        std::fs::write(&path, "  hello  \n").unwrap();
        assert_eq!(read_tail(&path, 5), "hello");
        assert_eq!(read_tail(&path, 4), "ello");
    }

    #[test]
    fn read_tail_reads_a_bounded_window() {
        let bytes = "中".repeat(400_000).into_bytes();
        let length = bytes.len() as u64;
        let mut reader = CountingReader {
            inner: Cursor::new(bytes),
            consumed: 0,
        };
        let text = tail_from(&mut reader, length, 2000);
        assert!(text.len() <= 2000);
        assert!(text.chars().all(|character| character == '中'));
        assert!(
            reader.consumed < length as usize,
            "read {} of {length} bytes",
            reader.consumed
        );
    }

    fn python() -> PathBuf {
        if let Some(path) = std::env::var_os("HERON_TEST_PYTHON") {
            return PathBuf::from(path);
        }
        let output = Command::new("uv")
            .args(["python", "find"])
            .output()
            .expect("uv is required to run execution tests");
        assert!(output.status.success(), "uv python find failed");
        PathBuf::from(String::from_utf8(output.stdout).unwrap().trim())
    }

    #[test]
    fn appimage_python_path_drops_bundled_entries() {
        let appdir = Path::new("appdir");
        let joined = std::env::join_paths([
            appdir.join("usr/share/pyshared"),
            PathBuf::from("system-python"),
        ])
        .unwrap();
        let cleaned = python_path_without_appdir(&joined, appdir).unwrap();
        let entries: Vec<_> = std::env::split_paths(&cleaned).collect();
        assert_eq!(entries, vec![PathBuf::from("system-python")]);
        let only_bundled = std::env::join_paths([appdir.join("usr/share/pyshared")]).unwrap();
        assert!(python_path_without_appdir(&only_bundled, appdir).is_none());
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
            require_cleanup: true,
        }
    }

    fn fixture_root() -> tempfile::TempDir {
        let directory = tempfile::tempdir().unwrap();
        fs::write(directory.path().join("fake_runner.py"), FAKE).unwrap();
        directory
    }

    fn tree_case(mode: &str, timeout: u64) {
        let root = fixture_root();
        let output = tempfile::tempdir().unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        let ready = output.path().join("descendant-ready");
        let flag = cancel.clone();
        let cancel_mode = mode == "tree-cancel";
        let watcher = std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(8);
            while !ready.exists() && Instant::now() < deadline {
                sleep(Duration::from_millis(20));
            }
            if cancel_mode && ready.exists() {
                flag.store(true, Ordering::Relaxed);
            }
            ready.exists()
        });
        let result = execute(request(
            &manifest(timeout),
            root.path(),
            output.path(),
            mode,
            cancel,
        ));
        assert!(watcher.join().unwrap(), "descendant did not start");
        match mode {
            "tree-cancel" => assert_eq!(result.status, RunStatus::Canceled),
            "tree-timeout" => assert!(
                matches!(result.status, RunStatus::Failed(ref e) if e.contains("timed out"))
            ),
            _ => assert_eq!(result.status, RunStatus::Succeeded),
        }
        fs::write(output.path().join("release-descendant"), "go").unwrap();
        let marker = output.path().join("descendant-wrote");
        let deadline = Instant::now() + Duration::from_secs(2);
        while !marker.exists() && Instant::now() < deadline {
            sleep(Duration::from_millis(20));
        }
        assert!(!marker.exists(), "descendant continued after {mode}");
    }

    #[test]
    fn descendants_stop_after_parent_exit() {
        tree_case("tree-exit", 30);
    }
    #[test]
    fn descendants_stop_after_cancellation() {
        tree_case("tree-cancel", 30);
    }
    #[test]
    fn descendants_stop_after_timeout() {
        tree_case("tree-timeout", 2);
    }
    #[cfg(target_os = "linux")]
    #[test]
    fn scope_stops_descendant_that_escapes_process_group() {
        tree_case("tree-escape", 30);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_scope_cleanup_is_decided_by_final_state() {
        use std::os::unix::fs::PermissionsExt;
        if let Some(mode) = std::env::var_os("HERON_SCOPE_FAILURE_CASE") {
            let mode = mode.to_string_lossy().to_string();
            let root = fixture_root();
            let output = tempfile::tempdir().unwrap();
            let cancel = Arc::new(AtomicBool::new(false));
            let ready = std::env::var_os("HERON_SCOPE_READY").map(PathBuf::from);
            if mode == "stop" || mode == "pre-registration-cancel" {
                let flag = cancel.clone();
                let ready = ready.clone().expect("ready path");
                std::thread::spawn(move || {
                    let deadline = Instant::now() + Duration::from_secs(5);
                    while !ready.exists() && Instant::now() < deadline {
                        sleep(Duration::from_millis(10));
                    }
                    flag.store(true, Ordering::Relaxed);
                });
            }
            let result = execute(request(
                &manifest(30),
                root.path(),
                output.path(),
                "ok",
                cancel,
            ));
            match mode.as_str() {
                "unavailable" | "no-systemctl" => {
                    assert!(matches!(result.status, RunStatus::Failed(_)), "{result:?}");
                    assert!(result.cleanup_confirmed, "no unit existed: {result:?}");
                    if let Some(ready) = ready {
                        assert!(!ready.exists(), "launcher ran without a user manager");
                    }
                }
                "stop" => {
                    assert!(matches!(result.status, RunStatus::Failed(_)), "{result:?}");
                    assert!(!result.cleanup_confirmed, "{result:?}");
                }
                "unobserved" => {
                    assert_eq!(result.status, RunStatus::Succeeded, "{result:?}");
                    assert!(result.cleanup_confirmed, "{result:?}");
                    assert!(!fs::read_to_string(output.path().join("stderr.log"))
                        .unwrap()
                        .contains("cannot"));
                }
                "pre-registration-cancel" => {
                    let fixture = PathBuf::from(std::env::var_os("HERON_SCOPE_FIXTURE").unwrap());
                    // Outlast the fixture's delayed registration so a late unit
                    // cannot appear after the assertions below.
                    sleep(Duration::from_millis(3500));
                    let registered = fixture.join("registered").exists();
                    if result.cleanup_confirmed {
                        assert!(
                            !registered,
                            "cleanup was confirmed while a late scope still exists"
                        );
                    } else {
                        assert!(matches!(result.status, RunStatus::Failed(_)), "{result:?}");
                        let message = format!("{:?}", result.status);
                        assert!(
                            message.contains("scope heron-run-"),
                            "missing unit/recovery info: {message}"
                        );
                    }
                    // A late runner must never coexist with confirmed cleanup.
                    assert!(
                        !(result.cleanup_confirmed && fixture.join("ran").exists() && registered),
                        "late runner survived confirmed cleanup"
                    );
                }
                "launch-failure" => {
                    assert!(matches!(result.status, RunStatus::Failed(_)), "{result:?}");
                    assert!(result.cleanup_confirmed, "{result:?}");
                    let message = format!("{:?}", result.status);
                    assert!(message.contains("systemd-run exited"), "{message}");
                }
                other => panic!("unknown mode {other}"),
            }
            return;
        }
        for mode in [
            "unavailable",
            "no-systemctl",
            "stop",
            "unobserved",
            "launch-failure",
            "pre-registration-cancel",
        ] {
            let fixture = tempfile::tempdir().unwrap();
            let ready = fixture.path().join("launched");
            let systemctl = fixture.path().join("systemctl");
            let launcher = fixture.path().join("systemd-run");
            let (launcher_script, systemctl_script): (&str, Option<&str>) = match mode {
                "unavailable" => (
                    "#!/bin/sh
: > \"$HERON_SCOPE_READY\"
exec /bin/sleep 30
",
                    Some("#!/bin/sh
exit 1
"),
                ),
                "no-systemctl" => (
                    "#!/bin/sh
: > \"$HERON_SCOPE_READY\"
exec /bin/sleep 30
",
                    None,
                ),
                "stop" => (
                    "#!/bin/sh
: > \"$HERON_SCOPE_READY\"
exec /bin/sleep 30
",
                    Some("#!/bin/sh
case \"$2\" in show-environment) exit 0;; show) printf 'LoadState=loaded\nActiveState=active\nControlGroup=/fake\n';; stop) exit 1;; esac
"),
                ),
                "unobserved" => (
                    "#!/bin/sh
while [ \"$#\" -gt 0 ] && [ \"$1\" != \"--\" ]; do shift; done
shift
exec \"$@\"
",
                    Some("#!/bin/sh
case \"$2\" in show-environment) exit 0;; show) printf 'LoadState=not-found\nActiveState=inactive\nControlGroup=\n';; stop) echo \"Unit not loaded.\" >&2; exit 1;; esac
"),
                ),
                "pre-registration-cancel" => (
                    "#!/bin/sh
: > \"$HERON_SCOPE_READY\"
/bin/sleep 3
: > \"$HERON_SCOPE_FIXTURE/registered\"
while [ \"$#\" -gt 0 ] && [ \"$1\" != \"--\" ]; do shift; done
shift
: > \"$HERON_SCOPE_FIXTURE/ran\"
exec \"$@\"
",
                    Some("#!/bin/sh
case \"$2\" in
  show-environment) exit 0;;
  show) if [ -f \"$HERON_SCOPE_FIXTURE/registered\" ]; then printf 'ActiveState=active\nControlGroup=/fixture\n'; else printf 'ActiveState=inactive\nControlGroup=\n'; fi;;
  stop) if [ -f \"$HERON_SCOPE_FIXTURE/registered\" ]; then /bin/rm -f \"$HERON_SCOPE_FIXTURE/registered\"; exit 0; else exit 1; fi;;
esac
"),
                ),
                _ => (
                    "#!/bin/sh
echo 'Failed to connect to bus' >&2
exit 3
",
                    Some("#!/bin/sh
case \"$2\" in show-environment) exit 0;; show) printf 'LoadState=not-found\nActiveState=inactive\nControlGroup=\n';; stop) exit 1;; esac
"),
                ),
            };
            if let Some(script) = systemctl_script {
                fs::write(&systemctl, script).unwrap();
                fs::set_permissions(&systemctl, fs::Permissions::from_mode(0o755)).unwrap();
            }
            fs::write(&launcher, launcher_script).unwrap();
            fs::set_permissions(&launcher, fs::Permissions::from_mode(0o755)).unwrap();
            let child = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "tests::linux_scope_cleanup_is_decided_by_final_state",
                    "--nocapture",
                ])
                .env("PATH", fixture.path())
                .env("HERON_TEST_PYTHON", python())
                .env("HERON_SCOPE_FAILURE_CASE", mode)
                .env("HERON_SCOPE_READY", &ready)
                .env("HERON_SCOPE_FIXTURE", fixture.path())
                .output()
                .unwrap();
            assert!(
                child.status.success(),
                "{mode}: {}{}",
                String::from_utf8_lossy(&child.stdout),
                String::from_utf8_lossy(&child.stderr)
            );
        }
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
