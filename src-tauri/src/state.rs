use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use heron_process::Containment;
use heron_store::{Database, PROJECT_LOCK_FILE};
use serde::{Deserialize, Serialize};

const RECENT_PROJECT_LIMIT: usize = 10;
const MAX_AGENT_ARGS: usize = 64;
const MAX_AGENT_ARG_CHARS: usize = 4096;
const MAX_AGENT_CONFIG_SELECTIONS: usize = 32;
const CONFIG_CORRUPT_PREFIX: &str = "config.json.corrupt-";
/// An advisory acquisition retries this many times when the opened handle no
/// longer names the lock path (it was removed or replaced before locking).
const LOCK_ACQUIRE_ATTEMPTS: usize = 20;
/// A blocked opener retries reading the owner's record this many times, because
/// the holder writes the record just after taking the lock.
const LOCK_RECORD_READ_ATTEMPTS: usize = 20;
const LOCK_RETRY_DELAY: Duration = Duration::from_millis(10);
/// Distinguishes same-directory temporary files used to publish a legacy lock
/// record.
static LOCK_TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);
#[cfg(windows)]
const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
const RUN_MARKER_DIR: &str = "run-markers";

// Run markers live under the application data directory, not the project, so
// startup and cleanup never depend on project write access. The key is the
// canonical project root string already stored with the run row. Do not
// canonicalize here: a deleted project must still be recoverable on restart.
struct RunMarkerPaths {
    dir: PathBuf,
    pending: PathBuf,
    cleaned: PathBuf,
}

/// Content of a pending run marker.
///
/// Markers written before scope persistence stored the bare run id; a marker
/// that starts with `{` is the JSON form, anything else is read as that legacy
/// form. The scope unit is persisted at launch so startup recovery can stop a
/// scope left behind by a crash even if the naming scheme changes later.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct StoredRunMarker {
    run_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    scope_unit: Option<String>,
}

fn parse_run_marker(text: &str) -> Result<StoredRunMarker, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("运行清理标记为空".to_string());
    }
    if text.starts_with('{') {
        let marker: StoredRunMarker =
            serde_json::from_str(text).map_err(|error| format!("运行清理标记无法解析: {error}"))?;
        if marker.run_id.trim().is_empty() {
            return Err("运行清理标记缺少运行 ID".to_string());
        }
        if marker
            .scope_unit
            .as_deref()
            .is_some_and(|unit| !heron_exec::is_scope_unit(unit))
        {
            return Err("运行清理标记中的作用域单元无效".to_string());
        }
        Ok(marker)
    } else {
        Ok(StoredRunMarker {
            run_id: text.to_string(),
            scope_unit: None,
        })
    }
}

/// Scope unit a run started on this platform will use, if it has one.
#[cfg(target_os = "linux")]
fn current_scope_unit(run_id: &str) -> Option<String> {
    Some(heron_exec::scope_unit_for_run(run_id))
}

#[cfg(not(target_os = "linux"))]
fn current_scope_unit(_run_id: &str) -> Option<String> {
    None
}

fn run_marker_paths(data_dir: &Path, root: &Path) -> Result<RunMarkerPaths, String> {
    let key = heron_store::sha256_hex(root.to_string_lossy().as_bytes());
    let dir = data_dir.join(RUN_MARKER_DIR);
    Ok(RunMarkerPaths {
        pending: dir.join(format!("{key}.pending")),
        cleaned: dir.join(format!("{key}.cleaned")),
        dir,
    })
}

pub(crate) fn mark_project_run(data_dir: &Path, root: &Path, run_id: &str) -> Result<(), String> {
    let marker = StoredRunMarker {
        run_id: run_id.to_string(),
        scope_unit: current_scope_unit(run_id),
    };
    let bytes = serde_json::to_vec(&marker).map_err(|error| error.to_string())?;
    mark_project_run_with(data_dir, root, run_id, move |file| {
        file.write_all(&bytes).and_then(|_| file.sync_all())
    })
}

fn mark_project_run_with(
    data_dir: &Path,
    root: &Path,
    run_id: &str,
    write_marker: impl FnOnce(&mut fs::File) -> std::io::Result<()>,
) -> Result<(), String> {
    let paths = run_marker_paths(data_dir, root)?;
    fs::create_dir_all(&paths.dir)
        .map_err(|error| format!("无法创建运行标记目录 {}: {error}", display_path(&paths.dir)))?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&paths.pending)
        .map_err(|error| {
            format!(
                "无法创建运行清理标记 {}: {error}",
                display_path(&paths.pending)
            )
        })?;
    let result = write_marker(&mut file)
        .map_err(|error| format!("无法保存运行清理标记: {error}"))
        .and_then(|_| sync_directory(&paths.dir));
    drop(file);
    if let Err(error) = result {
        return match fs::remove_file(&paths.pending) {
            Ok(()) => match sync_directory(&paths.dir) {
                Ok(()) => Err(error),
                Err(cleanup) => Err(format!("{error}; 标记删除后无法同步目录: {cleanup}")),
            },
            Err(cleanup) => Err(format!("{error}; 无法清理半写标记: {cleanup}")),
        };
    }
    let _ = run_id;
    Ok(())
}

pub(crate) fn confirm_project_run_cleanup(
    data_dir: &Path,
    root: &Path,
    run_id: &str,
) -> Result<(), String> {
    let paths = run_marker_paths(data_dir, root)?;
    fs::create_dir_all(&paths.dir)
        .map_err(|error| format!("无法创建运行标记目录 {}: {error}", display_path(&paths.dir)))?;
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(&paths.cleaned)
        .map_err(|error| format!("无法创建清理回执: {error}"))?;
    file.write_all(run_id.as_bytes())
        .and_then(|_| file.sync_all())
        .map_err(|error| format!("无法保存清理回执: {error}"))?;
    drop(file);
    sync_directory(&paths.dir)
}

pub(crate) fn finish_project_run_cleanup(
    data_dir: &Path,
    root: &Path,
    run_id: &str,
) -> Result<(), String> {
    confirm_project_run_cleanup(data_dir, root, run_id)?;
    clear_project_run_marker(data_dir, root, run_id)?;
    drop_cleaned_receipt(data_dir, root);
    Ok(())
}

pub(crate) fn clear_project_run_marker(
    data_dir: &Path,
    root: &Path,
    run_id: &str,
) -> Result<(), String> {
    let paths = run_marker_paths(data_dir, root)?;
    let stored = match fs::read_to_string(&paths.pending) {
        Ok(stored) => stored,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(format!("无法读取运行清理标记: {error}")),
    };
    if parse_run_marker(&stored)?.run_id != run_id {
        return Err("运行清理标记不匹配".into());
    }
    fs::remove_file(&paths.pending).map_err(|error| format!("无法删除运行清理标记: {error}"))?;
    sync_directory(&paths.dir)
}

fn cleaned_receipt(data_dir: &Path, root: &Path) -> Option<String> {
    let paths = run_marker_paths(data_dir, root).ok()?;
    fs::read_to_string(paths.cleaned)
        .ok()
        .map(|text| text.trim().to_string())
}

fn remove_pending_marker(data_dir: &Path, root: &Path) -> Result<(), String> {
    let paths = run_marker_paths(data_dir, root)?;
    match fs::remove_file(&paths.pending) {
        Ok(()) => sync_directory(&paths.dir),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("无法删除运行清理标记: {error}")),
    }
}

fn drop_cleaned_receipt(data_dir: &Path, root: &Path) {
    if let Ok(paths) = run_marker_paths(data_dir, root) {
        let _ = fs::remove_file(paths.cleaned);
    }
}

pub(crate) fn sync_directory(directory: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        fs::File::open(directory)
            .and_then(|file| file.sync_all())
            .map_err(|error| format!("无法同步目录: {error}"))?;
    }
    #[cfg(not(unix))]
    let _ = directory;
    Ok(())
}

/// Lock the single-run gate, recovering the guard if a previous worker panicked.
///
/// Recovering keeps one panic from aborting every later worker before it can
/// clean up. The flag reports the poison so the caller can fail this run
/// instead of starting a Runner that may overlap a process tree whose cleanup
/// the panicking worker never confirmed.
pub(crate) fn lock_run_gate(gate: &Mutex<()>) -> (MutexGuard<'_, ()>, bool) {
    match gate.lock() {
        Ok(guard) => (guard, false),
        Err(poisoned) => (poisoned.into_inner(), true),
    }
}

type ScopeStopper<'a> = &'a dyn Fn(&str) -> Result<(), String>;

/// Result of reconciling a pending project-run marker at startup.
#[derive(Debug)]
enum MarkerRecovery {
    /// Cleanup evidence is established and no marker blocks the project.
    Confirmed,
    /// The pending marker stays and is the blocker the operator must resolve.
    /// A reason, when present, is recorded in `recovery-error.log`.
    Unconfirmed(Option<String>),
}

/// Recover the process scope named by a pending project-run marker.
///
/// A confirmed stop releases the marker through the normal cleanup-receipt
/// sequence, so the run can be classified `interrupted` and the project can be
/// opened again. When the stop is not confirmed, the marker stays and blocks
/// the project; the returned reason is recorded so the operator can find the
/// unit that has to be resolved. The run row itself is classified
/// `interrupted` either way: like before scope recovery existed, the marker,
/// not the row, is the evidence that keeps the project locked.
fn recover_pending_run_marker(
    data_dir: &Path,
    root: &Path,
    run_id: &str,
    stop_scope: Option<ScopeStopper<'_>>,
) -> Result<MarkerRecovery, String> {
    let paths = run_marker_paths(data_dir, root)?;
    let text = match fs::read_to_string(&paths.pending) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            // No marker survived. Recreate one so a later start still has
            // evidence, but do not claim that an earlier process tree is gone.
            mark_project_run(data_dir, root, run_id)?;
            return Ok(MarkerRecovery::Unconfirmed(None));
        }
        Err(error) => return Err(format!("无法读取运行清理标记: {error}")),
    };
    let marker = parse_run_marker(&text)?;
    if marker.run_id != run_id {
        return Err("运行清理标记不匹配".to_string());
    }
    let Some(stop_scope) = stop_scope else {
        // This platform has no re-checkable scope identity; the marker stays
        // as the blocker, exactly as before scope recovery existed.
        return Ok(MarkerRecovery::Unconfirmed(None));
    };
    let Some(unit) = marker.scope_unit.as_deref() else {
        // A legacy marker has no scope identity. "The derived name is gone"
        // would not prove that an older, differently named unit is gone.
        return Ok(MarkerRecovery::Unconfirmed(Some(
            "运行清理标记没有进程作用域，无法验证遗留进程已停止".to_string(),
        )));
    };
    if let Err(error) = stop_scope(unit) {
        return Ok(MarkerRecovery::Unconfirmed(Some(format!(
            "作用域 {unit} 清理未确认: {error}"
        ))));
    }
    finish_project_run_cleanup(data_dir, root, run_id)?;
    Ok(MarkerRecovery::Confirmed)
}

/// Best-effort recovery for plugin runs, which have no pending marker.
///
/// Their scope name follows the run id, so recovery can address it directly.
/// A failed stop is recorded but does not keep anything blocked: a plugin run
/// owns no project lock.
#[cfg(any(target_os = "linux", test))]
fn recover_plugin_scopes(
    db: &Database,
    data_dir: &Path,
    stop_scope: impl Fn(&str) -> Result<(), String>,
) -> Result<(), String> {
    for run_id in db.active_plugin_runs()? {
        let unit = heron_exec::scope_unit_for_run(&run_id);
        if let Err(error) = stop_scope(&unit) {
            let message = format!("plugin run {run_id}: scope {unit} cleanup unconfirmed: {error}");
            record_recovery_failure(data_dir, &message);
            eprintln!("{message}");
        }
    }
    Ok(())
}

fn record_recovery_failure(data_dir: &Path, message: &str) {
    let path = data_dir.join("recovery-error.log");
    let line = format!("{} {message}\n", heron_store::db::now_ms());
    let result = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .and_then(|mut file| {
            file.write_all(line.as_bytes())?;
            file.sync_all()
        });
    if let Err(error) = result {
        eprintln!("cannot record recovery failure: {error}");
    }
}

#[cfg(target_os = "linux")]
fn stop_persisted_scope(unit: &str) -> Result<(), String> {
    heron_exec::stop_previous_scope(unit)
}

#[derive(Debug, Clone, Default)]
pub struct RuntimeSettings {
    pub program: Option<String>,
    pub args: Vec<String>,
    pub model: Option<String>,
    pub reasoning: Option<String>,
    pub config: Vec<heron_agent::SessionConfigSelection>,
}

fn normalize_setting_value(
    value: Option<String>,
    max_chars: usize,
    message: &str,
) -> Result<Option<String>, String> {
    match value {
        Some(value) if !value.trim().is_empty() => {
            let value = value.trim().to_string();
            if value.chars().count() > max_chars || value.chars().any(char::is_control) {
                return Err(message.to_string());
            }
            Ok(Some(value))
        }
        _ => Ok(None),
    }
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
struct StoredRuntimeSettings {
    #[serde(default)]
    program: Option<String>,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    reasoning: Option<String>,
    #[serde(default)]
    config: Vec<heron_agent::SessionConfigSelection>,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
struct StoredConfig {
    #[serde(default)]
    python: Option<String>,
    #[serde(default)]
    agent_program: Option<String>,
    #[serde(default)]
    agent_runtime: Option<String>,
    #[serde(default)]
    agent_args: Vec<String>,
    #[serde(default)]
    agent_model: Option<String>,
    #[serde(default)]
    agent_permission: Option<String>,
    /// Per-runtime program/args/model/reasoning/config. The global agent fields
    /// above remain for backward compatibility and mirror the current runtime.
    #[serde(default)]
    agent_runtimes: BTreeMap<String, StoredRuntimeSettings>,
    #[serde(default)]
    recent_projects: Vec<RecentProject>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecentProject {
    pub root: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct ProjectLockRecord {
    machine: String,
    pid: u32,
    started_at: u64,
}

#[derive(Debug)]
enum ProjectLockGuard {
    /// An OS advisory lock held on the open lock file for the session. The
    /// lock is what makes ownership exclusive; the JSON record only describes
    /// the owner for the refusal message.
    Advisory(File),
    /// A `create_new` marker checked by process liveness. Used only when the
    /// filesystem does not support advisory locks; the check-then-unlink
    /// takeover remains possible there.
    Legacy,
}

#[derive(Debug)]
struct ProjectLock {
    path: PathBuf,
    record: ProjectLockRecord,
    guard: ProjectLockGuard,
    released: bool,
}

impl ProjectLock {
    fn acquire(root: &Path) -> Result<Self, String> {
        let path = root.join(PROJECT_LOCK_FILE);
        let record = ProjectLockRecord {
            machine: machine_name(),
            pid: std::process::id(),
            started_at: unix_now(),
        };
        match Self::acquire_advisory(&path, &record)? {
            Some(lock) => Ok(lock),
            None => Self::acquire_legacy(&path, &record),
        }
    }

    /// Lock the lock file with an OS advisory lock, then write the record while
    /// holding it. Returns `Ok(None)` when the filesystem does not support
    /// advisory locks, so the caller can fall back to the legacy scheme.
    fn acquire_advisory(path: &Path, record: &ProjectLockRecord) -> Result<Option<Self>, String> {
        Self::acquire_advisory_with(path, record, || {})
    }

    fn acquire_advisory_with(
        path: &Path,
        record: &ProjectLockRecord,
        before_verify: impl FnMut(),
    ) -> Result<Option<Self>, String> {
        Self::acquire_advisory_with_lock(path, record, before_verify, File::try_lock)
    }

    /// `try_lock` is a parameter so tests can exercise the branch for a
    /// filesystem that reports advisory locks unsupported, which ordinary
    /// test filesystems never do.
    fn acquire_advisory_with_lock(
        path: &Path,
        record: &ProjectLockRecord,
        mut before_verify: impl FnMut(),
        mut try_lock: impl FnMut(&File) -> Result<(), TryLockError>,
    ) -> Result<Option<Self>, String> {
        if fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_symlink()) {
            return Err(format!(
                "项目锁 {} 是符号链接；确认没有其他 Heron 在使用该项目后删除它",
                display_path(path)
            ));
        }
        for _ in 0..LOCK_ACQUIRE_ATTEMPTS {
            let (file, created) = match open_lock_file(path) {
                Ok(opened) => opened,
                // Another process removed the file between the exclusive
                // create's `AlreadyExists` and the open; retry on the path.
                Err(error) if error.kind() == ErrorKind::NotFound => {
                    std::thread::sleep(LOCK_RETRY_DELAY);
                    continue;
                }
                Err(error) => return Err(format!("无法创建项目锁: {error}")),
            };
            require_regular_lock_file(&file, path)?;
            match try_lock(&file) {
                Ok(()) => {
                    before_verify();
                    // The path may have been removed or replaced between
                    // `open` and `try_lock`. Then this handle locks an inode no
                    // later opener will see, so retry on the path instead of
                    // claiming a lock through a dead file.
                    if !lock_handle_matches_path(&file, path) {
                        let _ = file.unlock();
                        std::thread::sleep(LOCK_RETRY_DELAY);
                        continue;
                    }
                    // An untrusted project can contain a hard link named
                    // `.heron.lock`; writing the record would overwrite the
                    // other name. A real lock file has exactly one link.
                    if heron_exec::file_link_count(&file) != Some(1) {
                        let _ = file.unlock();
                        return Err(format!(
                            "项目锁 {} 有多个硬链接；确认没有其他 Heron 在使用该项目后删除它",
                            display_path(path)
                        ));
                    }
                    let bytes = serde_json::to_vec_pretty(record)
                        .map_err(|error| format!("无法序列化项目锁: {error}"))?;
                    let written = (|| -> std::io::Result<()> {
                        let mut handle = &file;
                        handle.seek(SeekFrom::Start(0))?;
                        file.set_len(0)?;
                        handle.write_all(&bytes)?;
                        file.sync_all()
                    })();
                    if let Err(error) = written {
                        let _ = file.unlock();
                        return Err(format!("无法写入项目锁: {error}"));
                    }
                    return Ok(Some(Self {
                        path: path.to_path_buf(),
                        record: record.clone(),
                        guard: ProjectLockGuard::Advisory(file),
                        released: false,
                    }));
                }
                Err(TryLockError::WouldBlock) => {
                    // Windows byte-range locks are mandatory, so a blocked
                    // opener cannot read the holder's record; report the same
                    // locked message with unknown owner details there.
                    let message = read_lock_from(&file)
                        .map(|existing| locked_message(&existing, path))
                        .unwrap_or_else(|_| locked_message_unknown(path));
                    return Err(message);
                }
                Err(TryLockError::Error(error)) if lock_unsupported(&error) => {
                    // Remove only a file this call created. A file that already
                    // existed may be another process's lock between its
                    // exclusive create and its record write; removing it would
                    // hand the project to both processes. Leaving it makes the
                    // legacy path refuse the still empty record instead.
                    if created {
                        drop(file);
                        let _ = fs::remove_file(path);
                    }
                    return Ok(None);
                }
                Err(TryLockError::Error(error)) => {
                    return Err(format!("无法创建项目锁: {error}"));
                }
            }
        }
        Err("项目锁在获取过程中被其他进程占用".to_string())
    }

    /// Publish a legacy lock record without ever exposing a partially written
    /// record at the lock path: write a temporary file in the same directory,
    /// sync it, then hard-link it into place. `hard_link` fails when the name
    /// already exists, so publication stays exclusive.
    fn publish_legacy_record(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
        let temp = legacy_temp_path(path);
        // The temp name is unpredictable, but a failed exclusive create means
        // the name was not ours to remove, so the cleanup below must not touch
        // it.
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)?;
        let written = file.write_all(bytes).and_then(|_| file.sync_all());
        drop(file);
        let result = written.and_then(|_| match fs::hard_link(&temp, path) {
            Ok(()) => Ok(()),
            Err(error) if hard_link_unsupported(&error) => {
                // A filesystem that also lacks hard links still gets an
                // exclusive create. A crash before the write leaves an
                // empty lock that later opens refuse rather than take over.
                let mut fallback = OpenOptions::new().write(true).create_new(true).open(path)?;
                fallback.write_all(bytes)?;
                fallback.sync_all()
            }
            Err(error) => Err(error),
        });
        let _ = fs::remove_file(&temp);
        result
    }

    fn acquire_legacy(path: &Path, record: &ProjectLockRecord) -> Result<Self, String> {
        let bytes = serde_json::to_vec_pretty(record)
            .map_err(|error| format!("无法序列化项目锁: {error}"))?;
        for attempt in 0..2 {
            match Self::publish_legacy_record(path, &bytes) {
                Ok(()) => {
                    return Ok(Self {
                        path: path.to_path_buf(),
                        record: record.clone(),
                        guard: ProjectLockGuard::Legacy,
                        released: false,
                    });
                }
                Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                    let existing = read_lock(path)?;
                    // Our own pid is adoptable: no other process can share it,
                    // so a record left by this process is not a live owner.
                    let stale = existing.machine == record.machine
                        && (existing.pid == record.pid || !process_is_running(existing.pid));
                    if !stale {
                        return Err(locked_message(&existing, path));
                    }
                    if attempt == 0 {
                        match fs::remove_file(path) {
                            Ok(()) => {}
                            // Another opener already removed the stale lock;
                            // retrying the publication is still correct.
                            Err(error) if error.kind() == ErrorKind::NotFound => {}
                            Err(error) => {
                                return Err(format!("无法清理失效的项目锁: {error}"));
                            }
                        }
                        continue;
                    }
                    return Err("项目锁在获取过程中被其他进程占用".to_string());
                }
                Err(error) => return Err(format!("无法创建项目锁: {error}")),
            }
        }
        unreachable!()
    }

    /// Release the lock and remove its file. Removal runs while the advisory
    /// lock is still held, so no other opener can be writing the same path; a
    /// removal failure is returned instead of hidden.
    fn release(mut self) -> Result<(), String> {
        self.released = true;
        let removal = self.remove_path();
        self.unlock();
        removal
    }

    fn unlock(&self) {
        if let ProjectLockGuard::Advisory(file) = &self.guard {
            let _ = file.unlock();
        }
    }

    fn remove_path(&self) -> Result<(), String> {
        match &self.guard {
            ProjectLockGuard::Advisory(file) => {
                if !lock_handle_matches_path(file, &self.path) {
                    return Ok(());
                }
            }
            ProjectLockGuard::Legacy => {
                // Read through the same no-follow, non-blocking path used by
                // acquisition; a special file must not wedge or be removed.
                let Ok(file) = open_lock_for_read(&self.path) else {
                    return Ok(());
                };
                if !file.metadata().is_ok_and(|meta| meta.is_file()) {
                    return Ok(());
                }
                let mut bytes = Vec::new();
                let mut handle = &file;
                if handle.read_to_end(&mut bytes).is_err() {
                    return Ok(());
                }
                let Ok(existing) = serde_json::from_slice::<ProjectLockRecord>(&bytes) else {
                    return Ok(());
                };
                if existing != self.record {
                    return Ok(());
                }
            }
        }
        match fs::remove_file(&self.path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(format!(
                "无法删除项目锁 {}: {error}",
                display_path(&self.path)
            )),
        }
    }
}

impl Drop for ProjectLock {
    fn drop(&mut self) {
        if self.released {
            return;
        }
        let _ = self.remove_path();
        self.unlock();
    }
}

/// Whether `file` still names the file at `path`. Comparing identities catches
/// a path that was removed or replaced after `file` was opened, which would
/// otherwise let the lock be written into an inode later openers never see.
pub(crate) fn lock_handle_matches_path(file: &File, path: &Path) -> bool {
    // The read must not follow a planted link or block on a FIFO; a path that
    // is no longer an ordinary file can never match the lock handle.
    let Ok(path_file) = open_lock_for_read(path) else {
        return false;
    };
    if !path_file.metadata().is_ok_and(|meta| meta.is_file()) {
        return false;
    }
    match (
        heron_exec::file_identity(file),
        heron_exec::file_identity(&path_file),
    ) {
        (Some(handle), Some(on_disk)) => handle == on_disk,
        _ => false,
    }
}

/// Open the lock file for locking and writing, reporting whether this call
/// created it. The create is exclusive so the unsupported-filesystem branch can
/// tell its own empty file from one another process just created.
pub(crate) fn open_lock_file(path: &Path) -> std::io::Result<(File, bool)> {
    let mut create = OpenOptions::new();
    create.read(true).write(true).create_new(true);
    apply_lock_open_flags(&mut create);
    match create.open(path) {
        Ok(file) => Ok((file, true)),
        Err(error) if error.kind() == ErrorKind::AlreadyExists => {
            let mut existing = OpenOptions::new();
            existing.read(true).write(true);
            apply_lock_open_flags(&mut existing);
            existing.open(path).map(|file| (file, false))
        }
        Err(error) => Err(error),
    }
}

/// Open the lock file read-only for identity and record reads.
pub(crate) fn open_lock_for_read(path: &Path) -> std::io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    apply_lock_open_flags(&mut options);
    options.open(path)
}

/// Open a lock path without following a link planted in an untrusted project
/// folder and without blocking on a special file. On Unix a symlink fails with
/// `ELOOP` and `O_NONBLOCK` makes a FIFO open return instead of waiting for a
/// writer; on Windows the handle refers to the reparse point itself, so the
/// identity check rejects it.
fn apply_lock_open_flags(options: &mut OpenOptions) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = options;
    }
}

/// A lock path must be an ordinary file. A FIFO, socket, or device planted in
/// an untrusted project could otherwise block the open or receive the record
/// write.
fn require_regular_lock_file(file: &File, path: &Path) -> Result<(), String> {
    match file.metadata() {
        Ok(metadata) if metadata.is_file() => Ok(()),
        Ok(_) => Err(format!(
            "项目锁 {} 不是普通文件；确认没有其他 Heron 在使用该项目后删除它",
            display_path(path)
        )),
        Err(error) => Err(format!("无法读取项目锁 {}: {error}", display_path(path))),
    }
}

/// A same-directory name for publishing a legacy record; the process id and a
/// sequence keep concurrent attempts and leftover files from colliding.
fn legacy_temp_path(path: &Path) -> PathBuf {
    let sequence = LOCK_TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "heron.lock".to_string());
    path.with_file_name(format!(
        "{name}.{}.{nanos}.{sequence}.tmp",
        std::process::id()
    ))
}

/// Whether a failed `hard_link` means the filesystem cannot publish links, so
/// the legacy record needs the exclusive create-and-write fallback.
#[cfg(unix)]
fn hard_link_unsupported(error: &std::io::Error) -> bool {
    // FAT-style mounts refuse hard links with `EPERM`.
    lock_unsupported(error) || error.raw_os_error() == Some(libc::EPERM)
}

#[cfg(windows)]
fn hard_link_unsupported(error: &std::io::Error) -> bool {
    lock_unsupported(error)
}

#[cfg(not(any(unix, windows)))]
fn hard_link_unsupported(_error: &std::io::Error) -> bool {
    false
}

fn locked_message(existing: &ProjectLockRecord, path: &Path) -> String {
    format!(
        "项目已被锁定：机器 {}，进程 {}，开始于 {}。确认没有其他 Heron 在写该项目后再处理 {}",
        existing.machine,
        existing.pid,
        existing.started_at,
        display_path(path)
    )
}

fn locked_message_unknown(path: &Path) -> String {
    format!(
        "项目已被锁定：机器未知，进程未知，开始于未知。确认没有其他 Heron 在写该项目后再处理 {}",
        display_path(path)
    )
}

/// Read the record from a handle that already holds the lock. The holder
/// writes the record after locking, so a fresh lock file can be empty for a
/// moment; retry briefly before giving up.
fn read_lock_from(file: &File) -> Result<ProjectLockRecord, String> {
    let mut handle = file;
    for _ in 0..LOCK_RECORD_READ_ATTEMPTS {
        let mut bytes = Vec::new();
        // A read error is not transient: on Windows the holder's mandatory
        // lock hides the record from every other handle.
        handle
            .seek(SeekFrom::Start(0))
            .and_then(|_| handle.read_to_end(&mut bytes))
            .map_err(|error| format!("无法读取项目锁: {error}"))?;
        if let Ok(record) = serde_json::from_slice(&bytes) {
            return Ok(record);
        }
        std::thread::sleep(LOCK_RETRY_DELAY);
    }
    Err("项目锁记录尚不可读".to_string())
}

/// Whether a failed `try_lock` means the filesystem does not support advisory
/// locks, rather than a real error.
#[cfg(unix)]
fn lock_unsupported(error: &std::io::Error) -> bool {
    let code = error.raw_os_error();
    error.kind() == std::io::ErrorKind::Unsupported
        || code == Some(libc::ENOTSUP)
        || code == Some(libc::EOPNOTSUPP)
}

/// `ERROR_INVALID_FUNCTION` (1) and `ERROR_NOT_SUPPORTED` (50) are what
/// Windows returns for a lock request on a filesystem without lock support.
#[cfg(windows)]
fn lock_unsupported(error: &std::io::Error) -> bool {
    matches!(error.raw_os_error(), Some(1) | Some(50))
}

#[cfg(not(any(unix, windows)))]
fn lock_unsupported(_error: &std::io::Error) -> bool {
    false
}

fn read_lock(path: &Path) -> Result<ProjectLockRecord, String> {
    let file = open_lock_for_read(path).map_err(|error| format!("无法读取项目锁: {error}"))?;
    require_regular_lock_file(&file, path)?;
    let mut bytes = Vec::new();
    let mut handle = &file;
    handle
        .read_to_end(&mut bytes)
        .map_err(|error| format!("无法读取项目锁: {error}"))?;
    // An empty or unparseable record is refused, never removed: it may be
    // another process's lock between its exclusive create and its record
    // write, and deleting it could hand the project to two owners.
    serde_json::from_slice(&bytes).map_err(|_| locked_message_unknown(path))
}

fn machine_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "unknown".to_string())
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

#[cfg(windows)]
fn process_is_running(pid: u32) -> bool {
    let Ok(output) = std::process::Command::new("tasklist")
        .arg("/FI")
        .arg(format!("PID eq {pid}"))
        .arg("/NH")
        .arg("/FO")
        .arg("CSV")
        .output()
    else {
        return true;
    };
    if !output.status.success() {
        return true;
    }
    // A reused pid belongs to another program, so compare the image name with
    // this process's executable name, as the Linux branch compares `comm`.
    let Some(own_name) = std::env::current_exe().ok().and_then(|path| {
        path.file_name()
            .map(|name| name.to_string_lossy().into_owned())
    }) else {
        return true;
    };
    let pid = pid.to_string();
    String::from_utf8_lossy(&output.stdout).lines().any(|line| {
        let mut fields = line.split(',').map(|field| field.trim_matches('"'));
        let image = fields.next().unwrap_or_default();
        image.eq_ignore_ascii_case(&own_name) && fields.any(|field| field == pid)
    })
}

#[cfg(target_os = "linux")]
fn process_is_running(pid: u32) -> bool {
    let dir = Path::new("/proc").join(pid.to_string());
    if !dir.exists() {
        return false;
    }
    // A reused pid belongs to another program; compare against our own comm so a
    // renamed Heron build still recognizes its own live lock.
    match (
        fs::read_to_string(dir.join("comm")),
        fs::read_to_string("/proc/self/comm"),
    ) {
        (Ok(comm), Ok(own)) => comm == own,
        _ => true,
    }
}

#[cfg(all(unix, not(target_os = "linux")))]
fn process_is_running(pid: u32) -> bool {
    // Signal 0 checks existence without delivering a signal: EPERM means a
    // live process this user may not signal, ESRCH means there is none.
    if pid == 0 {
        return false;
    }
    // SAFETY: `kill` with signal 0 only performs an existence check.
    if unsafe { libc::kill(pid as libc::pid_t, 0) } == 0 {
        return true;
    }
    match std::io::Error::last_os_error().raw_os_error() {
        Some(libc::ESRCH) => false,
        Some(_) | None => true,
    }
}

#[cfg(all(not(unix), not(windows)))]
fn process_is_running(_pid: u32) -> bool {
    true
}

pub(crate) fn display_path(path: &Path) -> String {
    let text = path.display().to_string();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else {
        text.strip_prefix(r"\\?\").unwrap_or(&text).to_string()
    }
}

struct ProjectSession {
    root: PathBuf,
    lock: ProjectLock,
}

#[derive(Debug, Clone)]
pub(crate) struct ActiveProjectRun {
    pub run_id: String,
    pub root: PathBuf,
}

/// The close wait must outlast the slowest platform cleanup path. On Linux a
/// cancellation can spend one full `systemctl` call before the worker observes
/// it, then the scope cleanup budget; `heron_exec::CANCEL_CLEANUP_WORST_CASE`
/// composes that bound so a busy manager is not reported as a close timeout
/// while cleanup is still progressing. Windows job and containment cleanup
/// stay within the previous 15 s.
const CLOSE_CLEANUP_TIMEOUT: Duration = heron_exec::CANCEL_CLEANUP_WORST_CASE;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ClosePhase {
    #[default]
    Idle,
    Closing,
    Cleaning,
    Ready,
}

/// What a window close should do next. A project transition that holds
/// admission can register work before it releases the lock, so a close that
/// cannot take the lock must ask for confirmation even when nothing is
/// running yet; the prompt should not claim that work is running then.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CloseReadiness {
    /// Nothing is running and no admission is in flight.
    Quiescent,
    /// An admission holds `project_transition`; it may still register work.
    AdmissionInFlight,
    /// A run, Agent session, or catalog probe is registered.
    WorkRunning,
}

/// One model-catalog discovery process. `retained` holds the containment
/// boundary when cleanup was unconfirmed, so a later close can re-check the
/// tree (and terminate it again where the platform allows another attempt)
/// instead of keeping an entry that can never be removed.
pub(crate) struct CatalogProbe {
    cancel: Arc<AtomicBool>,
    retained: Option<Containment>,
}

struct LoadedConfig {
    config: StoredConfig,
    warning: Option<String>,
}

/// Read `config.json` without treating a corrupt file as absent. A readable
/// file that parses is returned as-is. A file that exists but does not parse
/// is renamed to `config.json.corrupt-<unix-seconds>` (numbered if needed) and
/// the caller starts from defaults with a warning. A failed rename leaves the
/// corrupt file in place; it is never deleted without a backup.
fn load_stored_config(path: &Path) -> LoadedConfig {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return LoadedConfig {
                config: StoredConfig::default(),
                warning: None,
            };
        }
        Err(error) => {
            return LoadedConfig {
                config: StoredConfig::default(),
                warning: Some(format!(
                    "无法读取设置文件 {}: {error}；使用默认设置",
                    display_path(path)
                )),
            };
        }
    };
    match serde_json::from_str(&text) {
        Ok(config) => LoadedConfig {
            config,
            warning: None,
        },
        Err(error) => {
            let warning = match backup_corrupt_config(path) {
                Ok(backup) => format!(
                    "设置文件 {} 已损坏，已备份到 {}；使用默认设置: {error}",
                    display_path(path),
                    display_path(&backup)
                ),
                Err(backup_error) => format!(
                    "设置文件 {} 已损坏且无法备份（{backup_error}）；使用默认设置: {error}",
                    display_path(path)
                ),
            };
            LoadedConfig {
                config: StoredConfig::default(),
                warning: Some(warning),
            }
        }
    }
}

fn backup_corrupt_config(path: &Path) -> Result<PathBuf, String> {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    for attempt in 0..1000u32 {
        let name = if attempt == 0 {
            format!("{CONFIG_CORRUPT_PREFIX}{seconds}")
        } else {
            format!("{CONFIG_CORRUPT_PREFIX}{seconds}-{attempt}")
        };
        let candidate = path.with_file_name(name);
        if candidate.exists() {
            continue;
        }
        return fs::rename(path, &candidate)
            .map(|()| candidate)
            .map_err(|error| error.to_string());
    }
    Err("无法选择备份文件名".to_string())
}

/// Replace `config.json` atomically: write the new contents to a temporary
/// file in the same directory, flush it, then rename it over the old file. A
/// failure at any step leaves the previous file untouched.
fn persist_config(path: &Path, contents: &[u8]) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| "设置文件缺少数据目录".to_string())?;
    let mut temp = tempfile::NamedTempFile::new_in(parent)
        .map_err(|error| format!("无法创建设置临时文件: {error}"))?;
    temp.write_all(contents)
        .map_err(|error| format!("无法写入设置临时文件: {error}"))?;
    temp.as_file()
        .sync_all()
        .map_err(|error| format!("无法同步设置临时文件: {error}"))?;
    temp.persist(path)
        .map_err(|error| format!("无法保存设置文件: {}", error.error))?;
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum PythonSource {
    Stored,
    Environment,
}

#[derive(Debug, Clone)]
pub struct PythonSetting {
    pub path: Option<PathBuf>,
    pub source: Option<PythonSource>,
}

pub struct AppState {
    pub data_dir: PathBuf,
    pub plugins_root: PathBuf,
    pub config_path: PathBuf,
    config: Mutex<StoredConfig>,
    python_from_environment: Option<PathBuf>,
    project: Mutex<Option<ProjectSession>>,
    pub db: Database,
    pub(crate) gate: Arc<Mutex<()>>,
    pub(crate) project_transition: Mutex<()>,
    pub(crate) project_run: Arc<Mutex<Option<ActiveProjectRun>>>,
    pub(crate) cancel: Arc<Mutex<HashMap<String, Arc<AtomicBool>>>>,
    pub(crate) agent_cancel: Arc<Mutex<Option<Arc<AtomicBool>>>>,
    /// The containment boundary of an Agent session whose cleanup was not
    /// confirmed. `agent_cancel` keeps the session registered; this boundary
    /// lets a later close re-check the tree and release both when it is empty.
    pub(crate) agent_cleanup: Arc<Mutex<Option<Containment>>>,
    pub(crate) agent_permissions: Arc<Mutex<Option<heron_agent::PermissionBroker>>>,
    /// Model-catalog discovery processes. Several may run at once (a dialog
    /// load and a runtime switch), so this is a registry rather than the
    /// single Agent session slot.
    pub(crate) catalog_probes: Arc<Mutex<HashMap<u64, CatalogProbe>>>,
    next_catalog_probe: AtomicU64,
    pub(crate) network: Arc<Mutex<Option<heron_network::NetworkService>>>,
    /// Persistent codebase-memory-mcp stdio session for the open project.
    pub code_memory: Arc<crate::code_memory::CodeMemory>,
    close: Mutex<ClosePhase>,
    /// The last failed close attempt, kept after the phase returns to idle so
    /// a missed `close-failed` event can still be recovered through
    /// `get_close_state`.
    close_error: Mutex<Option<String>>,
}

impl AppState {
    pub fn new(
        data_dir: PathBuf,
        plugins_root: PathBuf,
        python: Option<PathBuf>,
    ) -> Result<Self, String> {
        std::fs::create_dir_all(&data_dir).map_err(|error| error.to_string())?;
        std::fs::create_dir_all(&plugins_root).map_err(|error| error.to_string())?;
        let config_path = data_dir.join("config.json");
        let loaded = load_stored_config(&config_path);
        if let Some(warning) = loaded.warning {
            eprintln!("{}", warning);
        }
        let mut config = loaded.config;
        // Keep the raw stored path so a deleted interpreter remains visible as
        // path_invalid. HERON_PYTHON is a captured fallback, never stored.
        let python_from_environment = if config.python.is_some() {
            None
        } else {
            python
        };
        config.agent_program = config
            .agent_program
            .take()
            .map(PathBuf::from)
            .filter(|path| path.is_file())
            .map(|path| path.display().to_string());
        // One-time migration from the global agent fields: they belong to the
        // runtime that was current when the file was written. Other runtimes
        // start empty, so switching runtimes never applies incompatible values.
        let legacy_runtime = config
            .agent_runtime
            .take()
            .unwrap_or_else(|| "acp".to_string());
        let has_legacy = config.agent_program.is_some()
            || !config.agent_args.is_empty()
            || config.agent_model.is_some();
        if config.agent_runtimes.is_empty() && has_legacy {
            config.agent_runtimes.insert(
                legacy_runtime.clone(),
                StoredRuntimeSettings {
                    program: config.agent_program.clone(),
                    args: config.agent_args.clone(),
                    model: config.agent_model.clone(),
                    reasoning: None,
                    config: Vec::new(),
                },
            );
        }
        config.agent_runtime = Some(legacy_runtime);
        // A stored runtime program is only usable while the file exists. Each
        // runtime is filtered like the legacy global program above, so the UI
        // never offers a program that cannot be launched and the documented
        // "filtered at load" contract holds for every runtime, not only the
        // migrated one.
        for settings in config.agent_runtimes.values_mut() {
            settings.program = settings
                .program
                .take()
                .map(PathBuf::from)
                .filter(|path| path.is_file())
                .map(|path| path.display().to_string());
        }
        let db = Database::open(data_dir.join("heron.db"))?;
        // Run markers live under the data directory, so recovery never depends
        // on project write access. A queued row never launched a process, and a
        // matching cleanup receipt proves the run's processes were stopped.
        // If even the data-directory marker cannot be established, the row is
        // left active instead of being interrupted without evidence; opening
        // that project is then refused by the active-row check.
        for (run_id, root, status) in db.active_project_runs()? {
            let root = Path::new(&root);
            let settled = status == "queued"
                || cleaned_receipt(&data_dir, root).as_deref() == Some(run_id.as_str());
            let result = if settled {
                let removed = remove_pending_marker(&data_dir, root);
                if removed.is_ok() {
                    drop_cleaned_receipt(&data_dir, root);
                }
                removed.map(|()| MarkerRecovery::Confirmed)
            } else {
                let stop_scope: Option<ScopeStopper<'_>> = {
                    #[cfg(target_os = "linux")]
                    {
                        Some(&stop_persisted_scope)
                    }
                    #[cfg(not(target_os = "linux"))]
                    {
                        None
                    }
                };
                recover_pending_run_marker(&data_dir, root, &run_id, stop_scope)
            };
            match result {
                Ok(outcome) => {
                    if let MarkerRecovery::Unconfirmed(Some(reason)) = outcome {
                        record_recovery_failure(
                            &data_dir,
                            &format!("project run {run_id}: {reason}"),
                        );
                    }
                    if let Err(error) = db.interrupt_project_run(&run_id) {
                        eprintln!("project run {run_id}: 无法标记为 interrupted: {error}");
                    }
                }
                Err(error) => {
                    record_recovery_failure(&data_dir, &format!("project run {run_id}: {error}"));
                    eprintln!(
                        "project run {run_id}: 清理状态无法确认，保留为 running 并阻断该项目: {error}"
                    );
                }
            }
        }
        #[cfg(target_os = "linux")]
        recover_plugin_scopes(&db, &data_dir, stop_persisted_scope)?;
        db.interrupt_active()?;
        Ok(Self {
            data_dir,
            plugins_root,
            config_path,
            config: Mutex::new(config),
            python_from_environment,
            project: Mutex::new(None),
            db,
            gate: Arc::new(Mutex::new(())),
            project_transition: Mutex::new(()),
            project_run: Arc::new(Mutex::new(None)),
            cancel: Arc::new(Mutex::new(HashMap::new())),
            agent_cancel: Arc::new(Mutex::new(None)),
            agent_cleanup: Arc::new(Mutex::new(None)),
            agent_permissions: Arc::new(Mutex::new(None)),
            catalog_probes: Arc::new(Mutex::new(HashMap::new())),
            next_catalog_probe: AtomicU64::new(0),
            network: Arc::new(Mutex::new(None)),
            code_memory: Arc::new(crate::code_memory::CodeMemory::new()),
            close: Mutex::default(),
            close_error: Mutex::default(),
        })
    }

    pub(crate) fn runs_unsettled(&self) -> bool {
        self.cancel
            .lock()
            .map(|registry| !registry.is_empty())
            .unwrap_or(true)
            || self
                .project_run
                .lock()
                .map(|active| active.is_some())
                .unwrap_or(true)
            || self
                .catalog_probes
                .lock()
                .map(|probes| !probes.is_empty())
                .unwrap_or(true)
            || self
                .agent_cleanup
                .lock()
                .map(|cleanup| cleanup.is_some())
                .unwrap_or(true)
            || self.has_active_agents()
    }

    /// Register a model-catalog discovery process so close can cancel it and
    /// wait for its process-tree cleanup. Call under `project_transition`
    /// after `ensure_open_for_work`, matching Agent session registration.
    pub(crate) fn begin_catalog_probe(&self, cancel: Arc<AtomicBool>) -> Result<u64, String> {
        let id = self.next_catalog_probe.fetch_add(1, Ordering::Relaxed);
        self.catalog_probes
            .lock()
            .map_err(|_| "catalog probe registry is poisoned".to_string())?
            .insert(
                id,
                CatalogProbe {
                    cancel,
                    retained: None,
                },
            );
        Ok(id)
    }

    pub(crate) fn finish_catalog_probe(&self, id: u64) {
        if let Ok(mut probes) = self.catalog_probes.lock() {
            probes.remove(&id);
        }
    }

    /// Keep the containment boundary of a probe whose cleanup was not
    /// confirmed. A later close re-checks the tree, asks the boundary to
    /// terminate anything still active where the platform allows it, and drops
    /// the probe once the boundary is empty, so a transient failure does not
    /// block exit forever.
    pub(crate) fn retain_catalog_cleanup(&self, id: u64, containment: Containment) {
        if let Ok(mut probes) = self.catalog_probes.lock() {
            if let Some(probe) = probes.get_mut(&id) {
                probe.retained = Some(containment);
            }
        }
    }

    /// Drop retained probes whose process tree is now empty. Probes whose
    /// discovery future is still running have no retained boundary and stay
    /// registered until their guard removes them. Each round re-checks the
    /// boundary and asks it to terminate any remaining tree (on Unix a
    /// delivered group signal is not repeated); a transient terminate failure
    /// can clear on a later close round.
    fn release_settled_catalog_probes(&self) {
        let Ok(mut probes) = self.catalog_probes.lock() else {
            return;
        };
        probes.retain(|_, probe| match probe.retained.as_ref() {
            Some(containment) => {
                let _ = containment.terminate();
                !matches!(containment.is_empty(), Ok(true))
            }
            None => true,
        });
    }

    fn request_catalog_cancel(&self) -> Result<(), String> {
        let probes = self
            .catalog_probes
            .lock()
            .map_err(|_| "catalog probe registry is poisoned".to_string())?;
        for probe in probes.values() {
            probe.cancel.store(true, Ordering::Relaxed);
        }
        Ok(())
    }

    pub fn has_active_agents(&self) -> bool {
        self.agent_cancel
            .lock()
            .map(|active| active.is_some())
            .unwrap_or(true)
    }

    /// Ask the active Agent session to cancel. The session guard clears the
    /// slot after its process-tree cleanup returns.
    fn request_agent_cancel(&self) -> Result<(), String> {
        let cancel = self
            .agent_cancel
            .lock()
            .map_err(|_| "Agent 取消状态锁已损坏".to_string())?
            .clone();
        if let Some(cancel) = cancel {
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        Ok(())
    }

    /// Keep the containment boundary of an Agent session whose cleanup was
    /// not confirmed. A later close re-checks the tree and releases the
    /// session once the boundary is empty, so a transient failure does not
    /// block exit forever.
    pub(crate) fn retain_agent_cleanup(&self, containment: Containment) {
        if let Ok(mut cleanup) = self.agent_cleanup.lock() {
            *cleanup = Some(containment);
        }
    }

    /// Drop a retained Agent boundary whose process tree is now empty and
    /// release the session slot together with it. The session has returned,
    /// so only this registration keeps it visible to close.
    fn release_settled_agent_cleanup(&self) {
        let settled = {
            let Ok(mut cleanup) = self.agent_cleanup.lock() else {
                return;
            };
            match cleanup.as_ref() {
                Some(containment) => {
                    let _ = containment.terminate();
                    if matches!(containment.is_empty(), Ok(true)) {
                        *cleanup = None;
                        true
                    } else {
                        false
                    }
                }
                None => false,
            }
        };
        if settled {
            if let Ok(mut active) = self.agent_cancel.lock() {
                *active = None;
            }
        }
    }

    pub(crate) fn try_begin_project_run(&self, run_id: &str, root: PathBuf) -> Result<(), String> {
        let mut active = self
            .project_run
            .lock()
            .map_err(|_| "project run lock poisoned".to_string())?;
        if let Some(current) = active.as_ref() {
            return Err(format!(
                "项目实验正在运行（{}），请等待结束或取消",
                current.run_id
            ));
        }
        *active = Some(ActiveProjectRun {
            run_id: run_id.to_string(),
            root,
        });
        Ok(())
    }

    pub(crate) fn finish_project_run(&self, run_id: &str) {
        if let Ok(mut active) = self.project_run.lock() {
            if active
                .as_ref()
                .is_some_and(|current| current.run_id == run_id)
            {
                *active = None;
            }
        }
    }

    fn close_guard(&self) -> MutexGuard<'_, ClosePhase> {
        self.close.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn begin_close(&self) -> bool {
        let mut phase = self.close_guard();
        if *phase != ClosePhase::Idle {
            return false;
        }
        *phase = ClosePhase::Closing;
        if let Ok(mut error) = self.close_error.lock() {
            *error = None;
        }
        true
    }

    /// Atomically take an idle close straight to cleanup, in one lock. The
    /// quiescent path must not be splittable by another close request between
    /// Closing and Cleaning.
    pub(crate) fn begin_close_and_cleanup(&self) -> bool {
        let mut phase = self.close_guard();
        if *phase != ClosePhase::Idle {
            return false;
        }
        *phase = ClosePhase::Cleaning;
        if let Ok(mut error) = self.close_error.lock() {
            *error = None;
        }
        true
    }

    pub(crate) fn record_close_error(&self, message: String) {
        if let Ok(mut error) = self.close_error.lock() {
            *error = Some(message);
        }
    }

    pub(crate) fn last_close_error(&self) -> Option<String> {
        self.close_error.lock().ok().and_then(|error| error.clone())
    }

    pub(crate) fn begin_cleanup(&self) -> bool {
        let mut phase = self.close_guard();
        if *phase != ClosePhase::Closing {
            return false;
        }
        *phase = ClosePhase::Cleaning;
        true
    }

    pub(crate) fn cancel_close(&self) -> bool {
        let mut phase = self.close_guard();
        if *phase != ClosePhase::Closing {
            return false;
        }
        *phase = ClosePhase::Idle;
        true
    }

    pub(crate) fn close_phase(&self) -> ClosePhase {
        *self.close_guard()
    }

    /// Return a failed attempt to idle. Only a phase this attempt owns may
    /// be aborted; a concurrent exit or a newer request keeps its phase.
    pub(crate) fn abort_close(&self) -> bool {
        let mut phase = self.close_guard();
        if !matches!(*phase, ClosePhase::Closing | ClosePhase::Cleaning) {
            return false;
        }
        *phase = ClosePhase::Idle;
        true
    }

    pub(crate) fn exit_ready(&self) -> bool {
        *self.close_guard() == ClosePhase::Ready
    }

    // Call under project_transition so an admitted operation is visible before cleanup.
    pub(crate) fn ensure_open_for_work(&self) -> Result<(), String> {
        if *self.close_guard() != ClosePhase::Idle {
            return Err("Heron 正在关闭，请稍后重试".to_string());
        }
        Ok(())
    }

    /// Whether a close may exit directly, and what it should say when it
    /// cannot. An operation that already passed `ensure_open_for_work` may
    /// still register a probe or session before it releases
    /// `project_transition`, so a close that cannot take that lock must ask
    /// for confirmation instead of exiting directly.
    pub(crate) fn close_readiness(&self) -> CloseReadiness {
        let admission_in_flight = self.project_transition.try_lock().is_err();
        if self.runs_unsettled() {
            CloseReadiness::WorkRunning
        } else if admission_in_flight {
            CloseReadiness::AdmissionInFlight
        } else {
            CloseReadiness::Quiescent
        }
    }

    pub(crate) fn prepare_exit(&self, cancel: bool) -> Result<(), String> {
        self.prepare_exit_with(cancel, CLOSE_CLEANUP_TIMEOUT)
    }

    fn prepare_exit_with(&self, cancel: bool, timeout: Duration) -> Result<(), String> {
        let deadline = Instant::now() + timeout;
        // Let admitted work finish registering, but never wait forever on a
        // hung transition. Later starts see Closing, so the worker can wait
        // for cleanup without holding this mutex.
        drop(self.lock_project_transition_until(deadline)?);
        if cancel {
            self.cancel_all_and_wait(timeout)?;
        } else {
            self.release_settled_agent_cleanup();
            self.release_settled_catalog_probes();
            if self.runs_unsettled() {
                return Err("实验、Agent 或模型发现仍在运行，请等待结束或取消后再退出".to_string());
            }
        }
        let _transition = self.lock_project_transition_until(deadline)?;
        self.release_project()?;
        *self.close_guard() = ClosePhase::Ready;
        Ok(())
    }

    fn lock_project_transition_until(
        &self,
        deadline: Instant,
    ) -> Result<std::sync::MutexGuard<'_, ()>, String> {
        loop {
            match self.project_transition.try_lock() {
                Ok(guard) => return Ok(guard),
                Err(std::sync::TryLockError::Poisoned(_)) => {
                    return Err("project transition lock poisoned".to_string())
                }
                Err(std::sync::TryLockError::WouldBlock) => {
                    if Instant::now() >= deadline {
                        return Err(
                            "等待项目操作结束超时。项目仍保持锁定，Heron 将保持运行；请稍后重试退出。"
                                .to_string(),
                        );
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
            }
        }
    }

    fn cancel_all_and_wait(&self, timeout: Duration) -> Result<(), String> {
        let deadline = Instant::now() + timeout;
        {
            let registry = self
                .cancel
                .lock()
                .map_err(|_| "cancel registry is poisoned".to_string())?;
            for flag in registry.values() {
                flag.store(true, Ordering::Relaxed);
            }
        }
        self.request_agent_cancel()?;
        self.request_catalog_cancel()?;
        loop {
            self.release_settled_agent_cleanup();
            self.release_settled_catalog_probes();
            if !self.runs_unsettled() {
                break;
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(
                    "等待实验、Agent 或模型发现清理超时。清理尚未确认，Heron 将保持运行并保留项目锁。请在系统进程列表中确认没有遗留进程，然后结束 Heron 进程并重新打开。"
                        .to_string(),
                );
            }
            std::thread::sleep(remaining.min(Duration::from_millis(50)));
        }
        Ok(())
    }

    pub fn project_root(&self) -> Option<PathBuf> {
        self.project
            .lock()
            .ok()
            .and_then(|guard| guard.as_ref().map(|session| session.root.clone()))
    }

    fn resolve_project_run_marker(&self, root: &Path) -> Result<(), String> {
        let paths = run_marker_paths(&self.data_dir, root)?;
        for (run_id, stored, _) in self.db.active_project_runs()? {
            if Path::new(&stored) == root {
                return Err(format!(
                    "项目运行 {run_id} 的进程清理尚未确认。修复数据目录写权限后重启，让 Heron 写入 {}；确认没有遗留进程后删除该标记文件",
                    display_path(&paths.pending)
                ));
            }
        }
        let text = match fs::read_to_string(&paths.pending) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                drop_cleaned_receipt(&self.data_dir, root);
                return Ok(());
            }
            Err(error) => return Err(format!("无法读取运行清理标记: {error}")),
        };
        let run_id = parse_run_marker(&text)?.run_id;
        let receipt = cleaned_receipt(&self.data_dir, root).as_deref() == Some(run_id.as_str());
        if receipt {
            remove_pending_marker(&self.data_dir, root)?;
            drop_cleaned_receipt(&self.data_dir, root);
            return Ok(());
        }
        Err(format!(
            "项目运行 {run_id} 的进程清理尚未确认；确认没有遗留进程后手动删除 {} 并重启",
            display_path(&paths.pending)
        ))
    }

    pub fn open_project(&self, root: PathBuf, name: &str) -> Result<(), String> {
        let _transition = self
            .project_transition
            .lock()
            .map_err(|_| "project transition lock poisoned".to_string())?;
        self.ensure_open_for_work()?;
        if self
            .project_run
            .lock()
            .ok()
            .and_then(|active| active.as_ref().map(|run| run.root.clone()))
            .is_some_and(|active_root| active_root != root)
        {
            return Err("项目实验正在运行，完成或取消后才能切换项目".to_string());
        }
        {
            let guard = self
                .project
                .lock()
                .map_err(|_| "project lock poisoned".to_string())?;
            if guard.as_ref().is_some_and(|session| session.root == root) {
                drop(guard);
                self.record_recent_or_warn(&root, name);
                return Ok(());
            }
        }
        // Resolve the run marker and take the project lock before holding the
        // `project` mutex: both touch the filesystem and the database, and the
        // legacy fallback may probe another process. Holding the transition
        // lock throughout means no other open or close can install a session
        // while this one is acquired.
        self.resolve_project_run_marker(&root)?;
        let lock = ProjectLock::acquire(&root)?;
        let mut guard = self
            .project
            .lock()
            .map_err(|_| "project lock poisoned".to_string())?;
        // Re-check under the mutex in case a session for this root appeared
        // while the lock was taken. Only the transition lock serializes opens
        // today, so this guards future callers that bypass it.
        if guard.as_ref().is_some_and(|session| session.root == root) {
            drop(guard);
            lock.release()?;
            self.record_recent_or_warn(&root, name);
            return Ok(());
        }
        let previous = guard.replace(ProjectSession {
            root: root.clone(),
            lock,
        });
        drop(guard);
        drop(previous);
        self.code_memory.stop();
        self.record_recent_or_warn(&root, name);
        Ok(())
    }

    pub fn close_project(&self) -> Result<(), String> {
        let _transition = self
            .project_transition
            .lock()
            .map_err(|_| "project transition lock poisoned".to_string())?;
        self.ensure_open_for_work()?;
        if self
            .project_run
            .lock()
            .map(|active| active.is_some())
            .unwrap_or(true)
        {
            return Err("项目实验正在运行，完成或取消后才能关闭项目".to_string());
        }
        self.release_project()
    }

    fn release_project(&self) -> Result<(), String> {
        let session = self
            .project
            .lock()
            .map_err(|_| "project lock poisoned".to_string())?
            .take();
        let result = match session {
            Some(session) => session.lock.release(),
            None => Ok(()),
        };
        self.code_memory.stop();
        result
    }

    pub fn recent_projects(&self) -> Vec<RecentProject> {
        self.config
            .lock()
            .map(|config| config.recent_projects.clone())
            .unwrap_or_default()
    }

    fn record_recent(&self, root: &Path, name: &str) -> Result<(), String> {
        let root = display_path(root);
        let name = name.trim().to_string();
        self.update_config(|config| {
            config.recent_projects.retain(|entry| entry.root != root);
            config.recent_projects.insert(
                0,
                RecentProject {
                    root: root.clone(),
                    name,
                },
            );
            config.recent_projects.truncate(RECENT_PROJECT_LIMIT);
        })
    }

    /// Record a recent project without failing the open when persistence does
    /// not work. Returns the bounded warning that was logged, if any.
    pub(crate) fn record_recent_or_warn(&self, root: &Path, name: &str) -> Option<String> {
        let error = self.record_recent(root, name).err()?;
        let detail: String = error.chars().take(200).collect();
        let warning = format!("无法保存最近项目 {}: {detail}", display_path(root));
        eprintln!("{warning}");
        Some(warning)
    }

    pub fn python_setting(&self) -> PythonSetting {
        let stored = self
            .config
            .lock()
            .ok()
            .and_then(|config| config.python.clone());
        match stored {
            Some(value) => PythonSetting {
                path: Some(PathBuf::from(value)),
                source: Some(PythonSource::Stored),
            },
            None => match &self.python_from_environment {
                Some(path) => PythonSetting {
                    path: Some(path.clone()),
                    source: Some(PythonSource::Environment),
                },
                None => PythonSetting {
                    path: None,
                    source: None,
                },
            },
        }
    }

    pub fn python_path(&self) -> Option<PathBuf> {
        self.python_setting()
            .path
            .filter(|path| path.is_absolute() && path.is_file())
    }

    pub fn agent_settings(&self, runtime: &str) -> RuntimeSettings {
        self.config
            .lock()
            .ok()
            .and_then(|config| config.agent_runtimes.get(runtime).cloned())
            .map(|settings| RuntimeSettings {
                program: settings.program,
                args: settings.args,
                model: settings.model,
                reasoning: settings.reasoning,
                config: settings.config,
            })
            .unwrap_or_default()
    }

    pub fn agent_config(&self) -> (Option<PathBuf>, Vec<String>) {
        self.agent_config_for(&self.agent_runtime())
    }

    pub fn agent_config_for(&self, runtime: &str) -> (Option<PathBuf>, Vec<String>) {
        let settings = self.agent_settings(runtime);
        (settings.program.map(PathBuf::from), settings.args)
    }

    pub fn agent_runtime(&self) -> String {
        self.config
            .lock()
            .ok()
            .and_then(|config| config.agent_runtime.clone())
            .unwrap_or_else(|| "acp".to_string())
    }

    pub fn agent_model(&self) -> Option<String> {
        self.agent_model_for(&self.agent_runtime())
    }

    pub fn agent_model_for(&self, runtime: &str) -> Option<String> {
        self.agent_settings(runtime).model
    }

    pub fn agent_permission(&self) -> String {
        self.config
            .lock()
            .ok()
            .and_then(|config| config.agent_permission.clone())
            .unwrap_or_else(|| "ask".to_string())
    }

    pub fn set_agent_permission(&self, permission: String) -> Result<(), String> {
        let permission = permission.trim().to_ascii_lowercase();
        if !matches!(permission.as_str(), "ask" | "auto" | "readonly") {
            return Err(format!("暂不支持的权限设置: {permission}"));
        }
        self.update_config(|config| config.agent_permission = Some(permission))
    }

    pub fn set_agent_runtime(&self, runtime: String) -> Result<(), String> {
        let runtime = runtime.trim().to_ascii_lowercase();
        if heron_agent::runtime_def(&runtime).is_none() {
            return Err(format!("暂不支持的 Agent 运行时: {runtime}"));
        }
        self.update_config(|config| {
            let entry = config.agent_runtimes.get(&runtime).cloned();
            config.agent_runtime = Some(runtime.clone());
            // Keep the legacy mirrors pointing at the runtime that is now
            // current. Old callers still read them through `update_settings`.
            config.agent_program = entry.as_ref().and_then(|entry| entry.program.clone());
            config.agent_args = entry
                .as_ref()
                .map(|entry| entry.args.clone())
                .unwrap_or_default();
            config.agent_model = entry.as_ref().and_then(|entry| entry.model.clone());
        })
    }

    /// Persist settings for one runtime. Invalid or incompatible reasoning
    /// values are rejected here so a runtime switch can never send a value the
    /// new runtime does not understand.
    pub fn set_agent_settings(
        &self,
        runtime: String,
        program: Option<String>,
        args: Vec<String>,
        model: Option<String>,
        reasoning: Option<String>,
        config: Vec<heron_agent::SessionConfigSelection>,
    ) -> Result<(), String> {
        let runtime = runtime.trim().to_ascii_lowercase();
        let Some(definition) = heron_agent::runtime_def(&runtime) else {
            return Err(format!("暂不支持的 Agent 运行时: {runtime}"));
        };
        let path = match program {
            Some(value) if !value.trim().is_empty() => {
                let path = PathBuf::from(value.trim());
                if !path.is_file() {
                    return Err(format!("Agent 程序不存在: {}", path.display()));
                }
                Some(path)
            }
            _ => None,
        };
        let args: Vec<String> = args
            .into_iter()
            .map(|arg| arg.trim().to_string())
            .filter(|arg| !arg.is_empty())
            .collect();
        if args.len() > MAX_AGENT_ARGS {
            return Err(format!("Agent 启动参数最多 {MAX_AGENT_ARGS} 个"));
        }
        if args
            .iter()
            .any(|arg| arg.chars().count() > MAX_AGENT_ARG_CHARS)
        {
            return Err(format!(
                "单个 Agent 启动参数最多 {MAX_AGENT_ARG_CHARS} 个字符"
            ));
        }
        let model = normalize_setting_value(model, 200, "Agent 模型名称无效")?;
        let reasoning = normalize_setting_value(reasoning, 64, "思考强度取值无效")?;
        if reasoning.is_some() {
            let capability = &definition.capabilities.reasoning;
            if capability.state == heron_agent::CapabilityState::Unsupported {
                return Err(format!("{} 不支持思考强度设置", definition.name));
            }
            if let Some(value) = reasoning.as_deref() {
                let safe = value
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_');
                if !safe {
                    return Err("思考强度取值无效".to_string());
                }
                if capability.source == heron_agent::ReasoningSource::Static
                    && !capability.values.contains(&value)
                {
                    return Err(format!("{} 不支持思考强度取值: {value}", definition.name));
                }
            }
        }
        let mut configs: Vec<heron_agent::SessionConfigSelection> = Vec::new();
        for selection in config {
            let option_id = selection.option_id.trim().to_string();
            let value = selection.value.trim().to_string();
            if option_id.is_empty()
                || option_id.chars().count() > 200
                || option_id.chars().any(char::is_control)
                || value.chars().count() > 200
                || value.chars().any(char::is_control)
            {
                return Err("会话配置项无效".to_string());
            }
            if definition.stream != heron_agent::StreamFormat::Acp {
                return Err(format!("{} 不支持 ACP 会话配置项", definition.name));
            }
            if !configs
                .iter()
                .any(|existing| existing.option_id == option_id)
                && configs.len() >= MAX_AGENT_CONFIG_SELECTIONS
            {
                return Err(format!("会话配置项最多 {MAX_AGENT_CONFIG_SELECTIONS} 个"));
            }
            configs.retain(|existing: &heron_agent::SessionConfigSelection| {
                existing.option_id != option_id
            });
            configs.push(heron_agent::SessionConfigSelection { option_id, value });
        }
        let program = path.map(|path| path.display().to_string());
        let entry = StoredRuntimeSettings {
            program,
            args,
            model,
            reasoning,
            config: configs,
        };
        self.update_config(|config| {
            config.agent_runtimes.insert(runtime.clone(), entry.clone());
            if config.agent_runtime.as_deref().unwrap_or("acp") == runtime {
                config.agent_program = entry.program.clone();
                config.agent_args = entry.args.clone();
                config.agent_model = entry.model.clone();
            }
        })
    }

    pub fn set_agent(
        &self,
        program: Option<String>,
        args: Vec<String>,
        model: Option<String>,
    ) -> Result<(), String> {
        let runtime = self.agent_runtime();
        let current = self.agent_settings(&runtime);
        self.set_agent_settings(
            runtime,
            program,
            args,
            model,
            current.reasoning,
            current.config,
        )
    }

    pub fn set_python(&self, python: Option<String>) -> Result<(), String> {
        let path = match python {
            Some(value) if !value.trim().is_empty() => {
                let path = PathBuf::from(value.trim());
                if !path.is_absolute() {
                    return Err("解释器路径必须是绝对路径".to_string());
                }
                if !path.is_file() {
                    return Err(format!("解释器路径不存在: {}", path.display()));
                }
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    if std::fs::metadata(&path)
                        .map(|m| m.permissions().mode() & 0o111 == 0)
                        .unwrap_or(true)
                    {
                        return Err("解释器文件不可执行".to_string());
                    }
                }
                Some(path)
            }
            _ => None,
        };
        self.update_config(|config| config.python = path.map(|path| path.display().to_string()))
    }

    fn update_config(&self, update: impl FnOnce(&mut StoredConfig)) -> Result<(), String> {
        let mut guard = self
            .config
            .lock()
            .map_err(|_| "settings lock poisoned".to_string())?;
        let mut next = guard.clone();
        update(&mut next);
        let contents = serde_json::to_vec_pretty(&next).map_err(|error| error.to_string())?;
        persist_config(&self.config_path, &contents)?;
        *guard = next;
        Ok(())
    }
}

impl Drop for AppState {
    fn drop(&mut self) {
        if let Ok(session) = self.project.get_mut() {
            session.take();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open_state(data: &Path) -> AppState {
        AppState::new(data.to_path_buf(), data.join("plugins"), None).unwrap()
    }

    #[test]
    fn recovers_a_poisoned_run_gate() {
        let gate = Mutex::new(());
        let poisoned = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = gate.lock().unwrap();
            panic!("poison the run gate");
        }));
        assert!(poisoned.is_err());
        let (_guard, was_poisoned) = lock_run_gate(&gate);
        assert!(was_poisoned, "a poisoned gate must be reported");

        let gate = Mutex::new(());
        let (_guard, was_poisoned) = lock_run_gate(&gate);
        assert!(!was_poisoned, "a fresh gate must not be reported");
    }

    fn project_dir(temp: &Path, name: &str) -> PathBuf {
        let project = temp.join(name);
        fs::create_dir_all(&project).unwrap();
        project
    }

    fn entries_with_prefix(dir: &Path, prefix: &str) -> Vec<PathBuf> {
        let mut entries: Vec<PathBuf> = fs::read_dir(dir)
            .unwrap()
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.path())
            .filter(|path| {
                path.file_name()
                    .map(|name| name.to_string_lossy().starts_with(prefix))
                    .unwrap_or(false)
            })
            .collect();
        entries.sort();
        entries
    }

    /// A portable child that stays alive until its containment is terminated.
    fn sleeper_command() -> std::process::Command {
        #[cfg(windows)]
        {
            let mut command = std::process::Command::new("cmd");
            command.args(["/C", "ping -n 60 127.0.0.1 > NUL"]);
            command
        }
        #[cfg(unix)]
        {
            let mut command = std::process::Command::new("sh");
            command.args(["-c", "sleep 60"]);
            command
        }
    }

    #[test]
    fn app_exit_cancels_and_waits_for_agent_cleanup() {
        let temp = tempfile::tempdir().unwrap();
        let state = open_state(&temp.path().join("data"));
        let cancel = Arc::new(AtomicBool::new(false));
        *state.agent_cancel.lock().unwrap() = Some(cancel.clone());
        std::thread::scope(|scope| {
            scope.spawn(|| {
                std::thread::sleep(std::time::Duration::from_millis(100));
                *state.agent_cancel.lock().unwrap() = None;
            });
            state
                .prepare_exit_with(true, std::time::Duration::from_secs(2))
                .unwrap();
        });
        assert!(cancel.load(std::sync::atomic::Ordering::Relaxed));
        assert!(!state.has_active_agents());
        assert!(state.exit_ready());
    }

    #[test]
    fn app_exit_reports_unconfirmed_agent_cleanup() {
        let temp = tempfile::tempdir().unwrap();
        let state = open_state(&temp.path().join("data"));
        let cancel = Arc::new(AtomicBool::new(false));
        *state.agent_cancel.lock().unwrap() = Some(cancel.clone());
        let error = state
            .prepare_exit_with(true, std::time::Duration::from_millis(50))
            .unwrap_err();
        assert!(error.contains("清理超时"));
        assert!(cancel.load(std::sync::atomic::Ordering::Relaxed));
        assert!(!state.exit_ready());
        *state.agent_cancel.lock().unwrap() = None;
    }

    #[test]
    fn app_exit_waits_for_catalog_probe_cleanup() {
        let temp = tempfile::tempdir().unwrap();
        let state = open_state(&temp.path().join("data"));
        let cancel = Arc::new(AtomicBool::new(false));
        let id = state.begin_catalog_probe(cancel.clone()).unwrap();
        assert!(state.runs_unsettled());
        let error = state
            .prepare_exit_with(false, std::time::Duration::from_millis(50))
            .unwrap_err();
        assert!(error.contains("仍在运行"), "{error}");
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
                while !cancel.load(std::sync::atomic::Ordering::Relaxed) {
                    assert!(
                        std::time::Instant::now() < deadline,
                        "close did not cancel the catalog probe"
                    );
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                state.finish_catalog_probe(id);
            });
            state
                .prepare_exit_with(true, std::time::Duration::from_secs(2))
                .unwrap();
        });
        assert!(cancel.load(std::sync::atomic::Ordering::Relaxed));
        assert!(state.exit_ready());
    }

    #[test]
    fn app_exit_reports_unconfirmed_catalog_cleanup() {
        let temp = tempfile::tempdir().unwrap();
        let state = open_state(&temp.path().join("data"));
        let cancel = Arc::new(AtomicBool::new(false));
        state.begin_catalog_probe(cancel.clone()).unwrap();
        let error = state
            .prepare_exit_with(true, std::time::Duration::from_millis(50))
            .unwrap_err();
        assert!(error.contains("清理超时"), "{error}");
        assert!(cancel.load(std::sync::atomic::Ordering::Relaxed));
        assert!(!state.exit_ready());
    }

    #[test]
    fn app_exit_rechecks_a_retained_catalog_probe() {
        let temp = tempfile::tempdir().unwrap();
        let state = open_state(&temp.path().join("data"));
        let mut command = sleeper_command();
        Containment::prepare(&mut command);
        let mut child = command.spawn().unwrap();
        let containment = Containment::attach(child.id()).unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        let id = state.begin_catalog_probe(cancel.clone()).unwrap();
        state.retain_catalog_cleanup(id, containment);
        std::thread::scope(|scope| {
            // Reap the killed direct child so a Unix zombie does not keep the
            // process group non-empty while close checks it.
            scope.spawn(|| {
                let _ = child.wait();
            });
            state
                .prepare_exit_with(true, std::time::Duration::from_secs(5))
                .unwrap();
        });
        assert!(cancel.load(std::sync::atomic::Ordering::Relaxed));
        assert!(state.exit_ready());
        assert_eq!(state.catalog_probes.lock().unwrap().len(), 0);
    }

    #[test]
    fn app_exit_rechecks_a_retained_agent_session() {
        let temp = tempfile::tempdir().unwrap();
        let state = open_state(&temp.path().join("data"));
        let mut command = sleeper_command();
        Containment::prepare(&mut command);
        let mut child = command.spawn().unwrap();
        let containment = Containment::attach(child.id()).unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        *state.agent_cancel.lock().unwrap() = Some(cancel.clone());
        state.retain_agent_cleanup(containment);
        assert!(state.runs_unsettled());
        std::thread::scope(|scope| {
            // Reap the killed direct child so a Unix zombie does not keep the
            // process group non-empty while close checks it.
            scope.spawn(|| {
                let _ = child.wait();
            });
            state
                .prepare_exit_with(true, std::time::Duration::from_secs(5))
                .unwrap();
        });
        assert!(cancel.load(std::sync::atomic::Ordering::Relaxed));
        assert!(!state.has_active_agents());
        assert!(state.exit_ready());
    }

    #[test]
    fn runs_unsettled_sees_a_retained_cleanup_without_a_session_flag() {
        let temp = tempfile::tempdir().unwrap();
        let state = open_state(&temp.path().join("data"));
        let mut command = sleeper_command();
        Containment::prepare(&mut command);
        let mut child = command.spawn().unwrap();
        let containment = Containment::attach(child.id()).unwrap();
        state.retain_agent_cleanup(containment);
        assert!(
            state.runs_unsettled(),
            "a retained boundary alone must keep the close unsettled"
        );
        assert!(!state.has_active_agents());

        std::thread::scope(|scope| {
            // Reap the killed direct child so a Unix zombie does not keep the
            // process group non-empty while close checks it.
            scope.spawn(|| {
                let _ = child.wait();
            });
            state
                .prepare_exit_with(true, std::time::Duration::from_secs(5))
                .unwrap();
        });
        assert!(state.exit_ready());
    }

    #[test]
    fn failed_marker_write_removes_partial_file() {
        let root = tempfile::tempdir().unwrap();
        let data = tempfile::tempdir().unwrap();
        let result = mark_project_run_with(data.path(), root.path(), "run", |file| {
            file.write_all(b"partial")?;
            Err(std::io::Error::other("injected write or sync failure"))
        });
        assert!(result.is_err());
        let markers = data.path().join(RUN_MARKER_DIR);
        assert_eq!(fs::read_dir(markers).map(|d| d.count()).unwrap_or(0), 0);
        assert!(ProjectLock::acquire(root.path()).is_ok());
    }

    fn write_marker(data: &Path, root: &Path, marker: &StoredRunMarker) {
        let paths = run_marker_paths(data, root).unwrap();
        fs::create_dir_all(&paths.dir).unwrap();
        fs::write(&paths.pending, serde_json::to_vec(marker).unwrap()).unwrap();
    }

    #[test]
    fn project_marker_persists_the_derived_scope_unit() {
        let data = tempfile::tempdir().unwrap();
        let root = tempfile::tempdir().unwrap();
        mark_project_run(data.path(), root.path(), "run-a").unwrap();
        let paths = run_marker_paths(data.path(), root.path()).unwrap();
        let marker = parse_run_marker(&fs::read_to_string(&paths.pending).unwrap()).unwrap();
        assert_eq!(marker.run_id, "run-a");
        #[cfg(target_os = "linux")]
        {
            let unit = heron_exec::scope_unit_for_run("run-a");
            assert_eq!(marker.scope_unit.as_deref(), Some(unit.as_str()));
        }
        #[cfg(not(target_os = "linux"))]
        assert!(marker.scope_unit.is_none());
    }

    #[test]
    fn recovery_stops_the_persisted_scope_and_releases_the_marker() {
        let data = tempfile::tempdir().unwrap();
        let root = tempfile::tempdir().unwrap();
        let run_id = "run-a";
        let unit = heron_exec::scope_unit_for_run(run_id);
        write_marker(
            data.path(),
            root.path(),
            &StoredRunMarker {
                run_id: run_id.to_string(),
                scope_unit: Some(unit.clone()),
            },
        );
        let calls = std::cell::RefCell::new(Vec::new());
        let stop = |candidate: &str| {
            calls.borrow_mut().push(candidate.to_string());
            Ok(())
        };
        let outcome =
            recover_pending_run_marker(data.path(), root.path(), run_id, Some(&stop)).unwrap();
        assert!(matches!(outcome, MarkerRecovery::Confirmed));
        assert_eq!(calls.borrow().len(), 1);
        assert_eq!(calls.borrow()[0], unit);
        let paths = run_marker_paths(data.path(), root.path()).unwrap();
        assert!(!paths.pending.exists());
        assert!(!paths.cleaned.exists());
    }

    #[test]
    fn recovery_keeps_the_marker_when_the_scope_stop_is_unconfirmed() {
        let data = tempfile::tempdir().unwrap();
        let root = tempfile::tempdir().unwrap();
        let run_id = "run-a";
        write_marker(
            data.path(),
            root.path(),
            &StoredRunMarker {
                run_id: run_id.to_string(),
                scope_unit: Some(heron_exec::scope_unit_for_run(run_id)),
            },
        );
        let stop = |_: &str| Err("systemd unavailable".to_string());
        let outcome =
            recover_pending_run_marker(data.path(), root.path(), run_id, Some(&stop)).unwrap();
        let MarkerRecovery::Unconfirmed(Some(reason)) = outcome else {
            panic!("an unconfirmed stop must keep the marker and give a reason");
        };
        assert!(reason.contains("systemd unavailable"), "{reason}");
        let paths = run_marker_paths(data.path(), root.path()).unwrap();
        assert!(paths.pending.exists());
        assert!(!paths.cleaned.exists());
    }

    #[test]
    fn recovery_keeps_a_legacy_marker_blocking() {
        let data = tempfile::tempdir().unwrap();
        let root = tempfile::tempdir().unwrap();
        let paths = run_marker_paths(data.path(), root.path()).unwrap();
        fs::create_dir_all(&paths.dir).unwrap();
        fs::write(&paths.pending, "run-a").unwrap();
        let calls = std::cell::RefCell::new(Vec::new());
        let stop = |candidate: &str| {
            calls.borrow_mut().push(candidate.to_string());
            Ok(())
        };
        let outcome =
            recover_pending_run_marker(data.path(), root.path(), "run-a", Some(&stop)).unwrap();
        let MarkerRecovery::Unconfirmed(Some(reason)) = outcome else {
            panic!("a legacy marker must keep blocking and give a reason");
        };
        assert!(reason.contains("没有进程作用域"), "{reason}");
        assert!(calls.borrow().is_empty());
        assert!(paths.pending.exists());
    }

    #[test]
    fn recovery_rejects_a_marker_for_another_run() {
        let data = tempfile::tempdir().unwrap();
        let root = tempfile::tempdir().unwrap();
        write_marker(
            data.path(),
            root.path(),
            &StoredRunMarker {
                run_id: "run-b".to_string(),
                scope_unit: Some(heron_exec::scope_unit_for_run("run-b")),
            },
        );
        let calls = std::cell::RefCell::new(Vec::new());
        let stop = |candidate: &str| {
            calls.borrow_mut().push(candidate.to_string());
            Ok(())
        };
        let error =
            recover_pending_run_marker(data.path(), root.path(), "run-a", Some(&stop)).unwrap_err();
        assert!(error.contains("不匹配"), "{error}");
        assert!(calls.borrow().is_empty());
    }

    #[test]
    fn recovery_recreates_a_missing_marker_without_claiming_cleanup() {
        let data = tempfile::tempdir().unwrap();
        let root = tempfile::tempdir().unwrap();
        let calls = std::cell::RefCell::new(Vec::new());
        let stop = |candidate: &str| {
            calls.borrow_mut().push(candidate.to_string());
            Ok(())
        };
        let outcome =
            recover_pending_run_marker(data.path(), root.path(), "run-a", Some(&stop)).unwrap();
        assert!(matches!(outcome, MarkerRecovery::Unconfirmed(None)));
        assert!(calls.borrow().is_empty());
        let paths = run_marker_paths(data.path(), root.path()).unwrap();
        assert!(paths.pending.exists());
        assert!(!paths.cleaned.exists());
    }

    #[test]
    fn recovery_without_a_stopper_keeps_the_marker() {
        let data = tempfile::tempdir().unwrap();
        let root = tempfile::tempdir().unwrap();
        write_marker(
            data.path(),
            root.path(),
            &StoredRunMarker {
                run_id: "run-a".to_string(),
                scope_unit: Some(heron_exec::scope_unit_for_run("run-a")),
            },
        );
        let outcome = recover_pending_run_marker(data.path(), root.path(), "run-a", None).unwrap();
        assert!(matches!(outcome, MarkerRecovery::Unconfirmed(None)));
        assert!(run_marker_paths(data.path(), root.path())
            .unwrap()
            .pending
            .exists());
    }

    #[test]
    fn plugin_recovery_stops_running_rows_and_records_an_unconfirmed_stop() {
        let temp = tempfile::tempdir().unwrap();
        let data = temp.path().join("data");
        fs::create_dir_all(&data).unwrap();
        let db = Database::open(data.join("heron.db")).unwrap();
        db.insert_run(&heron_store::NewRun {
            id: "plugin-run".to_string(),
            plugin_id: "plugin-test".to_string(),
            plugin_version: "0.1.0".to_string(),
            revision: "test".to_string(),
            revision_kind: "content_hash".to_string(),
            dirty: false,
            parameters: "{}".to_string(),
            input_hash: "hash".to_string(),
            environment: "{}".to_string(),
            run_dir: data.join("runs/plugin-run").display().to_string(),
            project_root: None,
            experiment_id: None,
        })
        .unwrap();
        db.mark_running("plugin-run").unwrap();

        let calls = std::cell::RefCell::new(Vec::new());
        recover_plugin_scopes(&db, &data, |unit| {
            calls.borrow_mut().push(unit.to_string());
            Ok(())
        })
        .unwrap();
        assert_eq!(calls.borrow().len(), 1);
        assert_eq!(
            calls.borrow()[0],
            heron_exec::scope_unit_for_run("plugin-run")
        );

        recover_plugin_scopes(&db, &data, |_| Err("wedged manager".to_string())).unwrap();
        let recorded = fs::read_to_string(data.join("recovery-error.log")).unwrap();
        assert!(recorded.contains("plugin-run"), "{recorded}");
        assert!(recorded.contains("wedged manager"), "{recorded}");
    }

    #[test]
    fn holds_and_releases_project_lock() {
        let temp = tempfile::tempdir().unwrap();
        let project = project_dir(temp.path(), "project");
        let lock_path = project.join(PROJECT_LOCK_FILE);
        let first = open_state(&temp.path().join("data"));
        first.open_project(project.clone(), "Demo").unwrap();
        // Windows mandatory locks hide the record while the session holds it,
        // so the content can only be read back on Unix. The record itself is
        // covered by the ProjectLock tests, which inspect the lock's copy.
        #[cfg(unix)]
        {
            let record: ProjectLockRecord =
                serde_json::from_slice(&fs::read(&lock_path).unwrap()).unwrap();
            assert_eq!(record.machine, machine_name());
            assert_eq!(record.pid, std::process::id());
            assert!(record.started_at > 0);
        }
        assert!(lock_path.exists());

        let second = open_state(&temp.path().join("other-data"));
        assert!(second.open_project(project.clone(), "Demo").is_err());

        first.close_project().unwrap();
        assert!(!lock_path.exists());
        assert!(second.open_project(project, "Demo").is_ok());
        drop(second);
        assert!(!lock_path.exists());
    }

    #[test]
    fn releases_the_previous_project_when_switching() {
        let temp = tempfile::tempdir().unwrap();
        let first = project_dir(temp.path(), "first");
        let second = project_dir(temp.path(), "second");
        let state = open_state(&temp.path().join("data"));
        state.open_project(first.clone(), "First").unwrap();
        state.open_project(second.clone(), "Second").unwrap();
        assert!(!first.join(PROJECT_LOCK_FILE).exists());
        assert!(second.join(PROJECT_LOCK_FILE).exists());
        assert_eq!(state.project_root(), Some(second));
    }

    #[test]
    fn second_acquisition_fails_while_the_lock_is_held() {
        let temp = tempfile::tempdir().unwrap();
        let project = project_dir(temp.path(), "project");
        let lock_path = project.join(PROJECT_LOCK_FILE);
        let first = ProjectLock::acquire(&project).unwrap();
        let error = ProjectLock::acquire(&project).unwrap_err();
        assert!(error.contains("项目已被锁定"), "{error}");
        // Windows mandatory locks hide the record from a blocked opener;
        // flock on Unix leaves it readable.
        #[cfg(unix)]
        assert!(error.contains(&std::process::id().to_string()), "{error}");
        drop(first);
        assert!(!lock_path.exists());
    }

    #[test]
    fn lock_is_reacquirable_after_close_and_the_file_is_removed() {
        let temp = tempfile::tempdir().unwrap();
        let project = project_dir(temp.path(), "project");
        let lock_path = project.join(PROJECT_LOCK_FILE);
        drop(ProjectLock::acquire(&project).unwrap());
        assert!(!lock_path.exists());
        drop(ProjectLock::acquire(&project).unwrap());
        assert!(!lock_path.exists());
    }

    /// Make the lock file undeletable until the returned closure restores
    /// access. Windows denies delete sharing on a held handle; Unix needs a
    /// project directory this user cannot write.
    fn protect_lock_from_removal(project: &Path, lock_path: &Path) -> Box<dyn FnOnce()> {
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;

            let _ = project;
            const FILE_SHARE_READ: u32 = 0x0000_0001;
            const FILE_SHARE_WRITE: u32 = 0x0000_0002;
            // Request no access and share only read/write: this open succeeds
            // beside the lock handle, while a delete that needs delete sharing
            // is refused.
            let held = fs::OpenOptions::new()
                .access_mode(0)
                .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
                .open(lock_path)
                .unwrap();
            Box::new(move || drop(held))
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;

            let _ = lock_path;
            let original = fs::metadata(project).unwrap().permissions();
            fs::set_permissions(project, fs::Permissions::from_mode(0o555)).unwrap();
            let project = project.to_path_buf();
            Box::new(move || {
                let _ = fs::set_permissions(&project, original);
            })
        }
        #[cfg(not(any(unix, windows)))]
        {
            let _ = (project, lock_path);
            Box::new(|| {})
        }
    }

    #[test]
    fn reopening_a_project_after_a_failed_lock_removal_is_not_blocked() {
        let temp = tempfile::tempdir().unwrap();
        let project = project_dir(temp.path(), "project");
        let lock_path = project.join(PROJECT_LOCK_FILE);
        let state = open_state(&temp.path().join("data"));
        state.open_project(project.clone(), "Demo").unwrap();

        let release_protection = protect_lock_from_removal(&project, &lock_path);
        let result = state.close_project();
        release_protection();
        let error = match result {
            Err(error) => error,
            // Root or an unusual filesystem can delete the file anyway, so the
            // failure path cannot be exercised here.
            Ok(()) => return,
        };
        assert!(error.contains("无法删除项目锁"), "{error}");
        // The failed close still ended the session and released the OS lock.
        assert_eq!(state.project_root(), None);
        assert!(lock_path.exists());

        let reopened = open_state(&temp.path().join("other-data"));
        reopened.open_project(project, "Demo").unwrap();
        drop(reopened);
        assert!(!lock_path.exists());
    }

    #[test]
    fn a_dead_pid_record_without_an_os_lock_is_acquired() {
        let temp = tempfile::tempdir().unwrap();
        let project = project_dir(temp.path(), "project");
        let lock_path = project.join(PROJECT_LOCK_FILE);
        // pid 0 never names a live user process; the advisory path must not
        // consult liveness at all.
        let stale = ProjectLockRecord {
            machine: machine_name(),
            pid: 0,
            started_at: 1,
        };
        fs::write(&lock_path, serde_json::to_vec(&stale).unwrap()).unwrap();
        let lock = ProjectLock::acquire(&project).unwrap();
        assert_eq!(lock.record.pid, std::process::id());
        assert!(lock.record.started_at > stale.started_at);
        drop(lock);
        assert!(!lock_path.exists());
    }

    #[test]
    fn acquires_a_record_left_by_this_process() {
        let temp = tempfile::tempdir().unwrap();
        let project = project_dir(temp.path(), "project");
        let lock_path = project.join(PROJECT_LOCK_FILE);
        let leftover = ProjectLockRecord {
            machine: machine_name(),
            pid: std::process::id(),
            started_at: 1,
        };
        fs::write(&lock_path, serde_json::to_vec(&leftover).unwrap()).unwrap();
        let lock = ProjectLock::acquire(&project).unwrap();
        assert!(lock.record.started_at > leftover.started_at);
        drop(lock);
    }

    #[test]
    fn identity_mismatch_is_detected_and_retried() {
        let temp = tempfile::tempdir().unwrap();
        let project = project_dir(temp.path(), "project");
        let lock_path = project.join(PROJECT_LOCK_FILE);
        fs::write(&lock_path, b"old").unwrap();
        let record = ProjectLockRecord {
            machine: machine_name(),
            pid: std::process::id(),
            started_at: unix_now(),
        };
        let mut replaced = false;
        let lock = ProjectLock::acquire_advisory_with(&lock_path, &record, || {
            if replaced {
                return;
            }
            replaced = true;
            // Simulate another process removing and recreating the lock
            // between `open` and `try_lock`.
            fs::remove_file(&lock_path).unwrap();
            fs::write(&lock_path, b"new").unwrap();
        })
        .unwrap();
        let Some(lock) = lock else {
            // The filesystem has no advisory locks; the legacy fallback is
            // covered by its own tests.
            return;
        };
        assert!(replaced, "the acquire loop did not retry after replacement");
        assert_eq!(lock.record.pid, std::process::id());
        drop(lock);
    }

    #[test]
    fn lock_handle_identity_rejects_a_replaced_or_unlinked_path() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("lock");
        fs::write(&path, b"a").unwrap();
        let handle = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&path)
            .unwrap();
        assert!(lock_handle_matches_path(&handle, &path));
        // Rewriting through the same inode keeps the identity.
        fs::write(&path, b"b").unwrap();
        assert!(lock_handle_matches_path(&handle, &path));
        let replacement = temp.path().join("replacement");
        fs::write(&replacement, b"c").unwrap();
        fs::remove_file(&path).unwrap();
        fs::rename(&replacement, &path).unwrap();
        assert!(!lock_handle_matches_path(&handle, &path));
        fs::remove_file(&path).unwrap();
        assert!(!lock_handle_matches_path(&handle, &path));
    }

    #[cfg(unix)]
    #[test]
    fn refuses_a_symlinked_lock_file() {
        let temp = tempfile::tempdir().unwrap();
        let project = project_dir(temp.path(), "project");
        let target = project.join("keep.txt");
        fs::write(&target, b"keep").unwrap();
        std::os::unix::fs::symlink(&target, project.join(PROJECT_LOCK_FILE)).unwrap();
        let error = ProjectLock::acquire(&project).unwrap_err();
        assert!(error.contains("符号链接"), "{error}");
        assert_eq!(fs::read(&target).unwrap(), b"keep");
    }

    #[cfg(windows)]
    #[test]
    fn refuses_a_symlinked_lock_file() {
        let temp = tempfile::tempdir().unwrap();
        let project = project_dir(temp.path(), "project");
        let target = project.join("keep.txt");
        fs::write(&target, b"keep").unwrap();
        if std::os::windows::fs::symlink_file(&target, project.join(PROJECT_LOCK_FILE)).is_err() {
            // Creating a symlink needs Developer Mode or elevation.
            return;
        }
        let error = ProjectLock::acquire(&project).unwrap_err();
        assert!(error.contains("符号链接"), "{error}");
        assert_eq!(fs::read(&target).unwrap(), b"keep");
    }

    #[test]
    fn refuses_a_lock_file_with_another_hard_link() {
        let temp = tempfile::tempdir().unwrap();
        let project = project_dir(temp.path(), "project");
        let target = project.join("keep.txt");
        fs::write(&target, b"keep").unwrap();
        fs::hard_link(&target, project.join(PROJECT_LOCK_FILE)).unwrap();
        let error = ProjectLock::acquire(&project).unwrap_err();
        assert!(error.contains("硬链接"), "{error}");
        assert_eq!(fs::read(&target).unwrap(), b"keep");
    }

    #[test]
    fn lock_unsupported_recognizes_platform_errors() {
        #[cfg(unix)]
        {
            assert!(lock_unsupported(&std::io::Error::from_raw_os_error(
                libc::ENOTSUP
            )));
            assert!(lock_unsupported(&std::io::Error::from_raw_os_error(
                libc::EOPNOTSUPP
            )));
            assert!(!lock_unsupported(&std::io::Error::from_raw_os_error(
                libc::EACCES
            )));
        }
        #[cfg(windows)]
        {
            assert!(lock_unsupported(&std::io::Error::from_raw_os_error(1)));
            assert!(lock_unsupported(&std::io::Error::from_raw_os_error(50)));
            assert!(!lock_unsupported(&std::io::Error::from_raw_os_error(5)));
        }
    }

    #[test]
    fn refuses_a_lock_held_by_another_handle() {
        let temp = tempfile::tempdir().unwrap();
        let project = project_dir(temp.path(), "project");
        let lock_path = project.join(PROJECT_LOCK_FILE);
        let holder = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(&lock_path)
            .unwrap();
        let foreign = ProjectLockRecord {
            machine: format!("{}-other", machine_name()),
            pid: 1,
            started_at: 1,
        };
        (&holder)
            .write_all(&serde_json::to_vec(&foreign).unwrap())
            .unwrap();
        holder.sync_all().unwrap();
        holder.try_lock().unwrap();

        let error = ProjectLock::acquire(&project).unwrap_err();
        assert!(error.contains("项目已被锁定"), "{error}");
        // Windows mandatory locks hide the record from a blocked opener.
        #[cfg(unix)]
        assert!(error.contains(&foreign.machine), "{error}");

        holder.unlock().unwrap();
        drop(holder);
        // Without a live OS lock the record is not a refusal: the advisory
        // lock, not the JSON, is the authority.
        drop(ProjectLock::acquire(&project).unwrap());
    }

    #[test]
    fn legacy_lock_refuses_a_foreign_machine_and_a_malformed_file() {
        let temp = tempfile::tempdir().unwrap();
        let project = project_dir(temp.path(), "project");
        let lock_path = project.join(PROJECT_LOCK_FILE);
        let record = ProjectLockRecord {
            machine: machine_name(),
            pid: std::process::id(),
            started_at: unix_now(),
        };
        let foreign = ProjectLockRecord {
            machine: format!("{}-other", machine_name()),
            pid: 1,
            started_at: 1,
        };
        fs::write(&lock_path, serde_json::to_vec(&foreign).unwrap()).unwrap();
        let error = ProjectLock::acquire_legacy(&lock_path, &record).unwrap_err();
        assert!(error.contains("项目已被锁定"), "{error}");
        assert!(error.contains(&foreign.machine), "{error}");

        // An empty or malformed record is refused and left in place: it may be
        // another process's lock between its exclusive create and its write.
        let unreadable: [&[u8]; 2] = [b"{", b""];
        for contents in unreadable {
            fs::write(&lock_path, contents).unwrap();
            let error = ProjectLock::acquire_legacy(&lock_path, &record).unwrap_err();
            assert!(error.contains("项目已被锁定"), "{error}");
            assert!(error.contains("未知"), "{error}");
            assert_eq!(fs::read(&lock_path).unwrap(), contents);
        }
        let _ = fs::remove_file(&lock_path);
    }

    #[test]
    fn legacy_lock_adopts_a_record_from_this_process() {
        let temp = tempfile::tempdir().unwrap();
        let project = project_dir(temp.path(), "project");
        let lock_path = project.join(PROJECT_LOCK_FILE);
        let leftover = ProjectLockRecord {
            machine: machine_name(),
            pid: std::process::id(),
            started_at: 1,
        };
        fs::write(&lock_path, serde_json::to_vec(&leftover).unwrap()).unwrap();
        let record = ProjectLockRecord {
            machine: machine_name(),
            pid: std::process::id(),
            started_at: unix_now(),
        };
        let lock = ProjectLock::acquire_legacy(&lock_path, &record).unwrap();
        let stored: ProjectLockRecord =
            serde_json::from_slice(&fs::read(&lock_path).unwrap()).unwrap();
        assert_eq!(stored, record);
        drop(lock);
        assert!(!lock_path.exists());
    }

    fn unsupported_lock_error() -> std::io::Error {
        #[cfg(unix)]
        let error = std::io::Error::from_raw_os_error(libc::ENOTSUP);
        #[cfg(windows)]
        let error = std::io::Error::from_raw_os_error(50);
        #[cfg(not(any(unix, windows)))]
        let error = std::io::Error::new(std::io::ErrorKind::Unsupported, "no advisory locks");
        error
    }

    /// A filesystem without advisory locks can still see a lock file another
    /// process created but has not written yet. The advisory attempt must leave
    /// it in place; the legacy path then refuses the unreadable record.
    #[test]
    fn unsupported_lock_never_removes_another_process_in_progress_lock() {
        let temp = tempfile::tempdir().unwrap();
        let project = project_dir(temp.path(), "project");
        let lock_path = project.join(PROJECT_LOCK_FILE);
        fs::write(&lock_path, b"").unwrap();
        let record = ProjectLockRecord {
            machine: machine_name(),
            pid: std::process::id(),
            started_at: unix_now(),
        };
        let outcome = ProjectLock::acquire_advisory_with_lock(
            &lock_path,
            &record,
            || {},
            |_| Err(TryLockError::Error(unsupported_lock_error())),
        )
        .unwrap();
        assert!(outcome.is_none());
        assert_eq!(
            fs::read(&lock_path).unwrap(),
            b"",
            "the advisory attempt removed another process's empty lock"
        );

        let error = ProjectLock::acquire_legacy(&lock_path, &record).unwrap_err();
        assert!(error.contains("项目已被锁定"), "{error}");
        assert!(error.contains("未知"), "{error}");
        assert_eq!(fs::read(&lock_path).unwrap(), b"");
    }

    #[test]
    fn unsupported_lock_removes_only_a_file_it_created() {
        let temp = tempfile::tempdir().unwrap();
        let project = project_dir(temp.path(), "project");
        let lock_path = project.join(PROJECT_LOCK_FILE);
        let record = ProjectLockRecord {
            machine: machine_name(),
            pid: std::process::id(),
            started_at: unix_now(),
        };
        let outcome = ProjectLock::acquire_advisory_with_lock(
            &lock_path,
            &record,
            || {},
            |_| Err(TryLockError::Error(unsupported_lock_error())),
        )
        .unwrap();
        assert!(outcome.is_none());
        assert!(
            !lock_path.exists(),
            "the attempt must clean up the file it created"
        );

        // With its own empty file gone, the legacy path can publish.
        let lock = ProjectLock::acquire_legacy(&lock_path, &record).unwrap();
        drop(lock);
        assert!(!lock_path.exists());
    }

    #[cfg(unix)]
    #[test]
    fn refuses_a_non_regular_lock_file_without_blocking() {
        use std::ffi::CString;
        use std::os::unix::ffi::OsStrExt;

        let temp = tempfile::tempdir().unwrap();
        let project = project_dir(temp.path(), "project");
        let lock_path = project.join(PROJECT_LOCK_FILE);
        let raw = CString::new(lock_path.as_os_str().as_bytes()).unwrap();
        // SAFETY: `mkfifo` only creates a named pipe at the given path.
        let created = unsafe { libc::mkfifo(raw.as_ptr(), 0o600) };
        assert_eq!(
            created,
            0,
            "mkfifo failed: {}",
            std::io::Error::last_os_error()
        );

        let started = std::time::Instant::now();
        let error = ProjectLock::acquire(&project).unwrap_err();
        assert!(error.contains("不是普通文件"), "{error}");
        let record = ProjectLockRecord {
            machine: machine_name(),
            pid: std::process::id(),
            started_at: unix_now(),
        };
        let error = ProjectLock::acquire_legacy(&lock_path, &record).unwrap_err();
        assert!(error.contains("不是普通文件"), "{error}");
        assert!(
            started.elapsed() < std::time::Duration::from_secs(5),
            "a FIFO lock file must not block the open"
        );
    }

    #[cfg(windows)]
    #[test]
    fn a_live_pid_with_a_different_image_name_is_not_a_live_owner() {
        let Ok(mut child) = std::process::Command::new("powershell")
            .args(["-NoProfile", "-Command", "Start-Sleep -Seconds 60"])
            .spawn()
        else {
            return;
        };
        let pid = child.id();
        assert!(!process_is_running(pid));
        assert!(process_is_running(std::process::id()));
        let _ = child.kill();
        let _ = child.wait();
    }

    #[cfg(windows)]
    #[test]
    fn takes_over_a_lock_from_a_dead_process() {
        let temp = tempfile::tempdir().unwrap();
        let project = project_dir(temp.path(), "project");
        let lock_path = project.join(PROJECT_LOCK_FILE);
        let mut child = std::process::Command::new("cmd")
            .args(["/C", "exit"])
            .spawn()
            .unwrap();
        let dead_pid = child.id();
        child.wait().unwrap();
        let stale = ProjectLockRecord {
            machine: machine_name(),
            pid: dead_pid,
            started_at: 1,
        };
        fs::write(&lock_path, serde_json::to_vec(&stale).unwrap()).unwrap();
        let state = open_state(&temp.path().join("data"));
        state.open_project(project.clone(), "Demo").unwrap();
        // Windows mandatory locks hide the record while the session holds it;
        // the takeover itself is the behavior under test.
        assert!(lock_path.exists());
        assert_eq!(state.project_root(), Some(project));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn takes_over_a_lock_from_a_dead_process() {
        let temp = tempfile::tempdir().unwrap();
        let project = project_dir(temp.path(), "project");
        let lock_path = project.join(PROJECT_LOCK_FILE);
        let mut child = std::process::Command::new("sh")
            .args(["-c", "exit"])
            .spawn()
            .unwrap();
        let dead_pid = child.id();
        child.wait().unwrap();
        let stale = ProjectLockRecord {
            machine: machine_name(),
            pid: dead_pid,
            started_at: 1,
        };
        fs::write(&lock_path, serde_json::to_vec(&stale).unwrap()).unwrap();
        let state = open_state(&temp.path().join("data"));
        state.open_project(project, "Demo").unwrap();
        let record: ProjectLockRecord =
            serde_json::from_slice(&fs::read(&lock_path).unwrap()).unwrap();
        assert_eq!(record.pid, std::process::id());
        assert!(record.started_at > stale.started_at);
    }

    #[test]
    fn migrates_legacy_agent_fields_to_the_current_runtime_only() {
        let temp = tempfile::tempdir().unwrap();
        let data = temp.path().join("data");
        fs::create_dir_all(&data).unwrap();
        let program = temp.path().join("legacy-agent.exe");
        fs::write(&program, b"stub").unwrap();
        let legacy = serde_json::json!({
            "agent_program": program.display().to_string(),
            "agent_runtime": "codex",
            "agent_args": ["--full-auto"],
            "agent_model": "legacy-model"
        });
        fs::write(
            data.join("config.json"),
            serde_json::to_vec_pretty(&legacy).unwrap(),
        )
        .unwrap();

        let state = open_state(&data);
        assert_eq!(state.agent_runtime(), "codex");
        let codex = state.agent_settings("codex");
        assert_eq!(
            codex.program.as_deref(),
            Some(program.display().to_string().as_str())
        );
        assert_eq!(codex.args, vec!["--full-auto".to_string()]);
        assert_eq!(codex.model.as_deref(), Some("legacy-model"));

        let claude = state.agent_settings("claude");
        assert!(claude.program.is_none());
        assert!(claude.args.is_empty());
        assert!(claude.model.is_none());
    }

    #[test]
    fn drops_missing_runtime_programs_like_the_legacy_program() {
        let temp = tempfile::tempdir().unwrap();
        let data = temp.path().join("data");
        fs::create_dir_all(&data).unwrap();
        let present = temp.path().join("present-agent.exe");
        fs::write(&present, b"stub").unwrap();
        let missing = temp.path().join("missing-agent.exe");
        let stored = serde_json::json!({
            "agent_runtimes": {
                "codex": {
                    "program": present.display().to_string(),
                    "args": ["--full-auto"]
                },
                "claude": {
                    "program": missing.display().to_string(),
                    "args": []
                }
            }
        });
        fs::write(
            data.join("config.json"),
            serde_json::to_vec_pretty(&stored).unwrap(),
        )
        .unwrap();

        let state = open_state(&data);
        assert_eq!(
            state.agent_settings("codex").program.as_deref(),
            Some(present.display().to_string().as_str())
        );
        assert!(
            state.agent_settings("claude").program.is_none(),
            "a runtime program that no longer exists must not be offered"
        );
        assert_eq!(
            state.agent_settings("codex").args,
            vec!["--full-auto".to_string()],
            "filtering the program must keep the rest of the runtime settings"
        );
    }

    #[test]
    fn keeps_runtime_settings_separate_and_rejects_incompatible_values() {
        let temp = tempfile::tempdir().unwrap();
        let data = temp.path().join("data");
        let first = temp.path().join("codex.exe");
        let second = temp.path().join("claude.exe");
        fs::write(&first, b"stub").unwrap();
        fs::write(&second, b"stub").unwrap();
        let state = open_state(&data);

        state
            .set_agent_settings(
                "codex".to_string(),
                Some(first.display().to_string()),
                vec!["--full-auto".to_string()],
                Some("gpt-test".to_string()),
                Some("high".to_string()),
                Vec::new(),
            )
            .unwrap();
        state
            .set_agent_settings(
                "claude".to_string(),
                Some(second.display().to_string()),
                Vec::new(),
                Some("sonnet".to_string()),
                None,
                Vec::new(),
            )
            .unwrap();

        let codex = state.agent_settings("codex");
        assert_eq!(codex.model.as_deref(), Some("gpt-test"));
        assert_eq!(codex.reasoning.as_deref(), Some("high"));
        let claude = state.agent_settings("claude");
        assert_eq!(claude.model.as_deref(), Some("sonnet"));
        assert!(claude.reasoning.is_none());
        assert_ne!(codex.program, claude.program);

        // Claude declares reasoning unsupported, so it must never persist a value.
        let error = state
            .set_agent_settings(
                "claude".to_string(),
                Some(second.display().to_string()),
                Vec::new(),
                Some("sonnet".to_string()),
                Some("high".to_string()),
                Vec::new(),
            )
            .unwrap_err();
        assert!(error.contains("不支持思考强度"));

        // Native runtimes reject ACP session config selections.
        let selection = heron_agent::SessionConfigSelection {
            option_id: "thought_level".to_string(),
            value: "high".to_string(),
        };
        let error = state
            .set_agent_settings(
                "codex".to_string(),
                Some(first.display().to_string()),
                Vec::new(),
                Some("gpt-test".to_string()),
                Some("high".to_string()),
                vec![selection.clone()],
            )
            .unwrap_err();
        assert!(error.contains("不支持 ACP 会话配置项"));

        // ACP accepts the same selection and keeps it per runtime.
        state
            .set_agent_settings(
                "acp".to_string(),
                None,
                Vec::new(),
                None,
                None,
                vec![selection],
            )
            .unwrap();
        let acp = state.agent_settings("acp");
        assert_eq!(acp.config.len(), 1);
        assert_eq!(acp.config[0].option_id, "thought_level");
        assert!(state.agent_settings("codex").config.is_empty());
    }

    #[test]
    fn switching_runtime_mirrors_its_settings_into_the_legacy_fields() {
        let temp = tempfile::tempdir().unwrap();
        let data = temp.path().join("data");
        let codex = temp.path().join("codex.exe");
        let pi = temp.path().join("pi.exe");
        fs::write(&codex, b"stub").unwrap();
        fs::write(&pi, b"stub").unwrap();
        let state = open_state(&data);
        state
            .set_agent_settings(
                "codex".to_string(),
                Some(codex.display().to_string()),
                vec!["--full-auto".to_string()],
                Some("gpt-test".to_string()),
                None,
                Vec::new(),
            )
            .unwrap();
        state
            .set_agent_settings(
                "pi".to_string(),
                Some(pi.display().to_string()),
                Vec::new(),
                Some("pi-test".to_string()),
                Some("high".to_string()),
                Vec::new(),
            )
            .unwrap();

        state.set_agent_runtime("codex".to_string()).unwrap();
        let config = state.config.lock().unwrap();
        assert_eq!(
            config.agent_program.as_deref(),
            Some(codex.display().to_string().as_str())
        );
        assert_eq!(config.agent_args, vec!["--full-auto".to_string()]);
        assert_eq!(config.agent_model.as_deref(), Some("gpt-test"));
        drop(config);

        state.set_agent_runtime("pi".to_string()).unwrap();
        let config = state.config.lock().unwrap();
        assert_eq!(
            config.agent_program.as_deref(),
            Some(pi.display().to_string().as_str())
        );
        assert!(config.agent_args.is_empty());
        assert_eq!(config.agent_model.as_deref(), Some("pi-test"));
    }

    #[test]
    fn persists_agent_runtime() {
        let temp = tempfile::tempdir().unwrap();
        let data = temp.path().join("data");
        let state = open_state(&data);
        assert_eq!(state.agent_runtime(), "acp");
        for runtime in [
            "codex",
            "codex-app-server",
            "claude",
            "opencode",
            "kimi",
            "gemini",
            "qwen",
            "copilot",
            "goose",
            "droid",
            "cline",
            "cursor",
            "pi",
        ] {
            state.set_agent_runtime(runtime.to_string()).unwrap();
        }
        assert_eq!(state.agent_runtime(), "pi");
        state
            .set_agent(None, Vec::new(), Some("test-model".to_string()))
            .unwrap();
        assert_eq!(state.agent_model().as_deref(), Some("test-model"));
        state.set_agent_permission("auto".to_string()).unwrap();
        assert_eq!(state.agent_permission(), "auto");
        assert!(state.set_agent_permission("unknown".to_string()).is_err());
        assert!(state.set_agent_runtime("unknown".to_string()).is_err());
        drop(state);

        let state = open_state(&data);
        assert_eq!(state.agent_runtime(), "pi");
        assert_eq!(state.agent_model().as_deref(), Some("test-model"));
        assert_eq!(state.agent_permission(), "auto");
    }

    #[test]
    fn corrupt_config_is_backed_up_and_the_app_starts_with_defaults() {
        let temp = tempfile::tempdir().unwrap();
        let data = temp.path().join("data");
        fs::create_dir_all(&data).unwrap();
        let config_path = data.join("config.json");
        let corrupt = b"{ this is not json".to_vec();
        fs::write(&config_path, &corrupt).unwrap();

        let state = open_state(&data);
        assert!(state.agent_settings("acp").args.is_empty());
        assert_eq!(state.agent_permission(), "ask");
        assert!(!config_path.exists());

        let backups = entries_with_prefix(&data, CONFIG_CORRUPT_PREFIX);
        assert_eq!(backups.len(), 1, "{backups:?}");
        assert_eq!(fs::read(&backups[0]).unwrap(), corrupt);
    }

    #[test]
    fn corrupt_config_load_returns_a_warning_naming_the_backup() {
        let temp = tempfile::tempdir().unwrap();
        let data = temp.path().join("data");
        fs::create_dir_all(&data).unwrap();
        let config_path = data.join("config.json");
        fs::write(&config_path, b"not json").unwrap();

        let loaded = load_stored_config(&config_path);
        let warning = loaded
            .warning
            .expect("a corrupt config must produce a warning");
        assert!(warning.contains(CONFIG_CORRUPT_PREFIX), "{warning}");
        assert!(loaded.config.recent_projects.is_empty());
        assert!(!config_path.exists());
        assert_eq!(entries_with_prefix(&data, CONFIG_CORRUPT_PREFIX).len(), 1);
    }

    #[test]
    fn config_save_is_atomic_and_round_trips() {
        let temp = tempfile::tempdir().unwrap();
        let data = temp.path().join("data");
        let state = open_state(&data);
        state.set_agent_permission("auto".to_string()).unwrap();
        state
            .set_agent_settings(
                "acp".to_string(),
                None,
                vec!["--flag".to_string(), "value".to_string()],
                Some("test-model".to_string()),
                None,
                vec![heron_agent::SessionConfigSelection {
                    option_id: "thought_level".to_string(),
                    value: "high".to_string(),
                }],
            )
            .unwrap();
        assert!(
            entries_with_prefix(&data, ".tmp").is_empty(),
            "a successful save must not leave a temporary file"
        );

        let state = open_state(&data);
        assert_eq!(state.agent_permission(), "auto");
        let settings = state.agent_settings("acp");
        assert_eq!(
            settings.args,
            vec!["--flag".to_string(), "value".to_string()]
        );
        assert_eq!(settings.model.as_deref(), Some("test-model"));
        assert_eq!(settings.config.len(), 1);
        assert_eq!(settings.config[0].option_id, "thought_level");
    }

    #[test]
    fn a_failed_config_write_leaves_the_previous_file_readable() {
        let temp = tempfile::tempdir().unwrap();
        let data = temp.path().join("data");
        let mut state = open_state(&data);
        state.set_agent_permission("readonly".to_string()).unwrap();
        let config_path = state.config_path.clone();
        let before = fs::read(&config_path).unwrap();

        // The missing directory makes creating the temporary file fail before
        // any rename; the real file must stay untouched and the in-memory
        // state must not change.
        state.config_path = temp.path().join("missing").join("config.json");
        let error = state.set_agent_permission("auto".to_string()).unwrap_err();
        assert!(!error.is_empty());
        assert_eq!(state.agent_permission(), "readonly");
        assert_eq!(fs::read(&config_path).unwrap(), before);
        assert!(entries_with_prefix(&data, ".tmp").is_empty());
    }

    #[test]
    fn open_project_reports_a_failed_recent_write() {
        let temp = tempfile::tempdir().unwrap();
        let project = project_dir(temp.path(), "project");
        let mut state = open_state(&temp.path().join("data"));
        // The missing directory makes the config save fail before any rename;
        // opening the project must still succeed.
        state.config_path = temp.path().join("missing").join("config.json");
        state.open_project(project.clone(), "Demo").unwrap();
        assert_eq!(state.project_root(), Some(project.clone()));
        assert!(project.join(PROJECT_LOCK_FILE).exists());
        assert!(state.recent_projects().is_empty());

        let warning = state
            .record_recent_or_warn(&project, "Demo")
            .expect("a failed recent write must surface a warning");
        assert!(warning.contains("无法保存最近项目"), "{warning}");
        assert!(warning.contains(&display_path(&project)), "{warning}");
        let path_chars = display_path(&project).chars().count();
        let bound = "无法保存最近项目 : ".chars().count() + path_chars + 200;
        assert!(warning.chars().count() <= bound, "{warning}");
    }

    #[cfg(windows)]
    #[test]
    fn a_failed_config_rename_leaves_the_previous_file_readable() {
        use std::os::windows::fs::OpenOptionsExt;

        const FILE_SHARE_READ: u32 = 0x0000_0001;
        let temp = tempfile::tempdir().unwrap();
        let data = temp.path().join("data");
        let state = open_state(&data);
        state.set_agent_permission("readonly".to_string()).unwrap();
        let config_path = state.config_path.clone();
        let before = fs::read(&config_path).unwrap();

        // Deny delete sharing so the final rename cannot replace the file,
        // while leaving it readable to this process.
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .open(&config_path)
            .unwrap();
        let error = state.set_agent_permission("auto".to_string()).unwrap_err();
        assert!(!error.is_empty());
        assert_eq!(state.agent_permission(), "readonly");
        drop(held);

        assert_eq!(fs::read(&config_path).unwrap(), before);
        let config: StoredConfig = serde_json::from_slice(&before).unwrap();
        assert_eq!(config.agent_permission.as_deref(), Some("readonly"));
        assert!(
            entries_with_prefix(&data, ".tmp").is_empty(),
            "a failed rename must clean up its temporary file"
        );
    }

    #[test]
    fn rejects_agent_settings_above_the_limits() {
        let temp = tempfile::tempdir().unwrap();
        let state = open_state(&temp.path().join("data"));

        let args = vec!["--flag".to_string(); MAX_AGENT_ARGS + 1];
        let error = state
            .set_agent_settings("acp".to_string(), None, args, None, None, Vec::new())
            .unwrap_err();
        assert!(error.contains(&MAX_AGENT_ARGS.to_string()), "{error}");

        let long_arg = "x".repeat(MAX_AGENT_ARG_CHARS + 1);
        let error = state
            .set_agent_settings(
                "acp".to_string(),
                None,
                vec![long_arg],
                None,
                None,
                Vec::new(),
            )
            .unwrap_err();
        assert!(error.contains(&MAX_AGENT_ARG_CHARS.to_string()), "{error}");

        let selections = (0..=MAX_AGENT_CONFIG_SELECTIONS)
            .map(|index| heron_agent::SessionConfigSelection {
                option_id: format!("option_{index}"),
                value: "value".to_string(),
            })
            .collect();
        let error = state
            .set_agent_settings("acp".to_string(), None, Vec::new(), None, None, selections)
            .unwrap_err();
        assert!(
            error.contains(&MAX_AGENT_CONFIG_SELECTIONS.to_string()),
            "{error}"
        );
    }

    #[test]
    fn accepts_agent_settings_at_the_limits() {
        let temp = tempfile::tempdir().unwrap();
        let state = open_state(&temp.path().join("data"));
        let args = (0..MAX_AGENT_ARGS)
            .map(|index| format!("--arg-{index}"))
            .collect();
        let selections = (0..MAX_AGENT_CONFIG_SELECTIONS)
            .map(|index| heron_agent::SessionConfigSelection {
                option_id: format!("option_{index}"),
                value: "value".to_string(),
            })
            .collect();
        state
            .set_agent_settings("acp".to_string(), None, args, None, None, selections)
            .unwrap();
        let settings = state.agent_settings("acp");
        assert_eq!(settings.args.len(), MAX_AGENT_ARGS);
        assert_eq!(settings.config.len(), MAX_AGENT_CONFIG_SELECTIONS);

        let long_arg = "x".repeat(MAX_AGENT_ARG_CHARS);
        state
            .set_agent_settings(
                "acp".to_string(),
                None,
                vec![long_arg],
                None,
                None,
                Vec::new(),
            )
            .unwrap();
    }

    #[test]
    fn close_timeout_keeps_project_locked_until_cleanup_is_confirmed() {
        let temp = tempfile::tempdir().unwrap();
        let project = project_dir(temp.path(), "project");
        let lock = project.join(PROJECT_LOCK_FILE);
        let state = open_state(&temp.path().join("data"));
        state.open_project(project.clone(), "Demo").unwrap();
        state.try_begin_project_run("run", project).unwrap();
        let flag = Arc::new(AtomicBool::new(false));
        state
            .cancel
            .lock()
            .unwrap()
            .insert("run".into(), flag.clone());

        assert!(state.begin_close());
        assert!(!state.begin_close());
        assert!(!state.exit_ready());
        assert!(state.ensure_open_for_work().is_err());
        assert!(state.prepare_exit_with(false, Duration::ZERO).is_err());
        assert!(!flag.load(Ordering::Relaxed));

        let error = state.prepare_exit_with(true, Duration::ZERO).unwrap_err();
        assert!(error.contains("超时"));
        assert!(flag.load(Ordering::Relaxed));
        assert!(lock.exists());
        assert!(!state.exit_ready());
        state.abort_close();
        assert!(state.ensure_open_for_work().is_ok());

        // The worker may drop the cancel flag even when process cleanup fails.
        state.cancel.lock().unwrap().remove("run");
        assert!(state.begin_close());
        assert!(state.prepare_exit_with(true, Duration::ZERO).is_err());
        assert!(lock.exists());
        assert!(!state.exit_ready());
        state.abort_close();

        state.finish_project_run("run");
        assert!(state.begin_close());
        state.prepare_exit_with(true, Duration::ZERO).unwrap();
        assert!(state.exit_ready());
        assert!(!state.begin_close());
        assert!(!lock.exists());
    }

    #[test]
    fn a_hung_project_transition_is_not_waited_on_forever() {
        let temp = tempfile::tempdir().unwrap();
        let state = open_state(&temp.path().join("data"));
        let held = state.project_transition.lock().unwrap();
        let started = Instant::now();
        let result =
            state.lock_project_transition_until(Instant::now() + Duration::from_millis(100));
        drop(held);
        let error = result.expect_err("a held transition must time out");
        assert!(error.contains("超时"), "{error}");
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn idle_cleanup_retry_enters_cleaning_atomically() {
        let temp = tempfile::tempdir().unwrap();
        let state = open_state(&temp.path().join("data"));
        assert!(
            !state.begin_cleanup(),
            "an idle state has no prompt to confirm"
        );
        assert!(
            state.begin_close_and_cleanup(),
            "the retry path must enter Cleaning from Idle"
        );
        assert_eq!(state.close_phase(), ClosePhase::Cleaning);
        assert!(
            !state.begin_cleanup(),
            "a retry must not start a second cleanup"
        );
    }

    #[test]
    fn os_exit_after_confirm_does_not_cancel_the_cleanup() {
        let temp = tempfile::tempdir().unwrap();
        let state = open_state(&temp.path().join("data"));
        assert!(state.begin_close());
        // The confirm IPC wins the Cleaning transition.
        assert!(state.begin_cleanup());
        // A concurrent OS exit request must not cancel or reopen it.
        assert!(!state.cancel_close());
        assert!(!state.begin_close_and_cleanup());
        assert_eq!(state.close_phase(), ClosePhase::Cleaning);
    }

    #[test]
    fn concurrent_close_takeover_has_exactly_one_winner() {
        let temp = tempfile::tempdir().unwrap();
        let state = std::sync::Arc::new(open_state(&temp.path().join("data")));
        let winners = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        std::thread::scope(|scope| {
            for _ in 0..8 {
                let state = state.clone();
                let winners = winners.clone();
                scope.spawn(move || {
                    if state.begin_close_and_cleanup() {
                        winners.fetch_add(1, Ordering::Relaxed);
                    }
                });
            }
        });
        assert_eq!(winners.load(Ordering::Relaxed), 1);
        assert_eq!(state.close_phase(), ClosePhase::Cleaning);
        // Once exit is confirmed (Ready), a late abort must not reopen work;
        // from an in-flight phase it may still return to idle.
        assert!(state.abort_close());
        assert_eq!(state.close_phase(), ClosePhase::Idle);
    }

    #[test]
    fn a_confirmed_exit_cannot_be_aborted() {
        let temp = tempfile::tempdir().unwrap();
        let state = open_state(&temp.path().join("data"));
        assert!(state.begin_close_and_cleanup());
        state
            .prepare_exit_with(false, Duration::from_secs(1))
            .unwrap();
        assert!(state.exit_ready());
        assert!(!state.abort_close());
        assert!(state.exit_ready());
    }

    #[test]
    fn work_is_refused_while_closing_or_cleaning() {
        let temp = tempfile::tempdir().unwrap();
        let state = open_state(&temp.path().join("data"));
        assert!(state.ensure_open_for_work().is_ok());
        assert!(state.begin_close());
        assert!(state.ensure_open_for_work().is_err());
        assert!(state.begin_cleanup());
        assert!(state.ensure_open_for_work().is_err());
        assert!(state.abort_close());
        assert!(state.ensure_open_for_work().is_ok());
    }

    #[test]
    fn close_phase_separates_confirmation_from_cleanup() {
        let temp = tempfile::tempdir().unwrap();
        let state = open_state(&temp.path().join("data"));
        assert_eq!(state.close_phase(), ClosePhase::Idle);
        assert!(state.begin_close());
        assert!(!state.begin_close());
        assert_eq!(state.close_phase(), ClosePhase::Closing);
        assert!(state.begin_cleanup());
        assert!(!state.begin_cleanup());
        assert_eq!(state.close_phase(), ClosePhase::Cleaning);
        assert!(!state.cancel_close());
        state.abort_close();
        assert_eq!(state.close_phase(), ClosePhase::Idle);

        assert!(state.begin_close());
        assert!(state.cancel_close());
        assert_eq!(state.close_phase(), ClosePhase::Idle);
    }

    #[test]
    fn close_readiness_distinguishes_an_admission_from_running_work() {
        let temp = tempfile::tempdir().unwrap();
        let state = open_state(&temp.path().join("data"));
        assert_eq!(state.close_readiness(), CloseReadiness::Quiescent);
        let transition = state.project_transition.lock().unwrap();
        assert_eq!(
            state.close_readiness(),
            CloseReadiness::AdmissionInFlight,
            "a close that cannot take the transition must ask instead of exiting"
        );
        let id = state
            .begin_catalog_probe(Arc::new(AtomicBool::new(false)))
            .unwrap();
        assert_eq!(
            state.close_readiness(),
            CloseReadiness::WorkRunning,
            "registered work must be named even while an admission holds the transition"
        );
        drop(transition);
        assert_eq!(state.close_readiness(), CloseReadiness::WorkRunning);
        state.finish_catalog_probe(id);
        assert_eq!(state.close_readiness(), CloseReadiness::Quiescent);
    }
}

#[cfg(test)]
mod python_setting_tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn python_rejects_non_executable_files_and_stores_symlinks_unresolved() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let temp = tempfile::tempdir().unwrap();
        let data = temp.path().join("data");
        let plain = temp.path().join("python");
        fs::write(
            &plain,
            "#!/bin/sh
",
        )
        .unwrap();
        fs::set_permissions(&plain, fs::Permissions::from_mode(0o644)).unwrap();
        let state = AppState::new(data.clone(), data.join("plugins"), None).unwrap();
        assert!(state.set_python(Some(plain.display().to_string())).is_err());
        fs::set_permissions(&plain, fs::Permissions::from_mode(0o755)).unwrap();
        let link = temp.path().join("python-link");
        symlink(&plain, &link).unwrap();
        state.set_python(Some(link.display().to_string())).unwrap();
        assert_eq!(state.python_setting().path.as_deref(), Some(link.as_path()));
        let reopened = AppState::new(data, temp.path().join("plugins"), None).unwrap();
        assert_eq!(
            reopened.python_setting().path.as_deref(),
            Some(link.as_path())
        );
    }

    fn write_interpreter(path: &Path) {
        fs::write(
            path,
            "#!/bin/sh
",
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
        }
    }

    #[test]
    fn python_setting_precedence_clearing_and_stale_paths() {
        let temp = tempfile::tempdir().unwrap();
        let data = temp.path().join("data");
        let captured = temp.path().join("captured.exe");
        let stored = temp.path().join("stored.exe");
        write_interpreter(&captured);
        write_interpreter(&stored);
        let state =
            AppState::new(data.clone(), data.join("plugins"), Some(captured.clone())).unwrap();
        let initial = state.python_setting();
        assert_eq!(initial.path.as_deref(), Some(captured.as_path()));
        assert_eq!(initial.source, Some(PythonSource::Environment));
        state
            .set_python(Some(stored.display().to_string()))
            .unwrap();
        let saved = state.python_setting();
        assert_eq!(saved.path.as_deref(), Some(stored.as_path()));
        assert_eq!(saved.source, Some(PythonSource::Stored));
        fs::remove_file(&stored).unwrap();
        let stale = state.python_setting();
        assert_eq!(stale.path.as_deref(), Some(stored.as_path()));
        assert_eq!(state.python_path(), None);
        state.set_python(None).unwrap();
        let fallback = state.python_setting();
        assert_eq!(fallback.path.as_deref(), Some(captured.as_path()));
        assert_eq!(fallback.source, Some(PythonSource::Environment));
        assert!(state.set_python(Some("python".into())).is_err());
        assert!(state
            .set_python(Some(temp.path().display().to_string()))
            .is_err());
        assert!(state
            .set_python(Some(temp.path().join("missing.exe").display().to_string()))
            .is_err());
        let roundtrip = temp.path().join("roundtrip.exe");
        write_interpreter(&roundtrip);
        let other = temp.path().join("other.exe");
        write_interpreter(&other);
        state
            .set_python(Some(roundtrip.display().to_string()))
            .unwrap();
        let reloaded = AppState::new(data.clone(), data.join("plugins"), Some(other)).unwrap();
        assert_eq!(
            reloaded.python_setting().path.as_deref(),
            Some(roundtrip.as_path())
        );
        assert_eq!(reloaded.python_setting().source, Some(PythonSource::Stored));
        let reopened = AppState::new(data.clone(), data.join("plugins"), Some(captured)).unwrap();
        assert_eq!(reopened.python_setting().source, Some(PythonSource::Stored));
    }
}
