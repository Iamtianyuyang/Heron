use super::*;

pub(in crate::app) const INSET: f32 = 16.;
pub(in crate::app) const FIT_LIMIT: f32 = 1100.;

pub(in crate::app) fn width(pane: Pixels, factor: f32) -> Pixels {
    (pane - px(2. * INSET)).clamp(px(1.), px(FIT_LIMIT)) * factor
}

fn left(pane: Pixels, page: Pixels) -> Pixels {
    ((pane - page) * 0.5).max(px(INSET))
}

// Wheel events can push the requested offset past the sheet before GPUI
// constrains it during layout. Draw overlays at the same clamped position.
pub(in crate::app) fn sheet_left(pane: Pixels, page: Pixels, offset: Pixels) -> Pixels {
    let min = (pane - page - px(2. * INSET)).min(px(0.));
    left(pane, page) + offset.clamp(min, px(0.))
}

fn horizontal(
    pane: Pixels,
    page: Pixels,
    focus: Pixels,
    offset: Pixels,
    next: (Pixels, Pixels, Pixels),
) -> Pixels {
    let (next_pane, next_page, next_focus) = next;
    let fraction = (focus - left(pane, page) - offset) / page;
    let target = next_focus - left(next_pane, next_page) - next_page * fraction;
    target.clamp((next_pane - next_page - px(2. * INSET)).min(px(0.)), px(0.))
}

pub(super) fn zoom_offset(
    pane: Pixels,
    offset: Point<Pixels>,
    focus: Point<Pixels>,
    previous: f32,
    next: f32,
) -> Point<Pixels> {
    let page = width(pane, previous);
    let target = width(pane, next);
    let top = (focus.y - px(INSET)).max(offset.y);
    point(
        horizontal(pane, page, focus.x, offset.x, (pane, target, focus.x)),
        (top - (top - offset.y) * (target / page)).min(px(0.)),
    )
}

pub(in crate::app) fn reflow_offset(
    previous: Pixels,
    next: Pixels,
    offset: Point<Pixels>,
    factor: f32,
) -> Point<Pixels> {
    let page = width(previous, factor);
    let target = width(next, factor);
    point(
        horizontal(
            previous,
            page,
            previous * 0.5,
            offset.x,
            (next, target, next * 0.5),
        ),
        offset.y * (target / page),
    )
}
