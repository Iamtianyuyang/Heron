use std::io;
use std::os::unix::process::CommandExt;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};

pub(crate) struct Containment {
    pgid: i32,
    terminated: AtomicBool,
}

pub(crate) fn prepare(command: &mut Command) {
    command.process_group(0);
}

impl Containment {
    pub(crate) fn attach(pid: u32) -> io::Result<Self> {
        // A pid that is not its own process group leader was not started from
        // a prepared command. Recording `pgid = pid` anyway would make
        // `is_empty` report ESRCH for a group that never existed and falsely
        // confirm cleanup while the real child keeps running.
        // SAFETY: getpgid only queries the process group of an existing pid.
        let pgid = unsafe { libc::getpgid(pid as i32) };
        if pgid == -1 {
            return Err(io::Error::last_os_error());
        }
        if pgid != pid as i32 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "process {pid} is not its own process group leader (pgid {pgid}); attach refuses to contain it"
                ),
            ));
        }
        Ok(Self {
            pgid,
            terminated: AtomicBool::new(false),
        })
    }

    pub(crate) fn terminate(&self) -> io::Result<()> {
        // Signal the group at most once after a delivered signal. A retained
        // boundary can outlive the tree it described, and the kernel may reuse
        // an empty group's id for an unrelated process group. Later calls can
        // no longer tell that reuse apart from a surviving descendant, so once
        // a signal is delivered they must only observe the group through
        // `is_empty`. A failed signal is retried: the group may still exist.
        if self.terminated.load(Ordering::Relaxed) {
            return Ok(());
        }
        // SAFETY: a negative pid addresses the process group created by
        // `process_group(0)`. ESRCH means it is already empty.
        let result = unsafe { libc::kill(-self.pgid, libc::SIGKILL) };
        if result == 0 {
            self.terminated.store(true, Ordering::Relaxed);
            return Ok(());
        }
        let error = io::Error::last_os_error();
        if error.raw_os_error() == Some(libc::ESRCH) {
            self.terminated.store(true, Ordering::Relaxed);
            return Ok(());
        }
        Err(error)
    }

    pub(crate) fn is_empty(&self) -> io::Result<bool> {
        // SAFETY: signal 0 performs existence/permission checks only.
        let result = unsafe { libc::kill(-self.pgid, 0) };
        if result == 0 {
            return Ok(false);
        }
        let error = io::Error::last_os_error();
        match error.raw_os_error() {
            Some(libc::ESRCH) => {
                self.terminated.store(true, Ordering::Relaxed);
                Ok(true)
            }
            Some(libc::EPERM) => Ok(false),
            _ => Err(error),
        }
    }
}

impl Drop for Containment {
    fn drop(&mut self) {
        if !self.terminated.load(Ordering::Relaxed) {
            let _ = self.terminate();
        }
    }
}
