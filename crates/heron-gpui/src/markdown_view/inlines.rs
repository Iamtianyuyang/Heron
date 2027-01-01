use super::blocks::*;
use super::math::*;
use super::*;

pub(super) fn render_list_item(
    item: &ListItem,
    ordinal: Option<u64>,
    window: &mut Window,
    font_size: f32,
    depth: usize,
) -> AnyElement {
    let marker = match item.task {
        Some(true) => "☑".to_string(),
        Some(false) => "☐".to_string(),
        None => match ordinal {
            Some(value) => format!("{value}."),
            None => "•".to_string(),
        },
    };
    let mut body = div().flex_1().min_w(px(0.)).flex().flex_col().gap_1();
    for block in &item.blocks {
        body = body.child(render_block_content(
            block,
            window,
            font_size,
            TEXT,
            depth + 1,
        ));
    }
    div()
        .w_full()
        .flex()
        .flex_row()
        .items_start()
        .gap_2()
        .pl(px((depth as f32 * 14.).min(84.)))
        .child(
            div()
                .w(px(20.))
                .flex_none()
                .text_align(TextAlign::Right)
                .text_size(px(font_size))
                .text_color(rgb(MUTED))
                .child(marker),
        )
        .child(body)
        .into_any_element()
}

pub(super) fn render_definition(
    entry: &DefinitionEntry,
    window: &mut Window,
    font_size: f32,
    depth: usize,
) -> AnyElement {
    let term_style = base_style(font_size, TEXT, FontWeight::BOLD);
    let mut container = div()
        .w_full()
        .flex()
        .flex_col()
        .gap_1()
        .child(render_inlines(&entry.term, &term_style, window));
    for definition in &entry.definitions {
        let mut body = div().w_full().pl_4().flex().flex_col().gap_1();
        for block in &definition.blocks {
            let element = render_block_content(block, window, font_size, MUTED, depth + 1);
            body = body.child(element);
        }
        container = container.child(body);
    }
    container.into_any_element()
}

pub(super) fn render_table(
    alignments: &[Alignment],
    header: &[TableCell],
    rows: &[Vec<TableCell>],
    window: &mut Window,
    font_size: f32,
) -> AnyElement {
    let mut table = div()
        .debug_selector(|| "md-table".to_string())
        .w_full()
        .my_2()
        .rounded_md()
        .border_1()
        .border_color(rgba(tokens::BORDER_RGBA))
        .overflow_hidden();
    if !header.is_empty() {
        let mut row = div().w_full().flex().flex_row().bg(rgb(SIDEBAR));
        for (column, cell) in header.iter().enumerate() {
            row = row.child(render_table_cell(
                cell,
                alignments.get(column).copied().unwrap_or(Alignment::None),
                true,
                window,
                font_size,
            ));
        }
        table = table.child(row);
    }
    for cells in rows {
        let mut row = div()
            .w_full()
            .flex()
            .flex_row()
            .border_t_1()
            .border_color(rgba(tokens::BORDER_RGBA))
            .bg(rgb(PANEL));
        for (column, cell) in cells.iter().enumerate() {
            row = row.child(render_table_cell(
                cell,
                alignments.get(column).copied().unwrap_or(Alignment::None),
                false,
                window,
                font_size,
            ));
        }
        table = table.child(row);
    }
    table.into_any_element()
}

pub(super) fn render_table_cell(
    cell: &TableCell,
    alignment: Alignment,
    header: bool,
    window: &mut Window,
    font_size: f32,
) -> AnyElement {
    let align = match alignment {
        Alignment::Center => TextAlign::Center,
        Alignment::Right => TextAlign::Right,
        Alignment::None | Alignment::Left => TextAlign::Left,
    };
    let style = base_style(
        font_size - 0.5,
        if header { TEXT } else { MUTED },
        if header {
            FontWeight::BOLD
        } else {
            FontWeight::NORMAL
        },
    );
    div()
        .flex_1()
        .min_w(px(0.))
        .px_2()
        .py_1()
        .text_align(align)
        .child(render_inlines(&cell.inlines, &style, window))
        .into_any_element()
}

pub(super) fn quote_label(kind: BlockQuoteKind) -> &'static str {
    match kind {
        BlockQuoteKind::Note => "提示",
        BlockQuoteKind::Tip => "技巧",
        BlockQuoteKind::Important => "重要",
        BlockQuoteKind::Warning => "注意",
        BlockQuoteKind::Caution => "警告",
    }
}

pub(super) fn base_style(font_size: f32, color: u32, weight: FontWeight) -> TextStyle {
    TextStyle {
        font_family: ui_font().into(),
        font_size: px(font_size).into(),
        line_height: px(font_size * 1.72).into(),
        color: rgb(color).into(),
        font_weight: weight,
        ..Default::default()
    }
}

pub(super) fn render_inlines(
    spans: &[InlineSpan],
    base: &TextStyle,
    window: &mut Window,
) -> AnyElement {
    let mut text = String::new();
    let mut highlights = Vec::new();
    let mut families = Vec::new();
    collect_inline(
        spans,
        HighlightStyle::default(),
        None,
        &mut text,
        &mut highlights,
        &mut families,
    );
    if text.is_empty() {
        return div().into_any_element();
    }
    let mut styled = StyledText::new(text).with_default_highlights(base, highlights);
    if !families.is_empty() {
        styled = styled.with_font_family_overrides(families);
    }
    let _ = window;
    styled.into_any_element()
}

pub(super) fn collect_inline(
    spans: &[InlineSpan],
    style: HighlightStyle,
    family: Option<&'static str>,
    text: &mut String,
    highlights: &mut Vec<(std::ops::Range<usize>, HighlightStyle)>,
    families: &mut Vec<(std::ops::Range<usize>, gpui::SharedString)>,
) {
    for span in spans {
        match &span.kind {
            InlineSpanKind::Text(value) => {
                push_inline_segment(text, highlights, families, value, style, family)
            }
            InlineSpanKind::Emphasis(children) => {
                let mut nested = style;
                nested.font_style = Some(FontStyle::Italic);
                collect_inline(children, nested, family, text, highlights, families);
            }
            InlineSpanKind::Strong(children) => {
                let mut nested = style;
                nested.font_weight = Some(FontWeight::BOLD);
                collect_inline(children, nested, family, text, highlights, families);
            }
            InlineSpanKind::Strikethrough(children) => {
                let mut nested = style;
                nested.strikethrough = Some(StrikethroughStyle {
                    thickness: px(1.),
                    color: Some(rgb(MUTED).into()),
                });
                collect_inline(children, nested, family, text, highlights, families);
            }
            InlineSpanKind::Superscript(children) | InlineSpanKind::Subscript(children) => {
                collect_inline(children, style, family, text, highlights, families);
            }
            InlineSpanKind::Code(value) => {
                let mut nested = style;
                nested.color = Some(rgb(ACCENT).into());
                nested.background_color = Some(rgb(tokens::BG).into());
                push_inline_segment(text, highlights, families, value, nested, Some(code_font()));
            }
            InlineSpanKind::Math(formula) => {
                let mut nested = style;
                nested.color = Some(rgb(ACCENT).into());
                push_inline_segment(
                    text,
                    highlights,
                    families,
                    &formula.fallback_text,
                    nested,
                    Some(math_font()),
                );
            }
            InlineSpanKind::RawHtml { text: html, .. } => {
                let mut nested = style;
                nested.color = Some(rgb(MUTED).into());
                push_inline_segment(text, highlights, families, html, nested, family);
            }
            InlineSpanKind::Link { children, .. } => {
                let mut nested = style;
                nested.color = Some(rgb(ACCENT).into());
                nested.underline = Some(UnderlineStyle {
                    thickness: px(1.),
                    color: Some(rgb(ACCENT).into()),
                    wavy: false,
                });
                collect_inline(children, nested, family, text, highlights, families);
            }
            InlineSpanKind::Image { alt, .. } => {
                let mut nested = style;
                nested.color = Some(rgb(MUTED).into());
                nested.font_style = Some(FontStyle::Italic);
                let alt = inline_plain_text(alt);
                let label = if alt.is_empty() {
                    "[图片]".to_string()
                } else {
                    format!("[图片：{alt}]")
                };
                push_inline_segment(text, highlights, families, &label, nested, family);
            }
            InlineSpanKind::FootnoteReference(label) => {
                let mut nested = style;
                nested.color = Some(rgb(ACCENT).into());
                push_inline_segment(
                    text,
                    highlights,
                    families,
                    &format!("[^{label}]"),
                    nested,
                    family,
                );
            }
            InlineSpanKind::SoftBreak => {
                push_inline_segment(text, highlights, families, " ", style, family)
            }
            InlineSpanKind::HardBreak => {
                push_inline_segment(text, highlights, families, "\n", style, family)
            }
        }
    }
}

pub(super) fn push_inline_segment(
    text: &mut String,
    highlights: &mut Vec<(std::ops::Range<usize>, HighlightStyle)>,
    families: &mut Vec<(std::ops::Range<usize>, gpui::SharedString)>,
    value: &str,
    style: HighlightStyle,
    family: Option<&'static str>,
) {
    if value.is_empty() {
        return;
    }
    let start = text.len();
    text.push_str(value);
    let end = text.len();
    if style != HighlightStyle::default() {
        highlights.push((start..end, style));
    }
    if let Some(family) = family {
        families.push((start..end, family.into()));
    }
}
