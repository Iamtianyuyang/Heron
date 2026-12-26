use gpui::{div, prelude::*, px, rgb, AnyElement, FontWeight, SharedString};

use super::super::tokens;

/// 区块标题字号：全站只有 CAPTION，不再让页面自选 10.5 / 11 / 12.5。
pub(in crate::app) const TITLE_SIZE: f32 = tokens::CAPTION;
/// 标题到正文的间距：2 × GRID = 8。
pub(in crate::app) const TITLE_GAP: f32 = 2. * tokens::GRID;

/// 页面区块（p4-slice-plan.md §2 R7）。
///
/// `body` 为空时整个区块返回 `None`——「区块内无内容就整块不渲染」由类型强制，
/// 页面不必再自己判断一次。区块容器、标题、正文各带一个 debug selector
/// （`{selector}` / `{selector}-title` / `{selector}-body`），供几何断言使用。
pub(in crate::app) fn section(
    selector: &'static str,
    title: &'static str,
    meta: Option<AnyElement>,
    body: Option<AnyElement>,
) -> Option<AnyElement> {
    let body = body?;
    let mut header = div()
        .flex()
        .flex_row()
        .items_center()
        .flex_wrap()
        .justify_between()
        .gap(px(tokens::GRID))
        .child(
            div()
                .flex_none()
                .debug_selector(move || format!("{selector}-title"))
                .text_size(px(TITLE_SIZE))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(tokens::MUTED))
                .child(title),
        );
    if let Some(meta) = meta {
        header = header.child(meta);
    }
    Some(
        div()
            .id(selector)
            .flex_none()
            .min_w(px(0.))
            .debug_selector(move || selector.to_owned())
            .flex()
            .flex_col()
            .w_full()
            .gap(px(TITLE_GAP))
            .child(header)
            .child(
                div()
                    .min_w(px(0.))
                    .w_full()
                    .debug_selector(move || format!("{selector}-body"))
                    .child(body),
            )
            .into_any_element(),
    )
}

/// 区块标题右侧的计数：CAPTION、MUTED、等宽数字。
pub(in crate::app) fn count(value: usize) -> AnyElement {
    div()
        .flex_none()
        .font_features(tokens::tnum(&gpui::FontFeatures::default()))
        .text_size(px(tokens::CAPTION))
        .text_color(rgb(tokens::MUTED))
        .child(value.to_string())
        .into_any_element()
}

/// 区块标题右侧的非计数说明（例如已解析的理论文档标题）：CAPTION、MUTED。
pub(in crate::app) fn note(label: impl Into<SharedString>) -> AnyElement {
    div()
        .min_w(px(0.))
        .max_w(px(40. * tokens::GRID))
        .overflow_hidden()
        .whitespace_nowrap()
        .truncate()
        .text_size(px(tokens::CAPTION))
        .text_color(rgb(tokens::MUTED))
        .child(label.into())
        .into_any_element()
}

/// 区块正文里的说明行：CAPTION、MUTED。四个区块共用同一套字号与颜色。
pub(in crate::app) fn hint(label: impl Into<SharedString>) -> AnyElement {
    div()
        .whitespace_normal()
        .line_height(px(5. * tokens::GRID))
        .text_size(px(tokens::CAPTION))
        .text_color(rgb(tokens::MUTED))
        .child(label.into())
        .into_any_element()
}
