use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use heron_store::Database;
use serde::{Deserialize, Serialize};

#[derive(Debug, Default, Serialize, Deserialize)]
struct StoredConfig {
    #[serde(default)]
    python: Option<String>,
    #[serde(default)]
    agent_program: Option<String>,
    #[serde(default)]
    agent_args: Vec<String>,
}

pub struct AppState {
    pub data_dir: PathBuf,
    pub plugins_root: PathBuf,
    pub config_path: PathBuf,
    project: Mutex<Option<PathBuf>>,
    python: Mutex<Option<PathBuf>>,
    agent: Mutex<(Option<PathBuf>, Vec<String>)>,
    pub db: Database,
    pub(crate) gate: Arc<Mutex<()>>,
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
        let stored = std::fs::read_to_string(&config_path)
            .ok()
            .and_then(|text| serde_json::from_str::<StoredConfig>(&text).ok())
            .unwrap_or_default();
        let python = stored
            .python
            .map(PathBuf::from)
            .or(python)
            .filter(|path| path.is_file());
        let agent_program = stored
            .agent_program
            .map(PathBuf::from)
            .filter(|path| path.is_file());
        let db = Database::open(data_dir.join("heron.db"))?;
        db.interrupt_active()?;
        Ok(Self {
            data_dir,
            plugins_root,
            config_path,
            project: Mutex::new(None),
            python: Mutex::new(python),
            agent: Mutex::new((agent_program, stored.agent_args)),
            db,
            gate: Arc::new(Mutex::new(())),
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

    pub fn project_root(&self) -> Option<PathBuf> {
        self.project.lock().ok().and_then(|guard| guard.clone())
    }

    pub fn set_project(&self, root: Option<PathBuf>) -> Result<(), String> {
        *self
            .project
            .lock()
            .map_err(|_| "project lock poisoned".to_string())? = root;
        Ok(())
    }

    pub fn python_path(&self) -> Option<PathBuf> {
        self.python.lock().ok().and_then(|guard| guard.clone())
    }

    pub fn agent_config(&self) -> (Option<PathBuf>, Vec<String>) {
        self.agent
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or((None, Vec::new()))
    }

    pub fn set_agent(&self, program: Option<String>, args: Vec<String>) -> Result<(), String> {
        let path = match program {
            Some(value) if !value.trim().is_empty() => {
                let path = PathBuf::from(value.trim());
                if !path.is_file() {
                    return Err(format!("Agent 程序不存在: {}", path.display()));
                }
                if path.extension().and_then(|value| value.to_str()) == Some("cmd") {
                    return Err(
                        "请选择可执行文件（如 node.exe），并通过参数指向 CLI 入口".to_string()
                    );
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
        let stored = StoredConfig {
            python: self.python_path().map(|path| path.display().to_string()),
            agent_program: path.as_ref().map(|path| path.display().to_string()),
            agent_args: args.clone(),
        };
        std::fs::write(
            &self.config_path,
            serde_json::to_vec_pretty(&stored).map_err(|error| error.to_string())?,
        )
        .map_err(|error| error.to_string())?;
        *self
            .agent
            .lock()
            .map_err(|_| "settings lock poisoned".to_string())? = (path, args);
        Ok(())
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
        let (agent_program, agent_args) = self.agent_config();
        let stored = StoredConfig {
            python: path.as_ref().map(|path| path.display().to_string()),
            agent_program: agent_program.map(|value| value.display().to_string()),
            agent_args,
        };
        std::fs::write(
            &self.config_path,
            serde_json::to_vec_pretty(&stored).map_err(|error| error.to_string())?,
        )
        .map_err(|error| error.to_string())?;
        *self
            .python
            .lock()
            .map_err(|_| "settings lock poisoned".to_string())? = path;
        Ok(())
    }
}
