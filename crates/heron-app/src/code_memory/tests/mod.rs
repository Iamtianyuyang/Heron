use super::binary::*;
use super::paths::*;
use super::protocol::*;
use super::session::*;
use super::*;
use std::fs;

const FAKE_SERVER: &str = include_str!("../../../tests/fixtures/code_memory_fake_server.js");
struct Fixture {
    directory: tempfile::TempDir,
    root: PathBuf,
    config: PathBuf,
    log: PathBuf,
    script: PathBuf,
}

impl Fixture {
    fn new(config: Value) -> Self {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().join("project");
        fs::create_dir_all(root.join("code")).unwrap();
        let config_path = directory.path().join("config.json");
        let log_path = directory.path().join("log.ndjson");
        let script_path = directory.path().join("fake-mcp.cjs");
        fs::write(&config_path, config.to_string()).unwrap();
        fs::write(&script_path, FAKE_SERVER).unwrap();
        Self {
            directory,
            root,
            config: config_path,
            log: log_path,
            script: script_path,
        }
    }

    fn memory(&self) -> Option<CodeMemory> {
        self.memory_with_env(&[])
    }

    fn memory_with_env(&self, extra_env: &[(&str, &str)]) -> Option<CodeMemory> {
        let node = node_binary()?;
        let mut env = vec![
            (
                "HERON_CBM_FAKE_CONFIG".to_string(),
                self.config.display().to_string(),
            ),
            (
                "HERON_CBM_FAKE_LOG".to_string(),
                self.log.display().to_string(),
            ),
        ];
        env.extend(
            extra_env
                .iter()
                .map(|(key, value)| (key.to_string(), value.to_string())),
        );
        Some(CodeMemory::with_launch(
            node,
            vec![self.script.display().to_string()],
            env,
        ))
    }

    fn entries(&self) -> Vec<Value> {
        fs::read_to_string(&self.log)
            .unwrap_or_default()
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect()
    }
}

fn node_binary() -> Option<PathBuf> {
    let probe = Command::new("node")
        .arg("-p")
        .arg("process.execPath")
        .output();
    let Ok(probe) = probe else {
        eprintln!("skipping code_memory protocol test: node is required");
        return None;
    };
    if !probe.status.success() {
        eprintln!("skipping code_memory protocol test: node is required");
        return None;
    }
    let node = PathBuf::from(String::from_utf8_lossy(&probe.stdout).trim());
    node.is_file().then_some(node)
}

fn location(path: &str, start: u32, end: u32, symbol: &str, score: f64) -> CodeLocation {
    CodeLocation {
        path: path.to_string(),
        start_line: start,
        end_line: end,
        symbol: symbol.to_string(),
        kind: "function".to_string(),
        reason: "codebase-memory-mcp".to_string(),
        score,
    }
}

mod binary;
mod client;
mod outline;
mod paths;
mod session;
