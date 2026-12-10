use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use super::POLL_INTERVAL;

/// Bound for stopping a scope left by a previous Heron process.
///
/// Must outlast the scope's `TimeoutStopSec=5s`, exactly like the in-process
/// confirmation, so a slow stop is not reported as an unconfirmed lock.
pub const SCOPE_RECOVERY_TIMEOUT: Duration = Duration::from_secs(12);

/// Bound for one `systemctl` invocation inside the recovery deadline. It
/// matches the sd-bus timeout the live path passes to its children.
const SYSTEMCTL_TIMEOUT: Duration = Duration::from_secs(5);

/// A final state observation is always attempted, even when the stop request
/// consumed the whole budget; it must still be bounded.
const FINAL_STATE_TIMEOUT: Duration = Duration::from_millis(200);

/// Bound for collecting one captured stream after the process exited. A
/// descendant that inherited the pipe must not be able to hold the recovery.
const READER_TIMEOUT: Duration = Duration::from_millis(200);

struct ScopeState {
    inactive_or_absent: bool,
    populated: bool,
}

/// Stop a scope persisted by an earlier Heron process and verify that no
/// process remains in it.
///
/// A crash or force-kill leaves a transient user scope owned by the systemd
/// user manager rather than by Heron. Startup recovery calls this before it
/// classifies the run. A unit that is already gone counts as stopped. Only a
/// settled final state (`inactive`/`not-found` with an empty control group)
/// confirms cleanup; a stop request that fails is not evidence by itself.
pub fn stop_previous_scope(unit: &str) -> Result<(), String> {
    stop_previous_scope_with_timeout(unit, SCOPE_RECOVERY_TIMEOUT)
}

/// [`stop_previous_scope`] with an explicit deadline, used by startup
/// recovery and by tests that must not wait for the production bound.
pub fn stop_previous_scope_with_timeout(unit: &str, timeout: Duration) -> Result<(), String> {
    if !super::is_scope_unit(unit) {
        return Err(format!("refusing to recover non-Heron scope unit `{unit}`"));
    }
    let deadline = Instant::now() + timeout;
    // A stop failure is not evidence by itself: the unit may already be gone.
    // The settled state below decides, and each systemctl call is bounded so
    // a wedged manager cannot hold recovery past the deadline.
    let stop_timeout = deadline
        .saturating_duration_since(Instant::now())
        .min(SYSTEMCTL_TIMEOUT);
    if !stop_timeout.is_zero() {
        let _ = systemctl(&["stop", unit], stop_timeout);
    }
    let mut last_error = None;
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        let state_timeout = if remaining.is_zero() {
            FINAL_STATE_TIMEOUT
        } else {
            remaining.min(SYSTEMCTL_TIMEOUT)
        };
        match scope_state(unit, state_timeout) {
            Ok(state) if state.inactive_or_absent && !state.populated => return Ok(()),
            Ok(_) => {}
            Err(error) => last_error = Some(error),
        }
        if Instant::now() >= deadline {
            let detail = last_error
                .map(|error| format!(": {error}"))
                .unwrap_or_default();
            return Err(format!(
                "scope {unit} cleanup unconfirmed after {} ms{detail}",
                timeout.as_millis()
            ));
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        thread::sleep(POLL_INTERVAL.min(remaining));
    }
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
    let mut load = None;
    let mut active = None;
    let mut group = None;
    for line in value.lines() {
        if let Some(value) = line.strip_prefix("LoadState=") {
            load = Some(value);
        }
        if let Some(value) = line.strip_prefix("ActiveState=") {
            active = Some(value);
        }
        if let Some(value) = line.strip_prefix("ControlGroup=") {
            group = Some(value);
        }
    }
    let (Some(load), Some(active), Some(group)) = (load, active, group) else {
        return Err("systemd returned incomplete scope state".into());
    };
    Ok(ScopeState {
        // `systemctl show` reports an absent unit as not-found/inactive. A
        // unit that is still activating or reloading is not inactive.
        inactive_or_absent: load == "not-found" || active == "inactive" || active == "failed",
        populated: !group.is_empty(),
    })
}

fn systemctl(args: &[&str], timeout: Duration) -> Result<String, String> {
    let mut child = Command::new("systemctl")
        .env("SYSTEMD_BUS_TIMEOUT", "5s")
        .arg("--user")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("cannot contact systemd user manager: {error}"))?;
    let stdout = child.stdout.take().map(read_pipe);
    let stderr = child.stderr.take().map(read_pipe);
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {}
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("cannot wait for systemctl: {error}"));
            }
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!(
                "systemctl {} timed out after {} ms",
                args.join(" "),
                timeout.as_millis()
            ));
        }
        thread::sleep(remaining.min(Duration::from_millis(10)));
    };
    let stdout = collect(stdout);
    let stderr = collect(stderr);
    if !status.success() {
        let detail = String::from_utf8_lossy(&stderr).trim().to_string();
        return Err(if detail.is_empty() {
            format!("systemctl {} failed with {status}", args.join(" "))
        } else {
            format!("systemctl {} failed: {detail}", args.join(" "))
        });
    }
    String::from_utf8(stdout)
        .map_err(|error| format!("systemctl returned non-UTF-8 output: {error}"))
}

/// Read a captured stream on its own thread and deliver it through a bounded
/// channel, so a descendant that inherited the pipe cannot block recovery and
/// is not joined after the direct child is killed.
fn read_pipe<R: Read + Send + 'static>(mut pipe: R) -> Receiver<Vec<u8>> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = pipe.read_to_end(&mut bytes);
        let _ = sender.send(bytes);
    });
    receiver
}

fn collect(receiver: Option<Receiver<Vec<u8>>>) -> Vec<u8> {
    receiver
        .and_then(|receiver| receiver.recv_timeout(READER_TIMEOUT).ok())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};

    const CASE: &str = "HERON_SCOPE_RECOVERY_CASE";
    const FIXTURE: &str = "HERON_SCOPE_RECOVERY_FIXTURE";

    const FAKE_SYSTEMCTL: &str = r#"#!/bin/sh
fixture="$HERON_SCOPE_RECOVERY_FIXTURE"
case_name="$HERON_SCOPE_RECOVERY_CASE"
verb="$2"
unit="$3"
printf '%s %s\n' "$verb" "$unit" >> "$fixture/calls"
if [ "$verb" = "show" ]; then
  case "$case_name" in
    gone) printf 'LoadState=not-found\nActiveState=inactive\nControlGroup=\n' ;;
    stops)
      if [ -f "$fixture/stopped" ]; then
        printf 'LoadState=loaded\nActiveState=inactive\nControlGroup=\n'
      else
        printf 'LoadState=loaded\nActiveState=active\nControlGroup=/fixture\n'
      fi ;;
    stuck) printf 'LoadState=loaded\nActiveState=active\nControlGroup=/fixture\n' ;;
    hung) exec /bin/sleep 30 ;;
    unreadable) exit 1 ;;
    *) exit 1 ;;
  esac
  exit 0
elif [ "$verb" = "stop" ]; then
  case "$case_name" in
    gone) echo "Unit $unit not loaded." >&2; exit 5 ;;
    stops) : > "$fixture/stopped"; exit 0 ;;
    stuck) exit 0 ;;
    hung) exec /bin/sleep 30 ;;
    unreadable) exit 1 ;;
    *) exit 1 ;;
  esac
fi
exit 1
"#;

    fn fixture() -> tempfile::TempDir {
        let directory = tempfile::tempdir().unwrap();
        let systemctl = directory.path().join("systemctl");
        fs::write(&systemctl, FAKE_SYSTEMCTL).unwrap();
        fs::set_permissions(&systemctl, fs::Permissions::from_mode(0o755)).unwrap();
        directory
    }

    fn calls(fixture: &Path) -> String {
        fs::read_to_string(fixture.join("calls")).unwrap_or_default()
    }

    /// Runs one fake-systemctl scenario in a child process whose `PATH`
    /// contains only the fixture, mirroring the existing scope test harness.
    #[test]
    fn recovery_outcomes_are_decided_by_the_final_scope_state() {
        for case in [
            "gone",
            "stops",
            "stuck",
            "hung",
            "unreadable",
            "foreign-unit",
        ] {
            let fixture = fixture();
            let output = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "scope_recovery::tests::recovery_case",
                    "--nocapture",
                ])
                .env("PATH", fixture.path())
                .env(CASE, case)
                .env(FIXTURE, fixture.path())
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{case}: {}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            if case == "foreign-unit" {
                assert!(
                    !fixture.path().join("calls").exists(),
                    "the unit-name validator invoked systemctl"
                );
            }
        }
    }

    #[test]
    fn recovery_case() {
        let Some(case) = std::env::var_os(CASE) else {
            return;
        };
        let case = case.to_string_lossy().to_string();
        let fixture = PathBuf::from(std::env::var_os(FIXTURE).expect("fixture path"));
        let unit = super::super::scope_unit_for_run("recovery-test");
        if case == "foreign-unit" {
            let error =
                stop_previous_scope_with_timeout("--all", Duration::from_millis(100)).unwrap_err();
            assert!(error.contains("non-Heron"), "{error}");
            return;
        }
        let result = stop_previous_scope_with_timeout(&unit, Duration::from_millis(600));
        let recorded = calls(&fixture);
        match case.as_str() {
            "gone" => {
                assert!(result.is_ok(), "{result:?}");
                assert!(recorded.contains(&format!("stop {unit}")), "{recorded}");
                assert!(recorded.contains(&format!("show {unit}")), "{recorded}");
            }
            "stops" => {
                assert!(result.is_ok(), "{result:?}");
                assert!(recorded.contains(&format!("stop {unit}")), "{recorded}");
                assert!(fixture.join("stopped").exists());
            }
            "stuck" => {
                let error = result.unwrap_err();
                assert!(error.contains(&unit), "{error}");
                assert!(recorded.contains(&format!("stop {unit}")), "{recorded}");
                assert!(
                    recorded.matches(&format!("show {unit}")).count() >= 2,
                    "{recorded}"
                );
            }
            "hung" | "unreadable" => {
                let error = result.unwrap_err();
                assert!(error.contains(&unit), "{error}");
            }
            other => panic!("unknown case {other}"),
        }
    }
}
