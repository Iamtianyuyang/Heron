use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use heron_exec::{find_python_on_path, PythonSetting, PythonSource};
use serde_json::{Map, Value};

use crate::error::AppError;

const CONFIG_FILE: &str = "config.json";
const CONFIG_CORRUPT_PREFIX: &str = "config.json.corrupt-";

static NEXT_TEMP_FILE: AtomicU64 = AtomicU64::new(1);

struct LoadedConfig {
    map: Map<String, Value>,
    corrupt_backup_error: Option<String>,
}

fn config_path(data_dir: &Path) -> PathBuf {
    data_dir.join(CONFIG_FILE)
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
    Err("无法选择设置备份文件名".to_string())
}

fn load_config(data_dir: &Path) -> Result<LoadedConfig, AppError> {
    let path = config_path(data_dir);
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(LoadedConfig {
                map: Map::new(),
                corrupt_backup_error: None,
            });
        }
        Err(error) => {
            return Err(AppError::Io(format!(
                "无法读取设置文件 {}: {error}",
                path.display()
            )));
        }
    };
    match serde_json::from_str::<Value>(&text) {
        Ok(Value::Object(map)) => Ok(LoadedConfig {
            map,
            corrupt_backup_error: None,
        }),
        Ok(_) | Err(_) => {
            let corrupt_backup_error = backup_corrupt_config(&path).err();
            Ok(LoadedConfig {
                map: Map::new(),
                corrupt_backup_error,
            })
        }
    }
}

fn stored_python_value(data_dir: &Path) -> Result<Option<String>, AppError> {
    let loaded = load_config(data_dir)?;
    Ok(loaded
        .map
        .get("python")
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .map(str::to_string))
}

pub fn stored_python_path(data_dir: &Path) -> Result<Option<PathBuf>, AppError> {
    Ok(stored_python_value(data_dir)?.map(PathBuf::from))
}

pub fn python_setting(data_dir: &Path) -> Result<PythonSetting, AppError> {
    if let Some(raw) = stored_python_value(data_dir)? {
        return Ok(PythonSetting {
            path: Some(PathBuf::from(raw)),
            source: Some(PythonSource::Stored),
        });
    }
    Ok(match find_python_on_path() {
        Some(path) => PythonSetting {
            path: Some(path),
            source: Some(PythonSource::Environment),
        },
        None => PythonSetting::default(),
    })
}

fn validate_python_path(python: &Path) -> Result<String, AppError> {
    let raw = python.to_string_lossy();
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(AppError::Validation("解释器路径不能为空".to_string()));
    }
    if !python.is_absolute() {
        return Err(AppError::Validation("解释器路径必须是绝对路径".to_string()));
    }
    let metadata = fs::metadata(python)
        .map_err(|_| AppError::Validation(format!("解释器路径不存在: {}", python.display())))?;
    if !metadata.is_file() {
        return Err(AppError::Validation(format!(
            "解释器路径不是文件: {}",
            python.display()
        )));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o111 == 0 {
            return Err(AppError::Validation("解释器文件不可执行".to_string()));
        }
    }
    Ok(raw.into_owned())
}

fn unique_temp_path(data_dir: &Path) -> Result<PathBuf, AppError> {
    let pid = std::process::id();
    for _ in 0..1000 {
        let sequence = NEXT_TEMP_FILE.fetch_add(1, Ordering::Relaxed);
        let candidate = data_dir.join(format!(".config.json.tmp-{pid}-{sequence}"));
        if !candidate.exists() {
            return Ok(candidate);
        }
    }
    Err(AppError::Io("无法创建唯一的设置临时文件".to_string()))
}

fn persist_config(data_dir: &Path, map: &Map<String, Value>) -> Result<(), AppError> {
    fs::create_dir_all(data_dir).map_err(|error| {
        AppError::Io(format!("无法创建设置目录 {}: {error}", data_dir.display()))
    })?;
    let contents = serde_json::to_vec_pretty(&Value::Object(map.clone()))
        .map_err(|error| AppError::Io(error.to_string()))?;
    let temp_path = unique_temp_path(data_dir)?;
    let write_result = (|| -> Result<(), std::io::Error> {
        let mut file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&temp_path)?;
        file.write_all(&contents)?;
        file.sync_all()?;
        Ok(())
    })();
    if let Err(error) = write_result {
        let _ = fs::remove_file(&temp_path);
        return Err(AppError::Io(format!("无法写入设置临时文件: {error}")));
    }
    if let Err(error) = fs::rename(&temp_path, config_path(data_dir)) {
        let _ = fs::remove_file(&temp_path);
        return Err(AppError::Io(format!("无法保存设置文件: {error}")));
    }
    Ok(())
}

pub fn set_python_interpreter(data_dir: &Path, python: Option<&Path>) -> Result<(), AppError> {
    let stored = match python {
        Some(path) if path.as_os_str().is_empty() => None,
        Some(path) => Some(validate_python_path(path)?),
        None => None,
    };
    let mut loaded = load_config(data_dir)?;
    if let Some(error) = loaded.corrupt_backup_error {
        return Err(AppError::Io(format!("设置文件已损坏且无法备份: {error}")));
    }
    match stored {
        Some(path) => {
            loaded.map.insert("python".to_string(), Value::String(path));
        }
        None => {
            loaded.map.remove("python");
        }
    }
    persist_config(data_dir, &loaded.map)
}
