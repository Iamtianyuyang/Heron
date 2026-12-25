use gpui::{div, prelude::*, px, rgb, AnyElement, FontWeight};

use super::super::tokens;

/// 空区块：一行标题 + 至多一行说明，不给按钮（p4-slice-plan.md §2 R7）。
/// 取色与字号全部来自 `tokens`，不留页面局部数值。
pub(in crate::app) fn empty_state(
    selector: &'static str,
    title: &str,
    detail: Option<&str>,
) -> AnyElement {
    let mut empty = div()
        .id(selector)
        .debug_selector(move || selector.to_string())
        .flex()
        .flex_col()
        .gap(px(tokens::GRID))
        .px(px(tokens::SECTION_GAP))
        .py(px(tokens::PAGE_PAD))
        .child(
            div()
                .text_size(px(tokens::BODY))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(tokens::TEXT))
                .child(title.to_string()),
        );
    if let Some(detail) = detail {
        empty = empty.child(
            div()
                .whitespace_normal()
                .text_size(px(tokens::CAPTION))
                .line_height(px(17.))
                .text_color(rgb(tokens::MUTED))
                .child(detail.to_string()),
        );
    }
    empty.into_any_element()
}
