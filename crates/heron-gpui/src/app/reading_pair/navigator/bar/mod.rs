use super::*;
use crate::app::design::{controls::panel_button, tokens};

mod file;
pub(super) mod layout;
mod pages;
mod paper;

#[cfg(test)]
mod tests;

pub(super) use layout::INSET;

impl HeronApp {
    pub(super) fn desk_row(&self, expanded: bool, cx: &mut Context<Self>) -> gpui::Div {
        let navigation = panel_button(
            "desk-toggle-sidebar",
            !self.panel_gesture_active(),
            cx.listener(|app, _, window, cx| app.toggle_desk_sidebar(window, cx)),
        )
        .expanded(expanded);
        crate::app::shell::toolbar()
            .debug_selector(|| "desk-top-bar".into())
            .h(px(tokens::BAR))
            .gap(px(tokens::GRID))
            .px(px(INSET))
            .text_color(rgb(tokens::TEXT))
            .text_size(px(tokens::CAPTION))
            .whitespace_nowrap()
            .capture_any_mouse_down(|event, window, _| {
                if event.button == gpui::MouseButton::Left {
                    window.prevent_default();
                }
            })
            .child(navigation)
    }

    /// 阅读台顶栏：左簇（论文 + 页码）、右簇（关联入口 / 更多）。
    /// 没有模式按钮：框选/连线/选字由手势起点与修饰键判定（见 design/s1-verb-list.md）。
    /// 低频控件（标注工具、缩放、自动显示、贴签、保存）收进「⋯」，上下文操作条保持按需出现。
    pub(in crate::app) fn render_pair_bar(
        &self,
        pair: &ReadingPair,
        width: Pixels,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let paper = self.document.as_ref();
        let pdf = paper.is_some_and(|document| document.pdf.is_some());
        let file_width = if width < px(1200.) {
            layout::FILE_MIN
        } else {
            layout::FILE_FULL
        };
        let mut bar = self
            .desk_row(pair.sidebar_visible(), cx)
            // 左簇：论文 + 文件名，页码与翻页合并成一个紧凑控件。
            .child(self.pair_file(pair, px(file_width), cx))
            .children(self.render_draft_switch(cx))
            .children(self.desk_pages(cx));
        if !pdf && paper.is_some_and(|document| !document.is_pdf && document.error.is_none()) {
            bar = bar
                .child(button("编辑原文", "btn-edit", Self::start_editing_action, cx).w(px(68.)));
        }
        bar.child(self.pair_hint(pair, cx))
            .children(self.pair_context(width, cx))
            .when(width >= px(1200.), |row| {
                row.children(self.render_checkpoint_resume(cx))
            })
            .children(self.pair_associations(pair, cx))
            .child(self.desk_more(cx))
            .into_any_element()
    }

    fn pair_hint(&self, pair: &ReadingPair, cx: &mut Context<Self>) -> impl IntoElement {
        // Reserve the range and the basename before truncation. The two actions
        // share the remaining space equally, and shrink together on small windows.
        let name = file::filename(&pair.path);
        let name_units = name
            .chars()
            .map(|c| if c.is_ascii() { 2. } else { 4. })
            .sum::<f32>();
        let desired = (name_units + 26.) * 2. * tokens::GRID;
        let limit = desired.clamp(104. * tokens::GRID, layout::ROUTE_MAX);
        div()
            .flex_1()
            .min_w(px(0.))
            .flex()
            .items_center()
            .justify_center()
            .overflow_hidden()
            .debug_selector(|| "desk-current-pair".into())
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .max_w(px(limit))
                    .flex()
                    .items_center()
                    .overflow_hidden()
                    .debug_selector(|| "desk-route-chip".into())
                    .child(self.render_pair_route(pair, cx)),
            )
    }

    /// `<N> 处关联 ▾`：只读统计当前论文已保存的关联，点开复用检视器里的关联列表。
    fn pair_associations(&self, pair: &ReadingPair, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.session.as_ref()?;
        self.document.as_ref()?;
        let count = self.paper_link_count();
        let expanded = pair.inspector_visible();
        Some(
            button(
                format!("{count} 处关联 ▾"),
                "desk-associations",
                Self::toggle_pair_inspector,
                cx,
            )
            .w(px(21. * tokens::GRID))
            .aria_label(format!("{count} 处关联，点开显示关联列表"))
            .aria_expanded(expanded)
            .when(expanded, |item| {
                item.bg(rgb(tokens::ACCENT_SOFT))
                    .text_color(rgb(tokens::ACCENT))
            })
            .into_any_element(),
        )
    }

    fn paper_link_count(&self) -> usize {
        let (Some(session), Some(paper)) = (&self.session, &self.document) else {
            return 0;
        };
        let file = &session.registry().file;
        file.links
            .iter()
            .filter(|link| {
                !link.muted
                    && file.regions.iter().any(|region| {
                        !region.muted
                            && region.theory.path == paper.path
                            && link.region_id.as_ref() == Some(&region.id)
                    })
            })
            .count()
    }

    pub(super) fn desk_more(&self, cx: &mut Context<Self>) -> impl IntoElement {
        button("⋯", "desk-more", Self::open_pair_menu, cx)
            .w(px(8. * tokens::GRID))
            .aria_label("更多操作")
            .aria_expanded(self.pair_menu_open())
            .when(self.pair_menu_open(), |item| {
                item.bg(rgb(tokens::ACCENT_SOFT))
                    .text_color(rgb(tokens::ACCENT))
            })
    }
}
