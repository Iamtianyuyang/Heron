use super::*;

pub(super) enum ServerEvent {
    Message(Value),
    Broken(String),
}

#[derive(Debug)]
pub(super) enum RpcError {
    Transport(String),
    Rpc(String),
}

pub(super) struct Session {
    pub(super) root: PathBuf,
    pub(super) control: Arc<SessionControl>,
    pub(super) active: Option<ActiveControl>,
    pub(super) rx: Receiver<ServerEvent>,
    pub(super) next_id: u64,
    pub(super) version: Option<String>,
}

pub(super) struct SessionControl {
    pub(super) child: Arc<Mutex<Child>>,
    pub(super) stdin: Arc<Mutex<Option<ChildStdin>>>,
}

pub(super) type ActiveControl = Arc<Mutex<Option<Arc<SessionControl>>>>;

pub(super) fn close_control(control: &SessionControl) {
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

pub(super) fn clear_active(active: &ActiveControl, control: &Arc<SessionControl>) {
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
    pub(super) fn write_message(&mut self, message: &Value) -> Result<(), RpcError> {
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

    pub(super) fn request(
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

    pub(super) fn initialize(&mut self) -> Result<(), String> {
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
