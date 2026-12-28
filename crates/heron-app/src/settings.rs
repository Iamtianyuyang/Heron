use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value};

use crate::error::AppError;

const CONFIG_FILE: &str = "config.json";
const CONFIG_CORRUPT_PREFIX: &str = "config.json.corrupt-";

static NEXT_TEMP_FILE: AtomicU64 = AtomicU64::new(1);

struct LoadedConfig {
    map: Map<String, Value>,
    corrupt_backup_error: Option<String>,
    damaged: bool,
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
                damaged: false,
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
            damaged: false,
        }),
        Ok(_) | Err(_) => {
            let corrupt_backup_error = backup_corrupt_config(&path).err();
            Ok(LoadedConfig {
                map: Map::new(),
                corrupt_backup_error,
                damaged: true,
            })
        }
    }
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

// ---------------------------------------------------------------------------
// 应用级界面设置（P5 设置页的最小集）
//
// 落点：继续用 data_dir 下的 config.json（应用级、未开项目也能读写、切项目不丢），
// 布局和设置页分别写自己的键。不要另建配置文件或写入按项目隔离的 workspace yaml /
// ReadingPreferences 偏好表（那里写读都需要项目会话，窗口创建时读不到）。
// ---------------------------------------------------------------------------

const KEY_REDUCE_MOTION: &str = "reduce_motion";
const KEY_MCP_CONNECTION_ALLOWED: &str = "mcp_connection_allowed";
const KEY_TITLE_BAR_STYLE: &str = "title_bar_style";
const KEY_READING_SIDEBAR: &str = "reading_sidebar_open";

/// 窗口标题栏样式。默认 Custom（不显示系统标题栏、由自绘窗口条负责拖/缩放/关闭）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TitleBarStyle {
    #[default]
    Custom,
    System,
}

impl TitleBarStyle {
    pub fn as_str(self) -> &'static str {
        match self {
            TitleBarStyle::Custom => "custom",
            TitleBarStyle::System => "system",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "custom" => Some(TitleBarStyle::Custom),
            "system" => Some(TitleBarStyle::System),
            _ => None,
        }
    }
}

/// 界面设置三件。读侧容错：字段缺失/类型不对都退回默认值，不 panic。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UiSettings {
    /// None = 用户从未手动改过，跟随系统「减少动效」设置。
    /// Some(v) = 显式偏好，启动时必须 set_reduce_motion(v)（含 false）。
    pub reduce_motion: Option<bool>,
    /// MCP 外部连接总闸，默认允许。
    pub mcp_connection_allowed: bool,
    pub title_bar_style: TitleBarStyle,
}

impl Default for UiSettings {
    fn default() -> Self {
        Self {
            reduce_motion: None,
            mcp_connection_allowed: true,
            title_bar_style: TitleBarStyle::Custom,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadedUiSettings {
    pub nav_font: u8,
    pub settings: UiSettings,
    /// Only the explicit docked layout is remembered. Compact drawers never write this.
    pub reading_sidebar_open: Option<bool>,
    /// config.json 存在但解析失败（已备份成 config.json.corrupt-*），本次按默认值显示。
    pub damaged: bool,
}

pub fn save_nav_font(data_dir: &Path, size: u8) -> Result<(), AppError> {
    let mut config = load_config(data_dir)?;
    if let Some(error) = config.corrupt_backup_error {
        return Err(AppError::Io(error));
    }
    config
        .map
        .insert("navFont".into(), Value::from(size.clamp(11, 14)));
    persist_config(data_dir, &config.map)
}

pub fn load_ui_settings(data_dir: &Path) -> Result<LoadedUiSettings, AppError> {
    let loaded = load_config(data_dir)?;
    let mut settings = UiSettings::default();
    if let Some(value) = loaded.map.get(KEY_REDUCE_MOTION).and_then(Value::as_bool) {
        settings.reduce_motion = Some(value);
    }
    if let Some(value) = loaded
        .map
        .get(KEY_MCP_CONNECTION_ALLOWED)
        .and_then(Value::as_bool)
    {
        settings.mcp_connection_allowed = value;
    }
    if let Some(style) = loaded
        .map
        .get(KEY_TITLE_BAR_STYLE)
        .and_then(Value::as_str)
        .and_then(TitleBarStyle::parse)
    {
        settings.title_bar_style = style;
    }
    Ok(LoadedUiSettings {
        nav_font: loaded
            .map
            .get("navFont")
            .and_then(Value::as_u64)
            .filter(|v| (11..=14).contains(v))
            .unwrap_or(12) as u8,
        settings,
        reading_sidebar_open: loaded.map.get(KEY_READING_SIDEBAR).and_then(Value::as_bool),
        damaged: loaded.damaged,
    })
}

/// A layout toggle must not write back stale connection or accessibility settings.
pub fn save_reading_sidebar(data_dir: &Path, open: bool) -> Result<(), AppError> {
    let mut loaded = load_config(data_dir)?;
    if let Some(error) = loaded.corrupt_backup_error {
        return Err(AppError::Io(format!("设置文件已损坏且无法备份: {error}")));
    }
    loaded
        .map
        .insert(KEY_READING_SIDEBAR.to_owned(), Value::Bool(open));
    persist_config(data_dir, &loaded.map)
}

/// 只写这三个键，config.json 里的其他内容原样保留。
pub fn save_ui_settings(data_dir: &Path, settings: &UiSettings) -> Result<(), AppError> {
    let mut loaded = load_config(data_dir)?;
    if let Some(error) = loaded.corrupt_backup_error {
        return Err(AppError::Io(format!("设置文件已损坏且无法备份: {error}")));
    }
    match settings.reduce_motion {
        Some(value) => {
            loaded
                .map
                .insert(KEY_REDUCE_MOTION.to_string(), Value::Bool(value));
        }
        None => {
            loaded.map.remove(KEY_REDUCE_MOTION);
        }
    }
    loaded.map.insert(
        KEY_MCP_CONNECTION_ALLOWED.to_string(),
        Value::Bool(settings.mcp_connection_allowed),
    );
    loaded.map.insert(
        KEY_TITLE_BAR_STYLE.to_string(),
        Value::String(settings.title_bar_style.as_str().to_string()),
    );
    persist_config(data_dir, &loaded.map)
}

#[cfg(test)]
mod ui_settings_tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn defaults_when_file_missing() {
        let dir = tempdir().unwrap();
        let loaded = load_ui_settings(dir.path()).unwrap();
        assert_eq!(loaded.settings, UiSettings::default());
        assert!(!loaded.damaged);
        assert_eq!(loaded.settings.reduce_motion, None);
        assert!(loaded.settings.mcp_connection_allowed);
        assert_eq!(loaded.settings.title_bar_style, TitleBarStyle::Custom);
    }

    #[test]
    fn navigation_size_round_trips_independently() {
        let dir = tempdir().unwrap();
        let path = dir.path();
        assert_eq!(load_ui_settings(path).unwrap().nav_font, 12);
        save_nav_font(path, 14).unwrap();
        save_reading_sidebar(path, false).unwrap();
        save_ui_settings(path, &UiSettings::default()).unwrap();
        assert_eq!(load_ui_settings(path).unwrap().nav_font, 14);
        save_nav_font(path, 11).unwrap();
        assert_eq!(
            load_ui_settings(path).unwrap().reading_sidebar_open,
            Some(false)
        );
    }

    #[test]
    fn reading_sidebar_is_independent_of_other_ui_settings() {
        let dir = tempdir().unwrap();
        let path = dir.path();
        assert_eq!(load_ui_settings(path).unwrap().reading_sidebar_open, None);
        std::fs::write(
            path.join("config.json"),
            r#"{"reading_sidebar_open":"invalid","mcp_connection_allowed":false,"unrelated":123}"#,
        )
        .unwrap();
        assert_eq!(load_ui_settings(path).unwrap().reading_sidebar_open, None);
        save_reading_sidebar(path, false).unwrap();
        let saved = load_ui_settings(path).unwrap();
        assert_eq!(saved.reading_sidebar_open, Some(false));
        assert!(!saved.settings.mcp_connection_allowed);
        save_ui_settings(path, &saved.settings).unwrap();
        assert_eq!(
            load_ui_settings(path).unwrap().reading_sidebar_open,
            Some(false)
        );
        save_reading_sidebar(path, true).unwrap();
        assert_eq!(
            load_ui_settings(path).unwrap().reading_sidebar_open,
            Some(true)
        );
        assert_eq!(load_config(path).unwrap().map["unrelated"], 123);
    }

    #[test]
    fn empty_object_reads_as_defaults() {
        let dir = tempdir().unwrap();
        std::fs::write(dir.path().join("config.json"), "{}").unwrap();
        let loaded = load_ui_settings(dir.path()).unwrap();
        assert_eq!(loaded.settings, UiSettings::default());
        assert!(!loaded.damaged);
    }

    #[test]
    fn roundtrip_keeps_other_keys() {
        let dir = tempdir().unwrap();
        std::fs::write(
            dir.path().join("config.json"),
            r#"{"python":"/usr/bin/python3"}"#,
        )
        .unwrap();
        let settings = UiSettings {
            reduce_motion: Some(true),
            mcp_connection_allowed: false,
            title_bar_style: TitleBarStyle::System,
        };
        save_ui_settings(dir.path(), &settings).unwrap();
        let loaded = load_ui_settings(dir.path()).unwrap();
        assert_eq!(loaded.settings, settings);
        let raw: Value =
            serde_json::from_str(&std::fs::read_to_string(dir.path().join("config.json")).unwrap())
                .unwrap();
        assert_eq!(
            raw.get("python").and_then(Value::as_str),
            Some("/usr/bin/python3")
        );
        assert_eq!(
            raw.get("reduce_motion").and_then(Value::as_bool),
            Some(true)
        );
        assert_eq!(
            raw.get("title_bar_style").and_then(Value::as_str),
            Some("system")
        );
    }

    #[test]
    fn corrupt_file_falls_back_to_defaults_without_panic() {
        let dir = tempdir().unwrap();
        std::fs::write(dir.path().join("config.json"), "{ not json").unwrap();
        let loaded = load_ui_settings(dir.path()).unwrap();
        assert_eq!(loaded.settings, UiSettings::default());
        assert!(loaded.damaged);
        // 随后的保存直接覆盖坏文件，读取恢复正常。
        save_ui_settings(dir.path(), &UiSettings::default()).unwrap();
        let reloaded = load_ui_settings(dir.path()).unwrap();
        assert!(!reloaded.damaged);
        assert_eq!(reloaded.settings, UiSettings::default());
    }

    #[test]
    fn wrong_field_types_fall_back_per_field() {
        let dir = tempdir().unwrap();
        std::fs::write(
            dir.path().join("config.json"),
            r#"{"reduce_motion":"yes","mcp_connection_allowed":3,"title_bar_style":7}"#,
        )
        .unwrap();
        let loaded = load_ui_settings(dir.path()).unwrap();
        assert_eq!(loaded.settings.reduce_motion, None);
        assert!(loaded.settings.mcp_connection_allowed);
        assert_eq!(loaded.settings.title_bar_style, TitleBarStyle::Custom);
    }

    #[test]
    fn save_fails_when_data_dir_unusable() {
        let dir = tempdir().unwrap();
        let blocker = dir.path().join("blocked");
        std::fs::write(&blocker, "not a directory").unwrap();
        let settings = UiSettings {
            reduce_motion: Some(true),
            ..UiSettings::default()
        };
        assert!(save_ui_settings(&blocker, &settings).is_err());
    }

    #[test]
    fn title_bar_style_parses_only_known_values() {
        assert_eq!(
            TitleBarStyle::parse(" System "),
            Some(TitleBarStyle::System)
        );
        assert_eq!(TitleBarStyle::parse("CUSTOM"), Some(TitleBarStyle::Custom));
        assert_eq!(TitleBarStyle::parse("native"), None);
    }
}
