use super::*;

#[cfg(test)]
mod tests;

type Rect = Bounds<Pixels>;

// Leave room for both 3px hit extensions when passing a resize corner.
const GAP: f32 = 6.;

pub(super) fn place(grip: Rect, frame: Rect, visible: Rect, obstacles: &mut [Rect]) -> Rect {
    if !obstacles.iter().any(|other| hit(grip).intersects(other)) {
        return grip;
    }
    let view = visible.inset(px(4.));
    obstacles.sort_unstable_by_key(|rect| rect.left());
    // Sweep free intervals in left-to-right order. Overlapping cards form a
    // single obstruction, independent of the order in which they were saved.
    let nearest = |y: Pixels, track: Rect| {
        let width = grip.size.width;
        let bottom = y + grip.size.height;
        let right = track.right() - width;
        let mut left = track.left();
        if y < view.top() || bottom > view.bottom() || left > right {
            return None;
        }
        let blocked = obstacles
            .iter()
            .filter(|rect| rect.bottom() + px(GAP) > y && rect.top() - px(GAP) < bottom)
            .map(|rect| (rect.left() - px(GAP), rect.right() + px(GAP)));
        let mut best: Option<Pixels> = None;
        for (start, end) in blocked.chain([(track.right(), track.right())]) {
            let limit = (start - width).min(right);
            if left <= limit {
                let x = grip.left().clamp(left, limit);
                if best.is_none_or(|prior| (prior - grip.left()).abs() > (x - grip.left()).abs()) {
                    best = Some(x);
                }
                if limit >= grip.left() {
                    break;
                }
            }
            left = left.max(end);
            if left > right {
                break;
            }
        }
        best.map(|x| Rect::new(point(x, y), grip.size))
    };
    let track = frame.intersect(&view);
    for y in [grip.top(), frame.bottom() + px(3.)] {
        if let Some(placed) = nearest(y, track) {
            return placed;
        }
    }
    // A small or clipped frame can sit entirely behind a card. Temporarily
    // park its move grip at the closest exposed card edge on this page.
    let last = view.bottom() - grip.size.height;
    let edges = obstacles.iter().flat_map(|other| {
        [
            other.top() - px(GAP) - grip.size.height,
            other.bottom() + px(GAP),
        ]
    });
    [grip.top(), view.top(), last]
        .into_iter()
        .chain(edges)
        .filter_map(|y| nearest(y, view))
        .min_by_key(|rect| {
            let delta = rect.origin - grip.origin;
            px(f32::from(delta.x).hypot(delta.y.into()))
        })
        .unwrap_or(grip)
}
