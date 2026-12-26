use super::*;

pub(super) fn band(first: Pos, last: Pos) -> Rect {
    Rect::from_corners(
        point(first.x.min(last.x), first.y.min(last.y)),
        point(first.x.max(last.x), first.y.max(last.y)),
    )
    .dilate(px(PAD))
}

pub(super) struct Candidate {
    points: [Pos; 4],
    radius: f32,
    pub(super) cost: f32,
}

impl Candidate {
    pub(super) fn finish(self, to: Pos) -> Route {
        let points = &self.points[usize::from(self.points[0] == self.points[1])..];
        if self.points[3] == to {
            Route::rounded(points, self.radius)
        } else {
            Route::via(points, to, self.radius)
        }
    }
}

impl Scene<'_> {
    pub(super) fn rows(&self, from: Pos, to: Pos) -> Vec<Pixels> {
        let mut rows = vec![to.y];
        for obstacle in self
            .obstacles
            .iter()
            .filter(|area| area.right() >= from.x)
            .take(12)
        {
            for gap in [16., 6.] {
                rows.extend([obstacle.top() - px(gap), obstacle.bottom() + px(gap)]);
            }
        }
        for delta in [
            4., 6., 8., 16., 22., 32., 44., 60., 80., 96., 120., 160., 220., 320.,
        ] {
            rows.extend([from.y - px(delta), from.y + px(delta)]);
        }
        let viewport = self.layout.visible;
        rows.retain(|&row| {
            row >= viewport.top() + px(3.)
                && row <= viewport.bottom() - px(3.)
                && (row - from.y).abs() >= px(4.)
        });
        rows.sort_unstable();
        rows.dedup();
        rows.sort_by_key(|row| (*row - from.y).abs());
        rows
    }

    fn columns(&mut self, from: Pos) -> Vec<Pixels> {
        let mut columns = vec![from.x + px(14.), from.x + px(8.), from.x + px(5.)];
        if let Some(edge) = self
            .obstacles
            .iter()
            .filter(|area| area.left() > from.x && area.top() <= from.y && area.bottom() >= from.y)
            .map(|area| area.left())
            .min()
        {
            columns.push((edge - px(1.5)).min(from.x + px(18.)));
        }
        for step in [4., 3.5, 3., 2.5, 2., 1.5] {
            columns.push(from.x + px(step));
        }
        columns.sort_unstable_by(|left, right| right.cmp(left));
        columns.dedup();
        columns.retain(|&column| {
            column >= from.x + px(1.) && self.clear(band(from, point(column, from.y)))
        });
        columns
    }

    pub(super) fn corner_radius(&mut self, points: &[Pos]) -> Option<f32> {
        [12., 6., 2.].into_iter().find(|&radius| {
            points.windows(3).all(|triple| {
                let corner = triple[1];
                let distance = |other: Pos| (other.x - corner.x).abs() + (other.y - corner.y).abs();
                let bend = px(radius).min(distance(triple[0]).min(distance(triple[2])) * 0.5);
                let touch = |other: Pos| {
                    point(
                        other.x.clamp(corner.x - bend, corner.x + bend),
                        other.y.clamp(corner.y - bend, corner.y + bend),
                    )
                };
                self.clear(band(touch(triple[0]), touch(triple[2])))
            })
        })
    }

    // Keep the departure through the verified whitespace, then replace the
    // last dogleg with one tangent curve and a short run into the code dot.
    pub(super) fn smooth_tail(&mut self, lead: &[Pos], to: Pos) -> Option<Route> {
        let start = *lead.last()?;
        if start.x >= to.x || (start.y - to.y).abs() <= px(4.) {
            return None;
        }
        let landing = point(to.x - px(8.), to.y);
        let mut path = lead.to_vec();
        path.push(self.tail(start, landing)?);
        let route = Route::via(&path, landing, 32.).converge_lane(to, to);
        self.verified_route(&route, lead[0], to).then_some(route)
    }

    pub(super) fn tail(&mut self, start: Pos, to: Pos) -> Option<Pos> {
        if start.y == to.y {
            return self.clear(band(start, to)).then_some(to);
        }
        let span = to.x - start.x;
        let first = (span * 0.8).min(px(240.));
        for length in [
            first,
            px(160.),
            px(112.),
            px(88.),
            px(64.),
            px(48.),
            px(32.),
        ] {
            if span <= length + px(8.) {
                continue;
            }
            let exit = point(to.x - length, start.y);
            if !self.clear(band(start, exit)) {
                return None;
            }
            if curve::Cubic::new(exit, to).clear(self) {
                return Some(exit);
            }
        }
        None
    }

    pub(super) fn candidate(&mut self, points: [Pos; 4], to: Pos) -> Option<Candidate> {
        let [from, turn, rail, exit] = points;
        let radius = self.corner_radius(&points[usize::from(from == turn)..])?;
        let space = band(
            point(rail.x, rail.y - px(9.)),
            point(exit.x, rail.y + px(9.)),
        );
        let tight = if self.clear(space) { 0. } else { 32. };
        let cost = f32::from((rail.y - from.y).abs())
            + f32::from((to.y - rail.y).abs()) * 0.4
            + tight
            + (12. - radius) * 2.;
        Some(Candidate {
            points,
            radius,
            cost,
        })
    }

    pub(super) fn detour(&mut self, from: Pos, to: Pos) -> Option<Route> {
        if let Some(exit) = self.tail(from, to) {
            return Some(Route::via(&[from, exit], to, 0.));
        }
        let columns = self.columns(from);
        if columns.is_empty() {
            return None;
        }
        let mut best: Option<Candidate> = None;
        let mut above = columns.clone();
        let mut below = columns;
        for row in self.rows(from, to) {
            let distance = f32::from((row - from.y).abs());
            if best.as_ref().is_some_and(|saved| distance > saved.cost) {
                break;
            }
            let lanes = if row < from.y { &mut above } else { &mut below };
            lanes.retain(|&column| self.clear(band(point(column, from.y), point(column, row))));
            for &column in lanes.iter() {
                let rail = point(column, row);
                let Some(exit) = self.tail(rail, to) else {
                    break;
                };
                let points = [from, point(column, from.y), rail, exit];
                let Some(candidate) = self.candidate(points, to) else {
                    continue;
                };
                if best
                    .as_ref()
                    .is_none_or(|saved| candidate.cost < saved.cost)
                {
                    best = Some(candidate);
                }
                break;
            }
            if above.is_empty() && below.is_empty() {
                break;
            }
        }
        best.map(|candidate| candidate.finish(to))
    }
}
