use super::binary::*;
use super::paths::*;
use super::protocol::*;
use super::session::*;
use super::*;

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

    pub(super) fn lock(&self) -> Result<std::sync::MutexGuard<'_, Inner>, String> {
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

    pub(super) fn token(&self) -> u64 {
        self.generation.load(Ordering::SeqCst)
    }

    pub(super) fn ensure_token(&self, token: u64) -> Result<(), String> {
        if token == self.generation.load(Ordering::SeqCst) {
            Ok(())
        } else {
            Err("codebase-memory-mcp 请求已取消".to_string())
        }
    }

    pub(super) fn reset_session(&self) {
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

    pub(super) fn close_active_session(&self) {
        let active = match self.active.lock() {
            Ok(mut slot) => slot.take(),
            Err(poisoned) => poisoned.into_inner().take(),
        };
        if let Some(control) = active {
            close_control(&control);
        }
    }

    pub(super) fn binary(&self) -> Option<PathBuf> {
        match &self.launch {
            Some(launch) => launch.program.is_file().then(|| launch.program.clone()),
            None => discover_binary(),
        }
    }

    pub(super) fn spawn_session(&self, root: &Path, token: u64) -> Result<Session, String> {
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

    pub(super) fn ensure_session<'a>(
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

    pub(super) fn session_version(
        &self,
        root: &Path,
        token: u64,
    ) -> Result<Option<String>, String> {
        let mut inner = self.lock()?;
        let session = self.ensure_session(&mut inner, root, token)?;
        Ok(session.version.clone())
    }

    pub(super) fn call_tool(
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

    pub(super) fn cached_project_name(&self, root: &Path) -> Option<String> {
        let key = root_key(root);
        self.inner
            .lock()
            .ok()
            .and_then(|inner| inner.project_names.get(&key).cloned())
    }

    pub(super) fn remember_project(&self, root: &Path, name: &str) {
        if let Ok(mut inner) = self.inner.lock() {
            inner.project_names.insert(root_key(root), name.to_string());
        }
    }

    pub(super) fn forget_project(&self, root: &Path) {
        if let Ok(mut inner) = self.inner.lock() {
            inner.project_names.remove(&root_key(root));
        }
    }

    pub(super) fn find_indexed_project(
        &self,
        root: &Path,
        token: u64,
    ) -> Result<Option<String>, String> {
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

    pub(super) fn start_index(&self, root: &Path, name: &str, token: u64) -> Result<(), String> {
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

    pub(super) fn wait_for_index(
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

    pub(super) fn project_name(&self, root: &Path, token: u64) -> Result<String, String> {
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

    pub(super) fn outline_once(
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

    pub(super) fn file_freshness(
        &self,
        root: &Path,
        project: &str,
        file: &str,
        token: u64,
    ) -> Freshness {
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
