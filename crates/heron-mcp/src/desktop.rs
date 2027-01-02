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
    offer_expires: u64,
}

mod channel;
mod frames;
mod pairing;
mod validate;
mod verify;

pub use channel::DesktopChannel;
pub use verify::{inspect_pairing, verify_receipt};

#[cfg(test)]
mod tests;
