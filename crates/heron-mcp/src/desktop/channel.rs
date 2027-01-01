use super::frames::*;
use super::validate::*;
use super::verify::*;
use super::*;

pub struct DesktopChannel {
    pub(super) folder: PathBuf,
    pub(super) prefix: String,
    pub(super) address: String,
    pub(super) receipt: DesktopReceipt,
    pub(super) folder_id: FileId,
    pub(super) keys: ChannelKeys,
    pub(super) client_exchange: String,
    pub(super) serial: u64,
    pub(super) last_sent: u64,
    pub(super) initial_offer: Option<String>,
    pub(super) last_request: Option<String>,
    pub(super) last_sequence: u64,
    pub(super) snapshot: Option<DesktopSnapshot>,
    pub(super) pending_job: Option<Value>,
    pub(super) handled_request: Option<String>,
    pub(super) connected: bool,
    pub(super) ended: bool,
    pub(super) response_body: String,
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

    pub(super) fn poll_inner(
        &mut self,
        explicit_now: Option<u64>,
    ) -> Result<Option<DesktopSnapshot>, String> {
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

    pub(super) fn dispatch_value(&mut self, value: Value, now: u64) -> Result<(), String> {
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

    pub(super) fn ensure_pending_request(&self, request_id: &str, now: u64) -> Result<(), String> {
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

    pub(super) fn expire_job(&mut self, now: u64) {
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

    pub(super) fn maybe_heartbeat(&mut self, now: u64) -> Result<(), String> {
        if self.connected && now.saturating_sub(self.last_sent) >= HEARTBEAT_INTERVAL_MS {
            self.send_kind(json!({ "kind": "heartbeat" }), now)?;
        }
        Ok(())
    }

    pub(super) fn send_kind(&mut self, mut body: Value, now: u64) -> Result<(), String> {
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

    pub(super) fn write_response(&mut self, mut body: Value, now: u64) -> Result<(), String> {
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
