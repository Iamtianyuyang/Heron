use super::*;
use crate::app::design::tokens::{self, GRID};

impl HeronApp {
    pub(in crate::app) fn pdf_loading(label: impl Into<SharedString>) -> gpui::Div {
        div()
            .debug_selector(|| "pdf-loading".into())
            .w_full()
            .max_w(px(72. * GRID))
            .min_w(px(0.))
            .px(px(4. * GRID))
            .flex()
            .flex_col()
            .gap(px(2. * GRID))
            .text_size(px(tokens::CAPTION))
            .text_color(rgb(tokens::MUTED))
            .child(label.into())
            .children([0.75, 1., 0.6].map(|width| {
                div()
                    .rounded_sm()
                    .h(px(3. * GRID))
                    .w(relative(width))
                    .bg(rgb(tokens::ACCENT_SOFT))
            }))
    }

    pub(in crate::app) fn render_pdf_error(
        &self,
        error: &str,
        request: Option<Request>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let generation = self.pdf_generation;
        let message = error.to_owned();
        let (label, selector) = if request.is_some() {
            ("重新渲染", "pdf-page-retry")
        } else {
            ("重新打开 PDF", "pdf-open-retry")
        };
        let retry = if let Some(reason) = self.paper_action_guard(cx) {
            div()
                .flex_none()
                .text_color(rgb(tokens::MUTED))
                .child(reason)
                .into_any_element()
        } else {
            let button = div()
                .id(selector)
                .debug_selector(move || selector.into())
                .role(gpui::Role::Button)
                .aria_label(label)
                .flex_none()
                .h(px(7. * GRID))
                .px(px(3. * GRID))
                .rounded(px(tokens::CONTROL_RADIUS))
                .flex()
                .items_center()
                .cursor_pointer()
                .text_color(rgb(tokens::ACCENT))
                .bg(rgb(tokens::PANEL))
                .hover(|style| style.bg(rgb(tokens::ACCENT_SOFT)))
                .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                    window.prevent_default()
                })
                .child(label);
            crate::app::design::controls::press_button(
                button,
                cx.listener(move |app, _: &gpui::ClickEvent, _, cx| {
                    app.retry_pdf(generation, request, cx);
                }),
            )
            .into_any_element()
        };
        div()
            .id(("pdf-failure", generation as usize))
            .w_full()
            .min_w(px(0.))
            .flex()
            .items_center()
            .justify_center()
            .gap(px(2. * GRID))
            .bg(rgb(tokens::BG))
            .text_size(px(tokens::CAPTION))
            .when(request.is_none(), |panel| {
                panel.flex_1().flex_col().p(px(4. * GRID)).child(
                    div()
                        .text_size(px(tokens::BODY))
                        .text_color(rgb(tokens::DANGER))
                        .child("无法打开 PDF"),
                )
            })
            .when(request.is_some(), |panel| {
                panel.flex_none().px(px(4. * GRID)).py(px(GRID))
            })
            .child(
                div()
                    .id("pdf-error-message")
                    .role(gpui::Role::Label)
                    .aria_label(message.clone())
                    .max_w(relative(1.))
                    .min_w(px(0.))
                    .truncate()
                    .text_ellipsis_middle()
                    .text_color(rgb(tokens::DANGER))
                    .child(message.clone())
                    .tooltip(move |_, cx| {
                        cx.new(|_| sidebar::NavigationTip(message.clone())).into()
                    }),
            )
            .child(retry)
            .into_any_element()
    }
}
