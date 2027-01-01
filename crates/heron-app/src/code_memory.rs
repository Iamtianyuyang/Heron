//! codebase-memory-mcp integration for code structure and code location lookup.
//!
//! The external MCP server owns parsing, indexing and graph queries. Heron
//! keeps one stdio session for the open project, starts an asynchronous fast
//! index when the project has none, refreshes a file whose indexed metadata is
//! stale, and lets callers fall back to the local outline when the tool is
//! missing or unavailable.

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use heron_domain::{decode_relative_path, encode_component, is_safe_relative_path};
use heron_store::sha256_hex;
use serde_json::{json, Value};

pub const BINARY_STEM: &str = "codebase-memory-mcp";
pub const BINARY_ENV: &str = "HERON_CODE_MEMORY_BIN";
pub const CACHE_ENV: &str = "HERON_CODE_MEMORY_CACHE_DIR";
const MISSING_BINARY: &str =
    "未找到 codebase-memory-mcp。安装后会自动用于代码结构与代码定位；也可设置 HERON_CODE_MEMORY_BIN 指向可执行文件。";
const INDEX_MODE: &str = "fast";
const OUTLINE_PAGE: u32 = 200;
const MAX_OUTLINE_SYMBOLS: usize = 3000;
const MAX_MESSAGE_BYTES: usize = 8 * 1024 * 1024;
const INITIALIZE_TIMEOUT: Duration = Duration::from_secs(30);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);
const INDEX_WAIT_TIMEOUT: Duration = Duration::from_secs(120);
const INDEX_POLL: Duration = Duration::from_millis(120);
const STOP_GRACE: Duration = Duration::from_millis(250);
const MAX_LOCATIONS: usize = 8;
const DEFAULT_LOCATIONS: usize = 5;
const MAX_TERMS: usize = 2;
const MAX_QUERY_CHARS: usize = 2000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutlineSymbol {
    pub name: String,
    pub kind: String,
    pub line: u32,
    pub end_line: u32,
    pub depth: u32,
    pub parent: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Outline {
    pub symbols: Vec<OutlineSymbol>,
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CodeLocation {
    pub path: String,
    pub start_line: u32,
    pub end_line: u32,
    pub symbol: String,
    pub kind: String,
    pub reason: String,
    pub score: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Status {
    pub available: bool,
    pub binary: Option<String>,
    pub version: Option<String>,
    pub indexed: bool,
    pub indexing: bool,
    pub project: Option<String>,
    pub error: Option<String>,
}

#[derive(Clone)]
struct Launch {
    program: PathBuf,
    args: Vec<String>,
    env: Vec<(String, String)>,
}

#[derive(Default)]
struct Inner {
    session: Option<Session>,
    project_names: HashMap<String, String>,
}

pub struct CodeMemory {
    inner: Mutex<Inner>,
    active: ActiveControl,
    launch: Option<Launch>,
    generation: AtomicU64,
}

impl Default for CodeMemory {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for CodeMemory {
    fn drop(&mut self) {
        self.stop();
    }
}

mod binary;
mod client;
mod paths;
mod protocol;
mod session;

#[cfg(test)]
mod tests;

pub use binary::discover_binary;
use session::{ActiveControl, Session};
