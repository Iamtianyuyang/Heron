use super::*;

#[test]
fn reports_tool_errors_without_killing_session_and_cleans_up_child() {
    let fixture = Fixture::new(json!({
        "existing_project": "existing-index",
        "outline_error": "code/broken.py",
        "fail_graph": true,
        "fail_code": true
    }));
    let Some(memory) = fixture.memory() else {
        return;
    };
    let error = memory.outline(&fixture.root, "code/broken.py").unwrap_err();
    assert!(error.contains("outline failed"), "{error}");
    // The same session is still usable after a tool-level error.
    assert!(memory.locate(&fixture.root, "softmax", Some(3)).is_err());
    assert!(memory.outline(&fixture.root, "code/a.py").is_ok());

    memory.stop();
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        if fixture
            .entries()
            .iter()
            .any(|entry| entry["event"] == "exit")
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the helper process did not exit after stop"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    // A later call starts a fresh session.
    let starts_before = fixture
        .entries()
        .iter()
        .filter(|entry| entry["event"] == "start")
        .count();
    assert!(memory.outline(&fixture.root, "code/a.py").is_ok());
    let starts_after = fixture
        .entries()
        .iter()
        .filter(|entry| entry["event"] == "start")
        .count();
    assert!(starts_after > starts_before);
    drop(memory);
}

#[test]
fn stop_cancels_inflight_request_without_reopening_session() {
    let fixture = Fixture::new(json!({
        "existing_project": "existing-index",
        "search_graph_delay_ms": 5000
    }));
    let Some(memory) = fixture.memory() else {
        return;
    };
    let memory = std::sync::Arc::new(memory);
    let root = fixture.root.clone();
    let worker = std::sync::Arc::clone(&memory);
    let handle = std::thread::spawn(move || worker.locate(&root, "softmax", Some(3)));
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        if fixture
            .entries()
            .iter()
            .any(|entry| entry["event"] == "tool" && entry["name"] == "search_graph")
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the delayed search request did not start"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    let stopped = Instant::now();
    memory.stop();
    assert!(
        stopped.elapsed() < Duration::from_secs(1),
        "stop blocked for {:?}",
        stopped.elapsed()
    );
    let error = handle
        .join()
        .expect("request thread should finish")
        .expect_err("stop should cancel the in-flight request");
    assert!(error.contains("已取消"), "{error}");
    std::thread::sleep(Duration::from_millis(100));
    let entries = fixture.entries();
    assert_eq!(
        entries
            .iter()
            .filter(|entry| entry["event"] == "start")
            .count(),
        1,
        "the cancelled request must not respawn the MCP child"
    );
    assert!(entries.iter().any(|entry| entry["event"] == "exit"));
    assert!(!entries
        .iter()
        .any(|entry| { entry["event"] == "tool" && entry["name"] == "search_code" }));
}

#[test]
fn stop_during_initialization_releases_prepare_promptly() {
    let fixture = Fixture::new(json!({
        "existing_project": "existing-index",
        "initialize_delay_ms": 5000
    }));
    let Some(memory) = fixture.memory() else {
        return;
    };
    let memory = std::sync::Arc::new(memory);
    let root = fixture.root.clone();
    let worker = std::sync::Arc::clone(&memory);
    let handle = std::thread::spawn(move || worker.prepare(Some(&root)));
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        if fixture
            .entries()
            .iter()
            .any(|entry| entry["event"] == "initialize")
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the delayed initialize request did not start"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    let stopped = Instant::now();
    memory.stop();
    assert!(
        stopped.elapsed() < Duration::from_secs(1),
        "stop blocked for {:?}",
        stopped.elapsed()
    );
    let status = handle.join().expect("prepare thread should finish");
    assert!(status.available);
    assert!(status.error.as_deref().unwrap_or("").contains("已取消"));
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let entries = fixture.entries();
        if entries.iter().any(|entry| entry["event"] == "exit") {
            assert_eq!(
                entries
                    .iter()
                    .filter(|entry| entry["event"] == "start")
                    .count(),
                1,
                "cancelled initialization must not respawn the MCP child"
            );
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the helper process did not exit after cancellation"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn missing_binary_reports_unavailable_and_does_not_spawn() {
    let directory = tempfile::tempdir().unwrap();
    let memory = CodeMemory::with_launch(
        directory.path().join("does-not-exist"),
        Vec::new(),
        Vec::new(),
    );
    let status = memory.prepare(Some(directory.path()));
    assert!(!status.available);
    assert!(!status.indexed);
    assert!(status.error.as_deref().unwrap_or("").contains("未找到"));
    assert!(memory
        .outline(directory.path(), "code/a.py")
        .unwrap_err()
        .contains("未找到 codebase-memory-mcp"));
    assert!(memory.locate(directory.path(), "softmax", None).is_err());
}

#[test]
fn rejects_invalid_queries_and_paths_without_network() {
    let fixture = Fixture::new(json!({"existing_project": "existing-index"}));
    let Some(memory) = fixture.memory() else {
        return;
    };
    assert!(memory
        .locate(&fixture.root, "   ", Some(5))
        .unwrap()
        .is_empty());
    assert!(memory.outline(&fixture.root, "").is_err());
    assert!(memory.outline(&fixture.root, "/absolute.py").is_err());
    assert!(memory.outline(&fixture.root, "code/../up.py").is_err());
    assert!(memory.outline(&fixture.root, "code/%2e%2e/up.py").is_err());
    assert!(memory.outline(&fixture.root, "code\\a.py").is_err());
    assert!(memory.outline(&fixture.root, ".git/config").is_err());
    // Keep the fixture's temp directory alive until the session stops.
    memory.stop();
    drop(memory);
    let _ = &fixture.directory;
}

#[test]
fn stop_is_idempotent_and_drops_project_cache() {
    let fixture = Fixture::new(json!({"existing_project": "existing-index"}));
    let Some(memory) = fixture.memory() else {
        return;
    };
    assert!(memory.outline(&fixture.root, "code/a.py").is_ok());
    memory.stop();
    memory.stop();
    assert!(memory.cached_project_name(&fixture.root).is_none());
    assert!(memory.outline(&fixture.root, "code/a.py").is_ok());
    memory.stop();
    drop(memory);
    let _ = &fixture.directory;
}

#[test]
fn refresh_starts_async_reindex_for_existing_project() {
    let fixture = Fixture::new(json!({"existing_project": "existing-index"}));
    let Some(memory) = fixture.memory() else {
        return;
    };
    let status = memory.refresh(&fixture.root);
    assert!(status.available);
    assert!(status.indexing);
    assert_eq!(status.project.as_deref(), Some("existing-index"));
    let entries = fixture.entries();
    assert!(entries.iter().any(|entry| {
        entry["event"] == "tool"
            && entry["name"] == "index_repository"
            && entry["args"]["async"] == Value::Bool(true)
            && entry["args"]["name"] == "existing-index"
    }));
    memory.stop();
    drop(memory);
    let _ = &fixture.directory;
}

#[test]
fn discovers_binary_from_path_before_user_locations() {
    let directory = tempfile::tempdir().unwrap();
    let name = format!("{BINARY_STEM}{}", std::env::consts::EXE_SUFFIX);
    let home = directory.path().join("home");
    let home_bin = home.join(".local").join("bin").join(&name);
    fs::create_dir_all(home_bin.parent().unwrap()).unwrap();
    fs::write(&home_bin, b"home").unwrap();
    let path_dir = directory.path().join("path-bin");
    fs::create_dir_all(&path_dir).unwrap();
    let path_bin = path_dir.join(&name);
    fs::write(&path_bin, b"path").unwrap();
    let path_var = std::env::join_paths([path_dir.as_os_str()]).unwrap();
    assert_eq!(
        discover_binary_from(
            None,
            Some(path_var.as_os_str()),
            Some(home.as_os_str()),
            None
        ),
        Some(path_bin)
    );
    let override_bin = directory.path().join("override-bin");
    fs::write(&override_bin, b"override").unwrap();
    assert_eq!(
        discover_binary_from(
            Some(override_bin.as_os_str()),
            Some(path_var.as_os_str()),
            Some(home.as_os_str()),
            None
        ),
        Some(override_bin)
    );
}

#[test]
fn forwards_cache_environment_to_cbm_cache_dir() {
    let fixture = Fixture::new(json!({"existing_project": "existing-index"}));
    let cache = fixture.directory.path().join("cbm-cache");
    let cache_text = cache.display().to_string();
    let Some(memory) = fixture.memory_with_env(&[(CACHE_ENV, cache_text.as_str())]) else {
        return;
    };
    let status = memory.prepare(Some(&fixture.root));
    assert!(status.available);
    let entries = fixture.entries();
    let start = entries
        .iter()
        .find(|entry| entry["event"] == "start")
        .unwrap();
    assert_eq!(start["cache"], json!(cache_text));
    if std::env::var_os("CBM_RUNTIME_DIR").is_none() {
        assert_eq!(start["runtime"], json!(cache_text));
    }
    memory.stop();
    drop(memory);
    let _ = &fixture.directory;
}

#[test]
fn isolated_cache_respects_an_explicit_runtime_directory() {
    let fixture = Fixture::new(json!({"existing_project": "existing-index"}));
    let cache = fixture.directory.path().join("cache").display().to_string();
    let runtime = fixture
        .directory
        .path()
        .join("runtime")
        .display()
        .to_string();
    let Some(memory) =
        fixture.memory_with_env(&[(CACHE_ENV, &cache), ("CBM_RUNTIME_DIR", &runtime)])
    else {
        return;
    };
    assert!(memory.prepare(Some(&fixture.root)).available);
    memory.stop();
    let entries = fixture.entries();
    let start = entries
        .iter()
        .find(|entry| entry["event"] == "start")
        .unwrap();
    assert_eq!(start["cache"], json!(cache));
    assert_eq!(start["runtime"], json!(runtime));
}

#[test]
fn reports_index_failure_in_prepare_status() {
    let fixture = Fixture::new(json!({"index_failure": "disk full"}));
    let Some(memory) = fixture.memory() else {
        return;
    };
    let status = memory.prepare(Some(&fixture.root));
    assert!(status.available);
    assert!(!status.indexed);
    assert!(!status.indexing);
    assert!(
        status.error.as_deref().unwrap_or("").contains("disk full"),
        "{status:?}"
    );
    memory.stop();
    drop(memory);
    let _ = &fixture.directory;
}

#[test]
fn recovers_after_broken_transport_message() {
    let fixture = Fixture::new(json!({
        "existing_project": "existing-index",
        "bad_json_once": true,
        "outlines": {
            "code/a.py": {
                "cols": ["name", "label", "lines", "qn"],
                "rows": [["run", "Function", "1-2", "p.code.a.run"]],
                "total": 1
            }
        }
    }));
    let Some(memory) = fixture.memory() else {
        return;
    };
    let error = memory.outline(&fixture.root, "code/a.py").unwrap_err();
    assert!(error.contains("无法解析"), "{error}");
    let outline = memory.outline(&fixture.root, "code/a.py").unwrap();
    assert_eq!(outline.symbols.len(), 1);
    assert_eq!(outline.symbols[0].name, "run");
    let starts = fixture
        .entries()
        .iter()
        .filter(|entry| entry["event"] == "start")
        .count();
    assert_eq!(starts, 2);
    memory.stop();
    drop(memory);
    let _ = &fixture.directory;
}

#[test]
fn retries_once_when_indexed_project_disappears() {
    let fixture = Fixture::new(json!({
        "existing_project": "existing-index",
        "reject_once": true,
        "outlines": {
            "code/a.py": {
                "cols": ["name", "label", "lines", "qn"],
                "rows": [["run", "Function", "1-2", "p.code.a.run"]],
                "total": 1
            }
        }
    }));
    let Some(memory) = fixture.memory() else {
        return;
    };
    let outline = memory.outline(&fixture.root, "code/a.py").unwrap();
    assert_eq!(outline.symbols[0].name, "run");
    let entries = fixture.entries();
    assert_eq!(
        entries
            .iter()
            .filter(|entry| entry["event"] == "start")
            .count(),
        2
    );
    assert_eq!(
        entries
            .iter()
            .filter(|entry| { entry["event"] == "tool" && entry["name"] == "get_file_outline" })
            .count(),
        2
    );
    memory.stop();
    drop(memory);
    let _ = &fixture.directory;
}

#[test]
fn ignores_reported_projects_with_a_different_root() {
    let fixture = Fixture::new(json!({
        "existing_project": "existing-index",
        "reported_root": "/some/other/project",
        "outlines": {
            "code/a.py": {
                "cols": ["name", "label", "lines", "qn"],
                "rows": [["run", "Function", "1-2", "p.code.a.run"]],
                "total": 1
            }
        }
    }));
    let Some(memory) = fixture.memory() else {
        return;
    };
    let expected = deterministic_name(&fixture.root);
    assert_ne!(expected, "existing-index");
    let outline = memory.outline(&fixture.root, "code/a.py").unwrap();
    assert_eq!(outline.symbols[0].name, "run");
    let entries = fixture.entries();
    assert!(entries.iter().any(|entry| {
        entry["event"] == "tool"
            && entry["name"] == "index_repository"
            && entry["args"]["async"] == Value::Bool(true)
            && entry["args"]["name"] == expected.as_str()
    }));
    let outline_call = entries
        .iter()
        .find(|entry| entry["event"] == "tool" && entry["name"] == "get_file_outline")
        .unwrap();
    assert_eq!(outline_call["args"]["project"], json!(expected));
    memory.stop();
    drop(memory);
    let _ = &fixture.directory;
}

#[test]
fn paginates_outline_and_caps_results_at_3000_symbols() {
    let rows: Vec<Value> = (1..=3005)
        .map(|index| {
            json!([
                format!("sym_{index}"),
                "Function",
                (index * 2).to_string(),
                format!("p.code.big.sym_{index}")
            ])
        })
        .collect();
    let fixture = Fixture::new(json!({
        "existing_project": "existing-index",
        "outlines": {
            "code/big.py": {
                "cols": ["name", "label", "lines", "qn"],
                "rows": rows,
                "total": 3005
            }
        }
    }));
    let Some(memory) = fixture.memory() else {
        return;
    };
    let outline = memory.outline(&fixture.root, "code/big.py").unwrap();
    assert_eq!(outline.symbols.len(), MAX_OUTLINE_SYMBOLS);
    assert!(outline.truncated);
    assert_eq!(outline.symbols[0].name, "sym_1");
    assert_eq!(outline.symbols[0].line, 2);
    assert_eq!(
        outline.symbols[MAX_OUTLINE_SYMBOLS - 1].name,
        format!("sym_{MAX_OUTLINE_SYMBOLS}")
    );
    let offsets: Vec<u64> = fixture
        .entries()
        .iter()
        .filter(|entry| entry["event"] == "tool" && entry["name"] == "get_file_outline")
        .filter_map(|entry| entry["args"]["offset"].as_u64())
        .collect();
    assert_eq!(offsets.first(), Some(&0));
    assert_eq!(offsets.last(), Some(&2800));
    assert_eq!(offsets.len(), 15);
    memory.stop();
    drop(memory);
    let _ = &fixture.directory;
}

#[test]
fn clamps_location_limit_and_orders_graph_matches() {
    let rows: Vec<Value> = (0..10)
        .map(|index| {
            json!([
                format!("p.code.file{index}.run"),
                "Function",
                format!("code/file{index}.py"),
                "1-2",
                -index
            ])
        })
        .collect();
    let fixture = Fixture::new(json!({
        "existing_project": "existing-index",
        "graph": {
            "cols": ["qn", "label", "file", "lines", "rank"],
            "rows": rows
        }
    }));
    let Some(memory) = fixture.memory() else {
        return;
    };
    let one = memory
        .locate(&fixture.root, "softmax scaling", Some(0))
        .unwrap();
    assert_eq!(one.len(), 1);
    assert_eq!(one[0].path, "code/file0.py");
    let eight = memory
        .locate(&fixture.root, "softmax scaling", Some(99))
        .unwrap();
    assert_eq!(eight.len(), MAX_LOCATIONS);
    let paths: Vec<&str> = eight.iter().map(|item| item.path.as_str()).collect();
    assert_eq!(paths[0], "code/file0.py");
    assert_eq!(paths[7], "code/file7.py");
    memory.stop();
    drop(memory);
    let _ = &fixture.directory;
}

fn run_reader_script(script: &str) -> Option<ServerEvent> {
    let node = node_binary()?;
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("reader.cjs");
    fs::write(&path, script).unwrap();
    let mut child = Command::new(&node)
        .arg(&path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let stdout = child.stdout.take().unwrap();
    let (sender, receiver) = mpsc::channel();
    reader_loop(stdout, sender);
    let event = receiver
        .recv_timeout(Duration::from_secs(10))
        .expect("reader event");
    let _ = heron_process::wait_with_timeout(&mut child, Duration::from_secs(3));
    Some(event)
}

#[test]
fn reader_rejects_invalid_utf8_and_malformed_json() {
    let Some(ServerEvent::Broken(utf8)) =
        run_reader_script("process.stdout.write(Buffer.from([0xff, 0xfe, 0x0a]));")
    else {
        return;
    };
    assert!(utf8.contains("无效 UTF-8"), "{utf8}");
    let Some(ServerEvent::Broken(json)) = run_reader_script("process.stdout.write('not-json\\n');")
    else {
        panic!("malformed JSON should produce a broken-reader event");
    };
    assert!(json.contains("无法解析"), "{json}");
}

#[test]
fn reader_rejects_messages_over_eight_megabytes() {
    let script = format!(
        "process.stdout.write(Buffer.alloc({}, 0x61));",
        MAX_MESSAGE_BYTES + 16
    );
    let Some(ServerEvent::Broken(message)) = run_reader_script(&script) else {
        return;
    };
    assert!(message.contains("8 MiB"), "{message}");
}

fn session_for_script(script: &str) -> Option<(Session, tempfile::TempDir)> {
    let node = node_binary()?;
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().join("project");
    fs::create_dir_all(&root).unwrap();
    let path = directory.path().join("session.cjs");
    fs::write(&path, script).unwrap();
    let mut child = Command::new(&node)
        .arg(&path)
        .current_dir(&root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || reader_loop(stdout, sender));
    let control = Arc::new(SessionControl {
        child: Arc::new(Mutex::new(child)),
        stdin: Arc::new(Mutex::new(Some(stdin))),
    });
    Some((
        Session {
            root,
            control,
            active: None,
            rx: receiver,
            next_id: 1,
            version: None,
        },
        directory,
    ))
}

#[test]
fn request_times_out_waiting_for_matching_response() {
    let Some((mut session, _directory)) = session_for_script(
        "process.stdin.setEncoding('utf8'); process.stdin.on('data', () => {});",
    ) else {
        return;
    };
    let started = Instant::now();
    let error = session
        .request("tools/call", json!({}), Duration::from_millis(200))
        .unwrap_err();
    assert!(matches!(
        error,
        RpcError::Transport(ref message) if message.contains("超时")
    ));
    assert!(started.elapsed() < Duration::from_secs(3));
    drop(session);
}

#[test]
fn request_ignores_notifications_and_unrelated_ids() {
    let Some((mut session, _directory)) = session_for_script(
        r#"let buffer = "";
process.stdin.setEncoding("utf8");
process.stdin.on("data", (chunk) => {
  buffer += chunk;
  const index = buffer.indexOf("\n");
  if (index < 0) return;
  const message = JSON.parse(buffer.slice(0, index));
  process.stdout.write(JSON.stringify({ jsonrpc: "2.0", method: "notifications/progress", params: { progress: 1 } }) + "\n");
  process.stdout.write(JSON.stringify({ jsonrpc: "2.0", id: message.id + 100, result: { wrong: true } }) + "\n");
  process.stdout.write(JSON.stringify({ jsonrpc: "2.0", id: message.id, result: { ok: true, value: 42 } }) + "\n");
});"#,
    ) else {
        return;
    };
    let result = session
        .request("tools/call", json!({}), Duration::from_secs(3))
        .unwrap();
    assert_eq!(result, json!({"ok": true, "value": 42}));
    drop(session);
}
