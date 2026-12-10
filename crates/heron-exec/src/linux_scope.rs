use std::fs::File;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use super::scope_io::{collect, spawn_reader, wait_bounded, READER_TIMEOUT};
use super::{
    outcome, verify_results, RunOutcome, RunRequest, RunStatus, POLL_INTERVAL,
    SYSTEMCTL_OUTPUT_LIMIT,
};

// Must outlast TimeoutStopSec=5s, otherwise a slow stop is reported as a lock
// even though systemd is still terminating the scope.
const CLEANUP_CONFIRM_TIMEOUT: Duration = Duration::from_secs(12);
// SYSTEMD_BUS_TIMEOUT bounds sd-bus method calls, not a wedged systemctl or a
// stop that waits for the job to finish; the outer deadline is what keeps a
// hung user manager from blocking the run worker forever.
const SYSTEMCTL_TIMEOUT: Duration = Duration::from_secs(10);
// A final state observation is always attempted, even when the abort budget
// is spent; it must still be bounded.
const FINAL_STATE_TIMEOUT: Duration = Duration::from_millis(200);
// A stop request is repeated at most this often while a unit stays active.
const STOP_RETRY_INTERVAL: Duration = Duration::from_millis(500);
// Total budget for stopping and verifying the scope after an abort decision
// (cancel, timeout, or launcher wait error). It must outlast TimeoutStopSec=5s
// and leave room for a bounded stop request plus confirmation polls. The
// cancel-time re-observation is part of this budget: the deadline is created
// when the abort decision is made, before that observation runs. The desktop
// close wait is derived from this value plus one already in-flight systemctl
// call through `CANCEL_CLEANUP_WORST_CASE`; the two must stay coherent, or a
// wedged manager is reported as a close timeout while cleanup is progressing.
const CANCEL_CLEANUP_BUDGET: Duration = Duration::from_secs(20);
// Bound for the launcher to exit after it was killed.
const LAUNCHER_WAIT: Duration = Duration::from_secs(5);

fn systemctl(args: &[&str], timeout: Duration) -> Result<String, String> {
    let mut child = Command::new("systemctl")
        .env("SYSTEMD_BUS_TIMEOUT", "5s")
        .arg("--user")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot contact systemd user manager: {e}"))?;
    let stdout = child
        .stdout
        .take()
        .map(|pipe| spawn_reader(pipe, SYSTEMCTL_OUTPUT_LIMIT));
    let stderr = child
        .stderr
        .take()
        .map(|pipe| spawn_reader(pipe, SYSTEMCTL_OUTPUT_LIMIT));
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {}
            Err(error) => {
                let _ = child.kill();
                let _ = wait_bounded(&mut child, Duration::from_secs(2));
                return Err(format!("cannot wait for systemctl: {error}"));
            }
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
                "systemctl {} timed out after {} ms",
                args.join(" "),
                timeout.as_millis()
            ));
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        std::thread::sleep(POLL_INTERVAL.min(remaining));
    };
    // The direct child exited, but a descendant can still hold the pipes open.
    // The readers are collected under a bound and never joined, so a lingering
    // descendant cannot block this call past its deadline.
    let stdout = collect(stdout, READER_TIMEOUT);
    let stderr = collect(stderr, READER_TIMEOUT);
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

fn scope_state(unit: &str, timeout: Duration) -> Result<ScopeState, String> {
    let value = systemctl(
        &[
            "show",
            unit,
            "-p",
            "LoadState",
            "-p",
            "ActiveState",
            "-p",
            "ControlGroup",
        ],
        timeout,
    )?;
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
fn observe_scope(unit: &str, timeout: Duration) -> bool {
    scope_state(unit, timeout)
        .map(|state| state.populated || !state.inactive_or_absent)
        .unwrap_or(false)
}

/// Timeout for one scope-state observation inside a deadline.
///
/// The remaining budget caps the call, but never below
/// [`FINAL_STATE_TIMEOUT`]: a call started with only a few milliseconds left
/// would always time out and turn a settled state into a verification error.
fn observation_timeout(remaining: Duration) -> Duration {
    remaining.min(SYSTEMCTL_TIMEOUT).max(FINAL_STATE_TIMEOUT)
}

/// Confirm that the scope is gone.
///
/// `abort_deadline` bounds the whole abort cleanup. Every remaining call is
/// capped by the time left, and one short final observation still runs after
/// the budget is spent. The fail-safe rule is unchanged: a scope is never
/// reported confirmed while it may still be live.
fn confirm_stopped(
    unit: &str,
    observed: bool,
    launcher_reaped: bool,
    aborted: bool,
    abort_deadline: Option<Instant>,
) -> Result<(), String> {
    let confirm_deadline = abort_deadline
        .map(|deadline| deadline.min(Instant::now() + CLEANUP_CONFIRM_TIMEOUT))
        .unwrap_or_else(|| Instant::now() + CLEANUP_CONFIRM_TIMEOUT);
    let mut last_stop = Instant::now();
    loop {
        let remaining = confirm_deadline.saturating_duration_since(Instant::now());
        let state_timeout = observation_timeout(remaining);
        match scope_state(unit, state_timeout) {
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
                if Instant::now() >= confirm_deadline {
                    return Err(format!(
                        "scope {unit} was never observed; cleanup is unconfirmed and the project stays blocked"
                    ));
                }
            }
            Ok(state) => {
                // Registration may still land after the launcher was killed
                // while its request was in flight. Stop any unit that appears
                // instead of waiting for the deadline with a live scope.
                let now = Instant::now();
                let remaining = confirm_deadline.saturating_duration_since(now);
                if last_stop.elapsed() >= STOP_RETRY_INTERVAL && !remaining.is_zero() {
                    let _ = systemctl(&["stop", unit], remaining.min(SYSTEMCTL_TIMEOUT));
                    last_stop = Instant::now();
                    continue;
                }
                if now >= confirm_deadline {
                    return Err(format!(
                        "scope {unit} still active after stop (active={}, populated={})",
                        !state.inactive_or_absent, state.populated
                    ));
                }
            }
            Err(error) => {
                if Instant::now() >= confirm_deadline {
                    // Keep the unit in the message: the project run stays
                    // blocked on this scope, and the operator needs its name
                    // even when the last call itself failed.
                    return Err(format!("scope {unit}: cannot verify cleanup: {error}"));
                }
            }
        }
        let remaining = confirm_deadline.saturating_duration_since(Instant::now());
        std::thread::sleep(POLL_INTERVAL.min(remaining));
    }
}

/// Probe the real systemd user manager with a transient scope.
///
/// Tests that need a live manager call this and print an explicit skip when it
/// fails, so an environment without a user manager cannot pass a scope test
/// without ever starting a runner.
#[cfg(test)]
pub(super) fn probe_user_manager() -> Result<(), String> {
    match Command::new("systemd-run")
        .args(["--user", "--scope", "--quiet", "true"])
        .status()
    {
        Ok(status) if status.success() => Ok(()),
        Ok(status) => {
            let state = Command::new("systemctl")
                .args(["--user", "is-system-running"])
                .output()
                .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string())
                .unwrap_or_else(|error| format!("unavailable: {error}"));
            Err(format!(
                "systemd-run --user --scope exited with {status}; systemctl --user is-system-running reported `{state}`"
            ))
        }
        Err(error) => Err(format!("cannot run systemd-run: {error}")),
    }
}

pub(super) fn run(
    command: Command,
    request: RunRequest<'_>,
    deadline: Instant,
    stdout: File,
    stderr: File,
) -> Result<RunOutcome, String> {
    // Refuse before launch when the user manager is unavailable; no unit exists,
    // so there is nothing to clean up.
    systemctl(&["show-environment"], SYSTEMCTL_TIMEOUT)?;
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
    let mut cancelled = false;
    let mut timed_out = false;
    let mut observed = false;
    let mut launcher_status = None;
    let mut launch_error = None;
    // Created at the abort decision itself, not after the loop: the
    // cancel-time re-observation below is part of the same budget, so a cancel
    // that arrives during an in-flight query cannot add a second uncapped call
    // before the budget starts.
    let mut abort_deadline = None;
    loop {
        // Check cancellation before the query so a cancel request is not
        // delayed by a full state read; the re-observation below still covers
        // a unit that registered while an earlier query was in flight.
        if request.cancel.load(Ordering::Relaxed) {
            cancelled = true;
            let abort_at = Instant::now() + CANCEL_CLEANUP_BUDGET;
            abort_deadline = Some(abort_at);
            // A cancel can arrive while the previous observation query was in
            // flight. Observe again before the stop request so a unit that
            // registered during that window is not mistaken for an aborted,
            // never-observed scope, which is never confirmed. The observation
            // runs inside the abort budget.
            if !observed {
                let remaining = abort_at.saturating_duration_since(Instant::now());
                observed = observe_scope(&unit, observation_timeout(remaining));
            }
            break;
        }
        if !observed {
            observed = observe_scope(&unit, SYSTEMCTL_TIMEOUT);
        }
        if Instant::now() >= deadline {
            timed_out = true;
            abort_deadline = Some(Instant::now() + CANCEL_CLEANUP_BUDGET);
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
                abort_deadline = Some(Instant::now() + CANCEL_CLEANUP_BUDGET);
                break;
            }
        }
        std::thread::sleep(POLL_INTERVAL);
    }

    // Stop the launcher first whenever the run did not end by itself. Only then
    // may an unobserved inactive/empty state count as evidence of no runner.
    let aborted = cancelled || timed_out || launch_error.is_some();
    if aborted {
        kill_launcher(&mut child);
    }
    // One deadline bounds every remaining step of an abort cleanup, so the
    // desktop close wait (derived from CANCEL_CLEANUP_WORST_CASE) outlasts the
    // whole path instead of reporting a timeout while cleanup is progressing.
    // Every abort decision above records it; the fallback keeps a future
    // decision bounded even if it does not.
    let abort_deadline =
        abort_deadline.or_else(|| aborted.then(|| Instant::now() + CANCEL_CLEANUP_BUDGET));
    let stop_timeout = abort_deadline
        .map(|deadline| {
            deadline
                .saturating_duration_since(Instant::now())
                .min(SYSTEMCTL_TIMEOUT)
        })
        .unwrap_or(SYSTEMCTL_TIMEOUT);
    // A stop failure is not evidence by itself: the unit may have exited while
    // the stop request was in flight. The settled final state decides.
    let stop = if stop_timeout.is_zero() {
        Err("cleanup budget exhausted before the stop request".to_string())
    } else {
        systemctl(&["stop", &unit], stop_timeout)
    };
    let launcher_timeout = abort_deadline
        .map(|deadline| {
            deadline
                .saturating_duration_since(Instant::now())
                .min(LAUNCHER_WAIT)
        })
        .unwrap_or(LAUNCHER_WAIT);
    let launcher_reaped = wait_bounded(&mut child, launcher_timeout);
    if !launcher_reaped {
        eprintln!(
            "heron-exec: scope launcher for {unit} did not exit within {:?}; abandoning the wait",
            launcher_timeout
        );
    }
    let cleanup = confirm_stopped(&unit, observed, launcher_reaped, aborted, abort_deadline);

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

#[cfg(test)]
mod tests {
    use super::{
        observation_timeout, CANCEL_CLEANUP_BUDGET, FINAL_STATE_TIMEOUT, SYSTEMCTL_TIMEOUT,
    };

    /// A deadline that has almost expired must not shrink the final state
    /// observation to a few milliseconds: that call would always time out and
    /// report a verification error instead of the settled state.
    #[test]
    fn a_short_final_budget_still_gets_a_full_observation() {
        assert_eq!(
            observation_timeout(std::time::Duration::ZERO),
            FINAL_STATE_TIMEOUT
        );
        assert_eq!(
            observation_timeout(std::time::Duration::from_millis(4)),
            FINAL_STATE_TIMEOUT
        );
        assert_eq!(
            observation_timeout(std::time::Duration::from_secs(2)),
            std::time::Duration::from_secs(2)
        );
        assert_eq!(
            observation_timeout(std::time::Duration::from_secs(60)),
            SYSTEMCTL_TIMEOUT
        );
    }

    /// The desktop close wait is derived from `CANCEL_CLEANUP_WORST_CASE`, so
    /// that constant must equal the real serial composition: one `systemctl`
    /// call already in flight when the cancel is observed, the abort budget
    /// (which now includes the cancel-time re-observation), and a margin. If
    /// either side of the derivation changes alone, a wedged manager would be
    /// reported as a close timeout while cleanup is still progressing, or the
    /// close dialog would wait after cleanup already finished.
    #[test]
    fn the_worst_case_close_wait_covers_the_abort_budget() {
        assert_eq!(
            crate::CANCEL_CLEANUP_WORST_CASE,
            CANCEL_CLEANUP_BUDGET + SYSTEMCTL_TIMEOUT + std::time::Duration::from_secs(5),
            "CANCEL_CLEANUP_WORST_CASE must be one in-flight call plus the abort budget plus the margin"
        );
    }
}
