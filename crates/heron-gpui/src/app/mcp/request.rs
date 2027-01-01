//! `mcp.rs` 拆出的请求与来源渲染。

use super::super::widgets::action_button;
use super::super::HeronApp;
use super::*;
impl HeronApp {
    /// The review card for a read-only selection request. It lists what would
    /// be sent and never sends anything on its own.
    pub(crate) fn render_selection_request(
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

    pub(crate) fn render_mcp_request(
        &self,
        request: &McpRequestView,
        cx: &mut Context<Self>,
    ) -> AnyElement {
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
}
