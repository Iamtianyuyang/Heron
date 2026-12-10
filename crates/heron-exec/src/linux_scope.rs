use std::fs::File;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use super::{outcome, verify_results, RunOutcome, RunRequest, RunStatus, POLL_INTERVAL};

// Must outlast TimeoutStopSec=5s, otherwise a slow stop is reported as a lock
// even though systemd is still terminating the scope.
const CLEANUP_CONFIRM_TIMEOUT: Duration = Duration::from_secs(12);
// SYSTEMD_BUS_TIMEOUT bounds sd-bus method calls, not a wedged systemctl or a
// stop that waits for the job to finish; the outer deadline is what keeps a
// hung user manager from blocking the run worker forever.
const SYSTEMCTL_TIMEOUT: Duration = Duration::from_secs(10);
const SYSTEMCTL_OUTPUT_LIMIT: usize = 64 * 1024;

fn wait_bounded(child: &mut Child, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return true,
            Ok(None) => {}
            Err(_) => return false,
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(POLL_INTERVAL);
    }
}

fn systemctl(args: &[&str]) -> Result<String, String> {
    let mut child = Command::new("systemctl")
        .env("SYSTEMD_BUS_TIMEOUT", "5s")
        .arg("--user")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot contact systemd user manager: {e}"))?;
    let deadline = Instant::now() + SYSTEMCTL_TIMEOUT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {}
            Err(error) => return Err(format!("cannot wait for systemctl: {error}")),
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            if !wait_bounded(&mut child, Duration::from_secs(2)) {
                eprintln!(
                    "heron-exec: systemctl {} did not exit after kill; abandoning the wait",
                    args.join(" ")
                );
            }
            return Err(format!(
                "systemctl {} timed out after {}s",
                args.join(" "),
                SYSTEMCTL_TIMEOUT.as_secs()
            ));
        }
        std::thread::sleep(POLL_INTERVAL);
    };
    // The child has exited, so its pipe write ends are closed; the reads below
    // cannot join a blocked reader while the process is still alive.
    let stdout = match child.stdout.take() {
        Some(pipe) => super::read_at_most(pipe, SYSTEMCTL_OUTPUT_LIMIT)
            .map_err(|error| format!("cannot read systemctl output: {error}"))?,
        None => Vec::new(),
    };
    let stderr = match child.stderr.take() {
        Some(pipe) => super::read_at_most(pipe, SYSTEMCTL_OUTPUT_LIMIT)
            .map_err(|error| format!("cannot read systemctl error output: {error}"))?,
        None => Vec::new(),
    };
    if !status.success() {
        return Err(format!(
            "systemctl failed: {}",
            String::from_utf8_lossy(&stderr).trim()
        ));
    }
    String::from_utf8(stdout).map_err(|e| e.to_string())
}

/// The final scope state is authoritative for cleanup, but an inactive unit
/// with no cgroup is only proof of termination once the launcher can no longer
/// register it (or the unit was actually observed).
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

/// systemd-run registers the unit asynchronously. Killing it before the stop
/// request closes the pre-registration window in which a canceled run could
/// still start its runner after an apparently clean "not found" state.
fn kill_launcher(child: &mut Child) {
    // SAFETY: the launcher was started in its own process group; SIGKILL cannot
    // be handled, so it cannot register the scope after this call.
    unsafe {
        libc::kill(-(child.id() as i32), libc::SIGKILL);
    }
    let _ = child.kill();
}

/// True once the unit exists in any state, including a populated or active
/// one. An absent, inactive unit is not evidence that a scope ever existed.
fn observe_scope(unit: &str) -> bool {
    scope_state(unit)
        .map(|state| state.populated || !state.inactive_or_absent)
        .unwrap_or(false)
}

fn confirm_stopped(
    unit: &str,
    observed: bool,
    launcher_reaped: bool,
    aborted: bool,
) -> Result<(), String> {
    let deadline = Instant::now() + CLEANUP_CONFIRM_TIMEOUT;
    let mut last_stop = Instant::now();
    loop {
        match scope_state(unit) {
            Ok(state) if state.inactive_or_absent && !state.populated => {
                if observed || (!aborted && launcher_reaped) {
                    return Ok(());
                }
                if !aborted {
                    return Err(format!(
                        "scope {unit} was never observed and the launcher has not exited; cannot confirm cleanup"
                    ));
                }
                // An aborted run may still have a queued registration. Never
                // confirm it merely because the launcher is gone; keep watching
                // and stopping any late unit until the full deadline expires.
                if Instant::now() >= deadline {
                    return Err(format!(
                        "scope {unit} was never observed; cleanup is unconfirmed and the project stays blocked"
                    ));
                }
            }
            Ok(state) => {
                // Registration may still land after the launcher was killed
                // while its request was in flight. Stop any unit that appears
                // instead of waiting for the deadline with a live scope.
                if last_stop.elapsed() >= Duration::from_millis(500) {
                    let _ = systemctl(&["stop", unit]);
                    last_stop = Instant::now();
                }
                if Instant::now() >= deadline {
                    return Err(format!(
                        "scope {unit} still active after stop (active={}, populated={})",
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
    let unit = super::scope_unit_for_run(&request.run_id);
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
    super::strip_appimage_python_env(&mut launcher);
    let mut child = launcher
        .spawn()
        .map_err(|e| format!("cannot start systemd scope: {e}"))?;
    let timeout = Duration::from_secs(request.manifest.runner.timeout_seconds());
    let deadline = Instant::now() + timeout;
    let mut cancelled = false;
    let mut timed_out = false;
    let mut observed = false;
    let mut launcher_status = None;
    let mut launch_error = None;
    loop {
        if !observed {
            observed = observe_scope(&unit);
        }
        if request.cancel.load(Ordering::Relaxed) {
            cancelled = true;
            // A cancel can arrive while the previous observation query was in
            // flight. Observe again before the stop request so a unit that
            // registered during that window is not mistaken for an aborted,
            // never-observed scope, which is never confirmed.
            if !observed {
                observed = observe_scope(&unit);
            }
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

    // Stop the launcher first whenever the run did not end by itself. Only then
    // may an unobserved inactive/empty state count as evidence of no runner.
    if cancelled || timed_out || launch_error.is_some() {
        kill_launcher(&mut child);
    }
    // A stop failure is not evidence by itself: the unit may have exited while
    // the stop request was in flight. The settled final state decides.
    let stop = systemctl(&["stop", &unit]);
    let aborted = cancelled || timed_out || launch_error.is_some();
    let launcher_reaped = wait_bounded(&mut child, Duration::from_secs(5));
    if !launcher_reaped {
        eprintln!(
            "heron-exec: scope launcher for {unit} did not exit within 5s; abandoning the wait"
        );
    }
    let cleanup = confirm_stopped(&unit, observed, launcher_reaped, aborted);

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
