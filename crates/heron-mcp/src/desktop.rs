use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use heron_exec::is_link_or_reparse;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::channel::{file_matches, folder_identity, job_valid, read_frame, utf16_len, FileId};
use crate::crypto::{
    b64_decode, channel_id, display_path, now_ms, random_uuid_v4, sha256_hex,
    validate_exchange_point, validate_spki_point, verify_spki_fixed, ChannelKeys, Direction,
    ExchangeKeyPair, CHANNEL_LIMIT,
};

const RECEIPT_LIMIT: usize = 4096;
const OFFER_LIMIT: usize = 8192;
const OFFER_AGE_MS: u64 = 120_000;
const SNAPSHOT_AGE_MS: u64 = 20_000;
const HEARTBEAT_INTERVAL_MS: u64 = 11_000;
const MAX_SAFE_INTEGER: u64 = 9_007_199_254_740_991;
const STALE_CHANNEL: &str = "MCP connection or pairing changed. Reconnect from the desktop.";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DesktopPeer {
    pub format: String,
    pub key: String,
    pub fingerprint: String,
    pub session: String,
    pub project: String,
    pub persistent: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DesktopReceipt {
    pub format: String,
    pub peer: DesktopPeer,
    pub exchange: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DesktopMaterial {
    pub title: String,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DesktopJob {
    pub id: String,
    pub prompt: String,
    pub expires: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paper: Option<String>,
    #[serde(default, rename = "regionId", skip_serializing_if = "Option::is_none")]
    pub region_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DesktopAccessEvent {
    pub seq: u64,
    pub time: u64,
    pub tool: String,
    pub paths: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DesktopRequest {
    pub id: String,
    pub text: String,
    pub method: String,
    pub expires: u64,
    #[serde(default, rename = "regionId", skip_serializing_if = "Option::is_none")]
    pub region_id: Option<String>,
    /// Ask the desktop to also expand the saved region/link/frame-link the user
    /// currently has selected. Only meaningful for `current_selection`.
    #[serde(default, rename = "includeSelected", skip_serializing_if = "is_false")]
    pub include_selected: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intent: Option<crate::selection_task::Intent>,
}

fn is_false(value: &bool) -> bool {
    !value
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DesktopJobProgress {
    pub id: String,
    pub stage: String,
    pub page: u64,
    pub pages: u64,
    pub complete: u64,
    pub empty: u64,
    #[serde(default)]
    pub result: Value,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DesktopSnapshot {
    pub sequence: u64,
    pub time: u64,
    #[serde(default, rename = "acceptsJobs")]
    pub accepts_jobs: bool,
    pub audit: Vec<DesktopAccessEvent>,
    #[serde(default)]
    pub request: Option<DesktopRequest>,
    #[serde(default)]
    pub job: Option<DesktopJobProgress>,
}

pub struct DesktopPairing {
    folder: PathBuf,
    prefix: String,
    address: String,
    receipt: DesktopReceipt,
    spki: Vec<u8>,
    folder_id: FileId,
}

impl DesktopPairing {
    pub fn peer(&self) -> &DesktopPeer {
        &self.receipt.peer
    }

    pub fn fingerprint(&self) -> &str {
        &self.receipt.peer.fingerprint
    }

    pub fn address(&self) -> &str {
        &self.address
    }

    pub fn connect(self) -> Result<DesktopChannel, String> {
        self.connect_at(now_ms())
    }

    pub fn connect_at(self, now: u64) -> Result<DesktopChannel, String> {
        let offer = self.read_offer()?;
        validate_offer_body(&offer, &self.spki, &self.receipt, &self.address, now)?;
        let exchange = ExchangeKeyPair::generate()?;
        let keys = exchange
            .agree(&self.receipt.exchange, &self.address)
            .map_err(|_| STALE_CHANNEL.to_string())?;
        let client_exchange = exchange.exchange().to_string();
        let mut channel = DesktopChannel {
            folder: self.folder,
            prefix: self.prefix,
            address: self.address,
            receipt: self.receipt,
            folder_id: self.folder_id,
            keys,
            client_exchange,
            serial: 0,
            last_sent: now,
            initial_offer: Some(offer),
            last_request: None,
            last_sequence: 0,
            snapshot: None,
            pending_job: None,
            handled_request: None,
            connected: false,
            ended: false,
            response_body: ".".to_string(),
        };
        channel.send_kind(json!({ "kind": "connect" }), now)?;
        Ok(channel)
    }

    fn read_offer(&self) -> Result<String, String> {
        if folder_identity(&self.folder).map_err(|_| STALE_CHANNEL.to_string())? != self.folder_id {
            return Err("MCP channel folder changed. Reconnect from the desktop.".into());
        }
        read_frame(
            &self.folder.join("request"),
            &self.prefix,
            CHANNEL_LIMIT + self.prefix.len(),
            false,
        )
        .map_err(|_| "MCP pairing offer is unavailable or changed".to_string())
    }
}

pub struct DesktopChannel {
    folder: PathBuf,
    prefix: String,
    address: String,
    receipt: DesktopReceipt,
    folder_id: FileId,
    keys: ChannelKeys,
    client_exchange: String,
    serial: u64,
    last_sent: u64,
    initial_offer: Option<String>,
    last_request: Option<String>,
    last_sequence: u64,
    snapshot: Option<DesktopSnapshot>,
    pending_job: Option<Value>,
    handled_request: Option<String>,
    connected: bool,
    ended: bool,
    response_body: String,
}

impl DesktopChannel {
    pub fn connect(project_root: &Path, receipt: &str) -> Result<Self, String> {
        inspect_pairing(project_root, receipt)?.connect()
    }

    pub fn peer(&self) -> &DesktopPeer {
        &self.receipt.peer
    }

    pub fn fingerprint(&self) -> &str {
        &self.receipt.peer.fingerprint
    }

    pub fn address(&self) -> &str {
        &self.address
    }

    pub fn connected(&self) -> bool {
        self.connected
    }

    pub fn ended(&self) -> bool {
        self.ended
    }

    pub fn snapshot(&self) -> Option<&DesktopSnapshot> {
        self.snapshot.as_ref()
    }

    pub fn pending_job(&self) -> Option<&Value> {
        self.pending_job.as_ref()
    }

    pub fn poll(&mut self) -> Result<Option<DesktopSnapshot>, String> {
        self.poll_inner(None)
    }

    pub fn poll_at(&mut self, now: u64) -> Result<Option<DesktopSnapshot>, String> {
        self.poll_inner(Some(now))
    }

    fn poll_inner(&mut self, explicit_now: Option<u64>) -> Result<Option<DesktopSnapshot>, String> {
        if self.ended {
            return Err("MCP connection is closed".into());
        }
        if folder_identity(&self.folder).map_err(|_| STALE_CHANNEL.to_string())? != self.folder_id {
            return Err("MCP channel folder changed. Reconnect from the desktop.".into());
        }
        let body = read_frame(
            &self.folder.join("request"),
            &self.prefix,
            CHANNEL_LIMIT + self.prefix.len(),
            false,
        )
        .map_err(|_| "MCP channel request frame is unavailable or changed".to_string())?;
        let now = explicit_now.unwrap_or_else(now_ms);
        self.expire_job(now);
        if body.starts_with('.') {
            if !self.connected && self.initial_offer.as_deref() == Some(body.as_str()) {
                return Ok(None);
            }
            return Err("MCP pairing offer changed before connection".into());
        }
        if self.last_request.as_deref() == Some(body.as_str()) {
            self.maybe_heartbeat(now)?;
            return Ok(None);
        }
        let plaintext = self
            .keys
            .open(Direction::Request, &body)
            .map_err(|_| "MCP snapshot authentication failed".to_string())?;
        let value: Value = serde_json::from_slice(&plaintext)
            .map_err(|_| "MCP snapshot is malformed".to_string())?;
        validate_snapshot(&value, self.last_sequence, now)?;
        let snapshot: DesktopSnapshot = serde_json::from_value(value)
            .map_err(|_| "MCP snapshot fields are invalid".to_string())?;
        self.last_request = Some(body);
        self.last_sequence = snapshot.sequence;
        self.connected = true;
        let returned_job = snapshot.job.as_ref().is_some_and(|job| {
            job.stage == "returned"
                && self
                    .pending_job
                    .as_ref()
                    .and_then(|pending| pending.get("id"))
                    .and_then(Value::as_str)
                    == Some(job.id.as_str())
        });
        let result = snapshot.clone();
        self.snapshot = Some(snapshot);
        if returned_job {
            self.pending_job = None;
            self.send_kind(json!({ "kind": "heartbeat" }), now)?;
        } else {
            self.maybe_heartbeat(now)?;
        }
        Ok(Some(result))
    }

    pub fn heartbeat(&mut self) -> Result<(), String> {
        self.heartbeat_at(now_ms())
    }

    pub fn heartbeat_at(&mut self, now: u64) -> Result<(), String> {
        if !self.connected {
            return Err("MCP connection is not established yet".into());
        }
        self.send_kind(json!({ "kind": "heartbeat" }), now)
    }

    pub fn dispatch_job(&mut self, job: DesktopJob) -> Result<(), String> {
        self.dispatch_job_at(job, now_ms())
    }

    pub fn dispatch_job_at(&mut self, job: DesktopJob, now: u64) -> Result<(), String> {
        self.dispatch_value(
            serde_json::to_value(job).map_err(|_| "Invalid desktop task")?,
            now,
        )
    }

    pub fn dispatch_selection(
        &mut self,
        job: &crate::selection_task::SelectionTask,
    ) -> Result<(), String> {
        self.dispatch_value(
            serde_json::to_value(job).map_err(|_| "Invalid selection")?,
            now_ms(),
        )
    }

    /// One approval, one response frame. A selection request without an
    /// explicit analysis intent must never enable project source search.
    pub fn share_analysis(
        &mut self,
        job: &crate::selection_task::SelectionTask,
        row: DesktopMaterial,
    ) -> Result<(), String> {
        let now = now_ms();
        self.ensure_pending_request(&job.id, now)?;
        let request = self
            .snapshot
            .as_ref()
            .and_then(|s| s.request.as_ref())
            .ok_or(STALE_CHANNEL)?;
        if request.intent != Some(job.intent) || request.method != "current_selection" {
            return Err(STALE_CHANNEL.into());
        }
        let value = serde_json::to_value(job).map_err(|_| "Invalid selection")?;
        self.expire_job(now);
        if self.pending_job.is_some() || !job_valid(&value, now) {
            return Err("Invalid or expired desktop task".into());
        }
        self.pending_job = Some(value);
        if let Err(error) = self.share_at(&job.id, &[row], now) {
            self.pending_job = None;
            return Err(error);
        }
        Ok(())
    }

    pub fn cancel_job(&mut self, id: &str) -> Result<(), String> {
        if self.pending_job.as_ref().and_then(|v| v["id"].as_str()) != Some(id) {
            return Err("This task is no longer active".into());
        }
        let old = self.pending_job.take();
        if let Err(error) = self.heartbeat() {
            self.pending_job = old;
            return Err(error);
        }
        Ok(())
    }

    fn dispatch_value(&mut self, value: Value, now: u64) -> Result<(), String> {
        if self.ended || !self.connected {
            return Err("MCP connection is not ready for a task".into());
        }
        self.expire_job(now);
        if self.pending_job.is_some() {
            return Err("A desktop task is already active".into());
        }
        if !job_valid(&value, now) {
            return Err("Invalid or expired desktop task".into());
        }
        self.pending_job = Some(value);
        if let Err(error) = self.send_kind(json!({ "kind": "heartbeat" }), now) {
            self.pending_job = None;
            return Err(error);
        }
        Ok(())
    }

    pub fn decline(&mut self, request_id: &str) -> Result<(), String> {
        self.decline_at(request_id, now_ms())
    }

    pub fn decline_at(&mut self, request_id: &str, now: u64) -> Result<(), String> {
        self.ensure_pending_request(request_id, now)?;
        self.send_kind(json!({ "kind": "decline", "id": request_id }), now)?;
        self.handled_request = Some(request_id.to_string());
        Ok(())
    }

    pub fn share(&mut self, request_id: &str, rows: &[DesktopMaterial]) -> Result<(), String> {
        self.share_at(request_id, rows, now_ms())
    }

    pub fn share_at(
        &mut self,
        request_id: &str,
        rows: &[DesktopMaterial],
        now: u64,
    ) -> Result<(), String> {
        self.ensure_pending_request(request_id, now)?;
        let rows = public_rows(rows)?;
        self.send_kind(
            json!({ "kind": "share", "id": request_id, "rows": rows }),
            now,
        )?;
        self.handled_request = Some(request_id.to_string());
        Ok(())
    }

    pub fn disconnect(&mut self) -> Result<(), String> {
        self.disconnect_at(now_ms())
    }

    pub fn disconnect_at(&mut self, now: u64) -> Result<(), String> {
        if self.ended {
            return Ok(());
        }
        if !self.connected {
            return Err("MCP connection is not established yet".into());
        }
        self.send_kind(json!({ "kind": "disconnect" }), now)?;
        self.pending_job = None;
        self.ended = true;
        Ok(())
    }

    fn ensure_pending_request(&self, request_id: &str, now: u64) -> Result<(), String> {
        if self.ended || !self.connected {
            return Err(STALE_CHANNEL.into());
        }
        if !is_protocol_id36(request_id) {
            return Err("Invalid MCP request identifier".into());
        }
        let Some(request) = self
            .snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.request.as_ref())
        else {
            return Err("No active MCP request".into());
        };
        if request.id != request_id
            || request.expires <= now
            || self.handled_request.as_deref() == Some(request_id)
        {
            return Err(STALE_CHANNEL.into());
        }
        Ok(())
    }

    fn expire_job(&mut self, now: u64) {
        let expired = self
            .pending_job
            .as_ref()
            .and_then(|job| job.get("expires"))
            .and_then(Value::as_u64)
            .is_some_and(|expires| expires <= now);
        if expired {
            self.pending_job = None;
        }
    }

    fn maybe_heartbeat(&mut self, now: u64) -> Result<(), String> {
        if self.connected && now.saturating_sub(self.last_sent) >= HEARTBEAT_INTERVAL_MS {
            self.send_kind(json!({ "kind": "heartbeat" }), now)?;
        }
        Ok(())
    }

    fn send_kind(&mut self, mut body: Value, now: u64) -> Result<(), String> {
        if self.ended {
            return Err("MCP connection is closed".into());
        }
        let object = body
            .as_object_mut()
            .ok_or_else(|| "Invalid MCP response".to_string())?;
        if let Some(job) = &self.pending_job {
            object.insert("job".into(), job.clone());
        }
        self.write_response(body, now)
    }

    fn write_response(&mut self, mut body: Value, now: u64) -> Result<(), String> {
        let serial = self
            .serial
            .checked_add(1)
            .filter(|serial| *serial <= MAX_SAFE_INTEGER)
            .ok_or_else(|| "MCP response serial overflow".to_string())?;
        let object = body
            .as_object_mut()
            .ok_or_else(|| "Invalid MCP response".to_string())?;
        object.insert("serial".into(), json!(serial));
        object.insert("sent".into(), json!(now));
        let plaintext =
            serde_json::to_vec(&body).map_err(|_| "Invalid MCP response".to_string())?;
        let encrypted = self.keys.seal(Direction::Response, &plaintext)?;
        let next = format!("{}.{}", self.client_exchange, encrypted);
        replace_response(
            &self.folder,
            self.folder_id,
            &self.prefix,
            &self.response_body,
            &next,
        )?;
        self.response_body = next;
        self.serial = serial;
        self.last_sent = now;
        Ok(())
    }
}

pub fn verify_receipt(project_root: &Path, input: &str) -> Result<DesktopReceipt, String> {
    verify_receipt_with_key(project_root, input).map(|(receipt, _)| receipt)
}

pub fn inspect_pairing(project_root: &Path, input: &str) -> Result<DesktopPairing, String> {
    let (receipt, spki) = verify_receipt_with_key(project_root, input)?;
    let root = fs::canonicalize(project_root)
        .map_err(|_| "Cannot resolve the project root".to_string())?;
    let address = channel_address(&receipt);
    let (folder, folder_id) = channel_folder(&root, &address)?;
    let prefix = format!("heron-mcp-v1/{address}/{}\n", receipt.peer.project);
    let pairing = DesktopPairing {
        folder,
        prefix,
        address,
        receipt,
        spki,
        folder_id,
    };
    let offer = pairing.read_offer()?;
    validate_offer_body(
        &offer,
        &pairing.spki,
        &pairing.receipt,
        &pairing.address,
        now_ms(),
    )?;
    Ok(pairing)
}

fn verify_receipt_with_key(
    project_root: &Path,
    input: &str,
) -> Result<(DesktopReceipt, Vec<u8>), String> {
    if input.is_empty() || input.len() > RECEIPT_LIMIT {
        return Err("Invalid MCP pairing receipt".into());
    }
    let receipt: DesktopReceipt =
        serde_json::from_str(input).map_err(|_| "Invalid MCP pairing receipt".to_string())?;
    if receipt.format != "heron-channel-v1"
        || receipt.peer.format != "heron-peer-v1"
        || !is_protocol_id36(&receipt.peer.session)
    {
        return Err("Invalid MCP pairing receipt".into());
    }
    let spki = b64_decode(&receipt.peer.key, 256)
        .map_err(|_| "Invalid MCP pairing receipt".to_string())?;
    validate_spki_point(&spki).map_err(|_| "Invalid MCP pairing receipt".to_string())?;
    if receipt.peer.fingerprint != sha256_hex(&spki) {
        return Err("MCP pairing receipt does not match its signing key".into());
    }
    validate_exchange_point(&receipt.exchange)
        .map_err(|_| "Invalid MCP pairing receipt".to_string())?;
    let root = fs::canonicalize(project_root)
        .map_err(|_| "Cannot resolve the project root".to_string())?;
    let normalized = display_path(&root).replace('\\', "/");
    if receipt.peer.project != sha256_hex(normalized.as_bytes()) {
        return Err("MCP pairing receipt belongs to another project".into());
    }
    let address = channel_address(&receipt);
    if address.len() != 64 {
        return Err("Invalid MCP pairing receipt".into());
    }
    Ok((receipt, spki))
}

fn channel_address(receipt: &DesktopReceipt) -> String {
    channel_id(
        "heron-channel-v1",
        &receipt.peer.project,
        &receipt.peer.session,
        &receipt.peer.fingerprint,
        &receipt.exchange,
    )
}

fn channel_folder(root: &Path, address: &str) -> Result<(PathBuf, FileId), String> {
    let temp = fs::canonicalize(std::env::temp_dir())
        .map_err(|_| "Cannot resolve the temporary directory".to_string())?;
    let folder = temp.join(format!("heron-mcp-v1-{address}"));
    let canonical = fs::canonicalize(&folder).map_err(|_| STALE_CHANNEL.to_string())?;
    if canonical != folder || canonical.starts_with(root) || root.starts_with(&canonical) {
        return Err(STALE_CHANNEL.into());
    }
    let metadata = fs::symlink_metadata(&folder).map_err(|_| STALE_CHANNEL.to_string())?;
    if !metadata.is_dir() || is_link_or_reparse(&metadata) {
        return Err(STALE_CHANNEL.into());
    }
    let folder_id = folder_identity(&folder).map_err(|_| STALE_CHANNEL.to_string())?;
    Ok((canonical, folder_id))
}

fn validate_offer_body(
    body: &str,
    spki: &[u8],
    receipt: &DesktopReceipt,
    address: &str,
    now: u64,
) -> Result<(), String> {
    let Some(encoded) = body.strip_prefix('.') else {
        return Err("MCP pairing offer is missing".into());
    };
    let bytes =
        b64_decode(encoded, OFFER_LIMIT).map_err(|_| "Invalid MCP pairing offer".to_string())?;
    let envelope: Value =
        serde_json::from_slice(&bytes).map_err(|_| "Invalid MCP pairing offer".to_string())?;
    let payload = envelope
        .get("payload")
        .and_then(Value::as_str)
        .ok_or_else(|| "Invalid MCP pairing offer".to_string())?;
    let signature = envelope
        .get("signature")
        .and_then(Value::as_str)
        .ok_or_else(|| "Invalid MCP pairing offer".to_string())?;
    let signature =
        b64_decode(signature, 256).map_err(|_| "Invalid MCP pairing offer".to_string())?;
    if envelope.get("format").and_then(Value::as_str) != Some("heron-signed-v1")
        || !verify_spki_fixed(spki, payload.as_bytes(), &signature)
    {
        return Err("MCP pairing offer signature is invalid".into());
    }
    let data: Value =
        serde_json::from_str(payload).map_err(|_| "Invalid MCP pairing offer".to_string())?;
    let issued =
        safe_u64(data.get("issued")).ok_or_else(|| "Invalid MCP pairing offer".to_string())?;
    if data.get("project").and_then(Value::as_str) != Some(receipt.peer.project.as_str())
        || data.get("session").and_then(Value::as_str) != Some(receipt.peer.session.as_str())
        || data.get("challenge").and_then(Value::as_str) != Some(address)
        || data
            .get("packet")
            .and_then(|packet| packet.get("format"))
            .and_then(Value::as_str)
            != Some("heron-offer-v1")
        || issued > now
        || now - issued > OFFER_AGE_MS
    {
        return Err(STALE_CHANNEL.into());
    }
    Ok(())
}

fn validate_snapshot(value: &Value, last_sequence: u64, now: u64) -> Result<(), String> {
    let object = value
        .as_object()
        .ok_or_else(|| "Invalid MCP snapshot".to_string())?;
    let sequence =
        safe_u64(object.get("sequence")).ok_or_else(|| "Invalid MCP snapshot".to_string())?;
    let time = safe_u64(object.get("time")).ok_or_else(|| "Invalid MCP snapshot".to_string())?;
    if sequence < last_sequence || time > now || now - time > SNAPSHOT_AGE_MS {
        return Err("MCP snapshot is stale".into());
    }
    if object
        .get("acceptsJobs")
        .is_some_and(|value| !value.is_null() && !value.is_boolean())
    {
        return Err("Invalid MCP snapshot".into());
    }
    let audit = object
        .get("audit")
        .and_then(Value::as_array)
        .ok_or_else(|| "Invalid MCP snapshot".to_string())?;
    if audit.len() > 64 {
        return Err("Invalid MCP snapshot".into());
    }
    for entry in audit {
        validate_audit_entry(entry)?;
    }
    if let Some(request) = object.get("request").filter(|value| !value.is_null()) {
        validate_request(request)?;
    }
    if let Some(job) = object.get("job").filter(|value| !value.is_null()) {
        validate_job_progress(job)?;
    }
    Ok(())
}

fn validate_audit_entry(value: &Value) -> Result<(), String> {
    let object = value
        .as_object()
        .ok_or_else(|| "Invalid MCP audit entry".to_string())?;
    let tool = object
        .get("tool")
        .and_then(Value::as_str)
        .ok_or_else(|| "Invalid MCP audit entry".to_string())?;
    if safe_u64(object.get("seq")).is_none()
        || safe_u64(object.get("time")).is_none()
        || !valid_tool_name(tool)
    {
        return Err("Invalid MCP audit entry".into());
    }
    let paths = object
        .get("paths")
        .and_then(Value::as_array)
        .ok_or_else(|| "Invalid MCP audit entry".to_string())?;
    if paths.len() > 12
        || paths
            .iter()
            .any(|path| path.as_str().is_none_or(|path| utf16_len(path) > 1024))
    {
        return Err("Invalid MCP audit entry".into());
    }
    Ok(())
}

fn validate_request(value: &Value) -> Result<(), String> {
    let object = value
        .as_object()
        .ok_or_else(|| "Invalid MCP request".to_string())?;
    let _ = object
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| is_protocol_id36(id))
        .ok_or_else(|| "Invalid MCP request".to_string())?;
    let text = object
        .get("text")
        .and_then(Value::as_str)
        .ok_or_else(|| "Invalid MCP request".to_string())?;
    let method = object
        .get("method")
        .and_then(Value::as_str)
        .ok_or_else(|| "Invalid MCP request".to_string())?;
    if text.trim().is_empty()
        || utf16_len(text) > 240
        || !matches!(
            method,
            "keyword" | "semantic" | "related" | "current_selection"
        )
        || safe_u64(object.get("expires")).is_none()
    {
        return Err("Invalid MCP request".into());
    }
    if let Some(intent) = object.get("intent") {
        if object["method"] != "current_selection"
            || !matches!(intent.as_str(), Some("explain" | "split"))
        {
            return Err("Invalid selection task intent".into());
        }
    }
    if let Some(include_selected) = object.get("includeSelected") {
        if !include_selected.is_boolean() {
            return Err("Invalid MCP request".into());
        }
    }
    if let Some(region) = object.get("regionId") {
        let region = region
            .as_str()
            .ok_or_else(|| "Invalid MCP request".to_string())?;
        if method != "keyword"
            || utf16_len(text) > 128
            || region.trim().is_empty()
            || utf16_len(region) > 256
            || region
                .chars()
                .chain(text.chars())
                .any(|character| character <= '\u{1f}' || character == '\u{7f}')
        {
            return Err("Invalid MCP request".into());
        }
    }
    Ok(())
}

fn validate_job_progress(value: &Value) -> Result<(), String> {
    let object = value
        .as_object()
        .ok_or_else(|| "Invalid MCP job".to_string())?;
    let _ = object
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| is_protocol_id36(id))
        .ok_or_else(|| "Invalid MCP job".to_string())?;
    let stage = object
        .get("stage")
        .and_then(Value::as_str)
        .ok_or_else(|| "Invalid MCP job".to_string())?;
    if !matches!(stage, "queued" | "reading" | "returned") {
        return Err("Invalid MCP job".into());
    }
    let mut counts = [0u64; 4];
    for (index, field) in ["pages", "complete", "empty", "page"].iter().enumerate() {
        let count = safe_u64(object.get(*field))
            .filter(|count| *count <= 1_000_000)
            .ok_or_else(|| "Invalid MCP job".to_string())?;
        counts[index] = count;
    }
    if counts[1] > counts[0] || counts[2] > counts[1] || counts[3] > counts[0] {
        return Err("Invalid MCP job".into());
    }
    let has_result = object.contains_key("result");
    if (stage == "returned") != has_result {
        return Err("Invalid MCP job".into());
    }
    if stage == "returned" {
        let size = serde_json::to_vec(&object["result"])
            .map_err(|_| "Invalid MCP job".to_string())?
            .len();
        if size > 65_536 {
            return Err("Invalid MCP job".into());
        }
    }
    Ok(())
}

fn public_rows(rows: &[DesktopMaterial]) -> Result<Vec<Value>, String> {
    if rows.len() > 8 {
        return Err("At most eight materials can be shared".into());
    }
    let mut output = Vec::with_capacity(rows.len());
    for row in rows {
        if utf16_len(&row.title) > 1024 || utf16_len(&row.text) > 8192 {
            return Err("Shared material is too large".into());
        }
        output.push(json!({ "title": row.title, "text": row.text }));
    }
    let size = serde_json::to_vec(&output)
        .map_err(|_| "Invalid shared material".to_string())?
        .len();
    if size > 65_536 {
        return Err("Shared material is too large".into());
    }
    Ok(output)
}

fn replace_response(
    folder: &Path,
    folder_id: FileId,
    prefix: &str,
    previous: &str,
    next: &str,
) -> Result<(), String> {
    if next.len() > CHANNEL_LIMIT {
        return Err("MCP response frame is too large".into());
    }
    if folder_identity(folder).map_err(|_| STALE_CHANNEL.to_string())? != folder_id {
        return Err(STALE_CHANNEL.into());
    }
    let response = folder.join("response");
    let current = read_frame(&response, prefix, CHANNEL_LIMIT + prefix.len(), false)
        .map_err(|_| STALE_CHANNEL.to_string())?;
    if current != previous {
        return Err(STALE_CHANNEL.into());
    }
    let previous_bytes = format!("{prefix}{previous}");
    let (response_id, response_bytes) = capture_frame(&response, previous_bytes.as_bytes())?;
    let full = format!("{prefix}{next}");
    let temp_path = folder.join(format!(".response-{}", random_uuid_v4()?));
    let mut created = Vec::new();
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(&temp_path)
        .map_err(|error| error.to_string())?;
    let temp_id = heron_exec::file_identity(&file)
        .ok_or_else(|| "Cannot identify the MCP response frame".to_string())?;
    file.write_all(full.as_bytes())
        .and_then(|_| file.sync_data())
        .map_err(|error| error.to_string())?;
    created.push((temp_path.clone(), temp_id, full.as_bytes().to_vec()));
    drop(file);
    let result = (|| -> Result<(), String> {
        if folder_identity(folder).map_err(|_| STALE_CHANNEL.to_string())? != folder_id
            || !file_matches(&response, response_id, &response_bytes)
        {
            return Err(STALE_CHANNEL.into());
        }
        fs::remove_file(&response).map_err(|_| STALE_CHANNEL.to_string())?;
        fs::rename(&temp_path, &response).map_err(|_| STALE_CHANNEL.to_string())?;
        if folder_identity(folder).map_err(|_| STALE_CHANNEL.to_string())? != folder_id {
            return Err(STALE_CHANNEL.into());
        }
        let written = read_frame(&response, prefix, CHANNEL_LIMIT + prefix.len(), false)
            .map_err(|_| STALE_CHANNEL.to_string())?;
        if written != next {
            return Err(STALE_CHANNEL.into());
        }
        Ok(())
    })();
    if result.is_err() {
        for (path, identity, content) in created.iter().rev() {
            if file_matches(path, *identity, content) {
                let _ = fs::remove_file(path);
            }
        }
    }
    result
}

fn capture_frame(path: &Path, expected: &[u8]) -> Result<(FileId, Vec<u8>), String> {
    let metadata = fs::symlink_metadata(path).map_err(|_| STALE_CHANNEL.to_string())?;
    if !metadata.is_file()
        || is_link_or_reparse(&metadata)
        || fs::canonicalize(path).ok().as_deref() != Some(path)
    {
        return Err(STALE_CHANNEL.into());
    }
    let mut file = File::open(path).map_err(|_| STALE_CHANNEL.to_string())?;
    let identity = heron_exec::file_identity(&file).ok_or_else(|| STALE_CHANNEL.to_string())?;
    let before = file.metadata().map_err(|_| STALE_CHANNEL.to_string())?;
    if !before.is_file()
        || heron_exec::file_link_count(&file) != Some(1)
        || before.len() != expected.len() as u64
    {
        return Err(STALE_CHANNEL.into());
    }
    let mut bytes = Vec::with_capacity(expected.len());
    (&mut file)
        .take(expected.len() as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| STALE_CHANNEL.to_string())?;
    let after = file.metadata().map_err(|_| STALE_CHANNEL.to_string())?;
    if bytes != expected
        || after.len() != before.len()
        || heron_exec::file_identity(&file) != Some(identity)
        || heron_exec::file_link_count(&file) != Some(1)
    {
        return Err(STALE_CHANNEL.into());
    }
    Ok((identity, bytes))
}

fn safe_u64(value: Option<&Value>) -> Option<u64> {
    value?.as_u64().filter(|value| *value <= MAX_SAFE_INTEGER)
}

fn is_protocol_id36(value: &str) -> bool {
    value.len() == 36
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || matches!(byte, b'a'..=b'f' | b'-'))
}

fn valid_tool_name(value: &str) -> bool {
    let Some(rest) = value.strip_prefix("heron_") else {
        return false;
    };
    (1..=36).contains(&rest.len())
        && rest
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte == b'_')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid_id() -> &'static str {
        "00000000-0000-4000-8000-000000000000"
    }

    fn valid_snapshot(now: u64) -> Value {
        json!({
            "sequence": 1,
            "time": now - 500,
            "acceptsJobs": true,
            "audit": [{
                "seq": 1,
                "time": now - 600,
                "tool": "heron_context",
                "paths": ["theory/note.md"]
            }],
            "request": {
                "id": valid_id(),
                "text": "query",
                "method": "keyword",
                "expires": now + 60_000
            },
            "job": {
                "id": valid_id(),
                "stage": "returned",
                "page": 1,
                "pages": 1,
                "complete": 1,
                "empty": 0,
                "result": { "format": "heron-draft-v1", "changes": [] }
            }
        })
    }

    #[test]
    fn snapshot_validation_rejects_stale_sequence_and_time() {
        let now = 1_000_000;
        let snapshot = valid_snapshot(now);
        validate_snapshot(&snapshot, 0, now).unwrap();
        validate_snapshot(&snapshot, 1, now).unwrap();
        assert!(validate_snapshot(&snapshot, 2, now).is_err());

        let mut future = snapshot.clone();
        future["time"] = json!(now + 1);
        assert!(validate_snapshot(&future, 0, now).is_err());

        let mut too_old = snapshot.clone();
        too_old["time"] = json!(now - SNAPSHOT_AGE_MS - 1);
        assert!(validate_snapshot(&too_old, 0, now).is_err());
    }

    #[test]
    fn snapshot_validation_bounds_requests_jobs_and_audit() {
        let now = 1_000_000;
        let snapshot = valid_snapshot(now);

        let mut wrong_region_method = snapshot.clone();
        wrong_region_method["request"]["method"] = json!("semantic");
        wrong_region_method["request"]["regionId"] = json!("reg_noise");
        assert!(validate_snapshot(&wrong_region_method, 0, now).is_err());

        let mut control_text = snapshot.clone();
        control_text["request"]["regionId"] = json!("reg_noise");
        control_text["request"]["text"] = json!("bad\u{0007}text");
        assert!(validate_snapshot(&control_text, 0, now).is_err());

        let mut missing_result = snapshot.clone();
        missing_result["job"]
            .as_object_mut()
            .unwrap()
            .remove("result");
        assert!(validate_snapshot(&missing_result, 0, now).is_err());

        let mut bad_counts = snapshot.clone();
        bad_counts["job"]["complete"] = json!(2);
        assert!(validate_snapshot(&bad_counts, 0, now).is_err());

        let mut huge_result = snapshot.clone();
        huge_result["job"]["result"] = json!({ "text": "x".repeat(70_000) });
        assert!(validate_snapshot(&huge_result, 0, now).is_err());

        let mut too_many_audit = snapshot.clone();
        let entry = snapshot["audit"][0].clone();
        too_many_audit["audit"] = Value::Array(vec![entry; 65]);
        assert!(validate_snapshot(&too_many_audit, 0, now).is_err());

        let mut direct_requirement = snapshot.clone();
        direct_requirement["request"]
            .as_object_mut()
            .unwrap()
            .remove("id");
        assert!(validate_snapshot(&direct_requirement, 0, now).is_err());
    }

    #[test]
    fn public_rows_accepts_the_limit_and_rejects_excess() {
        let row = DesktopMaterial {
            title: "标题".into(),
            text: "正文".into(),
        };
        let rows = vec![row.clone(); 8];
        assert_eq!(public_rows(&rows).unwrap().len(), 8);
        assert!(public_rows(&vec![row.clone(); 9]).is_err());
        let huge = DesktopMaterial {
            title: row.title,
            text: "x".repeat(8193),
        };
        assert!(public_rows(&[huge]).is_err());
    }
}
