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

fn render_block_content(
    block: &Block,
    window: &mut Window,
    font_size: f32,
    color: u32,
    depth: usize,
) -> AnyElement {
    match &block.kind {
        BlockKind::Heading {
            level, id, inlines, ..
        } => {
            let size = match level {
                HeadingLevel::H1 => tokens::TITLE + tokens::GRID,
                HeadingLevel::H2 => tokens::TITLE + 2.,
                HeadingLevel::H3 => tokens::TITLE,
                HeadingLevel::H4 => tokens::BODY + 1.,
                HeadingLevel::H5 | HeadingLevel::H6 => tokens::BODY,
            };
            let style = base_style(size, TEXT, FontWeight::BOLD);
            let text = render_inlines(inlines, &style, window);
            let heading_id = id
                .clone()
                .unwrap_or_else(|| format!("h-{index}", index = block.range.start));
            div()
                .id(("md-heading", block.range.start))
                .debug_selector(move || format!("md-heading-{heading_id}"))
                .w_full()
                .pt(px(8.))
                .pb(px(3.))
                .text_size(px(size))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(TEXT))
                .child(text)
                .into_any_element()
        }
        BlockKind::Paragraph { inlines } => {
            let style = base_style(font_size, color, FontWeight::NORMAL);
            let text = render_inlines(inlines, &style, window);
            div()
                .debug_selector(|| "md-quote".to_string())
                .w_full()
                .pb(px(tokens::GRID))
                .line_height(px(font_size * 1.72))
                .text_size(px(font_size))
                .text_color(rgb(color))
                .child(text)
                .into_any_element()
        }
        BlockKind::BlockQuote { kind, blocks } => {
            let label = kind.map(quote_label);
            let mut body = div().flex().flex_col().gap_1().min_w(px(0.));
            if let Some(label) = label {
                body = body.child(
                    div()
                        .text_size(px(tokens::CAPTION))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(WARN))
                        .child(label),
                );
            }
            for child in blocks {
                body = body.child(render_block_content(
                    child,
                    window,
                    font_size,
                    MUTED,
                    depth + 1,
                ));
            }
            div()
                .w_full()
                .pl_3()
                .pr_1()
                .py_1()
                .border_l_2()
                .border_color(rgb(tokens::ACCENT_SOFT))
                .child(body)
                .into_any_element()
        }
        BlockKind::CodeBlock {
            kind,
            language,
            text,
        } => {
            let label = language
                .clone()
                .or_else(|| kind.language().map(str::to_string));
            let mut container = div()
                .debug_selector(|| "md-code-block".to_string())
                .w_full()
                .my_2()
                .rounded_md()
                .border_1()
                .border_color(rgba(tokens::BORDER_RGBA))
                .bg(rgb(tokens::BG))
                .overflow_hidden();
            if let Some(label) = label {
                container = container.child(
                    div()
                        .px_3()
                        .py_1()
                        .border_b_1()
                        .border_color(rgba(tokens::BORDER_RGBA))
                        .text_size(px(tokens::CAPTION))
                        .text_color(rgb(MUTED))
                        .child(label),
                );
            }
            let lines = text.lines().collect::<Vec<_>>();
            let mut code = div()
                .id(("md-code-scroll", block.range.start))
                .overflow_x_scroll()
                .w_full()
                .px_3()
                .py_2()
                .flex()
                .flex_col()
                .font_family(code_font())
                .text_size(px(tokens::CODE))
                .line_height(px(tokens::CODE_LINE))
                .text_color(rgb(TEXT));
            if lines.is_empty() {
                code = code.child(" ");
            }
            for line in lines {
                code = code.child(
                    div()
                        .min_h(px(tokens::CODE_LINE))
                        .whitespace_nowrap()
                        .child(if line.is_empty() {
                            " ".to_string()
                        } else {
                            line.to_string()
                        }),
                );
            }
            container.child(code).into_any_element()
        }
        BlockKind::HtmlBlock { text } => div()
            .w_full()
            .my_1()
            .px_3()
            .py_2()
            .rounded_md()
            .bg(rgb(SIDEBAR))
            .font_family(code_font())
            .text_size(px(tokens::CAPTION))
            .text_color(rgb(MUTED))
            .child(text.clone())
            .into_any_element(),
        BlockKind::List { start, items } => {
            let mut list = div().w_full().flex().flex_col().gap_1().pb_1();
            for (item_index, item) in items.iter().enumerate() {
                list = list.child(render_list_item(
                    item,
                    start.map(|value| value + item_index as u64),
                    window,
                    font_size,
                    depth,
                ));
            }
            list.into_any_element()
        }
        BlockKind::DefinitionList { entries } => {
            let mut list = div().w_full().flex().flex_col().gap_2().pb_1();
            for entry in entries {
                list = list.child(render_definition(entry, window, font_size, depth));
            }
            list.into_any_element()
        }
        BlockKind::Table {
            alignments,
            header,
            rows,
        } => render_table(alignments, header, rows, window, font_size),
        BlockKind::Rule => div()
            .w_full()
            .h(px(1.))
            .my_3()
            .bg(rgba(tokens::BORDER_RGBA))
            .into_any_element(),
        BlockKind::FootnoteDefinition { label, blocks } => {
            let mut container = div().w_full().flex().flex_row().gap_2().pb_1();
            container = container.child(
                div()
                    .flex_none()
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(ACCENT))
                    .child(format!("[^{label}]")),
            );
            let mut body = div().flex_1().min_w(px(0.)).flex().flex_col().gap_1();
            for child in blocks {
                body = body.child(render_block_content(
                    child,
                    window,
                    font_size,
                    color,
                    depth + 1,
                ));
            }
            container.child(body).into_any_element()
        }
        BlockKind::MathBlock { formula } => render_math_block(formula, window, font_size),
        BlockKind::Metadata { .. } => div().into_any_element(),
    }
}

fn render_list_item(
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

fn render_definition(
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

fn render_table(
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

fn render_table_cell(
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

fn quote_label(kind: BlockQuoteKind) -> &'static str {
    match kind {
        BlockQuoteKind::Note => "提示",
        BlockQuoteKind::Tip => "技巧",
        BlockQuoteKind::Important => "重要",
        BlockQuoteKind::Warning => "注意",
        BlockQuoteKind::Caution => "警告",
    }
}

fn base_style(font_size: f32, color: u32, weight: FontWeight) -> TextStyle {
    TextStyle {
        font_family: ui_font().into(),
        font_size: px(font_size).into(),
        line_height: px(font_size * 1.72).into(),
        color: rgb(color).into(),
        font_weight: weight,
        ..Default::default()
    }
}

fn render_inlines(spans: &[InlineSpan], base: &TextStyle, window: &mut Window) -> AnyElement {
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

fn collect_inline(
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

fn push_inline_segment(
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

fn inline_plain_text(spans: &[InlineSpan]) -> String {
    spans.iter().map(InlineSpan::plain_text).collect()
}

fn render_math_block(formula: &MathFormula, window: &mut Window, font_size: f32) -> AnyElement {
    let _ = window;
    let formula_size = (font_size + 2.5).max(14.0);
    let layout = if formula.layout.is_empty() {
        div()
            .font_family(math_font())
            .text_size(px(formula_size))
            .text_color(rgb(TEXT))
            .child(if formula.fallback_text.is_empty() {
                formula.latex.clone()
            } else {
                formula.fallback_text.clone()
            })
            .into_any_element()
    } else {
        render_math_nodes(&formula.layout.nodes, formula_size, TEXT)
    };
    let mut container = div()
        .debug_selector(|| "md-math-block".to_string())
        .w_full()
        .my_2()
        .py_3()
        .px_3()
        .rounded_md()
        .bg(rgb(tokens::BG))
        .flex()
        .flex_col()
        .items_center()
        .gap_1()
        .child(layout);
    if !formula.is_valid() {
        let diagnostic = formula
            .diagnostics
            .first()
            .map(|item| item.message.as_str())
            .unwrap_or("公式无法完整排版");
        container = container.child(
            div()
                .text_size(px(tokens::CAPTION))
                .text_color(rgb(WARN))
                .child(format!("{diagnostic} · 原式：{}", formula.latex)),
        );
    }
    container.into_any_element()
}

fn render_math_nodes(nodes: &[MathNode], font_size: f32, color: u32) -> AnyElement {
    if nodes.len() == 1 {
        return render_math_node(&nodes[0], font_size, color);
    }
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(font_size / 17.))
        .font_family(math_font())
        .text_size(px(font_size))
        .text_color(rgb(color))
        .children(
            nodes
                .iter()
                .map(|node| render_math_node(node, font_size, color)),
        )
        .into_any_element()
}

// Use the math font's letterlike glyphs without modifying searchable source text.
fn math_letter(style: MathStyle, ch: char) -> char {
    let alphabet = match style {
        MathStyle::DoubleStruck => "𝔸𝔹ℂ𝔻𝔼𝔽𝔾ℍ𝕀𝕁𝕂𝕃𝕄ℕ𝕆ℙℚℝ𝕊𝕋𝕌𝕍𝕎𝕏𝕐ℤ𝕒𝕓𝕔𝕕𝕖𝕗𝕘𝕙𝕚𝕛𝕜𝕝𝕞𝕟𝕠𝕡𝕢𝕣𝕤𝕥𝕦𝕧𝕨𝕩𝕪𝕫𝟘𝟙𝟚𝟛𝟜𝟝𝟞𝟟𝟠𝟡",
        MathStyle::Script => "𝒜ℬ𝒞𝒟ℰℱ𝒢ℋℐ𝒥𝒦ℒℳ𝒩𝒪𝒫𝒬ℛ𝒮𝒯𝒰𝒱𝒲𝒳𝒴𝒵𝒶𝒷𝒸𝒹ℯ𝒻ℊ𝒽𝒾𝒿𝓀𝓁𝓂𝓃ℴ𝓅𝓆𝓇𝓈𝓉𝓊𝓋𝓌𝓍𝓎𝓏",
        MathStyle::Fraktur => "𝔄𝔅ℭ𝔇𝔈𝔉𝔊ℌℑ𝔍𝔎𝔏𝔐𝔑𝔒𝔓𝔔ℜ𝔖𝔗𝔘𝔙𝔚𝔛𝔜ℨ𝔞𝔟𝔠𝔡𝔢𝔣𝔤𝔥𝔦𝔧𝔨𝔩𝔪𝔫𝔬𝔭𝔮𝔯𝔰𝔱𝔲𝔳𝔴𝔵𝔶𝔷",
        _ => return ch,
    };
    let index = match ch {
        'A'..='Z' => ch as usize - 'A' as usize,
        'a'..='z' => ch as usize - 'a' as usize + 26,
        '0'..='9' => ch as usize - '0' as usize + 52,
        _ => return ch,
    };
    alphabet.chars().nth(index).unwrap_or(ch)
}

fn render_math_node(node: &MathNode, font_size: f32, color: u32) -> AnyElement {
    render_math_with_margin(node, font_size, color, 0.)
}

pub(crate) fn render_math_with_margin(
    node: &MathNode,
    font_size: f32,
    color: u32,
    margin: f32,
) -> AnyElement {
    match node {
        MathNode::Text(text) | MathNode::Operator { label: text, .. } => div()
            .line_height(px(font_size * 1.22))
            .font_family(math_font())
            .text_size(px(font_size))
            .text_color(rgb(color))
            .child(text.clone())
            .into_any_element(),
        MathNode::Row(nodes) => render_math_nodes(nodes, font_size, color),
        MathNode::Boxed(nodes) => div()
            .border_1()
            .border_color(rgb(color))
            .px(px(font_size * 0.35))
            .py(px(font_size * 0.17))
            .child(render_math_nodes(nodes, font_size, color))
            .into_any_element(),
        MathNode::Matrix {
            left,
            right,
            rows,
            columns,
            numbers,
        } => {
            let numbered = !numbers.is_empty();
            let cols =
                rows.first().map_or(1, |row| row.len().max(1)) as u16 + 2 * u16::from(numbered);
            let tag_width = font_size
                * (numbers
                    .iter()
                    .flatten()
                    .map(|s| s.chars().count())
                    .max()
                    .unwrap_or(0) as f32
                    * 0.55
                    + 0.75);
            let mut children = Vec::with_capacity(rows.len() * cols as usize);
            for (i, row) in rows.iter().enumerate() {
                if numbered {
                    children.push(div().w(px(tag_width + margin)));
                }
                for (cell, alignment) in row.iter().zip(columns) {
                    let cell_box = div().flex().items_center();
                    children.push(
                        match alignment {
                            MathAlignment::Left => cell_box.justify_start(),
                            MathAlignment::Right => cell_box.justify_end(),
                            MathAlignment::Center => cell_box.justify_center(),
                        }
                        .child(render_math_node(cell, font_size, color)),
                    );
                }
                if numbered {
                    children.push(
                        div()
                            .flex()
                            .items_center()
                            .justify_end()
                            .min_w(px(tag_width + margin))
                            .pl(px(margin))
                            .font_family(paper_text_font())
                            .text_color(rgb(color))
                            .text_size(px(font_size))
                            .line_height(px(font_size * 1.22))
                            .debug_selector(|| "math-row-number".into())
                            .child(numbers[i].clone().unwrap_or_default()),
                    );
                }
            }
            let cells = div()
                .grid()
                .grid_cols_max_content(cols)
                .gap_x(px(font_size
                    * if columns.starts_with(&[MathAlignment::Right, MathAlignment::Left]) {
                        0.2
                    } else {
                        0.65
                    }))
                .gap_y(px(font_size * 0.27))
                .children(children);
            let fence = |ch: char| {
                let size = font_size * (rows.len() as f32 * 1.23).clamp(1.15, 5.);
                div()
                    .font_family(math_font())
                    .text_color(rgb(color))
                    .text_size(px(size))
                    .line_height(px(size))
                    .child(ch.to_string())
            };
            div()
                .flex()
                .items_center()
                .gap(px(font_size * 0.14))
                .when(*left != ' ', |b| b.child(fence(*left)))
                .child(cells)
                .when(*right != ' ', |b| b.child(fence(*right)))
                .into_any_element()
        }
        MathNode::Styled { style, body } => {
            if matches!(
                style,
                MathStyle::DoubleStruck | MathStyle::Script | MathStyle::Fraktur
            ) {
                return div()
                    .flex()
                    .items_center()
                    .children(body.iter().map(|node| {
                        if let MathNode::Text(text) = node {
                            let letters = text.chars().map(|ch| math_letter(*style, ch)).collect();
                            render_math_node(&MathNode::Text(letters), font_size, color)
                        } else {
                            render_math_node(node, font_size, color)
                        }
                    }))
                    .into_any_element();
            }
            let content = render_math_nodes(body, font_size, color);
            match style {
                MathStyle::Bold => div()
                    .font_weight(FontWeight::BOLD)
                    .child(content)
                    .into_any_element(),
                MathStyle::Italic => div().italic().child(content).into_any_element(),
                MathStyle::SansSerif => div()
                    .font_family(ui_font())
                    .child(content)
                    .into_any_element(),
                MathStyle::Monospace => div()
                    .font_family(code_font())
                    .child(content)
                    .into_any_element(),
                _ => content,
            }
        }
        MathNode::Fraction {
            numerator,
            denominator,
        } => {
            let factor = 0.88;
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(font_size / 17.))
                .mx(px(font_size / 8.5))
                .child(render_math_nodes(numerator, font_size * factor, color))
                .child(
                    div()
                        .w_full()
                        .min_w(px(font_size * 1.2))
                        .h(px(1.))
                        .bg(rgb(color)),
                )
                .child(render_math_nodes(denominator, font_size * factor, color))
                .into_any_element()
        }
        MathNode::Sqrt { index, body } => {
            let mut root = div()
                .flex()
                .flex_row()
                .items_start()
                .gap(px(font_size / 17.))
                .font_family(math_font())
                .text_size(px(font_size))
                .text_color(rgb(color));
            if let Some(index) = index {
                root = root.child(
                    div()
                        .text_size(px(font_size * 0.65))
                        .relative()
                        .top(px(-1.))
                        .child(render_math_nodes(index, font_size * 0.65, color)),
                );
            }
            root = root.child("√").child(
                div()
                    .border_t_1()
                    .border_color(rgb(color))
                    .pt(px(1.))
                    .px(px(font_size * 0.23))
                    .child(render_math_nodes(body, font_size, color)),
            );
            root.into_any_element()
        }
        MathNode::Script {
            base,
            superscript,
            subscript,
            stacked,
        } => {
            if *stacked {
                return div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .when_some(superscript.as_ref(), |el, s| {
                        el.child(render_math_nodes(s, font_size * 0.68, color))
                    })
                    .child(render_math_nodes(base, font_size, color))
                    .when_some(subscript.as_ref(), |el, s| {
                        el.child(render_math_nodes(s, font_size * 0.68, color))
                    })
                    .into_any_element();
            }
            let mut script_column = div()
                .flex()
                .flex_col()
                .items_start()
                .when(superscript.is_none(), |el| el.pt(px(font_size * 0.55)))
                .when(subscript.is_none(), |el| el.pb(px(font_size * 0.65)));
            if let Some(superscript) = superscript {
                script_column =
                    script_column.child(render_math_nodes(superscript, font_size * 0.68, color));
            }
            if let Some(subscript) = subscript {
                script_column =
                    script_column.child(render_math_nodes(subscript, font_size * 0.68, color));
            }
            div()
                .flex()
                .flex_row()
                .items_center()
                .child(render_math_nodes(base, font_size, color))
                .child(script_column)
                .into_any_element()
        }
        MathNode::Delimited { left, right, body } => div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(font_size / 17.))
            .child(
                div()
                    .font_family(math_font())
                    .text_size(px(font_size * 1.12))
                    .text_color(rgb(color))
                    .child(if left == "." {
                        String::new()
                    } else {
                        left.clone()
                    }),
            )
            .child(render_math_nodes(body, font_size, color))
            .child(
                div()
                    .font_family(math_font())
                    .text_size(px(font_size * 1.12))
                    .text_color(rgb(color))
                    .child(if right == "." {
                        String::new()
                    } else {
                        right.clone()
                    }),
            )
            .into_any_element(),
        MathNode::Accent { accent, body } => {
            let (glyph, bottom) = match accent {
                MathAccent::Bar | MathAccent::Overline => ("¯", false),
                MathAccent::Hat => ("^", false),
                MathAccent::Tilde => ("~", false),
                MathAccent::Vec => ("→", false),
                MathAccent::Dot => ("˙", false),
                MathAccent::Ddot => ("¨", false),
                MathAccent::Acute => ("´", false),
                MathAccent::Grave => ("`", false),
                MathAccent::Breve => ("˘", false),
                MathAccent::Check => ("ˇ", false),
                MathAccent::Underline => ("_", true),
            };
            let overlay = div()
                .absolute()
                .left_0()
                .right_0()
                .when(bottom, |this| this.bottom(px(-3.)))
                .when(!bottom, |this| this.top(px(-7.)))
                .flex()
                .justify_center()
                .font_family(math_font())
                .text_size(px(font_size * 0.8))
                .text_color(rgb(color))
                .child(glyph);
            div()
                .relative()
                .child(render_math_nodes(body, font_size, color))
                .child(overlay)
                .into_any_element()
        }
        MathNode::Space { em_hundredths } => div()
            .w(px(font_size * f32::from(*em_hundredths) / 100.))
            .h(px(1.))
            .into_any_element(),
        MathNode::LineBreak => div().w_full().h(px(font_size * 0.35)).into_any_element(),
        MathNode::Error { source, .. } => div()
            .font_family(math_font())
            .text_size(px(font_size))
            .text_color(rgb(ERROR))
            .child(source.clone())
            .into_any_element(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn math_alphabets_preserve_special_glyphs_and_non_letters() {
        for (style, source, expected) in [
            (MathStyle::DoubleStruck, "CERZ01", "ℂ𝔼ℝℤ𝟘𝟙"),
            (MathStyle::Script, "LNg0", "ℒ𝒩ℊ0"),
            (MathStyle::Fraktur, "HRz中", "ℌℜ𝔷中"),
        ] {
            let rendered: String = source.chars().map(|ch| math_letter(style, ch)).collect();
            assert_eq!(rendered, expected);
        }
    }

    #[test]
    fn block_ranges_cover_markdown_lines_for_scrolling() {
        let model = MarkdownModel::parse("# Title\n\npara\nsecond\n\n- one\n").unwrap();
        let ranges = block_line_ranges(&model);
        assert_eq!(ranges.len(), model.blocks().len());
        assert_eq!(block_index_for_line(&ranges, 1), Some(0));
        assert_eq!(block_index_for_line(&ranges, 3), Some(1));
        assert_eq!(block_index_for_line(&ranges, 6), Some(2));
        assert_eq!(block_index_for_line(&ranges, 99), Some(2));
        assert_eq!(block_index_for_line(&[], 1), None);
    }
}
