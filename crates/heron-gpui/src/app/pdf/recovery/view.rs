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
            .gap(px(tokens::SECTION_GAP))
            .text_size(px(tokens::BODY))
            .text_color(rgb(tokens::MUTED))
            .child(label.into())
            .children([0.75, 1., 0.6].map(|width| {
                div()
                    .rounded_sm()
                    .h(px(3. * GRID))
                    .w(relative(width))
                    .bg(rgba(tokens::HOVER_RGBA))
            }))
    }

    pub(in crate::app) fn render_pdf_error(
        &self,
        error: &str,
        request: Option<Request>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let generation = self.pdf_generation;
        let message = if request.is_none() && error.starts_with("invalid PDF: ") {
            "文件可能已损坏或格式不正确，请检查文件后重试。"
        } else {
            error
        }
        .to_owned();
        let detail = error.to_owned();
        let (label, selector) = if request.is_some() {
            ("重新渲染", "pdf-page-retry")
        } else {
            ("重新打开 PDF", "pdf-open-retry")
        };
        let retry = if let Some(reason) = self.paper_action_guard(cx) {
            div()
                .min_w(px(0.))
                .max_w(relative(1.))
                .truncate()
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
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(rgb(tokens::ACCENT))
                .bg(rgb(tokens::ACCENT_SOFT))
                .hover(|style| style.bg(rgb(tokens::ACCENT)).text_color(rgb(tokens::PANEL)))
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
            .bg(rgb(tokens::PANEL))
            .text_size(px(tokens::CAPTION))
            .when(request.is_none(), |panel| {
                panel
                    .flex_1()
                    .flex_col()
                    .gap(px(tokens::SECTION_GAP))
                    .p(px(tokens::PAGE_PAD))
                    .child(
                        div()
                            .text_size(px(tokens::TITLE))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(rgb(tokens::TEXT))
                            .child("无法打开 PDF"),
                    )
            })
            .when(request.is_some(), |panel| {
                panel
                    .bg(rgb(tokens::BG))
                    .flex_none()
                    .px(px(tokens::PAGE_PAD))
                    .py(px(GRID))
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
                    .text_color(rgb(if request.is_some() {
                        tokens::DANGER
                    } else {
                        tokens::MUTED
                    }))
                    .when(request.is_none(), |message| {
                        message.text_size(px(tokens::BODY))
                    })
                    .child(message)
                    .tooltip(move |_, cx| {
                        cx.new(|_| sidebar::NavigationTip(detail.clone())).into()
                    }),
            )
            .child(retry)
            .into_any_element()
    }
}
