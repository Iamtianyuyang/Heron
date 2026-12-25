use super::*;

const SIDES: [Side; 4] = [Side::Top, Side::Bottom, Side::Left, Side::Right];

impl Blocks {
    pub(in crate::app::reading_pair::anchors::blocks) fn offering_sides(&self) -> bool {
        !self.busy()
            || self.drag.as_ref().is_some_and(|drag| {
                !drag.crossed_threshold
                    && matches!(&drag.origin, Origin::Port(source) if source.side.is_some())
            })
    }

    pub(in crate::app::reading_pair::anchors::blocks) fn temporary_exit(
        &self,
    ) -> Option<(&str, Side)> {
        if let Some(drag) = &self.drag {
            if drag.crossed_threshold {
                if let Origin::Port(source) = &drag.origin {
                    return Some((&source.endpoint.id, source.side?));
                }
            }
        }
        let (commit::Pending::Verifying(change) | commit::Pending::Saving(change)) =
            self.pending.as_ref()?;
        match &**change {
            commit::Change::Link(_, Some((id, side))) => Some((id, *side)),
            _ => None,
        }
    }
}

impl Overlay {
    fn available_side(&self, index: usize, side: Side) -> bool {
        let port = &self.ports[index];
        let center = side.center(port.bounds);
        Side::at(port.bounds, port.center) != side
            && self
                .targets
                .first()
                .is_some_and(|pane| pane.contains(&center))
            && !self
                .side_obstacles
                .iter()
                .any(|bounds| bounds.dilate(px(6.)).contains(&center))
            && !self
                .handles
                .iter()
                .any(|(_, handle)| handle.bounds.dilate(px(4.)).contains(&center))
    }

    fn alternative(&self, position: Point<Pixels>) -> Option<(usize, Side)> {
        if self
            .handles
            .iter()
            .any(|(_, handle)| handle.contains(&position))
        {
            return None;
        }
        let mut best = None;
        let mut radius = px(10.);
        for (index, port) in self.ports.iter().enumerate() {
            if !port.endpoint.paper
                || !self.key(index).automatic()
                || !port.enabled
                || port.glyph()
                || !port.bounds.dilate(radius).contains(&position)
            {
                continue;
            }
            let current = Side::at(port.bounds, port.center);
            for side in SIDES {
                if side == current {
                    continue;
                }
                let center = side.center(port.bounds);
                let delta = center - position;
                let distance = px(f32::from(delta.x).hypot(delta.y.into()));
                if distance < radius {
                    best = Some((index, side));
                    radius = distance;
                }
            }
        }
        best.filter(|&(index, side)| self.available_side(index, side))
    }

    pub(super) fn alternative_at(
        &self,
        position: Point<Pixels>,
        window: &Window,
    ) -> Option<(usize, Side)> {
        if !self.offer_sides || !self.targets.first()?.is_hovered_at(position, window) {
            return None;
        }
        self.alternative(position)
    }

    pub(super) fn hovered_alternative(&self, window: &Window) -> Option<(usize, Option<Side>)> {
        if !self.offer_sides || !self.targets.first()?.is_hovered(window) {
            return None;
        }
        let position = window.mouse_position();
        if let Some(index) = self.nearest_hovered_port(window) {
            let port = &self.ports[index];
            return (port.endpoint.paper && !port.glyph()).then_some((index, None));
        }
        if let Some((index, side)) = self.alternative(position) {
            return Some((index, Some(side)));
        }
        self.ports
            .iter()
            .enumerate()
            .filter(|(index, port)| {
                port.endpoint.paper
                    && self.key(*index).automatic()
                    && port.enabled
                    && port.bounds.contains(&position)
            })
            .min_by_key(|(_, port)| port.bounds.size.width * f32::from(port.bounds.size.height))
            .filter(|(_, port)| !port.glyph())
            .map(|(index, _)| (index, None))
    }

    pub(in crate::app::reading_pair::anchors::blocks) fn paint_alternative(
        &self,
        window: &mut Window,
    ) {
        let Some((index, focused)) = self.hovered_alternative(window) else {
            return;
        };
        let port = &self.ports[index];
        let Some(side) = focused else {
            return;
        };
        if !self.available_side(index, side) {
            return;
        }
        let center = side.center(port.bounds);
        let half = px(4.);
        let thin = px(1.5);
        let horizontal = Bounds::from_corners(
            center - point(half, thin / 2.),
            center + point(half, thin / 2.),
        );
        let vertical = Bounds::from_corners(
            center - point(thin / 2., half),
            center + point(thin / 2., half),
        );
        window.paint_quad(
            fill(horizontal, rgb(port.color))
                .corner_radii(px(0.75))
                .border_color(rgb(PANEL))
                .border_widths(px(0.5)),
        );
        window.paint_quad(
            fill(vertical, rgb(port.color))
                .corner_radii(px(0.75))
                .border_color(rgb(PANEL))
                .border_widths(px(0.5)),
        );
        window.set_cursor_style(gpui::CursorStyle::PointingHand, &self.targets[0]);
    }
}
