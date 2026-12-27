use super::*;

#[cfg(test)]
mod tests;

type Rect = Bounds<Pixels>;

/// The normal grip sits just above the selected text. On a tightly set page
/// the same space often belongs to the line above. Prefer a nearby margin,
/// keeping the opposite margin available for two-column papers.
pub(super) fn avoid_print(
    app: &HeronApp,
    layout: PageLayout,
    frame: Rect,
    controls: &mut [(Handle, Rect)],
) {
    let Some(pair) = app.reading_pair.as_ref() else {
        return;
    };
    let Some(pdf) = app.document.as_ref().and_then(|doc| doc.pdf.as_ref()) else {
        return;
    };
    let Some(image) = pdf.pages.get(&pdf.current_page) else {
        return;
    };
    let mut ink = pair.anchors.ink.borrow_mut();
    let mut blank = |bounds: Rect| ink.blank_band(image, layout.page, bounds);
    let grip = controls[0].1;
    let view = layout.visible.inset(px(3.));
    // The margin above a tightly stacked equation may carry its
    // neighbour's wire. Use the painted curve for drawing and hit testing.
    let clear_of_wires = |rect: Rect| !pair.anchors.blocks.crosses_wire(rect.dilate(px(3.)));
    if !blank(grip.dilate(px(1.))) || !clear_of_wires(grip) {
        let x = [
            frame.right() + px(9.),
            frame.left() - px(9.) - grip.size.width,
            frame.right() - grip.size.width - px(12.),
            frame.left() + px(12.),
        ];
        let top = grip.top().max(view.top());
        let bottom = frame.bottom() + px(3.);
        let center = frame.center().y - grip.size.height * 0.5;
        // When the preceding frame exits immediately above this one,
        // prefer the lower margin to displacing its entire row of numbers.
        if let Some(clear) = [
            (x[0], top),
            (x[0], bottom),
            (x[1], top),
            (x[2], top),
            (x[3], top),
            (x[0], center),
            (x[1], center),
            (x[1], bottom),
            (x[2], bottom),
            (x[3], bottom),
        ]
        .into_iter()
        .map(|(x, y)| Rect::new(point(x, y), grip.size))
        .find(|candidate| {
            candidate.is_contained_within(&view)
                && clear_of_wires(*candidate)
                && blank(candidate.dilate(px(1.)))
        }) {
            controls[0].1 = clear;
        }
    }

    // Keep the resize hit target even when all that fits between baselines
    // is a short stroke. Do not move a corner away from the frame vertex.
    let controls_grip = controls[0].1;
    for (handle, bounds) in &mut controls[1..] {
        if !matches!(
            handle,
            Handle::Edge {
                side: FrameEdge::Top | FrameEdge::Bottom
            }
        ) {
            continue;
        }
        let edge = bounds.center();
        let stroke = Rect::new(edge - point(px(6.), px(1.)), size(px(12.), px(2.)));
        let step = |dx: i32, dy: i32| {
            Rect::new(
                stroke.origin + point(px(dx as f32), px(dy as f32)),
                stroke.size,
            )
        };
        let clear = [0, 1, -1, 2, -2, 3, -3]
            .into_iter()
            .flat_map(|dy| (0..=12).flat_map(move |n| [step(4 * n, dy), step(-4 * n, dy)]))
            .find(|bar| {
                bar.left() > frame.left() + px(12.)
                    && bar.right() < frame.right() - px(12.)
                    && !hit(*bar).intersects(&hit(controls_grip))
                    && blank(*bar)
            });
        *bounds = clear.unwrap_or_else(|| {
            // At low zoom a full line can occupy the entire edge. Try the
            // spaces between words and at the line ends before drawing over it.
            let short = size(px(8.), px(1.5));
            let half = frame.size.width * 0.5 - px(18.);
            (0..=(f32::from(half) / 4.) as i32)
                .flat_map(|i| [i, -i])
                .map(|n| {
                    Rect::new(
                        point(frame.center().x + px(n as f32 * 4. - 4.), edge.y - px(0.75)),
                        short,
                    )
                })
                .find(|bar| !hit(*bar).intersects(&hit(controls_grip)) && blank(*bar))
                .unwrap_or(stroke)
        });
    }
}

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
