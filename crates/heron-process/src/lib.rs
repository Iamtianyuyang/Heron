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
    containment: Containment,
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
                containment,
                cleaned: false,
            }),
            Err(error) => {
                let mut child = child;
                let _ = child.kill();
                let _ = child.wait();
                Err(error)
            }
        }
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

    pub fn wait(&mut self) -> io::Result<ExitStatus> {
        self.child.wait()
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
        let terminated = self.containment.terminate();
        let mut status = wait_with_timeout(&mut self.child, CLEANUP_TIMEOUT);
        if status.is_none() {
            let _ = self.child.kill();
            status = self.child.wait().ok();
        }
        let empty = self
            .containment
            .wait_for_empty(CLEANUP_TIMEOUT)
            .map_err(|error| error.to_string());
        // An empty containment is the confirmation that matters. A failed
        // terminate call against an already-empty tree is not a cleanup
        // failure, and reporting it as one would keep the caller's run
        // registered forever.
        self.cleaned = empty.is_ok();
        match (terminated, empty) {
            (_, Ok(())) => Ok(status),
            (Err(error), Err(empty)) => Err(format!("{error}; {empty}")),
            (Ok(()), Err(empty)) => Err(empty),
        }
    }

    /// Clean up descendants after the direct child exited normally.
    pub fn cleanup_after_exit(&mut self) -> Result<(), String> {
        if self.cleaned {
            return Ok(());
        }
        if self
            .containment
            .is_empty()
            .map_err(|error| error.to_string())?
        {
            self.cleaned = true;
            return Ok(());
        }
        // Empty is the goal; a failed terminate against an already-empty
        // tree must not be reported as unconfirmed cleanup.
        let _ = self.containment.terminate();
        self.containment
            .wait_for_empty(CLEANUP_TIMEOUT)
            .map_err(|error| error.to_string())?;
        self.cleaned = true;
        Ok(())
    }
}

impl Drop for ContainedChild {
    fn drop(&mut self) {
        if !self.cleaned {
            let _ = self.containment.terminate();
            let _ = self.child.wait();
        }
    }
}

fn wait_with_timeout(child: &mut Child, timeout: Duration) -> Option<ExitStatus> {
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
