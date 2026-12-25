use super::*;

// Prefer the side opposite the incoming bend. Flip only on collision. All
// candidates are relative to the socket, never to the moving pointer.
pub(super) fn place(
    anchor: Point<Pixels>,
    other: Point<Pixels>,
    paper: Rect,
    code: Rect,
    size: gpui::Size<Pixels>,
    mut clear: impl FnMut(Rect, bool) -> bool,
) -> Option<Rect> {
    let direction = if other.y < anchor.y { 1. } else { -1. };
    let right = paper.right().min(anchor.x + px(12.)) - px(8.) - size.width;
    let left = anchor.x + px(10.);
    for dy in [0., 24., 48.] {
        for sign in [direction, -direction] {
            let y = anchor.y + px(sign * (24. + dy)) - size.height * 0.5;
            for (x, page) in [(left, true), (right, true), (code.left() + px(10.), false)] {
                let rect = Rect::new(point(x, y), size);
                let padded = rect.dilate(px(5.));
                if padded.is_contained_within(if page { &paper } else { &code })
                    && clear(padded, page)
                {
                    return Some(rect);
                }
            }
        }
    }
    None
}

impl Overlay {
    pub(super) fn place_bubble(
        &self,
        app: &HeronApp,
        badges: &parameters::Badges,
        snap: Snap,
        route: &Route,
        size: gpui::Size<Pixels>,
    ) -> Option<Rect> {
        let page = app.reading_pair.as_ref()?.anchors.layout.get()?;
        let pdf = app.document.as_ref()?.pdf.as_ref()?;
        let image = pdf.pages.get(&pdf.current_page)?;
        let port = self.ports.get(snap.target)?;
        let other = if port.endpoint.paper {
            self.ports[snap.code].center
        } else {
            self.ports[snap.paper].center
        };
        let mut occupied = Vec::new();
        app.reserve_margin_cards(page.page, &mut occupied);
        app.reserve_frame_controls(page, &mut occupied);
        let code = app.reserve_code_rows(&mut occupied);
        place(
            port.center,
            other,
            page.visible,
            code,
            size,
            |rect, paper| {
                !occupied.iter().any(|item| item.intersects(&rect))
                    && !badges.overlaps_label(rect)
                    && !self.counts.iter().any(|label| label.rect.intersects(&rect))
                    && !self
                        .ports
                        .iter()
                        .any(|p| p.bounds.intersects(&rect) || p.hit_area().intersects(&rect))
                    && !route.crosses(rect)
                    && !self.wires.iter().any(|wire| {
                        wire.stroke != Stroke::Omitted && self.route(wire).crosses(rect)
                    })
                    && (!paper || parameters::layout::blank(image, page.page, rect))
            },
        )
    }
}
