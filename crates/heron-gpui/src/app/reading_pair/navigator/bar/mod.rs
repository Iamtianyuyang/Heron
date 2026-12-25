use super::*;
use crate::app::design::{controls::panel_button, tokens};

mod file;
mod layout;
mod pages;
mod paper;
mod tools;

#[cfg(test)]
mod tests;

pub(super) use layout::{Slots, INSET};

impl HeronApp {
    fn desk_row(&self, expanded: bool, cx: &mut Context<Self>) -> gpui::Div {
        let navigation = panel_button(
            "desk-toggle-sidebar",
            !self.panel_gesture_active(),
            cx.listener(|app, _, window, cx| app.toggle_desk_sidebar(window, cx)),
        )
        .expanded(expanded);
        div()
            .debug_selector(|| "desk-top-bar".into())
            .flex_none()
            .flex()
            .items_center()
            .gap(px(tokens::GRID))
            .w_full()
            .h(px(tokens::TOPBAR_HEIGHT))
            .px(px(INSET))
            .bg(rgb(tokens::PANEL))
            .border_b_1()
            .border_color(rgba(tokens::BORDER_RGBA))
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

    pub(in crate::app) fn render_pair_bar(
        &self,
        pair: &ReadingPair,
        width: Pixels,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let paper = self.document.as_ref();
        let pdf = paper.is_some_and(|document| document.pdf.is_some());
        let slots = self.pair_slots(width);
        let mut bar = self
            .desk_row(pair.sidebar_visible(), cx)
            .child(self.pair_file(pair, slots, cx))
            .children(self.render_draft_switch(cx))
            .children(self.desk_pages(cx));
        if pdf {
            bar = bar
                .children(self.zoom_group(cx))
                .children(self.view_group(cx).filter(|_| slots.density))
                .children(self.pair_tools(slots, cx));
        } else if paper.is_some_and(|document| !document.is_pdf && document.error.is_none()) {
            bar = bar
                .child(button("编辑原文", "btn-edit", Self::start_editing_action, cx).w(px(68.)));
        }
        bar = bar
            .child(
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
                            .max_w(px(layout::ROUTE_MAX))
                            .flex()
                            .items_center()
                            .overflow_hidden()
                            .debug_selector(|| "desk-route-chip".into())
                            .child(self.render_pair_route(pair, cx)),
                    ),
            )
            .children(self.pair_context(cx));
        if slots.search {
            bar = bar.child(button("搜索", "btn-search", Self::pair_search, cx));
        }
        bar.child(self.pair_actions(pair, cx)).into_any_element()
    }

    fn pair_actions(&self, pair: &ReadingPair, cx: &mut Context<Self>) -> impl IntoElement {
        let dirty = self.editor.as_ref().is_some_and(EditorDocument::dirty);
        div()
            .flex_none()
            .flex()
            .items_center()
            .child(
                button(
                    if self.sticky_hit_needed() {
                        "取消"
                    } else {
                        "贴签"
                    },
                    "desk-place-note",
                    Self::toggle_sticky,
                    cx,
                )
                .w(px(layout::STICKY))
                .aria_label(if self.sticky_hit_needed() {
                    "取消放置便签"
                } else {
                    "在论文或源码上放置便签"
                })
                .when(self.sticky_hit_needed(), |item| {
                    item.bg(rgb(tokens::ACCENT_SOFT))
                        .text_color(rgb(tokens::ACCENT))
                }),
            )
            .child(
                button("保存", "btn-save", Self::save_editor_action, cx)
                    .w(px(9. * tokens::GRID))
                    .aria_label(if dirty {
                        "保存更改，有未保存的修改"
                    } else {
                        "保存更改，当前没有未保存的修改"
                    })
                    .when(dirty, |item| {
                        item.bg(rgb(tokens::ACCENT_SOFT))
                            .text_color(rgb(tokens::ACCENT))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                    })
                    .when(!dirty, |item| item.text_color(rgb(tokens::MUTED))),
            )
            .child(
                button(
                    "检视",
                    "desk-toggle-inspector",
                    Self::toggle_pair_inspector,
                    cx,
                )
                .w(px(9. * tokens::GRID))
                .aria_label("显示或收起关联检视器")
                .aria_expanded(pair.inspector_visible())
                .when(pair.inspector_visible(), |item| {
                    item.bg(rgb(tokens::ACCENT_SOFT))
                        .text_color(rgb(tokens::ACCENT))
                }),
            )
            .child(self.desk_more(cx))
    }

    fn desk_more(&self, cx: &mut Context<Self>) -> impl IntoElement {
        button("更多", "desk-more", Self::open_pair_menu, cx)
            .w(px(8. * tokens::GRID))
            .aria_expanded(self.pair_menu_open())
            .when(self.pair_menu_open(), |item| {
                item.bg(rgb(tokens::ACCENT_SOFT))
                    .text_color(rgb(tokens::ACCENT))
            })
    }
}
