use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use super::scope_io::{collect, spawn_reader, wait_bounded, READER_TIMEOUT};
use super::{POLL_INTERVAL, SYSTEMCTL_OUTPUT_LIMIT};

/// Bound for stopping a scope left by a previous Heron process.
///
/// Must outlast the scope's `TimeoutStopSec=5s`, exactly like the in-process
/// confirmation, so a slow stop is not reported as an unconfirmed lock. The
/// same window is used to watch for a `systemd-run` registration that was
/// already queued when the previous process died.
pub const SCOPE_RECOVERY_TIMEOUT: Duration = Duration::from_secs(12);

/// Bound for one `systemctl` invocation inside the recovery deadline. It
/// matches the sd-bus timeout the live path passes to its children.
const SYSTEMCTL_TIMEOUT: Duration = Duration::from_secs(5);

/// A final state observation is always attempted, even when the stop request
/// consumed the whole budget; it must still be bounded.
const FINAL_STATE_TIMEOUT: Duration = Duration::from_millis(200);

/// A stop request is repeated at most this often while a unit stays active.
const STOP_RETRY_INTERVAL: Duration = Duration::from_millis(500);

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
///
/// `systemd-run` registers its unit asynchronously, and the previous process
/// may have died with a registration request still queued. An absent unit is
/// therefore watched for the whole recovery window: a unit that appears is
/// stopped again, mirroring the live path, and only a unit that stays absent
/// or inactive for that window is accepted as already gone.
pub fn stop_previous_scope(unit: &str) -> Result<(), String> {
    stop_previous_scope_with_timeout(unit, SCOPE_RECOVERY_TIMEOUT)
}

/// Timeout for one scope-state observation inside a deadline.
///
/// The remaining budget caps the call, but never below
/// [`FINAL_STATE_TIMEOUT`]: a call started with only a few milliseconds left
/// would always time out and turn a settled state into a verification error.
fn observation_timeout(remaining: Duration) -> Duration {
    remaining.min(SYSTEMCTL_TIMEOUT).max(FINAL_STATE_TIMEOUT)
}

/// [`stop_previous_scope`] with an explicit deadline, used by startup
/// recovery and by tests that must not wait for the production bound.
pub fn stop_previous_scope_with_timeout(unit: &str, timeout: Duration) -> Result<(), String> {
    if !super::is_scope_unit(unit) {
        return Err(format!("refusing to recover non-Heron scope unit `{unit}`"));
    }
    let deadline = Instant::now() + timeout;
    let stop_timeout = deadline
        .saturating_duration_since(Instant::now())
        .min(SYSTEMCTL_TIMEOUT);
    let mut observed = false;
    let mut last_stop = Instant::now();
    if !stop_timeout.is_zero() {
        // A successful stop proves the unit existed, so a later inactive state
        // is evidence of its cleanup. A failed stop may mean the unit never
        // registered, or that a registration request is still queued.
        observed = systemctl(&["stop", unit], stop_timeout).is_ok();
        last_stop = Instant::now();
    }
    // Whether the most recent observation saw an inactive or absent unit; it
    // is assigned on every branch below.
    let mut settled;
    let mut last_error = None;
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        let state_timeout = observation_timeout(remaining);
        match scope_state(unit, state_timeout) {
            Ok(state) if state.inactive_or_absent && !state.populated => {
                if observed {
                    return Ok(());
                }
                // An unobserved clean state can be a queued registration that
                // has not landed yet. Keep watching instead of releasing the
                // marker before the recovery window proves the unit absent.
                settled = true;
                last_error = None;
            }
            Ok(state) => {
                observed = true;
                settled = false;
                let now = Instant::now();
                let remaining = deadline.saturating_duration_since(now);
                if last_stop.elapsed() >= STOP_RETRY_INTERVAL && !remaining.is_zero() {
                    // Mirror the live path: a unit that appears while polling
                    // is stopped again instead of being waited out.
                    let _ = systemctl(&["stop", unit], remaining.min(SYSTEMCTL_TIMEOUT));
                    last_stop = Instant::now();
                    continue;
                }
                if now >= deadline {
                    return Err(format!(
                        "scope {unit} still active after stop (active={}, populated={})",
                        !state.inactive_or_absent, state.populated
                    ));
                }
            }
            Err(error) => {
                settled = false;
                last_error = Some(error);
            }
        }
        if Instant::now() >= deadline {
            if settled {
                // The unit stayed absent or inactive for the whole recovery
                // window, so an already-gone unit still counts as stopped.
                return Ok(());
            }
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
                if !wait_bounded(&mut child, Duration::from_secs(2)) {
                    eprintln!(
                        "heron-exec: systemctl {} did not exit after kill; abandoning the wait",
                        args.join(" ")
                    );
                }
                return Err(format!("cannot wait for systemctl: {error}"));
            }
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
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
        thread::sleep(remaining.min(Duration::from_millis(10)));
    };
    // The direct child exited, but a descendant can still hold the pipes open.
    // The readers are collected under a bound and never joined.
    let stdout = collect(stdout, READER_TIMEOUT);
    let stderr = collect(stderr, READER_TIMEOUT);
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};
    use std::time::SystemTime;

    const CASE: &str = "HERON_SCOPE_RECOVERY_CASE";
    const FIXTURE: &str = "HERON_SCOPE_RECOVERY_FIXTURE";

    /// A deadline that has almost expired must not shrink the final state
    /// observation to a few milliseconds: that call would always time out and
    /// report a verification error instead of the settled state.
    #[test]
    fn a_short_final_budget_still_gets_a_full_observation() {
        assert_eq!(observation_timeout(Duration::ZERO), FINAL_STATE_TIMEOUT);
        assert_eq!(
            observation_timeout(Duration::from_millis(4)),
            FINAL_STATE_TIMEOUT
        );
        assert_eq!(
            observation_timeout(Duration::from_secs(2)),
            Duration::from_secs(2)
        );
        assert_eq!(
            observation_timeout(Duration::from_secs(60)),
            SYSTEMCTL_TIMEOUT
        );
    }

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
    late-registration)
      if [ -f "$fixture/registered" ]; then
        if [ -f "$fixture/stopped" ]; then
          printf 'LoadState=loaded\nActiveState=inactive\nControlGroup=\n'
        else
          printf 'LoadState=loaded\nActiveState=active\nControlGroup=/fixture\n'
        fi
      else
        printf 'LoadState=not-found\nActiveState=inactive\nControlGroup=\n'
      fi ;;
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
    late-registration)
      if [ ! -f "$fixture/registered" ]; then
        echo "Unit $unit not loaded." >&2
        exit 5
      fi
      : > "$fixture/stopped"
      exit 0 ;;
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
            "late-registration",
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
        if case == "late-registration" {
            // The unit's registration is queued while recovery starts and
            // lands only after the first state observations.
            let path = fixture.clone();
            thread::spawn(move || {
                thread::sleep(Duration::from_millis(150));
                fs::write(path.join("registered"), "").unwrap();
            });
        }
        let timeout = if case == "late-registration" {
            Duration::from_millis(1200)
        } else {
            Duration::from_millis(600)
        };
        let result = stop_previous_scope_with_timeout(&unit, timeout);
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
            "late-registration" => {
                assert!(result.is_ok(), "{result:?}");
                // Let a broken implementation confirm early and release the
                // marker while the late registration lands.
                thread::sleep(Duration::from_millis(300));
                assert!(fixture.join("registered").exists());
                assert!(
                    fixture.join("stopped").exists(),
                    "recovery confirmed before re-stopping the late unit"
                );
                assert!(
                    recorded.matches(&format!("stop {unit}")).count() >= 2,
                    "the appearing unit was not stopped again: {recorded}"
                );
            }
            "hung" | "unreadable" => {
                let error = result.unwrap_err();
                assert!(error.contains(&unit), "{error}");
            }
            other => panic!("unknown case {other}"),
        }
    }

    // Shared with the live-path tests: one probe, one explicit skip message.
    use crate::linux_scope::probe_user_manager;

    fn process_alive(pid: i32) -> bool {
        // SAFETY: signal 0 only performs existence and permission checks.
        unsafe { libc::kill(pid, 0) == 0 }
    }

    /// Removes the real scope and its launcher even when an assertion fails.
    struct RealScope {
        unit: String,
        launcher: Option<std::process::Child>,
    }

    impl Drop for RealScope {
        fn drop(&mut self) {
            // The unit may already be gone after a successful stop; keep the
            // expected "Unit ... not loaded." failure out of passing output.
            let _ = Command::new("systemctl")
                .args(["--user", "stop", &self.unit])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            if let Some(mut launcher) = self.launcher.take() {
                let _ = launcher.kill();
                // A killed launcher can still refuse to exit; never leave the
                // test run blocked on it. Bounded like every other wait.
                let _ = wait_bounded(&mut launcher, Duration::from_secs(5));
            }
        }
    }

    #[test]
    fn stops_a_real_transient_scope_and_its_child() {
        if let Err(reason) = probe_user_manager() {
            println!("skipping real transient scope test: {reason}");
            return;
        }
        let directory = tempfile::tempdir().unwrap();
        let pid_file = directory.path().join("child.pid");
        let unit = super::super::scope_unit_for_run(&format!(
            "real-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .map(|duration| duration.as_millis())
                .unwrap_or_default()
        ));
        let launcher = Command::new("systemd-run")
            .args([
                "--user",
                "--scope",
                "--quiet",
                "--unit",
                &unit,
                "--property=KillMode=control-group",
                "--property=TimeoutStopSec=5s",
                "--",
                "/bin/sh",
                "-c",
                "sleep 60 & echo $! > \"$HERON_REAL_SCOPE_PID\"; wait",
            ])
            .env("HERON_REAL_SCOPE_PID", &pid_file)
            .spawn()
            .expect("start a real transient scope");
        let scope = RealScope {
            unit: unit.clone(),
            launcher: Some(launcher),
        };
        let deadline = Instant::now() + Duration::from_secs(15);
        while !pid_file.is_file() {
            assert!(
                Instant::now() < deadline,
                "the real scope did not start its child"
            );
            thread::sleep(Duration::from_millis(20));
        }
        let child_pid: i32 = fs::read_to_string(&pid_file)
            .unwrap()
            .trim()
            .parse()
            .expect("child pid");
        assert!(
            process_alive(child_pid),
            "the scope child must be running before the stop"
        );

        let started = Instant::now();
        stop_previous_scope(&unit).expect("the real scope must be stopped and verified");
        let elapsed = started.elapsed();
        assert!(
            elapsed < SCOPE_RECOVERY_TIMEOUT + Duration::from_secs(5),
            "real scope recovery took {elapsed:?}"
        );

        let output = Command::new("systemctl")
            .args([
                "--user",
                "show",
                &unit,
                "-p",
                "LoadState",
                "-p",
                "ActiveState",
                "-p",
                "ControlGroup",
            ])
            .output()
            .expect("read the settled unit state");
        let text = String::from_utf8_lossy(&output.stdout);
        assert!(
            text.contains("ActiveState=inactive")
                || text.contains("ActiveState=failed")
                || text.contains("LoadState=not-found"),
            "unit still active after confirmed cleanup: {text}"
        );
        assert!(
            text.lines().any(|line| line == "ControlGroup="),
            "control group still populated after confirmed cleanup: {text}"
        );
        let deadline = Instant::now() + Duration::from_secs(5);
        while process_alive(child_pid) && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(20));
        }
        assert!(
            !process_alive(child_pid),
            "scope child {child_pid} survived confirmed cleanup"
        );
        drop(scope);
    }
}
