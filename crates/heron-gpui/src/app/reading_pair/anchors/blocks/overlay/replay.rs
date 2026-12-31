use super::*;
use gpui::StyleRefinement;
use std::rc::Rc;

#[cfg(test)]
mod tests;

pub(in crate::app::reading_pair::anchors::blocks) struct WireLayer {
    scale: f32,
    start: usize,
    strokes: Rc<[StrokePath]>,
    #[cfg(any(test, debug_assertions))]
    paints: Rc<Cell<usize>>,
}

struct StrokePath {
    curve: Curve,
    color: u32,
    path: gpui::Path,
}

impl Render for WireLayer {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        #[cfg(any(test, debug_assertions))]
        let paints = self.paints.clone();
        let strokes = self.strokes.clone();
        gpui::canvas(
            |_, _, _| (),
            move |_, _, window, _| {
                for stroke in strokes.iter() {
                    // 与 paint_wires 的非缓存淡线同一墨色：不提亮，只压到淡层不透明度。
                    window.paint_path(
                        stroke.path.clone(),
                        wire_ink(stroke.color, false, false).opacity(density::FAINT_OPACITY),
                    );
                }
                #[cfg(any(test, debug_assertions))]
                paints.set(strokes.len());
            },
        )
        .size_full()
    }
}

impl WireLayer {
    #[cfg(debug_assertions)]
    pub(super) fn record_paints(app: &HeronApp, cx: &gpui::App) {
        let Some(probe) = app.drag_cache_probe() else {
            return;
        };
        let Some(paths) = app.frame_wire_paths() else {
            return;
        };
        if let Some(layer) = &paths.borrow().layer {
            for _ in 0..layer.read(cx).paints.take() {
                probe.wire_cached.inc();
                probe.wire_paints.inc();
            }
        }
    }

    fn prepaint(
        layer: Entity<Self>,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut gpui::App,
    ) -> AnyElement {
        #[cfg(any(test, debug_assertions))]
        layer.read(cx).paints.set(0);
        let mut element = layer
            .cached(StyleRefinement::default().size_full())
            .into_any_element();
        element.prepaint_as_root(bounds.origin, bounds.size.into(), window, cx);
        element
    }
}

impl Overlay {
    #[cfg(test)]
    fn faint_run(&self) -> Option<Range<usize>> {
        self.faint_run_excluding(None)
    }

    /// 悬停端口所在的线必须由实时绘制处理，缓存层不得覆盖悬停提亮。
    fn faint_run_excluding(&self, hovered: Option<usize>) -> Option<Range<usize>> {
        if !self.bundle_routes.is_empty() {
            return None;
        }
        if self.review.is_some() || !self.passive_ports || self.wires.len() > paths::MAX_PATHS {
            return None;
        }
        let mut best = 0..0;
        let mut start = 0;
        for (index, wire) in self.wires.iter().enumerate() {
            if wire.stroke == Stroke::Omitted {
                return None;
            }
            let hovered_here = hovered == Some(wire.paper) || hovered == Some(wire.code);
            if wire.stroke != Stroke::Faint || wire.active || hovered_here {
                start = index + 1;
            } else if index + 1 - start > best.len() {
                best = start..index + 1;
            }
        }
        (best.len() >= 4).then_some(best)
    }

    fn faint_stroke(&self, index: usize) -> (Curve, u32) {
        let wire = &self.wires[index];
        let paper = &self.ports[wire.paper];
        (
            Curve::routed(self.route(wire), density::FAINT_WIDTH),
            paper.color,
        )
    }

    fn matches_layer(&self, prior: &WireLayer, range: Range<usize>, scale: f32) -> bool {
        prior.scale == scale
            && prior.start == range.start
            && prior.strokes.len() == range.len()
            && range.zip(prior.strokes.iter()).all(|(index, stroke)| {
                let (curve, color) = self.faint_stroke(index);
                curve == stroke.curve && color == stroke.color
            })
    }

    fn new_layer(&self, range: Range<usize>, cache: &WirePaths, scale: f32) -> Option<WireLayer> {
        let mut strokes = Vec::with_capacity(range.len());
        for index in range.clone() {
            let (curve, color) = self.faint_stroke(index);
            let path = cache.matching(index, &curve)?.clone();
            strokes.push(StrokePath { curve, color, path });
        }
        Some(WireLayer {
            scale,
            start: range.start,
            strokes: strokes.into(),
            #[cfg(any(test, debug_assertions))]
            paints: Rc::default(),
        })
    }

    pub(in crate::app::reading_pair::anchors) fn prepare_wires(
        &mut self,
        entity: &Entity<HeronApp>,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut gpui::App,
    ) {
        let app = entity.read(cx);
        let Some(paths) = app.frame_wire_paths() else {
            return;
        };
        let hovered = self.hovered_port(window);
        let Some(range) = self
            .faint_run_excluding(hovered)
            .filter(|_| app.wire_drag().is_none())
        else {
            paths.borrow_mut().layer = None;
            return;
        };
        let scale = window.scale_factor();
        let prior = paths.borrow().layer.clone();
        let layer = if let Some(layer) =
            prior.filter(|layer| self.matches_layer(layer.read(cx), range.clone(), scale))
        {
            layer
        } else {
            let mut cache = paths.borrow_mut();
            cache.layer = None;
            let Some(new) = self.new_layer(range.clone(), &cache, scale) else {
                return;
            };
            drop(cache);
            let layer = cx.new(|_| new);
            let Some(paths) = entity.read(cx).frame_wire_paths() else {
                return;
            };
            paths.borrow_mut().layer = Some(layer.clone());
            layer
        };
        let element = WireLayer::prepaint(layer, bounds, window, cx);
        self.prepared = Some((range, element));
    }
}
