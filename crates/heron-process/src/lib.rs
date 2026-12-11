use std::io;
use std::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command, ExitStatus};
use std::time::{Duration, Instant};

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(unix)]
use unix as platform;
#[cfg(windows)]
use windows as platform;

#[cfg(windows)]
pub use windows::job;

const CLEANUP_TIMEOUT: Duration = Duration::from_secs(5);
const POLL_INTERVAL: Duration = Duration::from_millis(20);
#[cfg(test)]
static TEST_ATTACH_DELAY_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// A process tree that can be terminated as one unit.
///
/// On Windows this is a Job Object created with
/// `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`. On Unix it is the process group
/// created for the direct child.
pub struct Containment {
    inner: platform::Containment,
}

impl Containment {
    /// Prepare a command so its process starts inside a new containment
    /// boundary.
    ///
    /// On Windows the process starts suspended. Call [`Self::attach`] with the
    /// returned pid before waiting for output; this is what closes the window
    /// in which the process could spawn a descendant outside the job.
    pub fn prepare(command: &mut Command) {
        platform::prepare(command);
    }

    /// Attach a process created from a prepared command to its containment.
    ///
    /// On Windows this creates the Job Object, assigns the still-suspended
    /// process, and only then resumes it.
    pub fn attach(pid: u32) -> io::Result<Self> {
        platform::Containment::attach(pid).map(|inner| Self { inner })
    }

    /// Terminate every process still in the containment.
    ///
    /// On Unix a group whose signal was delivered is signaled at most once;
    /// later calls only observe it. The group id can be reused after the tree
    /// empties, so a retained boundary must never signal such a group again.
    /// A signal that failed (for example with `EPERM`) is not latched and is
    /// retried by the next call.
    pub fn terminate(&self) -> io::Result<()> {
        self.inner.terminate()
    }

    /// Whether the containment currently has no processes. A caller that
    /// retained the containment after a failed cleanup can poll this to
    /// confirm the tree later, instead of treating the one failure as
    /// permanent.
    pub fn is_empty(&self) -> io::Result<bool> {
        self.inner.is_empty()
    }

    /// Wait until the containment reports no active processes.
    pub fn wait_for_empty(&self, timeout: Duration) -> io::Result<()> {
        let deadline = Instant::now() + timeout;
        loop {
            if self.inner.is_empty()? {
                return Ok(());
            }
            if Instant::now() >= deadline {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "contained process tree is still active",
                ));
            }
            std::thread::sleep(POLL_INTERVAL);
        }
    }
}

/// A direct child whose descendants remain attached to it.
pub struct ContainedChild {
    child: Child,
    /// `None` once `Drop` has closed the boundary; dropping it is what makes
    /// the Windows job's kill-on-close take effect before the final wait.
    containment: Option<Containment>,
    cleaned: bool,
}

impl ContainedChild {
    /// Spawn a command inside a new containment boundary.
    pub fn spawn(command: &mut Command) -> io::Result<Self> {
        Containment::prepare(command);
        let child = command.spawn()?;
        match Containment::attach(child.id()) {
            Ok(containment) => Ok(Self {
                child,
                containment: Some(containment),
                cleaned: false,
            }),
            Err(error) => {
                let mut child = child;
                let _ = child.kill();
                if wait_with_timeout(&mut child, CLEANUP_TIMEOUT).is_none() {
                    eprintln!(
                        "heron-process: direct child {} did not exit within {:?} after a failed attach; abandoning the wait",
                        child.id(),
                        CLEANUP_TIMEOUT
                    );
                }
                Err(error)
            }
        }
    }

    /// Spawn with a deadline that also covers containment attach.
    ///
    /// If attach does not finish in time the direct child is killed and the
    /// late attach result is dropped, which closes any job it created.
    pub fn spawn_bounded(command: &mut Command, timeout: Duration) -> io::Result<Self> {
        use std::sync::mpsc;
        let deadline = Instant::now() + timeout;
        Containment::prepare(command);
        let mut child = command.spawn()?;
        let pid = child.id();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            #[cfg(test)]
            std::thread::sleep(Duration::from_millis(
                TEST_ATTACH_DELAY_MS.load(std::sync::atomic::Ordering::Relaxed),
            ));
            let _ = sender.send(Containment::attach(pid));
        });
        let remaining = deadline.saturating_duration_since(Instant::now());
        match receiver.recv_timeout(remaining) {
            Ok(Ok(containment)) => Ok(Self {
                child,
                containment: Some(containment),
                cleaned: false,
            }),
            Ok(Err(error)) => {
                let _ = child.kill();
                let _ = wait_with_timeout(
                    &mut child,
                    deadline.saturating_duration_since(Instant::now()),
                );
                Err(error)
            }
            Err(_) => {
                let _ = child.kill();
                let _ = wait_with_timeout(
                    &mut child,
                    deadline
                        .saturating_duration_since(Instant::now())
                        .min(Duration::from_secs(2)),
                );
                Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "containment attach exceeded the deadline",
                ))
            }
        }
    }

    fn boundary(&self) -> &Containment {
        self.containment
            .as_ref()
            .expect("the containment boundary is present until drop")
    }

    pub fn id(&self) -> u32 {
        self.child.id()
    }

    pub fn take_stdin(&mut self) -> Option<ChildStdin> {
        self.child.stdin.take()
    }

    pub fn take_stdout(&mut self) -> Option<ChildStdout> {
        self.child.stdout.take()
    }

    pub fn take_stderr(&mut self) -> Option<ChildStderr> {
        self.child.stderr.take()
    }

    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        self.child.try_wait()
    }

    /// Wait up to `CLEANUP_TIMEOUT` for the direct child to exit.
    ///
    /// A containment must not block its owner forever on a child that refuses
    /// to exit; callers that need a longer wait poll [`Self::try_wait`]. The
    /// error is [`io::ErrorKind::TimedOut`] when the child is still running.
    pub fn wait(&mut self) -> io::Result<ExitStatus> {
        wait_with_timeout(&mut self.child, CLEANUP_TIMEOUT).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::TimedOut,
                format!(
                    "direct child {} did not exit within {:?}",
                    self.child.id(),
                    CLEANUP_TIMEOUT
                ),
            )
        })
    }

    /// Wait up to `timeout` for the direct child to exit without terminating
    /// the containment.
    pub fn wait_for_exit(&mut self, timeout: Duration) -> io::Result<Option<ExitStatus>> {
        let deadline = Instant::now() + timeout;
        loop {
            if let Some(status) = self.child.try_wait()? {
                return Ok(Some(status));
            }
            if Instant::now() >= deadline {
                return Ok(None);
            }
            std::thread::sleep(POLL_INTERVAL);
        }
    }

    /// Terminate the whole tree and wait for the direct child and the
    /// containment to settle.
    ///
    /// Returns the direct child's status when it could be observed. Any
    /// failure to confirm an empty containment is returned as an error.
    pub fn terminate(&mut self) -> Result<Option<ExitStatus>, String> {
        if self.cleaned {
            return Ok(None);
        }
        let terminated = self.boundary().terminate();
        let mut status = wait_with_timeout(&mut self.child, CLEANUP_TIMEOUT);
        if status.is_none() {
            let _ = self.child.kill();
            status = wait_with_timeout(&mut self.child, CLEANUP_TIMEOUT);
            if status.is_none() {
                eprintln!(
                    "heron-process: direct child {} did not exit within {:?}; abandoning the wait",
                    self.child.id(),
                    CLEANUP_TIMEOUT
                );
            }
        }
        let empty = self
            .boundary()
            .wait_for_empty(CLEANUP_TIMEOUT)
            .map_err(|error| error.to_string());
        // An empty containment is the confirmation that matters. A failed
        // terminate call against an already-empty tree is not a cleanup
        // failure, and reporting it as one would keep the caller's run
        // registered forever.
        let (confirmed, cleanup) =
            classify_cleanup(terminated.map_err(|error| error.to_string()), empty);
        self.cleaned = confirmed;
        cleanup.map(|()| status)
    }

    /// Terminate and confirm cleanup within one shared deadline.
    pub fn terminate_bounded(&mut self, timeout: Duration) -> Result<Option<ExitStatus>, String> {
        if self.cleaned {
            return Ok(None);
        }
        let deadline = Instant::now() + timeout;
        let terminated = self.boundary().terminate();
        let mut status = self
            .wait_for_exit(deadline.saturating_duration_since(Instant::now()))
            .map_err(|error| error.to_string())?;
        if status.is_none() {
            let _ = self.child.kill();
            status = self
                .wait_for_exit(deadline.saturating_duration_since(Instant::now()))
                .map_err(|error| error.to_string())?;
        }
        let empty = self
            .boundary()
            .wait_for_empty(deadline.saturating_duration_since(Instant::now()))
            .map_err(|error| error.to_string());
        let (confirmed, cleanup) =
            classify_cleanup(terminated.map_err(|error| error.to_string()), empty);
        self.cleaned = confirmed;
        cleanup.map(|()| status)
    }

    /// Clean up after an exited child within a shared deadline.
    pub fn cleanup_after_exit_bounded(&mut self, timeout: Duration) -> Result<(), String> {
        if self.cleaned {
            return Ok(());
        }
        match self.child.try_wait() {
            Ok(Some(_)) => {}
            Ok(None) => return Err(
                "the direct child has not exited; terminate it instead of cleaning up after exit"
                    .into(),
            ),
            Err(error) => return Err(format!("cannot reap the direct child: {error}")),
        }
        let deadline = Instant::now() + timeout;
        if self
            .boundary()
            .is_empty()
            .map_err(|error| error.to_string())?
        {
            self.cleaned = true;
            return Ok(());
        }
        let terminated = self
            .boundary()
            .terminate()
            .map_err(|error| error.to_string());
        let empty = self
            .boundary()
            .wait_for_empty(deadline.saturating_duration_since(Instant::now()))
            .map_err(|error| error.to_string());
        let (confirmed, cleanup) = classify_cleanup(terminated, empty);
        self.cleaned = confirmed;
        cleanup
    }

    /// Clean up descendants after the direct child exited normally.
    ///
    /// The direct child is reaped first (through `try_wait`) so its zombie no
    /// longer counts as a populated group. A child that is still running is
    /// misuse of this helper: the caller must terminate it instead.
    pub fn cleanup_after_exit(&mut self) -> Result<(), String> {
        if self.cleaned {
            return Ok(());
        }
        match self.child.try_wait() {
            Ok(Some(_)) => {}
            Ok(None) => return Err(
                "the direct child has not exited; terminate it instead of cleaning up after exit"
                    .into(),
            ),
            Err(error) => return Err(format!("cannot reap the direct child: {error}")),
        }
        if self
            .boundary()
            .is_empty()
            .map_err(|error| error.to_string())?
        {
            self.cleaned = true;
            return Ok(());
        }
        // Empty is the goal; a failed terminate against an already-empty
        // tree must not be reported as unconfirmed cleanup.
        let terminated = self
            .boundary()
            .terminate()
            .map_err(|error| error.to_string());
        let empty = self
            .boundary()
            .wait_for_empty(CLEANUP_TIMEOUT)
            .map_err(|error| error.to_string());
        let (confirmed, cleanup) = classify_cleanup(terminated, empty);
        self.cleaned = confirmed;
        cleanup
    }
}

impl Drop for ContainedChild {
    fn drop(&mut self) {
        if !self.cleaned {
            if let Some(containment) = self.containment.as_ref() {
                let _ = containment.terminate();
            }
            // Close the containment before waiting: on Windows the job handle
            // carries kill-on-close, so it must not stay open while the direct
            // child refuses to exit.
            drop(self.containment.take());
            if wait_with_timeout(&mut self.child, CLEANUP_TIMEOUT).is_none() {
                eprintln!(
                    "heron-process: direct child {} did not exit within {:?} during drop; abandoning the wait",
                    self.child.id(),
                    CLEANUP_TIMEOUT
                );
            }
        }
    }
}

/// Wait up to `timeout` for a spawned child to exit without blocking.
///
/// Returns `None` when the child is still running at the deadline or the wait
/// itself fails. Callers use this after a kill so a child that cannot be
/// reaped never blocks the request, the shutdown, or `Drop`.
pub fn wait_with_timeout(child: &mut Child, timeout: Duration) -> Option<ExitStatus> {
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status),
            Ok(None) => {}
            Err(_) => return None,
        }
        if Instant::now() >= deadline {
            return None;
        }
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// Classify a cleanup attempt from its terminate and empty-boundary results.
///
/// The empty-boundary check is the confirmation that matters: a failed
/// terminate call against a tree that is already gone is not a cleanup
/// failure, and reporting it as one would keep a session, run, or catalog
/// probe registered forever. Returns whether cleanup is confirmed and the
/// error to report when it is not.
pub fn classify_cleanup(
    terminated: Result<(), String>,
    empty: Result<(), String>,
) -> (bool, Result<(), String>) {
    let confirmed = empty.is_ok();
    let result = match (terminated, empty) {
        (_, Ok(())) => Ok(()),
        (Err(terminate), Err(empty)) => Err(format!("{terminate}; {empty}")),
        (Ok(()), Err(empty)) => Err(empty),
    };
    (confirmed, result)
}

#[cfg(test)]
mod tests {
    use super::{classify_cleanup, wait_with_timeout, TEST_ATTACH_DELAY_MS};
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    fn long_running() -> Command {
        #[cfg(windows)]
        let mut command = {
            let mut command = Command::new("cmd");
            command.args(["/c", "ping", "-n", "30", "127.0.0.1"]);
            command
        };
        #[cfg(unix)]
        let mut command = {
            let mut command = Command::new("sh");
            command.args(["-c", "sleep 30"]);
            command
        };
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        command
    }

    fn quick_exit() -> Command {
        #[cfg(windows)]
        let mut command = {
            let mut command = Command::new("cmd");
            command.args(["/c", "exit", "0"]);
            command
        };
        #[cfg(unix)]
        let mut command = {
            let mut command = Command::new("sh");
            command.args(["-c", "exit 0"]);
            command
        };
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        command
    }

    #[test]
    fn bounded_spawn_times_out_during_a_slow_attach() {
        TEST_ATTACH_DELAY_MS.store(1000, std::sync::atomic::Ordering::Relaxed);
        let mut command = if cfg!(windows) {
            let mut command = std::process::Command::new("cmd");
            command.args(["/C", "ping -n 60 127.0.0.1 > NUL"]);
            command
        } else {
            let mut command = std::process::Command::new("sh");
            command.args(["-c", "sleep 60"]);
            command
        };
        let started = Instant::now();
        let result = super::ContainedChild::spawn_bounded(&mut command, Duration::from_millis(100));
        TEST_ATTACH_DELAY_MS.store(0, std::sync::atomic::Ordering::Relaxed);
        assert_eq!(result.err().unwrap().kind(), std::io::ErrorKind::TimedOut);
        assert!(started.elapsed() < Duration::from_millis(500));
    }

    #[test]
    fn a_wait_with_timeout_abandons_a_running_child() {
        let mut child = long_running().spawn().unwrap();
        let started = Instant::now();
        assert!(wait_with_timeout(&mut child, Duration::from_millis(100)).is_none());
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "the bounded wait blocked for {:?}",
            started.elapsed()
        );
        let _ = child.kill();
        let _ = child.wait();
    }

    #[test]
    fn a_wait_with_timeout_observes_an_exit() {
        let mut child = quick_exit().spawn().unwrap();
        assert!(wait_with_timeout(&mut child, Duration::from_secs(10)).is_some());
    }

    #[test]
    fn an_empty_boundary_confirms_cleanup_even_when_terminate_fails() {
        let (confirmed, cleanup) = classify_cleanup(Err("terminate failed".into()), Ok(()));
        assert!(confirmed);
        assert!(cleanup.is_ok());
    }

    #[test]
    fn an_active_boundary_keeps_cleanup_unconfirmed() {
        let (confirmed, cleanup) = classify_cleanup(Ok(()), Err("still active".into()));
        assert!(!confirmed);
        assert_eq!(cleanup.unwrap_err(), "still active");

        let (confirmed, cleanup) =
            classify_cleanup(Err("terminate failed".into()), Err("still active".into()));
        assert!(!confirmed);
        assert_eq!(cleanup.unwrap_err(), "terminate failed; still active");

        let (confirmed, cleanup) = classify_cleanup(Ok(()), Ok(()));
        assert!(confirmed);
        assert!(cleanup.is_ok());
    }
}
