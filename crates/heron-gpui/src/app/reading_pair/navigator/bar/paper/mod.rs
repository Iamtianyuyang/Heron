use super::*;

#[cfg(test)]
mod tests;

impl HeronApp {
    pub(in crate::app::reading_pair::navigator) fn compact_pdf_tools(&self, width: Pixels) -> bool {
        self.standalone_pdf() && width < px(960.)
    }

    pub(in crate::app::reading_pair::navigator) fn pdf_bar(
        &self,
        paper: &DocumentState,
        width: Pixels,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let compact = self.compact_pdf_tools(width);
        let file_width = (width * 0.25).clamp(px(layout::FILE_MIN), px(80. * tokens::GRID));
        let title = file::filename(&paper.path).to_owned();
        let tip = format!("{} · {} 字节 · 快速打开", paper.path, paper.bytes);
        let mut bar = self
            .desk_row(self.pdf_sidebar_visible(width), cx)
            .child(self.file_button(title, None, tip, file_width, false, "desk-paper-path", cx));
        if let Some(pdf) = &paper.pdf {
            bar = bar
                .children(self.desk_pages(cx))
                .children(self.zoom_group(cx));
            if !compact && pdf.pages.contains_key(&pdf.current_page) {
                bar = bar.child(self.paper_sticky_actions(cx));
            }
        }
        let linked = self.can_pair_source() && paper.pdf.is_some() && self.pdf_excerpt_available();
        let expanded = self.pdf_context_visible(width);
        bar.children(self.render_draft_switch(cx))
            .when(width >= px(1200.), |row| {
                row.children(self.render_checkpoint_resume(cx))
            })
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .overflow_hidden()
                    .children(paper.pdf.as_ref().and_then(|pdf| self.pdf_notice(pdf))),
            )
            .when(linked, |row| {
                row.child(
                    button("对照", "desk-edit-source", Self::edit_linked_source, cx)
                        .aria_label("并排对照论文与代码"),
                )
            })
            .when(self.has_pdf_context(), |row| {
                row.child(
                    button(
                        "检视",
                        "desk-toggle-inspector",
                        Self::toggle_pdf_context,
                        cx,
                    )
                    .w(px(9. * tokens::GRID))
                    .aria_label("显示或收起论文检视器")
                    .aria_expanded(expanded)
                    .when(expanded, |item| {
                        item.bg(rgb(tokens::ACCENT_SOFT))
                            .text_color(rgb(tokens::ACCENT))
                    }),
                )
            })
            .child(self.desk_more(cx))
            .into_any_element()
    }

    fn pdf_notice(&self, pdf: &PdfViewerState) -> Option<AnyElement> {
        if pdf.error.is_some() || !pdf.pages.contains_key(&pdf.current_page) {
            return None;
        }
        let (label, tone) = if let Some(error) = &pdf.highlight_error {
            (error.clone(), WARN)
        } else if self.pdf_text.show_hint() {
            (self.pdf_text.hint().to_owned(), tokens::MUTED)
        } else if pdf.highlight_loading {
            ("正在定位选区…".to_owned(), tokens::MUTED)
        } else if !pdf.highlights.is_empty() {
            (
                format!("选区高亮 {} 段", pdf.highlights.len()),
                tokens::MUTED,
            )
        } else {
            return None;
        };
        Some(
            div()
                .id("desk-pdf-notice")
                .debug_selector(|| "desk-pdf-notice".into())
                .font_features(self.numerals.features())
                .text_color(rgb(tone))
                .truncate()
                .child(label.clone())
                .tooltip(move |_, cx| cx.new(|_| sidebar::NavigationTip(label.clone())).into())
                .into_any_element(),
        )
    }
}
