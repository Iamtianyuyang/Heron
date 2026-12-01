use std::fs::File;
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use super::{outcome, verify_results, RunOutcome, RunRequest, RunStatus, POLL_INTERVAL};

static NEXT_SCOPE: AtomicU64 = AtomicU64::new(0);

fn systemctl(args: &[&str]) -> Result<String, String> {
    let output = Command::new("systemctl")
        .env("SYSTEMD_BUS_TIMEOUT", "5s")
        .arg("--user")
        .args(args)
        .output()
        .map_err(|e| format!("cannot contact systemd user manager: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "systemctl failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    String::from_utf8(output.stdout).map_err(|e| e.to_string())
}

/// The final scope state is authoritative for cleanup. A unit that was never
/// observed, or that disappears between `stop` and the state query, still
/// proves no processes remain when it is inactive with no cgroup.
struct ScopeState {
    inactive_or_absent: bool,
    populated: bool,
}

fn scope_state(unit: &str) -> Result<ScopeState, String> {
    let value = systemctl(&[
        "show",
        unit,
        "-p",
        "LoadState",
        "-p",
        "ActiveState",
        "-p",
        "ControlGroup",
    ])?;
    let mut active = None;
    let mut group = None;
    for line in value.lines() {
        if let Some(value) = line.strip_prefix("ActiveState=") {
            active = Some(value);
        }
        if let Some(value) = line.strip_prefix("ControlGroup=") {
            group = Some(value);
        }
    }
    let (Some(active), Some(group)) = (active, group) else {
        return Err("systemd returned incomplete scope state".into());
    };
    Ok(ScopeState {
        inactive_or_absent: active == "inactive" || active == "failed",
        populated: !group.is_empty(),
    })
}

fn confirm_stopped(unit: &str) -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match scope_state(unit) {
            Ok(state) if state.inactive_or_absent && !state.populated => return Ok(()),
            Ok(state) => {
                if Instant::now() >= deadline {
                    return Err(format!(
                        "scope still active after stop (active={}, populated={})",
                        !state.inactive_or_absent, state.populated
                    ));
                }
            }
            Err(error) => {
                if Instant::now() >= deadline {
                    return Err(format!("cannot verify scope cleanup: {error}"));
                }
            }
        }
        std::thread::sleep(POLL_INTERVAL);
    }
}

pub(super) fn run(
    command: Command,
    request: RunRequest<'_>,
    stdout: File,
    stderr: File,
) -> Result<RunOutcome, String> {
    // Refuse before launch when the user manager is unavailable; no unit exists,
    // so there is nothing to clean up.
    systemctl(&["show-environment"])?;
    if request.cancel.load(Ordering::Relaxed) {
        return Ok(outcome(RunStatus::Canceled, None));
    }
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_nanos();
    let unit = format!(
        "heron-run-{}-{nonce}-{}.scope",
        std::process::id(),
        NEXT_SCOPE.fetch_add(1, Ordering::Relaxed)
    );
    let mut launcher = Command::new("systemd-run");
    launcher
        .args([
            "--user",
            "--scope",
            "--quiet",
            "--unit",
            &unit,
            "--property=KillMode=control-group",
            "--property=TimeoutStopSec=5s",
            "--",
        ])
        .arg(command.get_program())
        .args(command.get_args())
        .current_dir(&request.plugin_root)
        .stdout(Stdio::from(stdout))
        .stderr(Stdio::from(stderr))
        .env("SYSTEMD_BUS_TIMEOUT", "5s")
        .process_group(0);
    let mut child = launcher
        .spawn()
        .map_err(|e| format!("cannot start systemd scope: {e}"))?;
    let timeout = Duration::from_secs(request.manifest.runner.timeout_seconds());
    let deadline = Instant::now() + timeout;
    let mut cancelled = false;
    let mut timed_out = false;
    let mut launcher_status = None;
    let mut launch_error = None;
    loop {
        if request.cancel.load(Ordering::Relaxed) {
            cancelled = true;
            break;
        }
        if Instant::now() >= deadline {
            timed_out = true;
            break;
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                launcher_status = Some(status);
                break;
            }
            Ok(None) => {}
            Err(error) => {
                launch_error = Some(format!("cannot wait for scope launcher: {error}"));
                break;
            }
        }
        std::thread::sleep(POLL_INTERVAL);
    }

    // A stop failure is not evidence by itself: the unit may have exited while
    // the stop request was in flight. The settled final state decides.
    let stop = systemctl(&["stop", &unit]);
    let cleanup = confirm_stopped(&unit);
    if child.try_wait().ok().flatten().is_none() {
        let _ = child.kill();
    }
    let _ = child.wait();

    if let Err(error) = cleanup {
        let mut result = outcome(
            RunStatus::Failed(format!("scope cleanup unconfirmed: {error}")),
            None,
        );
        result.cleanup_confirmed = false;
        return Ok(result);
    }
    if cancelled {
        return Ok(outcome(RunStatus::Canceled, None));
    }
    if timed_out {
        return Ok(outcome(
            RunStatus::Failed(format!("timed out after {} seconds", timeout.as_secs())),
            None,
        ));
    }
    if let Some(error) = launch_error {
        return Ok(outcome(RunStatus::Failed(error), None));
    }
    let status = launcher_status.map(|status| status.code()).unwrap_or(None);
    if status != Some(0) {
        let stderr = super::read_tail(&request.output_dir.join("stderr.log"), 2000);
        let stop_hint = stop.err().map(|e| format!(" ({e})")).unwrap_or_default();
        return Ok(outcome(
            RunStatus::Failed(format!(
                "systemd-run exited with status {status:?}: {stderr}{stop_hint}"
            )),
            status,
        ));
    }
    verify_results(request.manifest, &request.output_dir, status)
}
