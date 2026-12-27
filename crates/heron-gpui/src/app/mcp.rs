use std::collections::{HashSet, VecDeque};
use std::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use gpui::{
    div, fill, point, prelude::*, px, relative, rgb, rgba, size, AnyElement, Bounds, Context,
    CursorStyle, Element, ElementId, ElementInputHandler, Entity, FontWeight, GlobalElementId,
    InspectorElementId, IntoElement, LayoutId, MouseButton, PaintQuad, ShapedLine, SharedString,
    Style, TextRun, UTF16Selection, Window,
};
use heron_domain::links::{Region, Review};
use heron_domain::selection::{encode_selection_material, CurrentSelectionSnapshot};
use heron_mcp::desktop::{inspect_pairing, DesktopChannel, DesktopMaterial, DesktopSnapshot};

mod ask;
mod review;
pub(super) use review::{reading_summary, ReviewedBox};
mod setup;

use super::design::tokens;
use super::mcp_selection::{code_origin_label, link_origin_label, theory_origin_label};
use super::widgets::ButtonKind;
use super::{
    next_char_boundary, offset_from_utf16, offset_to_utf16, previous_char_boundary, HeronApp,
};
use heron_mcp::selection_task::SelectionTask;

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
    pub(super) include_selected: bool,
    intent: Option<heron_mcp::selection_task::Intent>,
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
    Dispatch(Box<SelectionTask>, Option<DesktopMaterial>),
    CancelTask(String),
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

#[allow(clippy::large_enum_variant)] // debt: 变体装箱评估
enum McpEvent {
    Task {
        runtime: u64,
        job: Option<Box<SelectionTask>>,
    },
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

pub(super) struct SelectionPreview {
    pub(super) snapshot: Option<CurrentSelectionSnapshot>,
    pub(super) encoded: Result<(String, String), String>,
    /// A paper box or code selection is still growing under the pointer.
    pub(super) dragging: bool,
}

#[derive(Default)]
pub(super) struct McpUiState {
    pub(super) open: bool,
    task: Option<ask::TaskState>,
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
    pub(super) selection: Option<SelectionPreview>,
    pub(super) audit: Vec<McpAuditView>,
    audit_open: bool,
    scroll: gpui::ScrollHandle,
    pub(super) field: McpFieldState,
    pub(super) heartbeat: u64,
    pub(super) last_sequence: u64,
    last_audit_seq: u64,
    pub(super) status: Option<String>,
    pub(super) error: Option<String>,
    operation: u64,
    runtime_token: u64,
    worker: Option<McpWorker>,
}

impl McpUiState {
    pub(super) fn waiting_for_review(&self) -> bool {
        self.request.as_ref().is_some_and(|r| r.expires > now_ms())
            || self.task.as_ref().is_some_and(|t| t.answer.is_some())
    }

    pub(super) fn status_summary(&self) -> (&'static str, u32) {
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

    #[allow(dead_code)]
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
        "current_selection" => "当前框选读取",
        _ => "资料检索",
    }
}

fn format_remaining(expires: u64) -> String {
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

use super::widgets::action_button;

fn mcp_section(selector: &'static str) -> gpui::Div {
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

fn compact_identifier(value: &str) -> String {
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
            Ok(McpCommand::Dispatch(job, share)) => {
                let dispatch = match share {
                    None => channel.dispatch_selection(&job),
                    Some(row) => channel.share_analysis(&job, row),
                };
                let event = match dispatch {
                    Ok(()) => McpEvent::Task {
                        runtime,
                        job: Some(job),
                    },
                    Err(error) => McpEvent::OperationError {
                        runtime,
                        message: mcp_error_message(&error),
                    },
                };
                push_mcp_event(&events, event);
            }
            Ok(McpCommand::CancelTask(id)) => {
                let event = match channel.cancel_job(&id) {
                    Ok(()) => McpEvent::Task { runtime, job: None },
                    Err(error) => McpEvent::OperationError {
                        runtime,
                        message: mcp_error_message(&error),
                    },
                };
                push_mcp_event(&events, event);
            }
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
        let polled = channel.poll();
        match polled {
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
        let header = div()
            .w_full()
            .h(px(tokens::ROW))
            .flex_none()
            .flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .debug_selector(|| "mcp-summary".to_string())
                    .flex_1()
                    .min_w(px(0.))
                    .truncate()
                    .text_size(px(tokens::BODY))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(tokens::TEXT))
                    .child(if state.connected.is_some() {
                        "连接信息"
                    } else if state.checked.is_some() {
                        "核对身份"
                    } else {
                        "配对外部 AI"
                    }),
            );
        let panel = div()
            .id("mcp-access")
            .debug_selector(|| "mcp-access".to_string())
            .w_full()
            .flex_none()
            .flex()
            .flex_col()
            .gap_2()
            .when(state.connected.is_none(), |d| d.child(header));
        let mut body = div()
            .debug_selector(|| "mcp-access-body".to_string())
            .w_full()
            .flex()
            .flex_col()
            .gap_2();
        if !self.mcp_connection_allowed() {
            // 设置页停了总闸：这里只说明原因，不另放第二个开关（同一动作只留一个入口）。
            body = body.child(
                div()
                    .debug_selector(|| "mcp-disabled-notice".to_string())
                    .w_full()
                    .text_size(px(tokens::BODY))
                    .text_color(rgb(tokens::MUTED))
                    .whitespace_normal()
                    .child("已在设置中停用 MCP 外部连接。"),
            );
        }
        if let Some(error) = &state.error {
            body = body.child(
                div()
                    .debug_selector(|| "mcp-error".to_string())
                    .w_full()
                    .px_2()
                    .py(px(6.))
                    .rounded(px(tokens::CONTROL_RADIUS))
                    .border_1()
                    .border_color(rgba((tokens::DANGER << 8) | 102))
                    .bg(rgba(tokens::DIFF_DEL_RGBA))
                    .text_size(px(tokens::BODY))
                    .text_color(rgb(tokens::DANGER))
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
                    .rounded(px(tokens::CONTROL_RADIUS))
                    .bg(rgb(tokens::ACCENT_SOFT))
                    .text_size(px(tokens::BODY))
                    .text_color(rgb(tokens::ACCENT))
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
            body = body
                .child(self.render_mcp_setup(cx))
                .child(self.render_mcp_pairing(cx));
        }
        panel.child(body).into_any_element()
    }

    fn render_mcp_pairing(&self, cx: &mut Context<Self>) -> AnyElement {
        let can_identify = !self.mcp_ui.busy
            && !self.mcp_ui.receipt.trim().is_empty()
            && self.mcp_connection_allowed();
        mcp_section("mcp-pairing")
            .child(ask::heading("2   配对当前会话"))
            .child(ask::caption(
                "将配对指令发给 AI，把返回的完整 JSON 粘贴到下方。凭据两分钟内有效。",
            ))
            .child(self.render_mcp_input(McpField::Receipt, "mcp-receipt-input".into(), cx))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .flex_wrap()
                    .gap_2()
                    .child(action_button(
                        if self.mcp_ui.busy {
                            "正在核对…"
                        } else {
                            "核对身份"
                        },
                        "mcp-identify",
                        ButtonKind::Primary,
                        can_identify,
                        |this, cx| this.mcp_identify(cx),
                        cx,
                    ))
                    .child(action_button(
                        "复制配对指令",
                        "mcp-copy-pair",
                        ButtonKind::Secondary,
                        !self.mcp_ui.busy && self.mcp_connection_allowed(),
                        Self::copy_mcp_pairing,
                        cx,
                    )),
            )
            .into_any_element()
    }

    fn render_mcp_checked(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(peer) = &self.mcp_ui.checked else {
            return div().into_any_element();
        };
        let can_connect = !self.mcp_ui.busy && self.mcp_connection_allowed();
        let mut card = mcp_section("mcp-checked")
            .child(
                div()
                    .text_size(px(tokens::BODY))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(tokens::TEXT))
                    .child("请与客户端核对项目和完整指纹"),
            )
            .child(
                div()
                    .debug_selector(|| "mcp-checked-fingerprint".to_string())
                    .w_full()
                    .p_2()
                    .rounded(px(tokens::CONTROL_RADIUS))
                    .bg(rgb(tokens::SIDEBAR))
                    .font_family(super::code_font())
                    .text_size(px(tokens::CODE))
                    .line_height(px(tokens::CODE_LINE))
                    .text_color(rgb(tokens::TEXT))
                    .whitespace_normal()
                    .child(
                        div()
                            .min_w(px(0.))
                            .truncate()
                            .child(format!("项目 {}", peer.project)),
                    )
                    .flex()
                    .flex_col()
                    .children(
                        peer.fingerprint
                            .chars()
                            .collect::<Vec<_>>()
                            .chunks(24)
                            .map(|chunk| div().child(chunk.iter().collect::<String>())),
                    ),
            )
            .child(
                div()
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(tokens::MUTED))
                    .whitespace_normal()
                    .font_family(super::code_font())
                    .line_height(px(tokens::CODE_LINE))
                    .text_size(px(tokens::CODE))
                    .child(format!(
                        "本次会话 · {}{}",
                        compact_identifier(&peer.session),
                        if peer.persistent {
                            " · 持久签名密钥"
                        } else {
                            " · 临时进程密钥"
                        }
                    )),
            )
            .child(self.render_mcp_input(McpField::Name, "mcp-name-input".into(), cx))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .flex_wrap()
                    .gap_2()
                    .child(action_button(
                        if self.mcp_ui.busy {
                            "正在连接…"
                        } else {
                            "确认指纹并连接"
                        },
                        "mcp-connect",
                        ButtonKind::Primary,
                        can_connect,
                        |this, cx| this.mcp_connect(cx),
                        cx,
                    ))
                    .child(action_button(
                        "取消核对",
                        "mcp-cancel-check",
                        ButtonKind::Secondary,
                        !self.mcp_ui.busy,
                        |this, cx| this.mcp_cancel_check(cx),
                        cx,
                    )),
            );
        card = card.child(
            div()
                .text_size(px(tokens::CAPTION))
                .text_color(rgb(tokens::DISABLED))
                .child("请仅连接信任的客户端。分享选区和发送任务均需你操作。"),
        );
        card.into_any_element()
    }

    fn render_mcp_connected(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(peer) = &self.mcp_ui.connected else {
            return div().into_any_element();
        };
        let mut children: Vec<AnyElement> = Vec::new();
        let peer_header = mcp_section("mcp-connected-peer")
            .border_t_0()
            .py(px(4.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .truncate()
                            .text_size(px(tokens::BODY))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(peer.label.clone()),
                    )
                    .child(
                        div()
                            .text_color(rgb(tokens::MUTED))
                            .text_size(px(tokens::CAPTION))
                            .child(format!("MCP · {}", compact_identifier(&peer.fingerprint))),
                    )
                    .child(action_button(
                        "断开",
                        "mcp-disconnect",
                        ButtonKind::Secondary,
                        !self.mcp_ui.busy,
                        Self::mcp_disconnect,
                        cx,
                    )),
            );
        children.push(peer_header.into_any_element());
        if let Some(request) = self
            .mcp_ui
            .request
            .as_ref()
            .filter(|request| request.expires > now_ms())
        {
            children.push(self.render_mcp_request(request, cx));
        } else {
            children.push(self.render_mcp_task(cx));
        }
        if let Some(grant) = &self.mcp_ui.grant {
            children.push(
                mcp_section("mcp-grant")
                    .child(
                        div()
                            .text_size(px(tokens::BODY))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(tokens::TEXT))
                            .child(format!("已授权目录检索 · {} 张", grant.count)),
                    )
                    .child(
                        div()
                            .text_size(px(tokens::CAPTION))
                            .text_color(rgb(tokens::MUTED))
                            .whitespace_normal()
                            .child(format!(
                                "{} · {}",
                                grant.label,
                                format_remaining(grant.expires)
                            )),
                    )
                    .child(action_button(
                        "撤销目录授权",
                        "mcp-revoke-grant",
                        ButtonKind::Danger,
                        !self.mcp_ui.busy,
                        |this, cx| this.mcp_revoke_grant(cx),
                        cx,
                    ))
                    .into_any_element(),
            );
        }
        if !self.mcp_ui.audit.is_empty() {
            let expanded = self.mcp_ui.audit_open;
            children.push(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .border_t_1()
                    .border_color(rgba(tokens::BORDER_RGBA))
                    .pt_2()
                    .child(ask::caption(format!(
                        "访问日志 · 最近 {} 条",
                        self.mcp_ui.audit.len().min(20)
                    )))
                    .child(action_button(
                        if expanded {
                            "收起记录"
                        } else {
                            "查看记录"
                        },
                        "mcp-audit-toggle",
                        ButtonKind::Secondary,
                        true,
                        |app, cx| {
                            app.mcp_ui.audit_open = !app.mcp_ui.audit_open;
                            cx.notify();
                        },
                        cx,
                    ))
                    .into_any_element(),
            );
        }
        if self.mcp_ui.audit_open {
            let mut rows: Vec<AnyElement> = Vec::new();
            for (index, entry) in self.mcp_ui.audit.iter().take(20).enumerate() {
                let selector = format!("mcp-audit-{index}");
                let debug_selector = selector.clone();
                let mut row = div()
                    .min_h(px(tokens::ROW))
                    .id(selector)
                    .debug_selector(move || debug_selector.clone())
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .py(px(4.))
                    .border_b_1()
                    .border_color(rgba(tokens::BORDER_RGBA))
                    .child(
                        div()
                            .text_size(px(tokens::CAPTION))
                            .text_color(rgb(tokens::MUTED))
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
                            .text_size(px(tokens::CODE))
                            .line_height(px(tokens::CODE_LINE))
                            .text_color(rgb(tokens::TEXT))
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

    /// The review card for a read-only selection request. It lists what would
    /// be sent and never sends anything on its own.
    fn render_selection_request(
        &self,
        request: &McpRequestView,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut card = mcp_section("mcp-request")
            .child(
                div()
                    .min_h(px(tokens::ROW))
                    .text_size(px(tokens::TITLE))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(tokens::TEXT))
                    .child(format!(
                        "分享当前选区 · {}",
                        format_remaining(request.expires)
                    )),
            )
            .child(
                div()
                    .w_full()
                    .p_2()
                    .rounded(px(tokens::CONTROL_RADIUS))
                    .bg(rgb(tokens::SIDEBAR))
                    .text_size(px(tokens::BODY))
                    .text_color(rgb(tokens::TEXT))
                    .whitespace_normal()
                    .child(request.text.clone()),
            )
            .child(
                div()
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(tokens::MUTED))
                    .whitespace_normal()
                    .child(if request.include_selected && request.intent.is_some() {
                        "优先分享新选区。没有新选区时，使用选中的已存区域与关联。"
                    } else if request.include_selected {
                        "优先分享新框。没有新框时，使用选中的已存区域与关联。"
                    } else {
                        "仅分享未保存的选区。若要分享已存区域，请让 AI 使用 includeSelected=true。"
                    }),
            );
        if request.intent.is_some() {
            card = card.child(ask::caption(
                "同时允许这次任务在 code/ 下只读检索源码，最长 10 分钟。建议需逐项采纳。",
            ));
            if let Some(task) = self.mcp_ui.task.as_ref() {
                card = card
                    .child(ask::caption("上次任务尚未结束。先结束核对或拒绝本次请求。"))
                    .when(task.answer.is_some() || task.expired(), |d| {
                        d.child(action_button(
                            "结束上次核对",
                            "mcp-prev-close",
                            ButtonKind::Secondary,
                            true,
                            Self::end_mcp_task,
                            cx,
                        ))
                    });
            }
        }
        let mut can_share = false;
        match self.mcp_ui.selection.as_ref() {
            None => {
                card = card.child(
                    div()
                        .text_size(px(tokens::BODY))
                        .text_color(rgb(tokens::MUTED))
                        .child("正在读取当前框选…"),
                );
            }
            Some(preview) => {
                if let Some(snapshot) = preview.snapshot.as_ref() {
                    if let Some(paper) = snapshot.paper.as_ref() {
                        let page = paper
                            .page
                            .map(|page| format!(" · p.{page}"))
                            .unwrap_or_default();
                        card = card.child(
                            div()
                                .text_size(px(tokens::CAPTION))
                                .text_color(rgb(tokens::TEXT))
                                .child(format!("论文 {}{page}", paper.path)),
                        );
                    }
                    let mut rows: Vec<AnyElement> = Vec::new();
                    for item in snapshot.theory_ranges.iter().take(4) {
                        let excerpt = if item.quote.text.trim().is_empty() {
                            "未提取到文字，仅有区域位置。".into()
                        } else {
                            selection_excerpt(&item.quote.text)
                        };
                        rows.push(selection_row(
                            "论文",
                            theory_origin_label(item.origin),
                            &item.label,
                            &item.path,
                            &excerpt,
                        ));
                    }
                    for item in snapshot.code_ranges.iter().take(4) {
                        let excerpt = selection_excerpt(&item.snippet);
                        rows.push(selection_row(
                            "代码",
                            if item.buffer_dirty {
                                "含未保存修改"
                            } else {
                                code_origin_label(item.origin)
                            },
                            &item.label,
                            &item.path,
                            &excerpt,
                        ));
                    }
                    for link in snapshot.links.iter().take(4) {
                        rows.push(selection_row(
                            "关联",
                            link_origin_label(link.origin),
                            &link.label,
                            &link.code.path,
                            &selection_excerpt(&format!("{} {}", link.note, link.code.snippet)),
                        ));
                    }
                    for link in snapshot.frame_links.iter().take(4) {
                        rows.push(selection_row(
                            "连线",
                            "论文框之间",
                            &link.label,
                            &link.from_region_id,
                            &link.to_region_id,
                        ));
                    }
                    if rows.is_empty() {
                        card = card.child(
                            div()
                                .text_size(px(tokens::BODY))
                                .text_color(rgb(tokens::MUTED))
                                .whitespace_normal()
                                .child("请先框选论文或选中代码，再点「重新读取」。"),
                        );
                    } else {
                        card = card.child(
                            div()
                                .id("mcp-selection-list")
                                .w_full()
                                .max_h(px(180.))
                                .min_h(px(0.))
                                .overflow_y_scroll()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .children(rows),
                        );
                    }
                    match preview.encoded.as_ref() {
                        Ok((_, text)) => {
                            can_share = !snapshot.empty
                                && request.expires > now_ms()
                                && !preview.dragging
                                && (request.intent.is_none() || self.mcp_ui.task.is_none());
                            card = card.child(
                                div()
                                    .text_size(px(tokens::CAPTION))
                                    .text_color(rgb(tokens::MUTED))
                                    .whitespace_normal()
                                    .child(if request.intent.is_some() {
                                        "分享内容含路径、选区原文、相关代码片段和批注。上方为摘要。".into()
                                    } else {
                                        format!("本次发送 {} 字节，包含路径、选区原文、相关代码片段和批注。上方为摘要。", text.len())
                                    }),
                            );
                            if preview.dragging {
                                card = card.child(
                                    div()
                                        .text_size(px(tokens::CAPTION))
                                        .text_color(rgb(tokens::WARN))
                                        .child("框选还在进行中，松开鼠标后再分享。"),
                                );
                            }
                        }
                        Err(reason) => {
                            card = card.child(
                                div()
                                    .text_size(px(tokens::BODY))
                                    .text_color(rgb(tokens::DANGER))
                                    .whitespace_normal()
                                    .child(reason.clone()),
                            );
                        }
                    }
                }
                if preview.snapshot.is_none() {
                    if let Err(reason) = preview.encoded.as_ref() {
                        card = card.child(
                            div()
                                .text_size(px(tokens::BODY))
                                .text_color(rgb(tokens::DANGER))
                                .whitespace_normal()
                                .child(reason.clone()),
                        );
                    }
                }
            }
        }
        card.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .flex_wrap()
                .gap_2()
                .child(action_button(
                    "重新读取",
                    "mcp-review",
                    ButtonKind::Secondary,
                    !self.mcp_ui.busy,
                    |this, cx| this.mcp_resample_selection(cx),
                    cx,
                ))
                .child(action_button(
                    if can_share {
                        if request.intent.is_some() {
                            "分享并分析"
                        } else {
                            "分享当前框选"
                        }
                    } else {
                        "无可分享框选"
                    },
                    "mcp-share",
                    ButtonKind::Primary,
                    !self.mcp_ui.busy && can_share,
                    |this, cx| this.mcp_share_selection(cx),
                    cx,
                ))
                .child(action_button(
                    "拒绝本次",
                    "mcp-decline",
                    ButtonKind::Secondary,
                    !self.mcp_ui.busy,
                    |this, cx| this.mcp_decline(cx),
                    cx,
                )),
        )
        .into_any_element()
    }

    fn render_mcp_request(&self, request: &McpRequestView, cx: &mut Context<Self>) -> AnyElement {
        if request.method == "current_selection" {
            return self.render_selection_request(request, cx);
        }
        let mut card = mcp_section("mcp-request")
            .child(
                div()
                    .min_h(px(tokens::ROW))
                    .text_size(px(tokens::TITLE))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(tokens::TEXT))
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
                    .rounded(px(tokens::CONTROL_RADIUS))
                    .bg(rgb(tokens::SIDEBAR))
                    .text_size(px(tokens::BODY))
                    .text_color(rgb(tokens::TEXT))
                    .whitespace_normal()
                    .child(request.text.clone()),
            );
        if let Some(region_id) = &request.region_id {
            card = card.child(
                div()
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(tokens::MUTED))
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
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(tokens::MUTED))
                    .whitespace_normal()
                    .child(if choices.dictionary {
                        "只发送勾选的符号、变量、维度及释义正文，最多 8 条。请检查正文是否含私人笔记，发出后无法收回。"
                    } else {
                        "只发送勾选的卡片标题和正文，最多 8 张。资料发出后无法收回。"
                    }),
            );
            if rows.is_empty() {
                card = card.child(
                    div()
                        .text_size(px(tokens::BODY))
                        .text_color(rgb(tokens::MUTED))
                        .child(if choices.dictionary {
                            "该区域没有已确认的匹配释义。"
                        } else {
                            "当前没有可分享的匹配卡片。"
                        }),
                );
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
                            .flex_none()
                            .min_h(px(tokens::ROW))
                            .bg(rgb(if selected {
                                tokens::ACCENT_SOFT
                            } else {
                                tokens::PANEL
                            }))
                            .border_b_1()
                            .border_color(rgba(tokens::BORDER_RGBA))
                            .when(can_toggle, |this| {
                                this.cursor_pointer()
                                    .hover(|style| style.bg(rgba(tokens::HOVER_RGBA)))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.mcp_toggle_material(id.clone(), cx);
                                    }))
                            })
                            .child(
                                div()
                                    .w(px(16.))
                                    .text_size(px(tokens::BODY))
                                    .text_color(rgb(tokens::ACCENT))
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
                                            .text_size(px(tokens::BODY))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(rgb(tokens::TEXT))
                                            .whitespace_normal()
                                            .child(row.title.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(tokens::CAPTION))
                                            .text_color(rgb(tokens::TEXT))
                                            .whitespace_normal()
                                            .child(row.text.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(tokens::CAPTION))
                                            .text_color(rgb(tokens::MUTED))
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
                    .flex_wrap()
                    .gap_2()
                    .child(action_button(
                        format!(
                            "仅分享选中的 {selected_count} {}",
                            if choices.dictionary { "条" } else { "张" }
                        ),
                        "mcp-share",
                        ButtonKind::Primary,
                        !self.mcp_ui.busy && selected_count > 0,
                        |this, cx| this.mcp_share_selected(cx),
                        cx,
                    ))
                    .child(action_button(
                        "拒绝本次",
                        "mcp-decline",
                        ButtonKind::Secondary,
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
                    .flex_wrap()
                    .gap_2()
                    .child(action_button(
                        "本机查看候选",
                        "mcp-review",
                        ButtonKind::Primary,
                        !self.mcp_ui.busy,
                        |this, cx| this.mcp_review(cx),
                        cx,
                    ))
                    .child(action_button(
                        "拒绝本次",
                        "mcp-decline",
                        ButtonKind::Secondary,
                        !self.mcp_ui.busy,
                        |this, cx| this.mcp_decline(cx),
                        cx,
                    )),
            );
        }
        card.into_any_element()
    }

    pub(super) fn toggle_mcp_dock(&mut self, cx: &mut Context<Self>) {
        self.mcp_ui.open = !self.mcp_ui.open;
        if !self.mcp_ui.open {
            self.mcp_ui.field.clear_input_focus();
        }
        cx.notify();
    }

    /// The right-hand dock that hosts the external-client access panel.
    pub(super) fn render_mcp_dock(&self, cx: &mut Context<Self>) -> AnyElement {
        let (status_label, status_color) = if self.mcp_connection_allowed() {
            self.mcp_ui.status_summary()
        } else {
            ("已停用", tokens::MUTED)
        };
        let header = div()
            .id("mcp-header")
            .debug_selector(|| "mcp-header".to_string())
            .flex_none()
            .h(px(tokens::BAR))
            .px_3()
            .flex()
            .flex_row()
            .items_center()
            .gap_2()
            .border_b_1()
            .border_color(rgba(tokens::BORDER_RGBA))
            .bg(rgb(tokens::SIDEBAR))
            .child(
                div()
                    .text_size(px(tokens::TITLE))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(tokens::TEXT))
                    .child("问 AI"),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_1()
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(status_color))
                    .child(
                        div()
                            .w(px(8.))
                            .h(px(8.))
                            .rounded_full()
                            .bg(rgb(status_color)),
                    )
                    .child(status_label),
            )
            .child(div().flex_1())
            .child(super::design::controls::press_button(
                div()
                    .id("mcp-collapse")
                    .debug_selector(|| "mcp-collapse".into())
                    .role(gpui::Role::Button)
                    .aria_label("收起问 AI 面板")
                    .h(px(28.))
                    .px_2()
                    .flex()
                    .items_center()
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(tokens::MUTED))
                    .rounded(px(tokens::CONTROL_RADIUS))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgba(tokens::HOVER_RGBA)))
                    .child("收起"),
                cx.listener(|app, _, window, cx| {
                    cx.stop_propagation();
                    if !app.guard_navigation_composition(window, cx) {
                        app.toggle_mcp_dock(cx);
                        if app.mcp_focus.is_focused(window) {
                            window.focus(&app.root_focus, cx);
                        }
                    }
                }),
            ));
        div()
            .id("mcp-dock")
            .debug_selector(|| "mcp-dock".to_string())
            .w(px(MCP_DOCK_WIDTH))
            .max_w(relative(0.95))
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(rgb(tokens::PANEL))
            .border_l_1()
            .border_color(rgba(tokens::BORDER_RGBA))
            .child(header)
            .child(
                div()
                    .id("mcp-panel")
                    .track_scroll(&self.mcp_ui.scroll)
                    .debug_selector(|| "mcp-panel".to_string())
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .p_3()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .bg(rgb(tokens::PANEL))
                    .child(self.render_mcp_access(cx)),
            )
            .into_any_element()
    }

    pub(super) fn reset_mcp_for_project(&mut self) {
        self.shutdown_mcp();
        self.mcp_generation = self.mcp_generation.wrapping_add(1);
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
        let generation = self.mcp_generation;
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
                    if app.mcp_generation != generation || app.mcp_ui.runtime_token != runtime {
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
            McpEvent::Task { runtime, job } => {
                if runtime == self.mcp_ui.runtime_token {
                    self.mcp_ui.busy = false;
                    self.mcp_ui.error = None;
                    self.mcp_ui.status = None;
                    if job.as_ref().is_some_and(|task| {
                        self.mcp_ui
                            .request
                            .as_ref()
                            .is_some_and(|r| r.id == task.id)
                    }) {
                        self.mcp_ui.request = None;
                        self.mcp_ui.selection = None;
                    }
                    self.mcp_ui.task = job.map(ask::TaskState::new);
                    cx.notify();
                }
                true
            }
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
                    self.mcp_ui.selection = None;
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
        self.mcp_ui.task = None;
        self.mcp_ui.request = None;
        self.mcp_ui.choices = None;
        self.mcp_ui.selection = None;
        self.mcp_ui.selected.clear();
        self.mcp_ui.grant = None;
        self.mcp_ui.heartbeat = 0;
        self.mcp_ui.last_sequence = 0;
        self.mcp_ui.last_audit_seq = 0;
        self.mcp_ui.audit_open = false;
        self.mcp_ui.scroll.set_offset(point(px(0.), px(0.)));
    }

    #[allow(clippy::unnecessary_sort_by)] // debt: 与 Reverse 等价改写后再去掉
    fn mcp_apply_snapshot(&mut self, snapshot: DesktopSnapshot) {
        self.mcp_apply_task(snapshot.job.as_ref());
        self.mcp_ui.heartbeat = snapshot.time.max(1);
        self.mcp_ui.last_sequence = snapshot.sequence;
        let request = snapshot.request.map(|request| McpRequestView {
            id: request.id,
            text: request.text,
            method: request.method,
            region_id: request.region_id,
            include_selected: request.include_selected,
            intent: request.intent,
            expires: request.expires,
        });
        let request_changed = request.as_ref().map(|item| item.id.as_str())
            != self.mcp_ui.request.as_ref().map(|item| item.id.as_str());
        if request_changed {
            self.mcp_ui.scroll.set_offset(point(px(0.), px(0.)));
            self.mcp_ui.choices = None;
            self.mcp_ui.selection = None;
            self.mcp_ui.selected.clear();
            if self.mcp_ui.request.is_some() {
                self.mcp_ui.status = None;
            }
        }
        self.mcp_ui.request = request;
        if request_changed
            && self
                .mcp_ui
                .request
                .as_ref()
                .is_some_and(|request| request.method == "current_selection")
        {
            self.mcp_sample_selection();
        }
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
        let generation = self.mcp_generation;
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
                if app.mcp_generation != generation || app.mcp_ui.operation != operation {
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
        if !self.mcp_connection_allowed() {
            self.mcp_ui.busy = false;
            self.mcp_ui.status = None;
            self.mcp_ui.error = Some("已在设置中停用 MCP 外部连接。".to_string());
            cx.notify();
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
        let name = if self.mcp_ui.name.trim().is_empty() {
            "外部 AI".to_owned()
        } else {
            self.mcp_ui.name.trim().to_string()
        };
        if name.chars().count() > 60 {
            self.mcp_ui.error = Some("连接名称不能超过 60 个字符。".to_string());
            cx.notify();
            return;
        }
        self.mcp_ui.operation = self.mcp_ui.operation.wrapping_add(1);
        let operation = self.mcp_ui.operation;
        let generation = self.mcp_generation;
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
                let stale = app.mcp_generation != generation || app.mcp_ui.operation != operation;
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
        if self
            .mcp_ui
            .request
            .as_ref()
            .is_some_and(|request| request.method == "current_selection")
        {
            self.mcp_resample_selection(cx);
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

    fn mcp_requested_snapshot(&self) -> Result<CurrentSelectionSnapshot, String> {
        let request = self.mcp_ui.request.as_ref().ok_or("请求已结束。")?;
        if request.intent.is_some() {
            self.analysis_selection_snapshot(request.include_selected)
        } else {
            self.current_selection_snapshot(request.include_selected)
        }
    }

    /// Re-read the selection for the review card without sending anything.
    fn mcp_sample_selection(&mut self) {
        let intent = self.mcp_ui.request.as_ref().and_then(|r| r.intent);
        self.mcp_ui.selection = Some(match self.mcp_requested_snapshot() {
            Ok(snapshot) => SelectionPreview {
                encoded: (match intent {
                    Some(intent) if !snapshot.empty => {
                        SelectionTask::check_input(intent, &snapshot)
                    }
                    _ => Ok(()),
                })
                .and_then(|_| encode_selection_material(&snapshot)),
                dragging: self.selection_is_dragging(),
                snapshot: Some(snapshot),
            },
            Err(reason) => SelectionPreview {
                snapshot: None,
                dragging: self.selection_is_dragging(),
                encoded: Err(reason),
            },
        });
    }

    /// A drag still in progress is not a selection the user has finished.
    fn selection_is_dragging(&self) -> bool {
        self.editor_selecting
            || self
                .reading_pair
                .as_ref()
                .and_then(|pair| pair.draft_snapshot())
                .is_some_and(|draft| draft.dragging)
    }

    fn mcp_resample_selection(&mut self, cx: &mut Context<Self>) {
        if self.mcp_ui.busy {
            return;
        }
        self.mcp_sample_selection();
        self.mcp_ui.error = None;
        cx.notify();
    }

    fn mcp_share_selection(&mut self, cx: &mut Context<Self>) {
        if self.mcp_ui.busy {
            return;
        }
        let Some(request) = self
            .mcp_ui
            .request
            .as_ref()
            .filter(|request| {
                request.method == "current_selection"
                    && request.expires > now_ms()
                    && !self.selection_is_dragging()
            })
            .cloned()
        else {
            self.mcp_ui.error = Some(
                if self.selection_is_dragging() {
                    "松开鼠标、结束框选后再分享。"
                } else {
                    "框选请求已过期，请等待客户端重新发起。"
                }
                .to_string(),
            );
            cx.notify();
            return;
        };
        let same = self.mcp_ui.selection.as_ref().is_some_and(|preview| {
            !preview.dragging
                && preview.snapshot.as_ref().is_some_and(|frozen| {
                    !frozen.empty
                        && self.mcp_requested_snapshot().is_ok_and(|mut current| {
                            current.captured_at = frozen.captured_at;
                            current == *frozen
                        })
                })
        });
        if !same {
            self.mcp_sample_selection();
            self.mcp_ui.error = Some("选区或文件已变化，尚未发送。请核对新内容后再分享。".into());
            cx.notify();
            return;
        }
        let encoded = match self.mcp_ui.selection.as_ref() {
            Some(preview) => preview.encoded.clone(),
            None => Err("请先重新读取当前框选。".to_string()),
        };
        let (title, text) = match encoded {
            Ok(encoded) => encoded,
            Err(reason) => {
                self.mcp_ui.error = Some(reason);
                cx.notify();
                return;
            }
        };
        if text.len() > 65_536 {
            self.mcp_ui.error = Some("本次框选超过 64 KiB，请缩小框选范围。".to_string());
            cx.notify();
            return;
        }
        if let Some(intent) = request.intent {
            if self.mcp_ui.task.is_some() || !self.mcp_connection_allowed() {
                return;
            }
            let Some(frozen) = self
                .mcp_ui
                .selection
                .as_ref()
                .and_then(|p| p.snapshot.clone())
            else {
                return;
            };
            match SelectionTask::new(intent, frozen) {
                Ok(mut job) => {
                    job.id = request.id;
                    self.mcp_ui.busy = true;
                    self.mcp_ui.error = None;
                    self.mcp_send_command(
                        McpCommand::Dispatch(Box::new(job), Some(DesktopMaterial { title, text })),
                        cx,
                    );
                }
                Err(error) => self.mcp_ui.error = Some(error),
            }
            cx.notify();
            return;
        }
        let message = format!("已分享当前框选：{title}");
        self.mcp_ui.busy = true;
        self.mcp_ui.error = None;
        self.mcp_ui.status = Some("正在发送当前框选…".to_string());
        self.mcp_send_command(
            McpCommand::Share {
                request_id: request.id,
                rows: vec![DesktopMaterial { title, text }],
                message,
            },
            cx,
        );
        cx.notify();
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

fn selection_excerpt(text: &str) -> String {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() > 60 {
        let mut clipped = collapsed.chars().take(60).collect::<String>();
        clipped.push('…');
        clipped
    } else {
        collapsed
    }
}

fn selection_row(kind: &str, origin: &str, label: &str, path: &str, excerpt: &str) -> AnyElement {
    div()
        .w_full()
        .p_2()
        .flex()
        .flex_col()
        .gap(px(2.))
        .min_h(px(tokens::ROW))
        .flex_none()
        .border_b_1()
        .border_color(rgba(tokens::BORDER_RGBA))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_1()
                .child(
                    div()
                        .text_size(px(tokens::CAPTION))
                        .text_color(rgb(tokens::ACCENT))
                        .child(format!("{kind} · {origin}")),
                )
                .child(
                    div()
                        .min_w(px(0.))
                        .flex_1()
                        .text_size(px(tokens::BODY))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(tokens::TEXT))
                        .whitespace_normal()
                        .child(label.to_string()),
                ),
        )
        .child(
            div()
                .text_size(px(tokens::CAPTION))
                .text_color(rgb(tokens::MUTED))
                .whitespace_normal()
                .child(path.to_string()),
        )
        .when(!excerpt.trim().is_empty(), |this| {
            this.child(
                div()
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(tokens::TEXT))
                    .whitespace_normal()
                    .child(excerpt.to_string()),
            )
        })
        .into_any_element()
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

/// Width of the right-hand dock that hosts the external-client access panel.
pub(super) const MCP_DOCK_WIDTH: f32 = 380.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum McpField {
    Receipt,
    Name,
}

#[derive(Clone, Default)]
pub(super) struct McpFieldState {
    pub(super) active: Option<McpField>,
    pub(super) cursor: usize,
    pub(super) anchor: Option<usize>,
    pub(super) marked_range: Option<Range<usize>>,
    pub(super) last_layout: Option<ShapedLine>,
    pub(super) last_bounds: Option<Bounds<gpui::Pixels>>,
}

impl McpFieldState {
    pub(super) fn clear_input_focus(&mut self) {
        self.active = None;
        self.cursor = 0;
        self.anchor = None;
        self.marked_range = None;
        self.last_layout = None;
        self.last_bounds = None;
    }
}

fn mcp_field_placeholder(field: McpField) -> String {
    match field {
        McpField::Receipt => "粘贴 heron_pair_desktop 返回的 JSON".to_string(),
        McpField::Name => "连接名称（可选）".to_string(),
    }
}

fn sanitize_single_line(text: &str) -> String {
    text.chars()
        .map(|character| match character {
            '\r' | '\n' | '\t' => ' ',
            other => other,
        })
        .collect()
}

fn clamp_char_boundary(text: &str, mut index: usize) -> usize {
    index = index.min(text.len());
    while index > 0 && !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}

impl HeronApp {
    fn mcp_field_text(&self, field: McpField) -> Option<&str> {
        match field {
            McpField::Receipt => Some(&self.mcp_ui.receipt),
            McpField::Name => Some(&self.mcp_ui.name),
        }
    }

    fn mcp_field_text_mut(&mut self, field: McpField) -> &mut String {
        match field {
            McpField::Receipt => &mut self.mcp_ui.receipt,
            McpField::Name => &mut self.mcp_ui.name,
        }
    }

    fn mcp_selection_bytes(&self, text: &str) -> Option<Range<usize>> {
        let cursor = clamp_char_boundary(text, self.mcp_ui.field.cursor);
        let anchor = self
            .mcp_ui
            .field
            .anchor
            .map(|anchor| clamp_char_boundary(text, anchor))?;
        (anchor != cursor).then(|| anchor.min(cursor)..anchor.max(cursor))
    }

    /// The field `Tab` cycles through: the receipt line while the panel is
    /// unpaired, the connection name once the fingerprint has been checked.
    fn mcp_text_fields(&self) -> Vec<McpField> {
        if self.mcp_ui.connected.is_some() {
            Vec::new()
        } else if self.mcp_ui.checked.is_some() {
            vec![McpField::Name]
        } else {
            vec![McpField::Receipt]
        }
    }

    fn cycle_mcp_field(&mut self, direction: isize, window: &mut Window, cx: &mut Context<Self>) {
        let fields = self.mcp_text_fields();
        if fields.is_empty() {
            return;
        }
        let current = self
            .mcp_ui
            .field
            .active
            .and_then(|active| fields.iter().position(|field| *field == active))
            .unwrap_or(0) as isize;
        let next = (current + direction).rem_euclid(fields.len() as isize) as usize;
        self.focus_mcp_field(fields[next], window, cx);
    }

    fn focus_mcp_field(&mut self, field: McpField, window: &mut Window, cx: &mut Context<Self>) {
        if self.mcp_ui.field.active != Some(field) {
            let length = self.mcp_field_text(field).map_or(0, |text| text.len());
            self.mcp_ui.field.cursor = length;
            self.mcp_ui.field.anchor = None;
            self.mcp_ui.field.marked_range = None;
            self.mcp_ui.field.last_layout = None;
            self.mcp_ui.field.last_bounds = None;
        }
        self.mcp_ui.field.active = Some(field);
        window.focus(&self.mcp_focus, cx);
        window.request_virtual_keyboard();
        window.notify_text_input_changed(&self.mcp_focus);
        window.notify_text_selection_changed(&self.mcp_focus);
        cx.notify();
    }

    pub(super) fn mcp_text_for_range(
        &self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
    ) -> Option<String> {
        let field = self.mcp_ui.field.active?;
        let text = self.mcp_field_text(field)?;
        let start = clamp_char_boundary(text, offset_from_utf16(text, range_utf16.start));
        let end = clamp_char_boundary(text, offset_from_utf16(text, range_utf16.end)).max(start);
        actual_range.replace(offset_to_utf16(text, start)..offset_to_utf16(text, end));
        text.get(start..end).map(str::to_string)
    }

    pub(super) fn mcp_selection_for_input(&self) -> Option<UTF16Selection> {
        let field = self.mcp_ui.field.active?;
        let text = self.mcp_field_text(field)?;
        let cursor = clamp_char_boundary(text, self.mcp_ui.field.cursor);
        let anchor = self
            .mcp_ui
            .field
            .anchor
            .map(|anchor| clamp_char_boundary(text, anchor))
            .unwrap_or(cursor);
        let (start, end, reversed) = if anchor <= cursor {
            (anchor, cursor, false)
        } else {
            (cursor, anchor, true)
        };
        Some(UTF16Selection {
            range: offset_to_utf16(text, start)..offset_to_utf16(text, end),
            reversed,
        })
    }

    pub(super) fn mcp_marked_text_range(&self) -> Option<Range<usize>> {
        let field = self.mcp_ui.field.active?;
        let text = self.mcp_field_text(field)?;
        self.mcp_ui.field.marked_range.as_ref().map(|range| {
            let start = clamp_char_boundary(text, range.start);
            let end = clamp_char_boundary(text, range.end).max(start);
            offset_to_utf16(text, start)..offset_to_utf16(text, end)
        })
    }

    pub(super) fn mcp_unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.mcp_ui.field.marked_range.take().is_some() {
            window.notify_text_input_changed(&self.mcp_focus);
            cx.notify();
        }
    }

    fn replace_mcp_range(
        &mut self,
        start: usize,
        end: usize,
        replacement: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(field) = self.mcp_ui.field.active else {
            return;
        };
        let current = self.mcp_field_text(field).unwrap_or_default().to_string();
        let start = clamp_char_boundary(&current, start.min(current.len()));
        let end = clamp_char_boundary(&current, end.min(current.len())).max(start);
        let replacement = sanitize_single_line(replacement);
        self.mcp_field_text_mut(field)
            .replace_range(start..end, &replacement);
        self.mcp_ui.field.cursor = start + replacement.len();
        self.mcp_ui.field.anchor = None;
        self.mcp_ui.field.marked_range = None;
        self.mcp_ui.error = None;
        window.notify_text_input_changed(&self.mcp_focus);
        window.notify_text_selection_changed(&self.mcp_focus);
        cx.notify();
    }

    pub(super) fn mcp_replace_input_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(field) = self.mcp_ui.field.active else {
            return;
        };
        let Some(text) = self.mcp_field_text(field).map(str::to_string) else {
            return;
        };
        let (start, end) = if let Some(range) = range_utf16 {
            (
                clamp_char_boundary(&text, offset_from_utf16(&text, range.start)),
                clamp_char_boundary(&text, offset_from_utf16(&text, range.end)),
            )
        } else if let Some(marked) = self.mcp_ui.field.marked_range.take() {
            (
                clamp_char_boundary(&text, marked.start),
                clamp_char_boundary(&text, marked.end),
            )
        } else if let Some(selection) = self.mcp_selection_bytes(&text) {
            (selection.start, selection.end)
        } else {
            let cursor = clamp_char_boundary(&text, self.mcp_ui.field.cursor);
            (cursor, cursor)
        };
        self.replace_mcp_range(start, end.max(start), new_text, window, cx);
    }

    pub(super) fn mcp_replace_and_mark_input_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(field) = self.mcp_ui.field.active else {
            return;
        };
        let Some(text) = self.mcp_field_text(field).map(str::to_string) else {
            return;
        };
        let (start, end) = if let Some(range) = range_utf16 {
            (
                clamp_char_boundary(&text, offset_from_utf16(&text, range.start)),
                clamp_char_boundary(&text, offset_from_utf16(&text, range.end)),
            )
        } else if let Some(marked) = self.mcp_ui.field.marked_range.take() {
            (
                clamp_char_boundary(&text, marked.start),
                clamp_char_boundary(&text, marked.end),
            )
        } else if let Some(selection) = self.mcp_selection_bytes(&text) {
            (selection.start, selection.end)
        } else {
            let cursor = clamp_char_boundary(&text, self.mcp_ui.field.cursor);
            (cursor, cursor)
        };
        let sanitized = sanitize_single_line(new_text);
        self.replace_mcp_range(start, end.max(start), &sanitized, window, cx);
        if !sanitized.is_empty() {
            self.mcp_ui.field.marked_range = Some(start..start + sanitized.len());
            if let Some(selected) = new_selected_range_utf16 {
                let relative_start = offset_from_utf16(&sanitized, selected.start);
                let relative_end = offset_from_utf16(&sanitized, selected.end).max(relative_start);
                self.mcp_ui.field.anchor = Some(start + relative_start);
                self.mcp_ui.field.cursor = start + relative_end;
            }
            window.notify_text_input_changed(&self.mcp_focus);
            window.notify_text_selection_changed(&self.mcp_focus);
            cx.notify();
        }
    }

    pub(super) fn mcp_bounds_for_range(
        &self,
        range_utf16: Range<usize>,
        bounds: Bounds<gpui::Pixels>,
    ) -> Option<Bounds<gpui::Pixels>> {
        let field = self.mcp_ui.field.active?;
        let text = self.mcp_field_text(field)?;
        let line = self.mcp_ui.field.last_layout.as_ref()?;
        let display = sanitize_single_line(text);
        if line.text.as_ref() != display.as_str() {
            return None;
        }
        let start = clamp_char_boundary(text, offset_from_utf16(text, range_utf16.start));
        let end = clamp_char_boundary(text, offset_from_utf16(text, range_utf16.end));
        Some(Bounds::from_corners(
            point(bounds.left() + line.x_for_index(start), bounds.top()),
            point(bounds.left() + line.x_for_index(end), bounds.bottom()),
        ))
    }

    pub(super) fn mcp_character_index_for_point(
        &self,
        point: gpui::Point<gpui::Pixels>,
    ) -> Option<usize> {
        let field = self.mcp_ui.field.active?;
        let text = self.mcp_field_text(field)?;
        let line = self.mcp_ui.field.last_layout.as_ref()?;
        let bounds = self.mcp_ui.field.last_bounds?;
        let point = bounds.localize(&point)?;
        let display = sanitize_single_line(text);
        if line.text.as_ref() != display.as_str() {
            return None;
        }
        let utf8_index = clamp_char_boundary(text, line.closest_index_for_x(point.x));
        Some(offset_to_utf16(text, utf8_index))
    }

    pub(super) fn mcp_text_length_utf16(&self) -> usize {
        self.mcp_ui
            .field
            .active
            .and_then(|field| self.mcp_field_text(field))
            .map_or(0, |text| text.encode_utf16().count())
    }

    pub(super) fn mcp_set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(field) = self.mcp_ui.field.active else {
            return;
        };
        let Some(text) = self.mcp_field_text(field).map(str::to_string) else {
            return;
        };
        let start = clamp_char_boundary(&text, offset_from_utf16(&text, range_utf16.start));
        let end = clamp_char_boundary(&text, offset_from_utf16(&text, range_utf16.end));
        self.mcp_ui.field.cursor = end;
        self.mcp_ui.field.anchor = (start != end).then_some(start);
        window.notify_text_selection_changed(&self.mcp_focus);
        cx.notify();
    }

    pub(super) fn mcp_accepts_text_input(&self) -> bool {
        self.mcp_ui.open && self.mcp_ui.field.active.is_some()
    }

    fn move_mcp_cursor(
        &mut self,
        target: usize,
        extend_selection: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(field) = self.mcp_ui.field.active else {
            return;
        };
        let Some(text) = self.mcp_field_text(field).map(str::to_string) else {
            return;
        };
        let new_cursor = clamp_char_boundary(&text, target);
        if extend_selection {
            if self.mcp_ui.field.anchor.is_none() {
                self.mcp_ui.field.anchor =
                    Some(clamp_char_boundary(&text, self.mcp_ui.field.cursor));
            }
        } else {
            self.mcp_ui.field.anchor = None;
        }
        self.mcp_ui.field.cursor = new_cursor;
        self.mcp_ui.field.marked_range = None;
        window.notify_text_selection_changed(&self.mcp_focus);
        cx.notify();
    }

    pub(super) fn on_mcp_key_down(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.mcp_ui.field.active.is_none() || self.mcp_ui.field.marked_range.is_some() {
            return;
        }
        let key = event.keystroke.key.to_ascii_lowercase();
        let modifiers = event.keystroke.modifiers;
        let secondary = if cx.platform_info().is_mac() {
            modifiers.platform
        } else {
            modifiers.control
        };
        if secondary && key == "a" {
            let Some(text) = self
                .mcp_ui
                .field
                .active
                .and_then(|field| self.mcp_field_text(field))
                .map(str::to_string)
            else {
                return;
            };
            self.mcp_ui.field.anchor = Some(0);
            self.mcp_ui.field.cursor = text.len();
            self.mcp_ui.field.marked_range = None;
            window.notify_text_selection_changed(&self.mcp_focus);
            cx.notify();
            cx.stop_propagation();
            return;
        }
        if secondary && matches!(key.as_str(), "c" | "x" | "v") {
            let Some(text) = self
                .mcp_ui
                .field
                .active
                .and_then(|field| self.mcp_field_text(field))
                .map(str::to_string)
            else {
                return;
            };
            let selection = self.mcp_selection_bytes(&text);
            match key.as_str() {
                "c" => {
                    if let Some(range) = selection {
                        if let Some(selected) = text.get(range) {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                selected.to_string(),
                            ));
                        }
                    }
                }
                "x" => {
                    if let Some(range) = selection {
                        self.replace_mcp_range(range.start, range.end, "", window, cx);
                    }
                }
                "v" => {
                    if let Some(pasted) = cx.read_from_clipboard().and_then(|item| item.text()) {
                        let (start, end) = selection.map_or_else(
                            || {
                                let cursor = clamp_char_boundary(&text, self.mcp_ui.field.cursor);
                                (cursor, cursor)
                            },
                            |range| (range.start, range.end),
                        );
                        self.replace_mcp_range(start, end, &pasted, window, cx);
                    }
                }
                _ => {}
            }
            cx.stop_propagation();
            return;
        }
        let Some(text) = self
            .mcp_ui
            .field
            .active
            .and_then(|field| self.mcp_field_text(field))
            .map(str::to_string)
        else {
            return;
        };
        let cursor = clamp_char_boundary(&text, self.mcp_ui.field.cursor);
        let selection = self.mcp_selection_bytes(&text);
        let extend = modifiers.shift;
        match key.as_str() {
            "escape" | "enter" => {
                self.mcp_ui.field.clear_input_focus();
                window.focus(&self.root_focus, cx);
                cx.notify();
            }
            "tab" => self.cycle_mcp_field(if modifiers.shift { -1 } else { 1 }, window, cx),
            "left" => {
                let target = selection.map_or_else(
                    || previous_char_boundary(&text, cursor),
                    |range| range.start,
                );
                self.move_mcp_cursor(target, extend, window, cx);
            }
            "right" => {
                let target =
                    selection.map_or_else(|| next_char_boundary(&text, cursor), |range| range.end);
                self.move_mcp_cursor(target, extend, window, cx);
            }
            "home" => self.move_mcp_cursor(0, extend, window, cx),
            "end" => self.move_mcp_cursor(text.len(), extend, window, cx),
            "backspace" => {
                if let Some(range) = selection {
                    self.replace_mcp_range(range.start, range.end, "", window, cx);
                } else if cursor > 0 {
                    let previous = previous_char_boundary(&text, cursor);
                    self.replace_mcp_range(previous, cursor, "", window, cx);
                }
            }
            "delete" => {
                if let Some(range) = selection {
                    self.replace_mcp_range(range.start, range.end, "", window, cx);
                } else if cursor < text.len() {
                    let next = next_char_boundary(&text, cursor);
                    self.replace_mcp_range(cursor, next, "", window, cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    pub(super) fn render_mcp_input(
        &self,
        field: McpField,
        selector: String,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let active = self.mcp_ui.field.active == Some(field);
        let value = self.mcp_field_text(field).unwrap_or_default().to_string();
        let placeholder = mcp_field_placeholder(field);
        let listener = cx.listener(move |this, _, window, cx| {
            cx.stop_propagation();
            this.focus_mcp_field(field, window, cx);
        });
        let id_selector = selector.clone();
        let debug_selector = selector;
        let mut input = div()
            .id(id_selector)
            .debug_selector(move || debug_selector.clone())
            .h(px(28.))
            .w_full()
            .px_2()
            .flex()
            .items_center()
            .rounded(px(tokens::CONTROL_RADIUS))
            .border_1()
            .border_color(if active {
                rgb(tokens::ACCENT)
            } else {
                rgba(tokens::BORDER_RGBA)
            })
            .bg(rgb(tokens::PANEL))
            .text_size(px(tokens::BODY))
            .text_color(rgb(tokens::TEXT))
            .cursor(CursorStyle::IBeam)
            .on_mouse_down(MouseButton::Left, listener);
        if active {
            input = input
                .track_focus(&self.mcp_focus)
                .on_key_down(cx.listener(Self::on_mcp_key_down))
                .child(McpInputElement {
                    app: cx.entity(),
                    field,
                });
        } else if value.is_empty() {
            input = input.child(
                div()
                    .text_size(px(tokens::BODY))
                    .text_color(rgb(tokens::DISABLED))
                    .child(placeholder),
            );
        } else {
            input = input.child(
                div()
                    .min_w(px(0.))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .truncate()
                    .text_size(px(tokens::BODY))
                    .text_color(rgb(tokens::TEXT))
                    .child(sanitize_single_line(&value)),
            );
        }
        input.into_any_element()
    }
}

struct McpInputElement {
    app: Entity<HeronApp>,
    field: McpField,
}

struct McpInputPrepaint {
    line: ShapedLine,
    selection: Option<PaintQuad>,
    cursor: PaintQuad,
    scroll_x: gpui::Pixels,
}

impl Element for McpInputElement {
    type RequestLayoutState = ();
    type PrepaintState = McpInputPrepaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut gpui::App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = window.line_height().max(px(22.)).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<gpui::Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut gpui::App,
    ) -> Self::PrepaintState {
        let app = self.app.read(cx);
        let style = window.text_style();
        let text = app
            .mcp_field_text(self.field)
            .unwrap_or_default()
            .to_string();
        let placeholder = mcp_field_placeholder(self.field);
        let display_text: SharedString = if text.is_empty() {
            placeholder.into()
        } else {
            sanitize_single_line(&text).into()
        };
        let display_color = if text.is_empty() {
            rgb(tokens::DISABLED).into()
        } else {
            style.color
        };
        let run = TextRun {
            len: display_text.len(),
            font: style.font(),
            color: display_color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let font_pixels = style.font_size.to_pixels(window.rem_size());
        let line = window
            .text_system()
            .shape_line(display_text, font_pixels, &[run], None);
        let cursor_index = if text.is_empty() {
            0
        } else {
            clamp_char_boundary(&text, app.mcp_ui.field.cursor)
        };
        let cursor_x = line.x_for_index(cursor_index);
        let max_visible_x = (bounds.size.width - px(12.)).max(px(0.));
        let scroll_x = if cursor_x > max_visible_x {
            cursor_x - max_visible_x
        } else {
            px(0.)
        };
        let visible_cursor_x = (cursor_x - scroll_x).max(px(0.));
        let cursor = fill(
            Bounds::new(
                point(bounds.left() + visible_cursor_x, bounds.top() + px(2.)),
                size(px(1.5), bounds.size.height - px(4.)),
            ),
            rgb(tokens::ACCENT),
        );
        let selection = if text.is_empty() {
            None
        } else {
            app.mcp_selection_bytes(&text)
                .filter(|range| range.end > range.start)
                .and_then(|range| {
                    let start_x = (line.x_for_index(range.start) - scroll_x).max(px(0.));
                    let end_x = (line.x_for_index(range.end) - scroll_x).max(start_x);
                    (end_x > start_x).then(|| {
                        fill(
                            Bounds::from_corners(
                                point(bounds.left() + start_x, bounds.top() + px(2.)),
                                point(bounds.left() + end_x, bounds.bottom() - px(2.)),
                            ),
                            rgba((tokens::ACCENT << 8) | 51),
                        )
                    })
                })
        };
        McpInputPrepaint {
            line,
            selection,
            cursor,
            scroll_x,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<gpui::Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut gpui::App,
    ) {
        let focus_handle = self.app.read(cx).mcp_focus.clone();
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.app.clone()),
            cx,
        );
        if let Some(selection) = &prepaint.selection {
            window.paint_quad(selection.clone());
        }
        prepaint
            .line
            .paint(
                point(bounds.left() - prepaint.scroll_x, bounds.top()),
                bounds.size.height,
                gpui::TextAlign::Left,
                None,
                window,
                cx,
            )
            .ok();
        let focused = focus_handle.is_focused(window);
        if focused {
            window.paint_quad(prepaint.cursor.clone());
        }
        let line = prepaint.line.clone();
        self.app.update(cx, |app, _| {
            app.mcp_ui.field.last_layout = Some(line);
            app.mcp_ui.field.last_bounds = Some(bounds);
            if !focused && app.mcp_ui.field.marked_range.is_some() {
                app.mcp_ui.field.marked_range = None;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::method_label;

    #[test]
    fn every_method_has_its_own_readable_label() {
        assert_eq!(method_label("keyword"), "关键词检索");
        assert_eq!(method_label("related"), "关联检索");
        assert_eq!(method_label("semantic"), "语义检索");
        // Lead decision: the selection card must not fall back to a library label.
        assert_eq!(method_label("current_selection"), "当前框选读取");
        assert_ne!(method_label("current_selection"), method_label("keyword"));
        assert_ne!(method_label("current_selection"), "资料检索");
        assert_eq!(method_label("something-else"), "资料检索");
    }
}
