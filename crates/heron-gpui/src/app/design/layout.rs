//! 自定义元素请求布局时的公共形状：宽度占满、高度一行。

use gpui::{relative, App, LayoutId, Pixels, Style, Window};

/// 单行元素的布局：宽度占满，高度取行高与 `min_height` 的较大者。
pub(crate) fn single_line_row(window: &mut Window, min_height: Pixels, cx: &mut App) -> LayoutId {
    let mut style = Style::default();
    style.size.width = relative(1.).into();
    style.size.height = window.line_height().max(min_height).into();
    window.request_layout(style, [], cx)
}
