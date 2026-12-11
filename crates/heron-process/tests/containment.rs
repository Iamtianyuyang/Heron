use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use heron_process::ContainedChild;
#[cfg(unix)]
use heron_process::Containment;

const FIXTURE: &str = "HERON_PROCESS_FIXTURE";
const PID_FILE: &str = "HERON_PROCESS_PID_FILE";
const RELEASE_FILE: &str = "HERON_PROCESS_RELEASE_FILE";
const MARKER_FILE: &str = "HERON_PROCESS_MARKER_FILE";

// Only the pid file is parsed, so only it needs an atomic publish. The
// release and marker files are checked solely for existence (`is_file` /
// `exists`), never read, so an empty file means the same thing as a written
// one.

/// Publish `contents` at `path` atomically: write a sibling temporary file,
/// flush it to disk, then rename it onto the final name, so a reader never
/// observes a created-but-empty file.
fn publish_atomically(path: &Path, contents: &str) {
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(".tmp");
    let temporary = PathBuf::from(temporary);
    let mut file = std::fs::File::create(&temporary).expect("create the pid temporary");
    file.write_all(contents.as_bytes())
        .expect("write the pid temporary");
    file.sync_all().expect("flush the pid temporary");
    drop(file);
    std::fs::rename(&temporary, path).expect("publish the pid file");
}

/// Read the pid published at `path`, retrying within the same 10 s deadline
/// the rest of the fixture uses.
///
/// The writer publishes the file atomically, but the reader also validates
/// every read on its own: a created-but-empty or partially written file from
/// any other writer must produce a retry, not a parse panic, while the
/// deadline has not expired.
fn descendant_pid(path: &Path) -> u32 {
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut last_observation;
    loop {
        match std::fs::read_to_string(path) {
            Ok(text) => match text.trim().parse() {
                Ok(pid) => return pid,
                Err(_) => last_observation = format!("{text:?}"),
            },
            Err(error) => last_observation = format!("read error: {error}"),
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for a pid in {}; last observation: {last_observation}",
            path.display()
        );
        thread::sleep(Duration::from_millis(20));
    }
}

fn assert_process_gone(pid: u32) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while process_alive(pid) {
        assert!(
            Instant::now() < deadline,
            "descendant process {pid} survived containment termination"
        );
        thread::sleep(Duration::from_millis(20));
    }
}

#[cfg(windows)]
fn process_alive(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, STILL_ACTIVE};
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };

    // SAFETY: the returned handle is checked and closed below.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle.is_null() {
        return false;
    }
    let mut code = 0;
    // SAFETY: handle is live and code is writable.
    let ok = unsafe { GetExitCodeProcess(handle, &mut code) };
    // SAFETY: handle came from OpenProcess and is owned here.
    unsafe {
        CloseHandle(handle);
    }
    ok != 0 && code == STILL_ACTIVE as u32
}

#[cfg(unix)]
fn process_alive(pid: u32) -> bool {
    // SAFETY: signal 0 only checks existence and permission.
    unsafe { libc::kill(pid as i32, 0) == 0 }
}

#[test]
#[allow(clippy::zombie_processes)]
fn fixture_host() {
    if std::env::var(FIXTURE).as_deref() != Ok("host") {
        return;
    }
    let pid_file = PathBuf::from(std::env::var_os(PID_FILE).expect("pid file"));
    let release = PathBuf::from(std::env::var_os(RELEASE_FILE).expect("release file"));
    let marker = PathBuf::from(std::env::var_os(MARKER_FILE).expect("marker file"));
    let child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "fixture_descendant", "--nocapture"])
        .env(FIXTURE, "descendant")
        .env(RELEASE_FILE, &release)
        .env(MARKER_FILE, &marker)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn descendant");
    publish_atomically(&pid_file, &child.id().to_string());
    thread::sleep(Duration::from_secs(60));
}

#[test]
fn fixture_descendant() {
    if std::env::var(FIXTURE).as_deref() != Ok("descendant") {
        return;
    }
    let release = PathBuf::from(std::env::var_os(RELEASE_FILE).expect("release file"));
    let marker = PathBuf::from(std::env::var_os(MARKER_FILE).expect("marker file"));
    let deadline = Instant::now() + Duration::from_secs(60);
    while !release.is_file() {
        assert!(Instant::now() < deadline, "descendant was not released");
        thread::sleep(Duration::from_millis(20));
    }
    std::fs::write(marker, "alive").expect("write descendant marker");
}

fn fixture_environment(command: &mut Command, directory: &Path) {
    command
        .env(FIXTURE, "host")
        .env(PID_FILE, directory.join("descendant.pid"))
        .env(RELEASE_FILE, directory.join("release"))
        .env(MARKER_FILE, directory.join("marker"));
}

#[cfg(unix)]
#[test]
fn terminates_a_descendant_created_by_the_agent() {
    let temp = tempfile::tempdir().unwrap();
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args(["--exact", "fixture_host", "--nocapture"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    fixture_environment(&mut command, temp.path());
    let mut child = ContainedChild::spawn(&mut command).unwrap();
    let pid = descendant_pid(&temp.path().join("descendant.pid"));
    assert!(process_alive(pid));
    child.terminate().unwrap();
    assert_process_gone(pid);
    std::fs::write(temp.path().join("release"), "release").unwrap();
    thread::sleep(Duration::from_millis(100));
    assert!(!temp.path().join("marker").exists());
}

#[cfg(windows)]
#[test]
fn terminates_a_descendant_behind_a_batch_launcher() {
    use std::os::windows::process::CommandExt;

    let temp = tempfile::tempdir().unwrap();
    let launcher = temp.path().join("fake-agent.cmd");
    std::fs::write(
        &launcher,
        format!(
            "@echo off\r\n\"{}\" --exact fixture_host --nocapture\r\n",
            std::env::current_exe().unwrap().display()
        ),
    )
    .unwrap();
    let mut command = Command::new(std::env::var_os("ComSpec").unwrap_or_else(|| "cmd.exe".into()));
    command
        .args(["/d", "/s", "/c"])
        .raw_arg(format!("\"{}\"", launcher.display()))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    fixture_environment(&mut command, temp.path());
    let mut child = ContainedChild::spawn(&mut command).unwrap();
    let pid = descendant_pid(&temp.path().join("descendant.pid"));
    child.terminate().unwrap();
    assert_process_gone(pid);
}

/// A child that is killed and reaped on every exit path, including a panic.
#[cfg(unix)]
struct ReapedChild(std::process::Child);

#[cfg(unix)]
impl ReapedChild {
    fn id(&self) -> u32 {
        self.0.id()
    }

    fn try_wait(&mut self) -> std::io::Result<Option<std::process::ExitStatus>> {
        self.0.try_wait()
    }
}

#[cfg(unix)]
impl Drop for ReapedChild {
    fn drop(&mut self) {
        // Only signal a child that is still running. `try_wait` returns
        // `Some` when the child was already reaped (for example by the
        // survival check), and its pid may then belong to another process.
        if matches!(self.0.try_wait(), Ok(None)) {
            // SAFETY: signal only the child this guard owns, then reap it.
            unsafe { libc::kill(self.0.id() as i32, libc::SIGKILL) };
            let _ = self.0.wait();
        }
    }
}

#[cfg(unix)]
#[test]
fn a_delivered_signal_is_never_repeated_on_the_group_id() {
    use std::os::unix::process::CommandExt;

    let mut command = Command::new("sleep");
    command.arg("60");
    Containment::prepare(&mut command);
    let leader = ReapedChild(command.spawn().expect("spawn the group leader"));
    let containment = Containment::attach(leader.id()).expect("attach the containment");
    containment
        .terminate()
        .expect("the first signal is delivered");

    // Leave the leader unreaped: a zombie still belongs to its process
    // group, so the id stays allocated and another process can join it.
    // An empty id could instead be reused by an unrelated group, which a
    // retained boundary must never signal.
    thread::sleep(Duration::from_millis(300));
    let pgid = leader.id() as i32;
    // SAFETY: signal 0 only checks that the group exists.
    assert_eq!(
        unsafe { libc::kill(-pgid, 0) },
        0,
        "the signaled group must still exist, or the reuse check proves nothing"
    );

    let mut command = Command::new("sleep");
    command.arg("60");
    // SAFETY: setpgid only moves the child into the group this test owns.
    unsafe {
        command.pre_exec(move || {
            if libc::setpgid(0, pgid) == -1 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut joiner = ReapedChild(command.spawn().expect("spawn a process in the old group"));
    thread::sleep(Duration::from_millis(100));

    // A retained boundary re-checks a group it already signaled. It must
    // observe the group instead of signaling the id again.
    containment
        .terminate()
        .expect("re-checking a signaled group succeeds without signaling");
    thread::sleep(Duration::from_millis(300));
    assert!(
        joiner.try_wait().expect("poll the joiner").is_none(),
        "a repeated terminate killed a process in the signaled group id"
    );
}

#[cfg(target_os = "linux")]
fn wait_for_zombie(pid: u32) {
    let path = format!("/proc/{pid}/stat");
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let stat = std::fs::read_to_string(&path).unwrap_or_default();
        if let Some((_, rest)) = stat.rsplit_once(')') {
            if rest.trim_start().starts_with('Z') {
                return;
            }
        }
        assert!(
            Instant::now() < deadline,
            "process {pid} did not become an unreaped zombie"
        );
        thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(unix)]
#[test]
fn attach_rejects_a_child_that_was_not_prepared_for_containment() {
    let mut command = Command::new("sleep");
    command.arg("60");
    let child = ReapedChild(command.spawn().expect("spawn an unprepared child"));

    let error = Containment::attach(child.id())
        .err()
        .expect("attach must fail closed for a child outside its own group");
    let message = error.to_string();
    assert!(message.contains("not its own process group"), "{message}");
}

#[cfg(target_os = "linux")]
#[test]
fn cleanup_after_exit_reaps_the_direct_child_before_judging_the_group() {
    let mut command = Command::new("sh");
    command.args(["-c", "exit 0"]);
    let mut child = ContainedChild::spawn(&mut command).unwrap();
    wait_for_zombie(child.id());

    let started = Instant::now();
    child
        .cleanup_after_exit()
        .expect("an exited direct child must be reaped before the group is judged empty");
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "cleanup waited on the unreaped zombie for {:?}",
        started.elapsed()
    );
}

#[test]
fn terminates_a_descendant_reached_through_the_timeout_path() {
    let temp = tempfile::tempdir().unwrap();
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args(["--exact", "fixture_host", "--nocapture"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    fixture_environment(&mut command, temp.path());
    let mut child = ContainedChild::spawn(&mut command).unwrap();
    let pid = descendant_pid(&temp.path().join("descendant.pid"));
    let deadline = Instant::now() + Duration::from_millis(200);
    while Instant::now() < deadline {
        if child.try_wait().unwrap().is_some() {
            panic!("fixture host exited before the timeout");
        }
        thread::sleep(Duration::from_millis(20));
    }
    child.terminate().unwrap();
    assert_process_gone(pid);
}

#[cfg(windows)]
const KILL_ON_CLOSE_PID_FILE: &str = "HERON_KILL_ON_CLOSE_PID_FILE";

/// Owner half of the kill-on-close test: creates a job, starts a child in it,
/// records the child pid, and exits without running any cleanup.
#[cfg(windows)]
#[test]
fn kill_on_close_owner_fixture() {
    let Some(pid_file) = std::env::var_os(KILL_ON_CLOSE_PID_FILE) else {
        return;
    };
    let mut command = Command::new(std::env::var_os("ComSpec").unwrap_or_else(|| "cmd.exe".into()));
    command
        .args(["/d", "/s", "/c", "ping -n 60 127.0.0.1 > NUL"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let mut child = ContainedChild::spawn(&mut command).expect("contained child");
    // Prove the contained process was alive before the owner exits; otherwise
    // "the pid is gone" could pass because the child never started.
    thread::sleep(Duration::from_millis(300));
    assert!(
        child.try_wait().expect("poll contained child").is_none(),
        "contained child exited before the owner"
    );
    std::fs::write(PathBuf::from(pid_file), child.id().to_string()).expect("write child pid");
    // Skip every destructor: the operating system closes the job handle exactly
    // as it does after a crash, a panic abort, or a force-kill of Heron.
    std::process::exit(0);
}

/// Kill-on-close proof: the job handle belongs to the owner process, so the
/// kernel must terminate the contained child when that process exits.
#[cfg(windows)]
#[test]
fn kill_on_close_tears_down_the_job_when_the_owner_exits() {
    let temp = tempfile::tempdir().unwrap();
    let pid_file = temp.path().join("child.pid");
    let mut owner = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "kill_on_close_owner_fixture", "--nocapture"])
        .env(KILL_ON_CLOSE_PID_FILE, &pid_file)
        .stdin(Stdio::null())
        .spawn()
        .expect("spawn owner fixture");
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        if let Some(status) = owner.try_wait().expect("poll owner fixture") {
            assert!(status.success(), "owner fixture exited with {status}");
            break;
        }
        assert!(
            Instant::now() < deadline,
            "owner fixture did not exit, so it never released the job handle"
        );
        thread::sleep(Duration::from_millis(20));
    }
    let pid = descendant_pid(&pid_file);
    assert_process_gone(pid);
}
