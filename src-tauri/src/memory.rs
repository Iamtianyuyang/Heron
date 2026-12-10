//! Engram memory service discovery and lifecycle.
//!
//! Engram owns memory capture, storage, and retrieval. Heron only detects the
//! installed binary, reports the local daemon and Pi package, and offers an
//! explicit start, stop, and install action.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use serde::Serialize;

/// How long `engram --version` and `engram ps` may take before the status
/// read gives up.
const STATUS_TIMEOUT: Duration = Duration::from_secs(10);
/// How long `engram run -d` and `engram stop` may take.
const LIFECYCLE_TIMEOUT: Duration = Duration::from_secs(30);
/// `engram setup pi` runs npm and may be slow.
const SETUP_TIMEOUT: Duration = Duration::from_secs(120);
/// Bound for reaping a child that was killed after its deadline or a wait
/// error. A child stuck in uninterruptible sleep must not hold the status read
/// or the lifecycle action past its own deadline.
const CHILD_REAP_TIMEOUT: Duration = Duration::from_secs(2);
/// Per-stream cap on captured stdout and stderr.
///
/// `engram --version` and `engram ps` print a few KiB, `engram setup pi` npm
/// logs stay well under this, and 8 MiB matches the network sidecar's body
/// cap. The bound stops a runaway child, or a descendant that keeps writing
/// the capture file, from forcing an unbounded allocation.
const CAPTURE_LIMIT: u64 = 8 * 1024 * 1024;
/// Cap on one Engram HTTP response, headers and body together.
///
/// The read timeout bounds how long a loopback response may take, but not how
/// many bytes it may send; anything answering on the configured port could
/// otherwise force an unbounded allocation and a second copy during chunked
/// decoding. 8 MiB matches `CAPTURE_LIMIT` and the network sidecar's body cap.
const RESPONSE_LIMIT: u64 = 8 * 1024 * 1024;
/// Longest diagnostic text Heron forwards from a capture or an Engram HTTP
/// error. Longer text keeps only a bounded piece, so neither a captured stream
/// nor a server error body can push a multi-megabyte message through Tauri IPC
/// into the settings dialog.
const DISPLAY_TAIL: usize = 2000;
const POLL_INTERVAL: Duration = Duration::from_millis(25);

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
    let mut version = engram_command(&binary);
    version.arg("--version");
    status.version = version_text(command_text(version, STATUS_TIMEOUT));
    let mut ps = engram_command(&binary);
    ps.arg("ps");
    match command_text(ps, STATUS_TIMEOUT) {
        Ok(output) => {
            let daemon = parse_ps(&output);
            status.daemon = daemon.running;
            status.port = daemon.port;
            if let (true, Some(port)) = (daemon.running, daemon.port) {
                status.project = project_root.and_then(|root| current_project(port, root));
            }
        }
        Err(error) => {
            status.error = Some(format!("engram ps 执行失败: {error}"));
        }
    }
    status.pi_package = find_pi_package();
    status.pi_settings = pi_settings_path().map(|path| path.display().to_string());
    status
}

pub fn start(project_root: Option<&Path>) -> Result<MemoryStatusView, String> {
    let binary = require_binary()?;
    let mut command = engram_command(&binary);
    command.args(["run", "-d"]);
    let output = bounded_output(&mut command, LIFECYCLE_TIMEOUT)
        .map_err(|error| format!("无法启动 Engram: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "Engram 启动失败: {}",
            clipped(&String::from_utf8_lossy(&output.stderr), DISPLAY_TAIL)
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
    let mut command = engram_command(&binary);
    command.arg("stop");
    let output = bounded_output(&mut command, LIFECYCLE_TIMEOUT)
        .map_err(|error| format!("无法停止 Engram: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "Engram 停止失败: {}",
            clipped(&String::from_utf8_lossy(&output.stderr), DISPLAY_TAIL)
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
    let output = bounded_output(&mut command, SETUP_TIMEOUT)
        .map_err(|error| format!("无法运行 engram setup pi: {error}"))?;
    let stdout = clipped(&String::from_utf8_lossy(&output.stdout), DISPLAY_TAIL);
    let stderr = clipped(&String::from_utf8_lossy(&output.stderr), DISPLAY_TAIL);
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

/// Open an independent handle to a capture file.
///
/// The handle returned by `reopen` has its own cursor on both platforms
/// (`ReOpenFile` on Windows, a new descriptor on Unix), so reads through it
/// never move the cursor of the child's or a descendant's write handle.
fn capture_reader(capture: &tempfile::NamedTempFile) -> std::io::Result<File> {
    capture.reopen()
}

/// Run a command with a hard deadline, capturing stdout and stderr through
/// named temporary files instead of pipes.
///
/// `Command::output` and `wait_with_output` wait until every inherited write
/// handle closes, so a wedged binary or a daemonized descendant can block the
/// caller indefinitely even after the direct child exits. Reading a regular
/// file never waits for another writer, so this helper returns as soon as the
/// child exits or the deadline passes.
///
/// The child writes through one reopened handle and the parent reads through
/// another, and the two handles have independent cursors. The parent can seek
/// to the start without moving the cursor a descendant uses to append, so the
/// snapshot stays stable while the descendant keeps writing.
fn bounded_output(command: &mut Command, timeout: Duration) -> std::io::Result<Output> {
    let stdout = tempfile::NamedTempFile::new()?;
    let stderr = tempfile::NamedTempFile::new()?;
    let mut stdout_reader = capture_reader(&stdout)?;
    let mut stderr_reader = capture_reader(&stderr)?;
    command
        .stdin(Stdio::null())
        .stdout(Stdio::from(capture_reader(&stdout)?))
        .stderr(Stdio::from(capture_reader(&stderr)?));
    let mut child = command.spawn()?;
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {}
            Err(error) => {
                let _ = child.kill();
                let _ = heron_process::wait_with_timeout(&mut child, CHILD_REAP_TIMEOUT);
                return Err(error);
            }
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = heron_process::wait_with_timeout(&mut child, CHILD_REAP_TIMEOUT);
            return Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                format!("命令等待超时（{} 秒），已终止进程", timeout.as_secs_f64()),
            ));
        }
        std::thread::sleep(POLL_INTERVAL);
    };
    Ok(Output {
        status,
        stdout: read_snapshot(&mut stdout_reader)?,
        stderr: read_snapshot(&mut stderr_reader)?,
    })
}

/// Read the bytes present in a capture file through its private reader.
///
/// The reader has an independent cursor, so seeking to the start and reading
/// sequentially cannot disturb a writer's cursor. The length is snapshotted
/// first, so a descendant that keeps appending cannot extend the read
/// indefinitely, and at most `CAPTURE_LIMIT` bytes are accepted.
fn read_snapshot(reader: &mut File) -> std::io::Result<Vec<u8>> {
    read_snapshot_with_limit(reader, CAPTURE_LIMIT)
}

/// Read at most `limit` bytes from a capture file, rejecting a longer one.
///
/// At most `limit + 1` bytes are read and allocated: the extra byte
/// distinguishes a capture exactly at the limit from one that exceeds it
/// without ever sizing the allocation from the file's full length.
fn read_snapshot_with_limit(reader: &mut File, limit: u64) -> std::io::Result<Vec<u8>> {
    let length = reader.metadata()?.len();
    reader.seek(SeekFrom::Start(0))?;
    let read_len = length.min(limit.saturating_add(1));
    let mut bytes = Vec::with_capacity(read_len as usize);
    reader.take(read_len).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        let limit_text = if limit.is_multiple_of(1024 * 1024) {
            format!("{} MiB", limit / (1024 * 1024))
        } else {
            format!("{limit} 字节")
        };
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("命令输出超过上限（{limit_text}），已拒绝读取"),
        ));
    }
    Ok(bytes)
}

/// Trim `text` and keep at most the last `limit` characters.
///
/// Clipping operates on characters, never byte offsets, so a cut inside
/// multibyte text still returns valid UTF-8. The result is prefixed with `…`
/// when anything was removed, which makes the truncation visible.
fn clipped(text: &str, limit: usize) -> String {
    let text = text.trim();
    let count = text.chars().count();
    if count <= limit {
        return text.to_string();
    }
    let tail: String = text.chars().skip(count - limit).collect();
    format!("…{tail}")
}

/// Clip display-only text to its first `limit` characters plus a trailing
/// ellipsis. `clipped` keeps a capture's tail; an HTTP error body reads from
/// the start, and clipping by `chars` keeps the cut on a UTF-8 boundary.
fn clip_text(text: &str, limit: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= limit {
        return text.to_string();
    }
    let mut clipped: String = text.chars().take(limit).collect();
    clipped.push('…');
    clipped
}

fn command_text(mut command: Command, timeout: Duration) -> Result<String, String> {
    let output = bounded_output(&mut command, timeout).map_err(|error| error.to_string())?;
    if !output.status.success() {
        let code = output
            .status
            .code()
            .map_or_else(|| "未知".to_string(), |code| code.to_string());
        let stderr = clipped(&String::from_utf8_lossy(&output.stderr), DISPLAY_TAIL);
        return Err(if stderr.is_empty() {
            format!("命令以退出码 {code} 结束")
        } else {
            format!("命令以退出码 {code} 结束: {stderr}")
        });
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if text.is_empty() {
        Ok(clipped(
            &String::from_utf8_lossy(&output.stderr),
            DISPLAY_TAIL,
        ))
    } else {
        Ok(text)
    }
}

/// Clip the `engram --version` text at the display bound.
///
/// `command_text` keeps successful stdout intact so `parse_ps` still sees the
/// full `ps` listing. The version sink is display-only, so it is bounded here
/// before it can reach `MemoryStatusView` and the settings dialog.
fn version_text(result: Result<String, String>) -> Option<String> {
    result
        .ok()
        .map(|text| clipped(&text, DISPLAY_TAIL))
        .filter(|text| !text.is_empty())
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
    // Read through `take` so a server on the configured port cannot force an
    // allocation larger than the cap; the extra byte distinguishes exactly
    // `RESPONSE_LIMIT` from anything longer without needing the response to
    // end first.
    stream
        .take(RESPONSE_LIMIT + 1)
        .read_to_end(&mut response)
        .map_err(|error| format!("无法读取 Engram 响应: {error}"))?;
    if response.len() as u64 > RESPONSE_LIMIT {
        return Err(format!(
            "Engram 响应超过 {} MiB 限制",
            RESPONSE_LIMIT / (1024 * 1024)
        ));
    }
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
            clip_text(&String::from_utf8_lossy(&body), DISPLAY_TAIL)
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
        // A chunk-size line is remote input: `size + 2` can overflow and the
        // following slice can go out of range. Compute the framed length once,
        // with the overflow made an error.
        let needed = size
            .checked_add(2)
            .ok_or_else(|| "chunked 响应长度无效".to_string())?;
        if body.len() < needed {
            return Err("chunked 响应被截断".to_string());
        }
        output.extend_from_slice(&body[..size]);
        body = &body[needed..];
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
    use std::process::Child;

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

    /// Bind a loopback listener and serve exactly one connection on a
    /// background thread.
    ///
    /// The listener is polled with a deadline, so a client that never connects
    /// cannot hang the join. `respond` runs after the request head is read.
    /// Its write errors are ignored: a capped client deliberately stops
    /// reading, so the rest of an oversized response may surface as a broken
    /// pipe or connection reset even though the server behaved correctly.
    fn serve_once<F>(respond: F) -> (u16, std::thread::JoinHandle<()>)
    where
        F: FnOnce(&mut TcpStream) -> std::io::Result<()> + Send + 'static,
    {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        listener.set_nonblocking(true).unwrap();
        let handle = std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(10);
            let mut stream = loop {
                match listener.accept() {
                    Ok((stream, _)) => break stream,
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        assert!(Instant::now() < deadline, "the test client never connected");
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    Err(error) => panic!("accept failed: {error}"),
                }
            };
            stream.set_nonblocking(false).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(10)))
                .unwrap();
            stream
                .set_write_timeout(Some(Duration::from_secs(10)))
                .unwrap();
            read_request_head(&mut stream).expect("the test client must send a request");
            let _ = respond(&mut stream);
        });
        (port, handle)
    }

    /// Read the request head, stopping at the blank line so the read never
    /// waits for the client to close its write half.
    fn read_request_head(stream: &mut TcpStream) -> std::io::Result<Vec<u8>> {
        let mut request = Vec::new();
        let mut buffer = [0u8; 512];
        while !request.windows(4).any(|window| window == b"\r\n\r\n") {
            let count = stream.read(&mut buffer)?;
            if count == 0 {
                break;
            }
            request.extend_from_slice(&buffer[..count]);
        }
        Ok(request)
    }

    fn write_response_head(
        stream: &mut TcpStream,
        headers: &[(&str, &str)],
    ) -> std::io::Result<()> {
        let mut head = String::from("HTTP/1.1 200 OK\r\n");
        for (name, value) in headers {
            head.push_str(name);
            head.push_str(": ");
            head.push_str(value);
            head.push_str("\r\n");
        }
        head.push_str("\r\n");
        stream.write_all(head.as_bytes())
    }

    /// A body of `RESPONSE_LIMIT + 1` bytes that is one valid JSON string, so
    /// the uncapped implementation parses it successfully instead of failing
    /// for an unrelated reason.
    fn oversized_json_body() -> Vec<u8> {
        let length = (RESPONSE_LIMIT + 1) as usize;
        let mut body = Vec::with_capacity(length);
        body.push(b'"');
        body.resize(length - 1, b'a');
        body.push(b'"');
        body
    }

    #[test]
    fn accepts_a_small_response() {
        let body = br#"[{"id":7,"title":"fixture"}]"#;
        let (port, server) = serve_once(move |stream| {
            let length = body.len().to_string();
            write_response_head(
                stream,
                &[
                    ("Content-Type", "application/json"),
                    ("Content-Length", &length),
                    ("Connection", "close"),
                ],
            )?;
            stream.write_all(body)
        });
        let result = http_json(port, "/observations/recent?project=fixture&limit=1");
        server.join().unwrap();
        let value = result.unwrap();
        assert_eq!(value[0]["id"], 7);
        assert_eq!(value[0]["title"], "fixture");
    }

    #[test]
    fn rejects_an_oversized_response() {
        let body = oversized_json_body();
        let (port, server) = serve_once(move |stream| {
            let length = body.len().to_string();
            write_response_head(
                stream,
                &[
                    ("Content-Type", "application/json"),
                    ("Content-Length", &length),
                    ("Connection", "close"),
                ],
            )?;
            for chunk in body.chunks(64 * 1024) {
                stream.write_all(chunk)?;
            }
            Ok(())
        });
        let result = http_json(port, "/observations/recent?project=fixture&limit=1");
        server.join().unwrap();
        let error = match result {
            Ok(_) => panic!("a response over 8 MiB must be rejected"),
            Err(error) => error,
        };
        assert!(
            error.contains("8 MiB"),
            "the error must name the response limit: {error}"
        );
    }

    #[test]
    fn rejects_an_oversized_chunked_response() {
        let body = oversized_json_body();
        let (port, server) = serve_once(move |stream| {
            write_response_head(
                stream,
                &[
                    ("Content-Type", "application/json"),
                    ("Transfer-Encoding", "chunked"),
                    ("Connection", "close"),
                ],
            )?;
            for chunk in body.chunks(64 * 1024) {
                write!(stream, "{:x}\r\n", chunk.len())?;
                stream.write_all(chunk)?;
                stream.write_all(b"\r\n")?;
            }
            stream.write_all(b"0\r\n\r\n")
        });
        let result = http_json(port, "/observations/recent?project=fixture&limit=1");
        server.join().unwrap();
        let error = match result {
            Ok(_) => panic!("an encoded response over 8 MiB must be rejected"),
            Err(error) => error,
        };
        assert!(
            error.contains("8 MiB"),
            "the cap must cover the chunked path: {error}"
        );
    }

    #[test]
    fn accepts_a_response_exactly_at_the_cap() {
        // The cap covers the whole response, headers included, so the body is
        // sized to make head plus body exactly `RESPONSE_LIMIT` bytes.
        let fixed = "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: ".len()
            + "\r\nConnection: close\r\n\r\n".len();
        let mut body_length = RESPONSE_LIMIT as usize - fixed;
        loop {
            let total = fixed + body_length.to_string().len() + body_length;
            match total.cmp(&(RESPONSE_LIMIT as usize)) {
                std::cmp::Ordering::Equal => break,
                std::cmp::Ordering::Greater => body_length -= total - RESPONSE_LIMIT as usize,
                std::cmp::Ordering::Less => body_length += RESPONSE_LIMIT as usize - total,
            }
        }
        let mut body = Vec::with_capacity(body_length);
        body.push(b'"');
        body.resize(body_length - 1, b'a');
        body.push(b'"');
        let head = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        assert_eq!(head.len() + body.len(), RESPONSE_LIMIT as usize);
        let (port, server) = serve_once(move |stream| {
            stream.write_all(head.as_bytes())?;
            stream.write_all(&body)
        });
        let result = http_json(port, "/observations/recent?project=fixture&limit=1");
        server.join().unwrap();
        let value = result.expect("a response exactly at the cap must be accepted");
        let text = value
            .as_str()
            .expect("the body must parse as a JSON string");
        assert_eq!(text.len(), body_length - 2);
    }

    #[test]
    fn rejects_an_overflowing_chunk_size() {
        let (port, server) = serve_once(|stream| {
            write_response_head(
                stream,
                &[
                    ("Content-Type", "application/json"),
                    ("Transfer-Encoding", "chunked"),
                    ("Connection", "close"),
                ],
            )?;
            stream.write_all(b"FFFFFFFFFFFFFFFF\r\nanything\r\n0\r\n\r\n")
        });
        let result = http_json(port, "/observations/recent?project=fixture&limit=1");
        server.join().unwrap();
        let error = match result {
            Ok(_) => panic!("a chunk size that overflows must be rejected"),
            Err(error) => error,
        };
        assert!(
            error.contains("chunked"),
            "the error must name the chunked decode: {error}"
        );
    }

    #[test]
    fn clips_a_large_error_body() {
        let body = vec![b'x'; 200 * 1024];
        let (port, server) = serve_once(move |stream| {
            let head = format!(
                "HTTP/1.1 500 Internal Server Error\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            stream.write_all(head.as_bytes())?;
            stream.write_all(&body)
        });
        let result = http_json(port, "/observations/recent?project=fixture&limit=1");
        server.join().unwrap();
        let error = match result {
            Ok(_) => panic!("an HTTP error must be returned"),
            Err(error) => error,
        };
        assert!(
            error.len() < 4 * 1024,
            "the error body was not bounded: {} bytes",
            error.len()
        );
        assert!(
            error.contains('…'),
            "the clipped error must be marked: {error}"
        );
    }

    #[test]
    fn decode_chunked_handles_malformed_and_multi_chunk_bodies() {
        assert_eq!(
            decode_chunked(b"3\r\nabc\r\n2;name=value\r\nde\r\n0\r\n\r\n").unwrap(),
            b"abcde"
        );
        let error = decode_chunked(b"FFFFFFFFFFFFFFFF\r\nanything\r\n").unwrap_err();
        assert!(error.contains("chunked"), "{error}");
        let error = decode_chunked(b"5\r\nab\r\n").unwrap_err();
        assert_eq!(error, "chunked 响应被截断");
    }

    #[test]
    fn kills_a_child_that_outlives_the_deadline() {
        let directory = tempfile::tempdir().unwrap();
        let pid_file = directory.path().join("child.pid");
        let mut command = capture_helper("hang");
        command.env("HERON_MEMORY_CAPTURE_PID", &pid_file);
        let started = Instant::now();
        let result = bounded_output(&mut command, Duration::from_secs(5));
        let elapsed = started.elapsed();
        let child = HelperProcess::new(wait_for_pid(&pid_file, Duration::from_secs(10)));
        let error = result.expect_err("the child must time out");
        assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
        assert!(
            error.to_string().contains("5 秒"),
            "timeout detail missing: {error}"
        );
        assert!(elapsed < Duration::from_secs(10), "took {elapsed:?}");
        assert!(
            !child.is_alive(),
            "timed-out child {} is still running",
            child.pid
        );
    }

    #[test]
    fn returns_when_a_descendant_keeps_the_output_handles_open() {
        let directory = tempfile::tempdir().unwrap();
        let pid_file = directory.path().join("descendant.pid");
        let mut command = capture_helper("descendant-parent");
        command.env("HERON_MEMORY_CAPTURE_PID", &pid_file);
        let started = Instant::now();
        let result = bounded_output(&mut command, Duration::from_secs(5));
        let elapsed = started.elapsed();
        let descendant = HelperProcess::new(wait_for_pid(&pid_file, Duration::from_secs(10)));
        let output = result.unwrap();
        assert!(output.status.success());
        assert!(
            String::from_utf8_lossy(&output.stdout).contains("done"),
            "missing child output: {:?}",
            String::from_utf8_lossy(&output.stdout)
        );
        assert!(
            elapsed < Duration::from_secs(5),
            "pipe EOF held the call for {elapsed:?}"
        );
        assert!(
            descendant.is_alive(),
            "the descendant {} exited instead of holding the handles",
            descendant.pid
        );
        descendant.kill_and_wait();
        assert!(
            !descendant.is_alive(),
            "killed descendant {} is still running",
            descendant.pid
        );
    }

    /// Five captures in a row, each with a descendant that keeps the output
    /// handles open, must all return on the direct child's exit and leave no
    /// Heron-side process behind. The test kills the descendants it started
    /// and then asserts none survived.
    #[test]
    fn repeated_capture_calls_do_not_accumulate_processes() {
        let directory = tempfile::tempdir().unwrap();
        let mut descendants = Vec::new();
        for round in 0..5 {
            let pid_file = directory.path().join(format!("descendant-{round}.pid"));
            let mut command = capture_helper("descendant-parent");
            command.env("HERON_MEMORY_CAPTURE_PID", &pid_file);
            let started = Instant::now();
            let result = bounded_output(&mut command, Duration::from_secs(5));
            let elapsed = started.elapsed();
            descendants.push(HelperProcess::new(wait_for_pid(
                &pid_file,
                Duration::from_secs(10),
            )));
            let output = result.unwrap_or_else(|error| panic!("capture {round} failed: {error}"));
            assert!(
                elapsed < Duration::from_secs(5),
                "capture {round} waited for its descendant: {elapsed:?}"
            );
            assert!(
                output.status.success(),
                "capture {round} failed: {:?}",
                output.status
            );
            assert!(
                String::from_utf8_lossy(&output.stdout).contains("done"),
                "capture {round} lost the child output"
            );
        }
        for descendant in &descendants {
            assert!(
                descendant.is_alive(),
                "descendant {} exited before the test cleaned it up",
                descendant.pid
            );
            descendant.kill_and_wait();
        }
        assert!(
            descendants.iter().all(|descendant| !descendant.is_alive()),
            "a helper or descendant process survived the loop"
        );
    }

    /// Parity test: passes with `Command::output` too; it guards the captured
    /// output contents, not the deadline behavior.
    #[test]
    fn captures_the_exit_status_and_stderr_of_a_failing_child() {
        #[cfg(unix)]
        let mut command = {
            let mut command = Command::new("sh");
            command.args(["-c", "echo oops >&2; exit 7"]);
            command
        };
        #[cfg(windows)]
        let mut command = {
            let mut command = Command::new("cmd");
            command.args(["/C", "echo oops 1>&2 & exit 7"]);
            command
        };
        let output = bounded_output(&mut command, Duration::from_secs(5)).unwrap();
        assert_eq!(output.status.code(), Some(7));
        assert!(String::from_utf8_lossy(&output.stderr).contains("oops"));
    }

    /// Parity test: passes with `Command::output` too; it guards `command_text`
    /// behavior, not the deadline helper.
    #[test]
    fn command_text_trims_output_and_reports_exit_failures() {
        #[cfg(unix)]
        let success = {
            let mut command = Command::new("sh");
            command.args(["-c", "printf '  hello  \\n'"]);
            command
        };
        #[cfg(unix)]
        let stderr_only = {
            let mut command = Command::new("sh");
            command.args(["-c", "printf '  fallback  ' >&2"]);
            command
        };
        #[cfg(unix)]
        let failure = {
            let mut command = Command::new("sh");
            command.args(["-c", "exit 3"]);
            command
        };
        #[cfg(windows)]
        let success = {
            let mut command = Command::new("cmd");
            command.args(["/C", "echo   hello  "]);
            command
        };
        #[cfg(windows)]
        let stderr_only = {
            let mut command = Command::new("cmd");
            command.args(["/C", "echo   fallback  1>&2"]);
            command
        };
        #[cfg(windows)]
        let failure = {
            let mut command = Command::new("cmd");
            command.args(["/C", "exit 3"]);
            command
        };
        assert_eq!(
            command_text(success, Duration::from_secs(5)).unwrap(),
            "hello"
        );
        assert_eq!(
            command_text(stderr_only, Duration::from_secs(5)).unwrap(),
            "fallback"
        );
        let error = command_text(failure, Duration::from_secs(5)).unwrap_err();
        assert!(error.contains("退出码 3"), "{error}");
    }

    #[test]
    fn command_text_reports_a_timeout() {
        let directory = tempfile::tempdir().unwrap();
        let pid_file = directory.path().join("child.pid");
        let mut command = capture_helper("hang");
        command.env("HERON_MEMORY_CAPTURE_PID", &pid_file);
        let started = Instant::now();
        let error = command_text(command, Duration::from_secs(1)).unwrap_err();
        let elapsed = started.elapsed();
        let child = HelperProcess::new(wait_for_pid(&pid_file, Duration::from_secs(10)));
        assert!(
            error.contains("命令等待超时（1 秒），已终止进程"),
            "timeout detail missing: {error}"
        );
        assert!(elapsed < Duration::from_secs(10), "took {elapsed:?}");
        assert!(
            !child.is_alive(),
            "timed-out child {} is still running",
            child.pid
        );
    }

    #[test]
    fn command_text_reports_an_exit_code_and_stderr() {
        let error =
            command_text(capture_helper("fail-stderr"), Duration::from_secs(5)).unwrap_err();
        assert!(
            error.contains("命令以退出码 1 结束"),
            "exit code missing: {error}"
        );
        assert!(
            error.contains("memory capture fixture failure"),
            "stderr missing: {error}"
        );
    }

    #[test]
    fn clipped_keeps_short_and_exactly_at_limit_text_unchanged() {
        assert_eq!(clipped("  hello  ", 8), "hello");
        assert_eq!(clipped("hello", 5), "hello");
    }

    #[test]
    fn clipped_keeps_a_multibyte_tail_on_character_boundaries() {
        let tail = clipped("记忆服务已停止", 4);
        assert_eq!(tail, "…务已停止");
        assert_eq!(tail.chars().count(), 5);
        assert_eq!(tail.chars().last(), Some('止'));
        assert!(std::str::from_utf8(tail.as_bytes()).is_ok());
    }

    #[test]
    fn command_text_bounds_a_large_stderr() {
        let error =
            command_text(capture_helper("fail-stderr-large"), Duration::from_secs(5)).unwrap_err();
        assert!(
            error.len() < 4 * 1024,
            "large stderr reached the error: {} bytes",
            error.len()
        );
        assert!(error.contains("退出码 1"), "{error}");
        assert!(
            error.ends_with("memory capture fixture failure"),
            "the tail lost the marker: {error}"
        );
        assert!(
            std::str::from_utf8(error.as_bytes()).is_ok(),
            "clipped text must stay valid UTF-8"
        );
    }

    #[test]
    fn command_text_bounds_a_large_stderr_fallback() {
        let text = command_text(capture_helper("ok-stderr-large"), Duration::from_secs(5)).unwrap();
        assert!(
            text.len() < 4 * 1024,
            "large stderr reached the text: {} bytes",
            text.len()
        );
        assert!(
            text.ends_with("memory capture fixture failure"),
            "the tail lost the marker: {text}"
        );
        assert!(
            std::str::from_utf8(text.as_bytes()).is_ok(),
            "clipped text must stay valid UTF-8"
        );
    }

    #[test]
    fn version_text_clips_a_large_version_to_the_display_tail() {
        let marker = "memory version fixture";
        let large = format!("{}{marker}", "v".repeat(64 * 1024));
        let text = version_text(Ok(large)).expect("a large version stays a value");
        assert!(
            text.chars().count() <= DISPLAY_TAIL + 1,
            "version kept {} characters",
            text.chars().count()
        );
        assert!(text.starts_with('…'), "the truncation marker is missing");
        assert!(text.ends_with(marker), "the tail lost the marker: {text}");
        assert!(
            std::str::from_utf8(text.as_bytes()).is_ok(),
            "clipped text must stay valid UTF-8"
        );
    }

    #[test]
    fn version_text_is_none_for_empty_or_failed_versions() {
        assert_eq!(version_text(Ok(String::new())), None);
        assert_eq!(version_text(Ok("  \n".to_string())), None);
        assert_eq!(
            version_text(Err("命令等待超时（10 秒），已终止进程".to_string())),
            None
        );
    }

    #[test]
    fn read_snapshot_rejects_a_capture_one_byte_over_the_production_cap() {
        let mut capture = tempfile::NamedTempFile::new().unwrap();
        let filler = vec![b'x'; (CAPTURE_LIMIT + 1) as usize];
        capture.write_all(&filler).unwrap();
        capture.flush().unwrap();
        let mut reader = capture_reader(&capture).unwrap();
        let error = read_snapshot(&mut reader).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
        assert_eq!(error.to_string(), "命令输出超过上限（8 MiB），已拒绝读取");
    }

    #[test]
    fn read_snapshot_with_limit_reads_a_capture_under_the_limit() {
        let mut capture = tempfile::NamedTempFile::new().unwrap();
        capture.write_all(b"hello").unwrap();
        capture.flush().unwrap();
        let mut reader = capture_reader(&capture).unwrap();
        assert_eq!(read_snapshot_with_limit(&mut reader, 16).unwrap(), b"hello");
    }

    #[test]
    fn read_snapshot_with_limit_accepts_a_capture_exactly_at_the_limit() {
        let mut capture = tempfile::NamedTempFile::new().unwrap();
        capture.write_all(b"0123456789abcdef").unwrap();
        capture.flush().unwrap();
        let mut reader = capture_reader(&capture).unwrap();
        assert_eq!(
            read_snapshot_with_limit(&mut reader, 16).unwrap(),
            b"0123456789abcdef"
        );
    }

    #[test]
    fn read_snapshot_with_limit_rejects_a_capture_over_the_limit() {
        let mut capture = tempfile::NamedTempFile::new().unwrap();
        capture.write_all(b"0123456789abcdefg").unwrap();
        capture.flush().unwrap();
        let mut reader = capture_reader(&capture).unwrap();
        let error = read_snapshot_with_limit(&mut reader, 16).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
        assert!(
            error.to_string().contains("16 字节"),
            "limit missing: {error}"
        );
    }

    #[test]
    fn capture_limit_is_eight_mebibytes() {
        assert_eq!(CAPTURE_LIMIT, 8 * 1024 * 1024);
    }

    const CAPTURE_PREFIX_LEN: usize = 4 * 1024 * 1024;
    /// Bytes the descendant fixture may append. Keep the prefix plus this
    /// limit below `CAPTURE_LIMIT` so the test exercises a concurrent writer
    /// without tripping the production capture cap.
    const CAPTURE_DESCENDANT_LIMIT: usize = 1024 * 1024;

    struct StopDescendant {
        path: PathBuf,
    }

    impl Drop for StopDescendant {
        fn drop(&mut self) {
            let _ = std::fs::write(&self.path, b"stop");
        }
    }

    fn longest_run(bytes: &[u8], value: u8) -> usize {
        let mut longest = 0;
        let mut current = 0;
        for &byte in bytes {
            if byte == value {
                current += 1;
                longest = longest.max(current);
            } else {
                current = 0;
            }
        }
        longest
    }

    /// Busy-wait for `duration`, because Windows rounds sub-millisecond sleeps
    /// up to the timer granularity and the writer fixture must keep a cadence
    /// shorter than the parent's snapshot read.
    fn spin_wait(duration: Duration) {
        let start = Instant::now();
        while start.elapsed() < duration {
            std::hint::spin_loop();
        }
    }

    /// Empty the capture stdout of the harness's own `running 1 test` banner,
    /// so `command_text` sees an empty stdout and takes its stderr fallback.
    /// Libtest writes the banner before the fixture runs, and the fixture must
    /// end with `process::exit` so the harness does not append its summary.
    fn truncate_stdout() {
        #[cfg(unix)]
        {
            use std::os::unix::io::AsRawFd;
            let stdout = std::io::stdout();
            let descriptor = stdout.as_raw_fd();
            // SAFETY: descriptor 1 is the capture file the parent opened for
            // this child, and both calls accept it as an open file.
            unsafe {
                libc::ftruncate(descriptor, 0);
                libc::lseek(descriptor, 0, libc::SEEK_SET);
            }
        }
        #[cfg(windows)]
        {
            use std::mem::ManuallyDrop;
            use std::os::windows::io::{AsRawHandle, FromRawHandle};
            let stdout = std::io::stdout();
            // SAFETY: the handle belongs to `stdout`; `ManuallyDrop` keeps the
            // temporary File from closing the shared handle.
            let file = ManuallyDrop::new(unsafe {
                std::fs::File::from_raw_handle(stdout.as_raw_handle())
            });
            file.set_len(0).unwrap();
        }
    }

    /// Rerun this test binary as the capture fixture in `mode`.
    fn capture_helper(mode: &str) -> Command {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args([
                "--exact",
                "memory::tests::capture_stream_helper",
                "--nocapture",
            ])
            .env("HERON_MEMORY_CAPTURE_MODE", mode);
        command
    }

    /// Wait for the fixture to write its pid, treating a complete line with a
    /// trailing newline as the readiness signal so a torn multi-digit number
    /// can never be read as a different pid.
    fn wait_for_pid(path: &Path, timeout: Duration) -> u32 {
        let deadline = Instant::now() + timeout;
        loop {
            if let Ok(text) = std::fs::read_to_string(path) {
                if let Some(line) = text.strip_suffix('\n') {
                    if let Ok(pid) = line.parse() {
                        return pid;
                    }
                }
            }
            assert!(
                Instant::now() < deadline,
                "the helper did not write its pid"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[cfg(unix)]
    fn process_is_alive(pid: u32) -> bool {
        let alive = unsafe { libc::kill(pid as libc::pid_t, 0) == 0 };
        if !alive {
            return false;
        }
        // A zombie still accepts signal 0. On Linux, treat a process that has
        // exited but awaits reaping as dead so a slow reaper cannot fail the
        // wait. Unreadable or malformed stat data keeps the kill result.
        #[cfg(target_os = "linux")]
        {
            if let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) {
                if proc_state(&stat) == Some('Z') {
                    return false;
                }
            }
        }
        true
    }

    /// Read the state field of `/proc/<pid>/stat`. The command name is wrapped
    /// in parentheses and may itself contain spaces and parentheses, so the
    /// state is the first token after the last `)`.
    #[cfg(target_os = "linux")]
    fn proc_state(stat: &str) -> Option<char> {
        stat.rsplit_once(')')?
            .1
            .split_whitespace()
            .next()?
            .chars()
            .next()
    }

    #[cfg(windows)]
    fn process_is_alive(pid: u32) -> bool {
        use windows_sys::Win32::Foundation::{CloseHandle, STILL_ACTIVE};
        use windows_sys::Win32::System::Threading::{
            GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
        };
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if handle.is_null() {
                return false;
            }
            let mut code = 0u32;
            let queried = GetExitCodeProcess(handle, &mut code) != 0;
            CloseHandle(handle);
            queried && code == STILL_ACTIVE as u32
        }
    }

    #[cfg(unix)]
    fn kill_process(pid: u32) {
        unsafe {
            libc::kill(pid as libc::pid_t, libc::SIGKILL);
        }
    }

    #[cfg(windows)]
    fn kill_process(pid: u32) {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Threading::{
            OpenProcess, TerminateProcess, PROCESS_TERMINATE,
        };
        unsafe {
            let handle = OpenProcess(PROCESS_TERMINATE, 0, pid);
            if !handle.is_null() {
                TerminateProcess(handle, 1);
                CloseHandle(handle);
            }
        }
    }

    /// A spawned fixture child killed on drop until disarmed, so a fixture
    /// that panics before its descendant's pid is known cannot leave it
    /// running. The post-kill wait is bounded so a failed kill cannot block
    /// the fixture until the descendant's own time bound.
    struct KillOnDrop {
        child: Option<Child>,
    }

    impl KillOnDrop {
        fn new(child: Child) -> Self {
            Self { child: Some(child) }
        }

        fn disarm(&mut self) {
            self.child = None;
        }
    }

    impl Drop for KillOnDrop {
        fn drop(&mut self) {
            if let Some(mut child) = self.child.take() {
                let _ = child.kill();
                let deadline = Instant::now() + Duration::from_secs(5);
                while let Ok(None) = child.try_wait() {
                    if Instant::now() >= deadline {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
            }
        }
    }

    /// A fixture process identified by pid, killed on drop so a failed
    /// assertion cannot leave a helper behind.
    struct HelperProcess {
        pid: u32,
    }

    impl HelperProcess {
        fn new(pid: u32) -> Self {
            Self { pid }
        }

        fn is_alive(&self) -> bool {
            process_is_alive(self.pid)
        }

        fn kill_and_wait(&self) {
            kill_process(self.pid);
            let deadline = Instant::now() + Duration::from_secs(10);
            while process_is_alive(self.pid) {
                assert!(
                    Instant::now() < deadline,
                    "helper process {} did not exit",
                    self.pid
                );
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }

    impl Drop for HelperProcess {
        fn drop(&mut self) {
            if process_is_alive(self.pid) {
                kill_process(self.pid);
                let deadline = Instant::now() + Duration::from_secs(10);
                while process_is_alive(self.pid) && Instant::now() < deadline {
                    std::thread::sleep(Duration::from_millis(10));
                }
            }
        }
    }

    /// Child-process fixture for the memory capture tests: the stream-prefix,
    /// timeout-death, and descendant-liveness cases.
    /// Without `HERON_MEMORY_CAPTURE_MODE` it is a no-op inside the normal suite.
    #[test]
    fn capture_stream_helper() {
        let Ok(mode) = std::env::var("HERON_MEMORY_CAPTURE_MODE") else {
            return;
        };
        let path = |name: &str| std::env::var_os(name).map(PathBuf::from);
        let marker = path("HERON_MEMORY_CAPTURE_MARKER");
        let stop = path("HERON_MEMORY_CAPTURE_STOP");
        let done = path("HERON_MEMORY_CAPTURE_DONE");
        let pid_file = path("HERON_MEMORY_CAPTURE_PID");
        match mode.as_str() {
            "child" => {
                let mut stdout = std::io::stdout().lock();
                stdout.write_all(&vec![b'A'; CAPTURE_PREFIX_LEN]).unwrap();
                stdout.flush().unwrap();
                drop(stdout);
                let descendant = Command::new(std::env::current_exe().unwrap())
                    .args([
                        "--exact",
                        "memory::tests::capture_stream_helper",
                        "--nocapture",
                    ])
                    .env("HERON_MEMORY_CAPTURE_MODE", "descendant")
                    .spawn()
                    .expect("spawn the descendant");
                let marker = marker.expect("the marker path is set");
                let deadline = Instant::now() + Duration::from_secs(10);
                while !marker.exists() {
                    assert!(
                        Instant::now() < deadline,
                        "the descendant did not signal readiness"
                    );
                    std::thread::sleep(Duration::from_millis(5));
                }
                drop(descendant);
            }
            "descendant" => {
                if let Some(pid_file) = pid_file {
                    let mut file = File::create(&pid_file).unwrap();
                    writeln!(file, "{}", std::process::id()).unwrap();
                    file.flush().unwrap();
                }
                let marker = marker.expect("the marker path is set");
                let stop = stop.expect("the stop path is set");
                let mut stdout = std::io::stdout().lock();
                let chunk = [b'B'; 128];
                // Append once before signalling readiness, so the parent's
                // snapshot length always includes writer data. The parent's
                // snapshot read takes about a millisecond, and Windows sleeps
                // round sub-millisecond waits up to the timer granularity, so
                // pace the remaining chunks with a busy-wait shorter than the
                // read: the writer then appends while the parent reads instead
                // of finishing first. 128 B every 128 us reaches the 1 MiB
                // bound only after about a second.
                stdout.write_all(&chunk).unwrap();
                stdout.flush().unwrap();
                let mut written = chunk.len();
                std::fs::write(&marker, b"ready").unwrap();
                let deadline = Instant::now() + Duration::from_secs(5);
                while !stop.exists()
                    && Instant::now() < deadline
                    && written < CAPTURE_DESCENDANT_LIMIT
                {
                    spin_wait(Duration::from_micros(128));
                    stdout.write_all(&chunk).unwrap();
                    stdout.flush().unwrap();
                    written += chunk.len();
                }
                drop(stdout);
                if let Some(done) = done {
                    std::fs::write(done, b"done").unwrap();
                }
            }
            "hang" => {
                let pid_file = pid_file.expect("the pid path is set");
                let mut file = File::create(&pid_file).unwrap();
                writeln!(file, "{}", std::process::id()).unwrap();
                file.flush().unwrap();
                std::thread::sleep(Duration::from_secs(30));
            }
            "fail-stderr" => {
                let mut stderr = std::io::stderr().lock();
                stderr
                    .write_all(b"memory capture fixture failure\n")
                    .unwrap();
                stderr.flush().unwrap();
                drop(stderr);
                std::process::exit(1);
            }
            "fail-stderr-large" => {
                let mut stderr = std::io::stderr().lock();
                let filler = [b'x'; 4096];
                for _ in 0..16 {
                    stderr.write_all(&filler).unwrap();
                }
                stderr
                    .write_all(b"\nmemory capture fixture failure\n")
                    .unwrap();
                stderr.flush().unwrap();
                drop(stderr);
                std::process::exit(1);
            }
            "ok-stderr-large" => {
                truncate_stdout();
                let mut stderr = std::io::stderr().lock();
                let filler = [b'x'; 4096];
                for _ in 0..16 {
                    stderr.write_all(&filler).unwrap();
                }
                stderr
                    .write_all(b"\nmemory capture fixture failure\n")
                    .unwrap();
                stderr.flush().unwrap();
                drop(stderr);
                std::process::exit(0);
            }
            "descendant-parent" => {
                let pid_file = pid_file.expect("the pid path is set");
                let mut descendant = KillOnDrop::new(
                    Command::new(std::env::current_exe().unwrap())
                        .args([
                            "--exact",
                            "memory::tests::capture_stream_helper",
                            "--nocapture",
                        ])
                        .env("HERON_MEMORY_CAPTURE_MODE", "descendant-open")
                        .env("HERON_MEMORY_CAPTURE_PID", &pid_file)
                        .spawn()
                        .expect("spawn the descendant"),
                );
                // The fixture's readiness wait must fail before the test's
                // 5 s deadline, while this process is still alive to run
                // `KillOnDrop`; a longer wait would let the outer kill exit
                // without unwinding and leave the descendant untracked.
                wait_for_pid(&pid_file, Duration::from_secs(3));
                descendant.disarm();
                let mut stdout = std::io::stdout().lock();
                stdout.write_all(b"done\n").unwrap();
                stdout.flush().unwrap();
                drop(stdout);
            }
            "descendant-open" => {
                let pid_file = pid_file.expect("the pid path is set");
                let mut file = File::create(&pid_file).unwrap();
                writeln!(file, "{}", std::process::id()).unwrap();
                file.flush().unwrap();
                let mut stdout = std::io::stdout().lock();
                let chunk = [b'B'; 4096];
                let deadline = Instant::now() + Duration::from_secs(60);
                while Instant::now() < deadline {
                    stdout.write_all(&chunk).unwrap();
                    stdout.flush().unwrap();
                    std::thread::sleep(Duration::from_millis(20));
                }
                drop(stdout);
            }
            _ => {}
        }
    }

    #[test]
    fn captures_a_stable_prefix_while_a_descendant_writes() {
        let directory = tempfile::tempdir().unwrap();
        let marker = directory.path().join("marker");
        let stop = directory.path().join("stop");
        let done = directory.path().join("done");
        let pid_file = directory.path().join("descendant.pid");
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args([
                "--exact",
                "memory::tests::capture_stream_helper",
                "--nocapture",
            ])
            .env("HERON_MEMORY_CAPTURE_MODE", "child")
            .env("HERON_MEMORY_CAPTURE_MARKER", &marker)
            .env("HERON_MEMORY_CAPTURE_STOP", &stop)
            .env("HERON_MEMORY_CAPTURE_DONE", &done)
            .env("HERON_MEMORY_CAPTURE_PID", &pid_file);
        let stop_guard = StopDescendant { path: stop };
        let started = Instant::now();
        let output = bounded_output(&mut command, Duration::from_secs(15)).unwrap();
        let elapsed = started.elapsed();
        let descendant = HelperProcess::new(wait_for_pid(&pid_file, Duration::from_secs(10)));
        assert!(output.status.success(), "child failed: {:?}", output.status);
        assert!(
            elapsed < Duration::from_secs(5),
            "capture waited for the descendant: {elapsed:?}"
        );
        assert!(
            descendant.is_alive(),
            "the descendant {} had already exited when the snapshot was read; \
             the test no longer overlaps a live writer",
            descendant.pid
        );
        assert!(
            output.stdout.len() > CAPTURE_PREFIX_LEN,
            "the snapshot missed the writer's first chunk: {} bytes",
            output.stdout.len()
        );
        let run = longest_run(&output.stdout, b'A');
        assert_eq!(
            run, CAPTURE_PREFIX_LEN,
            "captured prefix was corrupted: longest run {run} of {CAPTURE_PREFIX_LEN}"
        );
        drop(stop_guard);
        let deadline = Instant::now() + Duration::from_secs(10);
        while !done.exists() {
            assert!(Instant::now() < deadline, "the descendant did not exit");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn capture_reader_does_not_share_the_child_cursor() {
        use std::io::{Seek, SeekFrom};
        let mut capture = tempfile::NamedTempFile::new().unwrap();
        capture.write_all(b"0123456789").unwrap();
        capture.flush().unwrap();
        let mut child_side = capture_reader(&capture).unwrap();
        child_side.seek(SeekFrom::Start(8)).unwrap();
        let mut reader = capture_reader(&capture).unwrap();
        let bytes = read_snapshot(&mut reader).unwrap();
        assert_eq!(bytes, b"0123456789");
        assert_eq!(child_side.stream_position().unwrap(), 8);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn parses_the_proc_stat_state_after_the_command_name() {
        assert_eq!(proc_state("42 (sh) Z 1 2 3"), Some('Z'));
        assert_eq!(proc_state("42 (sleep 30) S 1 2 3"), Some('S'));
        assert_eq!(proc_state("42 (a (b) c) R 1 2 3"), Some('R'));
        assert_eq!(proc_state("not a stat line"), None);
    }
}
