//! Engram memory service discovery and lifecycle.
//!
//! Engram owns memory capture, storage, and retrieval. Heron only detects the
//! installed binary, reports the local daemon and Pi package, and offers an
//! explicit start, stop, and install action.

use std::io::{Read, Write};
use std::net::TcpStream;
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
    pub project: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct MemoryObservationView {
    pub id: u32,
    #[serde(rename = "type")]
    pub observation_type: String,
    pub title: String,
    pub content: String,
    pub project: String,
    pub scope: String,
    pub created_at: String,
}

pub fn status(project_root: Option<&Path>) -> MemoryStatusView {
    let binary = find_binary();
    let mut status = MemoryStatusView {
        binary: binary.as_ref().map(|path| path.display().to_string()),
        version: None,
        daemon: false,
        port: None,
        pi_package: None,
        pi_settings: None,
        project: None,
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
            if let (true, Some(port)) = (daemon.running, daemon.port) {
                status.project = project_root.and_then(|root| current_project(port, root));
            }
        }
        None => {
            status.error = Some("engram ps 执行失败".to_string());
        }
    }
    status.pi_package = find_pi_package();
    status.pi_settings = pi_settings_path().map(|path| path.display().to_string());
    status
}

pub fn start(project_root: Option<&Path>) -> Result<MemoryStatusView, String> {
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
        if status(project_root).daemon {
            return Ok(status(project_root));
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    Err("Engram 已启动，但本地服务在 10 秒内没有响应".to_string())
}

pub fn stop(project_root: Option<&Path>) -> Result<MemoryStatusView, String> {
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
        if !status(project_root).daemon {
            return Ok(status(project_root));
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

pub fn recent(
    project_root: Option<&Path>,
    limit: u32,
) -> Result<Vec<MemoryObservationView>, String> {
    let (project, port) = project_and_port(project_root)?;
    let Some(project) = project else {
        return Ok(Vec::new());
    };
    let path = format!(
        "/observations/recent?project={}&limit={}",
        encode(&project),
        limit.clamp(1, 100)
    );
    observations(http_json(port, &path)?)
}

pub fn search(
    project_root: Option<&Path>,
    query: &str,
    limit: u32,
) -> Result<Vec<MemoryObservationView>, String> {
    let query = query.trim();
    if query.is_empty() {
        return recent(project_root, limit);
    }
    let (project, port) = project_and_port(project_root)?;
    let Some(project) = project else {
        return Ok(Vec::new());
    };
    let path = format!(
        "/search?q={}&project={}&limit={}",
        encode(query),
        encode(&project),
        limit.clamp(1, 100)
    );
    observations(http_json(port, &path)?)
}

fn project_and_port(project_root: Option<&Path>) -> Result<(Option<String>, u16), String> {
    let status = status(project_root);
    if !status.daemon {
        return Err("记忆服务未运行；请先在设置中启动 Engram。".to_string());
    }
    let port = status
        .port
        .ok_or_else(|| "无法读取 Engram 服务端口".to_string())?;
    Ok((status.project, port))
}

fn observations(value: serde_json::Value) -> Result<Vec<MemoryObservationView>, String> {
    let items = value
        .as_array()
        .ok_or_else(|| "Engram 返回了非数组的记忆列表".to_string())?;
    Ok(items
        .iter()
        .filter_map(|item| {
            Some(MemoryObservationView {
                id: item.get("id")?.as_u64()? as u32,
                observation_type: item
                    .get("type")
                    .and_then(|value| value.as_str())
                    .unwrap_or("manual")
                    .to_string(),
                title: item
                    .get("title")
                    .and_then(|value| value.as_str())
                    .unwrap_or_default()
                    .to_string(),
                content: item
                    .get("content")
                    .and_then(|value| value.as_str())
                    .unwrap_or_default()
                    .to_string(),
                project: item
                    .get("project")
                    .and_then(|value| value.as_str())
                    .unwrap_or_default()
                    .to_string(),
                scope: item
                    .get("scope")
                    .and_then(|value| value.as_str())
                    .unwrap_or("project")
                    .to_string(),
                created_at: item
                    .get("created_at")
                    .and_then(|value| value.as_str())
                    .unwrap_or_default()
                    .to_string(),
            })
        })
        .collect())
}

fn current_project(port: u16, root: &Path) -> Option<String> {
    let path = format!(
        "/project/current?cwd={}",
        encode(&root.display().to_string())
    );
    http_json(port, &path)
        .ok()?
        .get("project")
        .and_then(|value| value.as_str())
        .filter(|value| !value.is_empty())
        .map(ToString::to_string)
}

fn http_json(port: u16, path: &str) -> Result<serde_json::Value, String> {
    let mut stream = TcpStream::connect(("127.0.0.1", port))
        .map_err(|error| format!("无法连接 Engram 服务: {error}"))?;
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .map_err(|error| error.to_string())?;
    stream
        .set_write_timeout(Some(Duration::from_secs(5)))
        .map_err(|error| error.to_string())?;
    let request = format!(
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAccept: application/json\r\nConnection: close\r\n\r\n"
    );
    stream
        .write_all(request.as_bytes())
        .map_err(|error| format!("无法请求 Engram 服务: {error}"))?;
    let mut response = Vec::new();
    stream
        .read_to_end(&mut response)
        .map_err(|error| format!("无法读取 Engram 响应: {error}"))?;
    let split = response
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .ok_or_else(|| "Engram 响应缺少头部".to_string())?;
    let head = String::from_utf8_lossy(&response[..split]).to_string();
    let status = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|value| value.parse::<u16>().ok())
        .ok_or_else(|| "Engram 响应状态行无效".to_string())?;
    let body = &response[split + 4..];
    let body = if head
        .to_ascii_lowercase()
        .contains("transfer-encoding: chunked")
    {
        decode_chunked(body)?
    } else {
        body.to_vec()
    };
    if status != 200 {
        return Err(format!(
            "Engram 返回 HTTP {status}: {}",
            String::from_utf8_lossy(&body).trim()
        ));
    }
    serde_json::from_slice(&body).map_err(|error| format!("Engram JSON 解析失败: {error}"))
}

fn decode_chunked(mut body: &[u8]) -> Result<Vec<u8>, String> {
    let mut output = Vec::new();
    loop {
        let line_end = body
            .windows(2)
            .position(|window| window == b"\r\n")
            .ok_or_else(|| "chunked 响应缺少长度".to_string())?;
        let size = usize::from_str_radix(
            String::from_utf8_lossy(&body[..line_end])
                .split(';')
                .next()
                .unwrap_or_default()
                .trim(),
            16,
        )
        .map_err(|_| "chunked 响应长度无效".to_string())?;
        body = &body[line_end + 2..];
        if size == 0 {
            break;
        }
        if body.len() < size + 2 {
            return Err("chunked 响应被截断".to_string());
        }
        output.extend_from_slice(&body[..size]);
        body = &body[size + 2..];
    }
    Ok(output)
}

fn encode(value: &str) -> String {
    let mut output = String::new();
    for byte in value.as_bytes() {
        let byte = *byte;
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            output.push(byte as char);
        } else {
            output.push_str(&format!("%{byte:02X}"));
        }
    }
    output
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
    fn parses_observations_and_encodes_query_values() {
        let value = serde_json::json!([
            {
                "id": 2,
                "type": "decision",
                "title": "Spike decision",
                "content": "SQLite plus FTS5",
                "project": "project",
                "scope": "project",
                "created_at": "2026-11-28 10:33:11"
            }
        ]);
        let items = observations(value).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, 2);
        assert_eq!(items[0].observation_type, "decision");
        assert_eq!(items[0].title, "Spike decision");
        assert_eq!(encode("a/b c"), "a%2Fb%20c");
        assert_eq!(
            decode_chunked(b"4\r\nWiki\r\n5\r\npedia\r\n0\r\n\r\n").unwrap(),
            b"Wikipedia"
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
