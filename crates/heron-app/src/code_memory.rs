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

use heron_domain::paths::{decode_relative_path, encode_component, is_safe_relative_path};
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

enum ServerEvent {
    Message(Value),
    Broken(String),
}

#[derive(Debug)]
enum RpcError {
    Transport(String),
    Rpc(String),
}

struct Session {
    root: PathBuf,
    control: Arc<SessionControl>,
    active: Option<ActiveControl>,
    rx: Receiver<ServerEvent>,
    next_id: u64,
    version: Option<String>,
}

struct SessionControl {
    child: Arc<Mutex<Child>>,
    stdin: Arc<Mutex<Option<ChildStdin>>>,
}

type ActiveControl = Arc<Mutex<Option<Arc<SessionControl>>>>;

fn close_control(control: &SessionControl) {
    match control.stdin.lock() {
        Ok(mut slot) => {
            let _ = slot.take();
        }
        Err(poisoned) => {
            let _ = poisoned.into_inner().take();
        }
    }
    let deadline = Instant::now() + STOP_GRACE;
    let mut child = match control.child.lock() {
        Ok(child) => child,
        Err(poisoned) => poisoned.into_inner(),
    };
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return,
            Ok(None) => {}
            Err(_) => break,
        }
        if Instant::now() >= deadline {
            break;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    let _ = child.kill();
    let _ = heron_process::wait_with_timeout(&mut child, Duration::from_secs(2));
}

fn clear_active(active: &ActiveControl, control: &Arc<SessionControl>) {
    let mut slot = match active.lock() {
        Ok(slot) => slot,
        Err(poisoned) => poisoned.into_inner(),
    };
    if slot
        .as_ref()
        .is_some_and(|current| Arc::ptr_eq(current, control))
    {
        *slot = None;
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        close_control(&self.control);
        if let Some(active) = &self.active {
            clear_active(active, &self.control);
        }
    }
}

impl Session {
    fn write_message(&mut self, message: &Value) -> Result<(), RpcError> {
        let transport = |error: std::io::Error| {
            RpcError::Transport(format!("无法写入 codebase-memory-mcp: {error}"))
        };
        let mut slot = match self.control.stdin.lock() {
            Ok(slot) => slot,
            Err(poisoned) => poisoned.into_inner(),
        };
        let stdin = slot
            .as_mut()
            .ok_or_else(|| RpcError::Transport("codebase-memory-mcp 输入通道已关闭".to_string()))?;
        let mut line = serde_json::to_string(message)
            .map_err(|error| RpcError::Transport(format!("无法编码 MCP 请求: {error}")))?;
        line.push('\n');
        stdin.write_all(line.as_bytes()).map_err(transport)?;
        stdin.flush().map_err(transport)
    }

    fn request(
        &mut self,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, RpcError> {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        self.write_message(&json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        }))?;
        let deadline = Instant::now() + timeout;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(RpcError::Transport(
                    "等待 codebase-memory-mcp 响应超时".to_string(),
                ));
            }
            match self.rx.recv_timeout(remaining) {
                Ok(ServerEvent::Message(message)) => {
                    if message.get("id").and_then(Value::as_u64) == Some(id) {
                        if let Some(error) = message.get("error") {
                            let detail = error
                                .get("message")
                                .and_then(Value::as_str)
                                .unwrap_or("未知错误");
                            return Err(RpcError::Rpc(format!(
                                "codebase-memory-mcp 返回错误: {detail}"
                            )));
                        }
                        return Ok(message.get("result").cloned().unwrap_or(Value::Null));
                    }
                    if let Some(request_id) = message.get("id").cloned() {
                        if message.get("method").is_some() {
                            let _ = self.write_message(&json!({
                                "jsonrpc": "2.0",
                                "id": request_id,
                                "error": {"code": -32601, "message": "Method not supported"},
                            }));
                        }
                    }
                }
                Ok(ServerEvent::Broken(problem)) => return Err(RpcError::Transport(problem)),
                Err(RecvTimeoutError::Timeout) => {
                    return Err(RpcError::Transport(
                        "等待 codebase-memory-mcp 响应超时".to_string(),
                    ))
                }
                Err(RecvTimeoutError::Disconnected) => {
                    return Err(RpcError::Transport(
                        "codebase-memory-mcp 已退出".to_string(),
                    ))
                }
            }
        }
    }

    fn initialize(&mut self) -> Result<(), String> {
        let result = self
            .request(
                "initialize",
                json!({
                    "protocolVersion": "2024-11-05",
                    "capabilities": {},
                    "clientInfo": {"name": "heron", "version": env!("CARGO_PKG_VERSION")},
                }),
                INITIALIZE_TIMEOUT,
            )
            .map_err(|error| match error {
                RpcError::Transport(message) | RpcError::Rpc(message) => message,
            })?;
        self.version = result
            .pointer("/serverInfo/version")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);
        self.write_message(&json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized",
            "params": {},
        }))
        .map_err(|error| match error {
            RpcError::Transport(message) | RpcError::Rpc(message) => message,
        })
    }
}

impl CodeMemory {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(Inner::default()),
            active: Arc::new(Mutex::new(None)),
            launch: None,
            generation: AtomicU64::new(0),
        }
    }

    /// Create a service bound to an explicit executable, arguments and
    /// environment entries instead of discovering the installed binary.
    pub fn with_launch(program: PathBuf, args: Vec<String>, env: Vec<(String, String)>) -> Self {
        Self {
            inner: Mutex::new(Inner::default()),
            active: Arc::new(Mutex::new(None)),
            launch: Some(Launch { program, args, env }),
            generation: AtomicU64::new(0),
        }
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Inner>, String> {
        self.inner
            .lock()
            .map_err(|_| "codebase-memory-mcp 状态锁异常".to_string())
    }

    /// Stop the current MCP session and release its daemon connection.
    /// Idempotent; a poisoned lock is still cleaned up so no child survives.
    pub fn stop(&self) {
        self.generation.fetch_add(1, Ordering::SeqCst);
        self.close_active_session();
        match self.inner.lock() {
            Ok(mut inner) => {
                inner.session.take();
                inner.project_names.clear();
            }
            Err(poisoned) => {
                let mut inner = poisoned.into_inner();
                inner.session.take();
                inner.project_names.clear();
            }
        }
    }

    fn token(&self) -> u64 {
        self.generation.load(Ordering::SeqCst)
    }

    fn ensure_token(&self, token: u64) -> Result<(), String> {
        if token == self.generation.load(Ordering::SeqCst) {
            Ok(())
        } else {
            Err("codebase-memory-mcp 请求已取消".to_string())
        }
    }

    fn reset_session(&self) {
        self.close_active_session();
        match self.inner.lock() {
            Ok(mut inner) => {
                inner.session.take();
            }
            Err(poisoned) => {
                poisoned.into_inner().session.take();
            }
        }
    }

    fn close_active_session(&self) {
        let active = match self.active.lock() {
            Ok(mut slot) => slot.take(),
            Err(poisoned) => poisoned.into_inner().take(),
        };
        if let Some(control) = active {
            close_control(&control);
        }
    }

    fn binary(&self) -> Option<PathBuf> {
        match &self.launch {
            Some(launch) => launch.program.is_file().then(|| launch.program.clone()),
            None => discover_binary(),
        }
    }

    fn spawn_session(&self, root: &Path, token: u64) -> Result<Session, String> {
        self.ensure_token(token)?;
        let (program, args, env, cache) = match &self.launch {
            Some(launch) if launch.program.is_file() => (
                launch.program.clone(),
                launch.args.clone(),
                launch.env.clone(),
                cache_directory(&launch.env),
            ),
            Some(_) => return Err(MISSING_BINARY.to_string()),
            None => (
                discover_binary().ok_or_else(|| MISSING_BINARY.to_string())?,
                Vec::new(),
                Vec::new(),
                cache_directory(&[]),
            ),
        };
        let mut command = Command::new(&program);
        command.args(&args);
        for (key, value) in &env {
            command.env(key, value);
        }
        command.current_dir(root);
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        if let Some(cache) = cache.filter(|path| !path.is_empty()) {
            command.env("CBM_CACHE_DIR", &cache);
            // A separate cache alone still connects to the account's daemon,
            // which rejects clients using another cache. Give an isolated
            // profile its own rendezvous unless the caller chose one.
            if Path::new(&cache).is_absolute()
                && !env.iter().any(|(key, _)| key == "CBM_RUNTIME_DIR")
                && std::env::var_os("CBM_RUNTIME_DIR").is_none()
            {
                command.env("CBM_RUNTIME_DIR", cache);
            }
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = command
            .spawn()
            .map_err(|error| format!("无法启动 codebase-memory-mcp: {error}"))?;
        let Some(stdin) = child.stdin.take() else {
            let _ = child.kill();
            let _ = heron_process::wait_with_timeout(&mut child, Duration::from_secs(1));
            return Err("无法连接 codebase-memory-mcp 输入".to_string());
        };
        let Some(stdout) = child.stdout.take() else {
            drop(stdin);
            let _ = child.kill();
            let _ = heron_process::wait_with_timeout(&mut child, Duration::from_secs(1));
            return Err("无法连接 codebase-memory-mcp 输出".to_string());
        };
        let control = Arc::new(SessionControl {
            child: Arc::new(Mutex::new(child)),
            stdin: Arc::new(Mutex::new(Some(stdin))),
        });
        match self.active.lock() {
            Ok(mut slot) => *slot = Some(Arc::clone(&control)),
            Err(poisoned) => *poisoned.into_inner() = Some(Arc::clone(&control)),
        }
        if let Err(error) = self.ensure_token(token) {
            close_control(&control);
            clear_active(&self.active, &control);
            return Err(error);
        }
        let (sender, receiver) = mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("heron-code-memory".to_string())
            .spawn(move || reader_loop(stdout, sender));
        if let Err(error) = spawned {
            close_control(&control);
            clear_active(&self.active, &control);
            return Err(format!("无法读取 codebase-memory-mcp 输出: {error}"));
        }
        let mut session = Session {
            root: root.to_path_buf(),
            control,
            active: Some(Arc::clone(&self.active)),
            rx: receiver,
            next_id: 1,
            version: None,
        };
        if let Err(error) = self.ensure_token(token).and_then(|()| session.initialize()) {
            drop(session);
            if self.token() != token {
                return Err("codebase-memory-mcp 请求已取消".to_string());
            }
            return Err(error);
        }
        Ok(session)
    }

    fn ensure_session<'a>(
        &self,
        inner: &'a mut Inner,
        root: &Path,
        token: u64,
    ) -> Result<&'a mut Session, String> {
        self.ensure_token(token)?;
        let same = inner
            .session
            .as_ref()
            .is_some_and(|session| same_root_path(&session.root, root));
        if !same {
            inner.session.take();
            inner.project_names.clear();
            let session = self.spawn_session(root, token)?;
            inner.session = Some(session);
        }
        inner
            .session
            .as_mut()
            .ok_or_else(|| "codebase-memory-mcp 会话不可用".to_string())
    }

    fn session_version(&self, root: &Path, token: u64) -> Result<Option<String>, String> {
        let mut inner = self.lock()?;
        let session = self.ensure_session(&mut inner, root, token)?;
        Ok(session.version.clone())
    }

    fn call_tool(
        &self,
        root: &Path,
        token: u64,
        tool: &str,
        arguments: Value,
        timeout: Duration,
    ) -> Result<Value, String> {
        let mut inner = self.lock()?;
        let session = self.ensure_session(&mut inner, root, token)?;
        let response = session.request(
            "tools/call",
            json!({"name": tool, "arguments": arguments}),
            timeout,
        );
        match response {
            Ok(result) => tool_payload(&result),
            Err(RpcError::Transport(message)) => {
                inner.session.take();
                if self.token() != token {
                    Err("codebase-memory-mcp 请求已取消".to_string())
                } else {
                    Err(message)
                }
            }
            Err(RpcError::Rpc(message)) => Err(message),
        }
    }

    fn cached_project_name(&self, root: &Path) -> Option<String> {
        let key = root_key(root);
        self.inner
            .lock()
            .ok()
            .and_then(|inner| inner.project_names.get(&key).cloned())
    }

    fn remember_project(&self, root: &Path, name: &str) {
        if let Ok(mut inner) = self.inner.lock() {
            inner.project_names.insert(root_key(root), name.to_string());
        }
    }

    fn forget_project(&self, root: &Path) {
        if let Ok(mut inner) = self.inner.lock() {
            inner.project_names.remove(&root_key(root));
        }
    }

    fn find_indexed_project(&self, root: &Path, token: u64) -> Result<Option<String>, String> {
        let deterministic = deterministic_name(root);
        let mut fallback = None;
        let mut offset = 0u64;
        for _ in 0..20 {
            let payload = self.call_tool(
                root,
                token,
                "list_projects",
                json!({"format": "json", "limit": 500u32, "offset": offset}),
                REQUEST_TIMEOUT,
            )?;
            let Some(projects) = payload.get("projects").and_then(Value::as_array) else {
                break;
            };
            for project in projects {
                let Some(name) = project.get("name").and_then(Value::as_str) else {
                    continue;
                };
                let Some(root_path) = project.get("root_path").and_then(Value::as_str) else {
                    continue;
                };
                if same_root_text(root, root_path) {
                    if name == deterministic {
                        return Ok(Some(name.to_string()));
                    }
                    if fallback.is_none() {
                        fallback = Some(name.to_string());
                    }
                }
            }
            let returned = projects.len() as u64;
            let total = payload.get("total").and_then(Value::as_u64).unwrap_or(0);
            let has_more = payload
                .get("has_more")
                .and_then(Value::as_bool)
                .unwrap_or(offset + returned < total);
            offset = offset.saturating_add(returned);
            if !has_more || returned == 0 {
                break;
            }
        }
        Ok(fallback)
    }

    fn start_index(&self, root: &Path, name: &str, token: u64) -> Result<(), String> {
        let payload = self.call_tool(
            root,
            token,
            "index_repository",
            json!({
                "repo_path": repo_path(root),
                "mode": INDEX_MODE,
                "name": name,
                "async": true,
            }),
            REQUEST_TIMEOUT,
        )?;
        let state = payload.get("state").and_then(Value::as_str).unwrap_or("");
        if state == "failed" || state == "cancelled" {
            return Err(index_failure(&payload));
        }
        Ok(())
    }

    fn wait_for_index(
        &self,
        root: &Path,
        name: &str,
        timeout: Duration,
        token: u64,
    ) -> Result<(), String> {
        let deadline = Instant::now() + timeout;
        loop {
            let payload = self.call_tool(
                root,
                token,
                "index_repository",
                json!({
                    "repo_path": repo_path(root),
                    "name": name,
                    "status": true,
                }),
                REQUEST_TIMEOUT,
            )?;
            match payload.get("state").and_then(Value::as_str).unwrap_or("") {
                "succeeded" | "indexed" => return Ok(()),
                "failed" | "cancelled" => return Err(index_failure(&payload)),
                _ => {}
            }
            if Instant::now() >= deadline {
                return Err("codebase-memory-mcp 正在建立结构索引，请稍后重试".to_string());
            }
            std::thread::sleep(INDEX_POLL);
        }
    }

    fn project_name(&self, root: &Path, token: u64) -> Result<String, String> {
        if let Some(name) = self.cached_project_name(root) {
            return Ok(name);
        }
        if let Some(name) = self.find_indexed_project(root, token)? {
            self.remember_project(root, &name);
            return Ok(name);
        }
        let name = deterministic_name(root);
        self.start_index(root, &name, token)?;
        self.wait_for_index(root, &name, INDEX_WAIT_TIMEOUT, token)?;
        self.remember_project(root, &name);
        Ok(name)
    }

    /// Warm the session and start indexing when the project has no index.
    /// Never waits for the index; callers may show a local fallback meanwhile.
    pub fn prepare(&self, root: Option<&Path>) -> Status {
        let token = self.token();
        let Some(binary) = self.binary() else {
            return Status {
                available: false,
                error: Some(MISSING_BINARY.to_string()),
                ..Status::default()
            };
        };
        let binary_text = Some(binary.display().to_string());
        let Some(root) = root else {
            return Status {
                available: true,
                binary: binary_text,
                ..Status::default()
            };
        };
        let version = match self.session_version(root, token) {
            Ok(version) => version,
            Err(error) => {
                return Status {
                    available: true,
                    binary: binary_text,
                    error: Some(error),
                    ..Status::default()
                }
            }
        };
        if let Some(project) = self.cached_project_name(root) {
            return Status {
                available: true,
                binary: binary_text,
                version,
                indexed: true,
                indexing: false,
                project: Some(project),
                error: None,
            };
        }
        match self.find_indexed_project(root, token) {
            Ok(Some(project)) => {
                self.remember_project(root, &project);
                Status {
                    available: true,
                    binary: binary_text,
                    version,
                    indexed: true,
                    indexing: false,
                    project: Some(project),
                    error: None,
                }
            }
            Ok(None) => {
                let project = deterministic_name(root);
                match self.start_index(root, &project, token) {
                    Ok(()) => Status {
                        available: true,
                        binary: binary_text,
                        version,
                        indexed: false,
                        indexing: true,
                        project: Some(project),
                        error: None,
                    },
                    Err(error) => Status {
                        available: true,
                        binary: binary_text,
                        version,
                        error: Some(error),
                        ..Status::default()
                    },
                }
            }
            Err(error) => Status {
                available: true,
                binary: binary_text,
                version,
                error: Some(error),
                ..Status::default()
            },
        }
    }

    /// Start an asynchronous refresh after a saved source change. The current
    /// index keeps serving queries while the refresh runs.
    pub fn refresh(&self, root: &Path) -> Status {
        let token = self.token();
        let Some(binary) = self.binary() else {
            return Status {
                available: false,
                error: Some(MISSING_BINARY.to_string()),
                ..Status::default()
            };
        };
        let binary_text = Some(binary.display().to_string());
        let version = match self.session_version(root, token) {
            Ok(version) => version,
            Err(error) => {
                return Status {
                    available: true,
                    binary: binary_text,
                    error: Some(error),
                    ..Status::default()
                }
            }
        };
        let project = if let Some(name) = self.cached_project_name(root) {
            name
        } else {
            match self.find_indexed_project(root, token) {
                Ok(Some(name)) => {
                    self.remember_project(root, &name);
                    name
                }
                Ok(None) => deterministic_name(root),
                Err(error) => {
                    return Status {
                        available: true,
                        binary: binary_text,
                        version,
                        error: Some(error),
                        ..Status::default()
                    }
                }
            }
        };
        match self.start_index(root, &project, token) {
            Ok(()) => Status {
                available: true,
                binary: binary_text,
                version,
                indexed: false,
                indexing: true,
                project: Some(project),
                error: None,
            },
            Err(error) => Status {
                available: true,
                binary: binary_text,
                version,
                error: Some(error),
                ..Status::default()
            },
        }
    }

    /// Declaration outline for one project-relative source file.
    ///
    /// `encoded_path` is the project-relative web path used by the project tree
    /// and search results. The index is refreshed once when its coverage record
    /// reports changed or new metadata.
    pub fn outline(&self, root: &Path, encoded_path: &str) -> Result<Outline, String> {
        let token = self.token();
        let relative =
            decode_relative_path(encoded_path).ok_or_else(|| "源码路径无效".to_string())?;
        if !is_safe_relative_path(&relative) {
            return Err("源码路径无效".to_string());
        }
        if relative.components().any(|component| {
            matches!(component, Component::Normal(name) if name.to_string_lossy().starts_with('.'))
        }) {
            return Err("该文件不在 codebase-memory-mcp 的代码索引中".to_string());
        }
        let file = relative.as_path();
        let cbm_path = relative_forward_path(file)?;
        let name = self.project_name(root, token)?;
        match self.outline_once(root, &name, &cbm_path, token) {
            Err(error) if error.contains("project not found") => {
                self.forget_project(root);
                self.reset_session();
                let name = self.project_name(root, token)?;
                self.outline_once(root, &name, &cbm_path, token)
            }
            other => other,
        }
    }

    fn outline_once(
        &self,
        root: &Path,
        project: &str,
        file: &str,
        token: u64,
    ) -> Result<Outline, String> {
        let freshness = self.file_freshness(root, project, file, token);
        if matches!(freshness, Freshness::Excluded | Freshness::Missing) {
            return Err("该文件不在 codebase-memory-mcp 的代码索引中".to_string());
        }
        if matches!(freshness, Freshness::Changed | Freshness::New) {
            self.start_index(root, project, token)?;
            self.wait_for_index(root, project, INDEX_WAIT_TIMEOUT, token)?;
            if matches!(
                self.file_freshness(root, project, file, token),
                Freshness::Excluded | Freshness::Missing
            ) {
                return Err("该文件不在 codebase-memory-mcp 的代码索引中".to_string());
            }
        }
        let mut entries: Vec<OutlineEntry> = Vec::new();
        let mut truncated = false;
        let mut offset = 0u32;
        for _ in 0..20 {
            let payload = self.call_tool(
                root,
                token,
                "get_file_outline",
                json!({
                    "project": project,
                    "file_path": file,
                    "format": "json",
                    "limit": OUTLINE_PAGE,
                    "offset": offset,
                }),
                REQUEST_TIMEOUT,
            )?;
            let rows = payload
                .get("rows")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let columns = payload_columns(&payload);
            for row in &rows {
                if entries.len() >= MAX_OUTLINE_SYMBOLS {
                    truncated = true;
                    break;
                }
                if let Some(entry) = parse_outline_row(row, &columns) {
                    entries.push(entry);
                }
            }
            let has_more = payload
                .get("has_more")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if truncated || !has_more {
                if has_more && entries.len() >= MAX_OUTLINE_SYMBOLS {
                    truncated = true;
                }
                break;
            }
            let returned = rows.len() as u32;
            if returned == 0 {
                break;
            }
            let next = payload
                .get("next_offset")
                .and_then(Value::as_u64)
                .map(|value| value as u32)
                .unwrap_or(offset.saturating_add(returned));
            if next <= offset {
                break;
            }
            offset = next;
            if entries.len() >= MAX_OUTLINE_SYMBOLS {
                truncated = true;
                break;
            }
        }
        Ok(build_outline(entries, truncated))
    }

    fn file_freshness(&self, root: &Path, project: &str, file: &str, token: u64) -> Freshness {
        let Ok(payload) = self.call_tool(
            root,
            token,
            "check_index_coverage",
            json!({"project": project, "paths": [file], "format": "json"}),
            REQUEST_TIMEOUT,
        ) else {
            return Freshness::Unknown;
        };
        let paths = payload.get("paths").and_then(Value::as_array);
        let entry = paths
            .and_then(|items| {
                items
                    .iter()
                    .find(|item| item.get("requested_path").and_then(Value::as_str) == Some(file))
                    .or_else(|| items.first())
            })
            .cloned();
        let Some(entry) = entry else {
            return Freshness::Unknown;
        };
        let freshness = entry.get("freshness").and_then(Value::as_str).unwrap_or("");
        let status = entry.get("status").and_then(Value::as_str).unwrap_or("");
        match freshness {
            "metadata_changed" => Freshness::Changed,
            "missing" => Freshness::Missing,
            "not_tracked" if status == "excluded" => Freshness::Excluded,
            "not_tracked" => Freshness::New,
            "metadata_match" if status == "excluded" => Freshness::Excluded,
            "metadata_match" => Freshness::Clean,
            _ if status == "excluded" => Freshness::Excluded,
            _ => Freshness::Unknown,
        }
    }

    /// Ranked code locations for a paper passage or question. Used by Heron's
    /// candidate finder and as hint data for its AI alignment prompt.
    pub fn locate(
        &self,
        root: &Path,
        query: &str,
        limit: Option<u32>,
    ) -> Result<Vec<CodeLocation>, String> {
        let token = self.token();
        let query: String = query.trim().chars().take(MAX_QUERY_CHARS).collect();
        if query.is_empty() {
            return Ok(Vec::new());
        }
        let limit = limit
            .unwrap_or(DEFAULT_LOCATIONS as u32)
            .clamp(1, MAX_LOCATIONS as u32) as usize;
        let project = self.project_name(root, token)?;
        let roots = project_code_roots(root);
        let mut candidates: Vec<CodeLocation> = Vec::new();
        let mut first_error: Option<String> = None;

        match self.call_tool(
            root,
            token,
            "search_graph",
            json!({
                "project": project,
                "query": query,
                "format": "json",
                "limit": 16u32,
                "max_output_tokens": 6000u32,
            }),
            REQUEST_TIMEOUT,
        ) {
            Ok(payload) => {
                let columns = payload_columns(&payload);
                let mut index = 0usize;
                for row in payload_rows(&payload) {
                    if let Some(mut location) = location_from_row(row, &columns, &roots, "graph") {
                        index += 1;
                        location.score = 100.0 - index as f64;
                        merge_location(&mut candidates, location);
                    }
                }
            }
            Err(error) => first_error = Some(error),
        }

        for (term_index, term) in search_terms(&query).iter().enumerate() {
            match self.call_tool(
                root,
                token,
                "search_code",
                json!({
                    "project": project,
                    "pattern": term,
                    "format": "json",
                    "result_limit": 8u32,
                    "mode": "compact",
                }),
                REQUEST_TIMEOUT,
            ) {
                Ok(payload) => {
                    let columns = payload_columns(&payload);
                    let mut index = 0usize;
                    for row in payload_rows(&payload) {
                        if let Some(mut location) = location_from_row(row, &columns, &roots, "code")
                        {
                            index += 1;
                            location.reason = format!("codebase-memory-mcp · 源码命中 {term}");
                            location.score = 50.0 - term_index as f64 * 5.0 - index as f64 * 0.1;
                            merge_location(&mut candidates, location);
                        }
                    }
                }
                Err(error) => {
                    if first_error.is_none() {
                        first_error = Some(error);
                    }
                }
            }
        }
        if candidates.is_empty() {
            if let Some(error) = first_error {
                return Err(error);
            }
        }
        candidates.sort_by(|left, right| {
            right
                .score
                .partial_cmp(&left.score)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| left.path.cmp(&right.path))
                .then_with(|| left.start_line.cmp(&right.start_line))
        });
        candidates.truncate(limit);
        Ok(candidates)
    }
}

enum Freshness {
    Clean,
    Changed,
    New,
    Excluded,
    Missing,
    Unknown,
}

#[derive(Debug)]
struct OutlineEntry {
    name: String,
    kind: String,
    line: u32,
    end_line: u32,
}

fn reader_loop(stdout: ChildStdout, sender: mpsc::Sender<ServerEvent>) {
    let mut reader = BufReader::new(stdout);
    loop {
        let mut bytes = Vec::new();
        let mut too_long = false;
        let mut newline = false;
        let mut eof = false;
        loop {
            let (chunk_len, done) = {
                let available = match reader.fill_buf() {
                    Ok([]) => {
                        eof = true;
                        break;
                    }
                    Ok(buffer) => buffer,
                    Err(_) => return,
                };
                let newline_index = available.iter().position(|byte| *byte == b'\n');
                let chunk_len = newline_index
                    .map(|index| index + 1)
                    .unwrap_or(available.len());
                if !too_long {
                    if bytes.len().saturating_add(chunk_len) > MAX_MESSAGE_BYTES {
                        too_long = true;
                    } else {
                        bytes.extend_from_slice(&available[..chunk_len]);
                    }
                }
                (chunk_len, newline_index.is_some())
            };
            reader.consume(chunk_len);
            newline = done;
            if newline {
                break;
            }
        }
        if too_long {
            let _ = sender.send(ServerEvent::Broken(
                "codebase-memory-mcp 输出超过 8 MiB 上限".to_string(),
            ));
            return;
        }
        if newline {
            if bytes.last() == Some(&b'\n') {
                bytes.pop();
            }
            if bytes.last() == Some(&b'\r') {
                bytes.pop();
            }
        }
        if bytes.is_empty() {
            if eof {
                return;
            }
            continue;
        }
        let text = match std::str::from_utf8(&bytes) {
            Ok(text) => text,
            Err(_) => {
                let _ = sender.send(ServerEvent::Broken(
                    "codebase-memory-mcp 输出了无效 UTF-8".to_string(),
                ));
                return;
            }
        };
        match serde_json::from_str::<Value>(text.trim()) {
            Ok(value) => {
                if sender.send(ServerEvent::Message(value)).is_err() {
                    return;
                }
            }
            Err(_) => {
                let _ = sender.send(ServerEvent::Broken(
                    "codebase-memory-mcp 输出了无法解析的消息".to_string(),
                ));
                return;
            }
        }
        if eof {
            return;
        }
    }
}

fn tool_payload(result: &Value) -> Result<Value, String> {
    let is_error = result
        .get("isError")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let text = result
        .get("content")
        .and_then(Value::as_array)
        .and_then(|content| content.first())
        .and_then(|item| item.get("text"))
        .and_then(Value::as_str);
    if is_error {
        let message = text
            .and_then(|text| serde_json::from_str::<Value>(text).ok())
            .and_then(|value| {
                value
                    .get("error")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned)
            })
            .or_else(|| text.map(ToOwned::to_owned))
            .unwrap_or_else(|| "codebase-memory-mcp 调用失败".to_string());
        return Err(clip_text(&message, 400));
    }
    if let Some(text) = text {
        if let Ok(value) = serde_json::from_str::<Value>(text) {
            return Ok(value);
        }
        return Ok(Value::String(text.to_string()));
    }
    if let Some(structured) = result.get("structuredContent") {
        if !structured.is_null() {
            return Ok(structured.clone());
        }
    }
    Err("codebase-memory-mcp 返回了无法识别的内容".to_string())
}

fn clip_text(text: &str, limit: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= limit {
        return text.to_string();
    }
    let mut clipped: String = text.chars().take(limit).collect();
    clipped.push('…');
    clipped
}

fn payload_columns(payload: &Value) -> Vec<String> {
    payload
        .get("cols")
        .and_then(Value::as_array)
        .map(|columns| {
            columns
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn payload_rows(payload: &Value) -> Vec<&Value> {
    payload
        .get("rows")
        .and_then(Value::as_array)
        .map(|rows| rows.iter().collect())
        .unwrap_or_default()
}

fn row_field<'a>(columns: &[String], row: &'a Value, name: &str) -> Option<&'a str> {
    let values = row.as_array()?;
    let index = columns.iter().position(|column| column == name)?;
    values.get(index).and_then(Value::as_str)
}

fn parse_outline_row(row: &Value, columns: &[String]) -> Option<OutlineEntry> {
    let name = row_field(columns, row, "name")?.trim();
    if name.is_empty() {
        return None;
    }
    let label = row_field(columns, row, "label")?;
    let kind = map_label_kind(label)?;
    let (line, end_line) = parse_line_range(row_field(columns, row, "lines")?)?;
    Some(OutlineEntry {
        name: name.to_string(),
        kind: kind.to_string(),
        line,
        end_line,
    })
}

fn build_outline(entries: Vec<OutlineEntry>, truncated: bool) -> Outline {
    let mut symbols: Vec<OutlineSymbol> = Vec::new();
    let mut stack: Vec<(usize, u32, bool)> = Vec::new();
    for entry in entries {
        while let Some(&(_, end_line, container)) = stack.last() {
            if end_line < entry.line || (!container && end_line <= entry.line) {
                stack.pop();
            } else {
                break;
            }
        }
        let parent = stack
            .last()
            .map(|&(index, _, _)| symbols[index].name.clone());
        let depth = stack.len() as u32;
        let container = matches!(
            entry.kind.as_str(),
            "class" | "struct" | "interface" | "trait" | "enum" | "type"
        );
        let index = symbols.len();
        symbols.push(OutlineSymbol {
            name: entry.name,
            kind: entry.kind,
            line: entry.line,
            end_line: entry.end_line,
            depth,
            parent,
        });
        if container || entry.end_line > entry.line {
            stack.push((index, entry.end_line, container));
        }
    }
    Outline { symbols, truncated }
}

fn map_label_kind(label: &str) -> Option<&'static str> {
    match label.to_ascii_lowercase().as_str() {
        "function" | "subroutine" | "lambda" => Some("function"),
        "method" | "constructor" | "getter" | "setter" => Some("method"),
        "class" => Some("class"),
        "struct" | "union" => Some("struct"),
        "interface" => Some("interface"),
        "trait" => Some("trait"),
        "enum" => Some("enum"),
        "type" | "typedef" => Some("type"),
        "constant" => Some("constant"),
        "macro" => Some("macro"),
        "variable" | "field" | "property" => Some("variable"),
        "decorator" => Some("function"),
        _ => None,
    }
}

fn parse_line_range(text: &str) -> Option<(u32, u32)> {
    let first = text.split(',').next()?.trim();
    let mut parts = first.split('-');
    let start = parts.next()?.trim().parse::<u32>().ok()?;
    let end = match parts.next() {
        Some(value) => value.trim().parse::<u32>().ok()?,
        None => start,
    };
    if start == 0 || end < start {
        return None;
    }
    Some((start, end))
}

fn location_from_row(
    row: &Value,
    columns: &[String],
    roots: &[String],
    source: &str,
) -> Option<CodeLocation> {
    let qualified = row_field(columns, row, "qn")?;
    let label = row_field(columns, row, "label")?;
    let kind = map_label_kind(label)?;
    let raw_file = row_field(columns, row, "file")?;
    let raw_file = raw_file.strip_prefix("@utf8:").unwrap_or(raw_file);
    if raw_file.is_empty()
        || raw_file.starts_with("@bytes:")
        || !path_in_roots(raw_file, roots)
        || is_test_path(raw_file)
    {
        return None;
    }
    let (start_line, end_line) = parse_line_range(row_field(columns, row, "lines")?)?;
    let path = encode_cbm_relative_path(raw_file)?;
    let symbol = qualified
        .rsplit('.')
        .next()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .or_else(|| raw_file.rsplit('/').next())?;
    let reason = if source == "graph" {
        format!("codebase-memory-mcp · 图检索 · {}", label_display(label))
    } else {
        String::new()
    };
    Some(CodeLocation {
        path,
        start_line,
        end_line,
        symbol: symbol.to_string(),
        kind: kind.to_string(),
        reason,
        score: 0.0,
    })
}

fn merge_location(candidates: &mut Vec<CodeLocation>, location: CodeLocation) {
    if let Some(existing) = candidates.iter_mut().find(|candidate| {
        candidate.path == location.path
            && candidate.start_line == location.start_line
            && candidate.end_line == location.end_line
    }) {
        if location.score > existing.score {
            existing.score = location.score;
            existing.symbol = location.symbol;
            existing.kind = location.kind;
        }
        if !location.reason.is_empty() && !existing.reason.contains(&location.reason) {
            let extra = location
                .reason
                .strip_prefix("codebase-memory-mcp · ")
                .filter(|_| existing.reason.starts_with("codebase-memory-mcp · "))
                .unwrap_or(&location.reason);
            if existing.reason.is_empty() {
                existing.reason = location.reason;
            } else {
                existing.reason = format!("{}；{}", existing.reason, extra);
            }
        }
        return;
    }
    candidates.push(location);
}

fn label_display(label: &str) -> &'static str {
    match label.to_ascii_lowercase().as_str() {
        "function" | "subroutine" | "lambda" => "函数",
        "method" | "constructor" | "getter" | "setter" => "方法",
        "class" => "类",
        "struct" | "union" => "结构体",
        "interface" => "接口",
        "trait" => "Trait",
        "enum" => "枚举",
        "type" | "typedef" => "类型",
        "constant" => "常量",
        "macro" => "宏",
        "variable" | "field" | "property" => "变量",
        "decorator" => "装饰器",
        _ => "符号",
    }
}

fn search_terms(query: &str) -> Vec<String> {
    const STOPWORDS: &[&str] = &[
        "the",
        "and",
        "for",
        "with",
        "that",
        "this",
        "from",
        "into",
        "are",
        "was",
        "were",
        "has",
        "have",
        "had",
        "not",
        "can",
        "will",
        "use",
        "used",
        "using",
        "its",
        "our",
        "their",
        "they",
        "them",
        "then",
        "than",
        "when",
        "where",
        "which",
        "while",
        "also",
        "such",
        "each",
        "any",
        "all",
        "one",
        "two",
        "over",
        "under",
        "between",
        "through",
        "after",
        "before",
        "def",
        "return",
        "class",
        "self",
        "import",
        "none",
        "true",
        "false",
        "model",
        "models",
        "data",
        "result",
        "results",
        "value",
        "values",
        "function",
        "method",
        "variable",
        "compute",
        "computed",
        "following",
        "given",
        "shown",
        "used",
    ];
    let mut tokens: Vec<(i32, String)> = Vec::new();
    for token in
        query.split(|character: char| !(character.is_ascii_alphanumeric() || character == '_'))
    {
        let token = token.trim_matches('_');
        if token.len() < 3 || token.len() > 48 || !token.as_bytes()[0].is_ascii_alphabetic() {
            continue;
        }
        if tokens
            .iter()
            .any(|(_, existing)| existing.eq_ignore_ascii_case(token))
        {
            continue;
        }
        let lower = token.to_ascii_lowercase();
        if STOPWORDS.contains(&lower.as_str()) {
            continue;
        }
        let mut score = 0;
        if token.contains('_') {
            score += 4;
        }
        if token
            .chars()
            .skip(1)
            .any(|character| character.is_ascii_uppercase())
        {
            score += 4;
        }
        if token.chars().any(|character| character.is_ascii_digit()) {
            score += 2;
        }
        if token.len() >= 7 {
            score += 2;
        } else if token.len() >= 5 {
            score += 1;
        }
        tokens.push((score, token.to_string()));
    }
    tokens.sort_by(|left, right| {
        right
            .0
            .cmp(&left.0)
            .then_with(|| right.1.len().cmp(&left.1.len()))
    });
    tokens
        .into_iter()
        .take(MAX_TERMS)
        .map(|(_, token)| token)
        .collect()
}

fn project_code_roots(root: &Path) -> Vec<String> {
    let fallback = vec!["code".to_string()];
    let Ok(file) = std::fs::File::open(root.join("project.yaml")) else {
        return fallback;
    };
    let mut bytes = Vec::new();
    if file.take(64 * 1024 + 1).read_to_end(&mut bytes).is_err() || bytes.len() > 64 * 1024 {
        return fallback;
    }
    let Ok(text) = String::from_utf8(bytes) else {
        return fallback;
    };
    let Ok(manifest) = heron_domain::project::parse_project_manifest(&text) else {
        return fallback;
    };
    if manifest.code_roots.is_empty() {
        return fallback;
    }
    manifest
        .code_roots
        .into_iter()
        .map(|entry| {
            entry
                .trim()
                .replace('\\', "/")
                .trim_matches('/')
                .to_string()
        })
        .filter(|entry| !entry.is_empty())
        .collect()
}

fn path_in_roots(file: &str, roots: &[String]) -> bool {
    let normalized = file.replace('\\', "/");
    let normalized = normalized.trim_start_matches("./");
    let file_key = if cfg!(windows) {
        normalized.to_ascii_lowercase()
    } else {
        normalized.to_string()
    };
    for root in roots {
        let root = root.trim_matches('/');
        if root.is_empty() {
            continue;
        }
        let root_key = if cfg!(windows) {
            root.to_ascii_lowercase()
        } else {
            root.to_string()
        };
        if file_key == root_key || file_key.starts_with(&format!("{root_key}/")) {
            return true;
        }
    }
    false
}

fn is_test_path(file: &str) -> bool {
    let lower = file.replace('\\', "/").to_ascii_lowercase();
    if lower
        .split('/')
        .any(|segment| matches!(segment, "test" | "tests" | "__tests__"))
    {
        return true;
    }
    let name = lower.rsplit('/').next().unwrap_or("");
    (name.starts_with("test_") && name.ends_with(".py"))
        || name.ends_with("_test.py")
        || name.contains(".test.")
        || name.contains(".spec.")
}

fn encode_cbm_relative_path(path: &str) -> Option<String> {
    let path = path.strip_prefix("./").unwrap_or(path);
    if path.is_empty() || path.ends_with('/') || path.contains('\0') {
        return None;
    }
    let mut parts = Vec::new();
    for segment in path.split('/') {
        if segment.is_empty() || segment == "." || segment == ".." || segment.contains('\\') {
            return None;
        }
        parts.push(encode_component(OsStr::new(segment)));
    }
    Some(parts.join("/"))
}

fn relative_forward_path(path: &Path) -> Result<String, String> {
    let mut parts = Vec::new();
    for component in path.components() {
        match component {
            Component::Normal(name) => parts.push(
                name.to_str()
                    .ok_or_else(|| "文件名不是有效 UTF-8".to_string())?
                    .to_string(),
            ),
            Component::CurDir => {}
            _ => return Err("源码路径无效".to_string()),
        }
    }
    if parts.is_empty() {
        return Err("源码路径无效".to_string());
    }
    Ok(parts.join("/"))
}

fn index_failure(payload: &Value) -> String {
    let detail = payload
        .get("error")
        .and_then(Value::as_str)
        .or_else(|| payload.get("message").and_then(Value::as_str))
        .unwrap_or("索引任务未成功");
    format!(
        "codebase-memory-mcp 建立索引失败: {}",
        clip_text(detail, 300)
    )
}

pub fn discover_binary() -> Option<PathBuf> {
    discover_binary_from(
        std::env::var_os(BINARY_ENV).as_deref(),
        std::env::var_os("PATH").as_deref(),
        std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .as_deref(),
        std::env::var_os("LOCALAPPDATA").as_deref(),
    )
}

fn cache_directory(launch_env: &[(String, String)]) -> Option<OsString> {
    launch_env
        .iter()
        .find(|(key, _)| key == CACHE_ENV)
        .map(|(_, value)| OsString::from(value))
        .or_else(|| std::env::var_os(CACHE_ENV))
}

fn discover_binary_from(
    override_path: Option<&OsStr>,
    path_var: Option<&OsStr>,
    home: Option<&OsStr>,
    local_app_data: Option<&OsStr>,
) -> Option<PathBuf> {
    if let Some(override_path) = override_path {
        let candidate = PathBuf::from(override_path);
        return candidate.is_file().then_some(candidate);
    }
    let file_name = format!("{BINARY_STEM}{}", std::env::consts::EXE_SUFFIX);
    if let Some(path_var) = path_var {
        for directory in std::env::split_paths(path_var) {
            let candidate = directory.join(&file_name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    if let Some(home) = home {
        let candidate = PathBuf::from(home)
            .join(".local")
            .join("bin")
            .join(&file_name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    if let Some(local) = local_app_data {
        for candidate in [
            PathBuf::from(local)
                .join("Programs")
                .join(BINARY_STEM)
                .join(&file_name),
            PathBuf::from(local).join(BINARY_STEM).join(&file_name),
        ] {
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn repo_path(root: &Path) -> String {
    let mut text = root.to_string_lossy().replace('\\', "/");
    if let Some(rest) = text.strip_prefix("//?/UNC/") {
        text = format!("//{rest}");
    } else if let Some(rest) = text.strip_prefix("//?/") {
        text = rest.to_string();
    }
    text
}

fn normalized_root(path: &str) -> String {
    let mut text = path.replace('\\', "/");
    if let Some(rest) = text.strip_prefix("//?/UNC/") {
        text = format!("//{rest}");
    } else if let Some(rest) = text.strip_prefix("//?/") {
        text = rest.to_string();
    }
    while text.len() > 1 && text.ends_with('/') {
        text.pop();
    }
    if cfg!(windows) {
        text = text.to_lowercase();
    }
    text
}

fn root_key(root: &Path) -> String {
    normalized_root(&root.to_string_lossy())
}

fn same_root_path(left: &Path, right: &Path) -> bool {
    root_key(left) == root_key(right)
}

fn same_root_text(root: &Path, reported: &str) -> bool {
    if normalized_root(reported) == root_key(root) {
        return true;
    }
    if let Ok(canonical) = std::fs::canonicalize(reported) {
        if same_root_path(root, &canonical) {
            return true;
        }
    }
    false
}

fn deterministic_name(root: &Path) -> String {
    let key = root_key(root);
    let hex = sha256_hex(key.as_bytes());
    format!("heron-{}", &hex[..12])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const FAKE_SERVER: &str = r#"const fs = require("fs");
const configPath = process.env.HERON_CBM_FAKE_CONFIG;
const logPath = process.env.HERON_CBM_FAKE_LOG;
const config = configPath ? JSON.parse(fs.readFileSync(configPath, "utf8")) : {};
const graphDelayMs = Number(config.search_graph_delay_ms || 0);
const initDelayMs = Number(config.initialize_delay_ms || 0);
let generation = 0;
let indexing = null;
const stale = new Set(config.stale_paths || []);
const log = (entry) => {
  if (logPath) fs.appendFileSync(logPath, JSON.stringify(entry) + "\n");
};
log({ event: "start", cache: process.env.CBM_CACHE_DIR || null, runtime: process.env.CBM_RUNTIME_DIR || null });
const send = (message) => process.stdout.write(JSON.stringify(message) + "\n");
const payload = (value) => ({ content: [{ type: "text", text: typeof value === "string" ? value : JSON.stringify(value) }], isError: false });
const error = (message) => ({ content: [{ type: "text", text: JSON.stringify({ error: message }) }], isError: true });
const rowsWithCols = (cols, rows) => ({ cols, rows });
function listProjects() {
  const projects = [];
  const root = config.reported_root || process.cwd();
  if (config.existing_project) projects.push({ name: config.existing_project, root_path: root });
  if (generation > 0) projects.push({ name: config.indexed_name || "heron-test", root_path: process.cwd() });
  return { projects, total: projects.length, offset: 0, limit: 500, returned: projects.length, has_more: false };
}
function outline(file) {
  const outlines = config.outlines || {};
  return outlines[file] || { cols: ["name", "label", "lines", "qn"], rows: [], total: 0, offset: 0, limit: 100, returned: 0, has_more: false };
}
function handleCall(name, args) {
  log({ event: "tool", name, args });
  if (name === "list_projects") return payload(listProjects());
  if (name === "index_repository") {
    if (config.index_failure) return payload({ project: args.name, state: "failed", error: config.index_failure });
    if (args.status) {
      if (indexing === "queued") indexing = "running";
      else if (indexing === "running") indexing = "succeeded";
      return payload({ project: args.name, state: indexing || "succeeded" });
    }
    generation += 1;
    indexing = "queued";
    return payload({ project: args.name, state: "queued", async: true });
  }
  if (name === "check_index_coverage") {
    const paths = (args.paths || []).map((file) => {
      if ((config.excluded_paths || []).includes(file)) return { requested_path: file, status: "excluded", freshness: "not_tracked" };
      if ((config.missing_paths || []).includes(file)) return { requested_path: file, status: "no_recorded_issue", freshness: "missing" };
      if (stale.has(file)) { stale.delete(file); return { requested_path: file, status: "no_recorded_issue", freshness: "metadata_changed" }; }
      if ((config.new_paths || []).includes(file)) return { requested_path: file, status: "no_recorded_issue", freshness: "not_tracked" };
      return { requested_path: file, status: "no_recorded_issue", freshness: "metadata_match" };
    });
    return payload({ project: args.project, paths, path_total: paths.length });
  }
  if (name === "get_file_outline") {
    if ((args.limit || 100) > 200) return error("limit must be between 1 and 200");
    if (config.outline_error && args.file_path === config.outline_error) return error("outline failed");
    if (config.reject_once && configPath && !fs.existsSync(configPath + ".rejected")) {
      fs.writeFileSync(configPath + ".rejected", "1");
      return error("project not found or not indexed");
    }
    if (config.reject_project) return error("project not found or not indexed");
    const result = outline(args.file_path);
    const limit = args.limit || 100;
    const offset = args.offset || 0;
    const slice = result.rows.slice(offset, offset + limit);
    return payload({ ...result, offset, limit, rows: slice, returned: slice.length, has_more: offset + slice.length < result.rows.length, next_offset: offset + slice.length < result.rows.length ? offset + slice.length : null });
  }
  if (name === "search_graph") {
    if (config.fail_graph) return error("search graph failed");
    return payload(config.graph || { cols: ["qn", "label", "file", "lines", "rank"], rows: [] });
  }
  if (name === "search_code") {
    if (config.fail_code) return error("search code failed");
    return payload((config.code || {})[args.pattern] || { cols: ["qn", "label", "file", "lines", "matches"], rows: [] });
  }
  return error("unknown tool " + name);
}
let buffer = "";
process.stdin.setEncoding("utf8");
process.stdin.on("data", (chunk) => {
  buffer += chunk;
  let index;
  while ((index = buffer.indexOf("\n")) >= 0) {
    const line = buffer.slice(0, index).trim();
    buffer = buffer.slice(index + 1);
    if (!line) continue;
    const message = JSON.parse(line);
    if (message.method === "initialize") {
      log({ event: "initialize" });
      const respond = () => send({ jsonrpc: "2.0", id: message.id, result: { protocolVersion: "2024-11-05", serverInfo: { name: "codebase-memory-mcp", version: "0.0-test" }, capabilities: { tools: {} } } });
      if (initDelayMs > 0) setTimeout(respond, initDelayMs);
      else respond();
    } else if (message.method === "notifications/initialized") {
      // nothing
    } else if (message.method === "tools/call") {
      if (config.bad_json_once && configPath && message.params.name === "get_file_outline" &&
          !fs.existsSync(configPath + ".bad")) {
        fs.writeFileSync(configPath + ".bad", "1");
        process.stdout.write("{broken\n");
        return;
      }
      const result = handleCall(message.params.name, message.params.arguments || {});
      const respond = () => send({ jsonrpc: "2.0", id: message.id, result });
      if (message.params.name === "search_graph" && graphDelayMs > 0) setTimeout(respond, graphDelayMs);
      else respond();
    } else if (message.id !== undefined) {
      send({ jsonrpc: "2.0", id: message.id, error: { code: -32601, message: "unknown method" } });
    }
  }
});
process.stdin.on("end", () => {
  log({ event: "exit" });
  process.exit(0);
});
"#;

    struct Fixture {
        directory: tempfile::TempDir,
        root: PathBuf,
        config: PathBuf,
        log: PathBuf,
        script: PathBuf,
    }

    impl Fixture {
        fn new(config: Value) -> Self {
            let directory = tempfile::tempdir().unwrap();
            let root = directory.path().join("project");
            fs::create_dir_all(root.join("code")).unwrap();
            let config_path = directory.path().join("config.json");
            let log_path = directory.path().join("log.ndjson");
            let script_path = directory.path().join("fake-mcp.cjs");
            fs::write(&config_path, config.to_string()).unwrap();
            fs::write(&script_path, FAKE_SERVER).unwrap();
            Self {
                directory,
                root,
                config: config_path,
                log: log_path,
                script: script_path,
            }
        }

        fn memory(&self) -> Option<CodeMemory> {
            self.memory_with_env(&[])
        }

        fn memory_with_env(&self, extra_env: &[(&str, &str)]) -> Option<CodeMemory> {
            let node = node_binary()?;
            let mut env = vec![
                (
                    "HERON_CBM_FAKE_CONFIG".to_string(),
                    self.config.display().to_string(),
                ),
                (
                    "HERON_CBM_FAKE_LOG".to_string(),
                    self.log.display().to_string(),
                ),
            ];
            env.extend(
                extra_env
                    .iter()
                    .map(|(key, value)| (key.to_string(), value.to_string())),
            );
            Some(CodeMemory::with_launch(
                node,
                vec![self.script.display().to_string()],
                env,
            ))
        }

        fn entries(&self) -> Vec<Value> {
            fs::read_to_string(&self.log)
                .unwrap_or_default()
                .lines()
                .filter_map(|line| serde_json::from_str(line).ok())
                .collect()
        }
    }

    fn node_binary() -> Option<PathBuf> {
        let probe = Command::new("node")
            .arg("-p")
            .arg("process.execPath")
            .output();
        let Ok(probe) = probe else {
            eprintln!("skipping code_memory protocol test: node is required");
            return None;
        };
        if !probe.status.success() {
            eprintln!("skipping code_memory protocol test: node is required");
            return None;
        }
        let node = PathBuf::from(String::from_utf8_lossy(&probe.stdout).trim());
        node.is_file().then_some(node)
    }

    fn location(path: &str, start: u32, end: u32, symbol: &str, score: f64) -> CodeLocation {
        CodeLocation {
            path: path.to_string(),
            start_line: start,
            end_line: end,
            symbol: symbol.to_string(),
            kind: "function".to_string(),
            reason: "codebase-memory-mcp".to_string(),
            score,
        }
    }

    #[test]
    fn discovers_binary_from_override_path_home_and_standard_locations() {
        let directory = tempfile::tempdir().unwrap();
        let name = format!("{BINARY_STEM}{}", std::env::consts::EXE_SUFFIX);
        let override_file = directory.path().join("custom-bin");
        fs::write(&override_file, b"x").unwrap();
        assert_eq!(
            discover_binary_from(Some(override_file.as_os_str()), None, None, None),
            Some(override_file)
        );
        assert_eq!(
            discover_binary_from(
                Some(directory.path().join("missing").as_os_str()),
                None,
                None,
                None
            ),
            None
        );
        let home = directory.path().join("home");
        let local_bin = home.join(".local").join("bin");
        fs::create_dir_all(&local_bin).unwrap();
        let home_bin = local_bin.join(&name);
        fs::write(&home_bin, b"x").unwrap();
        assert_eq!(
            discover_binary_from(None, None, Some(home.as_os_str()), None),
            Some(home_bin)
        );
        let local = directory.path().join("local");
        let installed_dir = local.join("Programs").join(BINARY_STEM);
        fs::create_dir_all(&installed_dir).unwrap();
        let installed = installed_dir.join(&name);
        fs::write(&installed, b"x").unwrap();
        assert_eq!(
            discover_binary_from(None, None, None, Some(local.as_os_str())),
            Some(installed)
        );
        assert_eq!(discover_binary_from(None, None, None, None), None);
    }

    #[test]
    fn parses_line_ranges_and_labels() {
        assert_eq!(parse_line_range("37-50"), Some((37, 50)));
        assert_eq!(parse_line_range("83"), Some((83, 83)));
        assert_eq!(parse_line_range("12-12, 40-42"), Some((12, 12)));
        assert_eq!(parse_line_range("0-1"), None);
        assert_eq!(parse_line_range("9-3"), None);
        assert_eq!(map_label_kind("Function"), Some("function"));
        assert_eq!(map_label_kind("Method"), Some("method"));
        assert_eq!(map_label_kind("Field"), Some("variable"));
        assert_eq!(map_label_kind("Macro"), Some("macro"));
        assert_eq!(map_label_kind("Section"), None);
    }

    #[test]
    fn builds_nesting_depth_parent_and_same_line_siblings() {
        let entries = vec![
            OutlineEntry {
                name: "Widget".into(),
                kind: "class".into(),
                line: 10,
                end_line: 40,
            },
            OutlineEntry {
                name: "width".into(),
                kind: "variable".into(),
                line: 11,
                end_line: 11,
            },
            OutlineEntry {
                name: "height".into(),
                kind: "variable".into(),
                line: 11,
                end_line: 11,
            },
            OutlineEntry {
                name: "draw".into(),
                kind: "method".into(),
                line: 13,
                end_line: 20,
            },
            OutlineEntry {
                name: "helper".into(),
                kind: "function".into(),
                line: 15,
                end_line: 17,
            },
            OutlineEntry {
                name: "close".into(),
                kind: "method".into(),
                line: 22,
                end_line: 30,
            },
            OutlineEntry {
                name: "build".into(),
                kind: "function".into(),
                line: 42,
                end_line: 44,
            },
        ];
        let outline = build_outline(entries, false);
        let shape: Vec<(&str, u32, Option<&str>)> = outline
            .symbols
            .iter()
            .map(|symbol| (symbol.name.as_str(), symbol.depth, symbol.parent.as_deref()))
            .collect();
        assert_eq!(
            shape,
            vec![
                ("Widget", 0, None),
                ("width", 1, Some("Widget")),
                ("height", 1, Some("Widget")),
                ("draw", 1, Some("Widget")),
                ("helper", 2, Some("draw")),
                ("close", 1, Some("Widget")),
                ("build", 0, None),
            ]
        );
    }

    #[test]
    fn filters_locations_to_code_roots_and_skips_tests_and_docs() {
        let sections = vec!["code".to_string(), "src/model.py".to_string()];
        assert!(path_in_roots("code/flash_attn/mha.py", &sections));
        assert!(path_in_roots("src/model.py", &sections));
        assert!(!path_in_roots("theory/notes.py", &sections));
        assert!(!path_in_roots("code2/file.py", &sections));
        assert!(is_test_path("code/tests/test_mha.py"));
        assert!(is_test_path("code/mha_test.py"));
        assert!(is_test_path("frontend/src/a.test.ts"));
        assert!(!is_test_path("code/mha.py"));

        let columns: Vec<String> = ["qn", "label", "file", "lines", "rank"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let row = json!([
            "proj.code.mha.FlashSelfAttention.forward",
            "Method",
            "code/mha.py",
            "83-130",
            -3.5
        ]);
        let mut parsed = location_from_row(&row, &columns, &sections, "graph").unwrap();
        parsed.score = 10.0;
        assert_eq!(parsed.path, "code/mha.py");
        assert_eq!(parsed.symbol, "forward");
        assert_eq!(parsed.kind, "method");
        assert_eq!(parsed.start_line, 83);
        assert_eq!(parsed.end_line, 130);
        assert!(parsed.reason.contains("图检索"));
        let test_row = json!([
            "proj.code.tests.test_mha.forward",
            "Function",
            "code/tests/test_mha.py",
            "1-2",
            -1.0
        ]);
        assert!(location_from_row(&test_row, &columns, &sections, "graph").is_none());
        let doc_row = json!([
            "proj.theory.notes.Section",
            "Section",
            "theory/notes.md",
            "1-2",
            -1.0
        ]);
        assert!(location_from_row(&doc_row, &columns, &sections, "graph").is_none());
    }

    #[test]
    fn merges_duplicate_ranges_and_keeps_better_score() {
        let mut candidates = vec![location("code/a.py", 1, 9, "first", 10.0)];
        merge_location(&mut candidates, location("code/a.py", 1, 9, "first", 5.0));
        let mut duplicate = location("code/a.py", 1, 9, "first", 12.0);
        duplicate.reason = "codebase-memory-mcp · 源码命中 term".into();
        merge_location(&mut candidates, duplicate);
        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].score, 12.0);
        assert!(candidates[0].reason.contains("源码命中 term"));
    }

    #[test]
    fn extracts_preferred_literal_terms() {
        assert_eq!(
            search_terms("p_sample_loop predicts noise with FlashSelfAttention"),
            vec![
                "FlashSelfAttention".to_string(),
                "p_sample_loop".to_string()
            ]
        );
        assert_eq!(
            search_terms("softmax scaling in attention"),
            vec!["attention".to_string(), "softmax".to_string()]
        );
        assert!(search_terms("推导这段原理的公式").is_empty());
        assert_eq!(
            encode_cbm_relative_path("code/100%.py").as_deref(),
            Some("code/100%25.py")
        );
        assert!(encode_cbm_relative_path("code/../secret.py").is_none());
    }

    #[test]
    fn reads_code_roots_from_project_manifest_with_default() {
        let directory = tempfile::tempdir().unwrap();
        fs::write(
            directory.path().join("project.yaml"),
            "schema_version: \"0.1\"\nname: Demo\ncode_roots:\n  - src\n  - model.py\n",
        )
        .unwrap();
        assert_eq!(
            project_code_roots(directory.path()),
            vec!["src".to_string(), "model.py".to_string()]
        );
        let empty = tempfile::tempdir().unwrap();
        assert_eq!(project_code_roots(empty.path()), vec!["code".to_string()]);
    }

    #[test]
    fn normalizes_windows_verbatim_and_trailing_separators() {
        let key = root_key(Path::new(r"\\?\C:\Work\Demo\"));
        let expected = if cfg!(windows) {
            "c:/work/demo"
        } else {
            "C:/Work/Demo"
        };
        assert_eq!(key, expected);
        assert_eq!(repo_path(Path::new(r"\\?\C:\Work\Demo")), "C:/Work/Demo");
        assert!(same_root_text(
            Path::new(r"\\?\C:\Work\Demo"),
            "C:/Work/Demo"
        ));
    }

    #[test]
    fn prepares_indexes_waits_and_maps_outline() {
        let fixture = Fixture::new(json!({
            "indexed_name": "heron-test",
            "stale_paths": ["code/changed.py"],
            "new_paths": ["code/new.py"],
            "excluded_paths": ["code/excluded.py"],
            "missing_paths": ["code/missing.py"],
            "outlines": {
                "code/demo.py": {
                    "cols": ["name", "label", "lines", "qn"],
                    "rows": [
                        ["get_alibi_slopes", "Function", "37-50", "p.code.demo.get_alibi_slopes"],
                        ["FlashSelfAttention", "Class", "53-130", "p.code.demo.FlashSelfAttention"],
                        ["forward", "Method", "83-130", "p.code.demo.FlashSelfAttention.forward"]
                    ],
                    "total": 3
                },
                "code/changed.py": {
                    "cols": ["name", "label", "lines", "qn"],
                    "rows": [["renamed", "Function", "1-2", "p.code.changed.renamed"]],
                    "total": 1
                }
            }
        }));
        let Some(memory) = fixture.memory() else {
            return;
        };
        let status = memory.prepare(Some(&fixture.root));
        assert!(status.available);
        assert!(status.indexing);
        assert!(!status.indexed);
        assert_eq!(status.version.as_deref(), Some("0.0-test"));

        let outline = memory.outline(&fixture.root, "code/demo.py").unwrap();
        assert!(!outline.truncated);
        type OutlineShape<'a> = (&'a str, &'a str, u32, u32, u32, Option<&'a str>);
        let shape: Vec<OutlineShape<'_>> = outline
            .symbols
            .iter()
            .map(|symbol| {
                (
                    symbol.name.as_str(),
                    symbol.kind.as_str(),
                    symbol.line,
                    symbol.end_line,
                    symbol.depth,
                    symbol.parent.as_deref(),
                )
            })
            .collect();
        assert_eq!(
            shape,
            vec![
                ("get_alibi_slopes", "function", 37, 50, 0, None),
                ("FlashSelfAttention", "class", 53, 130, 0, None),
                ("forward", "method", 83, 130, 1, Some("FlashSelfAttention")),
            ]
        );

        let ready = memory.prepare(Some(&fixture.root));
        assert!(ready.indexed);
        assert!(!ready.indexing);
        assert_eq!(ready.project.as_deref(), Some("heron-test"));

        let changed = memory.outline(&fixture.root, "code/changed.py").unwrap();
        assert_eq!(changed.symbols[0].name, "renamed");
        let new_file = memory.outline(&fixture.root, "code/new.py").unwrap();
        assert!(new_file.symbols.is_empty());
        assert!(memory.outline(&fixture.root, "code/excluded.py").is_err());
        assert!(memory.outline(&fixture.root, "code/missing.py").is_err());
        assert!(memory
            .outline(&fixture.root, ".heron-ref/code/a.py")
            .is_err());
        assert!(memory.outline(&fixture.root, "../escape.py").is_err());

        let entries = fixture.entries();
        let async_starts = entries
            .iter()
            .filter(|entry| {
                entry["event"] == "tool"
                    && entry["name"] == "index_repository"
                    && entry["args"].get("async") == Some(&Value::Bool(true))
            })
            .count();
        // prepare once, then one refresh for the changed file and one for the
        // new file; excluded and missing files never start an index.
        assert_eq!(async_starts, 3);
        let coverage_calls = entries
            .iter()
            .filter(|entry| entry["event"] == "tool" && entry["name"] == "check_index_coverage")
            .count();
        assert!(coverage_calls >= 5);

        memory.stop();
        drop(memory);
        // Keep the temp directory alive until here; the child held it as cwd.
        let _ = &fixture.directory;
    }

    #[test]
    fn reuses_existing_index_from_list_projects() {
        let fixture = Fixture::new(json!({
            "existing_project": "existing-index",
            "outlines": {
                "code/a.py": {
                    "cols": ["name", "label", "lines", "qn"],
                    "rows": [["run", "Function", "1-2", "p.code.a.run"]],
                    "total": 1
                }
            }
        }));
        let Some(memory) = fixture.memory() else {
            return;
        };
        let outline = memory.outline(&fixture.root, "code/a.py").unwrap();
        assert_eq!(outline.symbols[0].name, "run");
        let entries = fixture.entries();
        assert!(!entries.iter().any(|entry| {
            entry["event"] == "tool"
                && entry["name"] == "index_repository"
                && entry["args"].get("status") != Some(&Value::Bool(true))
        }));
        let outline_call = entries
            .iter()
            .find(|entry| entry["event"] == "tool" && entry["name"] == "get_file_outline")
            .unwrap();
        assert_eq!(outline_call["args"]["project"], "existing-index");
    }

    #[test]
    fn locate_merges_graph_and_text_matches_within_code_roots() {
        let fixture = Fixture::new(json!({
            "existing_project": "existing-index",
            "graph": {
                "cols": ["qn", "label", "file", "lines", "rank"],
                "rows": [
                    ["p.code.mha.FlashSelfAttention.forward", "Method", "code/mha.py", "83-130", -16.8],
                    ["p.theory.notes.Section", "Section", "theory/notes.md", "1-2", -15.0],
                    ["p.code.tests.test_mha.forward", "Function", "code/tests/test_mha.py", "1-2", -14.0],
                    ["p.code.other.Softmax.scale", "Function", "code/other.py", "7-9", -13.0]
                ]
            },
            "code": {
                "softmax": {
                    "cols": ["qn", "label", "file", "lines", "matches"],
                    "rows": [
                        ["p.code.mha.FlashSelfAttention.forward", "Method", "code/mha.py", "83-130", [90]],
                        ["p.code.other.new_helper", "Function", "code/other.py", "20-30", [25]]
                    ]
                },
                "scaling": {
                    "cols": ["qn", "label", "file", "lines", "matches"],
                    "rows": [["p.code.other.new_helper", "Function", "code/other.py", "20-30", [26]]]
                }
            }
        }));
        let Some(memory) = fixture.memory() else {
            return;
        };
        let locations = memory
            .locate(
                &fixture.root,
                "softmax scaling in FlashSelfAttention",
                Some(5),
            )
            .unwrap();
        let shape: Vec<(&str, &str, u32, u32)> = locations
            .iter()
            .map(|item| {
                (
                    item.path.as_str(),
                    item.symbol.as_str(),
                    item.start_line,
                    item.end_line,
                )
            })
            .collect();
        assert_eq!(
            shape,
            vec![
                ("code/mha.py", "forward", 83, 130),
                ("code/other.py", "scale", 7, 9),
                ("code/other.py", "new_helper", 20, 30),
            ]
        );
        assert!(locations[0].reason.contains("图检索"));
        assert!(locations[0].reason.contains("源码命中"));
        assert!(locations
            .iter()
            .all(|item| !item.path.starts_with("theory/")));
        assert!(locations.iter().all(|item| !item.path.contains("tests/")));
    }

    #[test]
    fn reports_tool_errors_without_killing_session_and_cleans_up_child() {
        let fixture = Fixture::new(json!({
            "existing_project": "existing-index",
            "outline_error": "code/broken.py",
            "fail_graph": true,
            "fail_code": true
        }));
        let Some(memory) = fixture.memory() else {
            return;
        };
        let error = memory.outline(&fixture.root, "code/broken.py").unwrap_err();
        assert!(error.contains("outline failed"), "{error}");
        // The same session is still usable after a tool-level error.
        assert!(memory.locate(&fixture.root, "softmax", Some(3)).is_err());
        assert!(memory.outline(&fixture.root, "code/a.py").is_ok());

        memory.stop();
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            if fixture
                .entries()
                .iter()
                .any(|entry| entry["event"] == "exit")
            {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "the helper process did not exit after stop"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        // A later call starts a fresh session.
        let starts_before = fixture
            .entries()
            .iter()
            .filter(|entry| entry["event"] == "start")
            .count();
        assert!(memory.outline(&fixture.root, "code/a.py").is_ok());
        let starts_after = fixture
            .entries()
            .iter()
            .filter(|entry| entry["event"] == "start")
            .count();
        assert!(starts_after > starts_before);
        drop(memory);
    }

    #[test]
    fn stop_cancels_inflight_request_without_reopening_session() {
        let fixture = Fixture::new(json!({
            "existing_project": "existing-index",
            "search_graph_delay_ms": 5000
        }));
        let Some(memory) = fixture.memory() else {
            return;
        };
        let memory = std::sync::Arc::new(memory);
        let root = fixture.root.clone();
        let worker = std::sync::Arc::clone(&memory);
        let handle = std::thread::spawn(move || worker.locate(&root, "softmax", Some(3)));
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            if fixture
                .entries()
                .iter()
                .any(|entry| entry["event"] == "tool" && entry["name"] == "search_graph")
            {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "the delayed search request did not start"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        let stopped = Instant::now();
        memory.stop();
        assert!(
            stopped.elapsed() < Duration::from_secs(1),
            "stop blocked for {:?}",
            stopped.elapsed()
        );
        let error = handle
            .join()
            .expect("request thread should finish")
            .expect_err("stop should cancel the in-flight request");
        assert!(error.contains("已取消"), "{error}");
        std::thread::sleep(Duration::from_millis(100));
        let entries = fixture.entries();
        assert_eq!(
            entries
                .iter()
                .filter(|entry| entry["event"] == "start")
                .count(),
            1,
            "the cancelled request must not respawn the MCP child"
        );
        assert!(entries.iter().any(|entry| entry["event"] == "exit"));
        assert!(!entries
            .iter()
            .any(|entry| { entry["event"] == "tool" && entry["name"] == "search_code" }));
    }

    #[test]
    fn stop_during_initialization_releases_prepare_promptly() {
        let fixture = Fixture::new(json!({
            "existing_project": "existing-index",
            "initialize_delay_ms": 5000
        }));
        let Some(memory) = fixture.memory() else {
            return;
        };
        let memory = std::sync::Arc::new(memory);
        let root = fixture.root.clone();
        let worker = std::sync::Arc::clone(&memory);
        let handle = std::thread::spawn(move || worker.prepare(Some(&root)));
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            if fixture
                .entries()
                .iter()
                .any(|entry| entry["event"] == "initialize")
            {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "the delayed initialize request did not start"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        let stopped = Instant::now();
        memory.stop();
        assert!(
            stopped.elapsed() < Duration::from_secs(1),
            "stop blocked for {:?}",
            stopped.elapsed()
        );
        let status = handle.join().expect("prepare thread should finish");
        assert!(status.available);
        assert!(status.error.as_deref().unwrap_or("").contains("已取消"));
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            let entries = fixture.entries();
            if entries.iter().any(|entry| entry["event"] == "exit") {
                assert_eq!(
                    entries
                        .iter()
                        .filter(|entry| entry["event"] == "start")
                        .count(),
                    1,
                    "cancelled initialization must not respawn the MCP child"
                );
                break;
            }
            assert!(
                Instant::now() < deadline,
                "the helper process did not exit after cancellation"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn missing_binary_reports_unavailable_and_does_not_spawn() {
        let directory = tempfile::tempdir().unwrap();
        let memory = CodeMemory::with_launch(
            directory.path().join("does-not-exist"),
            Vec::new(),
            Vec::new(),
        );
        let status = memory.prepare(Some(directory.path()));
        assert!(!status.available);
        assert!(!status.indexed);
        assert!(status.error.as_deref().unwrap_or("").contains("未找到"));
        assert!(memory
            .outline(directory.path(), "code/a.py")
            .unwrap_err()
            .contains("未找到 codebase-memory-mcp"));
        assert!(memory.locate(directory.path(), "softmax", None).is_err());
    }

    #[test]
    fn rejects_invalid_queries_and_paths_without_network() {
        let fixture = Fixture::new(json!({"existing_project": "existing-index"}));
        let Some(memory) = fixture.memory() else {
            return;
        };
        assert!(memory
            .locate(&fixture.root, "   ", Some(5))
            .unwrap()
            .is_empty());
        assert!(memory.outline(&fixture.root, "").is_err());
        assert!(memory.outline(&fixture.root, "/absolute.py").is_err());
        assert!(memory.outline(&fixture.root, "code/../up.py").is_err());
        assert!(memory.outline(&fixture.root, "code/%2e%2e/up.py").is_err());
        assert!(memory.outline(&fixture.root, "code\\a.py").is_err());
        assert!(memory.outline(&fixture.root, ".git/config").is_err());
        // Keep the fixture's temp directory alive until the session stops.
        memory.stop();
        drop(memory);
        let _ = &fixture.directory;
    }

    #[test]
    fn stop_is_idempotent_and_drops_project_cache() {
        let fixture = Fixture::new(json!({"existing_project": "existing-index"}));
        let Some(memory) = fixture.memory() else {
            return;
        };
        assert!(memory.outline(&fixture.root, "code/a.py").is_ok());
        memory.stop();
        memory.stop();
        assert!(memory.cached_project_name(&fixture.root).is_none());
        assert!(memory.outline(&fixture.root, "code/a.py").is_ok());
        memory.stop();
        drop(memory);
        let _ = &fixture.directory;
    }

    #[test]
    fn refresh_starts_async_reindex_for_existing_project() {
        let fixture = Fixture::new(json!({"existing_project": "existing-index"}));
        let Some(memory) = fixture.memory() else {
            return;
        };
        let status = memory.refresh(&fixture.root);
        assert!(status.available);
        assert!(status.indexing);
        assert_eq!(status.project.as_deref(), Some("existing-index"));
        let entries = fixture.entries();
        assert!(entries.iter().any(|entry| {
            entry["event"] == "tool"
                && entry["name"] == "index_repository"
                && entry["args"]["async"] == Value::Bool(true)
                && entry["args"]["name"] == "existing-index"
        }));
        memory.stop();
        drop(memory);
        let _ = &fixture.directory;
    }

    #[test]
    fn discovers_binary_from_path_before_user_locations() {
        let directory = tempfile::tempdir().unwrap();
        let name = format!("{BINARY_STEM}{}", std::env::consts::EXE_SUFFIX);
        let home = directory.path().join("home");
        let home_bin = home.join(".local").join("bin").join(&name);
        fs::create_dir_all(home_bin.parent().unwrap()).unwrap();
        fs::write(&home_bin, b"home").unwrap();
        let path_dir = directory.path().join("path-bin");
        fs::create_dir_all(&path_dir).unwrap();
        let path_bin = path_dir.join(&name);
        fs::write(&path_bin, b"path").unwrap();
        let path_var = std::env::join_paths([path_dir.as_os_str()]).unwrap();
        assert_eq!(
            discover_binary_from(
                None,
                Some(path_var.as_os_str()),
                Some(home.as_os_str()),
                None
            ),
            Some(path_bin)
        );
        let override_bin = directory.path().join("override-bin");
        fs::write(&override_bin, b"override").unwrap();
        assert_eq!(
            discover_binary_from(
                Some(override_bin.as_os_str()),
                Some(path_var.as_os_str()),
                Some(home.as_os_str()),
                None
            ),
            Some(override_bin)
        );
    }

    #[test]
    fn forwards_cache_environment_to_cbm_cache_dir() {
        let fixture = Fixture::new(json!({"existing_project": "existing-index"}));
        let cache = fixture.directory.path().join("cbm-cache");
        let cache_text = cache.display().to_string();
        let Some(memory) = fixture.memory_with_env(&[(CACHE_ENV, cache_text.as_str())]) else {
            return;
        };
        let status = memory.prepare(Some(&fixture.root));
        assert!(status.available);
        let entries = fixture.entries();
        let start = entries
            .iter()
            .find(|entry| entry["event"] == "start")
            .unwrap();
        assert_eq!(start["cache"], json!(cache_text));
        if std::env::var_os("CBM_RUNTIME_DIR").is_none() {
            assert_eq!(start["runtime"], json!(cache_text));
        }
        memory.stop();
        drop(memory);
        let _ = &fixture.directory;
    }

    #[test]
    fn isolated_cache_respects_an_explicit_runtime_directory() {
        let fixture = Fixture::new(json!({"existing_project": "existing-index"}));
        let cache = fixture.directory.path().join("cache").display().to_string();
        let runtime = fixture
            .directory
            .path()
            .join("runtime")
            .display()
            .to_string();
        let Some(memory) =
            fixture.memory_with_env(&[(CACHE_ENV, &cache), ("CBM_RUNTIME_DIR", &runtime)])
        else {
            return;
        };
        assert!(memory.prepare(Some(&fixture.root)).available);
        memory.stop();
        let entries = fixture.entries();
        let start = entries
            .iter()
            .find(|entry| entry["event"] == "start")
            .unwrap();
        assert_eq!(start["cache"], json!(cache));
        assert_eq!(start["runtime"], json!(runtime));
    }

    #[test]
    fn reports_index_failure_in_prepare_status() {
        let fixture = Fixture::new(json!({"index_failure": "disk full"}));
        let Some(memory) = fixture.memory() else {
            return;
        };
        let status = memory.prepare(Some(&fixture.root));
        assert!(status.available);
        assert!(!status.indexed);
        assert!(!status.indexing);
        assert!(
            status.error.as_deref().unwrap_or("").contains("disk full"),
            "{status:?}"
        );
        memory.stop();
        drop(memory);
        let _ = &fixture.directory;
    }

    #[test]
    fn recovers_after_broken_transport_message() {
        let fixture = Fixture::new(json!({
            "existing_project": "existing-index",
            "bad_json_once": true,
            "outlines": {
                "code/a.py": {
                    "cols": ["name", "label", "lines", "qn"],
                    "rows": [["run", "Function", "1-2", "p.code.a.run"]],
                    "total": 1
                }
            }
        }));
        let Some(memory) = fixture.memory() else {
            return;
        };
        let error = memory.outline(&fixture.root, "code/a.py").unwrap_err();
        assert!(error.contains("无法解析"), "{error}");
        let outline = memory.outline(&fixture.root, "code/a.py").unwrap();
        assert_eq!(outline.symbols.len(), 1);
        assert_eq!(outline.symbols[0].name, "run");
        let starts = fixture
            .entries()
            .iter()
            .filter(|entry| entry["event"] == "start")
            .count();
        assert_eq!(starts, 2);
        memory.stop();
        drop(memory);
        let _ = &fixture.directory;
    }

    #[test]
    fn retries_once_when_indexed_project_disappears() {
        let fixture = Fixture::new(json!({
            "existing_project": "existing-index",
            "reject_once": true,
            "outlines": {
                "code/a.py": {
                    "cols": ["name", "label", "lines", "qn"],
                    "rows": [["run", "Function", "1-2", "p.code.a.run"]],
                    "total": 1
                }
            }
        }));
        let Some(memory) = fixture.memory() else {
            return;
        };
        let outline = memory.outline(&fixture.root, "code/a.py").unwrap();
        assert_eq!(outline.symbols[0].name, "run");
        let entries = fixture.entries();
        assert_eq!(
            entries
                .iter()
                .filter(|entry| entry["event"] == "start")
                .count(),
            2
        );
        assert_eq!(
            entries
                .iter()
                .filter(|entry| { entry["event"] == "tool" && entry["name"] == "get_file_outline" })
                .count(),
            2
        );
        memory.stop();
        drop(memory);
        let _ = &fixture.directory;
    }

    #[test]
    fn ignores_reported_projects_with_a_different_root() {
        let fixture = Fixture::new(json!({
            "existing_project": "existing-index",
            "reported_root": "/some/other/project",
            "outlines": {
                "code/a.py": {
                    "cols": ["name", "label", "lines", "qn"],
                    "rows": [["run", "Function", "1-2", "p.code.a.run"]],
                    "total": 1
                }
            }
        }));
        let Some(memory) = fixture.memory() else {
            return;
        };
        let expected = deterministic_name(&fixture.root);
        assert_ne!(expected, "existing-index");
        let outline = memory.outline(&fixture.root, "code/a.py").unwrap();
        assert_eq!(outline.symbols[0].name, "run");
        let entries = fixture.entries();
        assert!(entries.iter().any(|entry| {
            entry["event"] == "tool"
                && entry["name"] == "index_repository"
                && entry["args"]["async"] == Value::Bool(true)
                && entry["args"]["name"] == expected.as_str()
        }));
        let outline_call = entries
            .iter()
            .find(|entry| entry["event"] == "tool" && entry["name"] == "get_file_outline")
            .unwrap();
        assert_eq!(outline_call["args"]["project"], json!(expected));
        memory.stop();
        drop(memory);
        let _ = &fixture.directory;
    }

    #[test]
    fn paginates_outline_and_caps_results_at_3000_symbols() {
        let rows: Vec<Value> = (1..=3005)
            .map(|index| {
                json!([
                    format!("sym_{index}"),
                    "Function",
                    (index * 2).to_string(),
                    format!("p.code.big.sym_{index}")
                ])
            })
            .collect();
        let fixture = Fixture::new(json!({
            "existing_project": "existing-index",
            "outlines": {
                "code/big.py": {
                    "cols": ["name", "label", "lines", "qn"],
                    "rows": rows,
                    "total": 3005
                }
            }
        }));
        let Some(memory) = fixture.memory() else {
            return;
        };
        let outline = memory.outline(&fixture.root, "code/big.py").unwrap();
        assert_eq!(outline.symbols.len(), MAX_OUTLINE_SYMBOLS);
        assert!(outline.truncated);
        assert_eq!(outline.symbols[0].name, "sym_1");
        assert_eq!(outline.symbols[0].line, 2);
        assert_eq!(
            outline.symbols[MAX_OUTLINE_SYMBOLS - 1].name,
            format!("sym_{MAX_OUTLINE_SYMBOLS}")
        );
        let offsets: Vec<u64> = fixture
            .entries()
            .iter()
            .filter(|entry| entry["event"] == "tool" && entry["name"] == "get_file_outline")
            .filter_map(|entry| entry["args"]["offset"].as_u64())
            .collect();
        assert_eq!(offsets.first(), Some(&0));
        assert_eq!(offsets.last(), Some(&2800));
        assert_eq!(offsets.len(), 15);
        memory.stop();
        drop(memory);
        let _ = &fixture.directory;
    }

    #[test]
    fn clamps_location_limit_and_orders_graph_matches() {
        let rows: Vec<Value> = (0..10)
            .map(|index| {
                json!([
                    format!("p.code.file{index}.run"),
                    "Function",
                    format!("code/file{index}.py"),
                    "1-2",
                    -index
                ])
            })
            .collect();
        let fixture = Fixture::new(json!({
            "existing_project": "existing-index",
            "graph": {
                "cols": ["qn", "label", "file", "lines", "rank"],
                "rows": rows
            }
        }));
        let Some(memory) = fixture.memory() else {
            return;
        };
        let one = memory
            .locate(&fixture.root, "softmax scaling", Some(0))
            .unwrap();
        assert_eq!(one.len(), 1);
        assert_eq!(one[0].path, "code/file0.py");
        let eight = memory
            .locate(&fixture.root, "softmax scaling", Some(99))
            .unwrap();
        assert_eq!(eight.len(), MAX_LOCATIONS);
        let paths: Vec<&str> = eight.iter().map(|item| item.path.as_str()).collect();
        assert_eq!(paths[0], "code/file0.py");
        assert_eq!(paths[7], "code/file7.py");
        memory.stop();
        drop(memory);
        let _ = &fixture.directory;
    }

    fn run_reader_script(script: &str) -> Option<ServerEvent> {
        let node = node_binary()?;
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("reader.cjs");
        fs::write(&path, script).unwrap();
        let mut child = Command::new(&node)
            .arg(&path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let stdout = child.stdout.take().unwrap();
        let (sender, receiver) = mpsc::channel();
        reader_loop(stdout, sender);
        let event = receiver
            .recv_timeout(Duration::from_secs(10))
            .expect("reader event");
        let _ = heron_process::wait_with_timeout(&mut child, Duration::from_secs(3));
        Some(event)
    }

    #[test]
    fn reader_rejects_invalid_utf8_and_malformed_json() {
        let Some(ServerEvent::Broken(utf8)) =
            run_reader_script("process.stdout.write(Buffer.from([0xff, 0xfe, 0x0a]));")
        else {
            return;
        };
        assert!(utf8.contains("无效 UTF-8"), "{utf8}");
        let Some(ServerEvent::Broken(json)) =
            run_reader_script("process.stdout.write('not-json\\n');")
        else {
            panic!("malformed JSON should produce a broken-reader event");
        };
        assert!(json.contains("无法解析"), "{json}");
    }

    #[test]
    fn reader_rejects_messages_over_eight_megabytes() {
        let script = format!(
            "process.stdout.write(Buffer.alloc({}, 0x61));",
            MAX_MESSAGE_BYTES + 16
        );
        let Some(ServerEvent::Broken(message)) = run_reader_script(&script) else {
            return;
        };
        assert!(message.contains("8 MiB"), "{message}");
    }

    fn session_for_script(script: &str) -> Option<(Session, tempfile::TempDir)> {
        let node = node_binary()?;
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().join("project");
        fs::create_dir_all(&root).unwrap();
        let path = directory.path().join("session.cjs");
        fs::write(&path, script).unwrap();
        let mut child = Command::new(&node)
            .arg(&path)
            .current_dir(&root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || reader_loop(stdout, sender));
        let control = Arc::new(SessionControl {
            child: Arc::new(Mutex::new(child)),
            stdin: Arc::new(Mutex::new(Some(stdin))),
        });
        Some((
            Session {
                root,
                control,
                active: None,
                rx: receiver,
                next_id: 1,
                version: None,
            },
            directory,
        ))
    }

    #[test]
    fn request_times_out_waiting_for_matching_response() {
        let Some((mut session, _directory)) = session_for_script(
            "process.stdin.setEncoding('utf8'); process.stdin.on('data', () => {});",
        ) else {
            return;
        };
        let started = Instant::now();
        let error = session
            .request("tools/call", json!({}), Duration::from_millis(200))
            .unwrap_err();
        assert!(matches!(
            error,
            RpcError::Transport(ref message) if message.contains("超时")
        ));
        assert!(started.elapsed() < Duration::from_secs(3));
        drop(session);
    }

    #[test]
    fn request_ignores_notifications_and_unrelated_ids() {
        let Some((mut session, _directory)) = session_for_script(
            r#"let buffer = "";
process.stdin.setEncoding("utf8");
process.stdin.on("data", (chunk) => {
  buffer += chunk;
  const index = buffer.indexOf("\n");
  if (index < 0) return;
  const message = JSON.parse(buffer.slice(0, index));
  process.stdout.write(JSON.stringify({ jsonrpc: "2.0", method: "notifications/progress", params: { progress: 1 } }) + "\n");
  process.stdout.write(JSON.stringify({ jsonrpc: "2.0", id: message.id + 100, result: { wrong: true } }) + "\n");
  process.stdout.write(JSON.stringify({ jsonrpc: "2.0", id: message.id, result: { ok: true, value: 42 } }) + "\n");
});"#,
        ) else {
            return;
        };
        let result = session
            .request("tools/call", json!({}), Duration::from_secs(3))
            .unwrap();
        assert_eq!(result, json!({"ok": true, "value": 42}));
        drop(session);
    }
}
