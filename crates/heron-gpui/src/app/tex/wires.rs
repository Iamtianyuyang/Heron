use super::*;
use crate::app::{canvas::CanvasPoint, canvas_ui::wire_path};
use heron_app::session::associations::Hit as AssociationHit;

pub(super) struct Port {
    from: gpui::Point<Pixels>,
    target: Target,
    hit: Option<AssociationHit>,
    ink: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WireBand {
    Above,
    Below,
    Rows { first: usize, rows: usize },
}

// The code side of a wire is the band of rows the link actually covers, never
// a guessed midpoint. Clipping keeps partly scrolled regions visible, and a
// range entirely outside the viewport becomes a directional edge tick.
fn wire_band(start: usize, end: usize, top: usize, bottom: usize) -> WireBand {
    let end = end.max(start + 1);
    if bottom <= top {
        return if end <= top {
            WireBand::Above
        } else {
            WireBand::Below
        };
    }
    if end <= top {
        WireBand::Above
    } else if start >= bottom {
        WireBand::Below
    } else {
        let first = start.max(top);
        let last = end.min(bottom);
        WireBand::Rows {
            first,
            rows: last - first,
        }
    }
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
        self.tex_page_ports(
            targets.into_iter().map(|target| (target, None)).collect(),
            ink,
            cx,
        )
    }

    pub(super) fn tex_page_ports(
        &self,
        targets: Vec<(Target, Option<AssociationHit>)>,
        ink: u32,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let app = cx.entity();
        gpui::canvas(
            move |bounds, window, cx| {
                let a = app.read(cx);
                let edge = point(bounds.right(), bounds.center().y);
                if window
                    .content_mask()
                    .bounds
                    .contains(&(edge - point(px(2.), px(0.))))
                {
                    let mut ports = a.tex.ports.borrow_mut();
                    ports.extend(
                        targets
                            .iter()
                            .filter(|(t, _)| t.live(a) || t.lead_only(a))
                            .map(|(t, hit)| Port {
                                hit: hit.clone(),
                                from: edge,
                                target: t.clone(),
                                ink,
                            }),
                    )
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
        let prepare = app.clone();
        gpui::canvas(
            move |_, window, cx| {
                let a = prepare.read(cx);
                // Drain even while hidden so stale ports never reach a later frame.
                let ports: Vec<Port> = a.tex.ports.borrow_mut().drain(..).collect();
                if a.session
                    .as_ref()
                    .is_none_or(|s| s.stroke_mode() == heron_app::StrokeMode::Hidden)
                {
                    return None;
                }
                let viewport = a.editor_scroll.bounds();
                let row_height = a.editor_wrap.row_height();
                if viewport.size.height <= px(0.) || row_height <= 0. {
                    return None;
                }
                let offset: f32 = a.editor_scroll.offset().y.into();
                let pad = tokens::CODE_TOP_PAD;
                let height: f32 = viewport.size.height.into();
                let top_row = ((-offset - pad) / row_height).floor().max(0.) as usize;
                let bottom_row = ((height - offset - pad) / row_height).ceil().max(0.) as usize;
                let gutter = px(crate::app::EDITOR_GUTTER_WIDTH);
                let left = viewport.left() + gutter;
                let right = viewport.right();
                let row_y = |row: usize| {
                    viewport.top() + a.editor_scroll.offset().y + px(pad + row_height * row as f32)
                };
                let mut leads = Vec::new();
                let mut frames = Vec::new();
                for p in ports {
                    if p.target.lead_only(a) {
                        leads.push((
                            p.from,
                            HeronApp::other_code_label(
                                &p.target.path,
                                p.target.first.saturating_add(1) as u32,
                            ),
                            p.ink,
                            p.hit,
                        ));
                        continue;
                    }
                    if !p.target.live(a) {
                        continue;
                    }
                    let start = a.editor_wrap.row_for(Position {
                        line: p.target.first,
                        column: 0,
                    });
                    let end = a.editor_wrap.row_for(Position {
                        line: p.target.last + 1,
                        column: 0,
                    });
                    let band = wire_band(start, end, top_row, bottom_row);
                    match band {
                        WireBand::Rows { first, rows } => {
                            // A partially visible first row can sit above the pane; its
                            // center and the frame stay inside the viewport.
                            let y = (row_y(first) + px(row_height / 2.))
                                .max(viewport.top() + px(2.))
                                .min(viewport.bottom() - px(2.));
                            let to = point(viewport.left() + px(12.), y);
                            if !viewport.contains(&to) {
                                continue;
                            }
                            let top = row_y(first).max(viewport.top());
                            let bottom = row_y(first + rows).min(viewport.bottom());
                            let frame =
                                Bounds::new(point(left, top), size(right - left, bottom - top));
                            frames.push((p, frame, to));
                        }
                        WireBand::Above | WireBand::Below => {
                            let arrow = if band == WireBand::Above {
                                "↑"
                            } else {
                                "↓"
                            };
                            leads.push((
                                p.from,
                                format!("{arrow} L{}", p.target.first + 1),
                                p.ink,
                                p.hit,
                            ));
                        }
                    }
                }
                Some((
                    frames,
                    HeronApp::prepare_destinations(leads, viewport, window),
                ))
            },
            move |_, state, window, cx| {
                let Some((frames, leads)) = state else { return };
                for (p, frame, to) in frames {
                    let dot = |window: &mut Window, at: gpui::Point<Pixels>| {
                        window.paint_quad(
                            fill(
                                Bounds::new(at - point(px(3.), px(3.)), size(px(6.), px(6.))),
                                rgb(p.ink),
                            )
                            .corner_radii(px(3.)),
                        )
                    };
                    let route = |window: &mut Window, to: gpui::Point<Pixels>| {
                        if let Some(path) = wire_path(
                            CanvasPoint::new(p.from.x.into(), p.from.y.into()),
                            CanvasPoint::new(to.x.into(), to.y.into()),
                            true,
                            1.6,
                            false,
                        ) {
                            window.paint_path(path, rgb(p.ink));
                        }
                    };
                    let ink = rgba((p.ink << 8) | 0x40);
                    window.paint_quad(
                        fill(frame, gpui::transparent_black())
                            .border_color(ink)
                            .border_widths(px(1.)),
                    );
                    route(window, to);
                    dot(window, p.from);
                    dot(window, to);
                }
                HeronApp::paint_destinations(&app, leads, window, cx);
            },
        )
        .absolute()
        .top(px(0.))
        .left(px(0.))
        .size_full()
        .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{wire_band, WireBand};

    #[test]
    fn fully_visible_range_keeps_every_row() {
        assert_eq!(wire_band(4, 9, 0, 20), WireBand::Rows { first: 4, rows: 5 });
    }

    #[test]
    fn partially_visible_range_clips_to_the_window() {
        assert_eq!(wire_band(2, 9, 5, 20), WireBand::Rows { first: 5, rows: 4 });
        assert_eq!(
            wire_band(4, 30, 0, 10),
            WireBand::Rows { first: 4, rows: 6 }
        );
        assert_eq!(
            wire_band(9, 12, 5, 11),
            WireBand::Rows { first: 9, rows: 2 }
        );
    }

    #[test]
    fn offscreen_ranges_become_directional_edge_bands() {
        assert_eq!(wire_band(0, 3, 5, 9), WireBand::Above);
        assert_eq!(wire_band(12, 14, 5, 9), WireBand::Below);
    }
}
