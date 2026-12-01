use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use heron_store::Database;
use serde::{Deserialize, Serialize};

const RECENT_PROJECT_LIMIT: usize = 10;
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
    mark_project_run_with(data_dir, root, run_id, |file| {
        file.write_all(run_id.as_bytes())
            .and_then(|_| file.sync_all())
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
    if stored != run_id {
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

fn sync_directory(directory: &Path) -> Result<(), String> {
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
    pub(crate) agent_permissions: Arc<Mutex<Option<heron_agent::PermissionBroker>>>,
    pub(crate) network: Arc<Mutex<Option<heron_network::NetworkService>>>,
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
        let mut config = std::fs::read_to_string(&config_path)
            .ok()
            .and_then(|text| serde_json::from_str::<StoredConfig>(&text).ok())
            .unwrap_or_default();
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
                removed
            } else if run_marker_paths(&data_dir, root)
                .map(|paths| paths.pending.is_file())
                .unwrap_or(false)
            {
                Ok(())
            } else {
                mark_project_run(&data_dir, root, &run_id)
            };
            match result {
                Ok(()) => {
                    if let Err(error) = db.interrupt_project_run(&run_id) {
                        eprintln!("project run {run_id}: 无法标记为 interrupted: {error}");
                    }
                }
                Err(error) => {
                    eprintln!(
                        "project run {run_id}: 清理状态无法确认，保留为 running 并阻断该项目: {error}"
                    );
                }
            }
        }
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
            agent_permissions: Arc::new(Mutex::new(None)),
            network: Arc::new(Mutex::new(None)),
        })
    }

    pub fn has_active_runs(&self) -> bool {
        self.cancel
            .lock()
            .map(|registry| !registry.is_empty())
            .unwrap_or(false)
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

    pub fn cancel_all_and_wait(&self, timeout: std::time::Duration) {
        let Ok(_transition) = self.project_transition.lock() else {
            return;
        };
        if let Ok(registry) = self.cancel.lock() {
            for flag in registry.values() {
                flag.store(true, std::sync::atomic::Ordering::Relaxed);
            }
        }
        let deadline = std::time::Instant::now() + timeout;
        loop {
            let project_active = self
                .project_run
                .lock()
                .map(|active| active.is_some())
                .unwrap_or(true);
            if !self.has_active_runs() && !project_active {
                break;
            }
            if std::time::Instant::now() >= deadline {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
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
        let run_id = text.trim();
        if run_id.is_empty() {
            return Err(format!(
                "运行清理标记 {} 无法解析",
                display_path(&paths.pending)
            ));
        }
        let receipt = cleaned_receipt(&self.data_dir, root).as_deref() == Some(run_id);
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
        if self
            .project_run
            .lock()
            .map(|active| active.is_some())
            .unwrap_or(true)
        {
            return Err("项目实验正在运行，完成或取消后才能关闭项目".to_string());
        }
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

    pub fn agent_config(&self) -> (Option<PathBuf>, Vec<String>) {
        self.config
            .lock()
            .map(|config| {
                (
                    config.agent_program.clone().map(PathBuf::from),
                    config.agent_args.clone(),
                )
            })
            .unwrap_or((None, Vec::new()))
    }

    pub fn agent_runtime(&self) -> String {
        self.config
            .lock()
            .ok()
            .and_then(|config| config.agent_runtime.clone())
            .unwrap_or_else(|| "acp".to_string())
    }

    pub fn agent_model(&self) -> Option<String> {
        self.config
            .lock()
            .ok()
            .and_then(|config| config.agent_model.clone())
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
        self.update_config(|config| config.agent_runtime = Some(runtime))
    }

    pub fn set_agent(
        &self,
        program: Option<String>,
        args: Vec<String>,
        model: Option<String>,
    ) -> Result<(), String> {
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
        let model = match model {
            Some(value) if !value.trim().is_empty() => {
                let value = value.trim().to_string();
                if value.chars().count() > 200 || value.chars().any(char::is_control) {
                    return Err("Agent 模型名称无效".to_string());
                }
                Some(value)
            }
            _ => None,
        };
        let program = path.map(|path| path.display().to_string());
        self.update_config(|config| {
            config.agent_program = program;
            config.agent_args = args;
            config.agent_model = model;
        })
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
        std::fs::write(
            &self.config_path,
            serde_json::to_vec_pretty(&next).map_err(|error| error.to_string())?,
        )
        .map_err(|error| error.to_string())?;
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
}
