use gpui::{div, prelude::*, px, relative, rgb, rgba, AnyElement};

use super::super::tokens;

/// 骨架行数：三行足够表达「内容正在来」，再多只是噪音。
pub(in crate::app) const ROWS: usize = 3;

/// 一条 8 高的浅色占位短线，宽度是父容器的相对比例。
pub(in crate::app) fn loading_line(width: f32) -> gpui::Div {
    div()
        .w(relative(width))
        .h(px(2. * tokens::GRID))
        .rounded(px(2.))
        .bg(rgba(tokens::HOVER_RGBA))
}

/// 首屏加载骨架（p4-slice-plan.md §4 S3）。
///
/// 槽位与列表行同高（tokens::ROW = 32），列表加载完不会因为行高变化跳动；
/// 槽位里是一条 8 高的浅色短线，宽度 62% / 44% / 54%，读起来像占位的文字行，
/// 下面一句 CAPTION 说明在索引什么。没有循环闪烁。
pub(in crate::app) fn loading_rows(selector: &'static str, detail: &str) -> AnyElement {
    const BAR_WIDTHS: [f32; ROWS] = [0.62, 0.44, 0.54];
    let mut rows = div().flex().flex_col().w_full().gap(px(tokens::GRID));
    for (index, width) in BAR_WIDTHS.into_iter().enumerate() {
        rows = rows.child(
            div()
                .debug_selector(move || format!("{selector}-row-{index}"))
                .w_full()
                .h(px(tokens::ROW))
                .flex()
                .items_center()
                .child(loading_line(width)),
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
