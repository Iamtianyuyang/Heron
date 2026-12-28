//! Wrap between atoms, then scale only atoms that cannot fit on an empty line.
use super::*;
use gpui::AvailableSpace;
use heron_markdown::{MathFormula, MathNode};

const BASE: f32 = 17.;
fn atom(node: &MathNode, font: f32) -> gpui::Div {
    div()
        .flex_none()
        .whitespace_nowrap()
        .line_height(px(font * 1.25))
        .child(crate::markdown_view::render_math_node(node, font, 0x174e4a))
}

fn fit(node: &MathNode, limit: Pixels, w: &mut Window, cx: &mut gpui::App) -> (f32, Pixels) {
    if matches!(node,MathNode::Text(t) if t.len()<=4)
        || matches!(node, MathNode::Space { .. } | MathNode::LineBreak)
    {
        return (BASE, px(0.));
    }
    let mut font = BASE;
    let mut natural = px(0.);
    for _ in 0..4 {
        let width = atom(node, font)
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
    text: &str,
    available: Pixels,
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
    let formula = MathFormula::parse(text, true);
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

    let mut smallest = BASE;
    let mut widest = px(0.);
    let mut line = div()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_center()
        .gap(px(2.))
        .w_full();
    for node in &formula.layout.nodes {
        if matches!(node, MathNode::LineBreak) {
            line = line.child(div().w_full().h(px(1.)));
            continue;
        }
        let (font, width) = fit(node, available, w, cx);
        widest = widest.max(width);
        smallest = smallest.min(font);
        line = line.child(
            atom(node, if actual.is_some() { BASE } else { font }).when(font < BASE, |el| {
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
    if smallest < BASE {
        let key = id.to_owned();
        let label = if actual.is_some() {
            "恢复适宽".to_owned()
        } else {
            format!("适宽 {:.0}% · 查看原尺寸", 100. * smallest / BASE)
        };
        return div()
            .w_full()
            .min_w(px(0.))
            .child(
                row()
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
