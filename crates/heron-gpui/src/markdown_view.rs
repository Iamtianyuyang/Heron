use gpui::{
    div, prelude::*, px, rgb, rgba, AnyElement, FontStyle, FontWeight, HighlightStyle,
    StrikethroughStyle, StyledText, TextAlign, TextStyle, UnderlineStyle, Window,
};
use heron_markdown::{
    Alignment, Block, BlockKind, BlockQuoteKind, DefinitionEntry, HeadingLevel, InlineSpan,
    InlineSpanKind, ListItem, MarkdownModel, MathAccent, MathAlignment, MathFormula, MathNode,
    MathStyle, TableCell,
};

use crate::app::design::tokens::{
    self, ACCENT, ACCENT_SOFT as HIGHLIGHT, DANGER as ERROR, MUTED, PANEL, SIDEBAR, TEXT, WARN,
};

fn ui_font() -> &'static str {
    if cfg!(windows) {
        "Microsoft YaHei UI"
    } else {
        "Noto Sans CJK SC"
    }
}

fn code_font() -> &'static str {
    if cfg!(windows) {
        "Cascadia Mono"
    } else {
        "DejaVu Sans Mono"
    }
}

// Equation tags are running text. A math font uses taller delimiters than
// the surrounding paper even when its digits have the correct height.
pub(crate) fn paper_text_font() -> &'static str {
    if cfg!(windows) {
        "Times New Roman"
    } else {
        "Liberation Serif"
    }
}

fn math_font() -> &'static str {
    if cfg!(windows) {
        "Cambria Math"
    } else {
        "STIX Two Math"
    }
}

pub(crate) fn block_line_ranges(model: &MarkdownModel) -> Vec<(usize, usize)> {
    let source = model.source();
    let mut line_starts = vec![0usize];
    for (index, byte) in source.bytes().enumerate() {
        if byte == b'\n' {
            line_starts.push(index + 1);
        }
    }
    model
        .blocks()
        .iter()
        .map(|block| {
            let start_line = line_for_offset(&line_starts, block.range.start);
            let end_offset = if block.range.end > block.range.start {
                block
                    .range
                    .end
                    .saturating_sub(1)
                    .min(source.len().saturating_sub(1))
            } else {
                block.range.start.min(source.len().saturating_sub(1))
            };
            let end_line = line_for_offset(&line_starts, end_offset).max(start_line);
            (start_line, end_line)
        })
        .collect()
}

pub(crate) fn block_index_for_line(ranges: &[(usize, usize)], line: usize) -> Option<usize> {
    if ranges.is_empty() {
        return None;
    }
    let line = line.max(1);
    if let Some(index) = ranges
        .iter()
        .position(|(start, end)| line >= *start && line <= *end)
    {
        return Some(index);
    }
    if let Some(index) = ranges.iter().position(|(_, end)| line <= *end) {
        return Some(index);
    }
    Some(ranges.len().saturating_sub(1))
}

fn line_for_offset(line_starts: &[usize], offset: usize) -> usize {
    line_starts.partition_point(|start| *start <= offset).max(1)
}

pub(crate) fn render_block(
    block: &Block,
    index: usize,
    highlighted: bool,
    window: &mut Window,
) -> AnyElement {
    let text = window.text_system();
    let font = text.resolve_font(&gpui::font(ui_font()));
    let reading_width = text.layout_width(font, px(tokens::BODY), '0') * 68.;
    let content = render_block_content(block, window, tokens::BODY, TEXT, 0);
    div()
        .id(("md-block", index))
        .debug_selector(move || format!("md-block-{index}"))
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .px(px(tokens::PAGE_PAD))
        .py(px(tokens::GRID))
        .when(highlighted, |this| this.bg(rgb(HIGHLIGHT)))
        .child(
            div()
                .w_full()
                .min_w(px(0.))
                .max_w(reading_width)
                .child(content),
        )
        .into_any_element()
}

mod blocks;
mod inlines;
mod math;
use blocks::*;
pub(crate) use math::render_math_with_margin;

#[cfg(test)]
mod tests;
