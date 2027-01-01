use super::*;

pub(in crate::app) fn inspector_button(
    label: &'static str,
    selector: &'static str,
    primary: bool,
    action: impl Fn(&mut HeronApp, &mut Window, &mut Context<HeronApp>) + 'static,
    cx: &mut Context<HeronApp>,
) -> AnyElement {
    div()
        .id(selector)
        .debug_selector(move || selector.to_string())
        .px_2()
        .py(px(4.))
        .rounded_md()
        .border_1()
        .border_color(if primary {
            rgb(ACCENT)
        } else {
            rgba(tokens::BORDER_RGBA)
        })
        .bg(rgb(if primary { ACCENT } else { PANEL }))
        .text_size(px(tokens::CAPTION))
        .text_color(rgb(if primary { PANEL } else { MUTED }))
        .cursor_pointer()
        .hover(|style| style.opacity(0.88))
        .on_click(cx.listener(move |this, _, window, cx| {
            cx.stop_propagation();
            action(this, window, cx);
        }))
        .child(label)
        .into_any_element()
}

pub(in crate::app) fn inspector_secondary_button(
    label: &'static str,
    selector: &'static str,
    action: impl Fn(&mut HeronApp, &mut Window, &mut Context<HeronApp>) + 'static,
    cx: &mut Context<HeronApp>,
) -> AnyElement {
    inspector_button(label, selector, false, action, cx)
}

pub(in crate::app) fn inspector_danger_button(
    label: &'static str,
    selector: &'static str,
    action: impl Fn(&mut HeronApp, &mut Window, &mut Context<HeronApp>) + 'static,
    cx: &mut Context<HeronApp>,
) -> AnyElement {
    div()
        .id(selector)
        .debug_selector(move || selector.to_string())
        .px_2()
        .py(px(3.))
        .rounded_md()
        .border_1()
        .border_color(rgba(tokens::BORDER_RGBA))
        .bg(rgb(PANEL))
        .text_size(px(tokens::CAPTION))
        .text_color(rgb(ERROR))
        .cursor_pointer()
        .hover(|style| style.bg(rgba(tokens::DIFF_DEL_RGBA)))
        .on_click(cx.listener(move |this, _, window, cx| {
            cx.stop_propagation();
            action(this, window, cx);
        }))
        .child(label)
        .into_any_element()
}

pub(in crate::app) struct InspectorInputElement {
    pub(in crate::app) app: Entity<HeronApp>,
    pub(in crate::app) field: InspectorField,
}

pub(in crate::app) struct InspectorInputPrepaint {
    pub(in crate::app) line: ShapedLine,
    pub(in crate::app) cursor: PaintQuad,
    pub(in crate::app) scroll_x: gpui::Pixels,
}
