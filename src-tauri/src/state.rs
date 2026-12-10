use std::collections::{BTreeMap, HashMap};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use heron_process::Containment;
use heron_store::Database;
use serde::{Deserialize, Serialize};

const RECENT_PROJECT_LIMIT: usize = 10;
const MAX_AGENT_ARGS: usize = 64;
const MAX_AGENT_ARG_CHARS: usize = 4096;
const MAX_AGENT_CONFIG_SELECTIONS: usize = 32;
const CONFIG_CORRUPT_PREFIX: &str = "config.json.corrupt-";
const PROJECT_LOCK_FILE: &str = ".heron.lock";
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

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
struct ProjectLockRecord {
    machine: String,
    pid: u32,
    started_at: u64,
}

struct ProjectLock {
    path: PathBuf,
    record: ProjectLockRecord,
}

impl ProjectLock {
    fn acquire(root: &Path) -> Result<Self, String> {
        let path = root.join(PROJECT_LOCK_FILE);
        let record = ProjectLockRecord {
            machine: machine_name(),
            pid: std::process::id(),
            started_at: unix_now(),
        };
        for attempt in 0..2 {
            match OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(mut file) => {
                    let bytes = serde_json::to_vec_pretty(&record)
                        .map_err(|error| format!("无法序列化项目锁: {error}"))?;
                    if let Err(error) = file.write_all(&bytes) {
                        let _ = fs::remove_file(&path);
                        return Err(format!("无法写入项目锁: {error}"));
                    }
                    return Ok(Self { path, record });
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                    let existing = read_lock(&path)?;
                    let stale =
                        existing.machine == record.machine && !process_is_running(existing.pid);
                    if !stale {
                        return Err(format!(
                            "项目已被锁定：机器 {}，进程 {}，开始于 {}。确认没有其他 Heron 在写该项目后再处理 {}",
                            existing.machine,
                            existing.pid,
                            existing.started_at,
                            display_path(&path)
                        ));
                    }
                    if attempt == 0 {
                        fs::remove_file(&path)
                            .map_err(|error| format!("无法清理失效的项目锁: {error}"))?;
                        continue;
                    }
                    return Err("项目锁在获取过程中被其他进程占用".to_string());
                }
                Err(error) => return Err(format!("无法创建项目锁: {error}")),
            }
        }
        unreachable!()
    }
}

impl Drop for ProjectLock {
    fn drop(&mut self) {
        let Ok(bytes) = fs::read(&self.path) else {
            return;
        };
        let Ok(existing) = serde_json::from_slice::<ProjectLockRecord>(&bytes) else {
            return;
        };
        if existing == self.record {
            let _ = fs::remove_file(&self.path);
        }
    }
}

fn read_lock(path: &Path) -> Result<ProjectLockRecord, String> {
    let bytes = fs::read(path).map_err(|error| format!("无法读取项目锁: {error}"))?;
    serde_json::from_slice(&bytes).map_err(|_| {
        format!(
            "项目锁文件 {} 无法解析；确认没有其他 Heron 在使用该项目后删除它",
            display_path(path)
        )
    })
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
    let pid = pid.to_string();
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .any(|line| line.split(',').any(|field| field.trim_matches('"') == pid))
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

#[cfg(all(not(windows), not(target_os = "linux")))]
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
    _lock: ProjectLock,
}

#[derive(Debug, Clone)]
pub(crate) struct ActiveProjectRun {
    pub run_id: String,
    pub root: PathBuf,
}

const CLOSE_CLEANUP_TIMEOUT: Duration = Duration::from_secs(15);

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

pub struct AppState {
    pub data_dir: PathBuf,
    pub plugins_root: PathBuf,
    pub config_path: PathBuf,
    config: Mutex<StoredConfig>,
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
    close: Mutex<ClosePhase>,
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
        config.python = match config.python.take() {
            Some(value) => Some(PathBuf::from(value)),
            None => python,
        }
        .filter(|path| path.is_file())
        .map(|path| path.display().to_string());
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
            close: Mutex::default(),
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
        true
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

    pub(crate) fn abort_close(&self) {
        *self.close_guard() = ClosePhase::Idle;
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
        // Let admitted work finish registering. Later starts see Closing,
        // so the worker can wait for cleanup without holding this mutex.
        drop(
            self.project_transition
                .lock()
                .map_err(|_| "project transition lock poisoned".to_string())?,
        );
        if cancel {
            self.cancel_all_and_wait(timeout)?;
        } else {
            self.release_settled_agent_cleanup();
            self.release_settled_catalog_probes();
            if self.runs_unsettled() {
                return Err("实验、Agent 或模型发现仍在运行，请等待结束或取消后再退出".to_string());
            }
        }
        let _transition = self
            .project_transition
            .lock()
            .map_err(|_| "project transition lock poisoned".to_string())?;
        self.release_project()?;
        *self.close_guard() = ClosePhase::Ready;
        Ok(())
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
        let mut guard = self
            .project
            .lock()
            .map_err(|_| "project lock poisoned".to_string())?;
        if guard.as_ref().is_some_and(|session| session.root == root) {
            drop(guard);
            let _ = self.record_recent(&root, name);
            return Ok(());
        }
        self.resolve_project_run_marker(&root)?;
        let lock = ProjectLock::acquire(&root)?;
        let previous = guard.replace(ProjectSession {
            root: root.clone(),
            _lock: lock,
        });
        drop(guard);
        drop(previous);
        let _ = self.record_recent(&root, name);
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
        drop(session);
        Ok(())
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

    pub fn python_path(&self) -> Option<PathBuf> {
        self.config
            .lock()
            .ok()
            .and_then(|config| config.python.clone())
            .map(PathBuf::from)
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
                if !path.is_file() {
                    return Err(format!("解释器路径不存在: {}", path.display()));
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
        let record: ProjectLockRecord =
            serde_json::from_slice(&fs::read(&lock_path).unwrap()).unwrap();
        assert_eq!(record.machine, machine_name());
        assert_eq!(record.pid, std::process::id());
        assert!(record.started_at > 0);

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
    fn refuses_foreign_and_malformed_locks() {
        let temp = tempfile::tempdir().unwrap();
        let project = project_dir(temp.path(), "project");
        let lock_path = project.join(PROJECT_LOCK_FILE);
        let foreign = ProjectLockRecord {
            machine: format!("{}-other", machine_name()),
            pid: 1,
            started_at: 1,
        };
        fs::write(&lock_path, serde_json::to_vec(&foreign).unwrap()).unwrap();
        let state = open_state(&temp.path().join("data"));
        let error = state.open_project(project.clone(), "Demo").unwrap_err();
        assert!(error.contains("项目已被锁定"));

        fs::write(&lock_path, "{").unwrap();
        assert!(state.open_project(project, "Demo").is_err());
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
        state.open_project(project, "Demo").unwrap();
        let record: ProjectLockRecord =
            serde_json::from_slice(&fs::read(&lock_path).unwrap()).unwrap();
        assert_eq!(record.pid, std::process::id());
        assert!(record.started_at > stale.started_at);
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
