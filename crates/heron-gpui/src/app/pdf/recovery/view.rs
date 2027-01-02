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
            .children([0.92, 0.78, 0.55].map(crate::app::design::controls::loading_line))
    }

    pub(in crate::app) fn render_pdf_error(
        &self,
        error: &str,
        request: Option<Request>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let generation = self.pdf_generation;
        let message = if request.is_none() && error.starts_with("invalid PDF: ") {
            "请检查文件是否损坏，或换成有效的 PDF 后重试。"
        } else {
            error
        }
        .to_owned();
        let detail = error.to_owned();
        let (label, selector) = if request.is_some() {
            ("重新渲染", "pdf-page-retry")
        } else {
            ("重新读取", "pdf-open-retry")
        };
        let guard = self.paper_action_guard(cx);
        let retry = if let Some(reason) = guard {
            div()
                .flex()
                .items_center()
                .gap(px(2. * GRID))
                .min_w(px(0.))
                .max_w(relative(1.))
                .text_color(rgb(tokens::MUTED))
                .child(div().min_w(px(0.)).truncate().child(reason))
                .when(request.is_none(), |row| {
                    row.child(pdf_open_project_button(cx))
                })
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
                .rounded(px(GRID))
                .flex()
                .items_center()
                .cursor_pointer()
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(rgb(tokens::ACCENT))
                .bg(rgb(tokens::PANEL))
                .border_1()
                .border_color(rgba(tokens::BORDER_RGBA))
                .hover(|style| style.bg(rgba(tokens::HOVER_RGBA)))
                .active(|style| style.bg(rgb(tokens::NAV_SELECTED)))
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
        let actions = if request.is_none() {
            div()
                .flex()
                .flex_wrap()
                .justify_center()
                .gap(px(2. * GRID))
                .child(retry)
                .when(guard.is_none(), |row| {
                    row.child(pdf_open_project_button(cx))
                })
                .into_any_element()
        } else {
            retry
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
                            .text_size(px(tokens::BODY))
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
                    .debug_selector(|| "pdf-error-message".into())
                    .role(gpui::Role::Label)
                    .aria_label(message.clone())
                    .max_w(relative(1.))
                    .min_w(px(0.))
                    .when(request.is_some(), |item| {
                        item.truncate().text_ellipsis_middle()
                    })
                    .text_color(rgb(if request.is_some() {
                        tokens::DANGER
                    } else {
                        tokens::MUTED
                    }))
                    .when(request.is_none(), |message| {
                        message
                            .text_size(px(tokens::BODY))
                            .whitespace_normal()
                            .text_center()
                            .line_height(px(tokens::CODE_LINE))
                    })
                    .child(message)
                    .tooltip(move |_, cx| {
                        cx.new(|_| sidebar::NavigationTip(detail.clone())).into()
                    }),
            )
            .child(actions)
            .into_any_element()
    }
}

fn pdf_open_project_button(cx: &mut Context<HeronApp>) -> AnyElement {
    let button = div()
        .id("pdf-open-project")
        .debug_selector(|| "pdf-open-project".into())
        .role(gpui::Role::Button)
        .aria_label("打开项目…")
        .flex_none()
        .h(px(7. * GRID))
        .px(px(3. * GRID))
        .rounded(px(GRID))
        .flex()
        .items_center()
        .cursor_pointer()
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(rgb(tokens::MUTED))
        .border_1()
        .border_color(rgba(tokens::BORDER_RGBA))
        .hover(|style| style.bg(rgba(tokens::HOVER_RGBA)))
        .active(|style| style.bg(rgb(tokens::NAV_SELECTED)))
        .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
            window.prevent_default()
        })
        .child("打开项目…");
    crate::app::design::controls::press_button(
        button,
        cx.listener(|app, _: &gpui::ClickEvent, _, cx| {
            app.open_project_action(cx);
        }),
    )
    .into_any_element()
}
