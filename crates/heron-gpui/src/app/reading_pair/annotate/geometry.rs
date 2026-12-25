use gpui::{point, px, size, Bounds, Pixels, Point};
use heron_pdf::{NormalizedPoint, NormalizedRect};
use heron_store::{AnnotationPoint, AnnotationRect};

pub(super) const INK_THINNING_PX: f32 = 1.8;
pub(super) const INK_HIT_TOLERANCE_PX: f32 = 6.0;
pub(super) const MAX_INK_POINTS: usize = 4096;

pub(super) fn norm_point(page: Bounds<Pixels>, position: Point<Pixels>) -> Option<NormalizedPoint> {
    if page.is_empty() || !page.contains(&position) {
        return None;
    }
    Some(NormalizedPoint {
        x: (f32::from(position.x - page.left()) / f32::from(page.size.width)).clamp(0.0, 1.0),
        y: (f32::from(position.y - page.top()) / f32::from(page.size.height)).clamp(0.0, 1.0),
    })
}

pub(super) fn screen_point(page: Bounds<Pixels>, point_ppm: AnnotationPoint) -> Point<Pixels> {
    let (x, y) = point_ppm.normalized();
    page.origin + point(page.size.width * x, page.size.height * y)
}

pub(super) fn screen_rect(page: Bounds<Pixels>, rect: AnnotationRect) -> Bounds<Pixels> {
    let (x, y, w, h) = rect.normalized();
    Bounds::new(
        page.origin + point(page.size.width * x, page.size.height * y),
        size(page.size.width * w, page.size.height * h),
    )
}

pub(super) fn text_screen_rect(page: Bounds<Pixels>, rect: NormalizedRect) -> Bounds<Pixels> {
    Bounds::new(
        page.origin + point(page.size.width * rect.x, page.size.height * rect.y),
        size(page.size.width * rect.width, page.size.height * rect.height),
    )
}

pub(super) fn rects_from_text(rects: &[NormalizedRect]) -> Vec<AnnotationRect> {
    let mut converted = Vec::new();
    for rect in rects.iter().take(128) {
        if let Some(item) = AnnotationRect::from_normalized(rect.x, rect.y, rect.width, rect.height)
        {
            converted.push(item);
        }
    }
    converted
}

pub(super) fn fallback_highlight_rect(
    start: NormalizedPoint,
    end: NormalizedPoint,
) -> Vec<AnnotationRect> {
    let x = start.x.min(end.x);
    let y = start.y.min(end.y);
    let w = (end.x - start.x).abs();
    let h = (end.y - start.y).abs();
    AnnotationRect::from_normalized(x, y, w, h)
        .into_iter()
        .collect()
}

pub(super) fn push_ink_point(
    points: &mut Vec<AnnotationPoint>,
    candidate: AnnotationPoint,
    page_width_px: f32,
) -> bool {
    if points.len() >= MAX_INK_POINTS {
        if let Some(last) = points.last_mut() {
            *last = candidate;
        }
        return false;
    }
    if let Some(last) = points.last() {
        let (lx, ly) = last.normalized();
        let (cx, cy) = candidate.normalized();
        let dx = (cx - lx) * page_width_px;
        let dy = (cy - ly) * page_width_px;
        if (dx * dx + dy * dy).sqrt() < INK_THINNING_PX {
            return false;
        }
    }
    points.push(candidate);
    true
}

pub(super) fn distance_to_segment(
    start: Point<Pixels>,
    end: Point<Pixels>,
    target: Point<Pixels>,
) -> f32 {
    let dx = f32::from(end.x - start.x);
    let dy = f32::from(end.y - start.y);
    let length_sq = dx * dx + dy * dy;
    let tx = f32::from(target.x - start.x);
    let ty = f32::from(target.y - start.y);
    if length_sq <= f32::EPSILON {
        return tx.abs().max(ty.abs());
    }
    let projection = ((tx * dx + ty * dy) / length_sq).clamp(0.0, 1.0);
    let ox = tx - dx * projection;
    let oy = ty - dy * projection;
    (ox * ox + oy * oy).sqrt()
}

pub(super) fn hit_ink(
    page: Bounds<Pixels>,
    points: &[AnnotationPoint],
    position: Point<Pixels>,
) -> bool {
    let tolerance = INK_HIT_TOLERANCE_PX;
    if points.len() == 1 {
        let center = screen_point(page, points[0]);
        let dx = f32::from(position.x - center.x);
        let dy = f32::from(position.y - center.y);
        return (dx * dx + dy * dy).sqrt() <= tolerance;
    }
    for pair in points.windows(2) {
        if distance_to_segment(
            screen_point(page, pair[0]),
            screen_point(page, pair[1]),
            position,
        ) <= tolerance
        {
            return true;
        }
    }
    false
}

pub(super) fn bar_origin(
    viewport: Bounds<Pixels>,
    anchor: Bounds<Pixels>,
    bar_size: gpui::Size<Pixels>,
) -> Point<Pixels> {
    let margin = px(8.);
    let gap = px(6.);
    let max_x = (viewport.right() - margin - bar_size.width).max(viewport.left() + margin);
    let x = (anchor.center().x - bar_size.width / 2.0).clamp(viewport.left() + margin, max_x);
    let above = anchor.top() - gap - bar_size.height;
    let below = anchor.bottom() + gap;
    let y = if above >= viewport.top() + margin {
        above
    } else if below + bar_size.height <= viewport.bottom() - margin {
        below
    } else {
        above.clamp(
            viewport.top() + margin,
            (viewport.bottom() - margin - bar_size.height).max(viewport.top() + margin),
        )
    };
    point(x, y)
}

pub(super) fn union_rects(rects: &[Bounds<Pixels>]) -> Option<Bounds<Pixels>> {
    let mut iter = rects.iter().filter(|rect| !rect.is_empty());
    let first = *iter.next()?;
    let bounds = iter.fold(first, |acc, rect| {
        let left = acc.left().min(rect.left());
        let top = acc.top().min(rect.top());
        let right = acc.right().max(rect.right());
        let bottom = acc.bottom().max(rect.bottom());
        Bounds::new(point(left, top), size(right - left, bottom - top))
    });
    Some(bounds)
}
