//! `mcp.rs` 拆出的状态类型部分。

use super::*;
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct McpPeerView {
    pub(crate) fingerprint: String,
    pub(crate) project: String,
    pub(crate) session: String,
    pub(crate) persistent: bool,
    pub(crate) label: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct McpRequestView {
    pub(crate) id: String,
    pub(crate) text: String,
    pub(crate) method: String,
    pub(crate) region_id: Option<String>,
    pub(crate) include_selected: bool,
    pub(crate) intent: Option<heron_mcp::Intent>,
    pub(crate) expires: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct McpMaterialView {
    pub(crate) id: String,
    pub(crate) title: String,
    pub(crate) text: String,
    pub(crate) source: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct McpChoicesView {
    pub(crate) dictionary: bool,
    pub(crate) rows: Vec<McpMaterialView>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct McpGrantView {
    pub(crate) label: String,
    pub(crate) count: usize,
    pub(crate) expires: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct McpAuditView {
    pub(crate) client: String,
    pub(crate) time: u64,
    pub(crate) tool: String,
    pub(crate) paths: Vec<String>,
}

pub(crate) struct SelectionPreview {
    pub(crate) snapshot: Option<CurrentSelectionSnapshot>,
    pub(crate) encoded: Result<(String, String), String>,
    /// A paper box or code selection is still growing under the pointer.
    pub(crate) dragging: bool,
}

#[derive(Default)]
pub(crate) struct McpUiState {
    pub(crate) open: bool,
    pub(crate) task: Option<ask::TaskState>,
    pub(crate) receipt: String,
    pub(crate) checked_receipt: String,
    pub(crate) name: String,
    pub(crate) busy: bool,
    pub(crate) checked: Option<McpPeerView>,
    pub(crate) connected: Option<McpPeerView>,
    pub(crate) request: Option<McpRequestView>,
    pub(crate) choices: Option<McpChoicesView>,
    pub(crate) selected: HashSet<String>,
    pub(crate) grant: Option<McpGrantView>,
    pub(crate) selection: Option<SelectionPreview>,
    pub(crate) audit: Vec<McpAuditView>,
    pub(crate) audit_open: bool,
    pub(crate) scroll: gpui::ScrollHandle,
    pub(crate) field: McpFieldState,
    pub(crate) heartbeat: u64,
    pub(crate) last_sequence: u64,
    pub(crate) last_audit_seq: u64,
    pub(crate) status: Option<String>,
    pub(crate) error: Option<String>,
    pub(crate) operation: u64,
    pub(crate) runtime_token: u64,
    pub(crate) worker: Option<McpWorker>,
}

impl McpUiState {
    pub(crate) fn waiting_for_review(&self) -> bool {
        self.request.as_ref().is_some_and(|r| r.expires > now_ms())
            || self.task.as_ref().is_some_and(|t| t.answer.is_some())
    }

    pub(crate) fn status_summary(&self) -> (&'static str, u32) {
        if self.connected.is_some() {
            if self
                .request
                .as_ref()
                .is_some_and(|request| request.expires > now_ms())
            {
                ("待确认", tokens::WARN)
            } else if self.task.as_ref().is_some_and(|t| t.answer.is_some()) {
                ("待核对", tokens::ACCENT)
            } else if let Some(task) = self.task.as_ref() {
                if task.expired() {
                    ("任务已过期", tokens::WARN)
                } else if task.reading {
                    ("等待回复", tokens::ACCENT)
                } else {
                    ("等待领取", tokens::MUTED)
                }
            } else if self.heartbeat > 0 {
                ("已连接", tokens::OK)
            } else {
                ("连接中", tokens::MUTED)
            }
        } else if self.checked.is_some() {
            ("待确认指纹", tokens::WARN)
        } else {
            ("未连接", tokens::MUTED)
        }
    }

    pub(crate) fn selected_count(&self) -> usize {
        let Some(choices) = &self.choices else {
            return 0;
        };
        choices
            .rows
            .iter()
            .filter(|row| self.selected.contains(&row.id))
            .count()
    }

    #[allow(dead_code)]
    pub(crate) fn has_worker(&self) -> bool {
        self.worker.is_some()
    }
}

pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

pub(crate) fn method_label(method: &str) -> &'static str {
    match method {
        "keyword" => "关键词检索",
        "related" => "关联检索",
        "semantic" => "语义检索",
        "current_selection" => "当前框选读取",
        _ => "资料检索",
    }
}

pub(crate) fn format_remaining(expires: u64) -> String {
    let now = now_ms();
    if expires <= now {
        return "已过期".to_string();
    }
    let seconds = (expires - now).div_ceil(1000);
    if seconds < 60 {
        format!("{seconds} 秒内有效")
    } else {
        format!("{} 分钟内有效", seconds / 60)
    }
}

pub(crate) fn format_age(time: u64) -> String {
    let now = now_ms();
    let seconds = now.saturating_sub(time) / 1000;
    if seconds < 5 {
        "刚刚".to_string()
    } else if seconds < 60 {
        format!("{seconds} 秒前")
    } else if seconds < 3600 {
        format!("{} 分钟前", seconds / 60)
    } else {
        format!("{} 小时前", seconds / 3600)
    }
}


pub(crate) fn mcp_section(selector: &'static str) -> gpui::Div {
    div()
        .debug_selector(move || selector.to_string())
        .w_full()
        .min_w(px(0.))
        .flex_none()
        .py_3()
        .flex()
        .flex_col()
        .gap_2()
        .border_t_1()
        .border_color(rgba(tokens::BORDER_RGBA))
}

pub(crate) fn compact_identifier(value: &str) -> String {
    let count = value.chars().count();
    if count <= 25 {
        return value.to_owned();
    }
    format!(
        "{}…{}",
        value.chars().take(12).collect::<String>(),
        value.chars().skip(count - 12).collect::<String>()
    )
}

pub(crate) fn mcp_error_message(error: &str) -> String {
    let lower = error.to_ascii_lowercase();
    if lower.contains("pairing receipt")
        || lower.contains("signing key")
        || lower.contains("another project")
        || lower.contains("signed offer")
        || lower.contains("channel")
    {
        "配对凭据无效、已过期或不属于当前项目。请重新运行 heron_pair_desktop。".to_string()
    } else if lower.contains("not established yet") {
        "客户端尚未确认连接，请稍后重试。".to_string()
    } else if lower.contains("no active mcp request") || lower.contains("no active desktop task") {
        "资料请求已处理或已过期，请等待客户端重新发起。".to_string()
    } else if lower.contains("invalid or expired desktop task") {
        "任务内容过长或已失效。".to_string()
    } else if lower.contains("a desktop task is already active") {
        "当前已有一个任务在等待客户端处理。".to_string()
    } else {
        format!("MCP 操作失败：{error}")
    }
}
