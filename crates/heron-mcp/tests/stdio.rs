use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;

use heron_domain::links_yaml;
use heron_domain::{CodeBlock, Evidence, LinksFile, LINKS_PATH};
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

#[path = "stdio/database.rs"]
mod database;
#[path = "stdio/desktop.rs"]
mod desktop;
#[path = "stdio/extraction.rs"]
mod extraction;
