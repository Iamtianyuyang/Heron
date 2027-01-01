//! `mcp.rs` 拆出的选择预览与材料行。

use super::*;
pub(crate) fn selection_excerpt(text: &str) -> String {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() > 60 {
        let mut clipped = collapsed.chars().take(60).collect::<String>();
        clipped.push('…');
        clipped
    } else {
        collapsed
    }
}

pub(crate) fn selection_row(
    kind: &str,
    origin: &str,
    label: &str,
    path: &str,
    excerpt: &str,
) -> AnyElement {
    div()
        .w_full()
        .p_2()
        .flex()
        .flex_col()
        .gap(px(2.))
        .min_h(px(tokens::ROW))
        .flex_none()
        .border_b_1()
        .border_color(rgba(tokens::BORDER_RGBA))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_1()
                .child(
                    div()
                        .text_size(px(tokens::CAPTION))
                        .text_color(rgb(tokens::ACCENT))
                        .child(format!("{kind} · {origin}")),
                )
                .child(
                    div()
                        .min_w(px(0.))
                        .flex_1()
                        .text_size(px(tokens::BODY))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(tokens::TEXT))
                        .whitespace_normal()
                        .child(label.to_string()),
                ),
        )
        .child(
            div()
                .text_size(px(tokens::CAPTION))
                .text_color(rgb(tokens::MUTED))
                .whitespace_normal()
                .child(path.to_string()),
        )
        .when(!excerpt.trim().is_empty(), |this| {
            this.child(
                div()
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(tokens::TEXT))
                    .whitespace_normal()
                    .child(excerpt.to_string()),
            )
        })
        .into_any_element()
}

pub(crate) fn mcp_region_material(region: &Region) -> Option<McpMaterialView> {
    if region.muted
        || region.review != Review::Confirmed
        || (region.label.trim().is_empty() && region.summary.trim().is_empty())
        || region.label.chars().count() > 1024
        || region.summary.chars().count() > 8192
    {
        return None;
    }
    Some(McpMaterialView {
        id: region.id.clone(),
        title: region.label.clone(),
        text: region.summary.clone(),
        source: region.theory.path.clone(),
    })
}

/// Width of the right-hand dock that hosts the external-client access panel.
pub(crate) const MCP_DOCK_WIDTH: f32 = 380.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum McpField {
    Receipt,
    Name,
}

#[derive(Clone, Default)]
pub(crate) struct McpFieldState {
    pub(crate) active: Option<McpField>,
    pub(crate) cursor: usize,
    pub(crate) anchor: Option<usize>,
    pub(crate) marked_range: Option<Range<usize>>,
    pub(crate) last_layout: Option<ShapedLine>,
    pub(crate) last_bounds: Option<Bounds<gpui::Pixels>>,
}

impl McpFieldState {
    pub(crate) fn clear_input_focus(&mut self) {
        self.active = None;
        self.cursor = 0;
        self.anchor = None;
        self.marked_range = None;
        self.last_layout = None;
        self.last_bounds = None;
    }
}

pub(crate) fn mcp_field_placeholder(field: McpField) -> String {
    match field {
        McpField::Receipt => "粘贴 heron_pair_desktop 返回的 JSON".to_string(),
        McpField::Name => "连接名称（可选）".to_string(),
    }
}
