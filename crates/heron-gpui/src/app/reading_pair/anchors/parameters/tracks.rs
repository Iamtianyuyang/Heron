//! Place a row of formula labels or a column of algorithm labels as one
//! unit. Solving in one dimension preserves reading order even when the PDF
//! has been reduced below the spacing of clickable numbers.
use super::layout::Rect;
use super::*;

#[derive(Clone, Copy)]
struct Slot {
    rect: Rect,
    cost: i32,
    previous: usize,
}

fn track(
    words: &[Rect],
    width: Pixels,
    fixed: Pixels,
    horizontal: bool,
    clear: &impl Fn(Rect) -> bool,
) -> Option<(i32, Vec<Rect>)> {
    let along = |p: Point<Pixels>| if horizontal { p.x } else { p.y };
    let spacing = if horizontal { width + px(4.) } else { px(21.) };
    let half = point(width * 0.5, px(8.));
    let mut rows: Vec<Vec<Slot>> = Vec::with_capacity(words.len());
    for word in words {
        let goal = along(word.center());
        let mut row = Vec::new();
        let mut cursor = 0;
        let mut best = None;
        // Both rows are ordered. The cheapest predecessor of each slot
        // is a running minimum, so the search stays linear in label count.
        for delta in -22..=22 {
            let position = goal + px(2. * delta as f32);
            if let Some(previous) = rows.last() {
                while cursor < previous.len()
                    && along(previous[cursor].rect.center()) + spacing <= position
                {
                    if best.is_none_or(|i: usize| previous[cursor].cost < previous[i].cost) {
                        best = Some(cursor);
                    }
                    cursor += 1;
                }
                if best.is_none() {
                    continue;
                }
            }
            let center = if horizontal {
                point(position, fixed)
            } else {
                point(fixed, position)
            };
            let rect = Bounds::from_corners(center - half, center + half);
            if !clear(rect) {
                continue;
            }
            let cost = best.map_or(0, |i| rows.last().unwrap()[i].cost) + delta * delta;
            row.push(Slot {
                rect,
                cost,
                previous: best.unwrap_or_default(),
            });
        }
        if row.is_empty() {
            return None;
        }
        rows.push(row);
    }
    let (mut cursor, last) = rows
        .last()?
        .iter()
        .enumerate()
        .min_by_key(|(_, s)| s.cost)?;
    let cost = last.cost;
    let mut result = Vec::with_capacity(rows.len());
    for row in rows.iter().rev() {
        result.push(row[cursor].rect);
        cursor = row[cursor].previous;
    }
    result.reverse();
    Some((cost, result))
}

pub(super) fn aligned(
    words: &[Rect],
    width: Pixels,
    frame: Rect,
    clear: impl Fn(Rect) -> bool,
) -> Option<Vec<Rect>> {
    if words.len() < 2 || frame.is_empty() {
        return None;
    }
    let top = words.iter().map(|w| w.top()).min()?;
    let bottom = words.iter().map(|w| w.bottom()).max()?;
    let common_top = words.iter().map(|w| w.top()).max()?;
    let common_bottom = words.iter().map(|w| w.bottom()).min()?;
    let horizontal = common_top <= common_bottom;
    if !horizontal && bottom - top + px(72.) < px(21. * (words.len() - 1) as f32) {
        return None;
    }
    let outer = width * 0.5 + px(6.);
    let tracks = if horizontal {
        [
            bottom + px(13.),
            frame.bottom() + px(14.),
            top - px(11.),
            frame.top() - px(12.),
        ]
    } else {
        [
            frame.left() - outer - px(3.),
            frame.right() + outer + px(3.),
            frame.left() - outer - px(11.),
            frame.right() + outer + px(11.),
        ]
    };
    let mut best: Option<(i32, Vec<Rect>)> = None;
    for (i, fixed) in tracks.into_iter().enumerate() {
        if let Some((cost, rects)) = track(words, width, fixed, horizontal, &clear) {
            let penalty = if horizontal {
                i as i32 * 4
            } else {
                let distance = words
                    .iter()
                    .map(|w| f32::from((w.center().x - fixed).abs()))
                    .sum::<f32>();
                (distance / 12.) as i32
            };
            let score = cost + penalty;
            if score == 0 {
                return Some(rects);
            }
            if best.as_ref().is_none_or(|(old, _)| score < *old) {
                best = Some((score, rects));
            }
        }
    }
    if let Some((_, rects)) = best {
        return Some(rects);
    }
    // Two stacked equations may leave no vertical space. Keep the numbers
    // together beside the expression, in reading order, before falling back
    // to individual free spots. Never put a label on a neighbouring frame.
    if horizontal && words.len() <= 8 {
        let stride = width + px(4.);
        let y = (common_top + common_bottom) * 0.5;
        // At small zoom a word like "where" on the next baseline can
        // reach the first candidate. Slide the whole row out into the
        // margin before letting a later number take an earlier position.
        for offset in [0., -3., 3., -6., 6., -9., 9., -12., 12.] {
            for step in 0..=24 {
                let shift = px(step as f32 * 4.);
                for x in [
                    frame.left() - stride * words.len() as f32 - px(4.) - shift,
                    frame.right() + px(8.) + shift,
                ] {
                    let slots = (0..words.len()).map(|i| {
                        Bounds::new(
                            point(x + stride * i as f32, y - px(8.) + px(offset)),
                            size(width, px(16.)),
                        )
                    });
                    if slots.clone().all(&clear) {
                        return Some(slots.collect());
                    }
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Bounds::new(point(px(x), px(y)), size(px(w), px(h)))
    }

    #[test]
    fn two_algorithms_at_small_zoom_stay_in_order_and_leave_the_port_clear() {
        let left = bounds(10., 0., 140., 75.);
        let right = bounds(153., 0., 140., 75.);
        let port = bounds(293., 33., 110., 9.);
        let words = [16., 25., 44., 62.].map(|y| bounds(174., y, 9., 8.));
        let labels = aligned(&words, px(16.), right, |rect| {
            !left.intersects(&rect) && !port.intersects(&rect)
        })
        .unwrap();
        assert!(labels.iter().all(|rect| rect.left() > right.right()));
        assert!(labels
            .windows(2)
            .all(|pair| pair[1].top() >= pair[0].bottom() + px(4.)));
        assert!(aligned(&words, px(16.), right, |_| false).is_none());
    }

    #[test]
    fn a_tight_margin_keeps_equation_labels_together_and_in_order() {
        let words = [bounds(150., 28., 8., 8.), bounds(164., 28., 10., 8.)];
        let frame = bounds(122., 24., 240., 16.);
        let labels = aligned(&words, px(16.), frame, |rect| {
            rect.left() > px(16.) && rect.right() <= px(88.)
        })
        .unwrap();
        assert!(labels[0].right() < labels[1].left());
        assert_eq!(labels[0].top(), labels[1].top());
        assert_eq!(labels[0].center().y, words[0].center().y);
    }

    #[test]
    fn equation_labels_share_a_baseline_without_crossing_each_other() {
        let words = [
            bounds(15., 28., 11., 10.),
            bounds(33., 23., 17., 18.),
            bounds(72., 24., 31., 16.),
        ];
        let labels = aligned(&words, px(16.), bounds(5., 5., 100., 40.), |_| true).unwrap();
        assert!(labels.iter().all(|rect| rect.top() > px(41.)));
        assert!(labels
            .windows(2)
            .all(|pair| pair[1].left() > pair[0].right() && pair[0].top() == pair[1].top()));
    }
}
