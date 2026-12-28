use super::*;
use crate::app::{canvas::CanvasPoint, canvas_ui::wire_path};

pub(super) struct Port {
    from: gpui::Point<Pixels>,
    target: Target,
    ink: u32,
}
impl HeronApp {
    pub(in crate::app) fn alternate_paper(&self) -> bool {
        self.tex.open
            || self.tex.cutting
            || self.tex.insert.is_some()
            || (!self.tex.hidden && self.has_inserts())
    }
    // Prepaint records endpoints in the actual clipped page fragments. The
    // uncut PDF's last PageLayout is never used for a reflowed insert.
    pub(super) fn tex_port(
        &self,
        targets: Vec<Target>,
        ink: u32,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let app = cx.entity();
        gpui::canvas(
            move |bounds, window, cx| {
                let a = app.read(cx);
                let from = point(bounds.right() - px(2.), bounds.center().y);
                if window.content_mask().bounds.contains(&from) {
                    let mut ports = a.tex.ports.borrow_mut();
                    ports.extend(targets.iter().filter(|t| t.live(a)).map(|t| Port {
                        from,
                        target: t.clone(),
                        ink,
                    }))
                }
            },
            |_, _, _, _| (),
        )
        .absolute()
        .top(px(0.))
        .left(px(0.))
        .size_full()
    }
    pub(in crate::app) fn tex_wires(&self, cx: &Context<Self>) -> AnyElement {
        let app = cx.entity();
        gpui::canvas(
            |_, _, _| (),
            move |_, _, window, cx| {
                let a = app.read(cx);
                let viewport = a.editor_scroll.bounds();
                for p in a.tex.ports.borrow_mut().drain(..) {
                    let start = a.editor_wrap.row_for(Position {
                        line: p.target.first,
                        column: 0,
                    });
                    let end = a.editor_wrap.row_for(Position {
                        line: p.target.last + 1,
                        column: 0,
                    });
                    let y = viewport.top()
                        + a.editor_scroll.offset().y
                        + px(tokens::CODE_TOP_PAD + tokens::CODE_LINE * (start + end) as f32 / 2.);
                    let to = point(viewport.left() + px(10.), y);
                    if !viewport.contains(&to) {
                        continue;
                    }
                    // Route through the gap between panes, keeping text unobstructed.
                    let from = point(p.from.x.max(viewport.left() - px(26.)), p.from.y);
                    if let Some(path) = wire_path(
                        CanvasPoint::new(from.x.into(), from.y.into()),
                        CanvasPoint::new(to.x.into(), to.y.into()),
                        true,
                        1.6,
                        false,
                    ) {
                        window.paint_path(path, rgb(p.ink))
                    }
                    for end in [from, to] {
                        window.paint_quad(
                            fill(
                                Bounds::new(end - point(px(3.), px(3.)), size(px(6.), px(6.))),
                                rgb(p.ink),
                            )
                            .corner_radii(px(3.)),
                        )
                    }
                }
            },
        )
        .absolute()
        .top(px(0.))
        .left(px(0.))
        .size_full()
        .into_any_element()
    }
}
