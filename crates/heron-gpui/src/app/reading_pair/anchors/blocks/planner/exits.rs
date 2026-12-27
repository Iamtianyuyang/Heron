use super::*;
use lanes::{band, Candidate};

impl Scene<'_> {
    // Ports on the same edge can share one outside rail instead of
    // stair-stepping between the two frames.
    pub(super) fn frame_route(&mut self, from: Pos, to: Pos, destination: Rect) -> Route {
        if let Some(side) = self.source.and_then(|frame| self.port_side(frame, from)) {
            if self.port_side(destination, to) == Some(side) && from != to {
                self.watch = destination;
                for gap in [18., 12., 8., 4.] {
                    let a = normal_point(side, from, gap);
                    let b = normal_point(side, to, gap);
                    let (first, last) = match side {
                        Side::Left | Side::Right if from.y != to.y => {
                            let x = if side == Side::Left {
                                a.x.min(b.x)
                            } else {
                                a.x.max(b.x)
                            };
                            (point(x, from.y), point(x, to.y))
                        }
                        Side::Top | Side::Bottom if from.x != to.x => {
                            let y = if side == Side::Top {
                                a.y.min(b.y)
                            } else {
                                a.y.max(b.y)
                            };
                            (point(from.x, y), point(to.x, y))
                        }
                        _ => break,
                    };
                    if self.layout.visible.contains(&first) && self.layout.visible.contains(&last) {
                        if let Some(route) = self.polyline_route(&[from, first, last, to]) {
                            if !route.crosses(destination.inset(px(2.5))) {
                                return route;
                            }
                        }
                    }
                }
            }
        }
        self.route(from, to)
    }

    pub(super) fn route_cost(&self, route: &Route, from: Pos, to: Pos) -> Option<f32> {
        if route.at(0.) != Some(from) || route.at(1.) != Some(to) {
            return None;
        }
        let mut length = 0.;
        let mut previous = from;
        for step in 1..=96 {
            let current = route.at(step as f32 / 96.)?;
            length += f32::from(current.x - previous.x).hypot(f32::from(current.y - previous.y));
            previous = current;
        }
        Some(length)
    }

    pub(super) fn automatic_port(
        &mut self,
        frame: Rect,
        preferred: Pos,
        to: Pos,
        slide: bool,
    ) -> Pos {
        self.watch = frame;
        if self.image.is_none() {
            return preferred;
        }
        let slide = slide && to.x >= self.layout.visible.right();
        // Keep a deliberately resolved gap in the text. Otherwise project the
        // closest source row onto the facing edge, clear of both corners.
        // A blocked projection must never force a wire through printed ink.
        if slide && preferred == Side::Right.center(frame) {
            let inset = px(6.).min(frame.size.height * 0.5);
            let projected = point(
                frame.right(),
                to.y.clamp(frame.top() + inset, frame.bottom() - inset),
            );
            if projected != preferred && curve::Cubic::new(projected, to).clear(self) {
                return projected;
            }
        }
        // Respect the already resolved text gap before trying other edges.
        let right = if slide {
            self.nearest_sweep(frame, preferred, to)
        } else {
            Some(preferred)
        };
        // Adjacent algorithms often close off the entire right edge. A port
        // near the corner saves half a frame of travel while leaving room
        // for the resize handle and a rounded departure. Keep the midpoints
        // available if the nearer exit is blocked by a note or printed ink.
        let near = (slide && frame.size.width >= px(72.)).then(|| frame.right() - px(16.));
        let candidates = [
            right.map(|from| (Side::Right, from)),
            near.map(|x| (Side::Top, point(x, frame.top()))),
            near.map(|x| (Side::Bottom, point(x, frame.bottom()))),
            Some((Side::Top, Side::Top.center(frame))),
            Some((Side::Bottom, Side::Bottom.center(frame))),
            Some((Side::Left, Side::Left.center(frame))),
        ];
        let mut best: Option<(f32, Pos)> = None;
        let mut watch = self.watch;
        for (side, from) in candidates.into_iter().flatten() {
            // A clear straight line is the lower bound for this exit.
            let distance = f32::from(to.x - from.x).hypot(f32::from(to.y - from.y));
            if best.is_some_and(|(length, _)| distance >= length) {
                continue;
            }
            let route = self.route(from, to);
            watch = watch.union(&self.watch);
            if side == Side::Right && !route.is_sweep() {
                continue;
            }
            let Some(cost) = self.route_cost(&route, from, to) else {
                continue;
            };
            let clear_lead = self.clear(band(from, normal_point(side, from, 8.)));
            watch = watch.union(&self.watch);
            let cost = cost + if clear_lead { 0. } else { 16. };
            if best.is_none_or(|(saved, _)| cost < saved) {
                best = Some((cost, from));
            }
        }
        self.watch = watch;
        best.map_or(preferred, |(_, from)| from)
    }

    /// Dense equations can leave only a thin clear band. Check the actual
    /// stroke and its curved tail before giving up the near edge. Search
    /// outwards from the resolved port to limit motion between frames.
    fn nearest_sweep(&mut self, frame: Rect, preferred: Pos, to: Pos) -> Option<Pos> {
        let clear = |scene: &mut Self, from: Pos| {
            curve::Cubic::new(from, to).clear(scene)
                || (to.x - from.x > px(64.) && scene.tail(from, to).is_some())
        };
        if to.x <= preferred.x || clear(self, preferred) {
            return Some(preferred);
        }
        let direction = if to.y < preferred.y { -1. } else { 1. };
        let radius = f32::from(frame.size.height).min(64.) as usize;
        for distance in 1..=radius {
            let offset = px(direction * distance as f32);
            for y in [preferred.y + offset, preferred.y - offset] {
                let candidate = point(preferred.x, y);
                if y >= frame.top() + px(6.)
                    && y <= frame.bottom() - px(6.)
                    && self.clear(band(candidate, candidate))
                    && clear(self, candidate)
                {
                    return Some(candidate);
                }
            }
        }
        None
    }

    fn escape(&mut self, frame: Rect, side: Side, from: Pos, to: Pos) -> Option<Candidate> {
        let rows = self.rows(from, to);
        let columns: &[f32] = match side {
            Side::Left => &[-16., -8., -4., -2.],
            Side::Right => &[16., 8., 4., 2.],
            Side::Top | Side::Bottom => &[0.],
        };
        let mut best: Option<Candidate> = None;
        for &offset in columns {
            let turn = point(from.x + px(offset), from.y);
            if turn.x < self.layout.visible.left() + px(PAD) || !self.clear(band(from, turn)) {
                continue;
            }
            let mut up = side != Side::Bottom;
            let mut down = side != Side::Top;
            for &row in &rows {
                if !up && !down {
                    break;
                }
                let above = row <= frame.top() - px(PAD);
                let below = row >= frame.bottom() + px(PAD);
                if !(above && up || below && down) {
                    continue;
                }
                let rail = point(turn.x, row);
                let distance = f32::from((row - from.y).abs());
                let minimum = distance + (f32::from((to.y - from.y).abs()) - distance).abs() * 0.4;
                if best.as_ref().is_some_and(|saved| minimum > saved.cost) {
                    break;
                }
                if !self.clear(band(turn, rail)) {
                    if above {
                        up = false;
                    } else {
                        down = false;
                    }
                    continue;
                }
                let Some(exit) = self.tail(rail, to) else {
                    continue;
                };
                if let Some(candidate) = self.candidate([from, turn, rail, exit], to) {
                    if best
                        .as_ref()
                        .is_none_or(|saved| candidate.cost < saved.cost)
                    {
                        best = Some(candidate);
                    }
                }
            }
            if best.is_some() {
                break;
            }
        }
        best
    }

    pub(super) fn outward(&mut self, side: Side, from: Pos, to: Pos) -> Option<Route> {
        if let Some(route) = self.corridor(from, to, Some(side)) {
            return Some(route);
        }
        if let Some(route) = self.grid_route_side(side, from, to) {
            return Some(route);
        }
        if let Some(frame) = self.source {
            if let Some(exit) = self.escape(frame, side, from, to) {
                let route = exit.finish(to);
                if self.verified_route(&route, from, to) {
                    return Some(route);
                }
            }
        }
        None
    }

    pub(super) fn grid_route_side(&mut self, side: Side, from: Pos, to: Pos) -> Option<Route> {
        let mut prefixes = Vec::new();
        for offset in [12., 10., 8., 6., 4.5, 3., 2.5, 2.] {
            let outward = normal_point(side, from, offset);
            if self.segment_clear(from, outward) {
                prefixes.push(vec![from, outward]);
                if prefixes.len() >= 3 {
                    break;
                }
            }
        }
        for prefix in &prefixes {
            if let Some(route) = self.grid_route_from(prefix, to) {
                return Some(route);
            }
        }
        if let Some(route) = self.grid_route_from(&[from], to) {
            if leaves_normal(&route, side, from) {
                return Some(route);
            }
        }
        None
    }

    pub(super) fn corridor(&mut self, from: Pos, to: Pos, side: Option<Side>) -> Option<Route> {
        let Some(side) = side else {
            let candidates = [
                vec![from, point(to.x, from.y), to],
                vec![from, point(from.x, to.y), to],
            ];
            for points in candidates {
                if let Some(route) = self.polyline_route(&points) {
                    return Some(route);
                }
            }
            return None;
        };
        let view = self.layout.visible;
        let mut rows = vec![view.top() + px(12.), view.bottom() - px(12.)];
        let mut obstacles = self
            .obstacles
            .iter()
            .copied()
            .filter(|area| {
                area.right() >= from.x.min(to.x) - px(60.)
                    && area.left() <= from.x.max(to.x) + px(60.)
            })
            .collect::<Vec<_>>();
        obstacles.sort_by(|left, right| {
            ((left.center().y - from.y).abs()).cmp(&((right.center().y - from.y).abs()))
        });
        for obstacle in obstacles.iter().take(16) {
            for gap in [5., 12., 20.] {
                rows.extend([obstacle.top() - px(gap), obstacle.bottom() + px(gap)]);
            }
        }
        if let Some(source) = self.source {
            for gap in [5., 12., 20.] {
                rows.extend([source.top() - px(gap), source.bottom() + px(gap)]);
            }
        }
        rows.extend(self.rows(from, to));
        self.along_rows(from, to, side, rows, &obstacles)
    }

    pub(super) fn along_rows(
        &mut self,
        from: Pos,
        to: Pos,
        side: Side,
        mut rows: Vec<Pixels>,
        obstacles: &[Rect],
    ) -> Option<Route> {
        let view = self.layout.visible;
        rows.retain(|row| {
            *row >= view.top() - px(4.)
                && *row <= view.bottom() + px(4.)
                && (match side {
                    Side::Top => *row <= from.y - px(4.),
                    Side::Bottom => *row >= from.y + px(4.),
                    Side::Left | Side::Right => (*row - from.y).abs() >= px(4.),
                })
        });
        rows.sort_unstable();
        rows.dedup();
        let mut above = Vec::new();
        let mut below = Vec::new();
        for row in rows {
            if row < from.y {
                above.push(row);
            } else {
                below.push(row);
            }
        }
        above.sort_unstable_by(|left, right| right.cmp(left));
        below.sort_unstable();

        let mut candidates: Vec<(f32, Vec<Pos>)> = Vec::new();
        match side {
            Side::Left | Side::Right => {
                let left = side == Side::Left;
                let mut columns = Vec::new();
                for offset in [
                    8., 6., 5., 4., 3.5, 3., 2.5, 2., 1.8, 10., 12., 16., 22., 32., 48., 72.,
                ] {
                    columns.push(if left {
                        from.x - px(offset)
                    } else {
                        from.x + px(offset)
                    });
                }
                for index in 0..=28 {
                    let offset: f32 = 0.6 + index as f32 * 0.1;
                    columns.push(if left {
                        from.x - px(offset)
                    } else {
                        from.x + px(offset)
                    });
                }
                for obstacle in obstacles {
                    let edge = if left {
                        obstacle.right()
                    } else {
                        obstacle.left()
                    };
                    if (left && edge < from.x - px(1.) && edge >= from.x - px(96.))
                        || (!left && edge > from.x + px(1.) && edge <= from.x + px(96.))
                    {
                        columns.push((from.x + edge) * 0.5);
                        if left {
                            columns.push(edge + px(2.2));
                            columns.push(edge + px(1.5));
                        } else {
                            columns.push(edge - px(2.2));
                            columns.push(edge - px(1.5));
                        }
                    }
                }
                let mut unique = Vec::new();
                for column in columns {
                    if (left && column >= from.x - px(0.5)) || (!left && column <= from.x + px(0.5))
                    {
                        continue;
                    }
                    if !unique.contains(&column)
                        && column >= view.left() - px(16.)
                        && column <= view.right() + px(16.)
                    {
                        unique.push(column);
                    }
                }
                let mut clear_columns = Vec::new();
                for column in unique {
                    if self.segment_clear(from, point(column, from.y)) {
                        clear_columns.push(column);
                        if clear_columns.len() >= 48 {
                            break;
                        }
                    }
                }
                for column in clear_columns {
                    for rows in [&above, &below] {
                        let mut blocked = 0;
                        for &row in rows {
                            if !self.segment_clear(point(column, from.y), point(column, row)) {
                                blocked += 1;
                                if blocked >= 6 {
                                    break;
                                }
                                continue;
                            }
                            blocked = 0;
                            self.push_rail_candidates(from, to, column, row, &mut candidates);
                        }
                    }
                }
            }
            Side::Top | Side::Bottom => {
                let directed = if side == Side::Top { &above } else { &below };
                for &row in directed {
                    if !self.segment_clear(from, point(from.x, row)) {
                        break;
                    }
                    for exit_x in [to.x - px(24.), to.x - px(56.), to.x - px(112.), to.x] {
                        let points = vec![from, point(from.x, row), point(exit_x, row), to];
                        if points
                            .windows(2)
                            .all(|pair| self.segment_clear(pair[0], pair[1]))
                        {
                            let cost = self.path_score(&points, row);
                            candidates.push((cost, points));
                        }
                        let orthogonal = vec![
                            from,
                            point(from.x, row),
                            point(exit_x, row),
                            point(exit_x, to.y),
                            to,
                        ];
                        if orthogonal
                            .windows(2)
                            .all(|pair| self.segment_clear(pair[0], pair[1]))
                        {
                            let cost = self.path_score(&orthogonal, row);
                            candidates.push((cost, orthogonal));
                        }
                    }
                }
            }
        }
        candidates.sort_by(|left, right| left.0.total_cmp(&right.0));
        candidates.truncate(240);
        for (_, points) in candidates {
            if to.x >= view.right() {
                let lead = match side {
                    Side::Top | Side::Bottom => &points[..2],
                    Side::Left | Side::Right => &points[..3],
                };
                if let Some(route) = self.smooth_tail(lead, to) {
                    return Some(route);
                }
            }
            if let Some(route) = self.polyline_route(&points) {
                return Some(route);
            }
        }
        None
    }

    fn push_rail_candidates(
        &mut self,
        from: Pos,
        to: Pos,
        column: Pixels,
        row: Pixels,
        out: &mut Vec<(f32, Vec<Pos>)>,
    ) {
        let mut exits = vec![to.x - px(24.), to.x - px(56.), to.x - px(112.), to.x];
        let mut right_edge = None;
        for obstacle in self.obstacles.iter().filter(|area| {
            area.bottom() >= row - px(PAD) && area.top() <= row + px(PAD) && area.right() >= column
        }) {
            let edge = obstacle.right() + px(18.);
            if right_edge.is_none_or(|current| edge > current) {
                right_edge = Some(edge);
            }
        }
        if let Some(edge) = right_edge.filter(|edge| *edge <= to.x + px(32.)) {
            exits.push(edge);
        }
        for exit_x in exits {
            if (exit_x - column).abs() < px(12.) {
                continue;
            }
            let orthogonal = vec![
                from,
                point(column, from.y),
                point(column, row),
                point(exit_x, row),
                point(exit_x, to.y),
                to,
            ];
            if orthogonal
                .windows(2)
                .all(|pair| self.segment_clear(pair[0], pair[1]))
            {
                out.push((self.path_score(&orthogonal, row), orthogonal));
            }
            let diagonal = vec![
                from,
                point(column, from.y),
                point(column, row),
                point(exit_x, row),
                to,
            ];
            if diagonal
                .windows(2)
                .all(|pair| self.segment_clear(pair[0], pair[1]))
            {
                out.push((self.path_score(&diagonal, row) + 4., diagonal));
            }
        }
    }

    fn path_score(&mut self, points: &[Pos], row: Pixels) -> f32 {
        let length: f32 = points
            .windows(2)
            .map(|pair| f32::from((pair[1].x - pair[0].x).abs() + (pair[1].y - pair[0].y).abs()))
            .sum();
        let origin = points.first().map(|position| position.x).unwrap_or(px(0.));
        let left = points
            .iter()
            .map(|position| position.x)
            .fold(origin, |a, b| a.min(b));
        let right = points
            .iter()
            .map(|position| position.x)
            .fold(origin, |a, b| a.max(b));
        let roomy = self.clear(Rect::from_corners(
            point(left, row - px(10.)),
            point(right, row + px(10.)),
        ));
        let first_leg = points
            .get(1)
            .map(|second| {
                f32::from((second.x - points[0].x).abs() + (second.y - points[0].y).abs())
            })
            .unwrap_or(14.);
        let turn_tight = ((4. - first_leg.min(4.)).max(0.)) * 12.;
        length + points.len() as f32 * 12. + if roomy { 0. } else { 80. } + turn_tight
    }
}

fn normal_point(side: Side, from: Pos, offset: f32) -> Pos {
    match side {
        Side::Top => point(from.x, from.y - px(offset)),
        Side::Bottom => point(from.x, from.y + px(offset)),
        Side::Left => point(from.x - px(offset), from.y),
        Side::Right => point(from.x + px(offset), from.y),
    }
}

fn leaves_normal(route: &Route, side: Side, from: Pos) -> bool {
    let Some(next) = route.at(0.0005).or_else(|| route.at(0.01)) else {
        return false;
    };
    let delta = next - from;
    match side {
        Side::Top => delta.y < px(0.) && delta.x.abs() <= px(0.5),
        Side::Bottom => delta.y > px(0.) && delta.x.abs() <= px(0.5),
        Side::Left => delta.x < px(0.) && delta.y.abs() <= px(0.5),
        Side::Right => delta.x > px(0.) && delta.y.abs() <= px(0.5),
    }
}
