//! `mcp.rs` 拆出的配对面板渲染。

use super::super::widgets::action_button;
use super::super::{code_font, HeronApp};
use super::*;
impl HeronApp {
    pub(crate) fn render_mcp_access(&self, cx: &mut Context<Self>) -> AnyElement {
        let state = &self.mcp_ui;
        let panel = div()
            .id("mcp-access")
            .debug_selector(|| "mcp-access".to_string())
            .w_full()
            .flex_none()
            .flex()
            .flex_col()
            .gap_2();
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

    pub(crate) fn render_mcp_pairing(&self, cx: &mut Context<Self>) -> AnyElement {
        let can_identify = !self.mcp_ui.busy
            && !self.mcp_ui.receipt.trim().is_empty()
            && self.mcp_connection_allowed();
        mcp_section("mcp-pairing")
            .child(ask::section_title("会话配对"))
            .child(ask::caption(
                "将指令发给 AI，粘贴完整 JSON 回复。两分钟内有效。",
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

    pub(crate) fn render_mcp_checked(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(peer) = &self.mcp_ui.checked else {
            return div().into_any_element();
        };
        let can_connect = !self.mcp_ui.busy && self.mcp_connection_allowed();
        let mut card = mcp_section("mcp-checked")
            .child(
                div()
                    .debug_selector(|| "mcp-summary".to_string())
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
                    .font_family(code_font())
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
                    .font_family(code_font())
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

    pub(crate) fn render_mcp_connected(&self, cx: &mut Context<Self>) -> AnyElement {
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
                            .font_family(code_font())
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
}
