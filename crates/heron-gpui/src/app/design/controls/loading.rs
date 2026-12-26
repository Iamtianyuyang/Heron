use gpui::{div, prelude::*, px, relative, rgb, rgba, AnyElement};

use super::super::tokens;

/// 骨架行数：三行足够表达「内容正在来」，再多只是噪音。
pub(in crate::app) const ROWS: usize = 3;

/// 首屏加载骨架（p4-slice-plan.md §4 S3）。
///
/// 行高与列表行一致（tokens::ROW = 32），列表加载完不会因为行高变化跳动；
/// 每行宽度 40%，下面一句 CAPTION 说明在索引什么。
pub(in crate::app) fn loading_rows(selector: &'static str, detail: &str) -> AnyElement {
    let mut rows = div().flex().flex_col().w_full().gap(px(tokens::GRID));
    for index in 0..ROWS {
        rows = rows.child(
            div()
                .debug_selector(move || format!("{selector}-row-{index}"))
                .w(relative(0.4))
                .h(px(tokens::ROW))
                .rounded(px(tokens::CONTROL_RADIUS))
                .bg(rgba(tokens::HOVER_RGBA)),
        );
    }
    div()
        .id(selector)
        .debug_selector(move || selector.to_owned())
        .flex_1()
        .min_h(px(0.))
        .w_full()
        .p(px(tokens::PAGE_PAD))
        .flex()
        .flex_col()
        .gap(px(tokens::SECTION_GAP))
        .child(rows)
        .child(
            div()
                .text_size(px(tokens::CAPTION))
                .text_color(rgb(tokens::MUTED))
                .child(detail.to_string()),
        )
        .into_any_element()
}
