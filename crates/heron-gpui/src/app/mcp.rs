use std::collections::{HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use gpui::{div, prelude::*, px, rgb, AnyElement, Context, FontWeight, IntoElement};
use heron_domain::links::{Region, Review};
use heron_mcp::desktop::{inspect_pairing, DesktopChannel, DesktopMaterial, DesktopSnapshot};

use super::agent::{agent_button, AgentButtonKind, AgentField};
use super::{
    HeronApp, ACCENT, ACCENT_SOFT, BORDER, ERROR, FAINT, MUTED, OK, PANEL, SIDEBAR, TEXT, WARN,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct McpPeerView {
    pub(super) fingerprint: String,
    pub(super) project: String,
    pub(super) session: String,
    pub(super) persistent: bool,
    pub(super) label: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct McpRequestView {
    pub(super) id: String,
    pub(super) text: String,
    pub(super) method: String,
    pub(super) region_id: Option<String>,
    pub(super) expires: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct McpMaterialView {
    pub(super) id: String,
    pub(super) title: String,
    pub(super) text: String,
    pub(super) source: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct McpChoicesView {
    pub(super) dictionary: bool,
    pub(super) rows: Vec<McpMaterialView>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct McpGrantView {
    pub(super) label: String,
    pub(super) count: usize,
    pub(super) expires: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct McpAuditView {
    pub(super) client: String,
    pub(super) time: u64,
    pub(super) tool: String,
    pub(super) paths: Vec<String>,
}

enum McpCommand {
    Share {
        request_id: String,
        rows: Vec<DesktopMaterial>,
        message: String,
    },
    Decline {
        request_id: String,
    },
    Disconnect,
    Shutdown,
}

enum McpEvent {
    Snapshot {
        runtime: u64,
        snapshot: DesktopSnapshot,
    },
    Sent {
        runtime: u64,
        request_id: Option<String>,
        message: String,
    },
    OperationError {
        runtime: u64,
        message: String,
    },
    Disconnected {
        runtime: u64,
        message: String,
    },
    Failed {
        runtime: u64,
        message: String,
    },
}

struct McpWorker {
    commands: Sender<McpCommand>,
    events: Arc<Mutex<VecDeque<McpEvent>>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl McpWorker {
    fn stop(mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = self.commands.send(McpCommand::Shutdown);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

pub(super) struct McpUiState {
    pub(super) open: bool,
    pub(super) receipt: String,
    checked_receipt: String,
    pub(super) name: String,
    pub(super) busy: bool,
    pub(super) checked: Option<McpPeerView>,
    pub(super) connected: Option<McpPeerView>,
    pub(super) request: Option<McpRequestView>,
    pub(super) choices: Option<McpChoicesView>,
    pub(super) selected: HashSet<String>,
    pub(super) grant: Option<McpGrantView>,
    pub(super) audit: Vec<McpAuditView>,
    pub(super) heartbeat: u64,
    pub(super) last_sequence: u64,
    last_audit_seq: u64,
    pub(super) status: Option<String>,
    pub(super) error: Option<String>,
    operation: u64,
    runtime_token: u64,
    worker: Option<McpWorker>,
}

impl Default for McpUiState {
    fn default() -> Self {
        Self {
            open: false,
            receipt: String::new(),
            checked_receipt: String::new(),
            name: String::new(),
            busy: false,
            checked: None,
            connected: None,
            request: None,
            choices: None,
            selected: HashSet::new(),
            grant: None,
            audit: Vec::new(),
            heartbeat: 0,
            last_sequence: 0,
            last_audit_seq: 0,
            status: None,
            error: None,
            operation: 0,
            runtime_token: 0,
            worker: None,
        }
    }
}

impl McpUiState {
    pub(super) fn status_summary(&self) -> (&'static str, u32) {
        if self.connected.is_some() {
            if self
                .request
                .as_ref()
                .is_some_and(|request| request.expires > now_ms())
            {
                ("待审批", WARN)
            } else if self.heartbeat > 0 {
                ("已连接", OK)
            } else {
                ("连接中", ACCENT)
            }
        } else if self.checked.is_some() {
            ("待确认指纹", WARN)
        } else {
            ("未连接", MUTED)
        }
    }

    pub(super) fn selected_count(&self) -> usize {
        let Some(choices) = &self.choices else {
            return 0;
        };
        choices
            .rows
            .iter()
            .filter(|row| self.selected.contains(&row.id))
            .count()
    }

    pub(super) fn has_worker(&self) -> bool {
        self.worker.is_some()
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

fn method_label(method: &str) -> &'static str {
    match method {
        "keyword" => "关键词检索",
        "related" => "关联检索",
        "semantic" => "语义检索",
        _ => "资料检索",
    }
}

fn format_remaining(expires: u64) -> String {
    let now = now_ms();
    if expires <= now {
        return "已过期".to_string();
    }
    let seconds = (expires - now + 999) / 1000;
    if seconds < 60 {
        format!("{seconds} 秒内有效")
    } else {
        format!("{} 分钟内有效", seconds / 60)
    }
}

fn format_age(time: u64) -> String {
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

fn mcp_card(selector: &'static str) -> gpui::Div {
    div()
        .debug_selector(|| selector.to_string())
        .w_full()
        .p_2()
        .flex()
        .flex_col()
        .gap_2()
        .rounded_md()
        .border_1()
        .border_color(rgb(BORDER))
        .bg(rgb(PANEL))
}

fn mcp_error_message(error: &str) -> String {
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

fn push_mcp_event(events: &Arc<Mutex<VecDeque<McpEvent>>>, event: McpEvent) {
    let mut queue = events
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    queue.push_back(event);
}

fn mcp_worker_loop(
    mut channel: DesktopChannel,
    commands: Receiver<McpCommand>,
    events: Arc<Mutex<VecDeque<McpEvent>>>,
    stop: Arc<AtomicBool>,
    runtime: u64,
) {
    loop {
        if stop.load(Ordering::SeqCst) {
            if channel.connected() && !channel.ended() {
                let _ = channel.disconnect();
            }
            break;
        }
        match commands.recv_timeout(Duration::from_millis(100)) {
            Ok(McpCommand::Share {
                request_id,
                rows,
                message,
            }) => match channel.share(&request_id, &rows) {
                Ok(()) => push_mcp_event(
                    &events,
                    McpEvent::Sent {
                        runtime,
                        request_id: Some(request_id),
                        message,
                    },
                ),
                Err(error) => push_mcp_event(
                    &events,
                    McpEvent::OperationError {
                        runtime,
                        message: mcp_error_message(&error),
                    },
                ),
            },
            Ok(McpCommand::Decline { request_id }) => match channel.decline(&request_id) {
                Ok(()) => push_mcp_event(
                    &events,
                    McpEvent::Sent {
                        runtime,
                        request_id: Some(request_id),
                        message: "本次未分享资料。".to_string(),
                    },
                ),
                Err(error) => push_mcp_event(
                    &events,
                    McpEvent::OperationError {
                        runtime,
                        message: mcp_error_message(&error),
                    },
                ),
            },
            Ok(McpCommand::Disconnect) => {
                if channel.connected() && !channel.ended() {
                    if let Err(error) = channel.disconnect() {
                        push_mcp_event(
                            &events,
                            McpEvent::OperationError {
                                runtime,
                                message: mcp_error_message(&error),
                            },
                        );
                        continue;
                    }
                }
                push_mcp_event(
                    &events,
                    McpEvent::Disconnected {
                        runtime,
                        message: "已断开资料连接。".to_string(),
                    },
                );
                break;
            }
            Ok(McpCommand::Shutdown) => {
                if channel.connected() && !channel.ended() {
                    let _ = channel.disconnect();
                }
                break;
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        match channel.poll() {
            Ok(Some(snapshot)) => push_mcp_event(&events, McpEvent::Snapshot { runtime, snapshot }),
            Ok(None) => {}
            Err(error) => {
                push_mcp_event(
                    &events,
                    McpEvent::Failed {
                        runtime,
                        message: mcp_error_message(&error),
                    },
                );
                break;
            }
        }
    }
}

fn spawn_mcp_worker(channel: DesktopChannel, runtime: u64) -> Result<McpWorker, String> {
    let (command_tx, command_rx) = mpsc::channel();
    let events = Arc::new(Mutex::new(VecDeque::new()));
    let stop = Arc::new(AtomicBool::new(false));
    let thread_events = events.clone();
    let thread_stop = stop.clone();
    let thread = thread::Builder::new()
        .name("heron-mcp-desktop".to_string())
        .spawn(move || {
            mcp_worker_loop(channel, command_rx, thread_events, thread_stop, runtime);
        })
        .map_err(|error| format!("无法启动 MCP 连接线程：{error}"))?;
    Ok(McpWorker {
        commands: command_tx,
        events,
        stop,
        thread: Some(thread),
    })
}

impl HeronApp {
    pub(super) fn render_mcp_access(&self, cx: &mut Context<Self>) -> AnyElement {
        let state = &self.mcp_ui;
        let (summary, summary_color) = state.status_summary();
        let toggle_label = if state.open {
            "收起"
        } else if state.connected.is_some() {
            "管理"
        } else {
            "连接"
        };
        let header = div()
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .gap_2()
            .child(
                div()
                    .min_w(px(0.))
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_size(px(10.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(MUTED))
                            .child("MCP 客户端"),
                    )
                    .child(
                        div()
                            .debug_selector(|| "mcp-summary".to_string())
                            .text_size(px(10.5))
                            .text_color(rgb(summary_color))
                            .child(summary),
                    ),
            )
            .child(agent_button(
                toggle_label,
                "mcp-toggle",
                AgentButtonKind::Secondary,
                true,
                |this, cx| {
                    this.mcp_ui.open = !this.mcp_ui.open;
                    if this.mcp_ui.open {
                        this.agent_ui.config_open = true;
                    }
                    cx.notify();
                },
                cx,
            ));
        let panel = div()
            .id("mcp-access")
            .debug_selector(|| "mcp-access".to_string())
            .w_full()
            .pt_2()
            .flex()
            .flex_col()
            .gap_2()
            .border_t_1()
            .border_color(rgb(BORDER))
            .child(header);
        if !state.open {
            return panel.into_any_element();
        }
        let mut body = div()
            .debug_selector(|| "mcp-access-body".to_string())
            .w_full()
            .flex()
            .flex_col()
            .gap_2();
        if let Some(error) = &state.error {
            body = body.child(
                div()
                    .debug_selector(|| "mcp-error".to_string())
                    .w_full()
                    .px_2()
                    .py(px(6.))
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(0xF0D0D0))
                    .bg(rgb(0xFFF7F7))
                    .text_size(px(10.5))
                    .text_color(rgb(ERROR))
                    .whitespace_normal()
                    .child(error.clone()),
            );
        }
        if let Some(status) = &state.status {
            body = body.child(
                div()
                    .debug_selector(|| "mcp-status".to_string())
                    .w_full()
                    .px_2()
                    .py(px(6.))
                    .rounded_md()
                    .bg(rgb(ACCENT_SOFT))
                    .text_size(px(10.5))
                    .text_color(rgb(ACCENT))
                    .whitespace_normal()
                    .child(status.clone()),
            );
        }
        let checked_matches =
            state.checked.is_some() && state.checked_receipt == state.receipt.trim();
        if state.connected.is_some() {
            body = body.child(self.render_mcp_connected(cx));
        } else if checked_matches {
            body = body.child(self.render_mcp_checked(cx));
        } else {
            body = body.child(self.render_mcp_pairing(cx));
        }
        panel.child(body).into_any_element()
    }

    fn render_mcp_pairing(&self, cx: &mut Context<Self>) -> AnyElement {
        let can_identify = !self.mcp_ui.busy && !self.mcp_ui.receipt.trim().is_empty();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .text_size(px(10.5))
                    .text_color(rgb(MUTED))
                    .whitespace_normal()
                    .child("在可信客户端运行 heron_pair_desktop，粘贴返回的完整 JSON。配对本身不授予读取资料或写入源码的权限。"),
            )
            .child(self.render_agent_input(
                AgentField::McpReceipt,
                "mcp-receipt-input".into(),
                cx,
            ))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(agent_button(
                        if self.mcp_ui.busy {
                            "正在核对…"
                        } else {
                            "核对资料连接"
                        },
                        "mcp-identify",
                        AgentButtonKind::Primary,
                        can_identify,
                        |this, cx| this.mcp_identify(cx),
                        cx,
                    )),
            )
            .into_any_element()
    }

    fn render_mcp_checked(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(peer) = &self.mcp_ui.checked else {
            return div().into_any_element();
        };
        let can_connect = !self.mcp_ui.busy && !self.mcp_ui.name.trim().is_empty();
        let mut card = mcp_card("mcp-checked")
            .child(
                div()
                    .text_size(px(10.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(TEXT))
                    .child("请与客户端核对项目和完整指纹"),
            )
            .child(
                div()
                    .debug_selector(|| "mcp-checked-fingerprint".to_string())
                    .w_full()
                    .p_2()
                    .rounded_md()
                    .bg(rgb(SIDEBAR))
                    .font_family(super::code_font())
                    .text_size(px(10.))
                    .text_color(rgb(TEXT))
                    .whitespace_normal()
                    .child(peer.fingerprint.clone()),
            )
            .child(
                div()
                    .text_size(px(10.))
                    .text_color(rgb(MUTED))
                    .whitespace_normal()
                    .child(format!(
                        "本次会话 · {}{}",
                        peer.session,
                        if peer.persistent {
                            " · 持久签名密钥"
                        } else {
                            " · 临时进程密钥"
                        }
                    )),
            )
            .child(self.render_agent_input(AgentField::McpName, "mcp-name-input".into(), cx))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(agent_button(
                        if self.mcp_ui.busy {
                            "正在连接…"
                        } else {
                            "确认指纹并连接"
                        },
                        "mcp-connect",
                        AgentButtonKind::Primary,
                        can_connect,
                        |this, cx| this.mcp_connect(cx),
                        cx,
                    ))
                    .child(agent_button(
                        "取消核对",
                        "mcp-cancel-check",
                        AgentButtonKind::Secondary,
                        !self.mcp_ui.busy,
                        |this, cx| this.mcp_cancel_check(cx),
                        cx,
                    )),
            );
        card = card.child(
            div()
                .text_size(px(10.))
                .text_color(rgb(FAINT))
                .child("确认后仍不会自动分享资料；每次请求都需要单独审批。"),
        );
        card.into_any_element()
    }

    fn render_mcp_connected(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(peer) = &self.mcp_ui.connected else {
            return div().into_any_element();
        };
        let mut children: Vec<AnyElement> = Vec::new();
        children.push(
            mcp_card("mcp-connected-peer")
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .min_w(px(0.))
                                .flex_1()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .truncate()
                                .text_size(px(11.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(TEXT))
                                .child(peer.label.clone()),
                        )
                        .child(div().text_size(px(10.)).text_color(rgb(OK)).child(
                            if self.mcp_ui.heartbeat > 0 {
                                "已连接"
                            } else {
                                "正在握手"
                            },
                        )),
                )
                .child(
                    div()
                        .text_size(px(10.))
                        .text_color(rgb(MUTED))
                        .whitespace_normal()
                        .child(format!("指纹 {}", peer.fingerprint)),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(agent_button(
                            "断开资料连接",
                            "mcp-disconnect",
                            AgentButtonKind::Danger,
                            !self.mcp_ui.busy,
                            |this, cx| this.mcp_disconnect(cx),
                            cx,
                        )),
                )
                .into_any_element(),
        );
        if let Some(request) = self
            .mcp_ui
            .request
            .as_ref()
            .filter(|request| request.expires > now_ms())
        {
            children.push(self.render_mcp_request(request, cx));
        } else {
            children.push(
                div()
                    .w_full()
                    .px_2()
                    .py(px(6.))
                    .rounded_md()
                    .bg(rgb(SIDEBAR))
                    .text_size(px(10.5))
                    .text_color(rgb(MUTED))
                    .whitespace_normal()
                    .child("当前没有资料请求。客户端发来的检索请求会在这里逐次确认。")
                    .into_any_element(),
            );
        }
        if let Some(grant) = &self.mcp_ui.grant {
            children.push(
                mcp_card("mcp-grant")
                    .child(
                        div()
                            .text_size(px(10.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(TEXT))
                            .child(format!("已授权目录检索 · {} 张", grant.count)),
                    )
                    .child(
                        div()
                            .text_size(px(10.))
                            .text_color(rgb(MUTED))
                            .whitespace_normal()
                            .child(format!(
                                "{} · {}",
                                grant.label,
                                format_remaining(grant.expires)
                            )),
                    )
                    .child(agent_button(
                        "撤销目录授权",
                        "mcp-revoke-grant",
                        AgentButtonKind::Danger,
                        !self.mcp_ui.busy,
                        |this, cx| this.mcp_revoke_grant(cx),
                        cx,
                    ))
                    .into_any_element(),
            );
        }
        if !self.mcp_ui.audit.is_empty() {
            let mut rows: Vec<AnyElement> = Vec::new();
            for (index, entry) in self.mcp_ui.audit.iter().take(20).enumerate() {
                let selector = format!("mcp-audit-{index}");
                let debug_selector = selector.clone();
                let mut row = div()
                    .id(selector)
                    .debug_selector(move || debug_selector.clone())
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .py(px(4.))
                    .border_b_1()
                    .border_color(rgb(BORDER))
                    .child(
                        div()
                            .text_size(px(10.))
                            .text_color(rgb(MUTED))
                            .child(format!(
                                "{} · {} · {}",
                                format_age(entry.time),
                                entry.client,
                                entry.tool
                            )),
                    );
                if !entry.paths.is_empty() {
                    row = row.child(
                        div()
                            .font_family(super::code_font())
                            .text_size(px(9.5))
                            .text_color(rgb(TEXT))
                            .whitespace_normal()
                            .child(entry.paths.join("、")),
                    );
                }
                rows.push(row.into_any_element());
            }
            children.push(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_size(px(10.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(MUTED))
                            .child(format!("近期资料访问 · {}", self.mcp_ui.audit.len())),
                    )
                    .children(rows)
                    .into_any_element(),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap_2()
            .children(children)
            .into_any_element()
    }

    fn render_mcp_request(&self, request: &McpRequestView, cx: &mut Context<Self>) -> AnyElement {
        let mut card = mcp_card("mcp-request")
            .child(
                div()
                    .text_size(px(10.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(ERROR))
                    .child(format!(
                        "资料请求 · {} · {}",
                        method_label(&request.method),
                        format_remaining(request.expires)
                    )),
            )
            .child(
                div()
                    .w_full()
                    .p_2()
                    .rounded_md()
                    .bg(rgb(SIDEBAR))
                    .text_size(px(10.5))
                    .text_color(rgb(TEXT))
                    .whitespace_normal()
                    .child(request.text.clone()),
            );
        if let Some(region_id) = &request.region_id {
            card = card.child(
                div()
                    .text_size(px(10.))
                    .text_color(rgb(MUTED))
                    .child(format!(
                        "区域 {region_id} · 仅匹配已确认位置；目录授权不包含词典，每次都需要选择。"
                    )),
            );
        }
        if let Some(choices) = &self.mcp_ui.choices {
            let selected_count = self.mcp_ui.selected_count();
            let rows = choices.rows.iter().take(8).collect::<Vec<_>>();
            card = card.child(
                div()
                    .text_size(px(10.))
                    .text_color(rgb(MUTED))
                    .whitespace_normal()
                    .child(if choices.dictionary {
                        "只发送勾选的符号、变量、维度及释义正文，最多 8 条。请检查正文是否含私人笔记，发出后无法收回。"
                    } else {
                        "只发送勾选的卡片标题和正文，最多 8 张。资料发出后无法收回。"
                    }),
            );
            if rows.is_empty() {
                card = card.child(div().text_size(px(10.5)).text_color(rgb(MUTED)).child(
                    if choices.dictionary {
                        "该区域没有已确认的匹配释义。"
                    } else {
                        "当前没有可分享的匹配卡片。"
                    },
                ));
            } else {
                let mut material_rows: Vec<AnyElement> = Vec::new();
                for (index, row) in rows.iter().enumerate() {
                    let selected = self.mcp_ui.selected.contains(&row.id);
                    let id = row.id.clone();
                    let selector = format!("mcp-material-{index}");
                    let debug_selector = selector.clone();
                    let can_toggle =
                        !self.mcp_ui.busy && (selected || self.mcp_ui.selected_count() < 8);
                    material_rows.push(
                        div()
                            .id(selector)
                            .debug_selector(move || debug_selector.clone())
                            .w_full()
                            .p_2()
                            .flex()
                            .flex_row()
                            .items_start()
                            .gap_2()
                            .rounded_md()
                            .bg(rgb(if selected { ACCENT_SOFT } else { PANEL }))
                            .border_1()
                            .border_color(rgb(if selected { ACCENT } else { BORDER }))
                            .when(can_toggle, |this| {
                                this.cursor_pointer()
                                    .hover(|style| style.bg(rgb(0xEEF2F7)))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.mcp_toggle_material(id.clone(), cx);
                                    }))
                            })
                            .child(
                                div()
                                    .w(px(16.))
                                    .text_size(px(11.))
                                    .text_color(rgb(ACCENT))
                                    .child(if selected { "✓" } else { "□" }),
                            )
                            .child(
                                div()
                                    .min_w(px(0.))
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.))
                                    .child(
                                        div()
                                            .text_size(px(10.5))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(rgb(TEXT))
                                            .whitespace_normal()
                                            .child(row.title.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(10.))
                                            .text_color(rgb(TEXT))
                                            .whitespace_normal()
                                            .child(row.text.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(9.5))
                                            .text_color(rgb(MUTED))
                                            .child(format!("仅本机显示 · {}", row.source)),
                                    ),
                            )
                            .into_any_element(),
                    );
                }
                card = card.child(
                    div()
                        .id("mcp-material-list-scroll")
                        .w_full()
                        .max_h(px(180.))
                        .min_h(px(0.))
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .children(material_rows),
                );
            }
            card = card.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(agent_button(
                        format!(
                            "仅分享选中的 {selected_count} {}",
                            if choices.dictionary { "条" } else { "张" }
                        ),
                        "mcp-share",
                        AgentButtonKind::Primary,
                        !self.mcp_ui.busy && selected_count > 0,
                        |this, cx| this.mcp_share_selected(cx),
                        cx,
                    ))
                    .child(agent_button(
                        "拒绝本次",
                        "mcp-decline",
                        AgentButtonKind::Secondary,
                        !self.mcp_ui.busy,
                        |this, cx| this.mcp_decline(cx),
                        cx,
                    )),
            );
        } else {
            card = card.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(agent_button(
                        "本机查看候选",
                        "mcp-review",
                        AgentButtonKind::Primary,
                        !self.mcp_ui.busy,
                        |this, cx| this.mcp_review(cx),
                        cx,
                    ))
                    .child(agent_button(
                        "拒绝本次",
                        "mcp-decline",
                        AgentButtonKind::Secondary,
                        !self.mcp_ui.busy,
                        |this, cx| this.mcp_decline(cx),
                        cx,
                    )),
            );
        }
        card.into_any_element()
    }

    pub(super) fn reset_mcp_for_project(&mut self) {
        self.shutdown_mcp();
        self.mcp_ui = McpUiState::default();
    }

    pub(super) fn shutdown_mcp(&mut self) {
        self.mcp_ui.operation = self.mcp_ui.operation.wrapping_add(1);
        self.mcp_ui.runtime_token = 0;
        if let Some(worker) = self.mcp_ui.worker.take() {
            worker.stop();
        }
    }

    fn mcp_install_channel(
        &mut self,
        channel: DesktopChannel,
        name: String,
        runtime: u64,
        cx: &mut Context<Self>,
    ) {
        let peer = channel.peer();
        let view = McpPeerView {
            fingerprint: peer.fingerprint.clone(),
            project: peer.project.clone(),
            session: peer.session.clone(),
            persistent: peer.persistent,
            label: name,
        };
        let worker = match spawn_mcp_worker(channel, runtime) {
            Ok(worker) => worker,
            Err(error) => {
                self.mcp_ui.busy = false;
                self.mcp_ui.error = Some(error);
                return;
            }
        };
        let events = worker.events.clone();
        self.mcp_ui.worker = Some(worker);
        self.mcp_ui.runtime_token = runtime;
        self.mcp_ui.connected = Some(view);
        self.mcp_ui.checked = None;
        self.mcp_ui.checked_receipt.clear();
        self.mcp_ui.receipt.clear();
        self.mcp_ui.name.clear();
        self.mcp_ui.request = None;
        self.mcp_ui.choices = None;
        self.mcp_ui.selected.clear();
        self.mcp_ui.grant = None;
        self.mcp_ui.heartbeat = 0;
        self.mcp_ui.last_sequence = 0;
        self.mcp_ui.last_audit_seq = 0;
        self.mcp_ui.busy = false;
        self.mcp_ui.error = None;
        self.mcp_ui.status = Some("等待客户端确认连接…".to_string());
        let generation = self.agent_generation;
        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(100))
                .await;
            let mut batch = Vec::new();
            if let Ok(mut queue) = events.lock() {
                while let Some(event) = queue.pop_front() {
                    batch.push(event);
                }
            }
            let keep_going = this
                .update(cx, |app, cx| {
                    if app.agent_generation != generation || app.mcp_ui.runtime_token != runtime {
                        return false;
                    }
                    let mut alive = true;
                    for event in batch {
                        if !app.mcp_handle_event(event, cx) {
                            alive = false;
                            break;
                        }
                    }
                    alive && app.mcp_ui.runtime_token == runtime
                })
                .unwrap_or(false);
            if !keep_going {
                break;
            }
        })
        .detach();
    }

    fn mcp_handle_event(&mut self, event: McpEvent, cx: &mut Context<Self>) -> bool {
        match event {
            McpEvent::Snapshot { runtime, snapshot } => {
                if runtime != self.mcp_ui.runtime_token {
                    return true;
                }
                self.mcp_apply_snapshot(snapshot);
                cx.notify();
                true
            }
            McpEvent::Sent {
                runtime,
                request_id,
                message,
            } => {
                if runtime != self.mcp_ui.runtime_token {
                    return true;
                }
                self.mcp_ui.busy = false;
                self.mcp_ui.error = None;
                if request_id.as_deref() == self.mcp_ui.request.as_ref().map(|r| r.id.as_str()) {
                    self.mcp_ui.request = None;
                    self.mcp_ui.choices = None;
                    self.mcp_ui.selected.clear();
                }
                self.mcp_ui.status = Some(message);
                cx.notify();
                true
            }
            McpEvent::OperationError { runtime, message } => {
                if runtime != self.mcp_ui.runtime_token {
                    return true;
                }
                self.mcp_ui.busy = false;
                self.mcp_ui.error = Some(message);
                cx.notify();
                true
            }
            McpEvent::Disconnected { runtime, message } => {
                if runtime != self.mcp_ui.runtime_token {
                    return true;
                }
                if let Some(worker) = self.mcp_ui.worker.take() {
                    worker.stop();
                }
                self.mcp_clear_connection();
                self.mcp_ui.status = Some(message);
                self.mcp_ui.error = None;
                cx.notify();
                false
            }
            McpEvent::Failed { runtime, message } => {
                if runtime != self.mcp_ui.runtime_token {
                    return true;
                }
                if let Some(worker) = self.mcp_ui.worker.take() {
                    worker.stop();
                }
                self.mcp_clear_connection();
                self.mcp_ui.status = None;
                self.mcp_ui.error = Some(message);
                cx.notify();
                false
            }
        }
    }

    fn mcp_clear_connection(&mut self) {
        self.mcp_ui.runtime_token = 0;
        self.mcp_ui.busy = false;
        self.mcp_ui.connected = None;
        self.mcp_ui.request = None;
        self.mcp_ui.choices = None;
        self.mcp_ui.selected.clear();
        self.mcp_ui.grant = None;
        self.mcp_ui.heartbeat = 0;
        self.mcp_ui.last_sequence = 0;
        self.mcp_ui.last_audit_seq = 0;
    }

    fn mcp_apply_snapshot(&mut self, snapshot: DesktopSnapshot) {
        self.mcp_ui.heartbeat = snapshot.time.max(1);
        self.mcp_ui.last_sequence = snapshot.sequence;
        let request = snapshot.request.map(|request| McpRequestView {
            id: request.id,
            text: request.text,
            method: request.method,
            region_id: request.region_id,
            expires: request.expires,
        });
        let request_changed = request.as_ref().map(|item| item.id.as_str())
            != self.mcp_ui.request.as_ref().map(|item| item.id.as_str());
        if request_changed {
            self.mcp_ui.choices = None;
            self.mcp_ui.selected.clear();
            if self.mcp_ui.request.is_some() {
                self.mcp_ui.status = None;
            }
        }
        self.mcp_ui.request = request;
        if self.mcp_ui.status.as_deref() == Some("等待客户端确认连接…") {
            self.mcp_ui.status = None;
        }
        let client = self
            .mcp_ui
            .connected
            .as_ref()
            .map(|peer| peer.label.clone())
            .unwrap_or_else(|| "MCP 客户端".to_string());
        for entry in snapshot.audit {
            if entry.seq <= self.mcp_ui.last_audit_seq {
                continue;
            }
            self.mcp_ui.last_audit_seq = entry.seq;
            self.mcp_ui.audit.push(McpAuditView {
                client: client.clone(),
                time: entry.time,
                tool: entry.tool,
                paths: entry.paths,
            });
        }
        self.mcp_ui
            .audit
            .sort_by(|left, right| right.time.cmp(&left.time));
        self.mcp_ui.audit.truncate(200);
    }

    fn mcp_send_command(&mut self, command: McpCommand, cx: &mut Context<Self>) -> bool {
        if let Some(worker) = self.mcp_ui.worker.as_ref() {
            if worker.commands.send(command).is_ok() {
                return true;
            }
        }
        if let Some(worker) = self.mcp_ui.worker.take() {
            worker.stop();
        }
        self.mcp_clear_connection();
        self.mcp_ui.error = Some("MCP 连接已关闭，请重新配对。".to_string());
        cx.notify();
        false
    }

    fn mcp_identify(&mut self, cx: &mut Context<Self>) {
        if self.mcp_ui.busy {
            return;
        }
        let Some(root) = self
            .session
            .as_ref()
            .map(|session| session.root().to_path_buf())
        else {
            self.mcp_ui.error = Some("请先打开项目，再连接 MCP 客户端。".to_string());
            cx.notify();
            return;
        };
        let receipt = self.mcp_ui.receipt.trim().to_string();
        if receipt.is_empty() {
            return;
        }
        if receipt.len() > 4096 {
            self.mcp_ui.error =
                Some("配对凭据过长，请粘贴 heron_pair_desktop 的完整 JSON。".to_string());
            cx.notify();
            return;
        }
        self.mcp_ui.operation = self.mcp_ui.operation.wrapping_add(1);
        let operation = self.mcp_ui.operation;
        let generation = self.agent_generation;
        self.mcp_ui.busy = true;
        self.mcp_ui.checked = None;
        self.mcp_ui.checked_receipt.clear();
        self.mcp_ui.error = None;
        self.mcp_ui.status = None;
        cx.notify();
        let receipt_for_check = receipt.clone();
        let task = cx
            .background_executor()
            .spawn(async move { inspect_pairing(&root, &receipt_for_check) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |app, cx| {
                if app.agent_generation != generation || app.mcp_ui.operation != operation {
                    return;
                }
                app.mcp_ui.busy = false;
                match result {
                    Ok(pairing) => {
                        let peer = pairing.peer();
                        app.mcp_ui.checked = Some(McpPeerView {
                            fingerprint: peer.fingerprint.clone(),
                            project: peer.project.clone(),
                            session: peer.session.clone(),
                            persistent: peer.persistent,
                            label: String::new(),
                        });
                        app.mcp_ui.checked_receipt = receipt.clone();
                    }
                    Err(error) => {
                        app.mcp_ui.error = Some(mcp_error_message(&error));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn mcp_connect(&mut self, cx: &mut Context<Self>) {
        if self.mcp_ui.busy || self.mcp_ui.worker.is_some() {
            return;
        }
        let Some(root) = self
            .session
            .as_ref()
            .map(|session| session.root().to_path_buf())
        else {
            self.mcp_ui.error = Some("请先打开项目，再连接 MCP 客户端。".to_string());
            cx.notify();
            return;
        };
        let receipt = self.mcp_ui.receipt.trim().to_string();
        if self.mcp_ui.checked.is_none()
            || receipt.is_empty()
            || self.mcp_ui.checked_receipt != receipt
        {
            self.mcp_ui.checked = None;
            self.mcp_ui.error = Some("请先重新核对当前配对凭据。".to_string());
            cx.notify();
            return;
        }
        let name = self.mcp_ui.name.trim().to_string();
        if name.is_empty() {
            self.mcp_ui.error = Some("请填写连接名称。".to_string());
            cx.notify();
            return;
        }
        if name.chars().count() > 60 {
            self.mcp_ui.error = Some("连接名称不能超过 60 个字符。".to_string());
            cx.notify();
            return;
        }
        self.mcp_ui.operation = self.mcp_ui.operation.wrapping_add(1);
        let operation = self.mcp_ui.operation;
        let generation = self.agent_generation;
        self.mcp_ui.busy = true;
        self.mcp_ui.error = None;
        self.mcp_ui.status = Some("正在确认客户端签名…".to_string());
        cx.notify();
        let task = cx
            .background_executor()
            .spawn(async move { DesktopChannel::connect(&root, &receipt) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |app, cx| {
                let stale = app.agent_generation != generation || app.mcp_ui.operation != operation;
                if stale {
                    if let Ok(mut channel) = result {
                        if channel.connected() && !channel.ended() {
                            let _ = channel.disconnect();
                        }
                    }
                    return;
                }
                match result {
                    Ok(channel) => {
                        app.mcp_install_channel(channel, name, operation, cx);
                    }
                    Err(error) => {
                        app.mcp_ui.busy = false;
                        app.mcp_ui.status = None;
                        app.mcp_ui.error = Some(mcp_error_message(&error));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn mcp_cancel_check(&mut self, cx: &mut Context<Self>) {
        self.mcp_ui.operation = self.mcp_ui.operation.wrapping_add(1);
        self.mcp_ui.busy = false;
        self.mcp_ui.checked = None;
        self.mcp_ui.checked_receipt.clear();
        self.mcp_ui.error = None;
        self.mcp_ui.status = None;
        cx.notify();
    }

    fn mcp_disconnect(&mut self, cx: &mut Context<Self>) {
        if self.mcp_ui.busy {
            return;
        }
        if self.mcp_ui.worker.is_none() {
            self.mcp_clear_connection();
            self.mcp_ui.status = Some("已断开资料连接。".to_string());
            cx.notify();
            return;
        }
        self.mcp_ui.busy = true;
        self.mcp_ui.error = None;
        self.mcp_ui.status = Some("正在断开资料连接…".to_string());
        self.mcp_send_command(McpCommand::Disconnect, cx);
        cx.notify();
    }

    fn mcp_toggle_material(&mut self, id: String, cx: &mut Context<Self>) {
        let Some(choices) = self.mcp_ui.choices.as_ref() else {
            return;
        };
        if !choices.rows.iter().any(|row| row.id == id) {
            return;
        }
        if self.mcp_ui.selected.contains(&id) {
            self.mcp_ui.selected.remove(&id);
        } else if self.mcp_ui.selected.len() < 8 {
            self.mcp_ui.selected.insert(id);
        }
        cx.notify();
    }

    fn mcp_review(&mut self, cx: &mut Context<Self>) {
        if self.mcp_ui.busy {
            return;
        }
        let Some(request) = self
            .mcp_ui
            .request
            .as_ref()
            .filter(|request| request.expires > now_ms())
            .cloned()
        else {
            self.mcp_ui.request = None;
            self.mcp_ui.choices = None;
            self.mcp_ui.selected.clear();
            self.mcp_ui.error = Some("资料请求已过期，请等待客户端重新发起。".to_string());
            cx.notify();
            return;
        };
        if let Some(region_id) = &request.region_id {
            let valid = self.session.as_ref().is_some_and(|session| {
                session.registry().file.regions.iter().any(|region| {
                    region.id == *region_id && !region.muted && region.review == Review::Confirmed
                })
            });
            if !valid {
                self.mcp_ui.error = Some("请求未对应当前项目的已确认区域。".to_string());
                cx.notify();
                return;
            }
            self.mcp_ui.choices = Some(McpChoicesView {
                dictionary: true,
                rows: Vec::new(),
            });
            self.mcp_ui.selected.clear();
            self.mcp_ui.status =
                Some("当前项目尚未导入词典释义；不会发送未确认的符号内容。".to_string());
            self.mcp_ui.error = None;
            cx.notify();
            return;
        }
        let rows = self.mcp_lookup_materials(&request);
        self.mcp_ui.choices = Some(McpChoicesView {
            dictionary: false,
            rows,
        });
        self.mcp_ui.selected.clear();
        self.mcp_ui.error = None;
        cx.notify();
    }

    fn mcp_lookup_materials(&self, request: &McpRequestView) -> Vec<McpMaterialView> {
        let Some(session) = self.session.as_ref() else {
            return Vec::new();
        };
        let visible = session
            .registry()
            .file
            .regions
            .iter()
            .filter(|region| mcp_region_material(region).is_some())
            .collect::<Vec<_>>();
        let words = request
            .text
            .split_whitespace()
            .map(|word| word.to_lowercase())
            .collect::<Vec<_>>();
        if words.is_empty() {
            return Vec::new();
        }
        let direct = visible
            .iter()
            .copied()
            .filter(|region| {
                let value = format!("{}\n{}", region.label, region.summary).to_lowercase();
                words.iter().all(|word| value.contains(word))
            })
            .collect::<Vec<_>>();
        let ordered = if request.method == "related" {
            let direct_ids = direct
                .iter()
                .map(|region| region.id.clone())
                .collect::<HashSet<_>>();
            let mut neighbor_ids = HashSet::new();
            for region in &visible {
                let Some(parent_id) = region.parent_id.as_ref() else {
                    continue;
                };
                if direct_ids.contains(&region.id) {
                    neighbor_ids.insert(parent_id.clone());
                }
                if direct_ids.contains(parent_id) {
                    neighbor_ids.insert(region.id.clone());
                }
            }
            let neighbors = visible
                .iter()
                .copied()
                .filter(|region| {
                    neighbor_ids.contains(&region.id) && !direct_ids.contains(&region.id)
                })
                .collect::<Vec<_>>();
            neighbors.into_iter().chain(direct).collect::<Vec<_>>()
        } else {
            direct
        };
        ordered
            .into_iter()
            .filter_map(mcp_region_material)
            .collect()
    }

    fn mcp_share_selected(&mut self, cx: &mut Context<Self>) {
        if self.mcp_ui.busy {
            return;
        }
        let Some(request) = self
            .mcp_ui
            .request
            .as_ref()
            .filter(|request| request.expires > now_ms())
            .cloned()
        else {
            self.mcp_ui.error = Some("资料请求已过期，请等待客户端重新发起。".to_string());
            cx.notify();
            return;
        };
        let Some(choices) = self.mcp_ui.choices.as_ref() else {
            self.mcp_ui.error = Some("请先在本机查看候选资料。".to_string());
            cx.notify();
            return;
        };
        if request.region_id.is_some() || choices.dictionary {
            self.mcp_ui.error = Some("符号释义必须逐项确认，当前没有可发送的释义。".to_string());
            cx.notify();
            return;
        }
        let rows = choices
            .rows
            .iter()
            .filter(|row| self.mcp_ui.selected.contains(&row.id))
            .cloned()
            .collect::<Vec<_>>();
        if rows.is_empty() || rows.len() > 8 {
            self.mcp_ui.error = Some("请选择 1 到 8 张卡片。".to_string());
            cx.notify();
            return;
        }
        let materials = rows
            .iter()
            .map(|row| DesktopMaterial {
                title: row.title.clone(),
                text: row.text.clone(),
            })
            .collect::<Vec<_>>();
        if serde_json::to_vec(&materials)
            .map(|bytes| bytes.len())
            .unwrap_or(usize::MAX)
            > 65_536
        {
            self.mcp_ui.error = Some("本次分享超过 64 KiB，请减少所选卡片。".to_string());
            cx.notify();
            return;
        }
        let message = format!("已向当前连接提供 {} 张卡片。", materials.len());
        self.mcp_ui.busy = true;
        self.mcp_ui.error = None;
        self.mcp_ui.status = Some("正在发送已确认的卡片…".to_string());
        self.mcp_send_command(
            McpCommand::Share {
                request_id: request.id,
                rows: materials,
                message,
            },
            cx,
        );
        cx.notify();
    }

    fn mcp_decline(&mut self, cx: &mut Context<Self>) {
        if self.mcp_ui.busy {
            return;
        }
        let Some(request) = self
            .mcp_ui
            .request
            .as_ref()
            .filter(|request| request.expires > now_ms())
            .cloned()
        else {
            self.mcp_ui.request = None;
            self.mcp_ui.choices = None;
            self.mcp_ui.selected.clear();
            self.mcp_ui.status = Some("本次未分享资料。".to_string());
            cx.notify();
            return;
        };
        self.mcp_ui.busy = true;
        self.mcp_ui.error = None;
        self.mcp_ui.status = Some("正在拒绝资料请求…".to_string());
        self.mcp_send_command(
            McpCommand::Decline {
                request_id: request.id,
            },
            cx,
        );
        cx.notify();
    }

    fn mcp_revoke_grant(&mut self, cx: &mut Context<Self>) {
        self.mcp_ui.grant = None;
        self.mcp_ui.status = Some("目录授权已撤销，恢复逐次确认。".to_string());
        cx.notify();
    }
}

fn mcp_region_material(region: &Region) -> Option<McpMaterialView> {
    if region.muted
        || region.review != Review::Confirmed
        || (region.label.trim().is_empty() && region.summary.trim().is_empty())
        || region.label.chars().count() > 1024
        || region.summary.chars().count() > 8192
    {
        return None;
    }
    Some(McpMaterialView {
        id: region.id.clone(),
        title: region.label.clone(),
        text: region.summary.clone(),
        source: region.theory.path.clone(),
    })
}
