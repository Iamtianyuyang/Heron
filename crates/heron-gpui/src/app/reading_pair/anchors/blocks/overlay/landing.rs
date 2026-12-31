use super::*;

impl Overlay {
    /// A research copy can resolve a wire to edited rows. Its end is
    /// visible but never becomes a drag target, even on a cached frame.
    pub(super) fn paint_readonly_end(&self, index: usize, _app: &HeronApp, window: &mut Window) {
        let port = &self.ports[index];
        let Some(wire) = self.wires.iter().rev().find(|wire| wire.code == index) else {
            return;
        };
        if port.endpoint.paper
            || wire.displayed(self.hovered_port(window)) == Stroke::Omitted
            || self.route(wire).at(1.) != Some(port.center)
        {
            return;
        }
        let radius = px(ports::PORT_RADIUS - 1.);
        let delta = point(radius, radius);
        let circle = Bounds::from_corners(port.center - delta, port.center + delta);
        window.paint_quad(
            fill(circle, rgb(wire.color))
                .border_color(rgb(PANEL))
                .border_widths(px(1.))
                .corner_radii(radius),
        );
        #[cfg(test)]
        if let Some(pair) = &_app.reading_pair {
            pair.anchors
                .blocks
                .painted_readonly_end
                .set(Some(port.center));
        }
    }

    /// Place an automatic source dot on a real visual row, including wrapped
    /// rows. Manual dots and frame-to-frame wires have their own coordinates.
    pub(super) fn land_on_source_rows(
        &mut self,
        viewport: Bounds<Pixels>,
        scroll: Pixels,
        height: f32,
    ) {
        if self.wires.is_empty() || viewport.size.height <= px(12.) {
            return;
        }
        let mut targets = vec![Vec::new(); self.ports.len()];
        for wire in &self.wires {
            if self.keys[wire.code].paper() || !self.keys[wire.code].automatic() {
                continue;
            }
            let from = self.ports[wire.paper].center;
            targets[wire.code].push((from, wire.active));
        }
        let origin = viewport.top() + px(EDITOR_TOP_PADDING + height * 0.5) - scroll;
        // Reserve fixed positions first. If two multi-row blocks overlap,
        // prefer the row nearest the selected passage for its own endpoint.
        let mut occupied = Vec::new();
        let mut moving = Vec::new();
        for (index, port) in self.ports.iter().enumerate() {
            if port.endpoint.paper {
                continue;
            }
            if targets[index].is_empty() {
                occupied.push(port.center);
            } else {
                moving.push(index);
            }
        }
        moving.sort_by_key(|&index| {
            let port = &self.ports[index];
            (!port.active, port.bounds.size.height, port.bounds.left())
        });
        for index in moving {
            let port = &mut self.ports[index];
            let sources = &mut targets[index];
            if sources.iter().any(|(_, active)| *active) {
                sources.retain(|(_, active)| *active);
            }
            port.center.y = closest_row(
                port.center.x,
                port.bounds,
                viewport,
                origin,
                height,
                sources,
                &occupied,
            );
            if let [(from, _)] = sources.as_slice() {
                // A source port denotes the whole excerpt. If its closest row
                // contains the paper height, a horizontal landing is shortest.
                if (from.y - port.center.y).abs() <= px(height * 0.5)
                    && from.y >= viewport.top().max(port.bounds.top()) + px(6.)
                    && from.y <= viewport.bottom().min(port.bounds.bottom()) - px(6.)
                    && !occupied.iter().any(|p| {
                        (p.x - port.center.x).abs() < px(12.) && (p.y - from.y).abs() < px(12.)
                    })
                {
                    port.center.y = from.y;
                }
            }
            occupied.push(port.center);
        }
    }
}

fn closest_row(
    x: Pixels,
    bounds: Bounds<Pixels>,
    viewport: Bounds<Pixels>,
    origin: Pixels,
    height: f32,
    sources: &[(Point<Pixels>, bool)],
    occupied: &[Point<Pixels>],
) -> Pixels {
    let row = px(height);
    let top = viewport.top() + px(6.);
    let bottom = viewport.bottom() - px(6.);
    let first = ((bounds.top().max(top) - origin) / row).ceil() as i32;
    let last = ((bounds.bottom().min(bottom) - origin) / row).floor() as i32;
    // A partly scrolled row may have no visible centre. Keep its dot whole.
    if last < first {
        return bounds.center().y.clamp(top, bottom);
    }
    let rank = |y: Pixels| {
        let overlap = occupied
            .iter()
            .any(|p| (p.x - x).abs() < px(12.) && (p.y - y).abs() < px(12.));
        let distance: f32 = sources
            .iter()
            .map(|(from, _)| f32::from(from.x - x).hypot(f32::from(from.y - y)))
            .sum();
        (overlap, px(distance))
    };
    (first..=last)
        .map(|i| origin + row * i as f32)
        .min_by_key(|&y| rank(y))
        .expect("at least one visible source row")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f32, y: f32) -> Point<Pixels> {
        point(px(x), px(y))
    }

    #[test]
    fn clipped_and_shared_ranges_choose_visible_rows_and_avoid_nearby_dots() {
        let viewport = Bounds::from_corners(at(300., 90.), at(900., 610.));
        let row = |top, bottom, papers: &[(Point<Pixels>, bool)], taken: &[Point<Pixels>]| {
            closest_row(
                px(312.),
                Bounds::from_corners(at(360., top), at(600., bottom)),
                viewport,
                px(-1389.),
                EDITOR_LINE_HEIGHT,
                papers,
                taken,
            )
        };
        let one = &[(at(180., 308.), true)];
        assert_eq!(row(90., 480., one, &[]), px(311.));
        assert_eq!(row(90., 480., one, &[at(312., 310.)]), px(291.));
        assert_eq!(row(90., 94., one, &[]), px(96.));
        assert_eq!(row(607., 610., one, &[]), px(604.));
        assert_eq!(row(341., 361., one, &[]), px(351.));
        let both = &[(at(200., 211.), false), (at(200., 411.), false)];
        assert_eq!(row(90., 480., both, &[]), px(311.));
    }

    #[test]
    fn wider_source_pitch_lands_on_the_paired_row_rhythm() {
        let viewport = Bounds::from_corners(at(300., 90.), at(900., 610.));
        let bounds = Bounds::from_corners(at(360., 90.), at(600., 480.));
        let sources = [(at(180., 308.), true)];
        let row = closest_row(px(312.), bounds, viewport, px(-1389.), 22., &sources, &[]);
        assert_eq!(row, px(305.));
    }
}
