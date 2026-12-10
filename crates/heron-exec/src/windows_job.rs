use std::ffi::OsStr;
use std::fs::File;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{
    DuplicateHandle, DUPLICATE_SAME_ACCESS, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::System::Threading::{
    CreateProcessW, DeleteProcThreadAttributeList, GetCurrentProcess, GetExitCodeProcess,
    InitializeProcThreadAttributeList, UpdateProcThreadAttribute, WaitForSingleObject,
    CREATE_NO_WINDOW, EXTENDED_STARTUPINFO_PRESENT, LPPROC_THREAD_ATTRIBUTE_LIST,
    PROCESS_INFORMATION, PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROC_THREAD_ATTRIBUTE_JOB_LIST,
    STARTF_USESTDHANDLES, STARTUPINFOEXW,
};

use super::{outcome, verify_results, RunOutcome, RunRequest, RunStatus, POLL_INTERVAL};

fn os_error(message: &str) -> String {
    format!("{message}: {}", std::io::Error::last_os_error())
}

fn io_error(message: &str, error: std::io::Error) -> String {
    format!("{message}: {error}")
}

fn executable(program: &OsStr) -> Result<PathBuf, String> {
    let path = Path::new(program);
    if path.is_file() {
        return path
            .canonicalize()
            .map_err(|e| format!("cannot resolve runner: {e}"));
    }
    if path.components().count() != 1 {
        return Err(format!("runner executable {program:?} is missing"));
    }
    for directory in std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()) {
        let candidate = directory.join(path);
        for candidate in [candidate.clone(), candidate.with_extension("exe")] {
            if candidate.is_file() {
                return candidate
                    .canonicalize()
                    .map_err(|e| format!("cannot resolve runner: {e}"));
            }
        }
    }
    Err(format!("runner executable {program:?} not found in PATH"))
}

fn wide(value: &OsStr) -> Result<Vec<u16>, String> {
    let mut result: Vec<u16> = value.encode_wide().collect();
    if result.contains(&0) {
        return Err("runner path or argument contains NUL".into());
    }
    result.push(0);
    Ok(result)
}

// Quote using the Windows C runtime command-line parsing rules.
fn quote(value: &OsStr, output: &mut Vec<u16>) -> Result<(), String> {
    let value = wide(value)?;
    output.push(b'"' as u16);
    let mut slashes = 0;
    for &ch in &value[..value.len() - 1] {
        if ch == b'\\' as u16 {
            slashes += 1;
            continue;
        }
        if ch == b'"' as u16 {
            output.extend(std::iter::repeat_n(b'\\' as u16, slashes * 2 + 1));
        } else {
            output.extend(std::iter::repeat_n(b'\\' as u16, slashes));
        }
        output.push(ch);
        slashes = 0;
    }
    output.extend(std::iter::repeat_n(b'\\' as u16, slashes * 2));
    output.push(b'"' as u16);
    Ok(())
}

fn duplicate(file: &File) -> Result<OwnedHandle, String> {
    let mut target: HANDLE = std::ptr::null_mut();
    // SAFETY: the source file and process pseudo-handle are live; target is writable.
    let ok = unsafe {
        DuplicateHandle(
            GetCurrentProcess(),
            file.as_raw_handle(),
            GetCurrentProcess(),
            &mut target,
            0,
            1,
            DUPLICATE_SAME_ACCESS,
        )
    };
    if ok == 0 {
        return Err(os_error("cannot duplicate standard handle"));
    }
    // SAFETY: DuplicateHandle returned a new, owned, non-null handle.
    Ok(unsafe { OwnedHandle::from_raw_handle(target) })
}

struct Attributes {
    buffer: Vec<usize>,
}
impl Attributes {
    fn new() -> Result<Self, String> {
        let mut bytes = 0;
        // SAFETY: a null list requests the required allocation size.
        unsafe {
            InitializeProcThreadAttributeList(std::ptr::null_mut(), 2, 0, &mut bytes);
        }
        if bytes == 0 {
            return Err(os_error("cannot size process attributes"));
        }
        let mut value = Self {
            buffer: vec![0; bytes.div_ceil(std::mem::size_of::<usize>())],
        };
        // SAFETY: the aligned buffer is at least the requested size.
        if unsafe { InitializeProcThreadAttributeList(value.ptr(), 2, 0, &mut bytes) } == 0 {
            return Err(os_error("cannot initialize process attributes"));
        }
        Ok(value)
    }
    fn ptr(&mut self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        self.buffer.as_mut_ptr().cast()
    }
    fn set(&mut self, key: u32, data: *const std::ffi::c_void, bytes: usize) -> Result<(), String> {
        // SAFETY: data points to live handle storage that outlives process creation.
        if unsafe {
            UpdateProcThreadAttribute(
                self.ptr(),
                0,
                key as usize,
                data,
                bytes,
                std::ptr::null_mut(),
                std::ptr::null(),
            )
        } == 0
        {
            return Err(os_error("cannot set process attribute"));
        }
        Ok(())
    }
}
impl Drop for Attributes {
    fn drop(&mut self) {
        // SAFETY: this list was initialized and remains backed by its buffer.
        unsafe {
            DeleteProcThreadAttributeList(self.ptr());
        }
    }
}

fn spawn(
    command: &Command,
    root: &Path,
    stdout: &File,
    stderr: &File,
    job: &OwnedHandle,
) -> Result<OwnedHandle, String> {
    let program = executable(command.get_program())?;
    let program_wide = wide(program.as_os_str())?;
    let root_wide = wide(root.as_os_str())?;
    let mut line = Vec::new();
    quote(program.as_os_str(), &mut line)?;
    for arg in command.get_args() {
        line.push(b' ' as u16);
        quote(arg, &mut line)?;
    }
    line.push(0);
    let stdin = File::open("NUL").map_err(|e| format!("cannot open NUL: {e}"))?;
    let handles = [duplicate(&stdin)?, duplicate(stdout)?, duplicate(stderr)?];
    let inherited: [HANDLE; 3] = [
        handles[0].as_raw_handle(),
        handles[1].as_raw_handle(),
        handles[2].as_raw_handle(),
    ];
    let jobs: [HANDLE; 1] = [job.as_raw_handle()];
    let mut attributes = Attributes::new()?;
    attributes.set(
        PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
        inherited.as_ptr().cast(),
        std::mem::size_of_val(&inherited),
    )?;
    attributes.set(
        PROC_THREAD_ATTRIBUTE_JOB_LIST,
        jobs.as_ptr().cast(),
        std::mem::size_of_val(&jobs),
    )?;
    let mut startup = STARTUPINFOEXW::default();
    startup.StartupInfo.cb = std::mem::size_of::<STARTUPINFOEXW>() as u32;
    startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    startup.StartupInfo.hStdInput = inherited[0];
    startup.StartupInfo.hStdOutput = inherited[1];
    startup.StartupInfo.hStdError = inherited[2];
    startup.lpAttributeList = attributes.ptr();
    let mut process = PROCESS_INFORMATION::default();
    // SAFETY: all pointers and attribute backing storage remain valid through CreateProcessW.
    let ok = unsafe {
        CreateProcessW(
            program_wide.as_ptr(),
            line.as_mut_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1,
            EXTENDED_STARTUPINFO_PRESENT | CREATE_NO_WINDOW,
            std::ptr::null(),
            root_wide.as_ptr(),
            &startup.StartupInfo,
            &mut process,
        )
    };
    if ok == 0 {
        return Err(os_error("cannot start runner in job"));
    }
    // SAFETY: a successful CreateProcessW returns two independently owned handles.
    let thread = unsafe { OwnedHandle::from_raw_handle(process.hThread) };
    let child = unsafe { OwnedHandle::from_raw_handle(process.hProcess) };
    drop(thread);
    Ok(child)
}

fn active_processes(job: &OwnedHandle) -> Result<u32, String> {
    heron_process::job::active_processes(job).map_err(|error| io_error("cannot query job", error))
}

fn wait_for_empty_job(job: &OwnedHandle) -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if active_processes(job)? == 0 {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err("job still has active processes after termination".into());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn cleanup(job: &OwnedHandle) -> Result<(), String> {
    let terminated =
        heron_process::job::terminate(job).map_err(|error| io_error("cannot terminate job", error));
    let empty = wait_for_empty_job(job);
    // An empty job confirms cleanup even when the terminate call itself
    // failed; the terminate error matters only while the job is populated.
    let (_confirmed, cleanup) = heron_process::classify_cleanup(terminated, empty);
    cleanup
}

pub(super) fn run(
    command: Command,
    request: RunRequest<'_>,
    stdout: File,
    stderr: File,
) -> Result<RunOutcome, String> {
    let job = heron_process::job::create().map_err(|error| io_error("cannot create job", error))?;
    if request.cancel.load(Ordering::Relaxed) {
        return Ok(outcome(RunStatus::Canceled, None));
    }
    let child = match spawn(&command, &request.plugin_root, &stdout, &stderr, &job) {
        Ok(child) => child,
        Err(error) => {
            let cleaned = cleanup(&job);
            let mut result = outcome(
                RunStatus::Failed(format!(
                    "{error}; cleanup: {}",
                    cleaned
                        .as_ref()
                        .err()
                        .map(|e| e.as_str())
                        .unwrap_or("confirmed")
                )),
                None,
            );
            result.cleanup_confirmed = cleaned.is_ok();
            return Ok(result);
        }
    };
    let deadline = Instant::now() + Duration::from_secs(request.manifest.runner.timeout_seconds());
    let decision = loop {
        if request.cancel.load(Ordering::Relaxed) {
            break Ok((None, Some(RunStatus::Canceled)));
        }
        // SAFETY: the child process handle remains owned until after cleanup.
        match unsafe { WaitForSingleObject(child.as_raw_handle(), 0) } {
            WAIT_OBJECT_0 => {
                let mut code = 0;
                // SAFETY: child is live and code is a writable u32.
                if unsafe { GetExitCodeProcess(child.as_raw_handle(), &mut code) } == 0 {
                    break Err(os_error("cannot read runner exit"));
                }
                break Ok((Some(code as i32), None));
            }
            WAIT_TIMEOUT => {}
            _ => break Err(os_error("cannot wait for runner")),
        }
        if Instant::now() >= deadline {
            break Ok((
                None,
                Some(RunStatus::Failed(format!(
                    "timed out after {} seconds",
                    request.manifest.runner.timeout_seconds()
                ))),
            ));
        }
        std::thread::sleep(POLL_INTERVAL);
    };
    if let Err(error) = cleanup(&job) {
        let mut result = outcome(
            RunStatus::Failed(format!("job cleanup unconfirmed: {error}")),
            None,
        );
        result.cleanup_confirmed = false;
        return Ok(result);
    }
    let (exit_code, terminal) = match decision {
        Ok(value) => value,
        Err(error) => return Ok(outcome(RunStatus::Failed(error), None)),
    };
    if let Some(terminal) = terminal {
        return Ok(outcome(terminal, None));
    }
    if exit_code != Some(0) {
        let stderr = super::read_tail(&request.output_dir.join("stderr.log"), 2000);
        return Ok(outcome(
            RunStatus::Failed(format!("runner exited with status {exit_code:?}: {stderr}")),
            exit_code,
        ));
    }
    verify_results(request.manifest, &request.output_dir, exit_code)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `JOB_OBJECT_QUERY` from `winnt.h`; windows-sys 0.61 does not export the
    /// job-object access rights.
    const JOB_OBJECT_QUERY: u32 = 0x0004;

    /// Duplicate the job with query-only access so `TerminateJobObject` fails
    /// with access denied while `QueryInformationJobObject` still works.
    fn query_only(job: &OwnedHandle) -> OwnedHandle {
        let mut target: HANDLE = std::ptr::null_mut();
        // SAFETY: both process pseudo-handles are valid and target is writable.
        let ok = unsafe {
            DuplicateHandle(
                GetCurrentProcess(),
                job.as_raw_handle(),
                GetCurrentProcess(),
                &mut target,
                JOB_OBJECT_QUERY,
                0,
                0,
            )
        };
        assert_ne!(
            ok,
            0,
            "duplicate the job handle: {}",
            std::io::Error::last_os_error()
        );
        // SAFETY: DuplicateHandle returned a new owned handle.
        unsafe { OwnedHandle::from_raw_handle(target) }
    }

    #[test]
    fn cleanup_confirms_an_empty_job_even_when_terminate_fails() {
        let job = heron_process::job::create().expect("create an empty job");
        let query_only = query_only(&job);
        assert!(
            heron_process::job::terminate(&query_only).is_err(),
            "the query-only duplicate must not allow termination"
        );
        assert_eq!(active_processes(&query_only).expect("query the job"), 0);
        cleanup(&query_only).expect("an empty job is confirmed without a successful terminate");
    }
}
