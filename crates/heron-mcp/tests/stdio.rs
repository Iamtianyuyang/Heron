use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;

use heron_domain::links::{CodeBlock, Evidence, LinksFile, LINKS_PATH};
use heron_domain::links_yaml;
use heron_mcp::crypto::{
    b64_decode, b64_encode, channel_id, display_path, generate_p256_pkcs8_pem, now_ms,
    point_from_spki, random_uuid_v4, sha256_hex, verify_spki_fixed, ChannelKeys, Direction,
    ExchangeKeyPair,
};
use heron_store::Database;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tempfile::tempdir;

#[path = "../../test_support/channel.rs"]
mod channel;

struct Fixture {
    root: PathBuf,
    data: PathBuf,
    database: Database,
    project_key: String,
    file: LinksFile,
    // Fields drop in declaration order. Close SQLite before deleting its files.
    _temp: tempfile::TempDir,
}

#[test]
fn stdio_fixture_releases_database_before_directory_cleanup() {
    let fixture = fixture();
    let root = fixture._temp.path().to_owned();
    drop(fixture);
    assert!(!root.try_exists().unwrap(), "leaked MCP fixture: {root:?}");
}

fn contract_file() -> LinksFile {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/theory-links.contract.json");
    let value: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    serde_json::from_value(value["file"].clone()).unwrap()
}

fn fixture() -> Fixture {
    let temp = tempdir().unwrap();
    let root = temp.path().join("project");
    let data = temp.path().join("data");
    fs::create_dir_all(root.join("theory")).unwrap();
    fs::create_dir_all(root.join("papers")).unwrap();
    fs::create_dir_all(root.join("src")).unwrap();
    fs::create_dir_all(&data).unwrap();
    fs::write(
        root.join("project.yaml"),
        "schema_version: \"0.1\"\nname: Diffusion\n",
    )
    .unwrap();
    fs::write(root.join("theory/ddpm.md"), "predict noise\n").unwrap();
    fs::write(root.join("src/train.py"), "model(x,t)\n").unwrap();
    fs::write(root.join("papers/ddpm.pdf"), b"%PDF-1.4\nfixture\n").unwrap();
    let file = contract_file();
    fs::write(root.join(LINKS_PATH), links_yaml(&file).unwrap()).unwrap();
    let database = Database::open(data.join("heron.db")).unwrap();
    let state = database.ensure_project(&root).unwrap();
    let state = database
        .initialize_registry(&state.project_key, &file)
        .unwrap();
    Fixture {
        _temp: temp,
        root,
        data,
        database,
        project_key: state.project_key,
        file,
    }
}

struct RpcClient {
    child: Child,
    stdin: Option<ChildStdin>,
    responses: Receiver<String>,
    next_id: u64,
}

impl RpcClient {
    fn spawn(root: &Path, data: &Path) -> Self {
        Self::spawn_with_args(root, data, &[])
    }

    fn spawn_write(root: &Path, data: &Path) -> Self {
        Self::spawn_with_args(root, data, &["--allow-write"])
    }

    fn spawn_with_args(root: &Path, data: &Path, extra: &[&str]) -> Self {
        Self::spawn_with_env(root, data, extra, &[])
    }

    fn spawn_with_env(
        root: &Path,
        data: &Path,
        extra: &[&str],
        environment: &[(&str, String)],
    ) -> Self {
        let mut command = Command::new(env!("CARGO_BIN_EXE_heron-mcp"));
        command
            .arg("--project")
            .arg(root)
            .arg("--data-dir")
            .arg(data);
        for argument in extra {
            command.arg(argument);
        }
        for (key, value) in environment {
            command.env(key, value);
        }
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let (sender, responses) = mpsc::channel();
        thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            let mut line = String::new();
            loop {
                line.clear();
                match reader.read_line(&mut line) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        if sender.send(line.trim_end().to_string()).is_err() {
                            break;
                        }
                    }
                }
            }
        });
        Self {
            child,
            stdin: Some(stdin),
            responses,
            next_id: 1,
        }
    }

    fn call(&mut self, method: &str, params: Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        self.raw(
            &serde_json::to_vec(&json!({
                "jsonrpc": "2.0",
                "id": id,
                "method": method,
                "params": params
            }))
            .unwrap(),
        );
        self.response()
    }

    fn tool(&mut self, name: &str, arguments: Value) -> Value {
        self.call(
            "tools/call",
            json!({ "name": name, "arguments": arguments }),
        )
    }

    fn notify(&mut self, method: &str) {
        self.raw(
            &serde_json::to_vec(&json!({
                "jsonrpc": "2.0",
                "method": method,
                "params": {}
            }))
            .unwrap(),
        );
    }

    fn raw(&mut self, bytes: &[u8]) {
        let stdin = self.stdin.as_mut().unwrap();
        stdin.write_all(bytes).unwrap();
        stdin.write_all(b"\n").unwrap();
        stdin.flush().unwrap();
    }

    fn response(&mut self) -> Value {
        let line = self
            .responses
            .recv_timeout(Duration::from_secs(10))
            .expect("timed out waiting for MCP response");
        serde_json::from_str(&line).unwrap()
    }

    fn close(mut self) {
        self.stdin.take();
        for _ in 0..50 {
            if let Some(status) = self.child.try_wait().unwrap() {
                assert!(status.success());
                return;
            }
            thread::sleep(Duration::from_millis(20));
        }
        panic!("MCP server did not exit after stdin closed");
    }
}

impl Drop for RpcClient {
    fn drop(&mut self) {
        self.stdin.take();
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn hash(path: &Path) -> String {
    format!("{:x}", Sha256::digest(fs::read(path).unwrap()))
}

#[test]
fn initialize_negotiates_supported_versions_with_current_and_future_clients() {
    let fixture = fixture();
    for (requested, expected) in [
        ("2025-11-25", "2025-11-25"),
        ("2025-06-18", "2025-06-18"),
        ("2024-11-05", "2024-11-05"),
        ("2099-01-01", "2025-11-25"),
    ] {
        let mut client = RpcClient::spawn(&fixture.root, &fixture.data);
        let response = client.call(
            "initialize",
            json!({
                "protocolVersion": requested, "capabilities": {},
                "clientInfo": {"name": "client", "version": "1"}
            }),
        );
        assert_eq!(
            response["result"]["protocolVersion"], expected,
            "{response}"
        );
        client.notify("notifications/initialized");
        assert!(client.call("tools/list", json!({}))["result"]["tools"].is_array());
        client.close();
    }
}

#[test]
fn stdio_snapshot_tracks_revisions_without_touching_project_files() {
    let fixture = fixture();
    let mut client = RpcClient::spawn(&fixture.root, &fixture.data);
    let initialized = client.call(
        "initialize",
        json!({
            "protocolVersion": "2025-03-26",
            "capabilities": {},
            "clientInfo": { "name": "contract-test", "version": "1" }
        }),
    );
    assert_eq!(initialized["result"]["protocolVersion"], "2025-03-26");
    assert_eq!(initialized["result"]["serverInfo"]["name"], "heron");
    client.notify("notifications/initialized");

    let tools = client.call("tools/list", json!({}));
    let definitions = tools["result"]["tools"].as_array().unwrap();
    assert_eq!(definitions.len(), 21);
    let session_tools = [
        "heron_current_selection",
        "heron_current_selection_result",
        "heron_library_result",
        "heron_library_search",
        "heron_pair_desktop",
        "heron_submit_result",
        "heron_symbol_lookup",
        "heron_take_task",
    ];
    assert_eq!(
        definitions
            .iter()
            .filter(|tool| tool["annotations"]["readOnlyHint"] == false)
            .count(),
        session_tools.len()
    );
    for tool in definitions {
        let name = tool["name"].as_str().unwrap();
        assert_eq!(
            tool["annotations"]["readOnlyHint"],
            !session_tools.contains(&name),
            "{name}"
        );
        assert_eq!(tool["annotations"]["destructiveHint"], false, "{name}");
        assert_eq!(tool["annotations"]["openWorldHint"], false, "{name}");
    }
    assert!(!definitions.iter().any(|tool| {
        tool["name"] == "heron_registry_update_link"
            || tool["name"] == "heron_registry_update_region"
    }));
    let selection = definitions
        .iter()
        .find(|tool| tool["name"] == "heron_current_selection")
        .expect("current selection tool");
    assert_eq!(selection["inputSchema"]["additionalProperties"], false);
    assert_eq!(
        selection["inputSchema"].get("required"),
        None,
        "the note and includeSelected arguments are optional"
    );
    let selection_result = definitions
        .iter()
        .find(|tool| tool["name"] == "heron_current_selection_result")
        .expect("current selection result tool");
    assert_eq!(
        selection_result["inputSchema"]["additionalProperties"],
        false
    );
    assert_eq!(
        selection_result["inputSchema"]["required"],
        json!(["requestId"])
    );
    let resources = client.call("resources/list", json!({}));
    assert_eq!(
        resources["result"]["resources"][0]["uri"],
        "heron://design/standards"
    );
    let resource = client.call(
        "resources/read",
        json!({ "uri": "heron://design/standards" }),
    );
    assert!(resource["result"]["contents"][0]["text"]
        .as_str()
        .unwrap()
        .contains("--type-code"));
    let missing_resource =
        client.call("resources/read", json!({ "uri": "heron://design/unknown" }));
    assert_eq!(missing_resource["error"]["code"], -32602);

    let snapshot = client.tool("heron_registry_snapshot", json!({}));
    assert_eq!(
        snapshot["result"]["structuredContent"]["registryRevision"],
        1
    );
    let mut visible_file = fixture.file.clone();
    visible_file.code_blocks.clear();
    visible_file.evidence.clear();
    assert_eq!(
        snapshot["result"]["structuredContent"]["file"],
        serde_json::to_value(&visible_file).unwrap()
    );

    let mut region = fixture.file.regions[0].clone();
    region.label = "MCP 可见的新标签".to_string();
    let updated = fixture
        .database
        .upsert_region(&fixture.project_key, 1, &region)
        .unwrap();
    assert_eq!(updated.registry_revision, 2);
    let database_hash = hash(&fixture.data.join("heron.db"));
    let yaml_hash = hash(&fixture.root.join(LINKS_PATH));
    let pdf_hash = hash(&fixture.root.join("papers/ddpm.pdf"));

    let snapshot = client.tool("heron_registry_snapshot", json!({}));
    let structured = &snapshot["result"]["structuredContent"];
    assert_eq!(structured["registryRevision"], 2);
    assert_eq!(structured["registrySchema"], 3);
    assert_eq!(
        structured["file"]["regions"][0]["label"],
        "MCP 可见的新标签"
    );

    let region = client.tool("heron_registry_region", json!({ "id": "reg_noise" }));
    assert_eq!(region["result"]["structuredContent"]["registryRevision"], 2);
    assert_eq!(
        region["result"]["structuredContent"]["region"]["theory"]["start"]["text"],
        "predict"
    );
    let link = client.tool("heron_registry_link", json!({ "id": "lnk_noise" }));
    assert_eq!(
        link["result"]["structuredContent"]["link"]["code"]["start"],
        10
    );
    assert_eq!(
        link["result"]["structuredContent"]["link"]["theory"]["quote"]["text"],
        "predict noise"
    );

    let missing = client.tool("heron_registry_region", json!({ "id": "missing" }));
    assert_eq!(missing["result"]["isError"], true);
    let escape = client.tool("heron_registry_region", json!({ "id": "../outside" }));
    assert_eq!(escape["error"]["code"], -32602);
    let malformed = {
        client.raw(b"not-json");
        client.response()
    };
    assert_eq!(malformed["error"]["code"], -32700);
    let unknown = client.call("unknown/method", json!({}));
    assert_eq!(unknown["error"]["code"], -32601);

    let oversized = vec![b'x'; 1024 * 1024 + 20];
    client.raw(&oversized);
    assert_eq!(client.response()["error"]["code"], -32700);
    let ping = client.call("ping", json!({}));
    assert_eq!(ping["result"], json!({}));

    assert_eq!(hash(&fixture.data.join("heron.db")), database_hash);
    assert_eq!(hash(&fixture.root.join(LINKS_PATH)), yaml_hash);
    assert_eq!(hash(&fixture.root.join("papers/ddpm.pdf")), pdf_hash);
    assert!(!fixture.root.join(".heron.lock").exists());
    client.close();
}

#[test]
fn unregistered_project_is_a_tool_error_without_database_changes() {
    let fixture = fixture();
    let other = fixture._temp.path().join("other-project");
    fs::create_dir_all(&other).unwrap();
    let before = hash(&fixture.data.join("heron.db"));
    let mut client = RpcClient::spawn(&other, &fixture.data);
    let response = client.tool("heron_registry_snapshot", json!({}));
    assert_eq!(response["result"]["isError"], true);
    assert!(response["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("not registered"));
    assert_eq!(hash(&fixture.data.join("heron.db")), before);
    client.close();
}

#[test]
fn startup_rejects_relative_paths_and_never_creates_a_missing_database() {
    let temp = tempdir().unwrap();
    let root = temp.path().join("project");
    let data = temp.path().join("data");
    fs::create_dir_all(&root).unwrap();
    fs::create_dir_all(&data).unwrap();
    let missing = Command::new(env!("CARGO_BIN_EXE_heron-mcp"))
        .arg("--project")
        .arg(&root)
        .arg("--data-dir")
        .arg(&data)
        .output()
        .unwrap();
    assert!(!missing.status.success());
    assert!(!data.join("heron.db").exists());

    let relative = Command::new(env!("CARGO_BIN_EXE_heron-mcp"))
        .arg("--project")
        .arg("..")
        .arg("--data-dir")
        .arg(&data)
        .output()
        .unwrap();
    assert!(!relative.status.success());
}

struct CompatFixture {
    _temp: tempfile::TempDir,
    root: PathBuf,
    data: PathBuf,
}

fn source_line() -> (String, u32, u32) {
    let before = "v = f('🌊', ";
    let line = format!("{before}steps, bias)");
    let start_column = before.encode_utf16().count() as u32 + 1;
    (line, start_column, start_column + 5)
}

fn compat_fixture() -> CompatFixture {
    let temp = tempdir().unwrap();
    let root = temp.path().join("project");
    let data = temp.path().join("data");
    fs::create_dir_all(root.join("theory")).unwrap();
    fs::create_dir_all(root.join("code/sub")).unwrap();
    fs::create_dir_all(&data).unwrap();
    fs::write(
        root.join("project.yaml"),
        "schema_version: \"0.1\"\nname: Diffusion\n",
    )
    .unwrap();
    fs::write(root.join("theory/note.md"), "predict noise\n").unwrap();
    let (line, start_column, end_column) = source_line();
    fs::write(root.join("code/sub/main.py"), format!("{line}\r\npass\r\n")).unwrap();

    let mut file = contract_file();
    file.regions[0].theory.path = "theory/note.md".into();
    file.regions[0].theory.start.text = "predict".into();
    file.regions[0].theory.end.text = "noise".into();
    file.regions[0].label = "预测噪声".into();
    file.regions[0].summary = "整块注解".into();
    let mut private = file.regions[0].clone();
    private.id = "reg_private".into();
    private.label = "private-card".into();
    private.summary = "private summary".into();
    private.muted = true;
    private.theory.path = "theory/private.md".into();
    file.regions.push(private);

    file.links[0].region_id = Some("reg_noise".into());
    file.links[0].theory.path = "theory/note.md".into();
    file.links[0].theory.quote.text = "predict noise".into();
    file.links[0].code.path = "code/sub/main.py".into();
    file.links[0].code.symbol = Some("steps".into());
    file.links[0].code.language = Some("python".into());
    file.links[0].code.start = 1;
    file.links[0].code.end = 1;
    file.links[0].code.start_column = Some(start_column);
    file.links[0].code.end_column = Some(end_column);
    file.links[0].code.snippet = "steps".into();
    file.links[0].note = "先乘后加".into();
    let mut muted = file.links[0].clone();
    muted.id = "lnk_muted".into();
    muted.muted = true;
    muted.note = "private-link".into();
    muted.code.snippet = "private-muted-snippet".into();
    muted.theory.path = "theory/private.md".into();
    muted.theory.quote.text = "private".into();
    muted.code.path = "code/muted.py".into();
    muted.code.start_column = None;
    muted.code.end_column = None;
    muted.code.symbol = None;
    let mut private_block_code = muted.code.clone();
    file.links.push(muted);
    let mut external = file.links[0].clone();
    external.id = "lnk_external".into();
    external.note = "private-external".into();
    external.code.snippet = "private-external-snippet".into();
    external.theory.path = "theory/external.md".into();
    external.theory.quote.text = "external".into();
    external.code.path = ".heron-ref/scope/secret.py".into();
    external.code.start_column = None;
    external.code.end_column = None;
    external.code.symbol = None;
    file.links.push(external);
    private_block_code.path = ".heron-ref/scope/block.py".into();
    private_block_code.snippet = "private-block-snippet".into();
    file.code_blocks.push(CodeBlock {
        id: "blk_private".into(),
        color: 1,
        code: private_block_code,
    });
    file.evidence.push(Evidence {
        id: "ev_private".into(),
        link_id: Some("lnk_noise".into()),
        region_id: Some("reg_noise".into()),
        path: ".heron-ref/scope/evidence.json".into(),
        note: "private-evidence-note".into(),
        created_at: String::new(),
    });
    file.sort();
    file.validate().unwrap();
    fs::write(root.join(LINKS_PATH), links_yaml(&file).unwrap()).unwrap();
    let database = Database::open(data.join("heron.db")).unwrap();
    let state = database.ensure_project(&root).unwrap();
    database
        .initialize_registry(&state.project_key, &file)
        .unwrap();
    CompatFixture {
        _temp: temp,
        root,
        data,
    }
}

fn initialize_client(client: &mut RpcClient) {
    let initialized = client.call(
        "initialize",
        json!({
            "protocolVersion": "2025-03-26",
            "capabilities": {},
            "clientInfo": { "name": "compat-test", "version": "1" }
        }),
    );
    assert_eq!(initialized["result"]["protocolVersion"], "2025-03-26");
    client.notify("notifications/initialized");
}

#[test]
fn compatibility_read_tools_are_bounded_and_preserve_the_project() {
    let fixture = compat_fixture();
    let (line, start_column, _) = source_line();
    let database_hash = hash(&fixture.data.join("heron.db"));
    let yaml_hash = hash(&fixture.root.join(LINKS_PATH));
    let mut client = RpcClient::spawn(&fixture.root, &fixture.data);
    initialize_client(&mut client);

    let project = client.tool("heron_project", json!({}));
    assert_eq!(project["result"]["structuredContent"]["name"], "Diffusion");
    assert_eq!(
        project["result"]["structuredContent"]["documents"],
        json!(["theory/note.md"])
    );
    assert_eq!(project["result"]["structuredContent"]["regionCount"], 1);
    assert_eq!(project["result"]["structuredContent"]["linkCount"], 1);
    let snapshot = client.tool("heron_registry_snapshot", json!({}));
    let snapshot_text = snapshot["result"]["structuredContent"].to_string();
    assert_eq!(
        snapshot["result"]["structuredContent"]["file"]["regions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|region| region["id"].as_str().unwrap())
            .collect::<Vec<_>>(),
        vec!["reg_noise"]
    );
    assert_eq!(
        snapshot["result"]["structuredContent"]["file"]["links"]
            .as_array()
            .unwrap()
            .iter()
            .map(|link| link["id"].as_str().unwrap())
            .collect::<Vec<_>>(),
        vec!["lnk_noise"]
    );
    for secret in [
        "private summary",
        "private-card",
        "private-link",
        "private-muted-snippet",
        "private-external",
        "private-external-snippet",
        "private-block-snippet",
        "private-evidence-note",
        ".heron-ref",
        "lnk_muted",
        "lnk_external",
        "reg_private",
    ] {
        assert!(
            !snapshot_text.contains(secret),
            "visible registry snapshot leaked {secret:?}"
        );
    }
    assert!(snapshot["result"]["structuredContent"]["file"]
        .get("code_blocks")
        .is_none());
    assert_eq!(
        snapshot["result"]["structuredContent"]["file"]["evidence"],
        json!([])
    );
    assert_eq!(
        client.tool("heron_registry_region", json!({ "id": "reg_private" }))["result"],
        client.tool("heron_registry_region", json!({ "id": "missing" }))["result"]
    );
    assert_eq!(
        client.tool("heron_registry_link", json!({ "id": "lnk_muted" }))["result"],
        client.tool("heron_registry_link", json!({ "id": "lnk_external" }))["result"]
    );
    assert_eq!(
        client.tool("heron_registry_link", json!({ "id": "lnk_external" }))["result"],
        client.tool("heron_registry_link", json!({ "id": "missing" }))["result"]
    );

    let search = client.tool("heron_search", json!({ "query": "先乘后加" }));
    assert_eq!(search["result"]["structuredContent"]["total"], 1);
    assert_eq!(
        search["result"]["structuredContent"]["cards"][0]["id"],
        "reg_noise"
    );
    assert_eq!(
        search["result"]["structuredContent"]["cards"][0]["targets"],
        1
    );
    assert_eq!(
        client.tool("heron_search", json!({ "query": "private" }))["result"]["structuredContent"]
            ["total"],
        0
    );
    assert_eq!(
        client.tool(
            "heron_search",
            json!({ "query": "先乘后加", "excludeRoots": ["code/sub"] })
        )["result"]["structuredContent"]["total"],
        0
    );
    assert_eq!(
        client.tool("heron_search", json!({ "excludeRoots": ["code/.."] }))["error"]["code"],
        -32602
    );

    let notes = client.tool("heron_notes", json!({ "regionId": "reg_noise" }));
    assert_eq!(notes["result"]["structuredContent"]["total"], 2);
    let items = notes["result"]["structuredContent"]["items"]
        .as_array()
        .unwrap();
    assert_eq!(items[0]["kind"], "region");
    assert_eq!(items[0]["text"], "整块注解");
    assert_eq!(items[1]["kind"], "link");
    assert_eq!(items[1]["linkId"], "lnk_noise");
    assert_eq!(items[1]["text"], "先乘后加");
    assert_eq!(items[1]["status"], "exact");
    assert!(items[1].get("excerpt").is_none());
    assert_eq!(
        client.tool("heron_notes", json!({ "regionId": "reg_private" }))["result"]
            ["structuredContent"]["total"],
        0
    );
    assert_eq!(
        client.tool("heron_notes", json!({ "query": "private-link" }))["result"]
            ["structuredContent"]["total"],
        0
    );

    let context = client.tool("heron_context", json!({ "regionId": "reg_noise" }));
    let context = &context["result"]["structuredContent"];
    assert_eq!(context["card"]["summary"], "整块注解");
    assert_eq!(context["sources"][0]["status"], "exact");
    assert_eq!(context["sources"][0]["selection"], "steps");
    assert_eq!(context["sources"][0]["startColumn"], start_column);
    assert_eq!(context["sources"][0]["excerpt"], line);
    assert_eq!(context["sources"][0]["note"], "先乘后加");
    assert!(
        client.tool("heron_context", json!({ "regionId": "reg_private" }))["result"]["isError"]
            == true
    );

    let lookup = client.tool(
        "heron_lookup_line",
        json!({ "file": "code/sub/main.py", "line": 1, "column": start_column }),
    );
    assert_eq!(
        lookup["result"]["structuredContent"]["hits"][0]["regionId"],
        "reg_noise"
    );
    assert_eq!(
        lookup["result"]["structuredContent"]["hits"][0]["startColumn"],
        start_column
    );
    let before_column = client.tool(
        "heron_lookup_line",
        json!({ "file": "code/sub/main.py", "line": 1, "column": start_column - 1 }),
    );
    assert_eq!(
        before_column["result"]["structuredContent"]["hits"]
            .as_array()
            .unwrap()
            .len(),
        0
    );

    let candidate = client.tool(
        "heron_propose_links",
        json!({
            "regionId": "reg_noise",
            "candidates": [{
                "file": "code/sub/main.py",
                "start": 1,
                "excerpt": line,
                "evidence": "Eq. 1"
            }]
        }),
    );
    assert_eq!(
        candidate["result"]["structuredContent"]["format"],
        "heron-candidates-v1"
    );
    assert_eq!(candidate["result"]["structuredContent"]["quote"], "predict");
    assert!(
        client.tool(
            "heron_propose_links",
            json!({
                "regionId": "reg_noise",
                "candidates": [{
                    "file": "code/../../outside.py",
                    "start": 1,
                    "excerpt": line,
                    "evidence": "Eq. 1"
                }]
            }),
        )["result"]["isError"]
            == true
    );

    let draft = client.tool(
        "heron_prepare_draft",
        json!({
            "purpose": "rename parameter",
            "evidence": "Eq. 1",
            "changes": [{
                "linkId": "lnk_noise",
                "before": line,
                "after": "v = f('🌊', iterations, bias)"
            }]
        }),
    );
    assert_eq!(
        draft["result"]["structuredContent"]["format"],
        "heron-draft-v1"
    );
    assert_eq!(
        draft["result"]["structuredContent"]["changes"][0]["file"],
        "code/sub/main.py"
    );
    assert!(
        client.tool(
            "heron_prepare_draft",
            json!({
                "purpose": "rename parameter",
                "evidence": "Eq. 1",
                "changes": [{
                    "linkId": "lnk_noise",
                    "before": line,
                    "after": "other = f('🌊', iterations, bias)"
                }]
            }),
        )["result"]["isError"]
            == true
    );
    let challenge = "00000000-0000-0000-0000-000000000000";
    let signed = client.tool(
        "heron_prepare_draft",
        json!({
            "challenge": challenge,
            "purpose": "rename",
            "evidence": "Eq. 1",
            "changes": [{
                "linkId": "lnk_noise",
                "before": line,
                "after": "v = f('🌊', iterations, bias)"
            }]
        }),
    );
    let signed = &signed["result"]["structuredContent"];
    assert_eq!(signed["format"], "heron-signed-v1");
    let payload = signed["payload"].as_str().unwrap();
    let signature = b64_decode(signed["signature"].as_str().unwrap(), 256).unwrap();
    assert_eq!(signature.len(), 64);
    let identity = client.tool("heron_identity", json!({}));
    let peer = &identity["result"]["structuredContent"];
    let spki = b64_decode(peer["key"].as_str().unwrap(), 256).unwrap();
    assert!(point_from_spki(&spki).is_some());
    assert!(verify_spki_fixed(&spki, payload.as_bytes(), &signature));
    let mut tampered = signature.clone();
    tampered[0] ^= 1;
    assert!(!verify_spki_fixed(&spki, payload.as_bytes(), &tampered));
    let data: Value = serde_json::from_str(payload).unwrap();
    assert_eq!(data["project"], peer["project"]);
    assert_eq!(data["session"], peer["session"]);
    assert_eq!(data["challenge"], challenge);
    assert_eq!(data["packet"]["format"], "heron-draft-v1");
    assert_eq!(
        data["packet"]["changes"][0]["after"],
        "v = f('🌊', iterations, bias)"
    );

    fs::write(
        fixture.root.join("code/sub/main.py"),
        "# note\r\n    v = f('🌊', steps, bias)\r\n",
    )
    .unwrap();
    let moved = client.tool("heron_context", json!({ "regionId": "reg_noise" }));
    let moved_source = &moved["result"]["structuredContent"]["sources"][0];
    assert_eq!(moved_source["status"], "moved");
    assert_eq!(moved_source["start"], 2);
    assert_eq!(moved_source["startColumn"], start_column + 4);
    assert_eq!(moved_source["selection"], "steps");
    fs::write(fixture.root.join("code/sub/main.py"), "steps steps\n").unwrap();
    let stale = client.tool("heron_context", json!({ "regionId": "reg_noise" }));
    let stale_source = &stale["result"]["structuredContent"]["sources"][0];
    assert_eq!(stale_source["status"], "stale");
    assert!(stale_source.get("excerpt").is_none());
    let no_hits = client.tool(
        "heron_lookup_line",
        json!({ "file": "code/sub/main.py", "line": 1, "column": 1 }),
    );
    assert_eq!(
        no_hits["result"]["structuredContent"]["hits"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    assert_eq!(no_hits["result"]["structuredContent"]["stale"], 1);

    fs::write(fixture.root.join("code/sub/main.py"), format!("{line}\r\n")).unwrap();
    let read = client.tool("heron_read_document", json!({ "file": "theory/note.md" }));
    assert_eq!(
        read["result"]["structuredContent"]["text"],
        "predict noise\n"
    );
    assert_eq!(
        read["result"]["structuredContent"]["digest"],
        hash(&fixture.root.join("theory/note.md"))
    );
    let long_text = format!("{}尾", "文".repeat(8000));
    fs::write(fixture.root.join("theory/note.md"), &long_text).unwrap();
    let first = client.tool("heron_read_document", json!({ "file": "theory/note.md" }));
    assert_eq!(first["result"]["structuredContent"]["nextOffset"], 8000);
    assert_eq!(
        first["result"]["structuredContent"]["text"],
        "文".repeat(8000)
    );
    let second = client.tool(
        "heron_read_document",
        json!({ "file": "theory/note.md", "offset": 8000 }),
    );
    assert_eq!(second["result"]["structuredContent"]["text"], "尾");
    assert!(second["result"]["structuredContent"]["nextOffset"].is_null());
    assert!(
        client.tool(
            "heron_read_document",
            json!({ "file": "theory/note.md", "page": 2 })
        )["result"]["isError"]
            == true
    );

    fs::write(
        fixture.root.join("theory/oversized.md"),
        vec![b'a'; 2 * 1024 * 1024 + 1],
    )
    .unwrap();
    fs::write(
        fixture._temp.path().join("outside.md"),
        "SENSITIVE OUTSIDE SECRET",
    )
    .unwrap();
    for file in [
        "theory/../../outside.md",
        "theory/..\\outside.md",
        "theory/.hidden.md",
        "project.yaml",
        "code/sub/main.py",
        "theory/oversized.md",
    ] {
        let result = client.tool("heron_read_document", json!({ "file": file }));
        assert_eq!(result["result"]["isError"], true, "{file}");
        assert!(
            !result.to_string().contains("SENSITIVE OUTSIDE SECRET"),
            "{file}"
        );
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        symlink(fixture._temp.path(), fixture.root.join("theory/jump")).unwrap();
        let result = client.tool(
            "heron_read_document",
            json!({ "file": "theory/jump/outside.md" }),
        );
        assert_eq!(result["result"]["isError"], true);
        assert!(!result.to_string().contains("SENSITIVE OUTSIDE SECRET"));
    }

    assert_eq!(hash(&fixture.data.join("heron.db")), database_hash);
    assert_eq!(hash(&fixture.root.join(LINKS_PATH)), yaml_hash);
    assert!(!fixture.root.join(".heron.lock").exists());
    client.close();
}

#[test]
fn registry_writes_require_allow_write_and_atomic_expected_revision() {
    let fixture = compat_fixture();
    let desktop_database = Database::open(fixture.data.join("heron.db")).unwrap();
    let yaml_before = hash(&fixture.root.join(LINKS_PATH));
    let db_before = hash(&fixture.data.join("heron.db"));

    let mut reader = RpcClient::spawn(&fixture.root, &fixture.data);
    initialize_client(&mut reader);
    assert_eq!(
        reader.call("tools/list", json!({}))["result"]["tools"]
            .as_array()
            .unwrap()
            .len(),
        21
    );
    let denied = reader.tool(
        "heron_registry_update_link",
        json!({
            "id": "lnk_noise",
            "expectedRevision": 1,
            "patch": { "note": "must not write" }
        }),
    );
    assert_eq!(denied["result"]["isError"], true);
    assert!(denied["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("--allow-write"));
    assert_eq!(hash(&fixture.root.join(LINKS_PATH)), yaml_before);
    assert_eq!(hash(&fixture.data.join("heron.db")), db_before);

    let mut writer = RpcClient::spawn_write(&fixture.root, &fixture.data);
    initialize_client(&mut writer);
    let tools = writer.call("tools/list", json!({}))["result"]["tools"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(tools.len(), 23);
    for name in ["heron_registry_update_link", "heron_registry_update_region"] {
        let definition = tools.iter().find(|tool| tool["name"] == name).unwrap();
        assert_eq!(definition["annotations"]["readOnlyHint"], false);
        assert_eq!(definition["annotations"]["destructiveHint"], false);
        assert_eq!(definition["annotations"]["openWorldHint"], false);
    }

    let updated = writer.tool(
        "heron_registry_update_link",
        json!({
            "id": "lnk_noise",
            "expectedRevision": 1,
            "patch": {
                "note": "新的批注",
                "review": "draft",
                "role": "caveat"
            }
        }),
    );
    let payload = &updated["result"]["structuredContent"];
    assert_eq!(payload["registryRevision"], 2);
    assert_eq!(payload["link"]["note"], "新的批注");
    assert_eq!(payload["link"]["review"], "draft");
    assert_eq!(payload["link"]["role"], "caveat");
    assert_eq!(hash(&fixture.root.join(LINKS_PATH)), yaml_before);
    assert!(!fixture.root.join(".heron.lock").exists());
    let snapshot_after_write = reader.tool("heron_registry_snapshot", json!({}));
    assert_eq!(
        snapshot_after_write["result"]["structuredContent"]["registryRevision"],
        2
    );
    assert_eq!(
        snapshot_after_write["result"]["structuredContent"]["file"]["links"]
            .as_array()
            .unwrap()
            .iter()
            .find(|link| link["id"] == "lnk_noise")
            .unwrap()["note"],
        "新的批注"
    );
    let desktop_state = desktop_database
        .project_state_by_root(&fixture.root)
        .unwrap()
        .unwrap();
    assert_eq!(desktop_state.registry_revision, 2);
    let desktop_registry = desktop_database
        .load_registry(&desktop_state.project_key)
        .unwrap();
    assert_eq!(
        desktop_registry
            .file
            .links
            .iter()
            .find(|link| link.id == "lnk_noise")
            .unwrap()
            .note,
        "新的批注"
    );

    let db_after_write = hash(&fixture.data.join("heron.db"));
    let stale = writer.tool(
        "heron_registry_update_link",
        json!({
            "id": "lnk_noise",
            "expectedRevision": 1,
            "patch": { "note": "stale write must not apply" }
        }),
    );
    assert_eq!(stale["result"]["isError"], true);
    assert!(stale["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("revision conflict"));
    assert_eq!(hash(&fixture.data.join("heron.db")), db_after_write);
    assert_eq!(hash(&fixture.root.join(LINKS_PATH)), yaml_before);

    for invalid in [
        json!({
            "id": "lnk_noise",
            "expectedRevision": 2,
            "patch": { "path": "../outside.py" }
        }),
        json!({
            "id": "lnk_noise",
            "expectedRevision": 2,
            "patch": { "note": "a".repeat(4097) }
        }),
        json!({
            "id": "lnk_noise",
            "expectedRevision": 2,
            "patch": {},
            "file": "code/sub/main.py"
        }),
    ] {
        let rejected = writer.tool("heron_registry_update_link", invalid);
        assert_eq!(rejected["error"]["code"], -32602);
        assert_eq!(hash(&fixture.data.join("heron.db")), db_after_write);
    }

    let region = writer.tool(
        "heron_registry_update_region",
        json!({
            "id": "reg_noise",
            "expectedRevision": 2,
            "patch": {
                "label": "新的标签",
                "summary": "新的摘要",
                "color": 3
            }
        }),
    );
    assert_eq!(region["result"]["structuredContent"]["registryRevision"], 3);
    assert_eq!(
        region["result"]["structuredContent"]["region"]["label"],
        "新的标签"
    );
    assert_eq!(region["result"]["structuredContent"]["region"]["color"], 3);
    assert_eq!(hash(&fixture.root.join(LINKS_PATH)), yaml_before);
    assert!(!fixture.root.join(".heron.lock").exists());
    let desktop_state = desktop_database
        .project_state_by_root(&fixture.root)
        .unwrap()
        .unwrap();
    assert_eq!(desktop_state.registry_revision, 3);
    let desktop_registry = desktop_database
        .load_registry(&desktop_state.project_key)
        .unwrap();
    assert_eq!(
        desktop_registry
            .file
            .regions
            .iter()
            .find(|region| region.id == "reg_noise")
            .unwrap()
            .summary,
        "新的摘要"
    );

    reader.close();
    writer.close();

    let mut reopened = RpcClient::spawn(&fixture.root, &fixture.data);
    initialize_client(&mut reopened);
    let persisted = reopened.tool("heron_registry_region", json!({ "id": "reg_noise" }));
    assert_eq!(
        persisted["result"]["structuredContent"]["registryRevision"],
        3
    );
    assert_eq!(
        persisted["result"]["structuredContent"]["region"]["summary"],
        "新的摘要"
    );
    let persisted_link = reopened.tool("heron_registry_link", json!({ "id": "lnk_noise" }));
    assert_eq!(
        persisted_link["result"]["structuredContent"]["link"]["note"],
        "新的批注"
    );
    assert_eq!(hash(&fixture.root.join(LINKS_PATH)), yaml_before);
    reopened.close();
}

#[test]
fn read_document_uses_native_pdf_text_extraction_without_mutating_pdf() {
    let temp = tempdir().unwrap();
    let root = temp.path().join("project");
    let data = temp.path().join("data");
    fs::create_dir_all(root.join("papers")).unwrap();
    fs::create_dir_all(root.join("theory")).unwrap();
    fs::create_dir_all(&data).unwrap();
    fs::write(
        root.join("project.yaml"),
        "schema_version: \"0.1\"\nname: Paper project\n",
    )
    .unwrap();
    let example_pdf = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/flash-attention/papers/flash-attention.pdf");
    fs::copy(&example_pdf, root.join("papers/paper.pdf")).unwrap();
    let database = Database::open(data.join("heron.db")).unwrap();
    let state = database.ensure_project(&root).unwrap();
    database
        .initialize_registry(&state.project_key, &LinksFile::default())
        .unwrap();
    let pdf_hash = hash(&root.join("papers/paper.pdf"));
    let mut client = RpcClient::spawn(&root, &data);
    initialize_client(&mut client);
    let overview = client.tool("heron_project", json!({}));
    assert_eq!(
        overview["result"]["structuredContent"]["documents"],
        json!(["papers/paper.pdf"])
    );
    let page = client.tool(
        "heron_read_document",
        json!({ "file": "papers/paper.pdf", "page": 1 }),
    );
    assert_eq!(page["result"]["structuredContent"]["pages"], 34);
    assert_eq!(page["result"]["structuredContent"]["digest"], pdf_hash);
    let extracted = page["result"]["structuredContent"]["text"]
        .as_str()
        .unwrap();
    let compact = extracted
        .chars()
        .filter(|character| !character.is_whitespace())
        .collect::<String>()
        .to_ascii_lowercase();
    assert!(
        compact.contains("flashattention") && compact.contains("exactattention"),
        "unexpected extracted page text: {extracted:?}"
    );
    let out_of_bounds = client.tool(
        "heron_read_document",
        json!({ "file": "papers/paper.pdf", "page": 35 }),
    );
    assert_eq!(out_of_bounds["result"]["isError"], true);
    assert_eq!(hash(&root.join("papers/paper.pdf")), pdf_hash);
    client.close();
}

struct DesktopSimulator {
    folder: PathBuf,
    prefix: String,
    address: String,
    server_exchange: String,
    client_exchange: String,
    keys: ChannelKeys,
    serial: u64,
}

impl DesktopSimulator {
    fn from_receipt(receipt: &Value) -> Self {
        let peer = &receipt["peer"];
        let project = peer["project"].as_str().unwrap();
        let session = peer["session"].as_str().unwrap();
        let fingerprint = peer["fingerprint"].as_str().unwrap();
        let exchange = receipt["exchange"].as_str().unwrap().to_string();
        let address = channel_id("heron-channel-v1", project, session, fingerprint, &exchange);
        let folder = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("heron-mcp-v1-{address}"));
        let prefix = format!("heron-mcp-v1/{address}/{project}\n");
        let raw = fs::read_to_string(folder.join("request")).unwrap();
        let frame = raw.strip_prefix(&prefix).unwrap();
        assert!(frame.starts_with('.'));
        let offer: Value = serde_json::from_slice(&b64_decode(&frame[1..], 8192).unwrap()).unwrap();
        assert_eq!(offer["format"], "heron-signed-v1");
        let payload = offer["payload"].as_str().unwrap();
        let signature = b64_decode(offer["signature"].as_str().unwrap(), 256).unwrap();
        let spki = b64_decode(peer["key"].as_str().unwrap(), 256).unwrap();
        assert!(verify_spki_fixed(&spki, payload.as_bytes(), &signature));
        let data: Value = serde_json::from_str(payload).unwrap();
        assert_eq!(data["project"], project);
        assert_eq!(data["session"], session);
        assert_eq!(data["challenge"], address);
        assert_eq!(data["packet"]["format"], "heron-offer-v1");
        assert!(now_ms().abs_diff(data["issued"].as_u64().unwrap()) < 30_000);
        let pair = ExchangeKeyPair::generate().unwrap();
        let client_exchange = pair.exchange().to_string();
        let keys = pair.agree(&exchange, &address).unwrap();
        Self {
            folder,
            prefix,
            address,
            server_exchange: exchange,
            client_exchange,
            keys,
            serial: 0,
        }
    }

    fn reply(&mut self, mut body: Value) {
        self.serial += 1;
        body["serial"] = json!(self.serial);
        body["sent"] = json!(now_ms());
        let plaintext = serde_json::to_vec(&body).unwrap();
        let encrypted = self.keys.seal(Direction::Response, &plaintext).unwrap();
        fs::write(
            self.folder.join("response"),
            format!("{}{}.{}", self.prefix, self.client_exchange, encrypted),
        )
        .unwrap();
    }

    fn disconnect(&mut self) {
        self.reply(json!({ "kind": "disconnect" }));
        channel::wait_folder_removed(&self.folder);
    }

    fn foreign_keys(&self) -> (String, ChannelKeys) {
        let pair = ExchangeKeyPair::generate().unwrap();
        let client_exchange = pair.exchange().to_string();
        let keys = pair.agree(&self.server_exchange, &self.address).unwrap();
        (client_exchange, keys)
    }

    fn send_encrypted(&self, client_exchange: &str, encrypted: &str) {
        fs::write(
            self.folder.join("response"),
            format!("{}{client_exchange}.{encrypted}", self.prefix),
        )
        .unwrap();
    }

    fn inject_encrypted(&self, client_exchange: &str, encrypted: &str) {
        self.send_encrypted(client_exchange, encrypted);
        thread::sleep(Duration::from_millis(150));
    }

    fn read_snapshot(&self) -> Option<Value> {
        let raw = fs::read_to_string(self.folder.join("request")).ok()?;
        let frame = raw.strip_prefix(&self.prefix)?;
        if frame.starts_with('.') {
            return None;
        }
        let plaintext = self.keys.open(Direction::Request, frame).ok()?;
        serde_json::from_slice(&plaintext).ok()
    }

    fn wait_for<F>(&self, description: &str, predicate: F) -> Value
    where
        F: Fn(&Value) -> bool,
    {
        for _ in 0..240 {
            if let Some(snapshot) = self.read_snapshot() {
                if predicate(&snapshot) {
                    return snapshot;
                }
            }
            thread::sleep(Duration::from_millis(50));
        }
        panic!("timed out waiting for {description}");
    }
}

impl Drop for DesktopSimulator {
    fn drop(&mut self) {
        if std::thread::panicking() {
            let _ = fs::remove_dir_all(&self.folder);
        } else {
            assert!(
                !self.folder.try_exists().unwrap(),
                "leaked desktop response"
            );
        }
    }
}

fn submit_tool(client: &mut RpcClient, task_id: &str, result: &Value) -> Value {
    client.tool(
        "heron_submit_result",
        json!({ "taskId": task_id, "result": result.to_string() }),
    )
}

#[test]
fn client_can_request_analysis_only_after_the_desktop_approves_that_ticket() {
    use heron_mcp::desktop::{DesktopChannel, DesktopMaterial};
    use heron_mcp::selection_task::{Intent, SelectionTask};
    let fixture = fixture();
    let mut client = RpcClient::spawn(&fixture.root, &fixture.data);
    initialize_client(&mut client);
    let receipt =
        client.tool("heron_pair_desktop", json!({}))["result"]["structuredContent"].clone();
    let mut desktop = DesktopChannel::connect(&fixture.root, &receipt.to_string()).unwrap();
    for _ in 0..150 {
        desktop.poll().unwrap();
        if desktop.connected() {
            break;
        }
        thread::sleep(Duration::from_millis(40));
    }
    assert!(desktop.connected());
    let invalid = client.tool("heron_current_selection", json!({"intent":"auto-apply"}));
    assert_eq!(invalid["result"]["isError"], true);
    let ticket = client.tool(
        "heron_current_selection",
        json!({"intent":"split","note":"分段"}),
    );
    let id = ticket["result"]["structuredContent"]["requestId"]
        .as_str()
        .unwrap();
    let mut request = None;
    for _ in 0..150 {
        if let Some(r) = desktop.poll().unwrap().and_then(|s| s.request) {
            request = Some(r);
            break;
        }
        thread::sleep(Duration::from_millis(40));
    }
    let request = request.unwrap();
    assert_eq!(request.id, id);
    assert!(request.include_selected);
    assert_eq!(request.intent, Some(Intent::Split));
    assert_eq!(
        client.tool("heron_take_task", json!({}))["result"]["isError"],
        true
    );
    let selection = serde_json::from_value(json!({
        "format":"heron-current-selection-v1","capturedAt":now_ms(),"registryRevision":1,
        "theoryRanges":[{"origin":"unsaved_draft","path":"papers/ddpm.pdf","label":"p.2",
        "startQuote":{"text":"one"},"endQuote":{"text":"two"},"quote":{"text":"one\ntwo"}}]
    }))
    .unwrap();
    let mut task = SelectionTask::new(Intent::Split, selection).unwrap();
    let row = DesktopMaterial {
        title: "sample".to_string(),
        text: serde_json::to_string(&task.selection).unwrap(),
    };
    assert!(
        desktop.share_analysis(&task, row.clone()).is_err(),
        "wrong ticket"
    );
    task.id = id.to_owned();
    task.intent = Intent::Explain;
    assert!(
        desktop.share_analysis(&task, row.clone()).is_err(),
        "wrong purpose"
    );
    task.intent = Intent::Split;
    desktop.share_analysis(&task, row).unwrap();
    let mut shared = Value::Null;
    for _ in 0..150 {
        let response = client.tool("heron_current_selection_result", json!({"requestId":id}));
        shared = response["result"]["structuredContent"].clone();
        if shared["status"] == "shared" {
            break;
        }
        thread::sleep(Duration::from_millis(40));
    }
    assert_eq!(shared["taskId"], id);
    let job = client.tool("heron_take_task", json!({}));
    assert_eq!(
        job["result"]["structuredContent"]["paperLines"],
        json!(["one", "two"])
    );
    assert!(desktop.cancel_job("other").is_err());
    desktop.cancel_job(id).unwrap();
    for _ in 0..150 {
        desktop.poll().unwrap();
        if client.tool("heron_take_task", json!({}))["result"]["isError"] == true {
            break;
        }
        thread::sleep(Duration::from_millis(40));
    }
    assert_eq!(
        client.tool("heron_take_task", json!({}))["result"]["isError"],
        true
    );
    desktop.disconnect().unwrap();
    channel::wait_folder_removed(&channel::channel_folder(&receipt));
    client.close();
}

#[test]
fn selection_tasks_scope_source_search_and_only_return_checked_candidates() {
    use heron_mcp::selection_task::{Intent, SelectionTask};
    let fixture = fixture();
    let file = "code/model.py";
    fs::create_dir_all(fixture.root.join("code/.private")).unwrap();
    let path = fixture.root.join(file);
    let text = "def forward(x):\n    y = noise(x)\n    return y\n";
    fs::write(&path, text).unwrap();
    fs::write(
        fixture.root.join("code/.private/hidden.py"),
        "def forward(secret): pass",
    )
    .unwrap();
    let unchanged = hash(&fixture.root.join(LINKS_PATH));
    let mut client = RpcClient::spawn(&fixture.root, &fixture.data);
    initialize_client(&mut client);
    let receipt =
        client.tool("heron_pair_desktop", json!({}))["result"]["structuredContent"].clone();
    let mut desktop = DesktopSimulator::from_receipt(&receipt);
    desktop.reply(json!({ "kind": "connect" }));
    desktop.wait_for("paired", |v| v["acceptsJobs"] == true);
    let selection = serde_json::from_value(json!({
        "format":"heron-current-selection-v1","capturedAt":now_ms(),"registryRevision":1,
        "theoryRanges":[{"origin":"unsaved_draft","path":"papers/ddpm.pdf",
          "startQuote":{"text":"training"},"endQuote":{"text":"sample"},
          "quote":{"text":"training\nsample"},"label":"p.4"}]
    }))
    .unwrap();
    let job = SelectionTask::new(Intent::Split, selection).unwrap();
    let search = json!({"taskId":job.id,"query":"forward"});
    assert_eq!(
        client.tool("heron_find_code", search.clone())["result"]["isError"],
        true
    );
    desktop.reply(json!({"kind":"heartbeat","job":job}));
    desktop.wait_for("queued", |v| v["job"]["stage"] == "queued");
    assert_eq!(
        client.tool("heron_find_code", search.clone())["result"]["isError"],
        true
    );
    let taken = client.tool("heron_take_task", json!({}))["result"]["structuredContent"].clone();
    assert_eq!(taken["paperLines"], json!(["training", "sample"]));
    let response = client.tool("heron_find_code", search.clone());
    let hits = response["result"]["structuredContent"]["hits"]
        .as_array()
        .unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0]["file"], file);
    for bad in [
        "code/.private/hidden.py",
        "src/train.py",
        "code/../src/train.py",
        "code/model.py:bad.py",
    ] {
        assert_eq!(
            client.tool("heron_find_code", json!({"taskId":job.id,"file":bad}))["result"]
                ["isError"],
            true
        );
    }
    let range = client.tool(
        "heron_find_code",
        json!({"taskId":job.id,"file":file,"start":2,"end":2}),
    );
    assert_eq!(
        range["result"]["structuredContent"]["hits"][0]["text"],
        "    y = noise(x)"
    );
    let mut result = json!({"taskId":job.id,"result":{"answer":"See forward.","parts":[{
        "title":"sample","detail":"noise is applied", "firstLine":2,"lastLine":3,
        "source":{"file":file,"start":2,"end":2,"revision":hits[0]["revision"]}}]}});
    assert_eq!(
        client.tool("heron_submit_result", result.clone())["result"]["isError"],
        true
    );
    result["result"]["parts"][0]["lastLine"] = json!(2);
    fs::write(&path, "other source\n").unwrap();
    assert_eq!(
        client.tool("heron_submit_result", result.clone())["result"]["isError"],
        true
    );
    fs::write(&path, text).unwrap();
    assert!(taken["prompt"].as_str().unwrap().contains("bindings"));
    result["result"]["parts"][0]["bindings"] = json!([{
        "paperLine":2,"symbol":"sample","codeLine":2,"variable":"noise"
    }]);
    for (field, value) in [("symbol", "missing"), ("variable", "noi")] {
        let mut bad = result.clone();
        bad["result"]["parts"][0]["bindings"][0][field] = json!(value);
        assert_eq!(
            client.tool("heron_submit_result", bad)["result"]["isError"],
            true
        );
    }
    let reply = client.tool("heron_submit_result", result.clone());
    assert_eq!(
        reply["result"]["structuredContent"]["status"], "queued-for-review",
        "{reply}"
    );
    let returned = desktop.wait_for("answer", |v| v["job"]["stage"] == "returned");
    assert_eq!(
        returned["job"]["result"]["parts"][0]["bindings"],
        result["result"]["parts"][0]["bindings"]
    );
    assert_eq!(
        returned["job"]["result"]["parts"][0]["source"]["excerpt"],
        "    y = noise(x)"
    );
    assert_eq!(
        client.tool("heron_submit_result", result)["result"]["isError"],
        true
    );
    assert_eq!(
        client.tool("heron_find_code", search)["result"]["isError"],
        true
    );
    let cancel = SelectionTask::new(Intent::Explain, job.selection).unwrap();
    desktop.reply(json!({"kind":"heartbeat","job":cancel}));
    desktop.wait_for("queued", |v| v["job"]["id"] == cancel.id);
    assert_eq!(
        client.tool("heron_take_task", json!({}))["result"]["structuredContent"]["id"],
        cancel.id
    );
    desktop.reply(json!({"kind":"heartbeat"}));
    desktop.wait_for("cancelled", |v| v.get("job").is_none());
    assert_eq!(
        client.tool("heron_find_code", json!({"taskId":cancel.id,"file":file}))["result"]
            ["isError"],
        true
    );
    desktop.disconnect();
    assert_eq!(hash(&fixture.root.join(LINKS_PATH)), unchanged);
    assert_eq!(fs::read_to_string(path).unwrap(), text);
    client.close();
}

#[test]
fn native_desktop_channel_supports_pairing_requests_jobs_and_disconnect() {
    let fixture = compat_fixture();
    let mut client = RpcClient::spawn(&fixture.root, &fixture.data);
    initialize_client(&mut client);

    let before_pair = client.tool("heron_library_search", json!({ "query": "private-query" }));
    assert_eq!(before_pair["result"]["isError"], true);

    let receipt_response = client.tool("heron_pair_desktop", json!({}));
    let receipt = receipt_response["result"]["structuredContent"].clone();
    assert_eq!(receipt["format"], "heron-channel-v1");
    let mut desktop = DesktopSimulator::from_receipt(&receipt);
    let before_connect = client.tool("heron_library_search", json!({ "query": "private-query" }));
    assert_eq!(before_connect["result"]["isError"], true);

    desktop.reply(json!({ "kind": "connect" }));
    let connected = desktop.wait_for("connected snapshot", |snapshot| {
        snapshot["sequence"].as_u64().unwrap_or(0) > 0
    });
    assert_eq!(connected["acceptsJobs"], true);

    let context = client.tool("heron_context", json!({ "regionId": "reg_noise" }));
    assert_eq!(
        context["result"]["structuredContent"]["card"]["id"],
        "reg_noise"
    );
    desktop.wait_for("audited context tool", |snapshot| {
        snapshot["audit"].as_array().is_some_and(|rows| {
            rows.iter().any(|row| {
                row["tool"] == "heron_context"
                    && row["paths"]
                        .as_array()
                        .is_some_and(|paths| paths.iter().any(|path| path == "code/sub/main.py"))
            })
        })
    });

    let queued = client.tool("heron_library_search", json!({ "query": "private-query" }));
    let queued = &queued["result"]["structuredContent"];
    assert_eq!(queued["status"], "pending");
    let request_id = queued["requestId"].as_str().unwrap().to_string();
    assert_eq!(
        queued
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect::<Vec<_>>()
            .len(),
        2
    );
    let denied =
        client.tool("heron_library_result", json!({ "requestId": request_id }))["result"].clone();
    let unknown = client.tool(
        "heron_library_result",
        json!({ "requestId": random_uuid_v4().unwrap() }),
    );
    assert_eq!(denied, unknown["result"]);
    assert_eq!(denied["isError"], true);
    let during = client.tool("heron_library_search", json!({ "query": "private-query" }));
    assert_eq!(during["result"]["isError"], true);
    let frame = desktop.wait_for("library request", |snapshot| {
        snapshot["request"]["id"] == request_id
    });
    assert_eq!(frame["request"]["text"], "private-query");
    assert_eq!(frame["request"]["method"], "keyword");
    let wire = fs::read_to_string(desktop.folder.join("request")).unwrap();
    assert!(!wire.contains("private-query"));
    assert!(!wire.contains("Allowed"));

    desktop.reply(json!({
        "kind": "share",
        "id": random_uuid_v4().unwrap(),
        "rows": [{ "title": "Wrong", "text": "ignored" }]
    }));
    let rows = json!([{
        "title": "Allowed",
        "text": "Another secret",
        "paths": ["no"],
        "notes": "no"
    }]);
    desktop.reply(json!({ "kind": "share", "id": request_id, "rows": rows }));
    desktop.wait_for("library request cleared", |snapshot| {
        snapshot.get("request").is_none()
    });
    let released = client.tool("heron_library_result", json!({ "requestId": request_id }));
    assert_eq!(
        released["result"]["structuredContent"],
        json!({ "materials": [{ "title": "Allowed", "text": "Another secret" }] })
    );
    let repeated = client.tool("heron_library_result", json!({ "requestId": request_id }));
    assert_eq!(repeated["result"], denied);

    let invalid_symbol = client.tool(
        "heron_symbol_lookup",
        json!({ "regionId": "", "query": "x" }),
    );
    assert_eq!(invalid_symbol["result"]["isError"], true);
    let symbol = client.tool(
        "heron_symbol_lookup",
        json!({ "regionId": "reg_noise", "query": "steps" }),
    );
    let symbol = &symbol["result"]["structuredContent"];
    let symbol_id = symbol["requestId"].as_str().unwrap().to_string();
    let manual = desktop.wait_for("symbol request", |snapshot| {
        snapshot["request"]["id"] == symbol_id
    });
    assert_eq!(manual["request"]["regionId"], "reg_noise");
    assert_eq!(manual["request"]["text"], "steps");
    let denied_symbol =
        client.tool("heron_library_result", json!({ "requestId": symbol_id }))["result"].clone();
    assert_eq!(denied_symbol["isError"], true);
    desktop.reply(json!({ "kind": "decline", "id": symbol_id }));
    desktop.wait_for("declined symbol request cleared", |snapshot| {
        snapshot.get("request").is_none()
    });
    assert_eq!(
        client.tool("heron_library_result", json!({ "requestId": symbol_id }))["result"],
        denied_symbol
    );

    let (line, _, _) = source_line();
    let proposal = client.tool(
        "heron_propose_links",
        json!({
            "regionId": "reg_noise",
            "candidates": [{
                "file": "code/sub/main.py",
                "start": 1,
                "excerpt": line,
                "evidence": "test",
                "suggestion": "review x"
            }]
        }),
    )["result"]["structuredContent"]
        .clone();
    assert_eq!(proposal["format"], "heron-candidates-v1");
    let task_id = random_uuid_v4().unwrap();
    let job = json!({
        "id": task_id,
        "prompt": "inert-proposal",
        "regionId": "reg_noise",
        "paper": "theory/note.md",
        "expires": now_ms() + 300_000
    });
    assert_eq!(
        client.tool("heron_take_task", json!({}))["result"]["isError"],
        true
    );
    desktop.reply(json!({ "kind": "heartbeat", "job": job }));
    desktop.wait_for("queued job", |snapshot| {
        snapshot["job"]["id"] == task_id && snapshot["job"]["stage"] == "queued"
    });
    assert_eq!(
        submit_tool(&mut client, &task_id, &proposal)["result"]["isError"],
        true
    );
    assert_eq!(
        client.tool("heron_take_task", json!({}))["result"]["structuredContent"],
        job
    );
    assert_eq!(
        client.tool("heron_take_task", json!({}))["result"]["structuredContent"],
        job
    );

    fs::write(
        fixture.root.join("theory/note.md"),
        format!("{}尾", "A".repeat(8000)),
    )
    .unwrap();
    let _ = client.tool(
        "heron_read_document",
        json!({ "file": "theory/note.md", "offset": 8000 }),
    );
    let first_read = desktop.wait_for("job reading page", |snapshot| snapshot["job"]["page"] == 1);
    assert_eq!(first_read["job"]["complete"], 0);
    let _ = client.tool(
        "heron_read_document",
        json!({ "file": "theory/note.md", "offset": 0 }),
    );
    fs::write(
        fixture.root.join("theory/note.md"),
        format!("{}尾", "B".repeat(8000)),
    )
    .unwrap();
    for offset in [8000u64, 0, 8000, 8000] {
        let _ = client.tool(
            "heron_read_document",
            json!({ "file": "theory/note.md", "offset": offset }),
        );
    }
    let read = desktop.wait_for("completed document read", |snapshot| {
        snapshot["job"]["complete"] == 1
    });
    assert_eq!(read["job"]["pages"], 1);

    assert_eq!(
        submit_tool(&mut client, &random_uuid_v4().unwrap(), &proposal)["result"]["isError"],
        true
    );
    let mut wrong_region = proposal.clone();
    wrong_region["regionId"] = json!("private");
    assert_eq!(
        submit_tool(&mut client, &task_id, &wrong_region)["result"]["isError"],
        true
    );
    assert_eq!(
        submit_tool(
            &mut client,
            &task_id,
            &json!({ "format": "heron-signed-v1" })
        )["result"]["isError"],
        true
    );
    let huge = "太".repeat(30_000);
    assert_eq!(
        submit_tool(
            &mut client,
            &task_id,
            &json!({ "format": "heron-batch-v1", "groups": [], "report": huge })
        )["result"]["isError"],
        true
    );
    let submitted = submit_tool(&mut client, &task_id, &proposal);
    assert_eq!(
        submitted["result"]["structuredContent"]["status"],
        "queued-for-review"
    );
    assert_eq!(
        submit_tool(&mut client, &task_id, &proposal)["result"]["isError"],
        true
    );
    let returned = desktop.wait_for("returned job", |snapshot| {
        snapshot["job"]["stage"] == "returned"
    });
    assert_eq!(returned["job"]["result"], proposal);
    let wire = fs::read_to_string(desktop.folder.join("request")).unwrap();
    assert!(!wire.contains("review x"));
    assert!(!wire.contains("inert-proposal"));

    let other_id = random_uuid_v4().unwrap();
    let other_job = json!({
        "id": other_id,
        "prompt": "inert-proposal",
        "regionId": "reg_noise",
        "paper": "theory/note.md",
        "expires": now_ms() + 300_000
    });
    desktop.reply(json!({ "kind": "heartbeat", "job": other_job }));
    desktop.wait_for("replacement job", |snapshot| {
        snapshot["job"]["id"] == other_id
    });
    assert_eq!(
        client.tool("heron_take_task", json!({}))["result"]["structuredContent"],
        other_job
    );
    desktop.reply(json!({ "kind": "heartbeat" }));
    desktop.wait_for("cleared job", |snapshot| snapshot.get("job").is_none());
    assert_eq!(
        submit_tool(&mut client, &other_id, &proposal)["result"]["isError"],
        true
    );
    assert_eq!(
        fs::read_to_string(fixture.root.join("code/sub/main.py")).unwrap(),
        format!("{line}\r\npass\r\n")
    );

    desktop.disconnect();
    let after_disconnect = client.tool("heron_library_search", json!({ "query": "private-query" }));
    assert_eq!(after_disconnect["result"], denied);
    client.close();
}

#[test]
fn handshake_bad_packets_are_retryable_and_do_not_pin_client() {
    let fixture = compat_fixture();
    let mut client = RpcClient::spawn(&fixture.root, &fixture.data);
    initialize_client(&mut client);
    let receipt =
        client.tool("heron_pair_desktop", json!({}))["result"]["structuredContent"].clone();
    let mut desktop = DesktopSimulator::from_receipt(&receipt);

    let (rogue_client, rogue_keys) = desktop.foreign_keys();
    let invalid_json = rogue_keys.seal(Direction::Response, b"not-json").unwrap();
    desktop.inject_encrypted(&rogue_client, &invalid_json);

    let wrong_keys = ChannelKeys::from_secret(b"different secret", &desktop.address).unwrap();
    let wrong_ciphertext = wrong_keys.seal(Direction::Response, b"{}").unwrap();
    desktop.inject_encrypted(&rogue_client, &wrong_ciphertext);

    let invalid_point = b64_encode(&[0u8; 65]);
    desktop.inject_encrypted(&invalid_point, "AAAA");

    let non_connect = serde_json::to_vec(&json!({
        "kind": "heartbeat",
        "serial": 1,
        "sent": now_ms()
    }))
    .unwrap();
    let non_connect_ciphertext = rogue_keys.seal(Direction::Response, &non_connect).unwrap();
    desktop.inject_encrypted(&rogue_client, &non_connect_ciphertext);

    let stale_connect = serde_json::to_vec(&json!({
        "kind": "connect",
        "serial": 1,
        "sent": now_ms().saturating_sub(60_000)
    }))
    .unwrap();
    let stale_ciphertext = desktop
        .keys
        .seal(Direction::Response, &stale_connect)
        .unwrap();
    let correct_client = desktop.client_exchange.clone();
    desktop.inject_encrypted(&correct_client, &stale_ciphertext);

    desktop.reply(json!({ "kind": "connect" }));
    let connected = desktop.wait_for("connected snapshot after rejected frames", |snapshot| {
        snapshot["sequence"].as_u64().unwrap_or(0) > 0
    });
    assert_eq!(connected["acceptsJobs"], true);

    let queued = client.tool("heron_library_search", json!({ "query": "after retries" }));
    assert_eq!(queued["result"]["structuredContent"]["status"], "pending");
    let request_id = queued["result"]["structuredContent"]["requestId"]
        .as_str()
        .unwrap()
        .to_string();
    let request = desktop.wait_for("library request after retry", |snapshot| {
        snapshot["request"]["id"] == request_id
    });
    assert_eq!(request["request"]["text"], "after retries");
    desktop.reply(json!({
        "kind": "share",
        "id": request_id,
        "rows": [{ "title": "Recovered", "text": "Channel accepted the valid client" }]
    }));
    desktop.wait_for("library request cleared", |snapshot| {
        snapshot.get("request").is_none()
    });
    let released = client.tool("heron_library_result", json!({ "requestId": request_id }));
    assert_eq!(
        released["result"]["structuredContent"],
        json!({ "materials": [{ "title": "Recovered", "text": "Channel accepted the valid client" }] })
    );
    desktop.disconnect();
    client.close();
}

#[test]
fn pair_renewal_leaves_foreign_frames_and_files_untouched() {
    let fixture = compat_fixture();
    let mut client = RpcClient::spawn(&fixture.root, &fixture.data);
    initialize_client(&mut client);
    let first = client.tool("heron_pair_desktop", json!({}))["result"]["structuredContent"].clone();
    let peer = &first["peer"];
    let address = channel_id(
        "heron-channel-v1",
        peer["project"].as_str().unwrap(),
        peer["session"].as_str().unwrap(),
        peer["fingerprint"].as_str().unwrap(),
        first["exchange"].as_str().unwrap(),
    );
    let folder = std::env::temp_dir()
        .canonicalize()
        .unwrap()
        .join(format!("heron-mcp-v1-{address}"));
    let invalid = format!(
        "heron-mcp-v1/{address}/{}\nforeign",
        peer["project"].as_str().unwrap()
    );
    let extra = folder.join("other");
    let response = folder.join("response");
    fs::write(&extra, &invalid).unwrap();
    fs::write(&response, &invalid).unwrap();
    let second = client.tool("heron_pair_desktop", json!({}));
    assert_eq!(
        second["result"]["structuredContent"]["format"],
        "heron-channel-v1"
    );
    assert_eq!(fs::read_to_string(&response).unwrap(), invalid);
    assert_eq!(fs::read_to_string(&extra).unwrap(), invalid);
    assert!(!folder.join("request").exists());
    let _ = fs::remove_file(extra);
    let _ = fs::remove_file(response);
    let _ = fs::remove_dir(&folder);
    client.close();
}

#[test]
fn persistent_signing_key_is_reused_and_unsafe_locations_are_rejected() {
    let fixture = compat_fixture();
    let key_path = fixture._temp.path().join("heron-test-signing.pem");
    fs::write(&key_path, generate_p256_pkcs8_pem().unwrap()).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&key_path, fs::Permissions::from_mode(0o600)).unwrap();
    }
    let environment = [(
        "HERON_MCP_SIGNING_KEY",
        key_path.to_string_lossy().to_string(),
    )];
    let mut first = RpcClient::spawn_with_env(&fixture.root, &fixture.data, &[], &environment);
    initialize_client(&mut first);
    let peer1 = first.tool("heron_identity", json!({}))["result"]["structuredContent"].clone();
    assert_eq!(peer1["format"], "heron-peer-v1");
    assert_eq!(peer1["persistent"], true);
    let spki = b64_decode(peer1["key"].as_str().unwrap(), 256).unwrap();
    assert!(point_from_spki(&spki).is_some());
    assert_eq!(peer1["fingerprint"], sha256_hex(&spki));
    let canonical = fs::canonicalize(&fixture.root).unwrap();
    let normalized = display_path(&canonical).replace('\\', "/");
    assert_eq!(peer1["project"], sha256_hex(normalized.as_bytes()));
    first.close();

    let mut second = RpcClient::spawn_with_env(&fixture.root, &fixture.data, &[], &environment);
    initialize_client(&mut second);
    let peer2 = second.tool("heron_identity", json!({}))["result"]["structuredContent"].clone();
    assert_eq!(peer2["persistent"], true);
    assert_eq!(peer2["fingerprint"], peer1["fingerprint"]);
    assert_eq!(peer2["key"], peer1["key"]);
    assert_ne!(peer2["session"], peer1["session"]);
    second.close();

    let inside = fixture.root.join("signing.pem");
    fs::write(&inside, generate_p256_pkcs8_pem().unwrap()).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&inside, fs::Permissions::from_mode(0o600)).unwrap();
    }
    let rejected = Command::new(env!("CARGO_BIN_EXE_heron-mcp"))
        .arg("--project")
        .arg(&fixture.root)
        .arg("--data-dir")
        .arg(&fixture.data)
        .env("HERON_MCP_SIGNING_KEY", &inside)
        .output()
        .unwrap();
    assert!(!rejected.status.success());
    let relative = Command::new(env!("CARGO_BIN_EXE_heron-mcp"))
        .arg("--project")
        .arg(&fixture.root)
        .arg("--data-dir")
        .arg(&fixture.data)
        .env("HERON_MCP_SIGNING_KEY", "relative.pem")
        .output()
        .unwrap();
    assert!(!relative.status.success());
}

fn selection_payload(sentinel: &str) -> Value {
    json!({
        "format": "heron-current-selection-v1",
        "capturedAt": now_ms(),
        "registryRevision": 1,
        "paper": {
            "path": "papers/paper.pdf",
            "pdfDigest": "sha256:paper",
            "page": 4
        },
        "code": {
            "path": "code/sub/main.py",
            "bufferDirty": true,
            "revision": 7
        },
        "theoryRanges": [{
            "origin": "unsaved_draft",
            "path": "papers/paper.pdf",
            "start": { "text": sentinel },
            "end": { "text": sentinel },
            "quote": { "text": sentinel },
            "area": {
                "page": 4,
                "left": 100,
                "top": 200,
                "right": 300,
                "bottom": 400,
                "digest": "sha256:paper"
            },
            "label": "p.4"
        }],
        "codeRanges": [{
            "origin": "editor_selection",
            "path": "code/sub/main.py",
            "start": 41,
            "end": 58,
            "snippet": "def train():",
            "hash": "sha256:code",
            "bufferDirty": true,
            "label": "main.py:41-58"
        }],
        "links": [{
            "origin": "unsaved_draft_link",
            "role": "implements",
            "theory": { "path": "papers/paper.pdf", "quote": { "text": sentinel } },
            "code": {
                "path": "code/sub/main.py",
                "start": 41,
                "end": 58,
                "snippet": "def train():",
                "hash": "sha256:code"
            },
            "label": "p.4 → main.py:41-58"
        }],
        "frameLinks": [{
            "id": "frl_one",
            "fromRegionId": "reg_a",
            "toRegionId": "reg_b",
            "fromLabel": "region",
            "toLabel": "region",
            "label": "region → region"
        }],
        "pairings": [{ "theoryIndex": 0, "codeIndex": 0, "label": "p.4 → main.py:41-58" }],
        "empty": false
    })
}

#[test]
fn desktop_current_selection_round_trip_names_every_terminal_state() {
    let fixture = compat_fixture();
    let mut client = RpcClient::spawn(&fixture.root, &fixture.data);
    initialize_client(&mut client);

    let receipt =
        client.tool("heron_pair_desktop", json!({}))["result"]["structuredContent"].clone();
    let mut desktop = DesktopSimulator::from_receipt(&receipt);
    desktop.reply(json!({ "kind": "connect" }));
    desktop.wait_for("connected snapshot", |snapshot| {
        snapshot["sequence"].as_u64().unwrap_or(0) > 0
    });

    let sentinel = "SENTINEL_UNSAVED_7c9e";
    let started = client.tool(
        "heron_current_selection",
        json!({ "note": "冒烟", "includeSelected": true }),
    );
    let started = &started["result"]["structuredContent"];
    assert_eq!(started["status"], "pending");
    let request_id = started["requestId"].as_str().unwrap().to_string();
    let expires = started["expires"].as_u64().unwrap();
    assert!(expires > now_ms(), "expires is ahead of now");

    let frame = desktop.wait_for("current selection request", |snapshot| {
        snapshot["request"]["id"] == request_id
    });
    let request = &frame["request"];
    assert_eq!(request["method"], "current_selection");
    assert_eq!(request["includeSelected"], true);
    assert!(request.get("regionId").is_none());
    let wire_text = request["text"].as_str().unwrap();
    assert!(wire_text.contains("冒烟"), "{wire_text}");
    assert!(wire_text.encode_utf16().count() <= 240);
    let wire_expires = request["expires"].as_u64().unwrap();
    let remaining = wire_expires.saturating_sub(now_ms());
    assert!(
        (115_000..=120_000).contains(&remaining),
        "unexpected selection window {remaining}"
    );

    // The library tool must not see or consume a selection ticket.
    let library_view = client.tool(
        "heron_current_selection_result",
        json!({ "requestId": request_id }),
    );
    assert_eq!(
        library_view["result"]["structuredContent"]["status"],
        "pending"
    );
    let old_tool = client.tool("heron_library_result", json!({ "requestId": request_id }));
    assert_eq!(old_tool["result"]["isError"], true);

    // A pending ticket still occupies the single slot.
    let busy = client.tool("heron_current_selection", json!({}));
    assert_eq!(busy["result"]["isError"], true);
    assert!(busy["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("Another desktop request is awaiting review or pickup"));

    desktop.reply(json!({
        "kind": "share",
        "id": request_id,
        "rows": [{
            "title": "p.4 → main.py:41-58",
            "text": selection_payload(sentinel).to_string()
        }]
    }));
    desktop.wait_for("selection request cleared", |snapshot| {
        snapshot.get("request").is_none()
    });

    let shared = client.tool(
        "heron_current_selection_result",
        json!({ "requestId": request_id }),
    )["result"]["structuredContent"]
        .clone();
    assert_eq!(shared["status"], "shared");
    assert_eq!(shared["selection"]["format"], "heron-current-selection-v1");
    assert_eq!(shared["selection"]["empty"], false);
    assert_eq!(shared["selection"]["theoryRanges"][0]["label"], "p.4");
    assert_eq!(
        shared["selection"]["codeRanges"][0]["label"],
        "main.py:41-58"
    );
    assert_eq!(
        shared["selection"]["links"][0]["label"],
        "p.4 → main.py:41-58"
    );
    assert_eq!(shared["selection"]["pairings"][0]["theoryIndex"], 0);
    assert_eq!(
        shared["selection"]["frameLinks"][0]["label"],
        "region → region"
    );
    assert_eq!(shared["items"][0]["path"], "code/sub/main.py");
    assert_eq!(shared["items"][0]["document"], "papers/paper.pdf");

    desktop.wait_for("selection audit", |snapshot| {
        snapshot["audit"].as_array().is_some_and(|rows| {
            rows.iter().any(|row| {
                row["tool"] == "heron_current_selection_result"
                    && row["paths"]
                        .as_array()
                        .is_some_and(|paths| paths.iter().any(|path| path == "code/sub/main.py"))
            })
        })
    });

    let consumed = client.tool(
        "heron_current_selection_result",
        json!({ "requestId": request_id }),
    );
    let consumed = &consumed["result"]["structuredContent"];
    assert_eq!(consumed["status"], "consumed");
    assert!(consumed.get("selection").is_none());
    assert!(consumed.get("items").is_none());
    assert!(!consumed.to_string().contains(sentinel));

    // A second request can be declined, and a refusal never carries data.
    let second =
        client.tool("heron_current_selection", json!({}))["result"]["structuredContent"].clone();
    let second_id = second["requestId"].as_str().unwrap().to_string();
    desktop.wait_for("second selection request", |snapshot| {
        snapshot["request"]["id"] == second_id
    });
    desktop.reply(json!({ "kind": "decline", "id": second_id }));
    desktop.wait_for("second request cleared", |snapshot| {
        snapshot.get("request").is_none()
    });
    let declined = client.tool(
        "heron_current_selection_result",
        json!({ "requestId": second_id }),
    );
    let declined = &declined["result"];
    assert_eq!(declined["structuredContent"]["status"], "declined");
    assert!(declined["structuredContent"].get("selection").is_none());
    assert!(declined["structuredContent"].get("items").is_none());
    assert!(!declined.to_string().contains(sentinel));

    // The slot is free again, and library tickets stay invisible to G2.
    let library = client.tool("heron_library_search", json!({ "query": "private-query" }))
        ["result"]["structuredContent"]
        .clone();
    let library_id = library["requestId"].as_str().unwrap().to_string();
    let wrong_tool = client.tool(
        "heron_current_selection_result",
        json!({ "requestId": library_id }),
    );
    assert_eq!(
        wrong_tool["result"]["structuredContent"]["status"],
        "not_found"
    );
    desktop.wait_for("library request", |snapshot| {
        snapshot["request"]["id"] == library_id
    });
    desktop.reply(json!({ "kind": "decline", "id": library_id }));
    desktop.wait_for("library request cleared", |snapshot| {
        snapshot.get("request").is_none()
    });
    let still_waiting = client.tool("heron_library_result", json!({ "requestId": library_id }));
    assert_eq!(still_waiting["result"]["isError"], true);
    assert!(still_waiting["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("Desktop approval required"));

    let unknown = client.tool(
        "heron_current_selection_result",
        json!({ "requestId": random_uuid_v4().unwrap() }),
    );
    assert_eq!(
        unknown["result"]["structuredContent"]["status"],
        "not_found"
    );
    desktop.disconnect();
    client.close();
}
