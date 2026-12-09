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
        Ok(Self {
            pgid: pid as i32,
            terminated: AtomicBool::new(false),
        })
    }

    pub(crate) fn terminate(&self) -> io::Result<()> {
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
