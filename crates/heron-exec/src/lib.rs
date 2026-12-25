use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::{Duration, Instant};

use heron_domain::manifest::{PluginManifest, Runner};
use heron_domain::protocol::{EventLine, ResultManifest, RunConfig};
use sha2::{Digest, Sha256};

#[cfg(target_os = "linux")]
mod linux_scope;
#[cfg(target_os = "linux")]
mod scope_io;
#[cfg(target_os = "linux")]
mod scope_recovery;
#[cfg(windows)]
mod windows_job;

pub mod environment;
pub use environment::{
    evaluate as evaluate_experiment_environment,
    evaluate_with_setting as evaluate_experiment_environment_with_setting, find_python_on_path,
    DependencyStatusView, EnvironmentFailureView, EnvironmentState, ExperimentEnvironmentView,
    InterpreterSource, InterpreterView, PythonSetting, PythonSource, MINIMUM_PYTHON,
};

#[cfg(target_os = "linux")]
pub use scope_recovery::{
    stop_previous_scope, stop_previous_scope_with_timeout, SCOPE_RECOVERY_TIMEOUT,
};

const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// Prefix of the transient systemd user scope that holds one Runner.
pub const SCOPE_UNIT_PREFIX: &str = "heron-run-";

/// Scope unit name for a run.
///
/// The name is derived from the run id, so a name persisted by an earlier
/// process can only address the scope Heron created for that same run; it
/// cannot match an unrelated systemd unit. Startup recovery relies on this
/// property when it stops a scope left behind by a crash.
pub fn scope_unit_for_run(run_id: &str) -> String {
    format!("{SCOPE_UNIT_PREFIX}{run_id}.scope")
}

/// Whether `unit` is a scope name Heron could have generated.
///
/// Recovery reads the name from a file in the user's data directory, so it
/// validates the shape before passing it to `systemctl`: a name must stay in
/// Heron's `heron-run-*.scope` namespace and contain only characters Heron
/// uses in run ids. The leading `-` that would make `systemctl` treat the
/// value as an option is not in that set.
pub fn is_scope_unit(unit: &str) -> bool {
    let Some(rest) = unit.strip_prefix(SCOPE_UNIT_PREFIX) else {
        return false;
    };
    let Some(name) = rest.strip_suffix(".scope") else {
        return false;
    };
    !name.is_empty()
        && name.len() <= 200
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

/// Maximum accepted size of a run's `result.json`.
///
/// Shared with the desktop command layer, which applies the same bound when it
/// reads metrics.
pub const MAX_RESULT_BYTES: usize = 1024 * 1024;

/// Maximum size of an `events.jsonl` snapshot read.
pub const MAX_EVENTS_BYTES: usize = 32 * 1024 * 1024;

/// Maximum size of a single event line, excluding its newline.
///
/// Mirrors `heron_agent::EVENT_LINE_LIMIT`, the per-line bound used by the
/// native agent stream readers; keep the two values in step.
pub const EVENT_LINE_LIMIT: usize = 8 * 1024 * 1024;

/// Maximum number of appended bytes a single `EventTail` poll reads.
///
/// A poll returns at most one budget, so a burst of events reaches the relay
/// in bounded slices instead of one unbounded read, and a single poll's work
/// stays proportional to the budget rather than the file size.
pub const EVENT_POLL_BYTES: usize = 256 * 1024;

/// Maximum captured bytes of one `systemctl` stream.
///
/// The Linux live and recovery paths both read `systemctl` output through
/// bounded readers; a reader probes one byte past the cap to detect a stream
/// that is still growing and discards that probe byte, so a delivered stream
/// is at most this many bytes.
#[cfg(target_os = "linux")]
pub(crate) const SYSTEMCTL_OUTPUT_LIMIT: usize = 64 * 1024;

/// Worst-case wall time between a cancellation request and a finished
/// process cleanup on this platform.
///
/// The desktop close wait is derived from this value: a shorter wait reports
/// a cleanup timeout while cleanup is still progressing. Linux composes one
/// `systemctl` call that was already in flight when the abort was decided
/// (10 s), the abort cleanup budget (20 s, which includes the cancel-time
/// re-observation, see `linux_scope::CANCEL_CLEANUP_BUDGET`), and 5 s of
/// scheduling and reader-collection margin. Windows job cleanup is bounded by
/// the containment waits and the previous 15 s close wait already covers it.
#[cfg(target_os = "linux")]
pub const CANCEL_CLEANUP_WORST_CASE: Duration = Duration::from_secs(35);
#[cfg(not(target_os = "linux"))]
pub const CANCEL_CLEANUP_WORST_CASE: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunStatus {
    Queued,
    Running,
    Succeeded,
    Failed(String),
    Canceled,
    Interrupted,
}

#[derive(Debug, Clone)]
pub struct ArtifactInfo {
    pub name: String,
    pub path: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Debug, Clone)]
pub struct ExecFailure {
    pub code: String,
    pub message: String,
    pub artifact: Option<String>,
    pub missing_dependencies: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct RunOutcome {
    pub status: RunStatus,
    pub exit_code: Option<i32>,
    pub metrics: serde_json::Map<String, serde_json::Value>,
    pub artifacts: Vec<ArtifactInfo>,
    /// False means the caller must retain ownership until cleanup is confirmed.
    pub cleanup_confirmed: bool,
    pub failure: Option<ExecFailure>,
}

pub struct RunRequest<'a> {
    /// Identifier of the run this request executes. The Linux scope unit is
    /// derived from it so startup recovery can name a scope left by a crash.
    pub run_id: String,
    pub manifest: &'a PluginManifest,
    pub config: RunConfig,
    pub plugin_root: PathBuf,
    pub output_dir: PathBuf,
    pub python: Option<PathBuf>,
    pub cancel: Arc<AtomicBool>,
}

/// Create a run directory only its owner can read or replace.
///
/// Runs can be started in a shared data directory, so the directory is created
/// with mode 0700 on Unix (masked by the process umask). Existing directories
/// keep their mode.
pub fn create_run_dir(path: &Path) -> Result<(), String> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder
        .create(path)
        .map_err(|error| format!("cannot create run directory {}: {error}", path.display()))
}

/// Create a capture file that cannot be pre-planted or redirected.
///
/// `create_new` refuses every existing path, including a dangling symlink.
/// Linux opens with `O_NOFOLLOW` and Windows opens the reparse point itself
/// instead of following it; the file is owner-only on Unix.
fn create_capture_file(path: &Path) -> Result<File, String> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
        #[cfg(target_os = "linux")]
        options.custom_flags(libc::O_NOFOLLOW);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Open a reparse point instead of following it, so a link planted
        // between the name check and the open cannot redirect creation.
        options.custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT);
    }
    options
        .open(path)
        .map_err(|error| format!("cannot create {}: {error}", path.display()))
}

/// Deadline for a runner timeout, or a run error when the platform clock
/// cannot represent it.
fn run_deadline(timeout_seconds: u64, now: Instant) -> Result<Instant, String> {
    now.checked_add(Duration::from_secs(timeout_seconds))
        .ok_or_else(|| "timeout is too large for this platform".to_string())
}

pub fn execute(request: RunRequest<'_>) -> RunOutcome {
    let python_runner = matches!(request.manifest.runner, Runner::Python { .. });
    match run(request) {
        Ok(mut outcome) => {
            if matches!(outcome.status, RunStatus::Failed(_)) && outcome.failure.is_none() {
                if let RunStatus::Failed(message) = &outcome.status {
                    outcome.failure = Some(classify_run_failure(message, python_runner));
                }
            }
            outcome
        }
        // `run` only returns an error before any Runner process exists, so
        // there is never a process tree to clean up on this path.
        Err(error) => {
            let failure = if python_runner
                && (error.contains("cannot start") || error.contains("not found in PATH"))
            {
                ExecFailure {
                    code: "interpreter_spawn_failed".into(),
                    message: error
                        .lines()
                        .next()
                        .unwrap_or(&error)
                        .chars()
                        .take(1024)
                        .collect(),
                    artifact: None,
                    missing_dependencies: Vec::new(),
                }
            } else {
                classify_failure(&error)
            };
            RunOutcome {
                status: RunStatus::Failed(error),
                exit_code: None,
                metrics: Default::default(),
                artifacts: Vec::new(),
                cleanup_confirmed: true,
                failure: Some(failure),
            }
        }
    }
}

fn run(request: RunRequest<'_>) -> Result<RunOutcome, String> {
    // Compute the deadline before anything is created or spawned. `Instant`
    // arithmetic saturates on some platforms but panics with "overflow when
    // adding duration to instant" on others, so an extreme manifest value must
    // fail as a run error instead of unwinding inside a worker thread.
    let deadline = run_deadline(request.manifest.runner.timeout_seconds(), Instant::now())?;
    create_run_dir(&request.output_dir)?;
    let config_path = request.output_dir.join("run.json");
    let config_bytes =
        serde_json::to_vec_pretty(&request.config).map_err(|error| error.to_string())?;
    create_capture_file(&config_path)?
        .write_all(&config_bytes)
        .map_err(|error| format!("cannot write run.json: {error}"))?;

    let (command, _cwd) = runner_command(
        &request.manifest.runner,
        &request.plugin_root,
        &config_path,
        &request.output_dir,
        request.python.as_deref(),
    )?;
    let stdout = create_capture_file(&request.output_dir.join("stdout.log"))?;
    let stderr = create_capture_file(&request.output_dir.join("stderr.log"))?;
    #[cfg(target_os = "linux")]
    {
        linux_scope::run(command, request, deadline, stdout, stderr)
    }
    #[cfg(windows)]
    {
        windows_job::run(command, request, deadline, stdout, stderr)
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        let _ = (command, stdout, stderr);
        Err("verified Runner process cleanup is unavailable on this platform".into())
    }
}

fn verify_results(
    manifest: &PluginManifest,
    output_dir: &Path,
    exit_code: Option<i32>,
) -> Result<RunOutcome, String> {
    let result_path = output_dir.join("result.json");
    let file =
        File::open(&result_path).map_err(|error| format!("cannot open result.json: {error}"))?;
    let metadata_len = file
        .metadata()
        .map_err(|error| format!("cannot inspect result.json: {error}"))?
        .len();
    let result_text = read_result_text(file, metadata_len)?;
    let result: ResultManifest = serde_json::from_str(&result_text)
        .map_err(|error| format!("invalid result.json: {error}"))?;
    let issues = result.validate_outputs(&manifest.outputs);
    if !issues.is_empty() {
        return Ok(RunOutcome {
            status: RunStatus::Failed(
                issues
                    .iter()
                    .map(|issue| format!("{}: {}", issue.field, issue.message))
                    .collect::<Vec<_>>()
                    .join("; "),
            ),
            exit_code,
            metrics: result.metrics,
            artifacts: Vec::new(),
            cleanup_confirmed: true,
            failure: Some(ExecFailure {
                code: "validation_failed".into(),
                message: "result checks failed".into(),
                artifact: None,
                missing_dependencies: Vec::new(),
            }),
        });
    }

    let root = output_dir
        .canonicalize()
        .map_err(|error| format!("cannot resolve output directory: {error}"))?;
    let mut artifacts = Vec::new();
    for reference in &result.artifacts {
        let canonical = output_dir
            .join(&reference.path)
            .canonicalize()
            .map_err(|_| format!("artifact `{}` is missing", reference.name))?;
        if !canonical.starts_with(&root) || !canonical.is_file() {
            return Ok(RunOutcome {
                status: RunStatus::Failed(format!(
                    "artifact `{}` escapes the run directory",
                    reference.name
                )),
                exit_code,
                metrics: result.metrics,
                artifacts: Vec::new(),
                cleanup_confirmed: true,
                failure: Some(ExecFailure {
                    code: "artifact_missing".into(),
                    message: format!("artifact `{}` is missing", reference.name),
                    artifact: Some(reference.name.clone()),
                    missing_dependencies: Vec::new(),
                }),
            });
        }
        let metadata = fs::metadata(&canonical).map_err(|error| error.to_string())?;
        artifacts.push(ArtifactInfo {
            name: reference.name.clone(),
            path: reference.path.clone(),
            size: metadata.len(),
            sha256: hash_file(&canonical)?,
        });
    }
    Ok(RunOutcome {
        status: RunStatus::Succeeded,
        exit_code,
        metrics: result.metrics,
        artifacts,
        cleanup_confirmed: true,
        failure: None,
    })
}

/// Incremental reader for a run's `events.jsonl`.
///
/// Each poll reads only bytes appended after the previous poll, parses
/// newline-terminated lines, and buffers a trailing incomplete line for the
/// next poll. Sequence continuity is checked from the previous poll's state.
#[derive(Debug, Default)]
pub struct EventTail {
    offset: u64,
    pending: Vec<u8>,
    last_seq: Option<u64>,
    file_seq: Option<u64>,
    file_identity: Option<(u64, u64)>,
    line_count: u64,
}

/// The valid prefix of a poll and any error that stopped parsing it.
#[derive(Debug)]
pub struct EventBatch {
    pub events: Vec<EventLine>,
    pub offset: u64,
    pub error: Option<String>,
    /// True when the file holds bytes this poll did not read; poll again.
    pub more: bool,
}

impl EventTail {
    pub fn new() -> Self {
        Self::default()
    }

    /// Read events appended since the previous poll.
    pub fn poll(&mut self, output_dir: &Path) -> Result<EventBatch, String> {
        let path = output_dir.join("events.jsonl");
        let mut file = match File::open(&path) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                self.reset_file();
                self.file_identity = None;
                return Ok(self.empty_batch());
            }
            Err(error) => return Err(format!("cannot open events.jsonl: {error}")),
        };
        let metadata = file
            .metadata()
            .map_err(|error| format!("cannot inspect events.jsonl: {error}"))?;
        if !metadata.is_file() {
            return Err("events.jsonl is not a file".to_string());
        }
        let identity = file_identity(&file);
        let len = metadata.len();
        self.read_from(&mut file, len, identity)
    }

    /// Parse the buffered final line after the writer has stopped.
    pub fn finish(&mut self) -> Result<Option<EventLine>, String> {
        let line = std::mem::take(&mut self.pending);
        // The invariant is enforced here as well as in `poll`, so a caller
        // cannot get an over-limit line parsed just because `poll` was skipped.
        if line.len() > EVENT_LINE_LIMIT {
            return Err("events.jsonl 单行超过 8 MiB 限制".to_string());
        }
        self.parse_line(&line)
    }

    fn read_from<R: Read + Seek>(
        &mut self,
        reader: &mut R,
        len: u64,
        identity: Option<(u64, u64)>,
    ) -> Result<EventBatch, String> {
        if self.file_identity != identity || len < self.offset {
            self.reset_file();
        }
        self.file_identity = identity;
        if len == self.offset {
            return Ok(self.empty_batch());
        }

        let start = self.offset;
        // Read at most one budget of appended bytes; a later poll continues
        // where this one stopped.
        let end = len.min(start + EVENT_POLL_BYTES as u64);
        reader
            .seek(SeekFrom::Start(start))
            .map_err(|error| format!("cannot seek events.jsonl: {error}"))?;
        let mut bytes = std::mem::take(&mut self.pending);
        let appended_start = bytes.len();
        if let Err(error) = reader.take(end - start).read_to_end(&mut bytes) {
            bytes.truncate(appended_start);
            self.pending = bytes;
            return Err(format!("cannot read events.jsonl: {error}"));
        }
        if (bytes.len() - appended_start) as u64 != end - start {
            self.reset_file();
            return Ok(self.empty_batch());
        }
        let more = end < len;

        let mut consumed = start - appended_start as u64;
        let Some(last_newline) = bytes[appended_start..]
            .iter()
            .rposition(|byte| *byte == b'\n')
            .map(|index| index + appended_start)
        else {
            if bytes.len() > EVENT_LINE_LIMIT {
                return Err("events.jsonl 单行超过 8 MiB 限制".to_string());
            }
            self.offset = end;
            self.pending = bytes;
            return Ok(EventBatch {
                events: Vec::new(),
                offset: end,
                error: None,
                more,
            });
        };

        let mut events = Vec::new();
        for line in bytes[..=last_newline].split_inclusive(|byte| *byte == b'\n') {
            // A complete line that grew past the limit while it was buffered
            // is rejected the same way as an over-limit pending line.
            if line.len() - 1 > EVENT_LINE_LIMIT {
                return Err("events.jsonl 单行超过 8 MiB 限制".to_string());
            }
            match self.parse_line(line) {
                Ok(Some(event)) => events.push(event),
                Ok(None) => {}
                Err(error) => {
                    self.offset = consumed;
                    return Ok(EventBatch {
                        events,
                        offset: consumed,
                        error: Some(error),
                        more,
                    });
                }
            }
            consumed += line.len() as u64;
            self.line_count += 1;
        }

        let pending = bytes.split_off(last_newline + 1);
        if pending.len() > EVENT_LINE_LIMIT {
            return Err("events.jsonl 单行超过 8 MiB 限制".to_string());
        }
        self.offset = end;
        self.pending = pending;
        Ok(EventBatch {
            events,
            offset: end,
            error: None,
            more,
        })
    }

    fn parse_line(&mut self, line: &[u8]) -> Result<Option<EventLine>, String> {
        if line.iter().all(u8::is_ascii_whitespace) {
            return Ok(None);
        }
        let line_number = self.line_count + 1;
        let event: EventLine = match serde_json::from_slice(line) {
            Ok(event) => event,
            Err(error) if error.is_eof() && !line.ends_with(b"\n") => return Ok(None),
            Err(error) => return Err(format!("invalid event line {line_number}: {error}")),
        };
        if !event.is_valid() {
            return Err(format!("event line {line_number} has invalid fields"));
        }
        let already_delivered = self.last_seq.is_some_and(|last| event.seq <= last);
        let predecessor = self
            .file_seq
            .or(self.last_seq.filter(|_| !already_delivered));
        if predecessor.is_some_and(|previous| previous.checked_add(1) != Some(event.seq)) {
            return Err(format!(
                "event line {line_number} has a non-contiguous sequence number"
            ));
        }
        self.file_seq = Some(event.seq);
        if already_delivered {
            return Ok(None);
        }
        self.last_seq = Some(event.seq);
        Ok(Some(event))
    }

    fn reset_file(&mut self) {
        self.offset = 0;
        self.pending.clear();
        self.file_seq = None;
        self.line_count = 0;
    }

    fn empty_batch(&self) -> EventBatch {
        EventBatch {
            events: Vec::new(),
            offset: self.offset,
            error: None,
            more: false,
        }
    }
}

/// A stable identity for an open file: device and inode on Unix, volume
/// serial and file index on Windows. Reading the identity again through a
/// separately opened handle detects a path that was removed or replaced while
/// the first handle stayed open.
#[cfg(unix)]
pub fn file_identity(file: &File) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let metadata = file.metadata().ok()?;
    Some((metadata.dev(), metadata.ino()))
}

/// Number of directory entries that name this file. A lock file must be the
/// only name, so a hard link planted in an untrusted project cannot redirect a
/// record write into another file.
#[cfg(unix)]
pub fn file_link_count(file: &File) -> Option<u32> {
    use std::os::unix::fs::MetadataExt;
    u32::try_from(file.metadata().ok()?.nlink()).ok()
}

/// Number of directory entries that name this file. A lock file must be the
/// only name, so a hard link planted in an untrusted project cannot redirect a
/// record write into another file.
#[cfg(not(any(unix, windows)))]
pub fn file_link_count(_file: &File) -> Option<u32> {
    None
}

#[cfg(windows)]
fn handle_information(
    file: &File,
) -> Option<windows_sys::Win32::Storage::FileSystem::BY_HANDLE_FILE_INFORMATION> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
    };
    // SAFETY: the handle is valid for the lifetime of `file`, and an all-zero
    // structure is a valid initial value for this C struct.
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: `file` owns a live handle and `info` is a valid out pointer.
    let success = unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) };
    if success == 0 {
        return None;
    }
    Some(info)
}

/// A stable identity for an open file: device and inode on Unix, volume
/// serial and file index on Windows. Reading the identity again through a
/// separately opened handle detects a path that was removed or replaced while
/// the first handle stayed open.
#[cfg(windows)]
pub fn file_identity(file: &File) -> Option<(u64, u64)> {
    let info = handle_information(file)?;
    let index = (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow);
    Some((u64::from(info.dwVolumeSerialNumber), index))
}

/// Number of directory entries that name this file. A lock file must be the
/// only name, so a hard link planted in an untrusted project cannot redirect a
/// record write into another file.
#[cfg(windows)]
pub fn file_link_count(file: &File) -> Option<u32> {
    handle_information(file).map(|info| info.nNumberOfLinks)
}

/// A stable identity for an open file: device and inode on Unix, volume
/// serial and file index on Windows. Reading the identity again through a
/// separately opened handle detects a path that was removed or replaced while
/// the first handle stayed open.
#[cfg(not(any(unix, windows)))]
pub fn file_identity(file: &File) -> Option<(u64, u64)> {
    let metadata = file.metadata().ok()?;
    let created = metadata.created().ok()?;
    let elapsed = created.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some((elapsed.as_secs(), u64::from(elapsed.subsec_nanos())))
}

/// Read at most `limit + 1` bytes.
///
/// The extra byte lets a caller detect content that grew past its metadata
/// size between the length check and the read without ever allocating more
/// than the cap allows.
pub fn read_at_most(reader: impl Read, limit: usize) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    reader
        .take((limit as u64).saturating_add(1))
        .read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// Read and decode `result.json` under the result size cap.
///
/// `metadata_len` is the size observed before reading. The content is read
/// under the same cap, so a file that grows between the metadata check and the
/// read is rejected instead of being loaded whole.
fn read_result_text(reader: impl Read, metadata_len: u64) -> Result<String, String> {
    if metadata_len > MAX_RESULT_BYTES as u64 {
        return Err("result.json 超过 1 MiB 限制".to_string());
    }
    let bytes = read_at_most(reader, MAX_RESULT_BYTES)
        .map_err(|error| format!("cannot read result.json: {error}"))?;
    if bytes.len() > MAX_RESULT_BYTES {
        return Err("result.json 超过 1 MiB 限制".to_string());
    }
    String::from_utf8(bytes).map_err(|error| format!("result.json is not valid UTF-8: {error}"))
}

/// Read stored events with an inclusive sequence lower bound.
pub fn read_events(output_dir: &Path, from: u64) -> Result<Vec<EventLine>, String> {
    let path = output_dir.join("events.jsonl");
    if !path.exists() {
        return Ok(Vec::new());
    }
    if !path.is_file() {
        return Err("events.jsonl is not a file".to_string());
    }
    let metadata = fs::metadata(&path).map_err(|error| error.to_string())?;
    if metadata.len() > MAX_EVENTS_BYTES as u64 {
        return Err("events.jsonl 超过 32 MiB 快照限制".to_string());
    }
    let file = File::open(&path).map_err(|error| error.to_string())?;
    let bytes = read_at_most(file, MAX_EVENTS_BYTES).map_err(|error| error.to_string())?;
    if bytes.len() > MAX_EVENTS_BYTES {
        return Err("events.jsonl 超过 32 MiB 快照限制".to_string());
    }
    let text =
        String::from_utf8(bytes).map_err(|_| "events.jsonl is not valid UTF-8".to_string())?;
    let mut events = Vec::new();
    for (index, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let event: EventLine = serde_json::from_str(line)
            .map_err(|error| format!("invalid event line {}: {error}", index + 1))?;
        events.push(event);
    }
    heron_domain::validate_event_sequence(&events)?;
    Ok(events
        .into_iter()
        .filter(|event| event.seq >= from)
        .collect())
}

pub fn strip_appimage_python_env(command: &mut Command) {
    let appdir = std::env::var_os("APPDIR").map(PathBuf::from);
    let home = std::env::var_os("PYTHONHOME");
    let path = std::env::var_os("PYTHONPATH");
    strip_appimage_python_env_for_command(
        command,
        appdir.as_deref(),
        home.as_deref(),
        path.as_deref(),
    );
}

pub fn strip_appimage_python_env_for_command(
    command: &mut Command,
    appdir: Option<&Path>,
    home: Option<&OsStr>,
    path: Option<&OsStr>,
) {
    let Some(appdir) = appdir else {
        return;
    };
    if home.is_some_and(|home| Path::new(home).starts_with(appdir)) {
        command.env_remove("PYTHONHOME");
    }
    if let Some(path) = path {
        match python_path_without_appdir(path, appdir) {
            None => command.env_remove("PYTHONPATH"),
            Some(cleaned) => command.env("PYTHONPATH", cleaned),
        };
    }
}
fn python_path_without_appdir(value: &OsStr, appdir: &Path) -> Option<OsString> {
    let entries: Vec<_> = std::env::split_paths(value).collect();
    let kept: Vec<_> = entries
        .iter()
        .filter(|entry| !entry.starts_with(appdir))
        .cloned()
        .collect();
    if kept.len() == entries.len() {
        return Some(value.to_os_string());
    }
    if kept.is_empty() {
        return None;
    }
    std::env::join_paths(kept).ok()
}

fn runner_command(
    runner: &Runner,
    plugin_root: &Path,
    config: &Path,
    output: &Path,
    python: Option<&Path>,
) -> Result<(Command, PathBuf), String> {
    match runner {
        Runner::Python { entry, .. } => {
            let program = python.unwrap_or(Path::new("python"));
            let mut command = Command::new(program);
            strip_appimage_python_env(&mut command);
            command
                .arg(plugin_root.join(entry))
                .arg("--config")
                .arg(config)
                .arg("--output")
                .arg(output);
            Ok((command, plugin_root.to_path_buf()))
        }
        Runner::Executable { path, args, .. } => {
            let program = plugin_root.join(path);
            if !program.is_file() {
                return Err(format!("runner executable `{path}` is missing"));
            }
            let mut command = Command::new(program);
            strip_appimage_python_env(&mut command);
            for argument in args {
                command.arg(
                    argument
                        .replace("{config}", &config.display().to_string())
                        .replace("{output}", &output.display().to_string())
                        .replace("{plugin_root}", &plugin_root.display().to_string()),
                );
            }
            Ok((command, plugin_root.to_path_buf()))
        }
    }
}

fn read_tail(path: &Path, limit: usize) -> String {
    let Ok(mut file) = File::open(path) else {
        return String::new();
    };
    let Ok(length) = file.metadata().map(|metadata| metadata.len()) else {
        return String::new();
    };
    tail_from(&mut file, length, limit)
}

fn tail_from<R: Read + Seek>(reader: &mut R, length: u64, limit: usize) -> String {
    // Read a margin past the limit so trimming trailing whitespace does not
    // consume the whole tail.
    const MARGIN: u64 = 64 * 1024;
    let window = (limit as u64).saturating_add(MARGIN).min(length);
    let start = length - window;
    if reader.seek(SeekFrom::Start(start)).is_err() {
        return String::new();
    }
    let mut bytes = Vec::with_capacity(window as usize);
    if reader.take(window).read_to_end(&mut bytes).is_err() {
        return String::new();
    }
    let first = bytes
        .iter()
        .position(|byte| (byte & 0xc0) != 0x80)
        .unwrap_or(bytes.len());
    let text = String::from_utf8_lossy(&bytes[first..]);
    let text = text.trim();
    if text.len() <= limit {
        return text.to_string();
    }
    let mut start = text.len() - limit;
    while !text.is_char_boundary(start) {
        start += 1;
    }
    text[start..].to_string()
}

fn hash_file(path: &Path) -> Result<String, String> {
    let mut file = File::open(path).map_err(|error| error.to_string())?;
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer).map_err(|error| error.to_string())?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

fn outcome(status: RunStatus, exit_code: Option<i32>) -> RunOutcome {
    RunOutcome {
        status,
        exit_code,
        ..empty_outcome()
    }
}

fn empty_outcome() -> RunOutcome {
    RunOutcome {
        status: RunStatus::Running,
        exit_code: None,
        metrics: Default::default(),
        artifacts: Vec::new(),
        cleanup_confirmed: true,
        failure: None,
    }
}

fn classify_run_failure(message: &str, python_runner: bool) -> ExecFailure {
    if python_runner && (message.contains("cannot start") || message.contains("not found in PATH"))
    {
        return ExecFailure {
            code: "interpreter_spawn_failed".into(),
            message: message
                .lines()
                .next()
                .unwrap_or(message)
                .chars()
                .take(1024)
                .collect(),
            artifact: None,
            missing_dependencies: Vec::new(),
        };
    }
    classify_failure(message)
}

fn classify_failure(message: &str) -> ExecFailure {
    let mut artifact = None;
    let mut missing_dependencies = Vec::new();
    let code = if message.contains("timed out") {
        "timed_out"
    } else if message.contains("cleanup unconfirmed") {
        "cleanup_unconfirmed"
    } else if message.contains("ModuleNotFoundError") {
        if let Some(rest) = message.split("No module named").nth(1) {
            let name = rest
                .trim_start()
                .trim_start_matches(|c| c == char::from(39) || c == char::from(34))
                .split(|c| c == char::from(39) || c == char::from(34))
                .next()
                .unwrap_or("")
                .split('.')
                .next()
                .unwrap_or("");
            if !name.is_empty() {
                missing_dependencies.push(name.to_string());
            }
        }
        "dependency_missing"
    } else if message.contains("cannot open result.json") {
        "result_missing"
    } else if message.contains("result.json") {
        "result_invalid"
    } else if message.contains("artifact") {
        artifact = message
            .split("artifact `")
            .nth(1)
            .and_then(|rest| rest.split('`').next())
            .map(str::to_string);
        "artifact_missing"
    } else if message.contains("validation") {
        "validation_failed"
    } else {
        "runner_exit_nonzero"
    };
    ExecFailure {
        code: code.to_string(),
        message: message
            .lines()
            .next()
            .unwrap_or(message)
            .chars()
            .take(1024)
            .collect(),
        artifact,
        missing_dependencies,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Read, Seek, SeekFrom, Write};
    use std::sync::atomic::Ordering;
    use std::sync::atomic::{AtomicBool, AtomicUsize};
    use std::thread::sleep;
    use std::time::Instant;

    static NEXT_TEST_RUN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

    const FAKE: &str = include_str!("../tests/fixtures/fake_runner.py");

    fn event_json(seq: u64) -> String {
        serde_json::json!({
            "seq": seq,
            "ts": 1.0,
            "type": "message",
            "message": format!("event {seq}"),
        })
        .to_string()
    }

    fn event_line(seq: u64) -> String {
        format!("{}\n", event_json(seq))
    }

    const RESULT_JSON_PREFIX: &str = r#"{"metrics":{"pad":""#;
    const RESULT_JSON_SUFFIX: &str = r#""},"artifacts":[]}"#;

    fn result_json_of_size(size: usize) -> String {
        let padding = size - RESULT_JSON_PREFIX.len() - RESULT_JSON_SUFFIX.len();
        format!(
            "{RESULT_JSON_PREFIX}{}{RESULT_JSON_SUFFIX}",
            "x".repeat(padding)
        )
    }

    fn event_json_of_size(seq: u64, size: usize) -> String {
        let prefix = format!(r#"{{"seq":{seq},"ts":1.0,"type":"message","message":""#);
        let suffix = r#""}"#;
        let padding = size - prefix.len() - suffix.len();
        format!("{prefix}{}{suffix}", "x".repeat(padding))
    }

    fn append_text(path: &Path, text: &str) {
        let mut file = fs::OpenOptions::new().append(true).open(path).unwrap();
        file.write_all(text.as_bytes()).unwrap();
    }

    /// Poll until the tail reports the given file length.
    fn poll_to_offset(tail: &mut EventTail, directory: &Path, target: u64) -> Vec<EventLine> {
        let mut events = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(60);
        while tail.offset < target {
            let batch = tail.poll(directory).unwrap();
            assert!(batch.error.is_none(), "{:?}", batch.error);
            events.extend(batch.events);
            assert!(
                Instant::now() < deadline,
                "tail did not reach offset {target}"
            );
        }
        events
    }

    /// Poll until the tail rejects a line, and return that error.
    fn poll_to_error(tail: &mut EventTail, directory: &Path) -> String {
        for _ in 0..500 {
            match tail.poll(directory) {
                Ok(batch) => {
                    assert!(batch.error.is_none(), "{:?}", batch.error);
                }
                Err(error) => return error,
            }
        }
        panic!("tail did not report an error");
    }

    fn seqs(events: &[EventLine]) -> Vec<u64> {
        events.iter().map(|event| event.seq).collect()
    }

    struct CountingFile {
        file: File,
        bytes_read: usize,
    }

    impl std::io::Read for CountingFile {
        fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
            let read = self.file.read(buffer)?;
            self.bytes_read += read;
            Ok(read)
        }
    }

    struct CountingReader {
        inner: Cursor<Vec<u8>>,
        consumed: usize,
    }

    impl Read for CountingReader {
        fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
            let read = self.inner.read(buffer)?;
            self.consumed += read;
            Ok(read)
        }
    }

    impl std::io::Seek for CountingFile {
        fn seek(&mut self, position: SeekFrom) -> std::io::Result<u64> {
            self.file.seek(position)
        }
    }

    impl Seek for CountingReader {
        fn seek(&mut self, position: SeekFrom) -> std::io::Result<u64> {
            self.inner.seek(position)
        }
    }

    #[test]
    fn read_tail_keeps_utf8_boundaries() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("stderr.log");
        std::fs::write(&path, "中".repeat(800)).unwrap();
        let text = read_tail(&path, 2000);
        assert!(text.len() <= 2000);
        assert!(text.chars().all(|character| character == '中'));
        assert_eq!(read_tail(&directory.path().join("missing.log"), 2000), "");
    }

    #[test]
    fn read_tail_trims_text_and_keeps_the_limit() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("stderr.log");
        std::fs::write(&path, "  hello  \n").unwrap();
        assert_eq!(read_tail(&path, 5), "hello");
        assert_eq!(read_tail(&path, 4), "ello");
    }

    #[test]
    fn read_tail_reads_a_bounded_window() {
        let bytes = "中".repeat(400_000).into_bytes();
        let length = bytes.len() as u64;
        let mut reader = CountingReader {
            inner: Cursor::new(bytes),
            consumed: 0,
        };
        let text = tail_from(&mut reader, length, 2000);
        assert!(text.len() <= 2000);
        assert!(text.chars().all(|character| character == '中'));
        assert!(
            reader.consumed < length as usize,
            "read {} of {length} bytes",
            reader.consumed
        );
    }
    fn python() -> PathBuf {
        if let Some(path) = std::env::var_os("HERON_TEST_PYTHON") {
            return PathBuf::from(path);
        }
        let output = Command::new("uv")
            .args(["python", "find"])
            .output()
            .expect("uv is required to run execution tests");
        assert!(output.status.success(), "uv python find failed");
        PathBuf::from(String::from_utf8(output.stdout).unwrap().trim())
    }

    #[test]
    fn appimage_environment_strips_only_bundled_entries_and_probe_uses_it() {
        let appdir = Path::new("/opt/heron.AppDir");
        let bundled = appdir.join("usr/lib/python3");
        let kept: Vec<_> = ["/usr/local/lib", "/usr/lib"]
            .into_iter()
            .map(PathBuf::from)
            .collect();
        let path = std::env::join_paths(
            [bundled.as_path()]
                .into_iter()
                .chain(kept.iter().map(PathBuf::as_path)),
        )
        .unwrap();
        let mut command = Command::new("python");
        command
            .env("PYTHONHOME", appdir.join("usr"))
            .env("PYTHONPATH", &path)
            .env("UNRELATED", "kept");
        strip_appimage_python_env_for_command(
            &mut command,
            Some(appdir),
            Some(appdir.join("usr").as_os_str()),
            Some(&path),
        );
        let envs: Vec<_> = command.get_envs().collect();
        assert!(envs
            .iter()
            .any(|(key, value)| *key == "PYTHONHOME" && value.is_none()));
        let cleaned = command
            .get_envs()
            .find(|(key, _)| *key == "PYTHONPATH")
            .and_then(|(_, value)| value)
            .unwrap();
        assert_eq!(std::env::split_paths(cleaned).collect::<Vec<_>>(), kept);
        assert!(envs
            .iter()
            .any(|(key, value)| *key == "UNRELATED" && *value == Some(OsStr::new("kept"))));

        let mut untouched = Command::new("python");
        untouched
            .env("PYTHONHOME", "/usr")
            .env("PYTHONPATH", "/usr/lib");
        strip_appimage_python_env_for_command(
            &mut untouched,
            Some(appdir),
            Some(OsStr::new("/usr")),
            Some(OsStr::new("/usr/lib")),
        );
        assert_eq!(
            untouched
                .get_envs()
                .find(|(key, _)| *key == "PYTHONHOME")
                .and_then(|(_, value)| value),
            Some(OsStr::new("/usr"))
        );
        let mut absent = Command::new("python");
        strip_appimage_python_env_for_command(
            &mut absent,
            None,
            Some(appdir.as_os_str()),
            Some(Path::new("/usr/lib").as_os_str()),
        );
        assert_eq!(absent.get_envs().count(), 0);
    }

    #[test]
    fn appimage_python_path_drops_bundled_entries() {
        let appdir = Path::new("appdir");
        let joined = std::env::join_paths([
            appdir.join("usr/share/pyshared"),
            PathBuf::from("system-python"),
        ])
        .unwrap();
        let cleaned = python_path_without_appdir(&joined, appdir).unwrap();
        let entries: Vec<_> = std::env::split_paths(&cleaned).collect();
        assert_eq!(entries, vec![PathBuf::from("system-python")]);
        let only_bundled = std::env::join_paths([appdir.join("usr/share/pyshared")]).unwrap();
        assert!(python_path_without_appdir(&only_bundled, appdir).is_none());
    }

    #[test]
    fn rejects_a_timeout_that_the_clock_cannot_represent() {
        assert!(run_deadline(0, Instant::now()).is_ok());
        let error = run_deadline(u64::MAX, Instant::now()).unwrap_err();
        assert!(
            error.contains("timeout is too large for this platform"),
            "{error}"
        );

        let manifest = manifest(u64::MAX);
        let root = fixture_root();
        let output = tempfile::tempdir().unwrap();
        // Build the request directly: a rejected timeout must not need a
        // Python interpreter or any other execution fixture.
        let outcome = execute(RunRequest {
            run_id: "timeout-overflow".to_string(),
            manifest: &manifest,
            config: RunConfig {
                schema_version: heron_domain::protocol::PROTOCOL_SCHEMA_VERSION.to_string(),
                parameters: serde_json::Map::new(),
            },
            plugin_root: root.path().to_path_buf(),
            output_dir: output.path().to_path_buf(),
            python: None,
            cancel: Arc::new(AtomicBool::new(false)),
        });
        assert!(
            matches!(
                outcome.status,
                RunStatus::Failed(ref message)
                    if message.contains("timeout is too large for this platform")
            ),
            "{:?}",
            outcome.status
        );
        assert!(outcome.cleanup_confirmed);
        assert!(
            !output.path().join("run.json").exists(),
            "a rejected timeout must not leave run artifacts"
        );
    }

    fn manifest(timeout_seconds: u64) -> PluginManifest {
        serde_norway::from_str(&format!(
            r#"
schema_version: "0.1"
id: test.exec
name: Exec Test
version: "0.0.1"
science:
  theory: theory.md
runner:
  kind: python
  entry: fake_runner.py
  timeout_seconds: {timeout_seconds}
  dependencies: []
outputs:
  - {{ name: preview, format: json }}
"#
        ))
        .unwrap()
    }

    fn request<'a>(
        manifest: &'a PluginManifest,
        root: &Path,
        output: &Path,
        mode: &str,
        cancel: Arc<AtomicBool>,
    ) -> RunRequest<'a> {
        RunRequest {
            // A unique id per request keeps parallel scope tests from sharing
            // a systemd unit name.
            run_id: format!(
                "test-{}-{}",
                std::process::id(),
                NEXT_TEST_RUN.fetch_add(1, Ordering::Relaxed)
            ),
            manifest,
            config: serde_json::from_value(serde_json::json!({
                "schema_version": "0.1",
                "parameters": {"mode": mode}
            }))
            .unwrap(),
            plugin_root: root.to_path_buf(),
            output_dir: output.to_path_buf(),
            python: Some(python()),
            cancel,
        }
    }

    fn fixture_root() -> tempfile::TempDir {
        let directory = tempfile::tempdir().unwrap();
        fs::write(directory.path().join("fake_runner.py"), FAKE).unwrap();
        directory
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_cancel_after_the_runner_starts_confirms_cleanup() {
        // Without a user manager the run fails before any runner starts.
        // Passing here would assert only that "no runner" cleanup is
        // confirmed, so the environment is skipped explicitly instead.
        if let Err(reason) = linux_scope::probe_user_manager() {
            println!("skipping cancel-after-start test: {reason}");
            return;
        }
        let root = fixture_root();
        let output = tempfile::tempdir().unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let ready = output.path().join("events.jsonl");
        // The runner writes its first event as soon as it reaches its main
        // loop. Cancel only after that line is visible, and report whether it
        // ever was, so a missing runner cannot satisfy the test.
        let watcher = std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(10);
            let mut started = false;
            while Instant::now() < deadline {
                if fs::read_to_string(&ready)
                    .map(|text| text.contains('\n'))
                    .unwrap_or(false)
                {
                    started = true;
                    break;
                }
                sleep(Duration::from_millis(2));
            }
            flag.store(true, Ordering::Relaxed);
            started
        });
        let result = execute(request(
            &manifest(30),
            root.path(),
            output.path(),
            "sleep",
            cancel,
        ));
        let started = watcher.join().unwrap();
        assert!(
            started,
            "the runner never wrote an event; a cancel without a started runner proves nothing: {result:?}"
        );
        assert!(
            matches!(result.status, RunStatus::Canceled),
            "a cancel after the runner started must be reported as canceled: {result:?}"
        );
        assert!(
            result.cleanup_confirmed,
            "cleanup must be confirmed for a cancel after the runner started: {result:?}"
        );
    }

    fn tree_case(mode: &str, timeout: u64) {
        let root = fixture_root();
        let output = tempfile::tempdir().unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        let ready = output.path().join("descendant-ready");
        let flag = cancel.clone();
        let cancel_mode = mode == "tree-cancel";
        // The watcher runs until the descendant proves it started or the run
        // has finished, so a slow Python start under machine load cannot make
        // the observation window expire before the run's own deadline. The
        // timeout case gets a wide margin for that startup: with a short
        // deadline the run could be killed before the descendant exists, and
        // the test would assert on a scenario it never established.
        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = stop.clone();
        let watcher = std::thread::spawn(move || {
            while !stop_flag.load(Ordering::Relaxed) {
                if ready.exists() {
                    if cancel_mode {
                        flag.store(true, Ordering::Relaxed);
                    }
                    return true;
                }
                sleep(Duration::from_millis(20));
            }
            ready.exists()
        });
        let result = execute(request(
            &manifest(timeout),
            root.path(),
            output.path(),
            mode,
            cancel,
        ));
        stop.store(true, Ordering::Relaxed);
        assert!(watcher.join().unwrap(), "descendant did not start");
        match mode {
            "tree-cancel" => assert_eq!(result.status, RunStatus::Canceled),
            "tree-timeout" => assert!(
                matches!(result.status, RunStatus::Failed(ref e) if e.contains("timed out"))
            ),
            _ => assert_eq!(result.status, RunStatus::Succeeded),
        }
        fs::write(output.path().join("release-descendant"), "go").unwrap();
        let marker = output.path().join("descendant-wrote");
        let deadline = Instant::now() + Duration::from_secs(2);
        while !marker.exists() && Instant::now() < deadline {
            sleep(Duration::from_millis(20));
        }
        assert!(!marker.exists(), "descendant continued after {mode}");
    }

    #[test]
    fn descendants_stop_after_parent_exit() {
        tree_case("tree-exit", 30);
    }
    #[test]
    fn descendants_stop_after_cancellation() {
        tree_case("tree-cancel", 30);
    }
    #[test]
    fn descendants_stop_after_timeout() {
        // Wide enough that starting Python and the descendant under machine
        // load is not racing the deadline; the fixture proves the descendant
        // started before this timeout can kill it.
        tree_case("tree-timeout", 10);
    }
    #[cfg(target_os = "linux")]
    #[test]
    fn scope_stops_descendant_that_escapes_process_group() {
        tree_case("tree-escape", 30);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_scope_cleanup_is_decided_by_final_state() {
        use std::os::unix::fs::PermissionsExt;
        if let Some(mode) = std::env::var_os("HERON_SCOPE_FAILURE_CASE") {
            let mode = mode.to_string_lossy().to_string();
            let root = fixture_root();
            let output = tempfile::tempdir().unwrap();
            let cancel = Arc::new(AtomicBool::new(false));
            let cancel_at: Arc<std::sync::Mutex<Option<Instant>>> =
                Arc::new(std::sync::Mutex::new(None));
            let ready = std::env::var_os("HERON_SCOPE_READY").map(PathBuf::from);
            if matches!(
                mode.as_str(),
                "stop" | "pre-registration-cancel" | "wedged" | "pipe-held"
            ) {
                let flag = cancel.clone();
                let cancel_at = cancel_at.clone();
                let ready = ready.clone().expect("ready path");
                std::thread::spawn(move || {
                    // The wedged fixture hangs every show/stop from its first
                    // call, so the cancel below is requested while a state
                    // query can already be in flight; the recorded instant
                    // measures the cleanup bound from the cancel request.
                    let deadline = Instant::now() + Duration::from_secs(5);
                    while !ready.exists() && Instant::now() < deadline {
                        sleep(Duration::from_millis(10));
                    }
                    *cancel_at.lock().unwrap() = Some(Instant::now());
                    flag.store(true, Ordering::Relaxed);
                });
            }
            let started = Instant::now();
            let result = execute(request(
                &manifest(30),
                root.path(),
                output.path(),
                "ok",
                cancel,
            ));
            let elapsed = started.elapsed();
            match mode.as_str() {
                "unavailable" | "no-systemctl" => {
                    assert!(matches!(result.status, RunStatus::Failed(_)), "{result:?}");
                    assert!(result.cleanup_confirmed, "no unit existed: {result:?}");
                    if let Some(ready) = ready {
                        assert!(!ready.exists(), "launcher ran without a user manager");
                    }
                }
                "stop" => {
                    assert!(matches!(result.status, RunStatus::Failed(_)), "{result:?}");
                    assert!(!result.cleanup_confirmed, "{result:?}");
                }
                "unobserved" => {
                    assert_eq!(result.status, RunStatus::Succeeded, "{result:?}");
                    assert!(result.cleanup_confirmed, "{result:?}");
                    assert!(!fs::read_to_string(output.path().join("stderr.log"))
                        .unwrap()
                        .contains("cannot"));
                }
                "pre-registration-cancel" => {
                    let fixture = PathBuf::from(std::env::var_os("HERON_SCOPE_FIXTURE").unwrap());
                    // Outlast the fixture's delayed registration so a late unit
                    // cannot appear after the assertions below.
                    sleep(Duration::from_millis(3500));
                    let registered = fixture.join("registered").exists();
                    if result.cleanup_confirmed {
                        assert!(
                            !registered,
                            "cleanup was confirmed while a late scope still exists"
                        );
                    } else {
                        assert!(matches!(result.status, RunStatus::Failed(_)), "{result:?}");
                        let message = format!("{:?}", result.status);
                        assert!(
                            message.contains("scope heron-run-"),
                            "missing unit/recovery info: {message}"
                        );
                    }
                    // A late runner must never coexist with confirmed cleanup.
                    assert!(
                        !(result.cleanup_confirmed && fixture.join("ran").exists() && registered),
                        "late runner survived confirmed cleanup"
                    );
                }
                "launch-failure" => {
                    assert!(matches!(result.status, RunStatus::Failed(_)), "{result:?}");
                    assert!(result.cleanup_confirmed, "{result:?}");
                    let message = format!("{:?}", result.status);
                    assert!(message.contains("systemd-run exited"), "{message}");
                }
                "systemctl-hang" => {
                    assert!(matches!(result.status, RunStatus::Failed(_)), "{result:?}");
                    assert!(result.cleanup_confirmed, "no unit was launched: {result:?}");
                    let message = format!("{:?}", result.status);
                    assert!(message.contains("timed out"), "{message}");
                }
                "wedged" => {
                    assert!(matches!(result.status, RunStatus::Failed(_)), "{result:?}");
                    assert!(
                        !result.cleanup_confirmed,
                        "a wedged manager must never be reported as confirmed: {result:?}"
                    );
                    let message = format!("{:?}", result.status);
                    assert!(message.contains("cleanup unconfirmed"), "{message}");
                    // The fake manager wedges every show/stop from its first
                    // call, so this covers a cancel that arrives while a state
                    // query is already in flight. One in-flight query plus the
                    // abort budget plus the margin must stay inside
                    // CANCEL_CLEANUP_WORST_CASE, which the desktop close wait
                    // uses; the old code re-observed outside the budget and
                    // took about 40 s in this scenario.
                    let cancel_elapsed = cancel_at
                        .lock()
                        .unwrap()
                        .as_ref()
                        .map(|at| at.elapsed())
                        .expect("the fixture requested the cancel");
                    // Measured value for the evidence log; the parent test
                    // echoes this child's output under --nocapture.
                    println!("wedged cleanup took {cancel_elapsed:?} from the cancel request");
                    assert!(
                        cancel_elapsed < crate::CANCEL_CLEANUP_WORST_CASE,
                        "abort cleanup took {cancel_elapsed:?} from the cancel request, outside CANCEL_CLEANUP_WORST_CASE: {result:?}"
                    );
                    assert!(
                        elapsed < crate::CANCEL_CLEANUP_WORST_CASE,
                        "the whole wedged path took {elapsed:?}, outside CANCEL_CLEANUP_WORST_CASE: {result:?}"
                    );
                }
                "pipe-held" => {
                    assert!(matches!(result.status, RunStatus::Failed(_)), "{result:?}");
                    assert!(
                        !result.cleanup_confirmed,
                        "a pipe-holding descendant must never confirm cleanup: {result:?}"
                    );
                    let message = format!("{:?}", result.status);
                    assert!(message.contains("cleanup unconfirmed"), "{message}");
                }
                other => panic!("unknown mode {other}"),
            }
            return;
        }
        for mode in [
            "unavailable",
            "no-systemctl",
            "stop",
            "unobserved",
            "launch-failure",
            "pre-registration-cancel",
            "systemctl-hang",
            "wedged",
            "pipe-held",
        ] {
            let fixture = tempfile::tempdir().unwrap();
            let ready = fixture.path().join("launched");
            let systemctl = fixture.path().join("systemctl");
            let launcher = fixture.path().join("systemd-run");
            let (launcher_script, systemctl_script): (&str, Option<&str>) = match mode {
                "unavailable" => (
                    "#!/bin/sh
: > \"$HERON_SCOPE_READY\"
exec /bin/sleep 30
",
                    Some("#!/bin/sh
exit 1
"),
                ),
                "no-systemctl" => (
                    "#!/bin/sh
: > \"$HERON_SCOPE_READY\"
exec /bin/sleep 30
",
                    None,
                ),
                "stop" => (
                    "#!/bin/sh
: > \"$HERON_SCOPE_READY\"
exec /bin/sleep 30
",
                    Some("#!/bin/sh
case \"$2\" in show-environment) exit 0;; show) printf 'LoadState=loaded\nActiveState=active\nControlGroup=/fake\n';; stop) exit 1;; esac
"),
                ),
                "unobserved" => (
                    "#!/bin/sh
while [ \"$#\" -gt 0 ] && [ \"$1\" != \"--\" ]; do shift; done
shift
exec \"$@\"
",
                    Some("#!/bin/sh
case \"$2\" in show-environment) exit 0;; show) printf 'LoadState=not-found\nActiveState=inactive\nControlGroup=\n';; stop) echo \"Unit not loaded.\" >&2; exit 1;; esac
"),
                ),
                "pre-registration-cancel" => (
                    "#!/bin/sh
: > \"$HERON_SCOPE_READY\"
/bin/sleep 3
: > \"$HERON_SCOPE_FIXTURE/registered\"
while [ \"$#\" -gt 0 ] && [ \"$1\" != \"--\" ]; do shift; done
shift
: > \"$HERON_SCOPE_FIXTURE/ran\"
exec \"$@\"
",
                    Some("#!/bin/sh
case \"$2\" in
  show-environment) exit 0;;
  show) if [ -f \"$HERON_SCOPE_FIXTURE/registered\" ]; then printf 'ActiveState=active\nControlGroup=/fixture\n'; else printf 'ActiveState=inactive\nControlGroup=\n'; fi;;
  stop) if [ -f \"$HERON_SCOPE_FIXTURE/registered\" ]; then /bin/rm -f \"$HERON_SCOPE_FIXTURE/registered\"; exit 0; else exit 1; fi;;
esac
"),
                ),
                "systemctl-hang" => (
                    "#!/bin/sh
echo 'launcher must not run while systemctl hangs' >&2
exit 3
",
                    Some("#!/bin/sh
case \"$2\" in show-environment) exec /bin/sleep 30;; show) printf 'LoadState=not-found\nActiveState=inactive\nControlGroup=\n';; stop) exit 0;; esac
"),
                ),
                "wedged" => (
                    "#!/bin/sh
: > \"$HERON_SCOPE_READY\"
exec /bin/sleep 30
",
                    // Every state query and stop request hangs from the very
                    // first call, so a cancel can arrive while a query is
                    // already in flight; that is the worst case the abort
                    // budget bounds.
                    Some("#!/bin/sh
case \"$2\" in
  show-environment) exit 0;;
  show|stop) exec /bin/sleep 60;;
esac
"),
                ),
                "pipe-held" => (
                    "#!/bin/sh
: > \"$HERON_SCOPE_READY\"
exec /bin/sleep 30
",
                    Some("#!/bin/sh
/bin/sleep 60 &
echo $! >> \"$HERON_SCOPE_FIXTURE/holders\"
case \"$2\" in
  show-environment) exit 0;;
  show) printf 'LoadState=loaded\nActiveState=inactive\nControlGroup=\n'; exit 0;;
  stop) exit 0;;
esac
exit 1
"),
                ),
                _ => (
                    "#!/bin/sh
echo 'Failed to connect to bus' >&2
exit 3
",
                    Some("#!/bin/sh
case \"$2\" in show-environment) exit 0;; show) printf 'LoadState=not-found\nActiveState=inactive\nControlGroup=\n';; stop) exit 1;; esac
"),
                ),
            };
            if let Some(script) = systemctl_script {
                fs::write(&systemctl, script).unwrap();
                fs::set_permissions(&systemctl, fs::Permissions::from_mode(0o755)).unwrap();
            }
            fs::write(&launcher, launcher_script).unwrap();
            fs::set_permissions(&launcher, fs::Permissions::from_mode(0o755)).unwrap();
            let started = Instant::now();
            let child = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "tests::linux_scope_cleanup_is_decided_by_final_state",
                    "--nocapture",
                ])
                .env("PATH", fixture.path())
                .env("HERON_TEST_PYTHON", python())
                .env("HERON_SCOPE_FAILURE_CASE", mode)
                .env("HERON_SCOPE_READY", &ready)
                .env("HERON_SCOPE_FIXTURE", fixture.path())
                .output()
                .unwrap();
            let elapsed = started.elapsed();
            assert!(
                child.status.success(),
                "{mode}: {}{}",
                String::from_utf8_lossy(&child.stdout),
                String::from_utf8_lossy(&child.stderr)
            );
            // The wedged scenario covers one in-flight query plus the whole
            // abort budget, so its bound is the same constant the desktop
            // close wait uses; its inner process asserts the bound from the
            // cancel request as well.
            let bound = if mode == "wedged" {
                crate::CANCEL_CLEANUP_WORST_CASE
            } else {
                Duration::from_secs(25)
            };
            assert!(
                elapsed < bound,
                "{mode} took {elapsed:?}; a hanging systemctl must be bounded"
            );
            if mode == "wedged" {
                // Echo the inner scenario's measured cleanup time so the
                // --nocapture evidence log records the actual bound.
                print!("{}", String::from_utf8_lossy(&child.stdout));
            }
            if mode == "pipe-held" {
                // The fake systemctl leaves a descendant holding each pipe; the
                // fixture recorded its pid so the test can end it.
                let holders =
                    fs::read_to_string(fixture.path().join("holders")).unwrap_or_default();
                for pid in holders
                    .split_whitespace()
                    .filter_map(|pid| pid.parse::<i32>().ok())
                {
                    // SAFETY: the pid was recorded by this fixture's own fake
                    // systemctl, so it addresses the holder it created.
                    unsafe {
                        libc::kill(pid, libc::SIGKILL);
                    }
                }
            }
        }
    }

    #[test]
    fn succeeds_and_verifies_artifacts() {
        let root = fixture_root();
        let output = tempfile::tempdir().unwrap();
        let outcome = execute(request(
            &manifest(30),
            root.path(),
            output.path(),
            "ok",
            Arc::new(AtomicBool::new(false)),
        ));
        assert_eq!(outcome.status, RunStatus::Succeeded, "{:?}", outcome);
        assert_eq!(outcome.exit_code, Some(0));
        assert_eq!(outcome.metrics["ok"], 1);
        assert_eq!(outcome.artifacts.len(), 1);
        assert_eq!(outcome.artifacts[0].sha256.len(), 64);
        assert_eq!(read_events(output.path(), u64::MAX).unwrap().len(), 0);
        let events = read_events(output.path(), 1).unwrap();
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].seq, 1);
        assert_eq!(events[1].seq, 2);
        let all = read_events(output.path(), 0).unwrap();
        assert_eq!(all.len(), 3);
        assert_eq!(all[0].seq, 0);
    }

    #[test]
    fn result_json_at_the_cap_is_accepted() {
        let output = tempfile::tempdir().unwrap();
        let mut manifest = manifest(30);
        manifest.outputs.clear();
        let text = result_json_of_size(MAX_RESULT_BYTES);
        assert_eq!(text.len(), MAX_RESULT_BYTES);
        fs::write(output.path().join("result.json"), &text).unwrap();
        let outcome = verify_results(&manifest, output.path(), Some(0)).unwrap();
        assert_eq!(outcome.status, RunStatus::Succeeded, "{:?}", outcome);
        let padding = MAX_RESULT_BYTES - RESULT_JSON_PREFIX.len() - RESULT_JSON_SUFFIX.len();
        assert_eq!(outcome.metrics["pad"].as_str().unwrap().len(), padding);
    }

    #[test]
    fn result_json_over_the_cap_is_rejected() {
        let output = tempfile::tempdir().unwrap();
        let mut manifest = manifest(30);
        manifest.outputs.clear();
        let text = result_json_of_size(MAX_RESULT_BYTES + 1);
        assert_eq!(text.len(), MAX_RESULT_BYTES + 1);
        fs::write(output.path().join("result.json"), &text).unwrap();
        let error = match verify_results(&manifest, output.path(), Some(0)) {
            Err(error) => error,
            Ok(outcome) => panic!("expected the cap error, got status {:?}", outcome.status),
        };
        assert!(error.contains("1 MiB"), "{error}");
    }

    struct EndlessReader {
        consumed: Arc<AtomicUsize>,
    }

    impl Read for EndlessReader {
        fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
            buffer.fill(b'x');
            self.consumed.fetch_add(buffer.len(), Ordering::Relaxed);
            Ok(buffer.len())
        }
    }

    #[test]
    fn result_json_that_grows_after_the_metadata_check_is_rejected() {
        // The metadata check saw an empty file; the content is one byte over.
        let error = match read_result_text(Cursor::new(vec![b'x'; MAX_RESULT_BYTES + 1]), 0) {
            Err(error) => error,
            Ok(text) => panic!("expected the cap error, got {} bytes", text.len()),
        };
        assert!(error.contains("1 MiB"), "{error}");
    }

    #[test]
    fn result_json_from_an_endless_reader_stops_at_the_cap() {
        let consumed = Arc::new(AtomicUsize::new(0));
        let reader = EndlessReader {
            consumed: consumed.clone(),
        };
        let error = match read_result_text(reader, 0) {
            Err(error) => error,
            Ok(text) => panic!("expected the cap error, got {} bytes", text.len()),
        };
        assert!(error.contains("1 MiB"), "{error}");
        assert_eq!(
            consumed.load(Ordering::Relaxed),
            MAX_RESULT_BYTES + 1,
            "the read must stop one byte past the cap"
        );
    }

    // Windows has no /dev/zero-style endless file reachable through a path, so
    // the endless-reader test above covers the same cap there.
    #[cfg(unix)]
    #[test]
    fn result_json_symlink_to_dev_zero_is_bounded() {
        let output = tempfile::tempdir().unwrap();
        let path = output.path().join("result.json");
        std::os::unix::fs::symlink("/dev/zero", &path).unwrap();
        let mut manifest = manifest(30);
        manifest.outputs.clear();
        let started = Instant::now();
        let error = match verify_results(&manifest, output.path(), Some(0)) {
            Err(error) => error,
            Ok(outcome) => panic!("expected the cap error, got status {:?}", outcome.status),
        };
        assert!(error.contains("1 MiB"), "{error}");
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn result_json_with_invalid_utf8_reports_a_utf8_error() {
        let output = tempfile::tempdir().unwrap();
        let path = output.path().join("result.json");
        fs::write(&path, [b'{', 0xff, 0xfe, b'}']).unwrap();
        let mut manifest = manifest(30);
        manifest.outputs.clear();
        let error = match verify_results(&manifest, output.path(), Some(0)) {
            Err(error) => error,
            Ok(outcome) => panic!("expected a UTF-8 error, got {:?}", outcome.status),
        };
        assert!(error.contains("UTF-8"), "{error}");
        assert!(!error.contains("missing"), "{error}");
    }

    #[cfg(unix)]
    #[test]
    fn a_planted_run_json_symlink_is_not_followed() {
        let root = fixture_root();
        let output = tempfile::tempdir().unwrap();
        let victim = output.path().join("victim.txt");
        fs::write(&victim, "keep").unwrap();
        std::os::unix::fs::symlink(&victim, output.path().join("run.json")).unwrap();
        let outcome = execute(request(
            &manifest(30),
            root.path(),
            output.path(),
            "ok",
            Arc::new(AtomicBool::new(false)),
        ));
        match &outcome.status {
            RunStatus::Failed(error) => assert!(error.contains("run.json"), "{error}"),
            other => panic!("a planted symlink must fail the run, got {other:?}"),
        }
        assert_eq!(fs::read_to_string(&victim).unwrap(), "keep");
    }

    #[cfg(windows)]
    #[test]
    fn a_planted_run_json_symlink_is_not_followed() {
        let root = fixture_root();
        let output = tempfile::tempdir().unwrap();
        let victim = output.path().join("victim.txt");
        fs::write(&victim, "keep").unwrap();
        let link = output.path().join("run.json");
        match std::os::windows::fs::symlink_file(&victim, &link) {
            Ok(()) => {
                let outcome = execute(request(
                    &manifest(30),
                    root.path(),
                    output.path(),
                    "ok",
                    Arc::new(AtomicBool::new(false)),
                ));
                match &outcome.status {
                    RunStatus::Failed(error) => assert!(error.contains("run.json"), "{error}"),
                    other => panic!("a planted symlink must fail the run, got {other:?}"),
                }
                assert_eq!(fs::read_to_string(&victim).unwrap(), "keep");
            }
            Err(error) => {
                // Creating a symlink needs SeCreateSymbolicLinkPrivilege or
                // Developer Mode. Without it this host cannot plant the link,
                // so FILE_FLAG_OPEN_REPARSE_POINT is not exercised here; the
                // existing-name refusal still covers a pre-planted file.
                fs::write(&link, "planted").unwrap();
                let outcome = execute(request(
                    &manifest(30),
                    root.path(),
                    output.path(),
                    "ok",
                    Arc::new(AtomicBool::new(false)),
                ));
                match &outcome.status {
                    RunStatus::Failed(error) => assert!(error.contains("run.json"), "{error}"),
                    other => panic!("an existing run.json must fail the run, got {other:?}"),
                }
                assert_eq!(fs::read_to_string(&link).unwrap(), "planted");
                println!(
                    "symlink creation unavailable ({error}); asserted the existing-name refusal"
                );
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_new_run_directory_is_private() {
        use std::os::unix::fs::PermissionsExt;
        let root = fixture_root();
        let output = tempfile::tempdir().unwrap();
        let run_dir = output.path().join("run");
        let outcome = execute(request(
            &manifest(30),
            root.path(),
            &run_dir,
            "ok",
            Arc::new(AtomicBool::new(false)),
        ));
        assert_eq!(outcome.status, RunStatus::Succeeded, "{outcome:?}");
        let mode = fs::metadata(&run_dir).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o700, "run directory mode {mode:o}");
    }

    #[cfg(windows)]
    #[test]
    fn failed_spawn_reports_confirmed_cleanup_for_an_empty_job() {
        let root = fixture_root();
        let output = tempfile::tempdir().unwrap();
        let manifest = manifest(30);
        let mut run_request = request(
            &manifest,
            root.path(),
            output.path(),
            "ok",
            Arc::new(AtomicBool::new(false)),
        );
        run_request.python = Some(PathBuf::from("heron-missing-python-for-test.exe"));
        let outcome = execute(run_request);
        assert!(
            matches!(outcome.status, RunStatus::Failed(_)),
            "{outcome:?}"
        );
        assert!(
            outcome.cleanup_confirmed,
            "no process was created, so cleanup must be confirmed: {outcome:?}"
        );
        assert_eq!(outcome.failure.unwrap().code, "interpreter_spawn_failed");
    }

    #[test]
    fn oversized_result_json_fails_the_run() {
        let root = fixture_root();
        let output = tempfile::tempdir().unwrap();
        let outcome = execute(request(
            &manifest(30),
            root.path(),
            output.path(),
            "oversized-result",
            Arc::new(AtomicBool::new(false)),
        ));
        match &outcome.status {
            RunStatus::Failed(error) => assert!(error.contains("1 MiB"), "{error}"),
            other => panic!("expected a failed run, got {other:?}"),
        }
    }

    #[test]
    fn read_events_still_parses_a_small_snapshot() {
        let output = tempfile::tempdir().unwrap();
        let path = output.path().join("events.jsonl");
        fs::write(
            &path,
            format!("{}{}{}", event_line(0), event_line(1), event_line(2)),
        )
        .unwrap();
        assert_eq!(seqs(&read_events(output.path(), 0).unwrap()), vec![0, 1, 2]);
        assert_eq!(seqs(&read_events(output.path(), 1).unwrap()), vec![1, 2]);
        let mut tail = EventTail::new();
        let batch = tail.poll(output.path()).unwrap();
        assert!(batch.error.is_none());
        assert_eq!(seqs(&batch.events), vec![0, 1, 2]);
    }

    #[test]
    fn read_events_distinguishes_missing_from_non_file() {
        let missing = tempfile::tempdir().unwrap();
        assert!(read_events(missing.path(), 0).unwrap().is_empty());
        let non_file = tempfile::tempdir().unwrap();
        fs::create_dir(non_file.path().join("events.jsonl")).unwrap();
        let error = read_events(non_file.path(), 0).unwrap_err();
        assert!(error.contains("not a file"), "{error}");
    }

    #[test]
    fn read_events_rejects_a_snapshot_that_does_not_start_at_zero() {
        let output = tempfile::tempdir().unwrap();
        let path = output.path().join("events.jsonl");
        fs::write(&path, format!("{}{}", event_line(3), event_line(4))).unwrap();
        let error = read_events(output.path(), 0).unwrap_err();
        assert!(error.contains("start at sequence number 0"), "{error}");
    }

    #[test]
    fn read_events_rejects_a_snapshot_over_the_cap() {
        let output = tempfile::tempdir().unwrap();
        let path = output.path().join("events.jsonl");
        File::create(&path)
            .unwrap()
            .set_len(MAX_EVENTS_BYTES as u64 + 1)
            .unwrap();
        let error = read_events(output.path(), 0).unwrap_err();
        assert!(error.contains("32 MiB"), "{error}");
    }

    #[test]
    fn bounded_read_stops_one_byte_past_the_cap() {
        let over = read_at_most(
            Cursor::new(vec![b'x'; MAX_EVENTS_BYTES + 1]),
            MAX_EVENTS_BYTES,
        )
        .unwrap();
        assert_eq!(over.len(), MAX_EVENTS_BYTES + 1);
        let exact = read_at_most(Cursor::new(vec![b'x'; MAX_EVENTS_BYTES]), MAX_EVENTS_BYTES);
        assert_eq!(exact.unwrap().len(), MAX_EVENTS_BYTES);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn systemctl_output_reads_stop_one_byte_past_the_cap() {
        let exact = read_at_most(
            Cursor::new(vec![b'x'; SYSTEMCTL_OUTPUT_LIMIT]),
            SYSTEMCTL_OUTPUT_LIMIT,
        )
        .unwrap();
        assert_eq!(exact.len(), SYSTEMCTL_OUTPUT_LIMIT);
        let over = read_at_most(
            Cursor::new(vec![b'x'; SYSTEMCTL_OUTPUT_LIMIT + 1]),
            SYSTEMCTL_OUTPUT_LIMIT,
        )
        .unwrap();
        assert_eq!(over.len(), SYSTEMCTL_OUTPUT_LIMIT + 1);
        // The captured reader probes one byte past the cap and then discards
        // it, so the stream a caller receives never exceeds the documented cap.
        let receiver = crate::scope_io::spawn_reader(
            Cursor::new(vec![b'x'; SYSTEMCTL_OUTPUT_LIMIT + 1]),
            SYSTEMCTL_OUTPUT_LIMIT,
        );
        let captured = crate::scope_io::collect(Some(receiver), std::time::Duration::from_secs(1));
        assert_eq!(captured.len(), SYSTEMCTL_OUTPUT_LIMIT);
    }

    #[test]
    fn file_link_count_tracks_hard_links() {
        let output = tempfile::tempdir().unwrap();
        let path = output.path().join("lock");
        fs::write(&path, b"record").unwrap();
        let file = File::open(&path).unwrap();
        assert_eq!(file_link_count(&file), Some(1));
        fs::hard_link(&path, output.path().join("other")).unwrap();
        assert_eq!(file_link_count(&file), Some(2));
    }

    #[test]
    fn incremental_tail_reads_only_appended_bytes() {
        let output = tempfile::tempdir().unwrap();
        let path = output.path().join("events.jsonl");
        let mut text = String::new();
        for seq in 0..2000 {
            text.push_str(&event_line(seq));
        }
        fs::write(&path, &text).unwrap();

        let file = File::open(&path).unwrap();
        let metadata = file.metadata().unwrap();
        let identity = file_identity(&file);
        let mut reader = CountingFile {
            file,
            bytes_read: 0,
        };
        let mut tail = EventTail::new();
        let batch = tail
            .read_from(&mut reader, metadata.len(), identity)
            .unwrap();
        assert!(batch.error.is_none());
        assert_eq!(seqs(&batch.events), (0..2000).collect::<Vec<_>>());
        assert_eq!(batch.offset, metadata.len());
        assert_eq!(reader.bytes_read as u64, metadata.len());

        let appended = event_line(2000);
        append_text(&path, &appended);
        let metadata = fs::metadata(&path).unwrap();
        let identity = file_identity(&reader.file);
        reader.bytes_read = 0;
        let batch = tail
            .read_from(&mut reader, metadata.len(), identity)
            .unwrap();
        assert!(batch.error.is_none());
        assert_eq!(seqs(&batch.events), vec![2000]);
        assert_eq!(reader.bytes_read, appended.len());
        assert_eq!(batch.offset, metadata.len());
    }

    #[test]
    fn event_tail_100k_scale_reads_only_appended_bytes() {
        const INITIAL: u64 = 100_000;
        const POLLS: u64 = 100;
        const BATCH: u64 = 100;
        let output = tempfile::tempdir().unwrap();
        let path = output.path().join("events.jsonl");
        let mut text = String::new();
        for seq in 0..INITIAL {
            text.push_str(&event_line(seq));
        }
        fs::write(&path, &text).unwrap();
        let full_len = fs::metadata(&path).unwrap().len();
        let file = File::open(&path).unwrap();
        let identity = file_identity(&file);
        let mut reader = CountingFile {
            file,
            bytes_read: 0,
        };
        let mut tail = EventTail::new();
        let started = Instant::now();
        let mut initial_events = Vec::new();
        let mut initial_bytes = 0u64;
        let mut initial_polls = 0u64;
        loop {
            reader.bytes_read = 0;
            let batch = tail.read_from(&mut reader, full_len, identity).unwrap();
            assert!(batch.error.is_none());
            initial_events.extend(batch.events);
            initial_bytes += reader.bytes_read as u64;
            initial_polls += 1;
            assert!(
                reader.bytes_read <= EVENT_POLL_BYTES,
                "poll read {} bytes",
                reader.bytes_read
            );
            if batch.offset == full_len {
                break;
            }
            assert!(initial_polls < 1_000, "tail did not reach the end");
        }
        assert_eq!(initial_events.len(), INITIAL as usize);
        assert_eq!(initial_bytes, full_len);
        assert!(
            initial_polls > 1,
            "a {full_len}-byte append must take more than one bounded poll"
        );

        let mut appended_total = 0u64;
        let mut tail_bytes = initial_bytes;
        let mut seq = INITIAL;
        for poll in 0..POLLS {
            let mut appended = String::new();
            for _ in 0..BATCH {
                appended.push_str(&event_line(seq));
                seq += 1;
            }
            append_text(&path, &appended);
            appended_total += appended.len() as u64;
            let len = fs::metadata(&path).unwrap().len();
            let identity = file_identity(&reader.file);
            reader.bytes_read = 0;
            let batch = tail.read_from(&mut reader, len, identity).unwrap();
            assert!(batch.error.is_none(), "{:?}", batch.error);
            assert_eq!(batch.events.len(), BATCH as usize);
            assert_eq!(
                reader.bytes_read as u64,
                appended.len() as u64,
                "poll {poll} reread bytes from the full file"
            );
            tail_bytes += reader.bytes_read as u64;
        }
        let final_len = fs::metadata(&path).unwrap().len();
        let elapsed = started.elapsed();
        let legacy_full_read_bytes = final_len * (POLLS + 1);
        assert_eq!(final_len, full_len + appended_total);
        assert_eq!(tail_bytes, final_len);
        assert!(tail_bytes < legacy_full_read_bytes);
        println!(
            "EVENT_TAIL_SCALE lines={} full_bytes={} appended_bytes={} polls={} tail_bytes={} legacy_full_read_bytes={} elapsed_ms={}",
            INITIAL + POLLS * BATCH,
            full_len,
            appended_total,
            POLLS,
            tail_bytes,
            legacy_full_read_bytes,
            elapsed.as_millis()
        );
    }

    #[test]
    fn incremental_tail_keeps_partial_lines_until_complete() {
        let output = tempfile::tempdir().unwrap();
        let path = output.path().join("events.jsonl");
        let mut tail = EventTail::new();
        let second = event_json(1);
        let split = second.len() / 2;
        let mut first_batch = event_line(0);
        first_batch.push_str(&second[..split]);
        fs::write(&path, &first_batch).unwrap();

        let batch = tail.poll(output.path()).unwrap();
        assert_eq!(seqs(&batch.events), vec![0]);
        assert_eq!(batch.offset, first_batch.len() as u64);
        assert!(tail.poll(output.path()).unwrap().events.is_empty());

        let mut rest = second[split..].to_string();
        rest.push('\n');
        rest.push_str(&event_line(2));
        rest.push_str(&event_json(3));
        append_text(&path, &rest);
        let batch = tail.poll(output.path()).unwrap();
        assert_eq!(seqs(&batch.events), vec![1, 2]);
        assert_eq!(batch.offset, fs::metadata(&path).unwrap().len());
        assert_eq!(tail.finish().unwrap().unwrap().seq, 3);
    }

    #[test]
    fn event_tail_rejects_an_oversized_pending_line() {
        let output = tempfile::tempdir().unwrap();
        let path = output.path().join("events.jsonl");
        let line = event_json_of_size(0, EVENT_LINE_LIMIT + 1);
        assert_eq!(line.len(), EVENT_LINE_LIMIT + 1);
        let split = EVENT_LINE_LIMIT / 2;
        fs::write(&path, &line[..split]).unwrap();
        let mut tail = EventTail::new();
        let file_len = fs::metadata(&path).unwrap().len();
        let batch = tail.poll(output.path()).unwrap();
        assert!(batch.events.is_empty());
        assert!(batch.error.is_none());
        append_text(&path, &line[split..]);
        assert!(
            file_len < fs::metadata(&path).unwrap().len(),
            "the appended half must extend the file"
        );
        let error = poll_to_error(&mut tail, output.path());
        assert!(error.contains("8 MiB"), "{error}");
    }

    #[test]
    fn event_tail_rejects_an_oversized_line_after_a_complete_line() {
        let output = tempfile::tempdir().unwrap();
        let path = output.path().join("events.jsonl");
        let mut text = event_line(0);
        text.push_str(&event_json_of_size(1, EVENT_LINE_LIMIT + 1));
        fs::write(&path, &text).unwrap();
        let mut tail = EventTail::new();
        let error = poll_to_error(&mut tail, output.path());
        assert!(error.contains("8 MiB"), "{error}");
    }

    #[test]
    fn event_tail_rejects_a_complete_line_over_the_limit() {
        let output = tempfile::tempdir().unwrap();
        let path = output.path().join("events.jsonl");
        let mut text = event_line(0);
        text.push_str(&event_json_of_size(1, EVENT_LINE_LIMIT + 1));
        text.push('\n');
        fs::write(&path, &text).unwrap();
        let mut tail = EventTail::new();
        let error = poll_to_error(&mut tail, output.path());
        assert!(error.contains("8 MiB"), "{error}");
    }

    #[test]
    fn event_tail_bounds_a_burst_to_one_poll_budget() {
        const COUNT: u64 = 40_000;
        let output = tempfile::tempdir().unwrap();
        let path = output.path().join("events.jsonl");
        let mut text = String::new();
        for seq in 0..COUNT {
            text.push_str(&event_line(seq));
        }
        fs::write(&path, &text).unwrap();
        let file_len = fs::metadata(&path).unwrap().len();
        assert!(
            file_len > 2 * EVENT_POLL_BYTES as u64,
            "the burst must span multiple polls"
        );
        let file = File::open(&path).unwrap();
        let identity = file_identity(&file);
        let mut reader = CountingFile {
            file,
            bytes_read: 0,
        };
        let mut tail = EventTail::new();
        let mut events = Vec::new();
        let mut polls = 0;
        let mut total = 0u64;
        loop {
            reader.bytes_read = 0;
            let batch = tail.read_from(&mut reader, file_len, identity).unwrap();
            assert!(batch.error.is_none(), "{:?}", batch.error);
            assert!(
                reader.bytes_read <= EVENT_POLL_BYTES,
                "poll read {} bytes",
                reader.bytes_read
            );
            total += reader.bytes_read as u64;
            events.extend(batch.events);
            polls += 1;
            assert!(polls < 1_000, "tail did not reach the end");
            if batch.offset == file_len {
                break;
            }
        }
        assert_eq!(seqs(&events), (0..COUNT).collect::<Vec<_>>());
        assert_eq!(total, file_len);
        assert!(polls > 1, "the burst must take more than one poll");
    }

    #[test]
    fn event_tail_bounds_whitespace_lines_per_poll() {
        let output = tempfile::tempdir().unwrap();
        let path = output.path().join("events.jsonl");
        fs::write(&path, vec![b'\n'; 1024 * 1024]).unwrap();
        let file_len = fs::metadata(&path).unwrap().len();
        let file = File::open(&path).unwrap();
        let identity = file_identity(&file);
        let mut reader = CountingFile {
            file,
            bytes_read: 0,
        };
        let mut tail = EventTail::new();
        let mut polls = 0;
        loop {
            reader.bytes_read = 0;
            let batch = tail.read_from(&mut reader, file_len, identity).unwrap();
            assert!(batch.error.is_none(), "{:?}", batch.error);
            assert!(batch.events.is_empty());
            assert!(
                reader.bytes_read <= EVENT_POLL_BYTES,
                "poll read {} bytes",
                reader.bytes_read
            );
            polls += 1;
            assert!(polls < 1_000, "tail did not reach the end");
            if batch.offset == file_len {
                break;
            }
        }
        assert!(polls > 1, "the stream must take more than one poll");
    }

    #[test]
    fn event_tail_accepts_a_pending_line_exactly_at_the_limit() {
        let output = tempfile::tempdir().unwrap();
        let path = output.path().join("events.jsonl");
        let line = event_json_of_size(0, EVENT_LINE_LIMIT);
        assert_eq!(line.len(), EVENT_LINE_LIMIT);
        fs::write(&path, &line).unwrap();
        let mut tail = EventTail::new();
        let file_len = fs::metadata(&path).unwrap().len();
        assert!(poll_to_offset(&mut tail, output.path(), file_len).is_empty());
        append_text(&path, "\n");
        let events = poll_to_offset(&mut tail, output.path(), file_len + 1);
        assert_eq!(seqs(&events), vec![0]);
        let message = events[0].message.as_deref().unwrap();
        assert!(!message.is_empty());
        assert!(message.ends_with('x'));
    }

    #[test]
    fn event_tail_finish_rejects_a_buffered_line_over_the_limit() {
        let mut tail = EventTail::new();
        tail.pending = event_json_of_size(0, EVENT_LINE_LIMIT + 1).into_bytes();
        let error = tail.finish().unwrap_err();
        assert!(error.contains("8 MiB"), "{error}");
    }

    #[cfg(any(unix, windows))]
    #[test]
    fn incremental_tail_restarts_safely_after_truncation_and_replacement() {
        let output = tempfile::tempdir().unwrap();
        let path = output.path().join("events.jsonl");
        let mut tail = EventTail::new();
        let mut initial = String::new();
        for seq in 0..3 {
            initial.push_str(&event_line(seq));
        }
        fs::write(&path, &initial).unwrap();
        assert_eq!(
            seqs(&tail.poll(output.path()).unwrap().events),
            vec![0, 1, 2]
        );

        fs::write(&path, "").unwrap();
        let batch = tail.poll(output.path()).unwrap();
        assert!(batch.events.is_empty());
        assert_eq!(batch.offset, 0);

        let mut continued = String::new();
        for seq in 3..5 {
            continued.push_str(&event_line(seq));
        }
        append_text(&path, &continued);
        assert_eq!(seqs(&tail.poll(output.path()).unwrap().events), vec![3, 4]);

        let replacement = output.path().join("replacement.jsonl");
        let mut replaced_text = String::new();
        for seq in 0..3 {
            replaced_text.push_str(&event_line(seq));
        }
        fs::write(&replacement, &replaced_text).unwrap();
        fs::remove_file(&path).unwrap();
        fs::rename(&replacement, &path).unwrap();

        let batch = tail.poll(output.path()).unwrap();
        assert!(batch.error.is_none());
        assert!(batch.events.is_empty());
        assert_eq!(batch.offset, replaced_text.len() as u64);
        let rest: String = (3..8).map(event_line).collect();
        append_text(&path, &rest);
        let batch = tail.poll(output.path()).unwrap();
        assert!(batch.error.is_none());
        assert_eq!(seqs(&batch.events), vec![5, 6, 7]);
        assert_eq!(batch.offset, (replaced_text.len() + rest.len()) as u64);
    }

    #[test]
    fn incremental_tail_reports_corrupt_complete_lines_and_holds_partial_tail() {
        let output = tempfile::tempdir().unwrap();
        let path = output.path().join("events.jsonl");
        let mut tail = EventTail::new();
        let mut corrupt = event_line(0);
        corrupt.push_str("not json\n");
        fs::write(&path, &corrupt).unwrap();
        let batch = tail.poll(output.path()).unwrap();
        let error = batch.error.unwrap();
        assert!(error.contains("invalid event line 2"), "{error}");
        assert_eq!(seqs(&batch.events), vec![0]);
        assert_eq!(batch.offset, event_line(0).len() as u64);

        let second = event_json(1);
        let split = second.len() / 2;
        let mut partial = event_line(0);
        partial.push_str(&second[..split]);
        fs::write(&path, &partial).unwrap();
        let batch = tail.poll(output.path()).unwrap();
        assert!(batch.events.is_empty());
        assert!(batch.error.is_none());
        assert_eq!(batch.offset, partial.len() as u64);

        let mut rest = second[split..].to_string();
        rest.push('\n');
        append_text(&path, &rest);
        let batch = tail.poll(output.path()).unwrap();
        assert_eq!(seqs(&batch.events), vec![1]);
        append_text(&path, "{\"seq\":");
        assert!(tail.poll(output.path()).unwrap().events.is_empty());
        assert!(tail.finish().unwrap().is_none());
    }

    #[test]
    fn incremental_tail_handles_missing_empty_and_created_files() {
        let output = tempfile::tempdir().unwrap();
        let path = output.path().join("events.jsonl");
        let mut tail = EventTail::new();

        let batch = tail.poll(output.path()).unwrap();
        assert!(batch.events.is_empty());
        assert_eq!(batch.offset, 0);

        fs::write(&path, "").unwrap();
        let batch = tail.poll(output.path()).unwrap();
        assert!(batch.events.is_empty());
        assert_eq!(batch.offset, 0);

        append_text(&path, &event_line(0));
        let batch = tail.poll(output.path()).unwrap();
        assert_eq!(seqs(&batch.events), vec![0]);
        assert_eq!(batch.offset, event_line(0).len() as u64);
    }

    #[test]
    fn incremental_tail_rejects_appended_sequence_gaps() {
        let output = tempfile::tempdir().unwrap();
        let path = output.path().join("events.jsonl");
        let mut tail = EventTail::new();
        let mut text = event_line(0);
        text.push_str(&event_line(1));
        fs::write(&path, &text).unwrap();
        assert_eq!(seqs(&tail.poll(output.path()).unwrap().events), vec![0, 1]);

        append_text(&path, &event_line(3));
        let batch = tail.poll(output.path()).unwrap();
        let error = batch.error.unwrap();
        assert!(error.contains("non-contiguous"), "{error}");
        assert_eq!(batch.offset, text.len() as u64);

        let mut fixed = text;
        fixed.push_str(&event_line(2));
        fs::write(&path, &fixed).unwrap();
        assert_eq!(seqs(&tail.poll(output.path()).unwrap().events), vec![2]);
    }

    #[test]
    fn fails_when_artifact_is_missing() {
        let root = fixture_root();
        let output = tempfile::tempdir().unwrap();
        let outcome = execute(request(
            &manifest(30),
            root.path(),
            output.path(),
            "missing",
            Arc::new(AtomicBool::new(false)),
        ));
        assert!(matches!(outcome.status, RunStatus::Failed(_)));
    }

    #[test]
    fn fails_on_nonzero_exit() {
        let root = fixture_root();
        let output = tempfile::tempdir().unwrap();
        let outcome = execute(request(
            &manifest(30),
            root.path(),
            output.path(),
            "fail",
            Arc::new(AtomicBool::new(false)),
        ));
        assert!(matches!(outcome.status, RunStatus::Failed(_)));
        assert_eq!(outcome.exit_code, Some(2));
    }

    #[test]
    fn cancels_running_process() {
        let root = fixture_root();
        let output = tempfile::tempdir().unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        std::thread::spawn(move || {
            sleep(Duration::from_millis(400));
            flag.store(true, Ordering::Relaxed);
        });
        let started = Instant::now();
        let outcome = execute(request(
            &manifest(30),
            root.path(),
            output.path(),
            "sleep",
            cancel,
        ));
        assert_eq!(outcome.status, RunStatus::Canceled);
        assert!(started.elapsed() < Duration::from_secs(8));
    }

    #[test]
    fn times_out_slow_process() {
        let root = fixture_root();
        let output = tempfile::tempdir().unwrap();
        let started = Instant::now();
        let outcome = execute(request(
            &manifest(1),
            root.path(),
            output.path(),
            "sleep",
            Arc::new(AtomicBool::new(false)),
        ));
        assert!(matches!(outcome.status, RunStatus::Failed(_)));
        assert!(started.elapsed() < Duration::from_secs(8));
    }

    #[test]
    fn scope_units_are_derived_from_the_run_id() {
        let unit = scope_unit_for_run("1750000000000-1234");
        assert_eq!(unit, "heron-run-1750000000000-1234.scope");
        assert!(is_scope_unit(&unit));
        assert!(is_scope_unit(&scope_unit_for_run(
            "project-1750000000000-1234"
        )));

        // Recovery reads the name from a file, so option-like and foreign
        // names must never reach systemctl as a unit argument.
        assert!(!is_scope_unit("--all"));
        assert!(!is_scope_unit("-H"));
        assert!(!is_scope_unit("heron-run-.scope"));
        assert!(!is_scope_unit("other.scope"));
        assert!(!is_scope_unit("heron-run-abc.service"));
        assert!(!is_scope_unit(&format!(
            "heron-run-{}.scope",
            "x".repeat(201)
        )));
    }
}

#[cfg(test)]
mod failure_tests {
    use super::*;

    #[test]
    fn classifies_stable_failure_codes() {
        assert_eq!(classify_failure("run timed out").code, "timed_out");
        assert_eq!(
            classify_failure("cleanup unconfirmed").code,
            "cleanup_unconfirmed"
        );
        assert_eq!(
            classify_failure("cannot open result.json: missing").code,
            "result_missing"
        );
        assert_eq!(
            classify_failure("invalid result.json: bad").code,
            "result_invalid"
        );
        let artifact = classify_failure("artifact `samples.png` is missing");
        assert_eq!(artifact.code, "artifact_missing");
        assert_eq!(artifact.artifact.as_deref(), Some("samples.png"));
        assert_eq!(
            classify_failure("runner exited with status Some(1)").code,
            "runner_exit_nonzero"
        );
        let module = classify_failure("ModuleNotFoundError: No module named 'pkg.sub'");
        assert_eq!(module.code, "dependency_missing");
        assert_eq!(module.missing_dependencies, vec!["pkg"]);
        let double = classify_failure("ModuleNotFoundError: No module named \"other.dep\"");
        assert_eq!(double.missing_dependencies, vec!["other"]);
        assert_eq!(
            classify_failure("validation failed").code,
            "validation_failed"
        );
        let long = "x".repeat(4096)
            + "
raw stderr tail stays in the log";
        let bounded = classify_failure(&long);
        assert_eq!(bounded.message.chars().count(), 1024);
        assert!(long.contains("raw stderr tail stays in the log"));
    }
}
