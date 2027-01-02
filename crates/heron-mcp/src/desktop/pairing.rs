use super::channel::*;
use super::validate::*;
use super::*;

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

    pub fn offer_expires(&self) -> u64 {
        self.offer_expires
    }

    pub fn connect(self) -> Result<DesktopChannel, String> {
        self.connect_at(now_ms())
    }

    pub fn connect_at(self, now: u64) -> Result<DesktopChannel, String> {
        let offer = self.read_offer()?;
        let _ = validate_offer_body(&offer, &self.spki, &self.receipt, &self.address, now)?;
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

    pub(super) fn read_offer(&self) -> Result<String, String> {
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
