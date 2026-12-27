use std::collections::{HashMap, HashSet};
use std::fs::{self, File, Metadata, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use serde_json::{json, Value};

use crate::crypto::{
    b64_decode, b64_encode, channel_id, is_legacy_job_id, now_ms, random_uuid_v4, ChannelKeys,
    Direction, ExchangeKeyPair, CHANNEL_LIMIT,
};
use crate::identity::SigningIdentity;

pub const WAITING: &str = "Desktop approval required. No material available.";
const NOT_CONNECTED: &str = "MCP desktop session is not connected";
const INVALID_SELECTION: &str = "The desktop shared a selection payload this server cannot read.";
/// Distinct from [`WAITING`] so a client can tell "not connected" from "busy".
pub const SLOT_BUSY: &str = "Another desktop request is awaiting review or pickup";
/// Wire `method` of the read-only current-selection request.
pub const METHOD_CURRENT_SELECTION: &str = "current_selection";
const SELECTION_REQUEST_WAIT: u64 = 120_000;
const TERMINAL_RECEIPT_TTL: u64 = 60_000;
const NO_TASK: &str = "No active desktop task for this connection.";
const INVALID_RESULT: &str =
    "Return an unmodified proposal, review draft or a short heron-batch-v1 report for this task.";
const LINK_WAIT: u64 = 45_000;
const PAIR_WAIT: u64 = 120_000;
const REQUEST_WAIT: u64 = 10 * 60_000;
const RESULT_WAIT: u64 = 60_000;
const HEARTBEAT_PUBLISH: u64 = 5_000;

pub(crate) type FileId = (u64, u64);

pub struct ChannelManager {
    root: PathBuf,
    project: String,
    session: String,
    inner: Mutex<Option<ChannelSession>>,
}

impl ChannelManager {
    pub fn new(root: PathBuf, project: String, session: String) -> Self {
        Self {
            root,
            project,
            session,
            inner: Mutex::new(None),
        }
    }

    pub fn start_background(self: &Arc<Self>) {
        let weak = Arc::downgrade(self);
        let _ = thread::Builder::new()
            .name("heron-mcp-channel".into())
            .spawn(move || loop {
                thread::sleep(Duration::from_millis(100));
                let Some(manager) = weak.upgrade() else {
                    break;
                };
                manager.tick();
            });
    }

    pub fn pair(&self, identity: &SigningIdentity) -> Result<Value, String> {
        let root = fs::canonicalize(&self.root)
            .map_err(|_| "Cannot resolve the project root".to_string())?;
        let exchange = ExchangeKeyPair::generate()?;
        let peer = identity.peer();
        let receipt = json!({
            "format": "heron-channel-v1",
            "peer": peer,
            "exchange": exchange.exchange()
        });
        let address = channel_id(
            "heron-channel-v1",
            &self.project,
            &self.session,
            peer.get("fingerprint")
                .and_then(Value::as_str)
                .unwrap_or_default(),
            exchange.exchange(),
        );
        let temp = std::env::temp_dir()
            .canonicalize()
            .map_err(|_| "Cannot resolve the temporary directory".to_string())?;
        let folder = temp.join(format!("heron-mcp-v1-{address}"));
        if folder.starts_with(&root) || root.starts_with(&folder) {
            return Err(WAITING.into());
        }
        let prefix = format!("heron-mcp-v1/{address}/{}\n", self.project);
        let offer_packet = json!({ "format": "heron-offer-v1" });
        let envelope = identity.seal(offer_packet, &address)?;
        let offer = format!(
            ".{}",
            b64_encode(
                &serde_json::to_vec(&envelope)
                    .map_err(|_| "Cannot encode the pairing offer".to_string())?
            )
        );
        let folder_id = create_channel_folder(&folder)?;
        if initialize_channel_frames(
            &folder,
            folder_id,
            format!("{prefix}.").as_bytes(),
            format!("{prefix}{offer}").as_bytes(),
        )
        .is_err()
        {
            return Err(WAITING.into());
        }
        let now = now_ms();
        let session = ChannelSession {
            folder,
            folder_id,
            address,
            prefix,
            expected_request: offer,
            expected_response: ".".into(),
            expected_outgoing: None,
            expires: now + PAIR_WAIT,
            exchange,
            client_exchange: None,
            cipher: None,
            last_serial: 0,
            previous: ".".into(),
            ended: false,
            sequence: 0,
            last_published: 0,
            published_audit: 0,
            audit_number: 0,
            audit: Vec::new(),
            request: None,
            result: None,
            terminal: None,
            jobs: JobsState::default(),
            failures: 0,
            dirty: false,
        };
        let mut guard = self
            .inner
            .lock()
            .map_err(|_| "Channel state is unavailable".to_string())?;
        if let Some(mut previous) = guard.take() {
            previous.close();
        }
        *guard = Some(session);
        Ok(receipt)
    }

    pub fn request(
        &self,
        query: &str,
        method: &str,
        region_id: Option<&str>,
    ) -> Result<Value, String> {
        self.request_with_ttl(query, method, region_id, false, REQUEST_WAIT)
    }

    /// Ask the desktop for a material request with an explicit lifetime.
    ///
    /// `include_selected` is only meaningful for [`METHOD_CURRENT_SELECTION`]
    /// and adds the `includeSelected` wire key the desktop reads.
    pub fn request_with_ttl(
        &self,
        query: &str,
        method: &str,
        region_id: Option<&str>,
        include_selected: bool,
        ttl_ms: u64,
    ) -> Result<Value, String> {
        self.request_material(query, method, region_id, include_selected, ttl_ms, None)
    }

    fn request_material(
        &self,
        query: &str,
        method: &str,
        region_id: Option<&str>,
        include_selected: bool,
        ttl_ms: u64,
        intent: Option<crate::selection_task::Intent>,
    ) -> Result<Value, String> {
        let now = now_ms();
        let mut guard = self.lock()?;
        let live = guard.as_mut().ok_or_else(|| WAITING.to_string())?;
        live.expire(now);
        if !live.connected(now) {
            return Err(WAITING.into());
        }
        live.jobs.expire(now, &mut live.dirty);
        if intent.is_some() && live.jobs.task.is_some() {
            return Err("A desktop task is already active. Use heron_take_task first.".into());
        }
        if live.request.is_some() || live.result.is_some() {
            return Err(SLOT_BUSY.into());
        }
        let id = random_uuid_v4()?;
        let mut request = json!({
            "id": id,
            "text": query,
            "method": method,
            "expires": now.saturating_add(ttl_ms)
        });
        if let Some(region_id) = region_id {
            if let Some(object) = request.as_object_mut() {
                object.insert("regionId".into(), json!(region_id));
            }
        }
        if include_selected {
            if let Some(object) = request.as_object_mut() {
                object.insert("includeSelected".into(), json!(true));
            }
        }
        if let Some(intent) = intent {
            request["intent"] = json!(intent);
        }
        live.terminal = None;
        live.request = Some(request);
        live.dirty = true;
        // The library tools keep their exact two-key receipt (an existing test
        // pins that key set); only the selection ticket also names its expiry.
        let mut receipt = json!({ "status": "pending", "requestId": id });
        if method == METHOD_CURRENT_SELECTION {
            receipt["expires"] = json!(now.saturating_add(ttl_ms));
        }
        Ok(receipt)
    }

    /// Read-only request for the desktop's current unsaved selection.
    pub fn request_selection(&self, note: &str, include_selected: bool) -> Result<Value, String> {
        self.request_selection_with_ttl(note, include_selected, SELECTION_REQUEST_WAIT)
    }

    pub(crate) fn request_analysis(
        &self,
        note: &str,
        include_selected: bool,
        intent: crate::selection_task::Intent,
    ) -> Result<Value, String> {
        let purpose = match intent {
            crate::selection_task::Intent::Explain => "查找对应实现",
            crate::selection_task::Intent::Split => "按步骤细分",
        };
        let text = if note.is_empty() {
            purpose.to_string()
        } else {
            format!("{purpose} · {note}")
        };
        self.request_material(
            &text,
            METHOD_CURRENT_SELECTION,
            None,
            include_selected,
            SELECTION_REQUEST_WAIT,
            Some(intent),
        )
    }

    /// Same as [`ChannelManager::request_selection`] with a caller-chosen
    /// lifetime, so integration tests do not have to wait two minutes.
    pub fn request_selection_with_ttl(
        &self,
        note: &str,
        include_selected: bool,
        ttl_ms: u64,
    ) -> Result<Value, String> {
        let subject = if include_selected {
            "读取当前选区"
        } else {
            "读取当前未保存框选"
        };
        let text = if note.trim().is_empty() {
            subject.to_string()
        } else {
            format!("{subject} · {}", note.trim())
        };
        self.request_with_ttl(
            &text,
            METHOD_CURRENT_SELECTION,
            None,
            include_selected,
            ttl_ms,
        )
    }

    pub fn result(&self, request_id: &str) -> Result<Value, String> {
        let now = now_ms();
        let mut guard = self.lock()?;
        let live = guard.as_mut().ok_or_else(|| WAITING.to_string())?;
        live.expire(now);
        let Some(result) = live.result.as_ref() else {
            return Err(WAITING.into());
        };
        // A selection ticket is only reachable through `selection_result`; the
        // library tool must not consume or expose it.
        if result.method == METHOD_CURRENT_SELECTION {
            return Err(WAITING.into());
        }
        if result.id != request_id || result.expires <= now {
            return Err(WAITING.into());
        }
        let Some(result) = live.result.take() else {
            return Err(WAITING.into());
        };
        Ok(json!({ "materials": result.rows }))
    }

    /// Six-state read of a selection ticket. Unlike [`ChannelManager::result`]
    /// it names the terminal outcome, because a selection request is not a
    /// library enumeration guess: the desktop already showed it to the user.
    pub fn selection_result(&self, request_id: &str) -> Result<Value, String> {
        let now = now_ms();
        let mut guard = self.lock().map_err(|_| NOT_CONNECTED.to_string())?;
        let Some(live) = guard.as_mut() else {
            return Err(NOT_CONNECTED.into());
        };
        live.expire(now);
        if !live.connected(now) {
            return Ok(json!({ "requestId": request_id, "status": "not_found" }));
        }
        if live.result.as_ref().is_some_and(|result| {
            result.id == request_id && result.method == METHOD_CURRENT_SELECTION
        }) {
            let result = live.result.take().expect("checked above");
            if result.expires <= now {
                return Ok(json!({ "requestId": request_id, "status": "not_found" }));
            }
            let Some(row) = result.rows.first() else {
                return Err(INVALID_SELECTION.into());
            };
            let Some(text) = row.get("text").and_then(Value::as_str) else {
                return Err(INVALID_SELECTION.into());
            };
            let selection: Value = serde_json::from_str(text).map_err(|_| INVALID_SELECTION)?;
            if selection.get("format").and_then(Value::as_str)
                != Some(heron_domain::SELECTION_FORMAT)
            {
                return Err(INVALID_SELECTION.into());
            }
            live.terminal = Some(TerminalReceipt {
                id: request_id.to_string(),
                outcome: "consumed",
                expires: now.saturating_add(TERMINAL_RECEIPT_TTL),
            });
            let mut out = json!({
                "requestId": request_id,
                "status": "shared",
                "finishedAt": now,
                "selection": selection
            });
            if live
                .jobs
                .task
                .as_ref()
                .is_some_and(|job| job["id"] == request_id && job.get("selection").is_some())
            {
                out["taskId"] = json!(request_id);
                out["next"] = json!("Call heron_take_task now, verify code via heron_find_code, then send heron_submit_result.");
            }
            let items = selection_audit_items(&selection);
            if !items.is_empty() {
                out["items"] = Value::Array(items);
            }
            return Ok(out);
        }
        if live
            .request
            .as_ref()
            .filter(|request| {
                request.get("method").and_then(Value::as_str) == Some(METHOD_CURRENT_SELECTION)
            })
            .and_then(|request| request.get("id").and_then(Value::as_str))
            == Some(request_id)
        {
            let expires = live
                .request
                .as_ref()
                .and_then(|request| request.get("expires").and_then(Value::as_u64))
                .unwrap_or(now);
            return Ok(json!({
                "requestId": request_id,
                "status": "pending",
                "expires": expires
            }));
        }
        if live
            .terminal
            .as_ref()
            .is_some_and(|receipt| receipt.id == request_id && receipt.expires > now)
        {
            let outcome = live
                .terminal
                .as_ref()
                .map(|receipt| receipt.outcome)
                .unwrap_or("expired");
            return Ok(json!({
                "requestId": request_id,
                "status": outcome,
                "finishedAt": now
            }));
        }
        Ok(json!({ "requestId": request_id, "status": "not_found" }))
    }

    pub fn take_task(&self) -> Result<Value, String> {
        let now = now_ms();
        let mut guard = self.lock()?;
        let live = guard.as_mut().ok_or_else(|| WAITING.to_string())?;
        live.expire(now);
        if !live.connected(now) {
            return Err(WAITING.into());
        }
        let mut dirty = false;
        let task = live.jobs.take(now, &mut dirty);
        if dirty {
            live.dirty = true;
        }
        task.ok_or_else(|| NO_TASK.to_string())
    }

    /// A read grant exists only for a selection explicitly sent from the
    /// connected desktop and picked up by this same client. Legacy jobs and
    /// ordinary read-only selection tickets do not grant code search.
    pub(crate) fn selection_job(
        &self,
        id: &str,
    ) -> Result<Option<crate::selection_task::SelectionTask>, String> {
        let now = now_ms();
        let mut guard = self.lock()?;
        let live = guard.as_mut().ok_or(NO_TASK)?;
        live.expire(now);
        if !live.connected(now) {
            return Err(NO_TASK.into());
        }
        live.jobs.expire(now, &mut live.dirty);
        let task = live
            .jobs
            .task
            .as_ref()
            .filter(|v| {
                v["id"].as_str() == Some(id)
                    && live
                        .jobs
                        .progress
                        .as_ref()
                        .is_some_and(|p| p.stage == JobStage::Reading)
            })
            .ok_or(NO_TASK)?;
        if task.get("selection").is_none() {
            return Ok(None);
        }
        serde_json::from_value(task.clone())
            .map(Some)
            .map_err(|_| NO_TASK.into())
    }

    pub fn submit_result(&self, task_id: &str, result: &str) -> Result<Value, String> {
        let now = now_ms();
        let mut guard = self.lock()?;
        let live = guard.as_mut().ok_or_else(|| WAITING.to_string())?;
        live.expire(now);
        if !live.connected(now) {
            return Err(WAITING.into());
        }
        let mut dirty = false;
        let response = live
            .jobs
            .submit(task_id, result, now, &mut dirty)
            .map_err(|error| error.to_string())?;
        if dirty {
            live.dirty = true;
        }
        Ok(response)
    }

    pub fn track_document(&self, file: &str, offset: u64, document: &Value) {
        let now = now_ms();
        let Ok(mut guard) = self.lock() else {
            return;
        };
        let Some(live) = guard.as_mut() else {
            return;
        };
        live.expire(now);
        if !live.connected(now) {
            return;
        }
        let mut dirty = false;
        live.jobs.read(file, offset, document, now, &mut dirty);
        if dirty {
            live.dirty = true;
        }
    }

    pub fn record(&self, tool: &str, candidate_paths: &[String]) {
        let now = now_ms();
        let Ok(mut guard) = self.lock() else {
            return;
        };
        let Some(live) = guard.as_mut() else {
            return;
        };
        if !live.connected(now) {
            return;
        }
        let mut seen = HashSet::new();
        let mut paths = Vec::new();
        for path in candidate_paths {
            if paths.len() >= 12 {
                break;
            }
            if safely_relative_path(path) && seen.insert(path.clone()) {
                paths.push(path.clone());
            }
        }
        live.audit_number = live.audit_number.saturating_add(1);
        live.audit.insert(
            0,
            json!({
                "tool": tool,
                "paths": paths,
                "seq": live.audit_number,
                "time": now
            }),
        );
        live.audit.truncate(64);
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Option<ChannelSession>>, String> {
        self.inner
            .lock()
            .map_err(|_| "Channel state is unavailable".to_string())
    }

    fn tick(&self) {
        let Ok(mut guard) = self.lock() else {
            return;
        };
        let Some(live) = guard.as_mut() else {
            return;
        };
        live.step();
        if live.ended {
            let _ = guard.take();
        }
    }
}

impl Drop for ChannelManager {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.inner.lock() {
            if let Some(mut live) = guard.take() {
                live.close();
            }
        }
    }
}

struct ChannelSession {
    folder: PathBuf,
    folder_id: FileId,
    address: String,
    prefix: String,
    expected_request: String,
    expected_response: String,
    expected_outgoing: Option<String>,
    expires: u64,
    exchange: ExchangeKeyPair,
    client_exchange: Option<String>,
    cipher: Option<ChannelKeys>,
    last_serial: u64,
    previous: String,
    ended: bool,
    sequence: u64,
    last_published: u64,
    published_audit: u64,
    audit_number: u64,
    audit: Vec<Value>,
    request: Option<Value>,
    result: Option<LibraryResult>,
    /// Last terminal outcome of a selection ticket. Scalars only: never data.
    terminal: Option<TerminalReceipt>,
    jobs: JobsState,
    failures: u32,
    dirty: bool,
}

struct LibraryResult {
    id: String,
    /// Wire `method` of the request this result satisfied.
    method: String,
    rows: Vec<Value>,
    expires: u64,
}

/// A selection ticket that ended without (or after) delivering data.
struct TerminalReceipt {
    id: String,
    /// `declined`, `expired` or `consumed`.
    outcome: &'static str,
    expires: u64,
}

impl ChannelSession {
    fn connected(&self, now: u64) -> bool {
        !self.ended && self.cipher.is_some() && self.expires > now
    }

    fn expire(&mut self, now: u64) {
        if self.ended {
            return;
        }
        if self.expires <= now {
            self.close();
            return;
        }
        self.clear_expired(now);
    }

    /// Drop the pending request, result and receipt that outlived their TTL.
    /// A selection request leaves a scalar-only terminal receipt so the client
    /// can distinguish "nobody answered" from "never asked".
    fn clear_expired(&mut self, now: u64) {
        if self
            .request
            .as_ref()
            .and_then(|request| request.get("expires").and_then(Value::as_u64))
            .is_some_and(|expires| expires <= now)
        {
            if let Some(request) = self.request.take() {
                let selection =
                    request.get("method").and_then(Value::as_str) == Some(METHOD_CURRENT_SELECTION);
                if selection {
                    if let Some(id) = request.get("id").and_then(Value::as_str) {
                        self.terminal = Some(TerminalReceipt {
                            id: id.to_string(),
                            outcome: "expired",
                            expires: now.saturating_add(TERMINAL_RECEIPT_TTL),
                        });
                    }
                }
            }
            self.dirty = true;
        }
        if self
            .result
            .as_ref()
            .is_some_and(|result| result.expires <= now)
        {
            self.result = None;
        }
        if self
            .terminal
            .as_ref()
            .is_some_and(|receipt| receipt.expires <= now)
        {
            self.terminal = None;
        }
    }

    fn step(&mut self) {
        if self.ended {
            return;
        }
        let now = now_ms();
        if now > self.expires {
            self.close();
            return;
        }
        self.clear_expired(now);
        match self.read_response_value() {
            Ok(value) => {
                self.failures = 0;
                if let Err(()) = self.accept_response(&value, now) {
                    self.failures += 1;
                    if self.failures > 20 {
                        self.close();
                        return;
                    }
                }
            }
            Err(()) => {
                self.failures += 1;
                if self.failures > 20 {
                    self.close();
                    return;
                }
            }
        }
        if self.ended {
            return;
        }
        if self.cipher.is_some()
            && (self.dirty
                || self.audit_number != self.published_audit
                || now.saturating_sub(self.last_published) > HEARTBEAT_PUBLISH)
            && self.publish(now).is_err()
        {
            self.failures += 1;
            if self.failures > 20 {
                self.close();
            }
        }
    }

    fn read_response_value(&self) -> Result<String, ()> {
        self.check_folder()?;
        let text = read_frame(
            &self.folder.join("response"),
            &self.prefix,
            CHANNEL_LIMIT + self.prefix.len(),
            false,
        )?;
        Ok(text)
    }

    fn accept_response(&mut self, value: &str, now: u64) -> Result<(), ()> {
        if value == self.previous {
            return Ok(());
        }
        let (client, encrypted) = value.split_once('.').ok_or(())?;
        if client.is_empty() || client.len() > 128 || encrypted.is_empty() {
            return Err(());
        }
        let client_bytes = b64_decode(client, 128).map_err(|_| ())?;
        if client_bytes.len() != 65 {
            return Err(());
        }
        if let Some(existing) = &self.client_exchange {
            if existing != client {
                return Err(());
            }
        }
        let first_connection = self.cipher.is_none();
        let (plaintext, candidate) = if let Some(cipher) = &self.cipher {
            (
                cipher
                    .open(Direction::Response, encrypted)
                    .map_err(|_| ())?,
                None,
            )
        } else {
            let keys = self.exchange.agree(client, &self.address).map_err(|_| ())?;
            let plaintext = keys.open(Direction::Response, encrypted).map_err(|_| ())?;
            (plaintext, Some((client.to_string(), keys)))
        };
        let body: Value = serde_json::from_slice(&plaintext).map_err(|_| ())?;
        let Some(serial) = body.get("serial").and_then(Value::as_u64) else {
            return Err(());
        };
        let Some(sent) = body.get("sent").and_then(Value::as_u64) else {
            return Err(());
        };
        if serial <= self.last_serial || now.abs_diff(sent) > 45_000 {
            return Err(());
        }
        if first_connection && body.get("kind").and_then(Value::as_str) != Some("connect") {
            return Err(());
        }
        let share_rows = if !first_connection
            && body.get("kind").and_then(Value::as_str) == Some("share")
            && self.request_id_matches(body.get("id"))
            && self
                .request
                .as_ref()
                .and_then(|request| request.get("expires").and_then(Value::as_u64))
                .is_some_and(|expires| expires > now)
        {
            Some(public_rows(body.get("rows")).ok_or(())?)
        } else {
            None
        };
        if first_connection {
            let Some((client, keys)) = candidate else {
                return Err(());
            };
            self.client_exchange = Some(client);
            self.cipher = Some(keys);
        }
        self.last_serial = serial;
        self.expected_response = value.to_string();
        match body.get("kind").and_then(Value::as_str).unwrap_or_default() {
            "disconnect" if !first_connection => {
                self.close();
                return Ok(());
            }
            "decline" if !first_connection => {
                if self.request_id_matches(body.get("id")) {
                    if let Some(request) = self.request.take() {
                        let selection = request.get("method").and_then(Value::as_str)
                            == Some(METHOD_CURRENT_SELECTION);
                        if selection {
                            if let Some(id) = request.get("id").and_then(Value::as_str) {
                                self.terminal = Some(TerminalReceipt {
                                    id: id.to_string(),
                                    outcome: "declined",
                                    expires: now.saturating_add(TERMINAL_RECEIPT_TTL),
                                });
                            }
                        }
                    }
                    self.dirty = true;
                }
            }
            "share" => {
                if let Some(rows) = share_rows {
                    let request_id = self
                        .request
                        .as_ref()
                        .and_then(|request| request.get("id").and_then(Value::as_str))
                        .unwrap_or_default()
                        .to_string();
                    let method = self
                        .request
                        .as_ref()
                        .and_then(|request| request.get("method").and_then(Value::as_str))
                        .unwrap_or_default()
                        .to_string();
                    let request_expires = self
                        .request
                        .as_ref()
                        .and_then(|request| request.get("expires").and_then(Value::as_u64))
                        .unwrap_or(now);
                    // A selection result keeps its own one-minute pickup window
                    // instead of shrinking to the request's remainder.
                    let expires = if method == METHOD_CURRENT_SELECTION {
                        now.saturating_add(RESULT_WAIT)
                    } else {
                        now.saturating_add(RESULT_WAIT).min(request_expires)
                    };
                    self.result = Some(LibraryResult {
                        id: request_id,
                        method,
                        rows,
                        expires,
                    });
                    self.request = None;
                    self.dirty = true;
                }
            }
            _ => {}
        }
        self.jobs.accept(body.get("job"), now, &mut self.dirty);
        self.expires = now + LINK_WAIT;
        self.previous = value.to_string();
        Ok(())
    }

    fn request_id_matches(&self, id: Option<&Value>) -> bool {
        let Some(id) = id.and_then(Value::as_str) else {
            return false;
        };
        self.request
            .as_ref()
            .and_then(|request| request.get("id").and_then(Value::as_str))
            == Some(id)
    }

    fn publish(&mut self, now: u64) -> Result<(), ()> {
        let cipher = self.cipher.as_ref().ok_or(())?.clone();
        let mut audit = Vec::new();
        let mut bytes = 0usize;
        for item in &self.audit {
            let item_bytes = serde_json::to_vec(item).map_err(|_| ())?.len();
            if bytes + item_bytes > 48_000 {
                break;
            }
            bytes += item_bytes;
            audit.push(item.clone());
        }
        let sequence = self.sequence.saturating_add(1);
        let mut snapshot = serde_json::Map::new();
        snapshot.insert("sequence".into(), json!(sequence));
        snapshot.insert("time".into(), json!(now));
        snapshot.insert("audit".into(), Value::Array(audit));
        snapshot.insert("acceptsJobs".into(), json!(true));
        if let Some(request) = &self.request {
            snapshot.insert("request".into(), request.clone());
        }
        if let Some(job) = self.jobs.progress_value(now) {
            snapshot.insert("job".into(), job);
        }
        let plaintext = serde_json::to_vec(&Value::Object(snapshot)).map_err(|_| ())?;
        let message = cipher
            .seal(Direction::Request, &plaintext)
            .map_err(|_| ())?;
        self.check_folder()?;
        let outgoing = self.folder.join("outgoing");
        if outgoing.exists() {
            return Err(());
        }
        write_new_frame(&outgoing, format!("{}{}", self.prefix, message).as_bytes())
            .map_err(|_| ())?;
        self.expected_outgoing = Some(message.clone());
        if self
            .check_expected("request", &self.expected_request)
            .is_err()
            || self.check_expected("outgoing", &message).is_err()
        {
            self.cleanup_outgoing();
            return Err(());
        }
        if fs::rename(&outgoing, self.folder.join("request")).is_err() {
            self.cleanup_outgoing();
            return Err(());
        }
        self.expected_outgoing = None;
        self.expected_request = message;
        self.sequence = sequence;
        self.last_published = now;
        self.published_audit = self.audit_number;
        self.dirty = false;
        Ok(())
    }

    fn check_expected(&self, name: &str, expected: &str) -> Result<(), ()> {
        let path = self.folder.join(name);
        let actual = read_frame(
            &path,
            &self.prefix,
            CHANNEL_LIMIT + self.prefix.len(),
            false,
        )?;
        if actual == expected {
            Ok(())
        } else {
            Err(())
        }
    }

    fn cleanup_outgoing(&mut self) {
        if let Some(expected) = self.expected_outgoing.take() {
            if self.check_expected("outgoing", &expected).is_ok() {
                let _ = fs::remove_file(self.folder.join("outgoing"));
            }
        }
    }

    fn check_folder(&self) -> Result<(), ()> {
        if folder_identity(&self.folder).map_err(|_| ())? != self.folder_id {
            return Err(());
        }
        Ok(())
    }

    fn close(&mut self) {
        if self.ended {
            return;
        }
        self.ended = true;
        self.jobs.clear(&mut self.dirty);
        self.request = None;
        self.result = None;
        let folder_same = self.check_folder().is_ok();
        if folder_same {
            for (name, expected) in [
                ("request", Some(self.expected_request.as_str())),
                ("response", Some(self.expected_response.as_str())),
                ("outgoing", self.expected_outgoing.as_deref()),
            ] {
                if let Some(expected) = expected {
                    if self.check_expected(name, expected).is_ok() {
                        let _ = fs::remove_file(self.folder.join(name));
                    }
                }
            }
            let _ = fs::remove_dir(&self.folder);
        }
    }
}

fn create_channel_folder(folder: &Path) -> Result<FileId, String> {
    #[allow(unused_mut)]
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(folder).map_err(|_| WAITING.to_string())?;
    let meta = fs::symlink_metadata(folder).map_err(|_| WAITING.to_string())?;
    if !meta.is_dir()
        || is_link_or_reparse(&meta)
        || fs::canonicalize(folder).map_err(|_| WAITING.to_string())? != folder
    {
        return Err(WAITING.into());
    }
    let directory = open_directory(folder)?;
    if fs::canonicalize(folder).map_err(|_| WAITING.to_string())? != folder {
        return Err(WAITING.into());
    }
    heron_exec::file_identity(&directory).ok_or_else(|| WAITING.to_string())
}

pub(crate) fn folder_identity(folder: &Path) -> Result<FileId, String> {
    let metadata = fs::symlink_metadata(folder).map_err(|_| WAITING.to_string())?;
    if !metadata.is_dir()
        || is_link_or_reparse(&metadata)
        || fs::canonicalize(folder).map_err(|_| WAITING.to_string())? != folder
    {
        return Err(WAITING.into());
    }
    let directory = open_directory(folder)?;
    if fs::canonicalize(folder).map_err(|_| WAITING.to_string())? != folder {
        return Err(WAITING.into());
    }
    heron_exec::file_identity(&directory).ok_or_else(|| WAITING.to_string())
}

fn open_directory(folder: &Path) -> Result<File, String> {
    #[allow(unused_mut)]
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        options.custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT);
    }
    options.open(folder).map_err(|_| WAITING.to_string())
}

#[derive(Clone)]
struct CreatedFrame {
    path: PathBuf,
    identity: FileId,
    content: Vec<u8>,
}

fn initialize_channel_frames(
    folder: &Path,
    folder_id: FileId,
    response: &[u8],
    request: &[u8],
) -> Result<(), String> {
    let mut created = Vec::new();
    let initialized = (|| -> Result<(), String> {
        created.push(create_new_frame(&folder.join("response"), response)?);
        created.push(create_new_frame(&folder.join("request"), request)?);
        Ok(())
    })();
    if initialized.is_err() {
        for frame in created.iter().rev() {
            remove_created_frame(frame);
        }
        remove_empty_folder(folder, folder_id);
    }
    initialized
}

fn create_new_frame(path: &Path, content: &[u8]) -> Result<CreatedFrame, String> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path).map_err(|error| error.to_string())?;
    let Some(identity) = heron_exec::file_identity(&file) else {
        drop(file);
        let _ = fs::remove_file(path);
        return Err("Cannot identify the channel frame".into());
    };
    if let Err(error) = file.write_all(content).and_then(|_| file.sync_data()) {
        drop(file);
        let owned = File::open(path).is_ok_and(|current| {
            heron_exec::file_identity(&current) == Some(identity)
                && heron_exec::file_link_count(&current) == Some(1)
                && fs::canonicalize(path).ok().as_deref() == Some(path)
        });
        if owned {
            let _ = fs::remove_file(path);
        }
        return Err(error.to_string());
    }
    Ok(CreatedFrame {
        path: path.to_path_buf(),
        identity,
        content: content.to_vec(),
    })
}

fn write_new_frame(path: &Path, content: &[u8]) -> Result<(), String> {
    create_new_frame(path, content).map(|_| ())
}

fn remove_created_frame(frame: &CreatedFrame) {
    if file_matches(&frame.path, frame.identity, &frame.content) {
        let _ = fs::remove_file(&frame.path);
    }
}

pub(crate) fn file_matches(path: &Path, identity: FileId, expected: &[u8]) -> bool {
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return false;
    };
    if !metadata.is_file()
        || is_link_or_reparse(&metadata)
        || metadata.len() != expected.len() as u64
        || fs::canonicalize(path).ok().as_deref() != Some(path)
    {
        return false;
    }
    let Ok(mut file) = File::open(path) else {
        return false;
    };
    if heron_exec::file_identity(&file) != Some(identity)
        || heron_exec::file_link_count(&file) != Some(1)
    {
        return false;
    }
    let Ok(before) = file.metadata() else {
        return false;
    };
    if !before.is_file() || before.len() != expected.len() as u64 {
        return false;
    }
    let mut bytes = Vec::with_capacity(expected.len());
    if (&mut file)
        .take(expected.len() as u64 + 1)
        .read_to_end(&mut bytes)
        .is_err()
        || bytes != expected
    {
        return false;
    }
    let Ok(after) = file.metadata() else {
        return false;
    };
    let Ok(current) = fs::symlink_metadata(path) else {
        return false;
    };
    if !current.is_file()
        || is_link_or_reparse(&current)
        || current.len() != before.len()
        || after.len() != before.len()
        || heron_exec::file_identity(&file) != Some(identity)
        || heron_exec::file_link_count(&file) != Some(1)
    {
        return false;
    }
    let Ok(path_file) = File::open(path) else {
        return false;
    };
    heron_exec::file_identity(&path_file) == Some(identity)
        && heron_exec::file_link_count(&path_file) == Some(1)
}

fn remove_empty_folder(folder: &Path, folder_id: FileId) {
    if folder_identity(folder).ok() == Some(folder_id) {
        let _ = fs::remove_dir(folder);
    }
}

pub(crate) fn read_frame(
    path: &Path,
    prefix: &str,
    limit: usize,
    allow_empty: bool,
) -> Result<String, ()> {
    let metadata = fs::symlink_metadata(path).map_err(|_| ())?;
    if !metadata.is_file()
        || is_link_or_reparse(&metadata)
        || metadata.len() > limit as u64
        || fs::canonicalize(path).map_err(|_| ())? != path
    {
        return Err(());
    }
    let mut file = File::open(path).map_err(|_| ())?;
    let before = file.metadata().map_err(|_| ())?;
    if !before.is_file()
        || heron_exec::file_link_count(&file) != Some(1)
        || before.len() > limit as u64
    {
        return Err(());
    }
    let mut bytes = Vec::with_capacity(before.len() as usize);
    (&mut file)
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| ())?;
    let after = file.metadata().map_err(|_| ())?;
    if bytes.len() as u64 != before.len() || after.len() != before.len() || bytes.len() > limit {
        return Err(());
    }
    let text = std::str::from_utf8(&bytes).map_err(|_| ())?;
    let body = text.strip_prefix(prefix).ok_or(())?;
    if body.is_empty() && !allow_empty {
        return Err(());
    }
    if !body
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || b"+/=.".contains(&byte))
    {
        return Err(());
    }
    Ok(body.to_string())
}

fn public_rows(value: Option<&Value>) -> Option<Vec<Value>> {
    let rows = value?.as_array()?;
    if rows.len() > 8 {
        return None;
    }
    let mut output = Vec::with_capacity(rows.len());
    for row in rows {
        let object = row.as_object()?;
        let title = object.get("title")?.as_str()?;
        let text = object.get("text")?.as_str()?;
        if utf16_len(title) > 1024 || utf16_len(text) > 8192 {
            return None;
        }
        output.push(json!({ "title": title, "text": text }));
    }
    let size = serde_json::to_vec(&output).ok()?.len();
    (size <= 65_536).then_some(output)
}

/// Paths a successful selection share touched, in the shape `Server::record_tool`
/// already collects. Only `shared` results carry this, so a declined, expired or
/// consumed ticket never writes a path into the desktop audit list.
pub(crate) fn selection_audit_items(selection: &Value) -> Vec<Value> {
    let path_of = |value: &Value| {
        value
            .get("path")
            .and_then(Value::as_str)
            .map(str::to_string)
    };
    let theory = selection.get("theoryRanges").and_then(Value::as_array);
    let code = selection.get("codeRanges").and_then(Value::as_array);
    let mut rows: Vec<(Option<String>, Option<String>)> = Vec::new();
    let mut paired_theory = HashSet::new();
    let mut paired_code = HashSet::new();
    for pairing in selection
        .get("pairings")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
    {
        let theory_index = pairing
            .get("theoryIndex")
            .and_then(Value::as_u64)
            .map(|index| index as usize);
        let code_index = pairing
            .get("codeIndex")
            .and_then(Value::as_u64)
            .map(|index| index as usize);
        let document = theory_index
            .and_then(|index| theory.and_then(|rows| rows.get(index)))
            .and_then(path_of);
        let path = code_index
            .and_then(|index| code.and_then(|rows| rows.get(index)))
            .and_then(path_of);
        paired_theory.extend(theory_index);
        paired_code.extend(code_index);
        rows.push((path, document));
    }
    for (index, item) in theory
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .enumerate()
    {
        if !paired_theory.contains(&index) {
            rows.push((None, path_of(item)));
        }
    }
    for (index, item) in code
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .enumerate()
    {
        if !paired_code.contains(&index) {
            rows.push((path_of(item), None));
        }
    }
    if let Some(links) = selection.get("links").and_then(Value::as_array) {
        for link in links {
            let path = path_of(&link["code"]);
            if path.is_some() && !rows.iter().any(|(code, _)| *code == path) {
                rows.push((path, path_of(&link["theory"])));
            }
        }
    }
    rows.into_iter()
        .filter(|(path, document)| path.is_some() || document.is_some())
        .map(|(path, document)| {
            let mut object = serde_json::Map::new();
            if let Some(path) = path {
                object.insert("path".into(), json!(path));
            }
            if let Some(document) = document {
                object.insert("document".into(), json!(document));
            }
            Value::Object(object)
        })
        .collect()
}

pub(crate) fn safely_relative_path(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= 1024
        && !path.starts_with('/')
        && !path.starts_with('\\')
        && !path.contains(['\\', ':', '\0'])
        && !path.chars().any(|character| character <= '\u{1f}')
        && path
            .split('/')
            .all(|part| !part.is_empty() && !part.starts_with('.'))
}

pub(crate) fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

#[derive(Default)]
struct JobsState {
    task: Option<Value>,
    progress: Option<JobProgress>,
    offsets: HashMap<u64, u64>,
    complete: HashSet<u64>,
    blank: HashSet<u64>,
    revision: Option<String>,
}

#[derive(Clone)]
struct JobProgress {
    id: String,
    stage: JobStage,
    page: u64,
    pages: u64,
    complete: u64,
    empty: u64,
    result: Option<Value>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum JobStage {
    Queued,
    Reading,
    Returned,
}

impl JobStage {
    fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Reading => "reading",
            Self::Returned => "returned",
        }
    }
}

impl JobsState {
    fn clear(&mut self, dirty: &mut bool) {
        self.task = None;
        self.progress = None;
        self.revision = None;
        self.offsets.clear();
        self.complete.clear();
        self.blank.clear();
        *dirty = true;
    }

    fn expire(&mut self, now: u64, dirty: &mut bool) {
        let expired = self
            .task
            .as_ref()
            .and_then(|task| task.get("expires").and_then(Value::as_u64))
            .is_some_and(|expires| expires <= now);
        if expired {
            self.clear(dirty);
        }
    }

    fn accept(&mut self, request: Option<&Value>, now: u64, dirty: &mut bool) {
        self.expire(now, dirty);
        let Some(request) = request else {
            if self.task.is_some() {
                self.clear(dirty);
            }
            return;
        };
        if !job_valid(request, now) {
            return;
        }
        let id = request["id"].as_str().unwrap_or_default();
        if self.task.as_ref().and_then(|task| task["id"].as_str()) == Some(id) {
            return;
        }
        self.clear(dirty);
        self.task = Some(request.clone());
        self.progress = Some(JobProgress {
            id: id.to_string(),
            stage: JobStage::Queued,
            page: 0,
            pages: 0,
            complete: 0,
            empty: 0,
            result: None,
        });
    }

    fn take(&mut self, now: u64, dirty: &mut bool) -> Option<Value> {
        self.expire(now, dirty);
        let progress = self.progress.as_mut()?;
        if progress.stage == JobStage::Returned {
            return None;
        }
        progress.stage = JobStage::Reading;
        *dirty = true;
        self.task.clone()
    }

    fn submit(
        &mut self,
        task_id: &str,
        result: &str,
        now: u64,
        dirty: &mut bool,
    ) -> Result<Value, &'static str> {
        self.expire(now, dirty);
        let task = self.task.as_ref().ok_or(NO_TASK)?;
        if task["id"].as_str() != Some(task_id) {
            return Err(NO_TASK);
        }
        let Some(progress) = self.progress.as_mut() else {
            return Err(NO_TASK);
        };
        if progress.stage != JobStage::Reading {
            return Err(NO_TASK);
        }
        if result.is_empty() || utf16_len(result) > 65_536 || result.len() > 65_536 {
            return Err(INVALID_RESULT);
        }
        let packet: Value = serde_json::from_str(result).map_err(|_| INVALID_RESULT)?;
        let packet_size = serde_json::to_vec(&packet)
            .map_err(|_| INVALID_RESULT)?
            .len();
        if !packet.is_object() || packet_size > 65_536 || !packet_matches_task(&packet, task) {
            return Err(INVALID_RESULT);
        }
        progress.stage = JobStage::Returned;
        progress.result = Some(packet);
        *dirty = true;
        Ok(json!({
            "status": "queued-for-review",
            "taskId": task_id
        }))
    }

    fn read(&mut self, file: &str, offset: u64, document: &Value, now: u64, dirty: &mut bool) {
        self.expire(now, dirty);
        let Some(task) = self.task.as_ref() else {
            return;
        };
        if task.get("paper").and_then(Value::as_str) != Some(file) {
            return;
        }
        let Some(progress) = self.progress.as_mut() else {
            return;
        };
        if progress.stage != JobStage::Reading {
            return;
        }
        let Some(digest) = document.get("digest").and_then(Value::as_str) else {
            return;
        };
        let Some(page) = document.get("page").and_then(Value::as_u64) else {
            return;
        };
        let Some(pages) = document.get("pages").and_then(Value::as_u64) else {
            return;
        };
        if self.revision.as_deref() != Some(digest) {
            self.revision = Some(digest.to_string());
            self.offsets.clear();
            self.complete.clear();
            self.blank.clear();
        }
        if !self.complete.contains(&page) && self.offsets.get(&page).copied().unwrap_or(0) == offset
        {
            let next = document.get("nextOffset").and_then(Value::as_u64);
            if next.is_none() {
                self.complete.insert(page);
                let text = document
                    .get("text")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                if offset == 0 && text.trim().is_empty() {
                    self.blank.insert(page);
                }
            } else if let Some(next) = next {
                self.offsets.insert(page, next);
            }
        }
        progress.page = page;
        progress.pages = pages;
        progress.complete = self.complete.len() as u64;
        progress.empty = self.blank.len() as u64;
        *dirty = true;
    }

    fn progress_value(&mut self, now: u64) -> Option<Value> {
        let mut dirty = false;
        self.expire(now, &mut dirty);
        let progress = self.progress.as_ref()?;
        let mut value = serde_json::Map::new();
        value.insert("id".into(), json!(progress.id));
        value.insert("stage".into(), json!(progress.stage.as_str()));
        value.insert("page".into(), json!(progress.page));
        value.insert("pages".into(), json!(progress.pages));
        value.insert("complete".into(), json!(progress.complete));
        value.insert("empty".into(), json!(progress.empty));
        if progress.stage == JobStage::Returned {
            value.insert(
                "result".into(),
                progress.result.clone().unwrap_or(Value::Null),
            );
        }
        Some(Value::Object(value))
    }
}

pub(crate) fn job_valid(job: &Value, now: u64) -> bool {
    let Some(object) = job.as_object() else {
        return false;
    };
    let Some(id) = object.get("id").and_then(Value::as_str) else {
        return false;
    };
    if !is_legacy_job_id(id) {
        return false;
    }
    let Some(prompt) = object.get("prompt").and_then(Value::as_str) else {
        return false;
    };
    if prompt.trim().is_empty() || utf16_len(prompt) > 32_768 {
        return false;
    }
    let Some(expires) = object.get("expires").and_then(Value::as_u64) else {
        return false;
    };
    if expires <= now || expires - now > 30 * 60_000 {
        return false;
    }
    if let Some(paper) = object.get("paper") {
        if !paper.is_string() || utf16_len(paper.as_str().unwrap_or_default()) > 1024 {
            return false;
        }
    }
    if let Some(region) = object.get("regionId") {
        if !region.is_string() || utf16_len(region.as_str().unwrap_or_default()) > 256 {
            return false;
        }
    }
    if (object.contains_key("selection") || object.contains_key("intent"))
        && !serde_json::from_value::<crate::selection_task::SelectionTask>(job.clone())
            .is_ok_and(|task| task.valid())
    {
        return false;
    }
    serde_json::to_vec(job).is_ok_and(|bytes| bytes.len() <= 60 * 1024)
}

fn packet_matches_task(packet: &Value, task: &Value) -> bool {
    if task.get("selection").is_some() {
        let count = task["paperLines"].as_array().map_or(0, Vec::len);
        return crate::selection_task::SelectionAnswer::parse(packet, count).is_ok_and(|result| {
            result
                .parts
                .iter()
                .all(|p| p.source.as_ref().is_none_or(|s| !s.excerpt.is_empty()))
        });
    }
    if packet.get("format").and_then(Value::as_str) == Some("heron-draft-v1") {
        return packet
            .get("changes")
            .and_then(Value::as_array)
            .is_some_and(|changes| !changes.is_empty());
    }
    let groups = if packet.get("format").and_then(Value::as_str) == Some("heron-batch-v1") {
        match packet.get("groups").and_then(Value::as_array) {
            Some(groups) if groups.len() <= 24 => groups.clone(),
            _ => return false,
        }
    } else {
        vec![packet.clone()]
    };
    if groups.is_empty() {
        return packet
            .get("report")
            .and_then(Value::as_str)
            .is_some_and(|report| !report.trim().is_empty());
    }
    let task_region = task
        .get("regionId")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty());
    let task_paper = task
        .get("paper")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty());
    groups.iter().all(|group| {
        group.get("format").and_then(Value::as_str) == Some("heron-candidates-v1")
            && group
                .get("candidates")
                .and_then(Value::as_array)
                .is_some_and(|candidates| !candidates.is_empty())
            && task_region
                .is_none_or(|region| group.get("regionId").and_then(Value::as_str) == Some(region))
            && task_paper
                .is_none_or(|paper| group.get("paper").and_then(Value::as_str) == Some(paper))
    })
}

pub(crate) fn is_link_or_reparse(metadata: &Metadata) -> bool {
    if metadata.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(prefix: &[u8], body: &[u8]) -> Vec<u8> {
        [prefix, body].concat()
    }

    #[test]
    fn failed_frame_initialization_preserves_foreign_files() {
        let temp = tempfile::tempdir().unwrap();
        let base = fs::canonicalize(temp.path()).unwrap();
        let folder = base.join("channel");
        let folder_id = create_channel_folder(&folder).unwrap();
        let prefix = b"heron-mcp-v1/address/project\n";
        let response = frame(prefix, b".");
        let request = frame(prefix, b"offer");

        let foreign_request = b"foreign request";
        fs::write(folder.join("request"), foreign_request).unwrap();
        assert!(initialize_channel_frames(&folder, folder_id, &response, &request).is_err());
        assert_eq!(fs::read(folder.join("request")).unwrap(), foreign_request);
        assert!(!folder.join("response").exists());
        assert!(folder.exists());

        fs::remove_file(folder.join("request")).unwrap();
        let foreign_response = b"foreign response";
        fs::write(folder.join("response"), foreign_response).unwrap();
        assert!(initialize_channel_frames(&folder, folder_id, &response, &request).is_err());
        assert_eq!(fs::read(folder.join("response")).unwrap(), foreign_response);
        assert!(!folder.join("request").exists());
        assert!(folder.exists());

        fs::write(folder.join("request"), foreign_request).unwrap();
        assert!(initialize_channel_frames(&folder, folder_id, &response, &request).is_err());
        assert_eq!(fs::read(folder.join("request")).unwrap(), foreign_request);
        assert_eq!(fs::read(folder.join("response")).unwrap(), foreign_response);
        assert!(folder.exists());
    }

    #[test]
    fn folder_identity_detects_directory_replacement() {
        let temp = tempfile::tempdir().unwrap();
        let base = fs::canonicalize(temp.path()).unwrap();
        let folder = base.join("channel");
        let original = create_channel_folder(&folder).unwrap();
        assert_eq!(folder_identity(&folder).unwrap(), original);

        let moved = base.join("original-channel");
        fs::rename(&folder, &moved).unwrap();
        let replacement = create_channel_folder(&folder).unwrap();
        assert_ne!(replacement, original);
        assert_eq!(folder_identity(&folder).unwrap(), replacement);
        assert_eq!(folder_identity(&moved).unwrap(), original);
    }
}
