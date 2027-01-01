//! `app.rs` 拆出的检查器渲染。

use super::*;

impl HeronApp {
    pub(crate) fn render_inspector(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(session) = &self.session else {
            return div().into_any_element();
        };
        let file = &session.registry().file;
        let inspector_links = self.inspector_links();
        let links = inspector_links.links.as_slice();
        let visible_link_total = inspector_links.total;
        let selected_region = self
            .selected_region
            .as_ref()
            .and_then(|id| file.regions.iter().find(|region| &region.id == id))
            .filter(|region| {
                inspector_links
                    .paper_path
                    .as_ref()
                    .is_none_or(|path| &region.theory.path == path)
            });
        let total_links = inspector_links.link_count;
        let mut children: Vec<AnyElement> = Vec::new();
        children.push(
            div()
                .flex_none()
                .h(px(tokens::BAR))
                .px_4()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .border_b_1()
                .border_color(rgba(design::tokens::BORDER_RGBA))
                .child(
                    div()
                        .text_size(px(design::tokens::BODY))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(rgb(TEXT))
                        .child("原文对照"),
                )
                .when(
                    !self.standalone_pdf() && self.can_pair_source() && self.excerpt.is_some(),
                    |header| {
                        header.child(window_toolbar_button(
                            "并排编辑",
                            "desk-edit-source",
                            Self::edit_linked_source,
                            cx,
                        ))
                    },
                )
                .child(
                    div()
                        .min_w(px(0.))
                        .truncate()
                        .text_size(px(design::tokens::CAPTION))
                        .font_features(self.numerals.features())
                        .text_color(rgb(design::tokens::MUTED))
                        .child(format!(
                            "{} 区域 · {} 关联",
                            inspector_links.region_count, total_links
                        )),
                )
                .into_any_element(),
        );

        if let Some(region) = selected_region {
            if self.inspector_region_is_editing(&region.id) {
                children.push(self.render_region_edit(region, cx));
            } else {
                let tone = region.color.unwrap_or(0) as usize % PALETTE.len();
                let edit_id = region.id.clone();
                let duplicate_id = region.id.clone();
                children.push(
                    div()
                        .flex_none()
                        .p_3()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .border_b_1()
                        .border_color(rgba(design::tokens::BORDER_RGBA))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .w(px(8.))
                                        .h(px(8.))
                                        .rounded_full()
                                        .bg(rgb(PALETTE[tone])),
                                )
                                .child(
                                    div()
                                        .debug_selector(|| "region-label".to_string())
                                        .min_w(px(0.))
                                        .truncate()
                                        .text_size(px(design::tokens::BODY))
                                        .font_weight(gpui::FontWeight::BOLD)
                                        .text_color(rgb(TEXT))
                                        .child(region.label.clone()),
                                )
                                .child(
                                    div()
                                        .flex_none()
                                        .px(px(design::tokens::GRID))
                                        .rounded(px(design::tokens::CONTROL_RADIUS))
                                        .bg(rgb(tokens::SIDEBAR))
                                        .text_size(px(design::tokens::CAPTION))
                                        .line_height(px(20.))
                                        .text_color(rgb(MUTED))
                                        .child(kind_label(region.kind)),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(design::tokens::CAPTION))
                                .text_color(rgb(MUTED))
                                .child(format!("理论：{}", region.theory.path)),
                        )
                        .child(
                            div()
                                .p_2()
                                .rounded(px(design::tokens::CONTROL_RADIUS))
                                .bg(rgb(tokens::BG))
                                .border_1()
                                .border_color(rgba(design::tokens::BORDER_RGBA))
                                .text_size(px(tokens::CAPTION))
                                .text_color(rgb(tokens::TEXT))
                                .child(format!(
                                    "{} … {}",
                                    truncate_text(&region.theory.start.text, 96),
                                    truncate_text(&region.theory.end.text, 64)
                                )),
                        )
                        .child(if region.summary.is_empty() {
                            div()
                                .text_size(px(design::tokens::CAPTION))
                                .text_color(rgb(design::tokens::MUTED))
                                .child("暂无摘要")
                                .into_any_element()
                        } else {
                            div()
                                .text_size(px(tokens::CAPTION))
                                .text_color(rgb(MUTED))
                                .child(region.summary.clone())
                                .into_any_element()
                        })
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(0.))
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .truncate()
                                        .text_size(px(design::tokens::CAPTION))
                                        .text_color(rgb(design::tokens::MUTED))
                                        .child(format!(
                                            "来源 {} · {}",
                                            source_label(region.source),
                                            review_label(region.review)
                                        )),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .flex_none()
                                        .gap_1()
                                        .child(inspector_secondary_button(
                                            "编辑",
                                            "region-edit",
                                            move |this, window, cx| {
                                                this.start_region_edit(edit_id.clone(), window, cx);
                                            },
                                            cx,
                                        ))
                                        .child(inspector_secondary_button(
                                            "复制",
                                            "region-duplicate",
                                            move |this, _, cx| {
                                                this.duplicate_region_action(
                                                    duplicate_id.clone(),
                                                    cx,
                                                );
                                            },
                                            cx,
                                        ))
                                        .child(inspector_danger_button(
                                            "删除",
                                            "region-delete",
                                            move |this, _, cx| {
                                                this.delete_region_action(cx);
                                            },
                                            cx,
                                        )),
                                ),
                        )
                        .into_any_element(),
                );
            }
        } else {
            children.push(
                div()
                    .flex_none()
                    .p_3()
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(MUTED))
                    .child(if inspector_links.region_count == 0 {
                        "框选论文中的一处，保留为块后即可关联代码。"
                    } else {
                        "选择左侧的区域，查看原文和批注。"
                    })
                    .into_any_element(),
            );
        }

        children.push(
            div()
                .flex_none()
                .px_3()
                .py_2()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .border_t_1()
                .border_b_1()
                .border_color(rgba(design::tokens::BORDER_RGBA))
                .text_size(px(design::tokens::CAPTION))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(rgb(design::tokens::MUTED))
                .child("关联代码")
                .child(
                    div()
                        .font_features(self.numerals.features())
                        .child(format!("{visible_link_total} 条")),
                )
                .into_any_element(),
        );
        for link in links.iter() {
            let selected = self.selected_link.as_deref() == Some(link.id.as_str());
            let link_id = link.id.clone();
            let edit_id = link.id.clone();
            let edit_selector = link.id.clone();
            let disconnect_id = link.id.clone();
            let selector_id = link.id.clone();
            let disconnect_selector = link.id.clone();
            children.push(
                div()
                    .id(format!("link-row-{}", link.id))
                    .debug_selector(move || format!("link-{selector_id}"))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .flex_none()
                    .px(px(tokens::SECTION_GAP))
                    .py(px(2. * tokens::GRID))
                    .border_b_1()
                    .border_color(rgba(tokens::BORDER_RGBA))
                    .role(gpui::Role::Button)
                    .aria_selected(selected)
                    .bg(rgb(if selected { ACCENT_SOFT } else { PANEL }))
                    .cursor_pointer()
                    .when(!selected, |item| item.hover(|s| s.bg(rgb(tokens::BG))))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.select_link(&link_id, cx);
                        cx.notify();
                    }))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .truncate()
                                    .text_size(px(design::tokens::CAPTION))
                                    .font_features(self.numerals.features())
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(rgb(TEXT))
                                    .child(self.inspector_link_title(link, selected_region)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .flex_none()
                                    .gap_1()
                                    .child(
                                        div()
                                            .id(format!("link-edit-{}", link.id))
                                            .debug_selector(move || {
                                                format!("link-edit-{edit_selector}")
                                            })
                                            .px_2()
                                            .line_height(px(24.))
                                            .rounded(px(design::tokens::CONTROL_RADIUS))
                                            .text_size(px(design::tokens::CAPTION))
                                            .text_color(rgb(ACCENT))
                                            .cursor_pointer()
                                            .hover(|style| style.bg(rgb(ACCENT_SOFT)))
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                cx.stop_propagation();
                                                this.start_link_edit(edit_id.clone(), window, cx);
                                            }))
                                            .child("编辑"),
                                    )
                                    .child(
                                        div()
                                            .id(format!("link-disconnect-{}", link.id))
                                            .debug_selector(move || {
                                                format!("link-disconnect-{disconnect_selector}")
                                            })
                                            .px_2()
                                            .line_height(px(24.))
                                            .rounded(px(design::tokens::CONTROL_RADIUS))
                                            .text_size(px(design::tokens::CAPTION))
                                            .text_color(rgb(ERROR))
                                            .cursor_pointer()
                                            .hover(|style| style.bg(rgb(tokens::DANGER_SOFT)))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                cx.stop_propagation();
                                                this.disconnect_link_action(
                                                    disconnect_id.clone(),
                                                    cx,
                                                );
                                            }))
                                            .child("断开"),
                                    ),
                            ),
                    )
                    .child(if self.inspector_link_is_editing(&link.id) {
                        self.render_link_edit(link, cx)
                    } else {
                        div()
                            .text_size(px(tokens::CAPTION))
                            .text_color(rgb(MUTED))
                            .child(if link.note.is_empty() {
                                truncate_text(&link.theory.quote.text, 110)
                            } else {
                                format!(
                                    "{} · {}",
                                    truncate_text(&link.note, 60),
                                    truncate_text(&link.theory.quote.text, 60)
                                )
                            })
                            .into_any_element()
                    })
                    .into_any_element(),
            );
        }
        if visible_link_total > 30 {
            children.push(
                div()
                    .flex_none()
                    .px_3()
                    .py_1()
                    .text_size(px(design::tokens::CAPTION))
                    .font_features(self.numerals.features())
                    .text_color(rgb(design::tokens::MUTED))
                    .child(format!("还有 {} 条未显示", visible_link_total - 30))
                    .into_any_element(),
            );
        }
        children.push(
            div()
                .flex_none()
                .px_3()
                .py_2()
                .border_t_1()
                .border_color(rgba(design::tokens::BORDER_RGBA))
                .text_size(px(design::tokens::CAPTION))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(rgb(design::tokens::MUTED))
                .child("代码预览")
                .into_any_element(),
        );
        if let Some(excerpt) = self
            .excerpt
            .as_ref()
            .filter(|_| !self.standalone_pdf() || self.pdf_excerpt_available())
        {
            let mut excerpt_children: Vec<AnyElement> = Vec::new();
            excerpt_children.push(
                div()
                    .px_3()
                    .pb_1()
                    .text_size(px(design::tokens::CAPTION))
                    .font_features(self.numerals.features())
                    .text_color(rgb(design::tokens::MUTED))
                    .child(
                        if excerpt.checked_link.is_some() && excerpt.error.is_some() {
                            excerpt.path.clone()
                        } else {
                            format!("{}:{}-{}", excerpt.path, excerpt.start, excerpt.end)
                        },
                    )
                    .into_any_element(),
            );
            if let Some(error) = &excerpt.error {
                excerpt_children.push(
                    div()
                        .debug_selector(|| "excerpt-review".to_string())
                        .px_3()
                        .py_1()
                        .text_size(px(design::tokens::CAPTION))
                        .text_color(rgb(ERROR))
                        .child(error.clone())
                        .into_any_element(),
                );
            }
            for (number, line) in &excerpt.lines {
                excerpt_children.push(
                    div()
                        .when(*number == excerpt.start as usize, |line| {
                            line.debug_selector(|| "excerpt-lines".to_string())
                        })
                        .flex()
                        .flex_row()
                        .items_center()
                        .min_h(px(19.))
                        .child(
                            div()
                                .w(px(42.))
                                .flex_none()
                                .text_size(px(design::tokens::CAPTION))
                                .font_features(self.numerals.features())
                                .text_color(rgb(design::tokens::MUTED))
                                .child(number.to_string()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .font_family(code_font())
                                .text_size(px(tokens::CAPTION))
                                .text_color(rgb(TEXT))
                                .child(line.clone()),
                        )
                        .into_any_element(),
                );
            }
            children.push(
                div()
                    .id("code-excerpt")
                    .flex_1()
                    .min_h(px(80.))
                    .overflow_y_scroll()
                    .bg(rgb(tokens::BG))
                    .children(excerpt_children)
                    .into_any_element(),
            );
        } else {
            children.push(
                div()
                    .flex_1()
                    .min_h(px(80.))
                    .p_3()
                    .text_size(px(design::tokens::CAPTION))
                    .text_color(rgb(design::tokens::MUTED))
                    .child("选择一条关联查看对应源码片段。")
                    .into_any_element(),
            );
        }

        div()
            .id("document-inspector")
            .debug_selector(|| "document-inspector".into())
            .overflow_y_scroll()
            .w(self.document_inspector_width())
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .bg(rgb(PANEL))
            .border_l_1()
            .border_color(rgba(design::tokens::BORDER_RGBA))
            .children(children)
            .into_any_element()
    }
}
