use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use serde_json::{json, Value};
use thiserror::Error;

const RESPONSE_TIMEOUT: Duration = Duration::from_secs(120);
const MAX_RESPONSE_BYTES: usize = 8 * 1024 * 1024;

#[derive(Debug, Error)]
pub enum NetworkError {
    #[error("network service failed: {0}")]
    Io(#[from] std::io::Error),
    #[error("network service returned invalid data: {0}")]
    Protocol(#[from] serde_json::Error),
    #[error("network service returned an invalid response")]
    InvalidResponse,
    #[error("network service: {0}")]
    Service(String),
}

pub struct NetworkService {
    child: Child,
    input: ChildStdin,
    output: Option<BufReader<ChildStdout>>,
    next_id: u64,
}

impl NetworkService {
    pub fn start(executable: &Path, data_dir: &Path) -> Result<Self, NetworkError> {
        let mut command = Command::new(executable);
        command.env("HERON_LIBRARY_ROOT", data_dir.join("library"));
        Self::spawn(command)
    }

    fn spawn(mut command: Command) -> Result<Self, NetworkError> {
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let input = child.stdin.take().ok_or(NetworkError::InvalidResponse)?;
        let output = child.stdout.take().ok_or(NetworkError::InvalidResponse)?;
        Ok(Self {
            child,
            input,
            output: Some(BufReader::new(output)),
            next_id: 0,
        })
    }

    pub fn search_skills(&mut self, query: &str) -> Result<Value, NetworkError> {
        self.request(json!({ "method": "skills.search", "query": query }))
    }

    pub fn search_mcp(&mut self, query: &str) -> Result<Value, NetworkError> {
        self.request(json!({ "method": "mcp.search", "query": query }))
    }

    pub fn list_library(&mut self) -> Result<Value, NetworkError> {
        self.request(json!({ "method": "library.list" }))
    }

    pub fn install_skill(
        &mut self,
        repository: &str,
        skill_path: &str,
        commit: &str,
    ) -> Result<Value, NetworkError> {
        self.request(json!({ "method": "library.installSkill", "repository": repository, "skillPath": skill_path, "commit": commit }))
    }

    fn request(&mut self, request: Value) -> Result<Value, NetworkError> {
        self.request_with_timeout(request, RESPONSE_TIMEOUT)
    }

    fn request_with_timeout(
        &mut self,
        mut request: Value,
        timeout: Duration,
    ) -> Result<Value, NetworkError> {
        self.next_id = self.next_id.wrapping_add(1);
        request["id"] = json!(self.next_id);
        serde_json::to_writer(&mut self.input, &request)?;
        self.input.write_all(b"\n")?;
        self.input.flush()?;
        let output = self.output.take().ok_or(NetworkError::InvalidResponse)?;
        let (done_tx, done_rx) = mpsc::channel();
        let reader = thread::spawn(move || {
            let mut output = output;
            let mut line = Vec::new();
            let read = output
                .by_ref()
                .take(MAX_RESPONSE_BYTES as u64 + 1)
                .read_until(b'\n', &mut line);
            let _ = done_tx.send(());
            (output, line, read)
        });
        let (output, line, read) = match done_rx.recv_timeout(timeout) {
            Ok(()) | Err(RecvTimeoutError::Disconnected) => {
                reader.join().map_err(|_| NetworkError::InvalidResponse)?
            }
            Err(RecvTimeoutError::Timeout) => {
                // Killing and reaping the child closes its stdout pipe, so the
                // reader returns and this join is bounded.
                let _ = self.child.kill();
                let _ = self.child.wait();
                let _ = reader.join();
                return Err(NetworkError::Service(format!(
                    "heron-network 响应超时（{} 秒）",
                    timeout.as_secs()
                )));
            }
        };
        self.output = Some(output);
        read?;
        if line.is_empty() || line.len() > MAX_RESPONSE_BYTES || !line.ends_with(b"\n") {
            return Err(NetworkError::InvalidResponse);
        }
        let response: Value = serde_json::from_slice(&line)?;
        if response.get("id").and_then(Value::as_u64) != Some(self.next_id) {
            return Err(NetworkError::InvalidResponse);
        }
        if let Some(error) = response.get("error").and_then(Value::as_str) {
            return Err(NetworkError::Service(error.to_owned()));
        }
        response
            .get("result")
            .cloned()
            .ok_or(NetworkError::InvalidResponse)
    }
}

impl Drop for NetworkService {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    #[cfg(windows)]
    fn fake_child(script: &str) -> Command {
        let mut command = Command::new("powershell");
        command.args(["-NoProfile", "-NonInteractive", "-Command", script]);
        command
    }

    #[cfg(unix)]
    fn fake_child(script: &str) -> Command {
        let mut command = Command::new("sh");
        command.args(["-c", script]);
        command
    }

    #[cfg(windows)]
    const ANSWER_SCRIPT: &str = r#"$null = [Console]::In.ReadLine(); [Console]::Out.WriteLine('{"id":1,"result":{"ok":true}}')"#;
    #[cfg(unix)]
    const ANSWER_SCRIPT: &str = r#"read line; printf '%s\n' '{"id":1,"result":{"ok":true}}'"#;

    #[cfg(windows)]
    const HANG_SCRIPT: &str = "Start-Sleep -Seconds 120";
    #[cfg(unix)]
    const HANG_SCRIPT: &str = "sleep 120";

    #[test]
    fn waits_for_a_prompt_response() {
        let mut service = NetworkService::spawn(fake_child(ANSWER_SCRIPT)).unwrap();
        let result = service
            .request_with_timeout(json!({ "method": "test" }), Duration::from_secs(30))
            .unwrap();
        assert_eq!(result, json!({ "ok": true }));
    }

    #[test]
    fn times_out_when_the_child_never_answers() {
        let mut service = NetworkService::spawn(fake_child(HANG_SCRIPT)).unwrap();
        let started = Instant::now();
        let error = service
            .request_with_timeout(json!({ "method": "test" }), Duration::from_secs(2))
            .unwrap_err();
        assert!(error.to_string().contains("响应超时"), "{error}");
        assert!(
            started.elapsed() < Duration::from_secs(15),
            "timeout took {:?}",
            started.elapsed()
        );
        assert!(
            service.child.try_wait().unwrap().is_some(),
            "the timed-out child is still running"
        );
    }
}
