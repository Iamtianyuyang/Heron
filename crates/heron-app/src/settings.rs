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
const KEY_CODE_FONT_SIZE: &str = "codeFontSize";
const KEY_TOOL_STYLE: &str = "toolStyle";
const KEY_CUSTOM_TOOL_DIGEST: &str = "customToolDigest";
const DEFAULT_TOOL_STYLE: &str = "brass";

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

/// 设置页「代码字号」的手动选项；配置里缺失该键表示「自动」。
pub const CODE_FONT_SIZES: [u8; 7] = [11, 12, 13, 14, 16, 18, 20];

fn valid_code_font_size(value: u64) -> bool {
    CODE_FONT_SIZES.iter().any(|&size| u64::from(size) == value)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadedUiSettings {
    pub nav_font: u8,
    /// None = 自动，代码编辑器沿用对照分栏算出的字号。
    pub code_font: Option<u8>,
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

/// 只写代码字号键；None 表示「自动」，移除覆盖值。config.json 其他键原样保留。
pub fn save_code_font_size(data_dir: &Path, size: Option<u8>) -> Result<(), AppError> {
    let mut config = load_config(data_dir)?;
    if let Some(error) = config.corrupt_backup_error {
        return Err(AppError::Io(error));
    }
    match size {
        Some(size) => {
            if !CODE_FONT_SIZES.contains(&size) {
                return Err(AppError::Io(format!("不支持的代码字号：{size}")));
            }
            config
                .map
                .insert(KEY_CODE_FONT_SIZE.to_string(), Value::from(size));
        }
        None => {
            config.map.remove(KEY_CODE_FONT_SIZE);
        }
    }
    persist_config(data_dir, &config.map)
}

fn tool_style_key(index: usize) -> String {
    format!("{KEY_TOOL_STYLE}{index}")
}

fn custom_tool_digest_key(index: usize) -> String {
    format!("{KEY_CUSTOM_TOOL_DIGEST}{index}")
}

/// 当前工具皮肤键（brass / sage / titanium / custom / plain）与已安装自定义皮肤
/// 的内容摘要，按工具序号独立保存。摘要只描述受管目录里的文件，不代表文件仍然
/// 可用；调用方负责校验。该序号尚无记录时回退到旧的无序号键（只读，不再写）。
pub fn load_tool_style(
    data_dir: &Path,
    index: usize,
) -> Result<(String, Option<String>), AppError> {
    let loaded = load_config(data_dir)?;
    let style_key = tool_style_key(index);
    let style = loaded
        .map
        .get(&style_key)
        .or_else(|| loaded.map.get(KEY_TOOL_STYLE))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|style| !style.is_empty())
        .unwrap_or(DEFAULT_TOOL_STYLE)
        .to_owned();
    let digest_key = custom_tool_digest_key(index);
    let custom = loaded
        .map
        .get(&digest_key)
        .or_else(|| {
            if loaded.map.contains_key(&style_key) {
                None
            } else {
                loaded.map.get(KEY_CUSTOM_TOOL_DIGEST)
            }
        })
        .and_then(Value::as_str)
        .filter(|digest| !digest.is_empty())
        .map(str::to_owned);
    Ok((style, custom))
}

/// 只写该工具序号的 toolStyle{index} / customToolDigest{index}，config.json
/// 里的其他内容原样保留；旧的无序号键不再写入。
pub fn save_tool_style(
    data_dir: &Path,
    index: usize,
    style: &str,
    custom: Option<&str>,
) -> Result<(), AppError> {
    let mut loaded = load_config(data_dir)?;
    if let Some(error) = loaded.corrupt_backup_error {
        return Err(AppError::Io(format!("设置文件已损坏且无法备份: {error}")));
    }
    loaded.map.insert(
        tool_style_key(index),
        Value::String(style.trim().to_owned()),
    );
    match custom {
        Some(digest) => {
            loaded.map.insert(
                custom_tool_digest_key(index),
                Value::String(digest.to_owned()),
            );
        }
        None => {
            loaded.map.remove(&custom_tool_digest_key(index));
        }
    }
    persist_config(data_dir, &loaded.map)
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
        code_font: loaded
            .map
            .get(KEY_CODE_FONT_SIZE)
            .and_then(Value::as_u64)
            .filter(|value| valid_code_font_size(*value))
            .map(|value| value as u8),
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
    fn code_font_size_round_trips_independently_and_resets() {
        let dir = tempdir().unwrap();
        let path = dir.path();
        std::fs::write(
            path.join("config.json"),
            r#"{"python":"/usr/bin/python3","navFont":13}"#,
        )
        .unwrap();
        assert_eq!(load_ui_settings(path).unwrap().code_font, None);
        save_code_font_size(path, Some(16)).unwrap();
        let loaded = load_ui_settings(path).unwrap();
        assert_eq!(loaded.code_font, Some(16));
        assert_eq!(loaded.nav_font, 13);
        assert_eq!(
            load_config(path).unwrap().map["python"],
            Value::from("/usr/bin/python3")
        );
        // 无关键 / 非法值都按「自动」读回，不影响其他键。
        std::fs::write(path.join("config.json"), r#"{"codeFontSize":15}"#).unwrap();
        assert_eq!(load_ui_settings(path).unwrap().code_font, None);
        // 回到自动会移除覆盖键，而不是留下旧字号。
        save_code_font_size(path, Some(20)).unwrap();
        save_code_font_size(path, None).unwrap();
        assert_eq!(load_ui_settings(path).unwrap().code_font, None);
        assert!(load_config(path)
            .unwrap()
            .map
            .get(KEY_CODE_FONT_SIZE)
            .is_none());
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

#[cfg(test)]
mod tool_style_tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn defaults_to_brass_without_a_custom_digest() {
        let dir = tempdir().unwrap();
        for index in [0, 3] {
            assert_eq!(
                load_tool_style(dir.path(), index).unwrap(),
                ("brass".to_string(), None)
            );
        }
    }

    #[test]
    fn roundtrip_keeps_other_preferences() {
        let dir = tempdir().unwrap();
        std::fs::write(
            dir.path().join("config.json"),
            r#"{"navFont":13,"python":"/usr/bin/python3"}"#,
        )
        .unwrap();
        let digest = "a".repeat(64);
        save_tool_style(dir.path(), 0, "custom", Some(&digest)).unwrap();
        assert_eq!(
            load_tool_style(dir.path(), 0).unwrap(),
            ("custom".to_string(), Some(digest.clone()))
        );
        save_tool_style(dir.path(), 0, "sage", Some(&digest)).unwrap();
        assert_eq!(
            load_tool_style(dir.path(), 0).unwrap(),
            ("sage".to_string(), Some(digest))
        );
        save_tool_style(dir.path(), 0, "plain", None).unwrap();
        assert_eq!(
            load_tool_style(dir.path(), 0).unwrap(),
            ("plain".to_string(), None)
        );
        assert_eq!(load_ui_settings(dir.path()).unwrap().nav_font, 13);
        let raw: Value =
            serde_json::from_str(&std::fs::read_to_string(dir.path().join("config.json")).unwrap())
                .unwrap();
        assert_eq!(
            raw.get("python").and_then(Value::as_str),
            Some("/usr/bin/python3")
        );
        assert_eq!(raw.get("toolStyle0").and_then(Value::as_str), Some("plain"));
        assert!(raw.get("customToolDigest0").is_none());
        assert!(raw.get("toolStyle").is_none());
        assert!(raw.get("customToolDigest").is_none());
    }

    #[test]
    fn each_tool_index_keeps_its_own_style() {
        let dir = tempdir().unwrap();
        let digest = "b".repeat(64);
        save_tool_style(dir.path(), 0, "sage", None).unwrap();
        save_tool_style(dir.path(), 1, "titanium", None).unwrap();
        save_tool_style(dir.path(), 2, "custom", Some(&digest)).unwrap();
        assert_eq!(
            load_tool_style(dir.path(), 0).unwrap(),
            ("sage".to_string(), None)
        );
        assert_eq!(
            load_tool_style(dir.path(), 1).unwrap(),
            ("titanium".to_string(), None)
        );
        assert_eq!(
            load_tool_style(dir.path(), 2).unwrap(),
            ("custom".to_string(), Some(digest))
        );
        assert_eq!(
            load_tool_style(dir.path(), 3).unwrap(),
            ("brass".to_string(), None)
        );
        save_tool_style(dir.path(), 1, "plain", None).unwrap();
        assert_eq!(
            load_tool_style(dir.path(), 0).unwrap(),
            ("sage".to_string(), None)
        );
        assert_eq!(
            load_tool_style(dir.path(), 1).unwrap(),
            ("plain".to_string(), None)
        );
    }

    #[test]
    fn reads_legacy_unsuffixed_keys_without_writing_them_back() {
        let dir = tempdir().unwrap();
        let digest = "c".repeat(64);
        std::fs::write(
            dir.path().join("config.json"),
            format!(r#"{{"toolStyle":"sage","customToolDigest":"{digest}"}}"#),
        )
        .unwrap();
        assert_eq!(
            load_tool_style(dir.path(), 2).unwrap(),
            ("sage".to_string(), Some(digest.clone()))
        );
        save_tool_style(dir.path(), 2, "plain", None).unwrap();
        assert_eq!(
            load_tool_style(dir.path(), 2).unwrap(),
            ("plain".to_string(), None)
        );
        // 旧键只读：尚未单独保存过的序号仍回退到旧值。
        assert_eq!(
            load_tool_style(dir.path(), 1).unwrap(),
            ("sage".to_string(), Some(digest))
        );
        let raw: Value =
            serde_json::from_str(&std::fs::read_to_string(dir.path().join("config.json")).unwrap())
                .unwrap();
        assert_eq!(raw.get("toolStyle").and_then(Value::as_str), Some("sage"));
        assert_eq!(raw.get("toolStyle2").and_then(Value::as_str), Some("plain"));
    }

    #[test]
    fn wrong_types_fall_back_without_panicking() {
        let dir = tempdir().unwrap();
        std::fs::write(
            dir.path().join("config.json"),
            r#"{"toolStyle0":7,"customToolDigest0":3}"#,
        )
        .unwrap();
        assert_eq!(
            load_tool_style(dir.path(), 0).unwrap(),
            ("brass".to_string(), None)
        );
    }
}
