use super::*;

impl Split {
    /// 分隔条可拖热区：接缝 ±2px 始终最上层。分隔条是界面 chrome，不参与
    /// 「端口 > 把手 > 框体 > 空白」这套内容命中（design/s3 §六，PM 已裁）。
    pub(super) fn seam_core(&self, width: Pixels, cx: &mut Context<HeronApp>) -> impl IntoElement {
        div()
            .id("desk-split-core")
            .debug_selector(|| "desk-split-core".into())
            .absolute()
            .left(self.geometry.left + width - px(2.))
            .top(px(0.))
            .w(px(4.))
            .h_full()
            .cursor_col_resize()
            .hover(|style| style.bg(rgba((tokens::ACCENT << 8) | 0x22)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|app, event: &gpui::MouseDownEvent, window, cx| {
                    // 端口命中热区内让位给端口：不 start_split、不 stop_propagation，事件冒泡到端口层。
                    if app.port_hit_at(event.position) {
                        return;
                    }
                    app.start_split(event, None, window, cx);
                }),
            )
    }

    pub(super) fn handle(
        &self,
        width: Pixels,
        window: &Window,
        cx: &mut Context<HeronApp>,
    ) -> impl IntoElement {
        let active = self.focus.is_focused(window);
        div()
            .id("desk-split")
            .debug_selector(|| "desk-split".into())
            .child({
                let entity = cx.entity();
                gpui::canvas(
                    move |bounds, _, cx| {
                        let app = entity.read(cx);
                        if app.collecting_sticky_obstacles() {
                            app.record_sticky_obstacle(bounds);
                        }
                    },
                    |_, _, _, _| (),
                )
                .absolute()
                .size_full()
            })
            .absolute()
            .left(self.geometry.left + width - px(3.))
            .top(px(0.))
            .w(px(6.))
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .track_focus(&self.focus)
            .cursor_col_resize()
            .hover(|style| style.bg(rgba((tokens::ACCENT << 8) | 0x22)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|app, event, window, cx| {
                    app.start_split(event, None, window, cx);
                }),
            )
            .child(div().w(px(3.)).h(px(26.)).rounded_full().bg(rgb(if active {
                tokens::ACCENT
            } else {
                tokens::DISABLED
            })))
    }

    pub(super) fn restore_strip(
        &self,
        hidden: CollapsedPane,
        _window: &Window,
        cx: &mut Context<HeronApp>,
    ) -> impl IntoElement {
        let (arrow, name) = match hidden {
            CollapsedPane::Paper => ("›", ["原", "文"]),
            CollapsedPane::Source => ("‹", ["代", "码"]),
        };
        let button = div()
            .id("desk-restore-split")
            .debug_selector(|| "desk-restore-split".into())
            .role(gpui::Role::Button)
            .aria_label(if hidden == CollapsedPane::Paper {
                "展开原文"
            } else {
                "展开代码"
            })
            .flex_none()
            .w(px(RESTORE_WIDTH))
            .h_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(tokens::GRID))
            .cursor_pointer()
            .bg(rgb(tokens::BG))
            .text_size(px(tokens::CAPTION))
            .text_color(rgb(tokens::MUTED))
            .hover(|style| {
                style
                    .bg(rgb(tokens::ACCENT_SOFT))
                    .text_color(rgb(tokens::ACCENT))
            })
            .child(div().text_size(px(tokens::TITLE)).child(arrow))
            .children(name);
        crate::app::design::controls::press_button(
            button,
            cx.listener(|app, _: &gpui::ClickEvent, window, cx| app.restore_split(window, cx)),
        )
        .with_focus_handle(self.focus.clone())
    }

    pub(super) fn guide(&self) -> Option<AnyElement> {
        let press = self.press.as_ref()?;
        let position = press.guide?;
        let geometry = self.geometry;
        let target = geometry.target(position, 0.5);
        let width = geometry.paper(target.ratio);
        let (offset, label) = if let Some(side) = target.collapsed {
            let label = match side {
                CollapsedPane::Paper => "松开收起原文",
                CollapsedPane::Source => "松开收起代码",
            };
            (
                (position - geometry.left).clamp(px(4.), geometry.width - px(4.)),
                label.to_owned(),
            )
        } else {
            let percent = ((width / geometry.width) * 100.).round() as u32;
            (width, format!("原文 {percent}% · 代码 {}%", 100 - percent))
        };
        let hint = (offset - px(74.)).clamp(px(0.), geometry.width - px(148.));
        Some(
            div()
                .absolute()
                .left(geometry.left + offset - px(1.))
                .top(px(0.))
                .debug_selector(|| "desk-split-guide".into())
                .h_full()
                .w(px(2.))
                .bg(rgb(tokens::ACCENT))
                .child(
                    div()
                        .absolute()
                        .top(press.hint_top())
                        .left(hint - offset)
                        .w(px(148.))
                        .h(px(26.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(tokens::CONTROL_RADIUS))
                        .bg(rgb(tokens::TEXT))
                        .text_color(rgb(tokens::PANEL))
                        .text_size(px(tokens::CAPTION))
                        .child(label),
                )
                .into_any_element(),
        )
    }
}
