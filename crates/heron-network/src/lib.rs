use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use thiserror::Error;

const RESPONSE_TIMEOUT: Duration = Duration::from_secs(120);
/// How long the client keeps waiting for the reader after the direct child
/// was killed, before detaching the thread.
const RESPONSE_GRACE: Duration = Duration::from_secs(2);
/// Bound for reaping a killed direct child. A child that cannot be reaped (for
/// example one stuck in uninterruptible sleep) must not block a timed-out
/// request or `Drop` past this.
const REAP_TIMEOUT: Duration = Duration::from_secs(2);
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

    pub fn lookup_research(&mut self, query: &str, offset: u32) -> Result<Value, NetworkError> {
        self.request(json!({ "method": "research.lookup", "query": query, "offset": offset }))
    }

    pub fn zotero_read(&mut self, query: &str) -> Result<Value, NetworkError> {
        self.request(json!({ "method":"zotero.read", "query":query }))
    }

    pub fn zotero_change(&mut self, change: &str) -> Result<Value, NetworkError> {
        self.request(json!({ "method":"zotero.change", "query":change }))
    }

    pub fn external_embeddings(
        &mut self,
        key: &str,
        input: &[String],
    ) -> Result<Value, NetworkError> {
        self.request(json!({ "method":"research.embeddings","embeddingKey":key,"input":input }))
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
        let (result_tx, result_rx) = mpsc::channel();
        let reader = thread::spawn(move || {
            let mut output = output;
            let mut line = Vec::new();
            let read = output
                .by_ref()
                .take(MAX_RESPONSE_BYTES as u64 + 1)
                .read_until(b'\n', &mut line);
            let _ = result_tx.send((output, line, read));
        });
        let timeout_error = || {
            NetworkError::Service(format!(
                "heron-network 响应超时（{} 秒）",
                timeout.as_secs()
            ))
        };
        let (output, line, read) = match result_rx.recv_timeout(timeout) {
            Ok(result) => {
                // The reader already delivered its result, so it has nothing
                // left to do and this join cannot wait on the pipe.
                let _ = reader.join();
                result
            }
            Err(RecvTimeoutError::Disconnected) => {
                let _ = reader.join();
                return Err(NetworkError::InvalidResponse);
            }
            Err(RecvTimeoutError::Timeout) => {
                // Kill and reap the direct child, then wait a fixed grace for
                // the reader's result. A descendant that inherited the stdout
                // pipe can keep the reader blocked after the direct child is
                // gone, so a reader that misses the grace is detached instead
                // of joined; it exits when the pipe finally closes.
                let _ = self.child.kill();
                let _ = reap_bounded(&mut self.child);
                if let Ok((output, _, _)) = result_rx.recv_timeout(RESPONSE_GRACE) {
                    let _ = reader.join();
                    self.output = Some(output);
                }
                return Err(timeout_error());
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
        let _ = reap_bounded(&mut self.child);
    }
}

/// Reap a direct child that was just killed without waiting indefinitely.
fn reap_bounded(child: &mut Child) -> Option<std::process::ExitStatus> {
    let deadline = Instant::now() + REAP_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status),
            Ok(None) => {}
            Err(_) => return None,
        }
        if Instant::now() >= deadline {
            return None;
        }
        thread::sleep(Duration::from_millis(20));
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;
    #[cfg(unix)]
    use std::time::{SystemTime, UNIX_EPOCH};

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

    /// Unix fixture that leaves a descendant holding the inherited stdout
    /// pipe: the shell records the background sleeper's pid and waits for it.
    /// Killing the shell alone does not close the pipe, so a reader join can
    /// outlive the direct child.
    #[cfg(unix)]
    fn hanging_child(pid_file: &std::path::Path) -> Command {
        let mut command = Command::new("sh");
        command.env("HERON_TEST_DESCENDANT_PID", pid_file).args([
            "-c",
            "sleep 120 & echo $! > \"$HERON_TEST_DESCENDANT_PID\"; wait",
        ]);
        command
    }

    #[cfg(unix)]
    fn descendant_pid_file() -> std::path::PathBuf {
        std::env::temp_dir().join(format!(
            "heron-network-descendant-{}-{}.pid",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0)
        ))
    }

    /// Kill the fixture's background sleeper so a timed-out test does not
    /// leave a process or a blocked reader thread behind.
    #[cfg(unix)]
    struct DescendantGuard(std::path::PathBuf);

    #[cfg(unix)]
    impl Drop for DescendantGuard {
        fn drop(&mut self) {
            if let Ok(pid) = std::fs::read_to_string(&self.0) {
                let pid = pid.trim();
                if !pid.is_empty() {
                    let _ = Command::new("kill").args(["-9", pid]).status();
                }
            }
            let _ = std::fs::remove_file(&self.0);
        }
    }

    #[test]
    fn waits_for_a_prompt_response() {
        let mut service = NetworkService::spawn(fake_child(ANSWER_SCRIPT)).unwrap();
        // Use the production timeout. A loaded Windows runner can take longer
        // than 30 s to start PowerShell and answer; the tight timeout behavior
        // is covered by the dedicated timeout test below.
        let result = service.request(json!({ "method": "test" })).unwrap();
        assert_eq!(result, json!({ "ok": true }));
    }

    #[test]
    fn times_out_when_the_child_never_answers() {
        #[cfg(unix)]
        let pid_file = descendant_pid_file();
        #[cfg(unix)]
        let _guard = DescendantGuard(pid_file.clone());
        #[cfg(unix)]
        let command = hanging_child(&pid_file);
        #[cfg(windows)]
        let command = fake_child(HANG_SCRIPT);

        let mut service = NetworkService::spawn(command).unwrap();

        #[cfg(unix)]
        {
            // Wait until the descendant exists so it is holding the pipe when
            // the request kills the shell.
            let deadline = Instant::now() + Duration::from_secs(10);
            while !pid_file.exists() {
                assert!(
                    Instant::now() < deadline,
                    "the fixture did not start its descendant"
                );
                thread::sleep(Duration::from_millis(10));
            }
        }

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

    #[test]
    fn reaping_a_child_is_bounded() {
        let mut command = {
            #[cfg(windows)]
            let mut command = {
                let mut command = Command::new("cmd");
                command.args(["/C", "ping", "-n", "30", "127.0.0.1"]);
                command
            };
            #[cfg(unix)]
            let mut command = {
                let mut command = Command::new("sh");
                command.args(["-c", "sleep 30"]);
                command
            };
            command
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            command
        };
        let mut child = command.spawn().unwrap();
        let started = Instant::now();
        assert!(
            reap_bounded(&mut child).is_none(),
            "a running child must not be waited for"
        );
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "the bounded reap blocked for {:?}",
            started.elapsed()
        );
        let _ = child.kill();
        assert!(
            reap_bounded(&mut child).is_some(),
            "a killed child must still be reaped"
        );
    }
}
