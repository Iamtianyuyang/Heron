use super::inlines::*;
use super::math::*;
use super::*;

pub(super) fn render_block_content(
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
