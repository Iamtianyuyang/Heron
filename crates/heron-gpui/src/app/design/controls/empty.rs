use gpui::{div, prelude::*, px, rgb, AnyElement, Div, FontWeight, Stateful};

use super::super::tokens;

fn message(selector: &'static str, title: &str, detail: Option<&str>) -> Stateful<Div> {
    div()
        .id(selector)
        .debug_selector(move || selector.to_owned())
        .min_w(px(0.))
        .flex()
        .flex_col()
        .gap(px(tokens::GRID))
        .whitespace_normal()
        .line_height(px(5. * tokens::GRID))
        .child(
            div()
                .text_size(px(tokens::BODY))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(tokens::TEXT))
                .child(title.to_owned()),
        )
        .children(detail.map(|text| {
            div()
                .text_size(px(tokens::CAPTION))
                .text_color(rgb(tokens::MUTED))
                .child(text.to_owned())
        }))
}

pub(in crate::app) fn empty_state(
    selector: &'static str,
    title: &str,
    detail: Option<&str>,
) -> AnyElement {
    message(selector, title, detail)
        .px(px(tokens::SECTION_GAP))
        .py(px(tokens::PAGE_PAD))
        .into_any_element()
}

pub(in crate::app) fn empty_state_action(
    selector: &'static str,
    title: &str,
    detail: Option<&str>,
    action: Option<AnyElement>,
) -> AnyElement {
    message(selector, title, detail)
        .flex_1()
        .min_h(px(0.))
        .w_full()
        .items_center()
        .justify_center()
        .p(px(tokens::PAGE_PAD))
        .text_center()
        .children(action.map(|button| div().pt(px(tokens::GRID)).child(button)))
        .into_any_element()
}
