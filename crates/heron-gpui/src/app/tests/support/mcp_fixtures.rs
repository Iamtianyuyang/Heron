use super::super::*;

pub(crate) const ALGORITHM_MANIFEST: &str =
    "schema_version: \"0.1\"\nname: Algorithm fixture\ncode_roots:\n  - code\n";

pub(crate) fn setup_algorithm_project() -> Fixture {
    let temp = tempdir().unwrap();
    let project = temp.path().join("project");
    let data = temp.path().join("data");
    fs::create_dir_all(project.join("code/tests")).unwrap();
    fs::create_dir_all(project.join("theory")).unwrap();
    fs::write(project.join("project.yaml"), ALGORITHM_MANIFEST).unwrap();
    fs::write(
        project.join("code/ddpm.py"),
        concat!(
            "\"\"\"Denoising diffusion.\"\"\"\n\n",
            "def diffuse(\n",
            "    x: int,\n",
            "    steps: int = 2,\n",
            ") -> int:\n",
            "    \"\"\"Diffuse a sample.\n\n",
            "    Theory: theory/algorithm.md#forward-process\n",
            "    Validation: code/tests/test_ddpm.py::test_diffuse\n",
            "    \"\"\"\n",
            "    return x + steps\n",
        ),
    )
    .unwrap();
    fs::write(
        project.join("code/partial.py"),
        concat!(
            "\"\"\"Partially linked module.\"\"\"\n",
            "def prepare():\n",
            "    \"\"\"Prepare.\n\n",
            "    Theory: theory/algorithm.md\n",
            "    \"\"\"\n",
            "    return 1\n",
        ),
    )
    .unwrap();
    fs::write(
        project.join("code/pending.py"),
        "def helper():\n    return 1\n",
    )
    .unwrap();
    fs::write(project.join("code/__init__.py"), "").unwrap();
    fs::write(project.join("code/notes.txt"), "implementation notes\n").unwrap();
    fs::write(
        project.join("theory/algorithm.md"),
        "# Algorithm\n\n## Forward process\n\nDiffusion theory.\n",
    )
    .unwrap();
    fs::write(
        project.join("code/tests/test_ddpm.py"),
        "# validation\n\ndef test_diffuse():\n    assert diffuse(1, 2) == 3\n",
    )
    .unwrap();
    Fixture {
        _temp: temp,
        project,
        data,
    }
}

pub(crate) fn open_algorithm_window<'a>(
    cx: &'a mut TestAppContext,
    fixture: &Fixture,
) -> (Entity<HeronApp>, &'a mut VisualTestContext) {
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let (app, cx) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    (app, cx)
}

pub(crate) const GPUI_CODE_MEMORY_SERVER: &str = r#"const fs = require("fs");
const readline = require("readline");
const logPath = process.env.HERON_GPUI_MCP_LOG;
const delayMs = Number(process.env.HERON_GPUI_MCP_DELAY_MS || 0);
const outlineDelayMs = Number(process.env.HERON_GPUI_MCP_OUTLINE_DELAY_MS || 0);
const log = (entry) => {
  if (logPath) fs.appendFileSync(logPath, JSON.stringify(entry) + "\n");
};
log({ event: "start" });
const send = (message) => process.stdout.write(JSON.stringify(message) + "\n");
const payload = (value) => ({
  content: [{ type: "text", text: JSON.stringify(value) }],
  isError: false,
});
const project = () => ({
  projects: [{ name: "gpui-index", root_path: process.cwd() }],
  total: 1,
  has_more: false,
});
const outlineFor = (file) => {
  if (file.endsWith("empty.cu")) {
    return { cols: ["name", "label", "lines", "qn"], rows: [], has_more: false };
  }
  if (file.endsWith(".cu") || file.endsWith(".cuh")) {
    return {
      cols: ["name", "label", "lines", "qn"],
      rows: [
        ["Kernel", "Struct", "1-5", "src.kernel.Kernel"],
        ["launch", "Method", "2-4", "src.kernel.Kernel.launch"],
        ["softmax_kernel", "Function", "7-9", "src.kernel.softmax_kernel"],
      ],
      has_more: false,
    };
  }
  if (file.endsWith("src/model.py")) {
    return {
      cols: ["name", "label", "lines", "qn"],
      rows: [
        ["Model", "Class", "1-3", "src.model.Model"],
        ["forward", "Method", "2-3", "src.model.Model.forward"],
      ],
      has_more: false,
    };
  }
  if (file.endsWith("src/other.py")) {
    return {
      cols: ["name", "label", "lines", "qn"],
      rows: [["Other", "Class", "1-1", "src.other.Other"]],
      has_more: false,
    };
  }
  if (file.endsWith("code/ddpm.py")) {
    return {
      cols: ["name", "label", "lines", "qn"],
      rows: [["diffuse", "Function", "3-12", "code.ddpm.diffuse"]],
      has_more: false,
    };
  }
  return { cols: ["name", "label", "lines", "qn"], rows: [], has_more: false };
};
const lines = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
lines.on("line", (line) => {
  if (!line.trim()) return;
  const message = JSON.parse(line);
  if (message.method === "initialize") {
    log({ event: "initialize" });
    send({
      jsonrpc: "2.0",
      id: message.id,
      result: {
        protocolVersion: "2024-11-05",
        serverInfo: { name: "codebase-memory-mcp", version: "gpui-test" },
        capabilities: { tools: {} },
      },
    });
    return;
  }
  if (message.method === "notifications/initialized") return;
  if (message.method === "tools/call") {
    const { name } = message.params;
    const args = message.params.arguments || {};
    log({
      event: "tool",
      name,
      query: args.query || null,
      file_path: args.file_path || null,
      paths: args.paths || null,
      offset: args.offset ?? null,
    });
    if (name === "list_projects") {
      send({ jsonrpc: "2.0", id: message.id, result: payload(project()) });
      return;
    }
    if (name === "check_index_coverage") {
      const paths = Array.isArray(args.paths) ? args.paths : [];
      const response = payload({
        paths: paths.map((file) => ({
          requested_path: file,
          status: "no_recorded_issue",
          freshness: "metadata_match",
        })),
      });
      send({ jsonrpc: "2.0", id: message.id, result: response });
      return;
    }
    if (name === "get_file_outline") {
      const file = String(args.file_path || "");
      if (file.endsWith("fail.cu")) {
        const error = {
          content: [{ type: "text", text: JSON.stringify({ error: "outline unavailable" }) }],
          isError: true,
        };
        send({ jsonrpc: "2.0", id: message.id, result: error });
        return;
      }
      const response = payload(outlineFor(file));
      const respond = () => send({ jsonrpc: "2.0", id: message.id, result: response });
      if (outlineDelayMs > 0) setTimeout(respond, outlineDelayMs);
      else respond();
      return;
    }
    if (name === "search_graph") {
      const response = payload({
        cols: ["qn", "label", "file", "lines", "rank"],
        rows: [["public.code.related.run", "Function", "code/related.py", "3-5", -1]],
      });
      const respond = () => send({ jsonrpc: "2.0", id: message.id, result: response });
      if (delayMs > 0) setTimeout(respond, delayMs);
      else respond();
      return;
    }
    const result = name === "search_code"
      ? payload({ cols: ["qn", "label", "file", "lines", "matches"], rows: [] })
      : { content: [{ type: "text", text: JSON.stringify({ error: "unknown tool" }) }], isError: true };
    send({ jsonrpc: "2.0", id: message.id, result });
  }
});
const finish = () => {
  log({ event: "exit" });
};
lines.on("close", finish);
process.stdin.on("end", finish);
"#;

pub(crate) fn code_memory_node() -> Option<PathBuf> {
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

pub(crate) fn write_gpui_code_memory_server(directory: &Path) -> PathBuf {
    let script = directory.join("gpui-code-memory-mcp.cjs");
    fs::write(&script, GPUI_CODE_MEMORY_SERVER).unwrap();
    script
}

pub(crate) fn code_memory_fixture(
    directory: &Path,
    extra_env: &[(&str, &str)],
) -> Option<(Arc<CodeMemory>, PathBuf)> {
    let node = code_memory_node()?;
    let script = write_gpui_code_memory_server(directory);
    let log = directory.join("gpui-code-memory.ndjson");
    let mut env = vec![
        ("HERON_GPUI_MCP_LOG".to_string(), log.display().to_string()),
        ("HERON_GPUI_MCP_DELAY_MS".to_string(), "0".to_string()),
    ];
    env.extend(
        extra_env
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string())),
    );
    let memory = Arc::new(CodeMemory::with_launch(
        node,
        vec![script.display().to_string()],
        env,
    ));
    Some((memory, log))
}

pub(crate) fn open_code_memory_window<'a>(
    cx: &'a mut TestAppContext,
    fixture: &Fixture,
    memory: Arc<CodeMemory>,
) -> (Entity<HeronApp>, &'a mut VisualTestContext) {
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let (app, cx) = cx.add_window_view(move |_, cx| {
        HeronApp::new_with_code_memory(Some(project), data, memory, cx)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    (app, cx)
}

pub(crate) fn read_code_memory_log(path: &Path) -> Vec<serde_json::Value> {
    fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect()
}

pub(crate) fn clear_code_memory_log(path: &Path) {
    let _ = fs::remove_file(path);
}

pub(crate) fn wait_code_memory_log(
    path: &Path,
    predicate: impl Fn(&[serde_json::Value]) -> bool,
) -> Vec<serde_json::Value> {
    // 15 秒：并行跑整个工作区时子进程可能超过 5 秒才写出第一行日志。
    for _ in 0..600 {
        let entries = read_code_memory_log(path);
        if predicate(&entries) {
            return entries;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    panic!(
        "timed out waiting for code-memory log at {}: {:?}",
        path.display(),
        read_code_memory_log(path)
    );
}

pub(crate) fn close_code_memory_app(
    cx: &mut VisualTestContext,
    app: &Entity<HeronApp>,
    log: &Path,
) {
    clear_code_memory_log(log);
    app.update(cx, |app, _| app.reset_algorithms_for_project());
    let stopped = wait_code_memory_log(log, |entries| {
        entries.iter().any(|entry| entry["event"] == "exit")
    });
    assert!(
        !stopped.iter().any(|entry| entry["event"] == "start"),
        "resetting the project must stop the old MCP session without respawning it"
    );
    app.update(cx, |app, _| {
        if let Some(mut session) = app.session.take() {
            session.close().expect("close outline session");
        }
    });
}

pub(crate) fn enter_algorithms_view(cx: &mut VisualTestContext, app: &Entity<HeronApp>) {
    click(cx, "btn-view-algorithms");
    pump_visual_until(cx, app, |app| {
        app.center_view == CenterView::Algorithms
            && app.algorithm_ui.index.is_some()
            && !app.algorithm_ui.loading
    });
}

pub(crate) fn close_mcp_app(cx: &mut VisualTestContext, app: &Entity<HeronApp>) {
    app.update(cx, |app, _| {
        app.mcp_ui.field.clear_input_focus();
        if let Some(mut session) = app.session.take() {
            session.close().expect("close mcp session");
        }
    });
}

#[track_caller]
pub(crate) fn pump_mcp_until(
    cx: &mut VisualTestContext,
    app: &Entity<HeronApp>,
    mut predicate: impl FnMut(&HeronApp) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        cx.run_until_parked();
        if app.read_with(&*cx, |app, _| predicate(app)) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for MCP desktop channel work"
        );
        cx.executor().advance_clock(Duration::from_millis(120));
        std::thread::sleep(Duration::from_millis(20));
    }
}

pub(crate) fn wait_mcp_result(server: &heron_mcp::Server, request_id: &str) -> serde_json::Value {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Ok(result) = server.channel().result(request_id) {
            return result;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for MCP server to accept the approved result"
        );
        std::thread::sleep(Duration::from_millis(25));
    }
}
