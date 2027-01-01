//! `app.rs` 拆出的中央栏渲染。

use super::*;

impl HeronApp {
    pub(crate) fn render_center(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(document) = &self.document else {
            return div()
                .flex_1()
                .min_w(px(0.))
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(rgb(PANEL))
                .flex_col()
                .gap(px(tokens::GRID))
                .child(design::controls::empty_state(
                    "document-empty",
                    "选择论文或代码",
                    Some("从左侧文件树打开文件，或按 Ctrl+P 查找。"),
                ))
                .child(window_toolbar_button(
                    "快速打开文件…",
                    "empty-quick-open",
                    |app, window, cx| app.search_from_bar(SearchMode::QuickOpen, window, cx),
                    cx,
                ))
                .into_any_element();
        };
        let paired = self.reading_pair.is_some();
        let editing = self.editing && self.editor.is_some() && !paired;
        let body: AnyElement = if self.canvas.active && !editing && document.error.is_none() {
            self.render_canvas(window, cx)
        } else if self.tex.open && self.center_view == CenterView::Document {
            self.tex_view(cx)
        } else if document.is_pdf {
            self.render_pdf_document(window, cx)
        } else if let Some(error) = &document.error {
            div()
                .flex_1()
                .w_full()
                .flex()
                .items_center()
                .justify_center()
                .p_6()
                .text_size(px(tokens::CAPTION))
                .text_color(rgb(ERROR))
                .child(error.clone())
                .into_any_element()
        } else if editing {
            self.render_editor(cx)
        } else if document.markdown.is_some() {
            self.render_markdown_document()
        } else {
            let count = document.lines.len();
            let processor = cx.processor(|this, range: Range<usize>, _window, _cx| {
                let mut items: Vec<AnyElement> = Vec::new();
                let Some(document) = &this.document else {
                    return items;
                };
                for index in range {
                    let number = index + 1;
                    let line = document.lines.get(index).cloned().unwrap_or_default();
                    items.push(
                        div()
                            .id(("doc-line", index))
                            .flex()
                            .flex_row()
                            .items_center()
                            .h(px(tokens::CODE_LINE))
                            .w_full()
                            .bg(rgb(this.preview_line_color(number)))
                            .child(
                                div()
                                    .w(px(52.))
                                    .h_full()
                                    .flex_none()
                                    .flex()
                                    .items_center()
                                    .justify_end()
                                    .pr_3()
                                    .text_size(px(design::tokens::CAPTION))
                                    .font_features(this.numerals.features())
                                    .text_color(rgb(design::tokens::MUTED))
                                    .child(number.to_string()),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .pr_4()
                                    .font_family(code_font())
                                    .text_size(px(tokens::CODE))
                                    .text_color(rgb(TEXT))
                                    .child(line),
                            )
                            .into_any_element(),
                    );
                }
                items
            });
            div()
                .flex_1()
                .min_h(px(0.))
                .w_full()
                .border_t_1()
                .border_color(rgba(design::tokens::BORDER_RGBA))
                .child(
                    uniform_list("doc-lines", count, processor)
                        .track_scroll(&self.document_scroll)
                        .size_full(),
                )
                .into_any_element()
        };
        div()
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .flex()
            .flex_col()
            .bg(rgb(PANEL))
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.))
                    .w_full()
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .child(body),
            )
            .into_any_element()
    }

    pub(crate) fn render_document_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let document = self.document.as_ref()?;
        Some(
            shell::toolbar()
                .debug_selector(|| "document-header".into())
                .h(px(tokens::BAR))
                .gap_2()
                .children(self.render_draft_switch(cx))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .id("document-path")
                        .debug_selector(|| "document-path".into())
                        .truncate()
                        .text_ellipsis_start()
                        .tooltip({
                            let path = document.path.clone();
                            move |_, cx| cx.new(|_| sidebar::NavigationTip(path.clone())).into()
                        })
                        .text_size(px(tokens::BODY))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(rgb(TEXT))
                        .child(document.path.clone()),
                )
                .child(self.history_actions(cx))
                .children(self.render_document_actions(cx))
                .into_any_element(),
        )
    }

    pub(crate) fn render_document_actions(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let document = self.document.as_ref()?;
        let editing = self.editing && self.editor.is_some();
        let header_meta = if editing {
            let editor = self.editor.as_ref().unwrap();
            let cursor = cursor_position_for(editor, self.editor_anchor);
            format!(
                "行 {}，列 {}{} · {}{}{}",
                cursor.line + 1,
                cursor.column + 1,
                self.component_selection_chars()
                    .map(|count| format!(" · 已选 {count} 字"))
                    .unwrap_or_default(),
                editor.encoding().name(),
                if editor.dirty() {
                    ""
                } else if self.editor_error.is_some() {
                    " · 待核对"
                } else {
                    " · 已保存"
                },
                if editor.is_group_active() {
                    " · 输入中"
                } else {
                    ""
                }
            )
        } else if document.is_pdf {
            if let Some(pdf) = &document.pdf {
                format!(
                    "PDF · 第 {} / {} 页 · {} 字节",
                    pdf.current_page + 1,
                    pdf.document.page_count(),
                    document.bytes
                )
            } else {
                "PDF".to_string()
            }
        } else if document.error.is_some() {
            "无法打开".to_string()
        } else {
            document.reading_meta()
        };
        Some(
            div()
                .flex()
                .items_center()
                .gap_2()
                .min_w(px(0.))
                .when(
                    editing && self.editor.as_ref().is_some_and(EditorDocument::dirty),
                    |bar| {
                        bar.child(
                            div()
                                .flex_none()
                                .text_color(rgb(tokens::WARN))
                                .text_size(px(tokens::CAPTION))
                                .child("未保存"),
                        )
                    },
                )
                .children(self.render_close_draft(cx))
                .child(if !document.is_pdf && document.error.is_none() {
                    let mut controls = div().min_w(px(0.)).flex().flex_row().items_center().gap_1();
                    let meta = div()
                        .debug_selector(|| "document-meta".to_string())
                        .min_w(px(0.))
                        .truncate()
                        .text_size(px(design::tokens::CAPTION))
                        .font_features(self.numerals.features())
                        .text_color(rgb(MUTED))
                        .child(header_meta);
                    if editing {
                        let revert = self.render_file_revert(cx);
                        let width = if revert.is_some() { 140. } else { 96. };
                        let actions = div()
                            .flex()
                            .flex_none()
                            .gap_1()
                            .children(revert)
                            .child(window_toolbar_button(
                                "保存",
                                "btn-save",
                                Self::save_editor_action,
                                cx,
                            ))
                            .child(window_toolbar_button(
                                "完成",
                                "btn-stop-edit",
                                Self::stop_editing_action,
                                cx,
                            ));
                        // Keep the save target stationary as line and status text change.
                        controls = controls.min_w(px(width)).child(meta).child(actions);
                    } else {
                        controls = controls.min_w(px(44.));
                        controls =
                            controls.child(div().flex().flex_none().child(window_toolbar_button(
                                "编辑",
                                "btn-edit",
                                Self::start_editing_action,
                                cx,
                            )));
                        controls = controls.child(meta);
                    }
                    controls.into_any_element()
                } else {
                    div()
                        .min_w(px(0.))
                        .truncate()
                        .text_size(px(design::tokens::CAPTION))
                        .font_features(self.numerals.features())
                        .text_color(rgb(MUTED))
                        .child(header_meta)
                        .into_any_element()
                })
                .into_any_element(),
        )
    }

    pub(crate) fn render_markdown_document(&self) -> AnyElement {
        let Some(document) = &self.document else {
            return div().into_any_element();
        };
        let Some(model) = document.markdown.as_ref().map(Arc::clone) else {
            return div().into_any_element();
        };
        let line_ranges = document.markdown_line_ranges.clone();
        let highlight = self.highlight;
        let list_state = self.markdown_list.clone();
        let items = list(list_state, move |index, window, _cx| {
            let Some(block) = model.blocks().get(index) else {
                return div().into_any_element();
            };
            let (start_line, end_line) = line_ranges.get(index).copied().unwrap_or((0, 0));
            let highlighted =
                highlight.is_some_and(|(start, end)| start_line <= end && end_line >= start);
            crate::markdown_view::render_block(block, index, highlighted, window)
        });
        div()
            .debug_selector(|| "markdown-view".to_string())
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .border_t_1()
            .border_color(rgba(design::tokens::BORDER_RGBA))
            .child(items.size_full())
            .into_any_element()
    }
}
