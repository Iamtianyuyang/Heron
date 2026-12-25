use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

use heron_app::{
    apply_agent_change, AgentContext, AgentEvent, AgentRunRequest, AgentRunToken, AppError,
    PermissionPolicy, Runtime, MAX_AGENT_TEXT_FILE_BYTES, RUNTIME_DEFS,
};
use heron_store::{
    AgentPermissionStatus, AgentRunStatus, Database, NewAgentPermissionRequest, NewAgentRun,
};
use serde_json::Value;
use tempfile::TempDir;
use tokio::sync::mpsc::error::TryRecvError;
use tokio::sync::mpsc::UnboundedReceiver;

const FAKE_ACP: &str = include_str!("../../heron-agent/tests/fixtures/fake_acp_agent.py");

struct Fixture {
    _temp: TempDir,
    root: PathBuf,
    data: PathBuf,
    script: PathBuf,
}

fn python_for_tests() -> PathBuf {
    let mut candidates = Vec::new();
    for key in ["HERON_TEST_PYTHON", "HERON_PYTHON"] {
        if let Some(value) = std::env::var_os(key) {
            candidates.push(PathBuf::from(value));
        }
    }
    if let Some(found) = heron_exec::find_python_on_path() {
        candidates.push(found);
    }
    for name in ["python3", "python"] {
        candidates.push(PathBuf::from(name));
    }
    if let Ok(output) = Command::new("uv").args(["python", "find"]).output() {
        if output.status.success() {
            let found = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if !found.is_empty() {
                candidates.push(PathBuf::from(found));
            }
        }
    }
    for candidate in candidates {
        if Command::new(&candidate)
            .args([
                "-c",
                "import sys; raise SystemExit(0 if sys.version_info >= (3, 9) else 1)",
            ])
            .output()
            .is_ok_and(|output| output.status.success())
        {
            return candidate;
        }
    }
    panic!("real Python 3.9+ is required for Agent tests; set HERON_TEST_PYTHON");
}

fn fixture() -> Fixture {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    let data = temp.path().join("data");
    fs::create_dir_all(root.join("src")).unwrap();
    fs::create_dir_all(&data).unwrap();
    fs::write(
        root.join("project.yaml"),
        "schema_version: \"0.1\"\nname: Demo\n",
    )
    .unwrap();
    fs::write(root.join("src/numerics.py"), "a = 1\n").unwrap();
    let script = data.join("fake_acp_agent.py");
    fs::write(&script, FAKE_ACP).unwrap();
    Fixture {
        _temp: temp,
        root,
        data,
        script,
    }
}

fn request(fixture: &Fixture, prompt: &str) -> AgentRunRequest {
    let mut request = AgentRunRequest::new(Runtime::Acp, python_for_tests(), prompt);
    request.args = vec![fixture.script.display().to_string()];
    request.timeout_secs = 20;
    request
}

fn next_event(receiver: &mut UnboundedReceiver<AgentEvent>, timeout: Duration) -> AgentEvent {
    let deadline = Instant::now() + timeout;
    loop {
        match receiver.try_recv() {
            Ok(event) => return event,
            Err(TryRecvError::Empty) if Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(10));
            }
            Err(TryRecvError::Empty) => panic!("timed out waiting for an Agent event"),
            Err(TryRecvError::Disconnected) => panic!("Agent event channel disconnected"),
        }
    }
}

fn wait_for_kind(
    receiver: &mut UnboundedReceiver<AgentEvent>,
    kind: &str,
    collected: &mut Vec<AgentEvent>,
) -> AgentEvent {
    loop {
        let event = next_event(receiver, Duration::from_secs(20));
        collected.push(event.clone());
        if event.kind == kind {
            return event;
        }
    }
}

fn drain_events(receiver: &mut UnboundedReceiver<AgentEvent>, until_kind: &str) -> Vec<AgentEvent> {
    let mut events = Vec::new();
    loop {
        let event = next_event(receiver, Duration::from_secs(20));
        let finished = event.kind == until_kind;
        events.push(event);
        if finished {
            return events;
        }
    }
}

fn assert_event_owner(events: &[AgentEvent], token: &AgentRunToken) {
    for event in events {
        assert_eq!(event.project_key, token.project_key);
        assert_eq!(event.run_id, token.run_id);
        assert_eq!(event.generation, token.generation);
        assert_eq!(event.token(), *token);
    }
}

#[test]
fn runs_real_acp_agent_and_persists_events_in_order() {
    let fixture = fixture();
    let context = AgentContext::open(&fixture.root, &fixture.data).unwrap();
    let mut receiver = context.subscribe();
    let token = context.start_run(request(&fixture, "hello")).unwrap();
    let detail = context
        .wait_for_run(&token, Duration::from_secs(20))
        .unwrap();
    let events = drain_events(&mut receiver, "finished");
    assert_event_owner(&events, &token);
    assert_eq!(events.first().unwrap().kind, "started");
    let text: String = events
        .iter()
        .filter(|event| event.kind == "text")
        .map(|event| event.value.as_str())
        .collect();
    assert_eq!(text, "stub reply: hello");
    let finished: Value = serde_json::from_str(&events.last().unwrap().value).unwrap();
    assert_eq!(finished["status"], "succeeded");
    assert_eq!(finished["cleanup_confirmed"], true);
    assert_eq!(finished["text"], "stub reply: hello");

    assert_eq!(detail.run.status, AgentRunStatus::Succeeded);
    assert!(detail.run.cleanup_confirmed);
    assert!(detail.run.error.is_none());
    assert_eq!(detail.messages[0].text, "hello");
    assert_eq!(detail.messages[0].role, heron_store::AgentMessageRole::User);
    let persisted_text: String = detail
        .messages
        .iter()
        .filter(|message| message.role == heron_store::AgentMessageRole::Assistant)
        .map(|message| message.text.as_str())
        .collect();
    assert_eq!(persisted_text, "stub reply: hello");
    assert_eq!(context.list_runs(10).unwrap().len(), 1);
    context.ensure_can_close().unwrap();
    context.close().unwrap();
    assert!(context.is_closed());
    assert!(context.start_run(request(&fixture, "after close")).is_err());
}

#[test]
fn permission_response_validates_token_option_and_persists_resolution() {
    let fixture = fixture();
    let context = AgentContext::open(&fixture.root, &fixture.data).unwrap();
    let mut receiver = context.subscribe();
    let token = context
        .start_run(request(&fixture, "ask permission"))
        .unwrap();
    let mut events = Vec::new();
    let permission_event = wait_for_kind(&mut receiver, "permission", &mut events);
    let payload: Value = serde_json::from_str(&permission_event.value).unwrap();
    let permission_id = payload["id"].as_str().unwrap();

    let stale = AgentRunToken {
        generation: token.generation + 1,
        ..token.clone()
    };
    assert!(matches!(
        context.respond_permission(&stale, permission_id, "allow_once"),
        Err(AppError::StaleGeneration { .. })
    ));
    let other_run = AgentRunToken {
        run_id: "other-run".to_string(),
        ..token.clone()
    };
    assert!(context
        .respond_permission(&other_run, permission_id, "allow_once")
        .is_err());
    assert!(context
        .respond_permission(&token, permission_id, "not-offered")
        .is_err());

    let resolved = context
        .respond_permission(&token, permission_id, "allow_once")
        .unwrap();
    assert_eq!(resolved.status, AgentPermissionStatus::Resolved);
    assert_eq!(resolved.selected_option_id.as_deref(), Some("allow_once"));
    assert!(context
        .respond_permission(&token, permission_id, "reject_once")
        .is_err());

    let detail = context
        .wait_for_run(&token, Duration::from_secs(20))
        .unwrap();
    events.extend(drain_events(&mut receiver, "finished"));
    assert_event_owner(&events, &token);
    assert!(events
        .iter()
        .any(|event| event.kind == "diff" && event.value.contains("src/numerics.py")));
    let answer: String = detail
        .messages
        .iter()
        .filter(|message| message.role == heron_store::AgentMessageRole::Assistant)
        .map(|message| message.text.as_str())
        .collect();
    assert!(answer.contains("permission: allow_once"), "{answer}");
    assert_eq!(detail.permissions.len(), 1);
    assert_eq!(
        detail.permissions[0].status,
        AgentPermissionStatus::Resolved
    );
    assert_eq!(
        detail.permissions[0].selected_option_id.as_deref(),
        Some("allow_once")
    );
    assert_eq!(detail.file_changes.len(), 1);
    assert_eq!(detail.file_changes[0].path, "src/numerics.py");
    assert_eq!(
        detail.file_changes[0].status,
        heron_store::AgentFileChangeStatus::Pending
    );
    context.close().unwrap();
}

#[test]
fn rejects_permission_and_keeps_agent_session_settled() {
    let fixture = fixture();
    let context = AgentContext::open(&fixture.root, &fixture.data).unwrap();
    let mut receiver = context.subscribe();
    let token = context
        .start_run(request(&fixture, "ask permission"))
        .unwrap();
    let mut events = Vec::new();
    let permission_event = wait_for_kind(&mut receiver, "permission", &mut events);
    let payload: Value = serde_json::from_str(&permission_event.value).unwrap();
    let permission_id = payload["id"].as_str().unwrap();
    let resolved = context
        .respond_permission(&token, permission_id, "reject_once")
        .unwrap();
    assert_eq!(resolved.selected_option_id.as_deref(), Some("reject_once"));
    let detail = context
        .wait_for_run(&token, Duration::from_secs(20))
        .unwrap();
    assert_eq!(detail.run.status, AgentRunStatus::Succeeded);
    let answer: String = detail
        .messages
        .iter()
        .filter(|message| message.role == heron_store::AgentMessageRole::Assistant)
        .map(|message| message.text.as_str())
        .collect();
    assert!(answer.contains("permission: reject_once"), "{answer}");
    context.ensure_can_close().unwrap();
    context.close().unwrap();
}

#[test]
fn cancels_real_acp_process_and_confirms_cleanup() {
    let fixture = fixture();
    let context = AgentContext::open(&fixture.root, &fixture.data).unwrap();
    let mut receiver = context.subscribe();
    let token = context
        .start_run(request(&fixture, "wait for cancel"))
        .unwrap();
    let mut events = Vec::new();
    wait_for_kind(&mut receiver, "text", &mut events);
    context.cancel_run(&token).unwrap();
    let detail = context
        .wait_for_run(&token, Duration::from_secs(20))
        .unwrap();
    events.extend(drain_events(&mut receiver, "finished"));
    assert_event_owner(&events, &token);
    let finished: Value = serde_json::from_str(&events.last().unwrap().value).unwrap();
    assert_eq!(finished["status"], "canceled");
    assert_eq!(finished["cleanup_confirmed"], true);
    assert_eq!(detail.run.status, AgentRunStatus::Canceled);
    assert!(detail.run.cleanup_confirmed);
    context.ensure_can_close().unwrap();
    context.close().unwrap();
}

#[test]
fn collapses_streaming_diff_updates_and_normalizes_absolute_paths() {
    let fixture = fixture();
    let context = AgentContext::open(&fixture.root, &fixture.data).unwrap();
    let mut receiver = context.subscribe();
    let token = context
        .start_run(request(&fixture, "repeat edit one path"))
        .unwrap();
    let detail = context
        .wait_for_run(&token, Duration::from_secs(20))
        .unwrap();
    let events = drain_events(&mut receiver, "finished");
    assert_eq!(
        events.iter().filter(|event| event.kind == "diff").count(),
        2
    );
    assert_eq!(detail.file_changes.len(), 1);
    assert_eq!(detail.file_changes[0].path, "src/repeated.py");
    assert_eq!(
        detail.file_changes[0].new_text,
        "# final streaming edit\nVALUE = 2\n"
    );

    let second = context
        .start_run(request(&fixture, "create file absolute"))
        .unwrap();
    let second_detail = context
        .wait_for_run(&second, Duration::from_secs(20))
        .unwrap();
    assert_eq!(second_detail.file_changes.len(), 1);
    assert_eq!(
        second_detail.file_changes[0].path,
        "src/agent_created_absolute.py"
    );
    context.close().unwrap();
}

#[test]
fn isolates_events_runs_and_generations_across_projects() {
    let temp = tempfile::tempdir().unwrap();
    let root_a = temp.path().join("a");
    let root_b = temp.path().join("b");
    let data = temp.path().join("data");
    fs::create_dir_all(&root_a).unwrap();
    fs::create_dir_all(&root_b).unwrap();
    fs::create_dir_all(&data).unwrap();
    let script = data.join("fake_acp_agent.py");
    fs::write(&script, FAKE_ACP).unwrap();
    let fixture_a = Fixture {
        _temp: tempfile::tempdir().unwrap(),
        root: root_a,
        data: data.clone(),
        script: script.clone(),
    };
    let fixture_b = Fixture {
        _temp: tempfile::tempdir().unwrap(),
        root: root_b,
        data,
        script,
    };
    let context_a = AgentContext::open(&fixture_a.root, &fixture_a.data).unwrap();
    let context_b = AgentContext::open(&fixture_b.root, &fixture_b.data).unwrap();
    let mut receiver_a = context_a.subscribe();
    let mut receiver_b = context_b.subscribe();
    let token_a = context_a.start_run(request(&fixture_a, "from a")).unwrap();
    context_a
        .wait_for_run(&token_a, Duration::from_secs(20))
        .unwrap();
    let events_a = drain_events(&mut receiver_a, "finished");
    assert_event_owner(&events_a, &token_a);
    assert!(receiver_b.try_recv().is_err());
    assert!(context_b.run_detail(&token_a.run_id).unwrap().is_none());
    assert!(matches!(
        context_b.start_run_for_generation(token_a.generation, request(&fixture_b, "stale")),
        Err(AppError::StaleGeneration { .. })
    ));
    assert!(context_b
        .respond_permission(&token_a, "1", "allow_once")
        .is_err());
    assert!(context_b.cancel_run(&token_a).is_err());

    let token_b = context_b.start_run(request(&fixture_b, "from b")).unwrap();
    context_b
        .wait_for_run(&token_b, Duration::from_secs(20))
        .unwrap();
    let events_b = drain_events(&mut receiver_b, "finished");
    assert_event_owner(&events_b, &token_b);
    assert_ne!(token_a.project_key, token_b.project_key);
    context_a.close().unwrap();
    context_b.close().unwrap();
}

#[test]
fn restart_interrupts_previous_active_runs_and_cancels_permissions() {
    let fixture = fixture();
    let database = Database::open(fixture.data.join("heron.db")).unwrap();
    let state = database.ensure_project(&fixture.root).unwrap();
    database
        .create_agent_run(
            &state.project_key,
            &NewAgentRun {
                id: "crashed-run".to_string(),
                runtime: "acp".to_string(),
                permission_policy: heron_store::AgentPermissionPolicy::Ask,
                prompt: "unfinished".to_string(),
            },
        )
        .unwrap();
    database
        .mark_agent_run_running(&state.project_key, "crashed-run")
        .unwrap();
    database
        .record_agent_permission_request(
            &state.project_key,
            "crashed-run",
            &NewAgentPermissionRequest {
                id: "perm-1".to_string(),
                title: "Edit".to_string(),
                options: vec![heron_store::AgentPermissionOption {
                    id: "allow_once".to_string(),
                    name: "Allow".to_string(),
                    kind: "allow_once".to_string(),
                }],
            },
        )
        .unwrap();
    drop(database);

    let context = AgentContext::open(&fixture.root, &fixture.data).unwrap();
    assert_eq!(context.recovered_runs(), vec!["crashed-run".to_string()]);
    let detail = context.run_detail("crashed-run").unwrap().unwrap();
    assert_eq!(detail.run.status, AgentRunStatus::Interrupted);
    assert!(!detail.run.cleanup_confirmed);
    assert_eq!(
        detail.permissions[0].status,
        AgentPermissionStatus::Canceled
    );
    assert!(context.ensure_can_close().is_err());
    assert_eq!(
        context.unconfirmed_cleanup_run().unwrap().unwrap().id,
        "crashed-run"
    );
    assert!(context
        .start_run(request(&fixture, "blocked until cleanup ack"))
        .is_err());
    let acknowledged = context.acknowledge_cleanup("crashed-run").unwrap();
    assert!(acknowledged.cleanup_confirmed);
    assert!(context.unconfirmed_cleanup_run().unwrap().is_none());
    context.ensure_can_close().unwrap();
    let token = context
        .start_run(request(&fixture, "after recovery"))
        .unwrap();
    let detail = context
        .wait_for_run(&token, Duration::from_secs(20))
        .unwrap();
    assert_eq!(detail.run.status, AgentRunStatus::Succeeded);
    assert_eq!(context.clear_history().unwrap(), 2);
    assert!(context.list_runs(10).unwrap().is_empty());
    context.close().unwrap();
}

#[test]
fn exposes_runtime_definitions_and_validation() {
    assert_eq!(RUNTIME_DEFS.len(), 14);
    assert!(heron_app::detect_local_agents()
        .iter()
        .all(|agent| !agent.id.is_empty() && !agent.command.is_empty()));
    for runtime in [
        Runtime::Acp,
        Runtime::Codex,
        Runtime::CodexAppServer,
        Runtime::Claude,
        Runtime::OpenCode,
        Runtime::Kimi,
        Runtime::Gemini,
        Runtime::Qwen,
        Runtime::Copilot,
        Runtime::Goose,
        Runtime::Droid,
        Runtime::Cline,
        Runtime::Cursor,
        Runtime::Pi,
    ] {
        assert_eq!(
            heron_app::runtime_def(runtime.as_str()).unwrap().id,
            runtime.as_str()
        );
    }
    let temp = tempfile::tempdir().unwrap();
    let context = AgentContext::open(temp.path(), temp.path()).unwrap();
    let mut missing = AgentRunRequest::new(Runtime::Acp, temp.path().join("missing"), "hi");
    assert!(context.start_run(missing.clone()).is_err());
    missing.program = python_for_tests();
    missing.prompt = "   ".to_string();
    assert!(context.start_run(missing.clone()).is_err());
    missing.prompt = "hello".to_string();
    missing.timeout_secs = 0;
    assert!(context.start_run(missing.clone()).is_err());
    missing.timeout_secs = 10;
    missing.config = vec![heron_app::SessionConfigSelection {
        option_id: String::new(),
        value: "x".to_string(),
    }];
    assert!(context.start_run(missing).is_err());
    let _ = PermissionPolicy::ReadOnly;
    context.close().unwrap();
}

#[test]
fn applies_text_changes_preserving_encoding_bom_and_line_endings() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fs::create_dir_all(root.join("code")).unwrap();

    let created = apply_agent_change(root, "code/.gitignore", None, "*.pyc\n").unwrap();
    assert_eq!(created.path, "code/.gitignore");
    assert!(created.created);
    assert_eq!(fs::read(root.join("code/.gitignore")).unwrap(), b"*.pyc\n");
    apply_agent_change(root, "code/new-crlf.txt", None, "a\r\nb\r\n").unwrap();
    assert_eq!(
        fs::read(root.join("code/new-crlf.txt")).unwrap(),
        b"a\r\nb\r\n"
    );

    fs::write(root.join("code/demo.py"), "old\n").unwrap();
    let replaced = apply_agent_change(root, "code\\demo.py", Some("old\n"), "new\n").unwrap();
    assert_eq!(replaced.path, "code/demo.py");
    assert!(!replaced.created);
    assert_eq!(fs::read(root.join("code/demo.py")).unwrap(), b"new\n");
    let repeated = apply_agent_change(root, "code/demo.py", Some("old\n"), "new\n").unwrap();
    assert!(!repeated.created);
    assert_eq!(fs::read(root.join("code/demo.py")).unwrap(), b"new\n");
    assert!(apply_agent_change(root, "code/demo.py", Some("old\n"), "changed\n").is_err());
    assert!(apply_agent_change(root, "code/demo.py", None, "other\n").is_err());
    assert!(apply_agent_change(root, "code/missing.py", Some("old\n"), "new\n").is_err());
    assert_eq!(fs::read(root.join("code/demo.py")).unwrap(), b"new\n");

    fs::write(root.join("code/crlf.py"), b"a = 1\r\nb = 2\r\n").unwrap();
    apply_agent_change(
        root,
        "code/crlf.py",
        Some("a = 1\r\nb = 2\r\n"),
        "a = 1\nb = 3\n",
    )
    .unwrap();
    assert_eq!(
        fs::read(root.join("code/crlf.py")).unwrap(),
        b"a = 1\r\nb = 3\r\n"
    );

    fs::write(root.join("code/cr.py"), b"one\rtwo\r").unwrap();
    apply_agent_change(root, "code/cr.py", Some("one\rtwo\r"), "one\nthree\n").unwrap();
    assert_eq!(fs::read(root.join("code/cr.py")).unwrap(), b"one\rthree\r");

    fs::write(root.join("code/utf8bom.py"), b"\xEF\xBB\xBFold\n").unwrap();
    apply_agent_change(root, "code/utf8bom.py", Some("old\n"), "new\n").unwrap();
    assert_eq!(
        fs::read(root.join("code/utf8bom.py")).unwrap(),
        b"\xEF\xBB\xBFnew\n"
    );

    let mut utf16 = vec![0xFF, 0xFE];
    for unit in "old\n".encode_utf16() {
        utf16.extend_from_slice(&unit.to_le_bytes());
    }
    fs::write(root.join("code/utf16.py"), &utf16).unwrap();
    apply_agent_change(root, "code/utf16.py", Some("old\n"), "new\n").unwrap();
    let mut expected_utf16 = vec![0xFF, 0xFE];
    for unit in "new\n".encode_utf16() {
        expected_utf16.extend_from_slice(&unit.to_le_bytes());
    }
    assert_eq!(
        fs::read(root.join("code/utf16.py")).unwrap(),
        expected_utf16
    );

    let (gbk, _, had_errors) = encoding_rs::GBK.encode("解析\n");
    assert!(!had_errors);
    fs::write(root.join("code/gbk.py"), &gbk).unwrap();
    apply_agent_change(root, "code/gbk.py", Some("解析\n"), "解析更新\n").unwrap();
    let after_gbk = fs::read(root.join("code/gbk.py")).unwrap();
    let (decoded, _, had_errors) = encoding_rs::GBK.decode(&after_gbk);
    assert!(!had_errors);
    assert_eq!(decoded, "解析更新\n");
    let before_unrepresentable = after_gbk.clone();
    assert!(apply_agent_change(root, "code/gbk.py", Some("解析更新\n"), "解析🚀\n").is_err());
    assert_eq!(
        fs::read(root.join("code/gbk.py")).unwrap(),
        before_unrepresentable
    );

    fs::write(root.join("code/binary.bin"), b"\x89PNG\r\n\x1a\n\0\0\0IHDR").unwrap();
    assert!(apply_agent_change(root, "code/binary.bin", None, "text\n").is_err());
    let oversized = fs::File::create(root.join("code/huge.txt")).unwrap();
    oversized.set_len(MAX_AGENT_TEXT_FILE_BYTES + 1).unwrap();
    assert!(apply_agent_change(root, "code/huge.txt", None, "small\n").is_err());
    let leftovers: Vec<_> = fs::read_dir(root.join("code"))
        .unwrap()
        .filter_map(|entry| entry.ok())
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with(".heron-apply-")
        })
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
}

#[test]
fn rejects_unsafe_paths_and_protected_project_files() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    fs::create_dir_all(root.join("src")).unwrap();
    fs::create_dir_all(root.join(".git")).unwrap();
    fs::create_dir_all(root.join(".heron")).unwrap();
    fs::write(root.join("project.yaml"), "name: Demo\n").unwrap();
    fs::write(root.join(".git/config"), "[core]\n").unwrap();
    fs::write(root.join(".heron/state.json"), "{}\n").unwrap();
    for path in [
        "",
        ".",
        "..",
        "../escape.py",
        "/absolute.py",
        "C:/absolute.py",
        "src\\..\\escape.py",
        "src//file.py",
        "project.yaml",
        "src/project.yaml",
        ".git/config",
        "src/.git/config",
        ".heron/state.json",
        ".heron-ref/x",
        ".heron.lock",
        ".heron-apply-test/x",
        "missing/file.py",
    ] {
        assert!(
            apply_agent_change(&root, path, None, "x\n").is_err(),
            "path should be rejected: {path:?}"
        );
    }
    assert_eq!(
        fs::read_to_string(root.join("project.yaml")).unwrap(),
        "name: Demo\n"
    );
    assert_eq!(
        fs::read_to_string(root.join(".git/config")).unwrap(),
        "[core]\n"
    );
    assert!(!root.join("src/project.yaml").exists());
    assert!(!root.parent().unwrap().join("escape.py").exists());

    fs::create_dir_all(root.join(".github/workflows")).unwrap();
    apply_agent_change(&root, ".hidden.py", None, "x = 1\n").unwrap();
    apply_agent_change(&root, "src/.hidden", None, "hidden\n").unwrap();
    apply_agent_change(&root, ".github/workflows/ci.yml", None, "name: ci\n").unwrap();
    assert!(root.join(".hidden.py").is_file());
    assert!(root.join("src/.hidden").is_file());
    assert!(root.join(".github/workflows/ci.yml").is_file());
}

#[cfg(windows)]
#[test]
fn rejects_windows_ambiguous_file_names() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    fs::create_dir_all(root.join("src")).unwrap();
    for path in [
        "CON",
        "src/NUL.txt",
        "src/foo.",
        "src/foo ",
        "src/a:b",
        "COM1",
        "LPT9.txt",
    ] {
        assert!(
            apply_agent_change(&root, path, None, "x\n").is_err(),
            "path should be rejected: {path:?}"
        );
    }
    apply_agent_change(&root, "COM10.py", None, "x = 1\n").unwrap();
    apply_agent_change(&root, "console.py", None, "x = 1\n").unwrap();
}

fn try_symlink_dir(source: &PathBuf, destination: &PathBuf) -> bool {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(source, destination).is_ok()
    }
    #[cfg(windows)]
    {
        std::os::windows::fs::symlink_dir(source, destination).is_ok()
    }
}

fn try_symlink_file(source: &PathBuf, destination: &PathBuf) -> bool {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(source, destination).is_ok()
    }
    #[cfg(windows)]
    {
        std::os::windows::fs::symlink_file(source, destination).is_ok()
    }
}

#[test]
fn rejects_symlinked_parents_and_targets() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    let outside = temp.path().join("outside");
    fs::create_dir_all(root.join("real")).unwrap();
    fs::create_dir_all(root.join("src")).unwrap();
    fs::create_dir_all(&outside).unwrap();
    let outside_link = root.join("outside-link");
    let inside_link = root.join("inside-link");
    if !try_symlink_dir(&outside, &outside_link)
        || !try_symlink_dir(&root.join("real"), &inside_link)
    {
        return;
    }
    assert!(apply_agent_change(&root, "outside-link/escape.py", None, "x\n").is_err());
    assert!(!outside.join("escape.py").exists());
    assert!(apply_agent_change(&root, "inside-link/new.py", None, "x\n").is_err());
    assert!(!root.join("real/new.py").exists());

    fs::write(root.join("src/real.txt"), "real\n").unwrap();
    let target_link = root.join("src/target-link.txt");
    if try_symlink_file(&root.join("src/real.txt"), &target_link) {
        assert!(
            apply_agent_change(&root, "src/target-link.txt", Some("real\n"), "changed\n").is_err()
        );
        assert_eq!(
            fs::read_to_string(root.join("src/real.txt")).unwrap(),
            "real\n"
        );
    }
    let dangling = root.join("src/dangling.txt");
    if try_symlink_file(&outside.join("missing.txt"), &dangling) {
        assert!(apply_agent_change(&root, "src/dangling.txt", None, "new\n").is_err());
        assert!(!outside.join("missing.txt").exists());
    }
}

#[test]
fn context_applies_recorded_changes_idempotently_and_rejects_them() {
    let fixture = fixture();
    let context = AgentContext::open(&fixture.root, &fixture.data).unwrap();
    let token = context.start_run(request(&fixture, "create file")).unwrap();
    let detail = context
        .wait_for_run(&token, Duration::from_secs(20))
        .unwrap();
    let change = detail.file_changes[0].clone();
    assert_eq!(change.path, "src/agent_created.py");
    assert_eq!(change.status, heron_store::AgentFileChangeStatus::Pending);
    let stale = AgentRunToken {
        generation: token.generation + 1,
        ..token.clone()
    };
    assert!(matches!(
        context.apply_change_for_token(&stale, &change.id),
        Err(AppError::StaleGeneration { .. })
    ));
    let applied = context.apply_change_for_token(&token, &change.id).unwrap();
    assert_eq!(applied.path, "src/agent_created.py");
    assert!(applied.created);
    assert_eq!(
        fs::read_to_string(fixture.root.join("src/agent_created.py")).unwrap(),
        change.new_text
    );
    let detail = context.run_detail(&token.run_id).unwrap().unwrap();
    assert_eq!(
        detail.file_changes[0].status,
        heron_store::AgentFileChangeStatus::Applied
    );
    assert!(detail.file_changes[0].applied_at.is_some());
    let repeated = context.apply_change_for_token(&token, &change.id).unwrap();
    assert!(repeated.created);

    let mut receiver = context.subscribe();
    let permission_run = context
        .start_run(request(&fixture, "ask permission"))
        .unwrap();
    let mut permission_events = Vec::new();
    let permission_event = wait_for_kind(&mut receiver, "permission", &mut permission_events);
    let payload: Value = serde_json::from_str(&permission_event.value).unwrap();
    context
        .respond_permission(
            &permission_run,
            payload["id"].as_str().unwrap(),
            "allow_once",
        )
        .unwrap();
    let detail = context
        .wait_for_run(&permission_run, Duration::from_secs(20))
        .unwrap();
    let permission_change = detail.file_changes[0].clone();
    let rejected = context
        .reject_change_for_token(&permission_run, &permission_change.id)
        .unwrap();
    assert_eq!(
        rejected.status,
        heron_store::AgentFileChangeStatus::Rejected
    );
    assert_eq!(
        context
            .reject_change_for_token(&permission_run, &permission_change.id)
            .unwrap()
            .status,
        heron_store::AgentFileChangeStatus::Rejected
    );
    assert!(context
        .apply_change_for_token(&permission_run, &permission_change.id)
        .is_err());
    assert_eq!(
        fs::read_to_string(fixture.root.join("src/numerics.py")).unwrap(),
        "a = 1\n"
    );

    let edit_run = context
        .start_run(request(&fixture, "repeat edit one path"))
        .unwrap();
    let detail = context
        .wait_for_run(&edit_run, Duration::from_secs(20))
        .unwrap();
    let edit_change = detail.file_changes[0].clone();
    fs::write(fixture.root.join("src/repeated.py"), &edit_change.new_text).unwrap();
    let retried = context
        .apply_change(&edit_run.run_id, &edit_change.id)
        .unwrap();
    assert!(retried.created);
    assert_eq!(
        context
            .run_detail(&edit_run.run_id)
            .unwrap()
            .unwrap()
            .file_changes[0]
            .status,
        heron_store::AgentFileChangeStatus::Applied
    );

    let conflict_run = context
        .start_run(request(&fixture, "repeat edit one path"))
        .unwrap();
    let detail = context
        .wait_for_run(&conflict_run, Duration::from_secs(20))
        .unwrap();
    let conflict_change = detail.file_changes[0].clone();
    fs::remove_file(fixture.root.join("src/repeated.py")).unwrap();
    fs::write(fixture.root.join("src/repeated.py"), "user edit\n").unwrap();
    assert!(context
        .apply_change(&conflict_run.run_id, &conflict_change.id)
        .is_err());
    assert_eq!(
        fs::read_to_string(fixture.root.join("src/repeated.py")).unwrap(),
        "user edit\n"
    );
    assert_eq!(
        context
            .run_detail(&conflict_run.run_id)
            .unwrap()
            .unwrap()
            .file_changes[0]
            .status,
        heron_store::AgentFileChangeStatus::Pending
    );
    fs::remove_file(fixture.root.join("src/repeated.py")).unwrap();
    assert!(
        context
            .apply_change(&conflict_run.run_id, &conflict_change.id)
            .unwrap()
            .created
    );
    assert_eq!(
        fs::read_to_string(fixture.root.join("src/repeated.py")).unwrap(),
        conflict_change.new_text
    );
    context.close().unwrap();
}
