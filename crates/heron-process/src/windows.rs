use std::io;
use std::mem::size_of;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::process::Command;
use std::time::Duration;

use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Thread32First, Thread32Next, TH32CS_SNAPTHREAD, THREADENTRY32,
};
use windows_sys::Win32::System::Threading::{
    OpenProcess, OpenThread, ResumeThread, CREATE_NO_WINDOW, CREATE_SUSPENDED, PROCESS_SET_QUOTA,
    PROCESS_TERMINATE, THREAD_SUSPEND_RESUME,
};

pub(crate) struct Containment {
    job: OwnedHandle,
}

pub(crate) fn prepare(command: &mut Command) {
    command.creation_flags(CREATE_SUSPENDED | CREATE_NO_WINDOW);
}

impl Containment {
    pub(crate) fn attach(pid: u32) -> io::Result<Self> {
        let job = job::create()?;
        let process = open_process(pid)?;
        job::assign(&job, &process)?;
        if let Err(error) = resume_process(pid) {
            let _ = job::terminate(&job);
            return Err(error);
        }
        Ok(Self { job })
    }

    pub(crate) fn terminate(&self) -> io::Result<()> {
        job::terminate(&self.job)
    }

    pub(crate) fn is_empty(&self) -> io::Result<bool> {
        Ok(job::active_processes(&self.job)? == 0)
    }
}

fn open_process(pid: u32) -> io::Result<OwnedHandle> {
    // SAFETY: no handle inheritance and access is limited to job assignment.
    let raw = unsafe { OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE, 0, pid) };
    if raw.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: OpenProcess returned an owned handle.
    Ok(unsafe { OwnedHandle::from_raw_handle(raw) })
}

fn resume_process(pid: u32) -> io::Result<()> {
    let deadline = std::time::Instant::now() + Duration::from_millis(500);
    loop {
        let resumed = resume_threads(pid)?;
        if resumed > 0 {
            return Ok(());
        }
        if std::time::Instant::now() >= deadline {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "suspended process has no resumable thread",
            ));
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn resume_threads(pid: u32) -> io::Result<usize> {
    // SAFETY: the snapshot is closed below; it does not take ownership of the process.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    let snapshot = unsafe { OwnedHandle::from_raw_handle(snapshot) };
    let mut entry = THREADENTRY32 {
        dwSize: size_of::<THREADENTRY32>() as u32,
        ..Default::default()
    };
    // SAFETY: snapshot is live and entry is a writable, correctly sized buffer.
    if unsafe { Thread32First(snapshot.as_raw_handle(), &mut entry) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let mut resumed = 0;
    loop {
        if entry.th32OwnerProcessID == pid {
            // SAFETY: thread ids from the snapshot belong to the target process.
            let thread = unsafe { OpenThread(THREAD_SUSPEND_RESUME, 0, entry.th32ThreadID) };
            if !thread.is_null() {
                let thread = unsafe { OwnedHandle::from_raw_handle(thread) };
                // SAFETY: the thread handle has suspend/resume access.
                if unsafe { ResumeThread(thread.as_raw_handle()) } == u32::MAX {
                    return Err(io::Error::last_os_error());
                }
                resumed += 1;
            }
        }
        // SAFETY: snapshot is live and entry is a writable, correctly sized buffer.
        if unsafe { Thread32Next(snapshot.as_raw_handle(), &mut entry) } == 0 {
            break;
        }
    }
    Ok(resumed)
}

/// Windows Job Object primitives shared by the Agent and plugin runners.
///
/// These are deliberately operation-level helpers: the plugin runner creates
/// the process with `PROC_THREAD_ATTRIBUTE_JOB_LIST`, while Agent sessions use
/// a suspended spawn followed by [`assign`]. Both end in the same job created
/// here with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`.
pub mod job {
    use std::io;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};

    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectBasicAccountingInformation,
        JobObjectExtendedLimitInformation, QueryInformationJobObject, SetInformationJobObject,
        TerminateJobObject, JOBOBJECT_BASIC_ACCOUNTING_INFORMATION,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };

    pub fn create() -> io::Result<OwnedHandle> {
        // SAFETY: null security attributes and name create an anonymous job.
        let raw = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if raw.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: CreateJobObjectW returned an owned handle.
        let job = unsafe { OwnedHandle::from_raw_handle(raw) };
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // SAFETY: limits is a live, correctly sized job-information structure.
        if unsafe {
            SetInformationJobObject(
                job.as_raw_handle(),
                JobObjectExtendedLimitInformation,
                (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(job)
    }

    pub fn assign(job: &OwnedHandle, process: &OwnedHandle) -> io::Result<()> {
        // SAFETY: both handles are live and owned by the caller.
        if unsafe { AssignProcessToJobObject(job.as_raw_handle(), process.as_raw_handle()) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    pub fn terminate(job: &OwnedHandle) -> io::Result<()> {
        // SAFETY: job is a live job handle with terminate access.
        if unsafe { TerminateJobObject(job.as_raw_handle(), 1) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    pub fn active_processes(job: &OwnedHandle) -> io::Result<u32> {
        let mut info = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
        // SAFETY: job is live and info is a correctly sized writable buffer.
        if unsafe {
            QueryInformationJobObject(
                job.as_raw_handle(),
                JobObjectBasicAccountingInformation,
                (&mut info as *mut JOBOBJECT_BASIC_ACCOUNTING_INFORMATION).cast(),
                std::mem::size_of::<JOBOBJECT_BASIC_ACCOUNTING_INFORMATION>() as u32,
                std::ptr::null_mut(),
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(info.ActiveProcesses)
    }
}
