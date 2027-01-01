use super::*;

impl Split {
    /// Neutral dotted breathing room between the document and its source. The
    /// canvas paints faint 1 DIP dots on a 16 DIP grid instead of adding child
    /// elements per dot, and the thin side rules keep the gap readable as a
    /// seam. The grip on the right edge adjusts the strip width.
    pub(super) fn gap_lane(&self, gap: Pixels, cx: &mut Context<HeronApp>) -> impl IntoElement {
        let dot = rgba((tokens::BORDER_RGBA & 0xffff_ff00) | 0x66);
        div()
            .id("desk-pair-gap")
            .debug_selector(|| "desk-pair-gap".into())
            .flex_none()
            .flex()
            .h_full()
            .w(gap)
            .overflow_hidden()
            .bg(rgb(0xf8f9f7))
            .border_l_1()
            .border_r_1()
            .border_color(rgba(tokens::BORDER_RGBA))
            .child(
                gpui::canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        let step = 16.;
                        let origin_x = f32::from(bounds.origin.x);
                        let origin_y = f32::from(bounds.origin.y);
                        let end_x = origin_x + f32::from(bounds.size.width);
                        let end_y = origin_y + f32::from(bounds.size.height);
                        let mut y = origin_y + step * 0.5;
                        while y < end_y {
                            let mut x = origin_x + step * 0.5;
                            while x < end_x {
                                window.paint_quad(gpui::fill(
                                    gpui::Bounds {
                                        origin: gpui::point(px(x), px(y)),
                                        size: gpui::size(px(1.), px(1.)),
                                    },
                                    dot,
                                ));
                                x += step;
                            }
                            y += step;
                        }
                    },
                )
                .absolute()
                .size_full(),
            )
            .child(self.gap_grip(cx))
    }

    /// Small draggable grip on the right edge of the strip. It only claims the
    /// top 44 DIP, so ports and wires farther down keep their own clicks, and a
    /// double click restores the automatic width.
    pub(super) fn gap_grip(&self, cx: &mut Context<HeronApp>) -> impl IntoElement {
        div()
            .id("desk-pair-gap-grip")
            .debug_selector(|| "desk-pair-gap-grip".into())
            .role(gpui::Role::Button)
            .aria_label("调整连线条宽度，双击恢复自动")
            .group("desk-pair-gap-grip")
            .absolute()
            .top(px(0.))
            .right(px(0.))
            .w(px(6.))
            .h(px(44.))
            .flex()
            .items_center()
            .justify_center()
            .cursor_col_resize()
            .hover(|style| style.bg(rgba((tokens::ACCENT << 8) | 0x22)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|app, event: &gpui::MouseDownEvent, window, cx| {
                    app.start_gap_split(event, window, cx);
                }),
            )
            .child(
                div()
                    .w(px(3.))
                    .h(px(18.))
                    .rounded_full()
                    .bg(rgb(tokens::DISABLED)),
            )
            .child(
                div()
                    .absolute()
                    .top(px(46.))
                    .right(px(2.))
                    .w(px(148.))
                    .h(px(26.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(tokens::CONTROL_RADIUS))
                    .bg(rgb(tokens::TEXT))
                    .text_color(rgb(tokens::PANEL))
                    .text_size(px(tokens::CAPTION))
                    .opacity(0.)
                    .group_hover("desk-pair-gap-grip", |style| style.opacity(1.))
                    .child("拖动调宽 · 双击恢复"),
            )
    }
}
