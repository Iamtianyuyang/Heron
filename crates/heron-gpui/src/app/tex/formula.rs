//! Wrap between atoms, then scale only atoms that cannot fit on an empty line.
use super::*;
use gpui::AvailableSpace;
use heron_markdown::{MathFormula, MathNode};

#[derive(Default)]
pub(super) struct PaperMath {
    inputs: Vec<String>,
    formulas: Vec<MathFormula>,
}
impl PaperMath {
    pub(super) fn parse(&mut self, inputs: &[&str]) -> &[MathFormula] {
        if self.inputs != inputs {
            self.formulas = MathFormula::parse_paper(inputs);
            self.inputs = inputs.iter().map(|s| s.to_string()).collect();
        }
        &self.formulas
    }
}

// Only the paper and its rendered math pan horizontally. Keep interactive
// controls and editable source inside the visible portion of that paper.
#[derive(Clone, Copy)]
pub(super) struct VisiblePaper {
    pub left: Pixels,
    pub right: Pixels,
}
impl VisiblePaper {
    pub fn fit(self, line: gpui::Div) -> gpui::Div {
        line.ml(self.left).mr(self.right)
    }
}

#[derive(Clone, Copy)]
pub(super) struct PaperType {
    pub visible: VisiblePaper,
    pub font: f32,
    pub measure: f32,
    pub available: Pixels,
}

fn atom(node: &MathNode, font: f32, margin: f32) -> gpui::Div {
    div()
        .flex_none()
        .flex()
        .flex_col()
        .justify_center()
        .whitespace_nowrap()
        .line_height(px(tokens::paper_leading(font)))
        // The math child sets its own tighter leading, so the atom keeps the
        // paper row as a floor while a fraction or script can grow past it.
        .min_h(px(tokens::paper_leading(font)))
        .child(crate::markdown_view::render_math_with_margin(
            node, font, 0x161616, margin,
        ))
}

fn fit(
    node: &MathNode,
    limit: Pixels,
    base: f32,
    w: &mut Window,
    cx: &mut gpui::App,
) -> (f32, Pixels) {
    if matches!(node,MathNode::Text(t) if t.len()<=4)
        || matches!(node, MathNode::Space { .. } | MathNode::LineBreak)
    {
        return (base, px(0.));
    }
    let mut font = base;
    let mut natural = px(0.);
    for _ in 0..4 {
        let width = atom(node, font, 0.)
            .into_any_element()
            .layout_as_root(
                size(AvailableSpace::MaxContent, AvailableSpace::MaxContent),
                w,
                cx,
            )
            .width;
        natural = natural.max(width);
        if width <= limit {
            break;
        }
        font *= (limit / width) * 0.985;
    }
    (font, natural)
}
pub(super) fn preview(
    (text, formula): (&str, &MathFormula),
    PaperType {
        visible,
        available,
        font: base,
        measure,
    }: PaperType,
    id: &str,
    actual: Option<ScrollHandle>,
    w: &mut Window,
    cx: &mut Context<HeronApp>,
) -> AnyElement {
    if text.trim().is_empty() {
        return div()
            .text_color(rgb(MUTED))
            .child("输入 LaTeX 公式即可预览")
            .into_any_element();
    }

    if let Some(issue) = formula.diagnostics.first() {
        let (line, column) = text
            .chars()
            .take(issue.offset)
            .fold((1, 1), |(line, col), ch| {
                if ch == '\n' {
                    (line + 1, 1)
                } else {
                    (line, col + 1)
                }
            });
        let reason: String = issue.message.chars().take(96).collect();
        return div()
            .w_full()
            .text_color(rgb(tokens::WARN))
            .debug_selector(|| "tex-math-issue".into())
            .child(format!("第 {line} 行第 {column} 列 · {reason}"))
            .into_any_element();
    }

    if formula.layout.nodes.is_empty() {
        return div()
            .text_color(rgb(MUTED))
            .child("宏定义可在下文使用")
            .into_any_element();
    }
    let mut smallest = base;
    let mut widest = px(0.);
    let mut line = div()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_center()
        .gap_x(px(base * 0.08))
        .w_full();
    for node in &formula.layout.nodes {
        if matches!(node, MathNode::LineBreak) {
            line = line.child(div().w_full().h(px(1.)));
            continue;
        }
        let (font, width) = fit(node, available, base, w, cx);
        widest = widest.max(width);
        smallest = smallest.min(font);
        let margin = ((measure.min(f32::from(available) - 2.) - f32::from(width)) / 2.).max(0.);
        line = line.child(
            atom(node, if actual.is_some() { base } else { font }, margin)
                .when(font < base, |el| {
                    el.debug_selector(|| "tex-wide-atom".into())
                }),
        );
    }
    let block = div()
        .w_full()
        .min_w(px(0.))
        .id(SharedString::from(format!(
            "math-scroll-{id}-{}",
            actual.is_some()
        )))
        .debug_selector(|| "tex-math-viewport".into())
        .when_some(actual.as_ref(), |block, s| block.track_scroll(s))
        .overflow_x_scroll()
        .child(line.when(actual.is_some(), |el| el.min_w(widest)));
    if smallest < base {
        let key = id.to_owned();
        let label = if actual.is_some() {
            "恢复适宽".to_owned()
        } else {
            format!("适宽 {:.0}% · 查看原尺寸", 100. * smallest / base)
        };
        return div()
            .w_full()
            .min_w(px(0.))
            .child(
                visible
                    .fit(row())
                    .flex_wrap()
                    .justify_end()
                    .when_some(actual, |mut r, s| {
                        for (name, glyph, dir) in [("prev", "‹", 1.), ("next", "›", -1.)] {
                            let scroll = s.clone();
                            r = r.child(tool(
                                format!("tex-math-{name}-{id}"),
                                glyph,
                                false,
                                cx,
                                move |_, _, cx| {
                                    let step = scroll.bounds().size.width * 0.8;
                                    scroll.set_offset(point(
                                        (scroll.offset().x + step * dir).min(px(0.)),
                                        px(0.),
                                    ));
                                    cx.notify();
                                },
                            ));
                        }
                        r
                    })
                    .child(tool(
                        format!("tex-scale-{id}"),
                        label,
                        false,
                        cx,
                        move |a, _, cx| {
                            if a.tex.actual_size.remove(&key).is_none() {
                                a.tex.actual_size.insert(key.clone(), ScrollHandle::new());
                            }
                            cx.notify();
                        },
                    )),
            )
            .child(block)
            .into_any_element();
    }
    block.into_any_element()
}
