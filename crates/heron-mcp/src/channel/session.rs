use super::frames::*;
use super::jobs::*;
use super::rows::*;
use super::*;

pub(super) struct ChannelSession {
    pub(super) folder: PathBuf,
    pub(super) folder_id: FileId,
    pub(super) address: String,
    pub(super) prefix: String,
    pub(super) expected_request: String,
    pub(super) expected_response: String,
    pub(super) expected_outgoing: Option<String>,
    pub(super) expires: u64,
    pub(super) exchange: ExchangeKeyPair,
    pub(super) client_exchange: Option<String>,
    pub(super) cipher: Option<ChannelKeys>,
    pub(super) last_serial: u64,
    pub(super) previous: String,
    pub(super) ended: bool,
    pub(super) sequence: u64,
    pub(super) last_published: u64,
    pub(super) published_audit: u64,
    pub(super) audit_number: u64,
    pub(super) audit: Vec<Value>,
    pub(super) request: Option<Value>,
    pub(super) result: Option<LibraryResult>,
    /// Last terminal outcome of a selection ticket. Scalars only: never data.
    pub(super) terminal: Option<TerminalReceipt>,
    pub(super) jobs: JobsState,
    pub(super) failures: u32,
    pub(super) dirty: bool,
}

pub(super) struct LibraryResult {
    pub(super) id: String,
    /// Wire `method` of the request this result satisfied.
    pub(super) method: String,
    pub(super) rows: Vec<Value>,
    pub(super) expires: u64,
}

/// A selection ticket that ended without (or after) delivering data.
pub(super) struct TerminalReceipt {
    pub(super) id: String,
    /// `declined`, `expired` or `consumed`.
    pub(super) outcome: &'static str,
    pub(super) expires: u64,
}

impl ChannelSession {
    pub(super) fn connected(&self, now: u64) -> bool {
        !self.ended && self.cipher.is_some() && self.expires > now
    }

    pub(super) fn expire(&mut self, now: u64) {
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
    pub(super) fn clear_expired(&mut self, now: u64) {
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

    pub(super) fn step(&mut self) {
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

    pub(super) fn read_response_value(&self) -> Result<String, ()> {
        self.check_folder()?;
        let text = read_frame(
            &self.folder.join("response"),
            &self.prefix,
            CHANNEL_LIMIT + self.prefix.len(),
            false,
        )?;
        Ok(text)
    }

    pub(super) fn accept_response(&mut self, value: &str, now: u64) -> Result<(), ()> {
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

    pub(super) fn request_id_matches(&self, id: Option<&Value>) -> bool {
        let Some(id) = id.and_then(Value::as_str) else {
            return false;
        };
        self.request
            .as_ref()
            .and_then(|request| request.get("id").and_then(Value::as_str))
            == Some(id)
    }

    pub(super) fn publish(&mut self, now: u64) -> Result<(), ()> {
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

    pub(super) fn check_expected(&self, name: &str, expected: &str) -> Result<(), ()> {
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

    pub(super) fn cleanup_outgoing(&mut self) {
        if let Some(expected) = self.expected_outgoing.take() {
            if self.check_expected("outgoing", &expected).is_ok() {
                let _ = fs::remove_file(self.folder.join("outgoing"));
            }
        }
    }

    pub(super) fn check_folder(&self) -> Result<(), ()> {
        if folder_identity(&self.folder).map_err(|_| ())? != self.folder_id {
            return Err(());
        }
        Ok(())
    }

    pub(super) fn close(&mut self) {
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
