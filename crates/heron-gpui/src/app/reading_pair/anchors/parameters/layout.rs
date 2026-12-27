use super::*;

pub(super) type Rect = Bounds<Pixels>;

/// Keep the numbers for a block on a single scan line in the gutter.
/// A port, a folded row or long line numbers can occupy this strip. In
/// that case use another row of the excerpt or the original inline search.
pub(super) fn gutter(
    word: Rect,
    viewport: Rect,
    space: Pixels,
    width: Pixels,
    clear: impl Fn(Rect) -> bool,
) -> Option<Rect> {
    if width + px(5.) > space || word.size.height < px(16.) {
        return None;
    }
    let x = viewport.left() + ((space - width) * 0.5).min(px(4.));
    let top = word.top() + (word.size.height.min(px(EDITOR_LINE_HEIGHT)) - px(16.)) * 0.5;
    for i in 0..=(word.size.height / px(EDITOR_LINE_HEIGHT)) as usize {
        let y = top + px(i as f32 * EDITOR_LINE_HEIGHT);
        let rect = Bounds::new(point(x, y), size(width, px(16.)));
        if rect.bottom() > word.bottom() {
            break;
        }
        let hit = rect.dilate(px(1.));
        if hit.is_contained_within(&viewport) && clear(hit) {
            return Some(rect);
        }
    }
    None
}

/// A first-line port can take the only slot in the gutter. When the
/// previous line is clear, keep the number directly over its argument.
pub(super) fn above_token(
    word: Rect,
    view: Rect,
    width: Pixels,
    clear: impl Fn(Rect) -> bool,
) -> Option<Rect> {
    if word.size.height < px(16.) || word.size.height > px(EDITOR_LINE_HEIGHT) {
        return None;
    }
    let chip = Bounds::new(
        point(word.center().x - width * 0.5, word.top() - px(19.)),
        size(width, px(16.)),
    );
    let hit = chip.dilate(px(1.));
    (hit.is_contained_within(&view) && clear(hit)).then_some(chip)
}

pub(super) fn nearest(
    word: Rect,
    view: Rect,
    width: Pixels,
    paper: bool,
    mut clear: impl FnMut(Rect) -> bool,
) -> Option<Rect> {
    if !paper && word.size.height < px(16.) {
        return None;
    }
    let half = width * 0.5;
    let center = word.center();
    let right = word.right() + px(3.) + half;
    let left = word.left() - px(3.) - half;
    let mut candidate = |horizontal: Pixels, vertical: Pixels| {
        let rect = Bounds::new(
            point(horizontal - half, vertical - px(8.)),
            size(width, px(16.)),
        );
        let padded = rect.dilate(px(1.));
        (padded.is_contained_within(&view) && !padded.intersects(&word) && clear(padded))
            .then_some(rect)
    };
    for horizontal in [right, left] {
        if let Some(rect) = candidate(horizontal, center.y) {
            return Some(rect);
        }
    }
    if !paper {
        for step in 1..=(view.size.width / px(4.)).ceil() as usize {
            let offset = px(step as f32 * 4.);
            for horizontal in [right + offset, left - offset] {
                if let Some(rect) = candidate(horizontal, center.y) {
                    return Some(rect);
                }
            }
        }
    }
    for vertical in [word.top() - px(10.), word.bottom() + px(10.)] {
        for horizontal in [
            right,
            word.right() - half,
            word.left() + half,
            center.x,
            left,
        ] {
            if let Some(rect) = candidate(horizontal, vertical) {
                return Some(rect);
            }
        }
    }
    if paper {
        for radius in 1..=32 {
            for vertical in 0..=radius.min(12) {
                let offset = px((radius - vertical) as f32 * 4.);
                for horizontal in [right + offset, left - offset] {
                    for direction in [-1., 1.] {
                        if let Some(rect) =
                            candidate(horizontal, center.y + px(vertical as f32 * 4. * direction))
                        {
                            return Some(rect);
                        }
                        if vertical == 0 {
                            break;
                        }
                    }
                }
            }
        }
    }
    let mut margins = [view.left() + half + px(2.), view.right() - half - px(2.)];
    if (center.x - margins[0]).abs() > (center.x - margins[1]).abs() {
        margins.swap(0, 1);
    }
    for step in 0..=10 {
        for direction in [1., -1.] {
            let vertical = center.y + px(step as f32 * 20. * direction);
            for horizontal in [right, left, margins[0], margins[1]] {
                if let Some(rect) = candidate(horizontal, vertical) {
                    return Some(rect);
                }
            }
        }
    }
    None
}

pub(in crate::app::reading_pair) fn blank(image: &RenderImage, page: Rect, rect: Rect) -> bool {
    if page.is_empty() || rect.is_empty() || !rect.is_contained_within(&page) {
        return false;
    }
    let Some(bytes) = image.as_bytes(0) else {
        return false;
    };
    let dimensions = image.size(0);
    let width = dimensions.width.0 as usize;
    let height = dimensions.height.0 as usize;
    let left = ((rect.left() - page.left()) / page.size.width * width as f32) as usize;
    let top = ((rect.top() - page.top()) / page.size.height * height as f32) as usize;
    let right = ((rect.right() - page.left()) / page.size.width * width as f32).ceil() as usize;
    let bottom = ((rect.bottom() - page.top()) / page.size.height * height as f32).ceil() as usize;
    (top..bottom.min(height)).all(|row| {
        let Some(line) = bytes.get(4 * (row * width + left)..4 * (row * width + right.min(width)))
        else {
            return false;
        };
        line.as_chunks::<4>()
            .0
            .iter()
            .all(|pixel| pixel[3] < 40 || pixel[..3].iter().all(|channel| *channel >= 220))
    })
}

impl HeronApp {
    pub(in crate::app::reading_pair::anchors) fn reserve_code_rows(
        &self,
        occupied: &mut Vec<Rect>,
    ) -> Rect {
        let viewport = self.editor_scroll.bounds();
        let origin = viewport.left() + px(EDITOR_GUTTER_WIDTH);
        for (index, layout) in &self.editor_visible_layouts {
            let text = layout.text.as_ref();
            let first = text.len() - text.trim_start().len();
            let last = text.trim_end().len();
            if first >= last {
                continue;
            }
            let start = origin + self.editor_wrap.row(*index).indent;
            let top = viewport.top() + px(EDITOR_TOP_PADDING + *index as f32 * EDITOR_LINE_HEIGHT)
                - self.editor_scroll_offset;
            occupied.push(Bounds::from_corners(
                point(start + layout.x_for_index(first), top + px(1.)),
                point(
                    start + layout.x_for_index(last),
                    top + px(EDITOR_LINE_HEIGHT - 1.),
                ),
            ));
        }
        Bounds::from_corners(
            point(origin - px(6.), viewport.top()),
            viewport.bottom_right() - point(px(8.), px(0.)),
        )
    }
}
