use super::*;

impl HeronApp {
    pub(in crate::app) fn pdf_zoom_controls(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let zoom = self.pdf_zoom;
        let controls = [
            ("pdf-zoom-out", "缩小", "−".into(), -STEP),
            ("pdf-zoom-reset", "恢复 100%", format!("{}%", zoom.0), 0),
            ("pdf-zoom-in", "放大", "+".into(), STEP),
        ];
        div()
            .flex()
            .items_center()
            .flex_none()
            .h(px(7. * tokens::GRID))
            .bg(rgb(tokens::BG))
            .rounded(px(tokens::CONTROL_RADIUS))
            .font_features(self.numerals.features())
            .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                window.prevent_default()
            })
            .children(controls.into_iter().map(|(id, title, label, step)| {
                let reset = step == 0;
                let enabled = reset || zoom.adjusted(step) != zoom;
                let tip = format!("{title} · Ctrl + 滚轮缩放 · Shift + 滚轮横移");
                let button = div()
                    .id(id)
                    .debug_selector(move || id.to_string())
                    .role(gpui::Role::Button)
                    .aria_label(title)
                    .tooltip(move |_, cx| cx.new(|_| sidebar::NavigationTip(tip.clone())).into())
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(tokens::CONTROL_RADIUS))
                    .h(px(24.))
                    .w(px(if reset { 56. } else { 24. }))
                    .text_size(px(if reset {
                        tokens::CAPTION
                    } else {
                        tokens::TITLE
                    }))
                    .when(reset, |value| {
                        value
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .bg(rgb(tokens::PANEL))
                    })
                    .text_color(rgb(if !enabled {
                        tokens::DISABLED
                    } else if reset && zoom != Zoom::default() {
                        tokens::ACCENT
                    } else {
                        tokens::TEXT
                    }))
                    .when(!enabled, |button| {
                        button.aria_description(if step < 0 {
                            "已到最小缩放"
                        } else {
                            "已到最大缩放"
                        })
                    })
                    .child(label);
                if enabled {
                    crate::app::design::controls::press_button(
                        button.cursor_pointer().hover(|style| {
                            style
                                .bg(rgb(tokens::ACCENT_SOFT))
                                .text_color(rgb(tokens::ACCENT))
                        }),
                        cx.listener(move |app, _: &gpui::ClickEvent, _, cx| {
                            let next = if reset {
                                Zoom::default()
                            } else {
                                app.pdf_zoom.adjusted(step)
                            };
                            app.change_pdf_zoom(next, None, cx);
                        }),
                    )
                    .into_any_element()
                } else {
                    button.into_any_element()
                }
            }))
    }
}
