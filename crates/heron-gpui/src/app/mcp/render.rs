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
                "按顺序完成三步。配对信息两分钟内有效，过期后让 AI 重新生成即可。",
            ))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_start()
                    .gap_2()
                    .child(pairing_step_badge("1"))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(ask::section_title("让外部 AI 生成配对信息"))
                            .child(ask::caption(
                                "在外部 AI 的 Heron MCP 会话里调用 heron_pair_desktop，等它返回一段 JSON。",
                            ))
                            .child(action_button(
                                "复制配对指令",
                                "mcp-copy-pair",
                                ButtonKind::Primary,
                                !self.mcp_ui.busy && self.mcp_connection_allowed(),
                                Self::copy_mcp_pairing,
                                cx,
                            )),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_start()
                    .gap_2()
                    .child(pairing_step_badge("2"))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(ask::section_title("粘贴完整 JSON"))
                            .child(ask::caption(
                                "粘贴 AI 返回的原始 JSON。不要只复制其中一段，也不要改动字段。",
                            ))
                            .child(self.render_mcp_input(
                                McpField::Receipt,
                                "mcp-receipt-input".into(),
                                cx,
                            )),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_start()
                    .gap_2()
                    .child(pairing_step_badge("3"))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(ask::section_title("在 Heron 核对身份"))
                            .child(ask::caption(
                                "核对后会显示项目和完整指纹；与客户端比对一致后再连接。",
                            ))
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
                            )),
                    ),
            )
            .into_any_element()
    }

    pub(crate) fn render_mcp_checked(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(peer) = &self.mcp_ui.checked else {
            return div().into_any_element();
        };
        let can_connect = !self.mcp_ui.busy && self.mcp_connection_allowed();
        let expired = peer.offer_expires > 0 && peer.offer_expires <= now_ms();
        let project = peer.project.clone();
        let fingerprint = peer.fingerprint.clone();
        let project_for_copy = project.clone();
        let fingerprint_for_copy = fingerprint.clone();
        let mut card = mcp_section("mcp-checked")
            .child(
                div()
                    .debug_selector(|| "mcp-summary".to_string())
                    .text_size(px(tokens::BODY))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(tokens::TEXT))
                    .child("已核对 · 与客户端比对身份"),
            )
            .child(
                div()
                    .debug_selector(|| "mcp-safety-code".to_string())
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_none()
                            .px_2()
                            .py_1()
                            .rounded(px(tokens::CONTROL_RADIUS))
                            .bg(rgb(tokens::ACCENT_SOFT))
                            .font_family(code_font())
                            .text_size(px(tokens::TITLE))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(tokens::ACCENT))
                            .child(pairing_safety_code(&peer.fingerprint)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .whitespace_normal()
                            .text_size(px(tokens::CAPTION))
                            .text_color(rgb(tokens::MUTED))
                            .child("先比对这个短码；它来自签名指纹，两端一致才继续。"),
                    ),
            )
            .child(identity_block(
                "项目指纹",
                "复制项目标识",
                "mcp-copy-project",
                &project,
                move |app, cx| {
                    app.mcp_copy_text(
                        project_for_copy.clone(),
                        "已复制项目指纹，请与客户端比对。",
                        cx,
                    )
                },
                cx,
            ))
            .child(identity_block(
                "签名指纹（SHA-256）",
                "复制完整指纹",
                "mcp-copy-fingerprint",
                &fingerprint,
                move |app, cx| {
                    app.mcp_copy_text(fingerprint_for_copy.clone(), "已复制完整签名指纹。", cx)
                },
                cx,
            ))
            .child(
                div()
                    .debug_selector(|| "mcp-offer-ttl".to_string())
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(if expired {
                        tokens::DANGER
                    } else {
                        tokens::MUTED
                    }))
                    .whitespace_normal()
                    .child(if peer.offer_expires == 0 {
                        "配对信息有效期未知，请在两分钟内完成连接。".to_string()
                    } else if expired {
                        "配对信息已过期。请让外部 AI 重新运行 heron_pair_desktop，再粘贴新的 JSON。"
                            .to_string()
                    } else {
                        format!(
                            "配对信息{}，过期后需要重新生成。",
                            format_remaining(peer.offer_expires)
                        )
                    }),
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
        let confirming = self.mcp_ui.confirm_disconnect;
        // 两个确认按钮不能挤在身份行里：窄面板下“保留连接”会被裁掉，
        // 用户就只剩一个危险的“确认断开”可点。确认态单独占一行并允许换行。
        let mut children: Vec<AnyElement> = Vec::new();
        let mut peer_header = mcp_section("mcp-connected-peer")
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
                            .flex_none()
                            .text_color(rgb(tokens::MUTED))
                            .text_size(px(tokens::CAPTION))
                            .child(format!("MCP · {}", compact_identifier(&peer.fingerprint))),
                    )
                    .when(!confirming, |row| {
                        row.child(action_button(
                            "断开…",
                            "mcp-disconnect",
                            ButtonKind::Secondary,
                            !self.mcp_ui.busy,
                            Self::mcp_request_disconnect,
                            cx,
                        ))
                    }),
            );
        if confirming {
            peer_header = peer_header.child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(action_button(
                        "确认断开",
                        "mcp-disconnect",
                        ButtonKind::Danger,
                        !self.mcp_ui.busy,
                        Self::mcp_disconnect,
                        cx,
                    ))
                    .child(action_button(
                        "保留连接",
                        "mcp-disconnect-cancel",
                        ButtonKind::Secondary,
                        !self.mcp_ui.busy,
                        Self::mcp_cancel_disconnect,
                        cx,
                    )),
            );
        }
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

fn pairing_step_badge(number: &'static str) -> gpui::Div {
    div()
        .flex_none()
        .size(px(22.))
        .rounded(px(11.))
        .flex()
        .items_center()
        .justify_center()
        .bg(rgb(tokens::ACCENT_SOFT))
        .font_family(code_font())
        .text_size(px(tokens::CAPTION))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(tokens::ACCENT))
        .child(number)
}

/// 从签名指纹前 8 位生成易读短码，供两端快速比对。
fn pairing_safety_code(fingerprint: &str) -> String {
    let hex: String = fingerprint
        .chars()
        .filter(|character| character.is_ascii_hexdigit())
        .take(8)
        .collect::<String>()
        .to_ascii_uppercase();
    if hex.len() == 8 {
        format!("{}-{}", &hex[..4], &hex[4..])
    } else {
        fingerprint.chars().take(9).collect()
    }
}

fn identity_block(
    label: &'static str,
    copy_label: &'static str,
    copy_selector: &'static str,
    value: &str,
    copy: impl Fn(&mut HeronApp, &mut Context<HeronApp>) + 'static,
    cx: &mut Context<HeronApp>,
) -> AnyElement {
    let chunks = value
        .chars()
        .collect::<Vec<_>>()
        .chunks(16)
        .map(|chunk| div().child(chunk.iter().collect::<String>()))
        .collect::<Vec<_>>();
    div()
        .debug_selector(move || format!("{copy_selector}-block"))
        .w_full()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    div()
                        .text_size(px(tokens::CAPTION))
                        .text_color(rgb(tokens::MUTED))
                        .child(label),
                )
                .child(action_button(
                    copy_label,
                    copy_selector,
                    ButtonKind::Secondary,
                    true,
                    copy,
                    cx,
                )),
        )
        .child(
            div()
                .w_full()
                .p_2()
                .rounded(px(tokens::CONTROL_RADIUS))
                .bg(rgb(tokens::SIDEBAR))
                .font_family(code_font())
                .text_size(px(tokens::CODE))
                .line_height(px(tokens::CODE_LINE))
                .text_color(rgb(tokens::TEXT))
                .whitespace_normal()
                .flex()
                .flex_col()
                .children(chunks),
        )
        .into_any_element()
}
