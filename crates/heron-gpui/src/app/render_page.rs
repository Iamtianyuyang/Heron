//! `app.rs` 拆出的文档渲染。

use super::*;

impl HeronApp {
    pub(crate) fn render_editor(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(editor) = self.editor.as_ref() else {
            return div()
                .flex_1()
                .w_full()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(tokens::BODY))
                .text_color(rgb(tokens::DANGER))
                .child("暂时无法编辑，请重新打开文件。")
                .into_any_element();
        };
        let line_count = editor.len_lines().max(1);
        let scroll_entity = cx.entity();
        let mut container = div()
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .flex()
            .flex_col()
            .bg(rgb(PANEL));
        if self.editor_error.is_some() || self.confirming_file_reload() {
            let (selector, message, background, border, color) = match &self.editor_error {
                Some(error) => (
                    "editor-error",
                    error.clone(),
                    tokens::DANGER_SOFT,
                    tokens::DANGER,
                    tokens::DANGER,
                ),
                None => (
                    "editor-revert",
                    "放弃当前文件的修改，重新载入磁盘内容？".to_string(),
                    BG,
                    BORDER,
                    TEXT,
                ),
            };
            container = container.child(
                div()
                    .flex_none()
                    .px_3()
                    .py_2()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .bg(rgb(background))
                    .border_b_1()
                    .border_color(rgb(border))
                    .child(
                        div()
                            .debug_selector(move || selector.to_string())
                            .flex_1()
                            .min_w(px(0.))
                            .truncate()
                            .text_size(px(design::tokens::CAPTION))
                            .text_color(rgb(color))
                            .id(selector)
                            .map(|label| match self.external_change_path() {
                                Some(path) => label
                                    .child(format!("磁盘文件已更改，未覆盖 · {path}"))
                                    .tooltip(move |_, cx| {
                                        cx.new(|_| sidebar::NavigationTip(message.clone())).into()
                                    }),
                                None => label.child(message),
                            }),
                    )
                    .child(self.file_reload_controls(cx)),
            );
        }
        if let Some(component) = &self.component {
            return container
                .child(component.view(self.code_font_size(), cx))
                .into_any_element();
        }
        container
            .child(
                div()
                    .id("editor-scroll")
                    .debug_selector(|| "editor-scroll".to_string())
                    .flex_1()
                    .min_h(px(0.))
                    .w_full()
                    .track_focus(&self.editor_focus)
                    .track_scroll(&self.editor_scroll)
                    .overflow_y_scroll()
                    .cursor(gpui::CursorStyle::IBeam)
                    .font_family(code_font())
                    .text_size(px(self.code_font_size()))
                    .text_color(rgb(TEXT))
                    .line_height(px(tokens::source_leading(self.code_font_size())))
                    .on_key_down(cx.listener(Self::on_editor_key_down))
                    .on_scroll(move |_, _, app| {
                        scroll_entity.update(app, |this, cx| {
                            this.editor_scroll_offset = -this.editor_scroll.offset().y;
                            cx.notify();
                        });
                    })
                    .on_mouse_down(
                        gpui::MouseButton::Left,
                        cx.listener(Self::on_editor_mouse_down),
                    )
                    .on_mouse_down(
                        gpui::MouseButton::Right,
                        cx.listener(Self::source_context_actions),
                    )
                    .on_mouse_move(cx.listener(Self::on_editor_mouse_move))
                    .on_mouse_up(
                        gpui::MouseButton::Left,
                        cx.listener(Self::on_editor_mouse_up),
                    )
                    .on_mouse_up_out(
                        gpui::MouseButton::Left,
                        cx.listener(Self::on_editor_mouse_up),
                    )
                    .child(EditorTextElement {
                        app: cx.entity(),
                        line_count,
                    }),
            )
            .into_any_element()
    }

    pub(crate) fn render_pdf_document(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(document) = &self.document else {
            return div().into_any_element();
        };
        if let Some(error) = &document.error {
            return self.render_pdf_error(error, None, cx);
        }
        let Some(pdf) = &document.pdf else {
            return div()
                .flex_1()
                .w_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(rgb(design::tokens::BG))
                .child(Self::pdf_loading("正在读取 PDF…"))
                .into_any_element();
        };
        let current_page = pdf.current_page;
        let page_content = if let Some(image) = pdf.pages.get(&current_page) {
            if let Some(view) = self.tex_paper(pdf, image, window, cx) {
                return view;
            }
            let framed = pdf.linked_page == Some(current_page)
                && self
                    .page_frames()
                    .any(|(_, id, _)| self.selected_region.as_deref() == Some(id));
            let highlights = pdf
                .highlights
                .iter()
                .filter(|_| !framed)
                .enumerate()
                .map(|(index, rect)| {
                    let x = rect.x.clamp(0., 0.999);
                    let y = rect.y.clamp(0., 0.999);
                    let width = rect.width.max(0.001).min(1. - x);
                    let height = rect.height.max(0.001).min(1. - y);
                    div()
                        .absolute()
                        .left(relative(x))
                        .top(relative(y))
                        .w(relative(width))
                        .h(relative(height))
                        .bg(rgba(0xF59E0B55))
                        .border_1()
                        .border_color(rgb(0xD97706))
                        .debug_selector(move || format!("pdf-highlight-{index}"))
                        .into_any_element()
                })
                .collect::<Vec<_>>();
            let dimensions = pdf.document.pages()[current_page];
            let page = div()
                .relative()
                .flex_none()
                .w_full()
                .aspect_ratio(dimensions.width / dimensions.height)
                .bg(rgb(PANEL))
                .debug_selector(|| "pdf-page".to_string())
                .child(
                    img(image.clone())
                        .absolute()
                        .left(px(0.))
                        .top(px(0.))
                        .size_full()
                        .object_fit(gpui::ObjectFit::Fill),
                )
                .children(highlights)
                .child(self.pdf_annotation_layer(cx))
                .when(self.reading_pair.is_none(), |page| {
                    page.child(self.paper_sticky_probe(cx))
                });
            let page = self.interactive_paper_page(page, window, cx);
            self.selectable_pdf_page(page, cx).into_any_element()
        } else {
            let dimensions = pdf.document.pages()[current_page];
            div()
                .debug_selector(|| "pdf-page-placeholder".into())
                .flex_none()
                .w_full()
                .aspect_ratio(dimensions.width / dimensions.height)
                .into_any_element()
        };
        div()
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .flex()
            .flex_col()
            .bg(rgb(tokens::PAPER_DESK))
            .children(
                pdf.error
                    .as_deref()
                    .zip(pdf.failed_page_request())
                    .map(|(error, request)| self.render_pdf_error(error, Some(request), cx)),
            )
            .children(self.unplaced_margin_notes())
            .child(self.reading_pdf_viewport(pdf, page_content, cx))
            .into_any_element()
    }
}
