use super::*;

#[cfg(test)]
mod tests;

const MIN_TITLE: f32 = 24. * tokens::GRID;
const TOOL_BUDGET: f32 = 960. - MIN_TITLE;
/// 自绘窗口条吃掉的顶栏宽度：拖动条 7 格 + 最小化/最大化/关闭 3×44
/// （宽度以 `crate::app::chrome::drag_strip` / `window_controls` 为准）。
const CHROME_BUDGET: f32 = 7. * tokens::GRID + 3. * 44.;

impl HeronApp {
    pub(in crate::app::reading_pair::navigator) fn pdf_bar(
        &self,
        paper: &DocumentState,
        width: Pixels,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // 窗口 chrome 占的是顶栏预算，不是凭空多出来的宽度：先扣掉再分给文件名。
        let chrome = if self.custom_title_bar() {
            px(CHROME_BUDGET)
        } else {
            px(0.)
        };
        let budget = width - chrome;
        let file_width = (budget - px(TOOL_BUDGET)).clamp(px(MIN_TITLE), px(tokens::SIDEBAR_WIDTH));
        let title = file::filename(&paper.path).to_owned();
        let tip = format!("{} · {} 字节 · 快速打开", paper.path, paper.bytes);
        let mut bar = self
            .desk_row(self.pdf_sidebar_visible(budget), cx)
            .child(self.file_button(title, None, tip, file_width, false, "desk-paper-path", cx));
        if let Some(pdf) = &paper.pdf {
            bar = bar
                .children(self.desk_pages(cx))
                .children(self.zoom_group(cx));
            if pdf.pages.contains_key(&pdf.current_page) {
                bar = bar.child(self.paper_sticky_actions(cx));
            }
        }
        let linked = self.can_pair_source() && paper.pdf.is_some() && self.pdf_excerpt_available();
        let expanded = self.pdf_context_visible(budget);
        bar.children(self.render_draft_switch(cx))
            .children(self.render_checkpoint_resume(cx))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .overflow_hidden()
                    .children(paper.pdf.as_ref().and_then(|pdf| self.pdf_notice(pdf))),
            )
            .when(linked, |row| {
                row.child(
                    button("并排", "desk-edit-source", Self::edit_linked_source, cx)
                        .aria_label("并排编辑源码"),
                )
            })
            .child(button("搜索", "btn-search", Self::pair_search, cx))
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
            // P3：单开一篇 PDF 时这条顶栏也是窗口条——否则没有拖动区，也没有最小化/关闭。
            .when(self.custom_title_bar(), |row| {
                row.child(crate::app::chrome::drag_strip("window-drag"))
                    .child(crate::app::chrome::window_controls())
            })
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
