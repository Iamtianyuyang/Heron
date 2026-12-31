use super::*;
use crate::app::canvas::{cubic_point, point_segment_distance, CanvasPoint};
use gpui::{Path, PathBuilder};
use segment::Segment;

mod segment;
#[cfg(test)]
mod tests;

fn canvas(position: Point<Pixels>) -> CanvasPoint {
    CanvasPoint::new(position.x.into(), position.y.into())
}

fn screen(position: CanvasPoint) -> Point<Pixels> {
    point(px(position.x), px(position.y))
}

#[derive(Clone, Debug, PartialEq)]
pub(in crate::app::reading_pair::anchors) struct Route(Geometry);

#[derive(Clone, Debug, PartialEq)]
enum Geometry {
    Direct(CanvasPoint, CanvasPoint),
    Parts(Arc<[Segment]>),
    Hidden,
}

impl Route {
    pub(super) fn hidden() -> Self {
        Self(Geometry::Hidden)
    }

    pub(in crate::app::reading_pair::anchors) fn direct(
        from: Point<Pixels>,
        to: Point<Pixels>,
    ) -> Self {
        Self(Geometry::Direct(canvas(from), canvas(to)))
    }

    pub(super) fn direct_band(
        from: Point<Pixels>,
        to: Point<Pixels>,
        start: f32,
        end: f32,
    ) -> Bounds<Pixels> {
        Segment::direct(canvas(from), canvas(to))
            .slice(start, end)
            .bounds()
    }

    pub(super) fn clipped(
        from: Point<Pixels>,
        to: Point<Pixels>,
        intervals: &[(f32, f32)],
    ) -> Self {
        let curve = Segment::direct(canvas(from), canvas(to));
        let pieces: Vec<_> = intervals
            .iter()
            .filter(|&&(start, end)| start >= 0. && start < end && end <= 1.)
            .map(|&(start, end)| curve.slice(start, end))
            .collect();
        if pieces.is_empty() {
            return Self::hidden();
        }
        Self(Geometry::Parts(pieces.into()))
    }

    pub(super) fn rounded(points: &[Point<Pixels>], radius: f32) -> Self {
        Self::compose(points, radius, None)
    }

    #[cfg(test)]
    pub(super) fn fragments(paths: &[Vec<Point<Pixels>>]) -> Self {
        let mut parts = Vec::new();
        for path in paths {
            for pair in path.windows(2) {
                Segment::line(&mut parts, canvas(pair[0]), canvas(pair[1]));
            }
        }
        if parts.is_empty() {
            return Self::hidden();
        }
        Segment::pace(&mut parts);
        Self(Geometry::Parts(parts.into()))
    }

    pub(super) fn via(points: &[Point<Pixels>], end: Point<Pixels>, radius: f32) -> Self {
        Self::compose(points, radius, Some(canvas(end)))
    }

    pub(super) fn polyline(points: &[Point<Pixels>], radius: f32) -> Self {
        Self::compose(points, radius, None)
    }

    pub(super) fn converge_lane(self, gutter: Point<Pixels>, target: Point<Pixels>) -> Self {
        let mut parts: Vec<Segment> = match &self.0 {
            Geometry::Direct(from, to) => vec![Segment::direct(*from, *to)],
            Geometry::Parts(parts) => parts.to_vec(),
            Geometry::Hidden => return self,
        };
        let Some(last) = parts.last().map(|part| part.to) else {
            return Self::hidden();
        };
        let lead = canvas(gutter);
        let end = canvas(target);
        Segment::line(&mut parts, last, lead);
        if lead != end {
            let middle = (lead.x + end.x) * 0.5;
            parts.push(Segment::cubic(
                lead,
                CanvasPoint::new(middle, lead.y),
                CanvasPoint::new(middle, end.y),
                end,
            ));
        }
        if parts.is_empty() {
            return Self::hidden();
        }
        Segment::pace(&mut parts);
        Self(Geometry::Parts(parts.into()))
    }

    pub(super) fn bands_clear(&self, scene: &mut impl FnMut(Bounds<Pixels>) -> bool) -> bool {
        self.segment_bands()
            .into_iter()
            .all(|band| scene(band.dilate(px(0.75))))
    }

    pub(super) fn segment_bands(&self) -> Vec<Bounds<Pixels>> {
        let bands = match &self.0 {
            Geometry::Direct(from, to) => vec![Segment::direct(*from, *to)],
            Geometry::Parts(parts) => parts.to_vec(),
            Geometry::Hidden => Vec::new(),
        };
        let mut result = Vec::new();
        for segment in bands {
            let mut previous = screen(segment.at(0.));
            for step in 1..=16 {
                let next = screen(segment.at(step as f32 / 16.));
                result.push(Bounds::from_corners(
                    point(previous.x.min(next.x), previous.y.min(next.y)),
                    point(previous.x.max(next.x), previous.y.max(next.y)),
                ));
                previous = next;
            }
        }
        result
    }

    fn compose(points: &[Point<Pixels>], radius: f32, tail: Option<CanvasPoint>) -> Self {
        let Some(&first) = points.first() else {
            return Self::hidden();
        };
        let mut previous = canvas(first);
        let mut parts = Vec::with_capacity(points.len() * 2);
        for triple in points.windows(3) {
            let corner = canvas(triple[1]);
            let next = canvas(triple[2]);
            let incoming = canvas(triple[0]);
            let before = incoming.distance(corner);
            let after = next.distance(corner);
            let bend = radius.min(before * 0.5).min(after * 0.5);
            if bend <= 0. {
                Segment::line(&mut parts, previous, corner);
                previous = corner;
                continue;
            }
            let entry = segment::lerp(corner, incoming, bend / before);
            let exit = segment::lerp(corner, next, bend / after);
            Segment::line(&mut parts, previous, entry);
            parts.push(Segment::bend(entry, corner, exit));
            previous = exit;
        }
        let last = canvas(points[points.len() - 1]);
        Segment::line(&mut parts, previous, last);
        if let Some(end) = tail.filter(|&end| last != end) {
            parts.push(Segment::direct(last, end));
        }
        if parts.is_empty() {
            return Self::hidden();
        }
        Segment::pace(&mut parts);
        Self(Geometry::Parts(parts.into()))
    }

    /// Only the long, level stretch of a detour can occupy a shared gap.
    /// Direct curves and clipped fragments have no rail to move.
    pub(super) fn horizontal_rail(&self) -> Option<Bounds<Pixels>> {
        let Geometry::Parts(parts) = &self.0 else {
            return None;
        };
        parts
            .iter()
            .filter(|s| s.controls.is_none() && s.to.y == s.from.y && s.to.x - s.from.x >= 56.)
            .map(|s| Bounds::from_corners(screen(s.from), screen(s.to)))
            .max_by_key(|band| band.size.width)
    }

    pub(super) fn is_direct(&self) -> bool {
        matches!(self.0, Geometry::Direct(..))
    }

    pub(super) fn continuous_between(&self, from: Point<Pixels>, to: Point<Pixels>) -> bool {
        self.at(0.) == Some(from)
            && self.at(1.) == Some(to)
            && match &self.0 {
                Geometry::Parts(parts) => parts.windows(2).all(|pair| pair[0].to == pair[1].from),
                Geometry::Direct(..) => true,
                Geometry::Hidden => false,
            }
    }

    pub(super) fn is_sweep(&self) -> bool {
        self.is_direct()
            || matches!(&self.0, Geometry::Parts(parts)
            if matches!(parts.as_ref(), [line, curve]
                if line.from.y == line.to.y && line.controls.is_none() && curve.controls.is_some()))
    }

    pub(super) fn at(&self, fraction: f32) -> Option<Point<Pixels>> {
        let position = match &self.0 {
            Geometry::Direct(from, to) => Segment::direct(*from, *to).at(fraction),
            Geometry::Parts(parts) => {
                let piece = parts.iter().find(|piece| piece.contains(fraction))?;
                piece.sample(fraction)
            }
            Geometry::Hidden => return None,
        };
        Some(screen(position))
    }

    pub(super) fn distance(&self, position: Point<Pixels>, radius: f32) -> f32 {
        let target = canvas(position);
        match &self.0 {
            Geometry::Direct(from, to)
                if target.y >= from.y.min(to.y) - radius
                    && target.y <= from.y.max(to.y) + radius =>
            {
                Segment::direct(*from, *to).distance(target)
            }
            Geometry::Parts(parts) => parts
                .iter()
                .filter(|part| part.bounds().dilate(px(radius)).contains(&position))
                .map(|part| part.distance(target))
                .fold(f32::INFINITY, f32::min),
            _ => f32::INFINITY,
        }
    }

    pub(super) fn obstacles(&self) -> impl Iterator<Item = Bounds<Pixels>> + '_ {
        let (direct, parts): (_, &[Segment]) = match &self.0 {
            Geometry::Direct(from, to) => (Some(Segment::direct(*from, *to)), &[]),
            Geometry::Parts(parts) => (None, parts),
            Geometry::Hidden => (None, &[]),
        };
        // A single bounding box would fence off every blank point between
        // two distant heights, often including an entire column of labels.
        direct
            .into_iter()
            .chain(parts.iter().copied())
            .flat_map(|segment| {
                let bounds = segment.bounds();
                let span = bounds.size.width.min(bounds.size.height);
                let steps = (span / px(6.)).ceil().clamp(1., 32.) as usize;
                (0..steps).map(move |i| {
                    if steps == 1 {
                        bounds
                    } else {
                        segment
                            .slice(i as f32 / steps as f32, (i + 1) as f32 / steps as f32)
                            .bounds()
                    }
                })
            })
    }

    pub(super) fn crosses(&self, bounds: Bounds<Pixels>) -> bool {
        match &self.0 {
            Geometry::Direct(from, to) => Segment::direct(*from, *to).crosses(bounds),
            Geometry::Parts(parts) => parts.iter().any(|part| part.crosses(bounds)),
            Geometry::Hidden => false,
        }
    }

    /// S3b 断线回缩 / 撤销拉出：只画整条 route 的前 `fraction` 段。
    /// 0 = 全部收回起点端口（画不出东西），1 = 整条线。起点固定是论文端口，
    /// 所以断开与撤销的方向天然一致（design/s3-toggle-and-resize.md §四）。
    pub(in crate::app::reading_pair::anchors) fn up_to(
        &self,
        fraction: f32,
        width: f32,
    ) -> Option<Path> {
        let end = fraction.clamp(0., 1.);
        if end <= 0. {
            return None;
        }
        let parts: Vec<Segment> = match &self.0 {
            Geometry::Direct(from, to) => vec![Segment::direct(*from, *to)],
            Geometry::Parts(parts) => parts.to_vec(),
            Geometry::Hidden => return None,
        };
        let mut sliced = Vec::new();
        for part in parts {
            let (start, part_end) = part.span();
            if start >= end {
                break;
            }
            sliced.push(part.slice(start, end.min(part_end)));
        }
        if sliced.is_empty() {
            return None;
        }
        Self(Geometry::Parts(sliced.into())).build(width, false)
    }

    pub(super) fn build(&self, width: f32, dashed: bool) -> Option<Path> {
        let direct;
        let parts: &[Segment] = match &self.0 {
            Geometry::Direct(from, to) => {
                direct = Segment::direct(*from, *to);
                std::slice::from_ref(&direct)
            }
            Geometry::Parts(parts) => parts,
            Geometry::Hidden => return None,
        };
        let mut builder = PathBuilder::stroke(px(width));
        if dashed {
            builder = builder.dash_array(&[px(7.), px(5.)]);
        }
        let mut previous = None;
        for part in parts.iter() {
            if previous != Some(part.from) {
                builder.move_to(screen(part.from));
            }
            if let Some([first, second]) = part.controls {
                builder.cubic_bezier_to(screen(part.to), screen(first), screen(second));
            } else {
                builder.line_to(screen(part.to));
            }
            previous = Some(part.to);
        }
        builder.build().ok()
    }
}

impl Route {
    /// Route a bundle lane: a horizontal-tangent S out of `a`, a 28-wide
    /// trunk centred on `center`, then a horizontal-tangent S into `b`.
    pub(super) fn bundled(
        a: Point<Pixels>,
        b: Point<Pixels>,
        center: Point<Pixels>,
        offset: f32,
    ) -> Self {
        let a = canvas(a);
        let b = canvas(b);
        let center = canvas(center);
        let reach = 14.0;
        let left = CanvasPoint::new(center.x - reach, center.y + offset);
        let right = CanvasPoint::new(center.x + reach, center.y + offset);
        let mut parts: Vec<Segment> = Vec::new();
        parts.push(Segment::cubic(
            CanvasPoint::new(a.x, a.y),
            CanvasPoint::new((a.x + left.x) * 0.5, a.y),
            CanvasPoint::new((a.x + left.x) * 0.5, left.y),
            left,
        ));
        Segment::line(&mut parts, left, right);
        parts.push(Segment::cubic(
            right,
            CanvasPoint::new((right.x + b.x) * 0.5, right.y),
            CanvasPoint::new((right.x + b.x) * 0.5, b.y),
            CanvasPoint::new(b.x, b.y),
        ));
        Segment::pace(&mut parts);
        Self(Geometry::Parts(parts.into()))
    }
}
