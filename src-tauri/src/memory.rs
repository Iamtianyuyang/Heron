//! Engram memory service discovery and lifecycle.
//!
//! Engram owns memory capture, storage, and retrieval. Heron only detects the
//! installed binary, reports the local daemon and Pi package, and offers an
//! explicit start, stop, and install action.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use serde::Serialize;

#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct MemoryStatusView {
    pub binary: Option<String>,
    pub version: Option<String>,
    pub daemon: bool,
    pub port: Option<u16>,
    pub pi_package: Option<String>,
    pub pi_settings: Option<String>,
    pub error: Option<String>,
}

pub fn status() -> MemoryStatusView {
    let binary = find_binary();
    let mut status = MemoryStatusView {
        binary: binary.as_ref().map(|path| path.display().to_string()),
        version: None,
        daemon: false,
        port: None,
        pi_package: None,
        pi_settings: None,
        error: None,
    };
    let Some(binary) = binary else {
        status.error = Some(
            "未找到 engram。安装 Engram 3.7.x，或设置 HERON_ENGRAM_BIN 指向可执行文件。"
                .to_string(),
        );
        status.pi_package = find_pi_package();
        status.pi_settings = pi_settings_path().map(|path| path.display().to_string());
        return status;
    };
    status.version = command_text(&binary, &["--version"]);
    match command_text(&binary, &["ps"]) {
        Some(output) => {
            let daemon = parse_ps(&output);
            status.daemon = daemon.running;
            status.port = daemon.port;
        }
        None => {
            status.error = Some("engram ps 执行失败".to_string());
        }
    }
    status.pi_package = find_pi_package();
    status.pi_settings = pi_settings_path().map(|path| path.display().to_string());
    status
}

pub fn start() -> Result<MemoryStatusView, String> {
    let binary = require_binary()?;
    let output = engram_command(&binary)
        .args(["run", "-d"])
        .output()
        .map_err(|error| format!("无法启动 Engram: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "Engram 启动失败: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if status().daemon {
            return Ok(status());
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    Err("Engram 已启动，但本地服务在 10 秒内没有响应".to_string())
}

pub fn stop() -> Result<MemoryStatusView, String> {
    let binary = require_binary()?;
    let output = engram_command(&binary)
        .arg("stop")
        .output()
        .map_err(|error| format!("无法停止 Engram: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "Engram 停止失败: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if !status().daemon {
            return Ok(status());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err("Engram 已停止，但本地服务在 5 秒内仍在响应".to_string())
}

/// Install the official Pi package through Engram's own setup command.
/// This writes Pi's user settings and skills; callers must present it as an
/// explicit user action.
pub fn install_pi() -> Result<String, String> {
    let binary = require_binary()?;
    let mut command = engram_command(&binary);
    command.args(["setup", "pi"]);
    if let Some(parent) = binary.parent() {
        let mut paths: Vec<PathBuf> = vec![parent.to_path_buf()];
        if let Some(path) = std::env::var_os("PATH") {
            paths.extend(std::env::split_paths(&path));
        }
        command.env(
            "PATH",
            std::env::join_paths(paths).map_err(|error| error.to_string())?,
        );
    }
    let output = command
        .output()
        .map_err(|error| format!("无法运行 engram setup pi: {error}"))?;
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    if !output.status.success() {
        return Err(if stderr.is_empty() {
            format!("engram setup pi 失败（退出码 {:?}）", output.status.code())
        } else {
            format!("engram setup pi 失败: {stderr}")
        });
    }
    Ok(if stdout.is_empty() { stderr } else { stdout })
}

fn require_binary() -> Result<PathBuf, String> {
    find_binary().ok_or_else(|| {
        "未找到 engram。安装 Engram 3.7.x，或设置 HERON_ENGRAM_BIN 指向可执行文件。".to_string()
    })
}

fn find_binary() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("HERON_ENGRAM_BIN") {
        let path = PathBuf::from(path);
        if path.is_file() {
            return Some(path);
        }
    }
    let name = format!("engram{}", std::env::consts::EXE_SUFFIX);
    if let Some(path) = std::env::var_os("PATH") {
        for directory in std::env::split_paths(&path) {
            let candidate = directory.join(&name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)?;
    let candidate = home.join(".local").join("bin").join(&name);
    candidate.is_file().then_some(candidate)
}

fn engram_command(binary: &Path) -> Command {
    let mut command = Command::new(binary);
    // Update checks add seconds of network latency and can fail offline.
    command.env("ENGRAM_NO_UPDATE_CHECK", "1");
    command
}

fn command_text(binary: &Path, args: &[&str]) -> Option<String> {
    let output = engram_command(binary).args(args).output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if text.is_empty() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        (!stderr.is_empty()).then_some(stderr)
    } else {
        Some(text)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DaemonStatus {
    running: bool,
    port: Option<u16>,
}

fn parse_ps(output: &str) -> DaemonStatus {
    for line in output.lines() {
        let line = line.trim();
        if !line.starts_with("running") {
            continue;
        }
        let port = line
            .split("on port ")
            .nth(1)
            .and_then(|value| value.split_whitespace().next())
            .and_then(|value| value.parse().ok());
        return DaemonStatus {
            running: true,
            port,
        };
    }
    DaemonStatus {
        running: false,
        port: None,
    }
}

fn pi_settings_path() -> Option<PathBuf> {
    if let Some(directory) = std::env::var_os("PI_CODING_AGENT_DIR") {
        return Some(PathBuf::from(directory).join("settings.json"));
    }
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(|home| {
            PathBuf::from(home)
                .join(".pi")
                .join("agent")
                .join("settings.json")
        })
}

fn find_pi_package() -> Option<String> {
    let settings = pi_settings_path()?;
    find_pi_package_in(&settings)
}

fn find_pi_package_in(settings: &Path) -> Option<String> {
    let bytes = std::fs::read(settings).ok()?;
    let value: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    value
        .get("packages")?
        .as_array()?
        .iter()
        .filter_map(|item| item.as_str())
        .find(|item| item.starts_with("npm:gentle-engram"))
        .map(ToString::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_running_and_stopped_daemon_output() {
        assert_eq!(
            parse_ps("running (pid 42) on port 7437\nVersions: server 3.7.2"),
            DaemonStatus {
                running: true,
                port: Some(7437)
            }
        );
        assert_eq!(
            parse_ps("not running\nengram: daemon is not running"),
            DaemonStatus {
                running: false,
                port: None
            }
        );
    }

    #[test]
    fn finds_the_pi_package_spec() {
        let temp = tempfile::tempdir().unwrap();
        let settings = temp.path().join("settings.json");
        std::fs::write(
            &settings,
            r#"{"packages":["npm:other","npm:gentle-engram@0.8.0"]}"#,
        )
        .unwrap();
        assert_eq!(
            find_pi_package_in(&settings).as_deref(),
            Some("npm:gentle-engram@0.8.0")
        );
        std::fs::write(&settings, r#"{"packages":["npm:other"]}"#).unwrap();
        assert_eq!(find_pi_package_in(&settings), None);
    }
}
