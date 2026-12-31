use super::*;
use gpui::CursorStyle;

impl Overlay {
    pub(super) fn closest_wire(&self, position: Point<Pixels>) -> Option<&str> {
        if self.bundle_handle_at(position) {
            return None;
        }
        let radius = if self.wire_tool { 6. } else { 7. };
        self.wires
            .iter()
            .filter(|wire| wire.stroke != density::Stroke::Omitted)
            .filter_map(|wire| {
                let distance = self.route(wire).distance(position, radius);
                (distance <= radius).then_some((distance, wire.active, wire.id.as_str()))
            })
            .min_by(|(first, active_first, _), (second, active_second, _)| {
                first
                    .total_cmp(second)
                    .then_with(|| active_second.cmp(active_first))
            })
            .map(|(_, _, id)| id)
    }

    pub(super) fn replace_target(&self, position: Point<Pixels>, window: &Window) -> Option<usize> {
        let pane = self.targets.iter().position(|hitbox| {
            hitbox.contains(&position) && hitbox.is_hovered_at(position, window)
        })?;
        ports::wire_drop_keyed(&self.ports, &self.keys, position, pane == 0)
    }

    // During paint these hitbox IDs belong to the next frame. is_hovered_at
    // queries the last rendered frame and is only valid in the event handlers.
    pub(super) fn painted_target(&self, window: &Window) -> Option<usize> {
        let pane = self
            .targets
            .iter()
            .position(|hitbox| hitbox.is_hovered(window))?;
        ports::wire_drop_keyed(&self.ports, &self.keys, window.mouse_position(), pane == 0)
    }

    pub(super) fn hover_target(
        &self,
        window: &mut Window,
        replacing: bool,
    ) -> Option<overlay::Snap> {
        let position = window.mouse_position();
        if let Some(strip) = &self.strip {
            if strip.is_hovered(window) && self.closest_wire(position).is_some() {
                window.set_cursor_style(CursorStyle::PointingHand, strip);
            }
        }
        if !replacing {
            return None;
        }
        let index = self.painted_target(window)?;
        let wire = self.wires.last().filter(|wire| wire.active)?;
        let target = self.port_selection(index)?;
        let wire_keys = self.key_pair(wire);
        let pair = if target.endpoint.paper {
            (target.key.clone(), wire_keys.1.clone())
        } else {
            (wire_keys.0.clone(), target.key.clone())
        };
        let refused = if target.key == wire_keys.0 || target.key == wire_keys.1 {
            Some("当前端点")
        } else if self.wires.iter().any(|other| self.key_pair(other) == pair) {
            Some("已有关联")
        } else {
            None
        };
        for hitbox in &self.targets {
            window.set_cursor_style(CursorStyle::PointingHand, hitbox);
        }
        Some(self.redirect_snap(wire, index, refused))
    }

    pub(super) fn select_or_replace(
        &self,
        entity: &Entity<HeronApp>,
        event: &gpui::MouseDownEvent,
        window: &mut Window,
        cx: &mut gpui::App,
    ) -> bool {
        let position = event.position;
        if entity.read(cx).replacing_wire().is_some() {
            let Some(index) = self.replace_target(position, window) else {
                return false;
            };
            let Some(selection) = self.port_selection(index) else {
                return false;
            };
            entity.update(cx, |app, cx| {
                app.replace_wire_endpoint(&selection.endpoint, &selection.key, cx)
            });
            return true;
        }
        if self
            .handles
            .iter()
            .any(|(_, handle)| handle.contains(&position))
        {
            return false;
        }
        // 角/边 resize 把手热区内不响应线段命中（线端点常落在框角附近，压角不能变成改端点）。
        if entity.read(cx).hits_resize_handle(position) {
            return false;
        }
        let Some(strip) = &self.strip else {
            return false;
        };
        if !strip.contains(&position) || !strip.is_hovered_at(position, window) {
            return false;
        }
        let Some(id) = self.closest_wire(position) else {
            return false;
        };
        if self.wire_tool {
            if let Some(wire) = self
                .wires
                .iter()
                .find(|wire| wire.id == id && self.is_frame_link(wire))
            {
                let wire_id = wire.id.clone();
                entity.update(cx, |app, cx| {
                    app.select_frame_link_in_memory(&wire_id, cx);
                });
                return true;
            }
            let app = entity.read(cx);
            let Some(page) = app.paper_page_bounds() else {
                return false;
            };
            let mut cards = Vec::new();
            app.reserve_margin_cards(page, &mut cards);
            if cards.iter().any(|card| card.contains(&position)) {
                return false;
            }
        }
        entity.update(cx, |app, cx| {
            if self.wire_tool {
                app.start_redirect(id, event.position, window, cx);
            } else {
                app.start_split(event, Some(id), window, cx);
            }
        });
        true
    }
}
