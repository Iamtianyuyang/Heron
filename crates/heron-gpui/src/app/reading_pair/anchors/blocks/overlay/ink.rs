use super::plan::*;
use super::*;

impl Overlay {
    pub(in crate::app::reading_pair::anchors::blocks) fn emphasis(
        &self,
        index: usize,
    ) -> drawing::Emphasis {
        let port = &self.ports[index];
        if port.active {
            if port.endpoint.paper {
                drawing::Emphasis::Paper
            } else {
                drawing::Emphasis::Code
            }
        } else if self.related[index] {
            drawing::Emphasis::Related
        } else if self.crowded {
            drawing::Emphasis::Quiet
        } else {
            drawing::Emphasis::Rest
        }
    }

    /// Auto/Focus 的渐进可见度只调墨色深浅；几何、宽度层级与命中都不变。
    pub(in crate::app::reading_pair::anchors::blocks) fn wire_stroke_ink(
        &self,
        wire: &Wire,
        stroke: Stroke,
        hovered: Option<usize>,
    ) -> gpui::Hsla {
        if let Some(tint) = self.bundle_tint(wire, hovered) {
            return tint;
        }
        let ink = wire_ink(wire.color, wire.active, self.review.is_some());
        if self.review.is_some() || !self.progressive {
            return ink;
        }
        let hovered = hovered == Some(wire.paper) || hovered == Some(wire.code);
        let related = self.related.get(wire.paper).copied().unwrap_or(false)
            || self.related.get(wire.code).copied().unwrap_or(false);
        ink.opacity(density::wire_opacity(stroke, wire.active, hovered, related))
    }

    pub(in crate::app::reading_pair::anchors::blocks) fn paint_wires(
        &self,
        range: Range<usize>,
        app: &HeronApp,
        window: &mut Window,
        cx: &gpui::App,
    ) {
        if range.is_empty() {
            return;
        }
        let hovered = self.hovered_port(window);
        let redirect = app.wire_drag().and_then(drag::WireDrag::redirecting);
        let visible = self.wires[range.clone()]
            .iter()
            .enumerate()
            .filter(|(_, wire)| wire.displayed(hovered) != Stroke::Omitted);
        let mut paths = app
            .frame_wire_paths()
            .filter(|_| range.len() != self.wires.len() || visible.clone().nth(3).is_some())
            .map(RefCell::borrow_mut);
        #[cfg(debug_assertions)]
        let probe = app.drag_cache_probe();
        for (offset, wire) in visible {
            let index = range.start + offset;
            let stroke = wire.displayed(hovered);
            let width = if stroke == Stroke::Faint {
                density::FAINT_WIDTH
            } else {
                stroke_width(wire.active)
            };
            let route = self.route(wire);
            let shape = Curve::routed(route.clone(), width);
            let path = match &mut paths {
                Some(paths) => {
                    #[cfg(debug_assertions)]
                    if let Some(probe) = probe {
                        probe.wire_cached.inc();
                    }
                    paths.get_or_build(index, shape, |curve| {
                        #[cfg(debug_assertions)]
                        if let Some(probe) = probe {
                            probe.wire_builds.inc();
                        }
                        curve.build()
                    })
                }
                None => {
                    #[cfg(debug_assertions)]
                    if let Some(probe) = probe {
                        probe.wire_direct.inc();
                    }
                    shape.build()
                }
            };
            let Some(path) = path else {
                #[cfg(debug_assertions)]
                if let Some(probe) = probe {
                    probe.wire_failed.inc();
                }
                continue;
            };
            window.paint_path(path, self.wire_stroke_ink(wire, stroke, hovered));
            if let Some(pair) = &app.reading_pair {
                // 撤销断线时线已经回来了，动画的几何从这一帧的 route 补上；颜色与线色一致。
                pair.anchors
                    .motion
                    .adopt_retract(&wire.id, &route, wire.color);
            }
            #[cfg(test)]
            if let Some(pair) = &app.reading_pair {
                pair.anchors
                    .blocks
                    .painted_routes
                    .borrow_mut()
                    .insert(wire.id.clone(), route.clone());
            }
            if wire.active && redirect.is_none() && !cx.reduce_motion() {
                if let Some(t) = app.reading_pair.as_ref().and_then(|pair| {
                    pair.anchors
                        .motion
                        .trace_position(&wire.id, cx.background_executor().now())
                }) {
                    feedback::trace(&route, wire.color, t, window);
                }
            }
            #[cfg(debug_assertions)]
            if let Some(probe) = probe {
                probe.wire_paints.inc();
            }
        }
    }
}
