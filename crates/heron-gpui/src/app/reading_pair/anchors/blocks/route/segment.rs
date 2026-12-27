use super::*;

pub(super) fn lerp(from: CanvasPoint, to: CanvasPoint, fraction: f32) -> CanvasPoint {
    from.shifted((to.x - from.x) * fraction, (to.y - from.y) * fraction)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Segment {
    pub(super) from: CanvasPoint,
    pub(super) controls: Option<[CanvasPoint; 2]>,
    pub(super) to: CanvasPoint,
    start: f32,
    end: f32,
}

impl Segment {
    fn new(from: CanvasPoint, controls: Option<[CanvasPoint; 2]>, to: CanvasPoint) -> Self {
        Self {
            from,
            controls,
            to,
            start: 0.,
            end: 1.,
        }
    }

    pub(super) fn line(parts: &mut Vec<Self>, from: CanvasPoint, to: CanvasPoint) {
        if from != to {
            parts.push(Self::new(from, None, to));
        }
    }

    pub(super) fn direct(from: CanvasPoint, to: CanvasPoint) -> Self {
        // A single monotone cubic leaves both facing edges horizontally.
        // Horizontal pairs stay exactly straight, including at short spans.
        let handle = (to.x - from.x) * 0.48;
        Self::cubic(
            from,
            CanvasPoint::new(from.x + handle, from.y),
            CanvasPoint::new(to.x - handle, to.y),
            to,
        )
    }

    pub(super) fn bend(from: CanvasPoint, corner: CanvasPoint, to: CanvasPoint) -> Self {
        // Cubic approximation of a quarter circle, tangent to both legs.
        const HANDLE: f32 = 0.552_284_8;
        let controls = [lerp(from, corner, HANDLE), lerp(to, corner, HANDLE)];
        Self::new(from, Some(controls), to)
    }

    pub(super) fn cubic(
        from: CanvasPoint,
        first: CanvasPoint,
        second: CanvasPoint,
        to: CanvasPoint,
    ) -> Self {
        Self::new(from, Some([first, second]), to)
    }

    pub(super) fn at(&self, fraction: f32) -> CanvasPoint {
        match self.controls {
            Some([first, second]) => cubic_point(self.from, first, second, self.to, fraction),
            None => lerp(self.from, self.to, fraction),
        }
    }

    pub(super) fn slice(&self, start: f32, end: f32) -> Self {
        let from = self.at(start);
        let to = self.at(end);
        let controls = self.controls.map(|[first, second]| {
            let tangent = |position: CanvasPoint, fraction: f32, scale: f32| {
                let middle = lerp(first, second, fraction);
                let left = lerp(lerp(self.from, first, fraction), middle, fraction);
                let right = lerp(middle, lerp(second, self.to, fraction), fraction);
                position.shifted((right.x - left.x) * scale, (right.y - left.y) * scale)
            };
            [
                tangent(from, start, end - start),
                tangent(to, end, start - end),
            ]
        });
        Self {
            from,
            controls,
            to,
            start,
            end,
        }
    }

    pub(super) fn contains(&self, fraction: f32) -> bool {
        (self.start..=self.end).contains(&fraction)
    }

    /// 本段在整条 route 上占的规范化区间（`pace` 之后才有效）。
    pub(super) fn span(&self) -> (f32, f32) {
        (self.start, self.end)
    }

    pub(super) fn sample(&self, fraction: f32) -> CanvasPoint {
        self.at((fraction - self.start) / (self.end - self.start))
    }

    fn chords(&self, resolution: usize) -> impl Iterator<Item = (CanvasPoint, CanvasPoint)> + '_ {
        let steps = if self.controls.is_none() {
            1
        } else {
            resolution
        };
        let mut previous = self.from;
        (1..=steps).map(move |step| {
            let next = self.at(step as f32 / steps as f32);
            (std::mem::replace(&mut previous, next), next)
        })
    }

    pub(super) fn pace(parts: &mut [Self]) {
        let mut total = 0.;
        let mut previous: Option<CanvasPoint> = None;
        for part in parts.iter_mut() {
            if let Some(end) = previous {
                total += end.distance(part.from);
            }
            part.start = total;
            total += part
                .chords(8)
                .map(|(left, right)| left.distance(right))
                .sum::<f32>();
            part.end = total;
            previous = Some(part.to);
        }
        for part in parts {
            part.start /= total;
            part.end /= total;
        }
    }

    pub(super) fn bounds(&self) -> Bounds<Pixels> {
        let mut left = self.from.x.min(self.to.x);
        let mut right = self.from.x.max(self.to.x);
        let mut top = self.from.y.min(self.to.y);
        let mut bottom = self.from.y.max(self.to.y);
        if let Some(controls) = self.controls {
            for control in controls {
                left = left.min(control.x);
                right = right.max(control.x);
                top = top.min(control.y);
                bottom = bottom.max(control.y);
            }
        }
        Bounds::from_corners(point(px(left), px(top)), point(px(right), px(bottom)))
    }

    pub(super) fn distance(&self, target: CanvasPoint) -> f32 {
        self.chords(28)
            .map(|(left, right)| point_segment_distance(target, left, right))
            .fold(f32::INFINITY, f32::min)
    }

    pub(super) fn crosses(&self, rect: Bounds<Pixels>) -> bool {
        self.bounds().dilate(px(2.)).intersects(&rect)
            && self.chords(20).any(|(left, right)| {
                Self::new(left, None, right)
                    .bounds()
                    .dilate(px(2.))
                    .intersects(&rect)
            })
    }
}
