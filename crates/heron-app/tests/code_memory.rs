use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use heron_app::{CodeMemory, BINARY_ENV, BINARY_STEM, CACHE_ENV};
use tempfile::tempdir;

const SERVER: &str = r#"const readline = require("readline");
const send = (message) => process.stdout.write(JSON.stringify(message) + "\n");
const payload = (value) => ({
  content: [{ type: "text", text: JSON.stringify(value) }],
  isError: false,
});
const outline = {
  cols: ["name", "label", "lines", "qn"],
  rows: [["run", "Function", "2-5", "public.code.sample.run"]],
  total: 1,
  has_more: false,
  next_offset: null,
};
const project = () => ({
  projects: [{ name: "public-index", root_path: process.cwd() }],
  total: 1,
  has_more: false,
});
const lines = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
lines.on("line", (line) => {
  if (!line.trim()) return;
  const message = JSON.parse(line);
  if (message.method === "initialize") {
    send({
      jsonrpc: "2.0",
      id: message.id,
      result: {
        protocolVersion: "2024-11-05",
        serverInfo: { name: "codebase-memory-mcp", version: "public-test" },
        capabilities: { tools: {} },
      },
    });
    return;
  }
  if (message.method === "notifications/initialized") return;
  if (message.method === "tools/call") {
    const { name, arguments: args } = message.params;
    let result;
    if (name === "list_projects") result = payload(project());
    else if (name === "check_index_coverage") {
      result = payload({
        project: args.project,
        paths: args.paths.map((file) => ({
          requested_path: file,
          status: "no_recorded_issue",
          freshness: "metadata_match",
        })),
      });
    } else if (name === "get_file_outline") {
      result = payload({ ...outline, offset: 0, limit: args.limit || 200, returned: 1 });
    } else if (name === "search_graph") {
      result = payload({
        cols: ["qn", "label", "file", "lines", "rank"],
        rows: [["public.code.sample.run", "Function", "code/sample.py", "2-5", -1]],
      });
    } else if (name === "search_code") {
      result = payload({ cols: ["qn", "label", "file", "lines", "matches"], rows: [] });
    } else {
      result = { content: [{ type: "text", text: JSON.stringify({ error: "unknown tool" }) }], isError: true };
    }
    send({ jsonrpc: "2.0", id: message.id, result });
  }
});
"#;

fn node_binary() -> Option<PathBuf> {
    let probe = Command::new("node")
        .arg("-p")
        .arg("process.execPath")
        .output()
        .ok()?;
    if !probe.status.success() {
        return None;
    }
    let node = PathBuf::from(String::from_utf8_lossy(&probe.stdout).trim());
    node.is_file().then_some(node)
}

fn write_server(directory: &Path) -> PathBuf {
    let script = directory.join("public-mcp.cjs");
    fs::write(&script, SERVER).unwrap();
    script
}

#[test]
fn public_service_exposes_prepare_outline_and_locate() {
    assert_eq!(BINARY_STEM, "codebase-memory-mcp");
    assert_eq!(BINARY_ENV, "HERON_CODE_MEMORY_BIN");
    assert_eq!(CACHE_ENV, "HERON_CODE_MEMORY_CACHE_DIR");
    let Some(node) = node_binary() else {
        eprintln!("skipping public code_memory integration test: node is required");
        return;
    };
    let directory = tempdir().unwrap();
    let root = directory.path().join("project");
    fs::create_dir_all(root.join("code")).unwrap();
    let script = write_server(directory.path());
    let memory = CodeMemory::with_launch(node, vec![script.display().to_string()], vec![]);

    let status = memory.prepare(Some(&root));
    assert!(status.available);
    assert!(status.indexed);
    assert!(!status.indexing);
    assert_eq!(status.version.as_deref(), Some("public-test"));
    assert_eq!(status.project.as_deref(), Some("public-index"));

    let outline = memory.outline(&root, "code/sample.py").unwrap();
    assert!(!outline.truncated);
    assert_eq!(outline.symbols.len(), 1);
    assert_eq!(outline.symbols[0].name, "run");
    assert_eq!(outline.symbols[0].line, 2);
    assert_eq!(outline.symbols[0].end_line, 5);
    assert_eq!(outline.symbols[0].depth, 0);

    let locations = memory.locate(&root, "run", Some(3)).unwrap();
    assert_eq!(locations.len(), 1);
    assert_eq!(locations[0].path, "code/sample.py");
    assert_eq!(locations[0].symbol, "run");
    assert_eq!(locations[0].start_line, 2);
    assert_eq!(locations[0].end_line, 5);

    assert!(memory.outline(&root, "../outside.py").is_err());
    memory.stop();
}

#[test]
fn public_service_reports_missing_binary_without_spawning() {
    let directory = tempdir().unwrap();
    let root = directory.path().join("project");
    fs::create_dir_all(&root).unwrap();
    let memory = CodeMemory::with_launch(
        directory.path().join("missing-codebase-memory-mcp"),
        vec![],
        vec![],
    );
    let status = memory.prepare(Some(&root));
    assert!(!status.available);
    assert!(!status.indexed);
    assert!(status
        .error
        .as_deref()
        .is_some_and(|message| message.contains("未找到")));
    assert!(memory.outline(&root, "code/sample.py").is_err());
}
