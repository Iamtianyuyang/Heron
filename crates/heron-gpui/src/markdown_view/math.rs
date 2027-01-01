use super::*;

pub(super) fn inline_plain_text(spans: &[InlineSpan]) -> String {
    spans.iter().map(InlineSpan::plain_text).collect()
}

pub(super) fn render_math_block(
    formula: &MathFormula,
    window: &mut Window,
    font_size: f32,
) -> AnyElement {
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

pub(super) fn render_math_nodes(nodes: &[MathNode], font_size: f32, color: u32) -> AnyElement {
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
pub(super) fn math_letter(style: MathStyle, ch: char) -> char {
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

pub(super) fn render_math_node(node: &MathNode, font_size: f32, color: u32) -> AnyElement {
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
