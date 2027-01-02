//! `mcp.rs` 拆出的共享与撤销动作部分。

use super::super::{design, HeronApp};
use super::*;
impl HeronApp {
    pub(crate) fn toggle_mcp_dock(&mut self, cx: &mut Context<Self>) {
        self.mcp_ui.open = !self.mcp_ui.open;
        if !self.mcp_ui.open {
            self.mcp_ui.field.clear_input_focus();
        }
        cx.notify();
    }

    /// The right-hand dock that hosts the external-client access panel.
    pub(crate) fn render_mcp_dock(&self, cx: &mut Context<Self>) -> AnyElement {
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
            .bg(rgb(tokens::PANEL))
            .child(
                div()
                    .text_size(px(tokens::BODY))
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
                            .w(px(6.))
                            .h(px(6.))
                            .rounded_full()
                            .bg(rgb(status_color)),
                    )
                    .child(status_label),
            )
            .child(div().flex_1())
            .child(design::controls::press_button(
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

    pub(crate) fn reset_mcp_for_project(&mut self) {
        self.shutdown_mcp();
        self.mcp_generation = self.mcp_generation.wrapping_add(1);
        self.mcp_ui = McpUiState::default();
    }

    pub(crate) fn shutdown_mcp(&mut self) {
        self.mcp_ui.operation = self.mcp_ui.operation.wrapping_add(1);
        self.mcp_ui.runtime_token = 0;
        if let Some(worker) = self.mcp_ui.worker.take() {
            worker.stop();
        }
    }

    pub(crate) fn mcp_install_channel(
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
            offer_expires: 0,
        };
        let worker = match spawn_mcp_worker(channel, runtime, mcp_error_message) {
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
        self.mcp_ui.confirm_disconnect = false;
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

    pub(crate) fn mcp_handle_event(&mut self, event: McpEvent, cx: &mut Context<Self>) -> bool {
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

    pub(crate) fn mcp_clear_connection(&mut self) {
        self.mcp_ui.runtime_token = 0;
        self.mcp_ui.busy = false;
        self.mcp_ui.confirm_disconnect = false;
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
    pub(crate) fn mcp_apply_snapshot(&mut self, snapshot: DesktopSnapshot) {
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
}
