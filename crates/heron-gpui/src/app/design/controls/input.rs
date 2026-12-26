use gpui::{div, prelude::*, px, rgb, rgba, BoxShadow, Div, SharedString, Stateful};

use super::super::tokens;

/// 输入框外框高度：7 × GRID = 28（与上下文条里的筛选按钮同高）。
pub(in crate::app) const INPUT_HEIGHT: f32 = 7. * tokens::GRID;

/// 文本输入的外观容器（p4-slice-plan.md §4 S3）。
///
/// 只提供高度、边框、内边距和聚焦指示；IME、光标、选区与键盘链路留在各页，
/// 由调用方把自己的输入元素挂成子元素。聚焦指示走外侧阴影而不是加粗边框，
/// 因此聚焦前后外框的 `debug_bounds` 完全一致。
pub(in crate::app) fn input(selector: &'static str, focused: bool) -> Stateful<Div> {
    let frame = div()
        .id(selector)
        .debug_selector(move || selector.to_owned())
        .flex()
        .items_center()
        .w_full()
        .min_w(px(0.))
        .flex_none()
        .cursor(gpui::CursorStyle::IBeam)
        .text_size(px(tokens::BODY))
        .text_color(rgb(tokens::TEXT))
        .h(px(INPUT_HEIGHT))
        .px(px(2. * tokens::GRID))
        .rounded(px(tokens::CONTROL_RADIUS))
        .border_1()
        .border_color(rgba(tokens::BORDER_RGBA))
        .bg(rgb(tokens::PANEL));
    if focused {
        frame.shadow(vec![BoxShadow::new(
            px(0.),
            px(0.),
            rgb(tokens::ACCENT).into(),
        )
        .spread_radius(px(2.))])
    } else {
        frame
    }
}

/// 空输入时的一行占位文案。
pub(in crate::app) fn placeholder(label: impl Into<SharedString>) -> Div {
    div()
        .min_w(px(0.))
        .overflow_hidden()
        .whitespace_nowrap()
        .truncate()
        .text_size(px(tokens::BODY))
        .text_color(rgb(tokens::DISABLED))
        .child(label.into())
}

/// 已输入值的单行显示（调用方负责先做单行化）。
pub(in crate::app) fn value(label: impl Into<SharedString>) -> Div {
    div()
        .min_w(px(0.))
        .overflow_hidden()
        .whitespace_nowrap()
        .truncate()
        .text_size(px(tokens::BODY))
        .text_color(rgb(tokens::TEXT))
        .child(label.into())
}
