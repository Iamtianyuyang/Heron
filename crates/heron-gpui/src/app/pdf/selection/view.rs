use super::*;
use crate::app::design::{controls, tokens};

fn painted(page: Bounds<Pixels>, rect: NormalizedRect) -> Bounds<Pixels> {
    Bounds::new(
        page.origin + point(page.size.width * rect.x, page.size.height * rect.y),
        size(page.size.width * rect.width, page.size.height * rect.height),
    )
}

fn traverse_modes(event: &gpui::KeyDownEvent, window: &mut Window, cx: &mut gpui::App) {
    let modifiers = event.keystroke.modifiers;
    if event.keystroke.key != "tab"
        || modifiers.control
        || modifiers.platform
        || modifiers.alt
        || window.default_prevented()
    {
        return;
    }
    if modifiers.shift {
        window.focus_prev(cx);
    } else {
        window.focus_next(cx);
    }
    cx.stop_propagation();
}

impl HeronApp {
    pub(in crate::app) fn selectable_pdf_page(
        &self,
        page: gpui::Div,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let entity = cx.entity();
        let layout = entity.clone();
        page.track_focus(&self.pdf_text.focus)
            .when(matches!(self.pdf_text.layer, Layer::Ready(_)), |page| {
                page.cursor(gpui::CursorStyle::IBeam)
            })
            .on_key_down(cx.listener(Self::on_pdf_text_key))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::begin_pdf_text))
            .on_mouse_move(cx.listener(Self::move_pdf_text))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::finish_pdf_text))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::finish_pdf_text))
            .child(
                gpui::canvas(
                    move |bounds, _window, cx| {
                        let app = layout.read(cx);
                        app.pdf_text.bounds.set(Some(bounds));
                    },
                    move |bounds, _, window, cx| {
                        let reader = &entity.read(cx).pdf_text;
                        if let Some((_, selected)) = &reader.selected {
                            for rect in &selected.rects {
                                window.paint_quad(fill(
                                    painted(bounds, *rect),
                                    rgba((ACCENT << 8) | 0x48),
                                ));
                            }
                        }
                    },
                )
                .absolute()
                .left(px(0.))
                .top(px(0.))
                .size_full(),
            )
    }

    pub(in crate::app) fn pdf_mode_controls(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tool = self.reading_pair.as_ref().map(|pair| pair.tool);
        let paired = self.both_panes_visible();
        let modes = [
            (
                PdfTool::Wire,
                "连线",
                "pdf-mode-wire",
                "连线模式：拖动圆点建立关联或调整位置，已有框和连线始终显示",
            ),
            (
                PdfTool::Box,
                "框选",
                "pdf-mode-box",
                "框选模式：拖动空白处画新框，拖动已有框移动位置，拖边角手柄改大小，Shift+拖动在框内画子框",
            ),
            (
                PdfTool::Text,
                "选字",
                "pdf-mode-text",
                "选字模式：拖动选择文字并 Ctrl+C 复制，已有框选和连线不会隐藏",
            ),
        ];
        let visible = if paired { &modes[..] } else { &modes[1..] };
        let selected = visible.iter().position(|(mode, ..)| Some(*mode) == tool);
        div()
            .flex_none()
            .flex()
            .items_center()
            .relative()
            .debug_selector(|| "desk-mode-group".into())
            .rounded(px(tokens::CONTROL_RADIUS))
            .bg(rgb(tokens::BG))
            .text_size(px(tokens::CAPTION))
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_key_down(traverse_modes)
            .child(controls::tinted_tool_slider(
                selected,
                visible.len(),
                tokens::ACCENT,
            ))
            .children(visible.iter().copied().map(|(value, label, id, hint)| {
                let active = tool == Some(value);
                div()
                    .id(id)
                    .debug_selector(move || id.to_string())
                    .role(gpui::Role::Button)
                    .accessibility_id(id)
                    .aria_label(label)
                    .aria_selected(active)
                    .tooltip(move |_, cx| {
                        cx.new(|_| crate::app::sidebar::NavigationTip(hint.to_owned()))
                            .into()
                    })
                    .focusable()
                    .tab_stop(true)
                    .focus_visible(|style| {
                        style.shadow(vec![gpui::BoxShadow::new(
                            px(0.),
                            px(0.),
                            rgb(tokens::ACCENT).into(),
                        )
                        .spread_radius(px(2.))
                        .inset()])
                    })
                    .flex()
                    .items_center()
                    .justify_center()
                    .flex_none()
                    .rounded(px(tokens::CONTROL_RADIUS))
                    .w(px(controls::TOOL_WIDTH))
                    .h(px(controls::TOOL_HEIGHT))
                    .text_color(rgb(if active {
                        tokens::PANEL
                    } else {
                        tokens::MUTED
                    }))
                    .when(active, |button| {
                        button.font_weight(gpui::FontWeight::SEMIBOLD)
                    })
                    .on_key_down(
                        cx.listener(move |app, event: &gpui::KeyDownEvent, window, cx| {
                            if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                                switch_pdf_tool(app, value, window, cx);
                                cx.stop_propagation();
                            }
                        }),
                    )
                    .when(!active, |button| {
                        button
                            .cursor_pointer()
                            .hover(|style| style.bg(rgba(tokens::BORDER_RGBA)))
                            .on_click(cx.listener(move |app, _, window, cx| {
                                switch_pdf_tool(app, value, window, cx);
                            }))
                    })
                    .child(label)
            }))
    }
}

fn switch_pdf_tool(
    app: &mut HeronApp,
    value: PdfTool,
    window: &mut Window,
    cx: &mut Context<HeronApp>,
) {
    if let Some(pair) = &mut app.reading_pair {
        pair.cancel_wire_drag();
    }
    if app.guard_paper_navigation(cx) {
        return;
    }
    let switching = app
        .reading_pair
        .as_ref()
        .is_some_and(|pair| pair.tool != value);
    if switching && app.paper_gesture_active() {
        app.cancel_paper_box(cx);
    }
    if value != PdfTool::Text {
        app.pdf_text.clear();
    }
    if let Some(pair) = &mut app.reading_pair {
        pair.set_tool(value);
        window.focus(&app.root_focus, cx);
        cx.notify();
    }
}
