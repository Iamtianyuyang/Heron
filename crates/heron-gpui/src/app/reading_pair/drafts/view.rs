use super::*;

impl HeronApp {
    pub(super) fn activate_parked_draft(
        &mut self,
        path: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let next = self.source_drafts.0.front();
        if !next.is_some_and(|draft| draft.path == path) {
            return;
        }
        if !self.activate_file_with_drafts(path, window, cx)
            && self.open_tree_source(path, window, cx)
        {
            self.dismiss_pair_drawer(cx);
        }
    }

    pub(in crate::app) fn render_close_draft(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let request = self.close_draft(cx)?.clone();
        let tip = request.path.clone();
        Some(
            div()
                .id("close-draft")
                .debug_selector(|| "close-draft".into())
                .role(gpui::Role::Button)
                .aria_label(format!("查看未保存草稿 {tip}"))
                .tooltip(move |_, cx| cx.new(|_| sidebar::NavigationTip(tip.clone())).into())
                .flex()
                .items_center()
                .gap(px(2. * tokens::GRID))
                .px(px(2. * tokens::GRID))
                .min_w(px(48.))
                .max_w(px(240.))
                .h(px(24.))
                .rounded(px(tokens::CONTROL_RADIUS))
                .text_size(px(tokens::CAPTION))
                .text_color(rgb(tokens::WARN))
                .bg(rgba(tokens::WARN_SOFT))
                .hover(|style| style.bg(rgba(tokens::WARN_HOVER)))
                .cursor_pointer()
                .child(
                    div()
                        .min_w(px(0.))
                        .flex()
                        .items_center()
                        .overflow_hidden()
                        .gap(px(tokens::GRID))
                        .child(
                            div()
                                .debug_selector(|| "close-draft-label".into())
                                .flex_none()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .child("未保存"),
                        )
                        .child(
                            div()
                                .debug_selector(|| "close-draft-path".into())
                                .min_w(px(0.))
                                .truncate()
                                .text_ellipsis_start()
                                .text_color(rgb(tokens::TEXT))
                                .child(request.path.clone()),
                        ),
                )
                .child(
                    div()
                        .debug_selector(|| "close-draft-view".into())
                        .flex_none()
                        .text_color(rgb(tokens::ACCENT))
                        .child("查看"),
                )
                .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                    window.prevent_default()
                })
                .on_click(cx.listener(move |app, _, window, cx| {
                    app.activate_close_draft(&request, window, cx);
                }))
                .into_any_element(),
        )
    }

    pub(in crate::app) fn render_draft_switch(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let drafts = &self.source_drafts.0;
        let path = drafts.front()?.path.clone();
        let tip = format!("切回 {path} · 点击可轮换源码草稿");
        Some(
            div()
                .id("desk-drafts")
                .debug_selector(|| "desk-drafts".to_string())
                .role(gpui::Role::Button)
                .aria_label(format!("切回源码草稿 {path}"))
                .tooltip(move |_, cx| cx.new(|_| sidebar::NavigationTip(tip.clone())).into())
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(tokens::CONTROL_RADIUS))
                .px(px(2. * tokens::GRID))
                .gap(px(tokens::GRID))
                .h(px(24.))
                .text_size(px(tokens::CAPTION))
                .font_features(self.numerals.features())
                .text_color(rgb(tokens::TEXT))
                .bg(rgb(tokens::BG))
                .cursor_pointer()
                .hover(|style| style.bg(rgb(tokens::ACCENT_SOFT)))
                .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                    window.prevent_default()
                })
                .on_click(cx.listener(move |app, _, window, cx| {
                    app.activate_parked_draft(&path, window, cx);
                }))
                .child("草稿")
                .child(
                    div()
                        .text_color(rgb(tokens::ACCENT))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(drafts.len().to_string()),
                )
                .into_any_element(),
        )
    }
}
