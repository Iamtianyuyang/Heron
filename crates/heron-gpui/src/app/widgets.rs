//! Shared project actions. Disabled controls stay out of the keyboard focus order.
use super::{
    design::{controls, tokens},
    HeronApp,
};
use gpui::{
    div, prelude::*, px, rgb, rgba, AnyElement, Context, FocusHandle, SharedString, Window,
};

#[derive(Clone, Copy)]
pub(super) enum ButtonKind {
    Primary,
    Secondary,
    Danger,
}

fn frame(
    label: SharedString,
    selector: &'static str,
    kind: ButtonKind,
    enabled: bool,
) -> gpui::Stateful<gpui::Div> {
    let (surface, text, hover) = match kind {
        _ if !enabled => (tokens::BG, tokens::DISABLED, tokens::BG),
        ButtonKind::Primary => (tokens::ACCENT, tokens::PANEL, tokens::ACCENT_HOVER),
        ButtonKind::Secondary => (tokens::PANEL, tokens::TEXT, tokens::SIDEBAR),
        ButtonKind::Danger => (tokens::PANEL, tokens::DANGER, tokens::DANGER_SOFT),
    };
    div()
        .id(selector)
        .debug_selector(move || selector.into())
        .role(gpui::Role::Button)
        .aria_label(label.clone())
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .whitespace_nowrap()
        .rounded(px(tokens::CONTROL_RADIUS))
        .text_size(px(tokens::BODY))
        .text_color(rgb(text))
        .border_1()
        .border_color(rgba(tokens::BORDER_RGBA))
        .bg(rgb(surface))
        .when(enabled, |b| {
            b.cursor_pointer().hover(move |s| s.bg(rgb(hover)))
        })
        .when(matches!(kind, ButtonKind::Primary), |b| {
            b.font_weight(gpui::FontWeight::SEMIBOLD)
        })
        .child(label)
}

pub(super) fn action_button(
    label: impl Into<SharedString>,
    selector: &'static str,
    kind: ButtonKind,
    enabled: bool,
    action: impl Fn(&mut HeronApp, &mut Context<HeronApp>) + 'static,
    cx: &mut Context<HeronApp>,
) -> AnyElement {
    let button = frame(label.into(), selector, kind, enabled)
        .h(px(7. * tokens::GRID))
        .px_2();
    if !enabled {
        return button.aria_description("不可用").into_any_element();
    }
    let button = controls::press_button(
        button,
        cx.listener(move |app, _, _, cx| {
            cx.stop_propagation();
            action(app, cx);
        }),
    );
    match kind {
        ButtonKind::Primary => button.on_accent().into_any_element(),
        _ => button.into_any_element(),
    }
}

pub(super) fn dialog_button(
    label: &'static str,
    selector: &'static str,
    kind: ButtonKind,
    focus: &FocusHandle,
    action: impl Fn(&mut HeronApp, &mut Window, &mut Context<HeronApp>) + 'static,
    cx: &mut Context<HeronApp>,
) -> AnyElement {
    frame(label.into(), selector, kind, true)
        .h(px(tokens::ROW))
        .px_3()
        .rounded(px(tokens::GRID))
        .track_focus(focus)
        .tab_stop(true)
        .focus(|style| {
            style.border_color(rgb(if matches!(kind, ButtonKind::Primary) {
                tokens::TEXT
            } else {
                tokens::ACCENT
            }))
        })
        .active(|style| {
            style.bg(rgb(if matches!(kind, ButtonKind::Primary) {
                tokens::ACCENT_HOVER
            } else {
                tokens::NAV_SELECTED
            }))
        })
        .on_click(cx.listener(move |app, _, window, cx| {
            cx.stop_propagation();
            action(app, window, cx);
        }))
        .into_any_element()
}
