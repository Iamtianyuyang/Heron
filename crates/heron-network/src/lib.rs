use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use serde_json::{json, Value};
use thiserror::Error;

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
    output: BufReader<ChildStdout>,
    next_id: u64,
}

impl NetworkService {
    pub fn start(executable: &Path, data_dir: &Path) -> Result<Self, NetworkError> {
        let mut child = Command::new(executable)
            .env("HERON_LIBRARY_ROOT", data_dir.join("library"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let input = child.stdin.take().ok_or(NetworkError::InvalidResponse)?;
        let output = child.stdout.take().ok_or(NetworkError::InvalidResponse)?;
        Ok(Self {
            child,
            input,
            output: BufReader::new(output),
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

    fn request(&mut self, mut request: Value) -> Result<Value, NetworkError> {
        self.next_id = self.next_id.wrapping_add(1);
        request["id"] = json!(self.next_id);
        serde_json::to_writer(&mut self.input, &request)?;
        self.input.write_all(b"\n")?;
        self.input.flush()?;
        let mut line = Vec::new();
        self.output
            .by_ref()
            .take(8 * 1024 * 1024 + 1)
            .read_until(b'\n', &mut line)?;
        if line.is_empty() || line.len() > 8 * 1024 * 1024 || !line.ends_with(b"\n") {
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
