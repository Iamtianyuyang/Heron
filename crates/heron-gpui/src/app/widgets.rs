//! Shared small controls: an inline panel button and the dialog button used by
//! the MCP panel, the research-copy dialogs and the window-close dialog.

use gpui::{
    div, prelude::*, px, rgb, AnyElement, Context, FocusHandle, IntoElement, SharedString, Window,
};

use super::{HeronApp, ACCENT, BORDER, ERROR, FAINT, PANEL, SIDEBAR, TEXT};

#[derive(Clone, Copy)]
pub(super) enum ButtonKind {
    Primary,
    Secondary,
    Danger,
}

pub(super) fn action_button(
    label: impl Into<SharedString>,
    selector: impl Into<String>,
    kind: ButtonKind,
    enabled: bool,
    action: impl Fn(&mut HeronApp, &mut Context<HeronApp>) + 'static,
    cx: &mut Context<HeronApp>,
) -> AnyElement {
    let label = label.into();
    let selector = selector.into();
    let id_selector = selector.clone();
    let debug_selector = selector;
    let (border, background, color) = match kind {
        ButtonKind::Primary => (
            if enabled { ACCENT } else { 0xCBD5E1 },
            if enabled { ACCENT } else { 0xCBD5E1 },
            PANEL,
        ),
        ButtonKind::Secondary => (BORDER, PANEL, if enabled { 0x374151 } else { FAINT }),
        ButtonKind::Danger => (
            if enabled { 0xF0D0D0 } else { BORDER },
            if enabled { 0xFFF7F7 } else { SIDEBAR },
            if enabled { ERROR } else { FAINT },
        ),
    };
    div()
        .id(id_selector)
        .debug_selector(move || debug_selector.clone())
        .px_2()
        .py(px(4.))
        .rounded_md()
        .border_1()
        .border_color(rgb(border))
        .bg(rgb(background))
        .when(enabled, |this| {
            this.cursor_pointer()
                .hover(|style| style.opacity(0.88))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    action(this, cx);
                }))
        })
        .text_size(px(11.))
        .font_weight(if matches!(kind, ButtonKind::Primary) {
            gpui::FontWeight::SEMIBOLD
        } else {
            gpui::FontWeight::NORMAL
        })
        .text_color(rgb(color))
        .child(label)
        .into_any_element()
}

pub(super) fn dialog_button(
    label: &'static str,
    selector: &'static str,
    kind: ButtonKind,
    focus: &FocusHandle,
    action: impl Fn(&mut HeronApp, &mut Window, &mut Context<HeronApp>) + 'static,
    cx: &mut Context<HeronApp>,
) -> AnyElement {
    let (border, background, color) = match kind {
        ButtonKind::Primary => (ACCENT, ACCENT, PANEL),
        ButtonKind::Secondary => (BORDER, PANEL, TEXT),
        ButtonKind::Danger => (0xF0D0D0, 0xFFF7F7, ERROR),
    };
    div()
        .id(selector)
        .debug_selector(|| selector.to_string())
        .track_focus(focus)
        .tab_stop(true)
        .px_3()
        .py(px(7.))
        .rounded_md()
        .border_1()
        .border_color(rgb(border))
        .focus(|style| style.border_color(rgb(ACCENT)))
        .bg(rgb(background))
        .cursor_pointer()
        .hover(|style| style.opacity(0.88))
        .on_click(cx.listener(move |this, _, window, cx| {
            cx.stop_propagation();
            action(this, window, cx);
        }))
        .text_size(px(11.))
        .font_weight(if matches!(kind, ButtonKind::Primary) {
            gpui::FontWeight::SEMIBOLD
        } else {
            gpui::FontWeight::NORMAL
        })
        .text_color(rgb(color))
        .child(label)
        .into_any_element()
}
