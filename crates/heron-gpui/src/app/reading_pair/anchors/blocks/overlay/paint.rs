use super::*;

impl Overlay {
    pub(in crate::app::reading_pair::anchors) fn paint(
        mut self,
        entity: Entity<HeronApp>,
        badges: &parameters::Badges,
        window: &mut Window,
        cx: &mut gpui::App,
    ) {
        let mut painted_frames: Vec<(FrameKey, Bounds<Pixels>)> = Vec::new();
        for (index, port) in self.ports.iter().enumerate() {
            if !port.endpoint.paper {
                let key = self.key(index);
                if painted_frames
                    .iter()
                    .any(|(frame, bounds)| frame == &key.frame && bounds == &port.bounds)
                {
                    continue;
                }
                painted_frames.push((key.frame, port.bounds));
                let tone = self.emphasis(index);
                let frame = tone.reading_frame(port.bounds, port.color);
                window.paint_quad(frame);
            }
        }
        if let Some((range, mut layer)) = self.prepared.take() {
            self.paint_wires(0..range.start, entity.read(cx), window, cx);
            layer.paint(window, cx);
            #[cfg(debug_assertions)]
            WireLayer::record_paints(entity.read(cx), cx);
            self.paint_wires(range.end..self.wires.len(), entity.read(cx), window, cx);
        } else {
            self.paint_wires(0..self.wires.len(), entity.read(cx), window, cx);
        }
        HeronApp::paint_destinations(&entity, std::mem::take(&mut self.destinations), window, cx);
        // 本帧几何快照：测试贴点用，也是断线回缩唯一的「线离场前」来源。
        if let Some(pair) = &entity.read(cx).reading_pair {
            let mut routes = pair.anchors.blocks.painted_routes.borrow_mut();
            let mut tones = pair.anchors.blocks.painted_tones.borrow_mut();
            let mut port_hits = pair.anchors.blocks.painted_port_hits.borrow_mut();
            routes.clear();
            tones.clear();
            port_hits.clear();
            #[cfg(test)]
            pair.anchors.blocks.painted_readonly_end.set(None);
            port_hits.extend(self.port_hit_areas.iter().copied());
            for wire in &self.wires {
                routes.insert(wire.id.clone(), self.route(wire));
                tones.insert(wire.id.clone(), self.ports[wire.paper].color);
            }
        }
        if let Some(path) = self
            .review
            .as_ref()
            .and_then(|route| route.build(1.75, true))
        {
            window.paint_path(path, rgb(ACCENT));
        }
        self.paint_retract(entity.read(cx), window, cx);
        let (snap, paper_box_active) = {
            let app = entity.read(cx);
            if self.offer_sides {
                self.side_obstacles.extend(badges.label_bounds());
            }
            if let Some(pair) = &app.reading_pair {
                let selected = self
                    .ports
                    .iter()
                    .find(|port| port.endpoint.paper && port.active && port.enabled)
                    .filter(|port| (port.center.y - port.bounds.top()).abs() < px(12.))
                    .map(|port| port.center);
                if pair.anchors.blocks.selected_port.replace(selected) != selected
                    && pair.anchors.adjustment.is_none()
                {
                    window.request_animation_frame();
                }
            }
            let snap = if app.wire_drag().is_some() {
                self.preview(app, window)
            } else {
                self.hover_target(window, app.replacing_wire().is_some())
            };
            (snap, app.paper_box_active())
        };
        let target = snap
            .as_ref()
            .filter(|snap| snap.refused.is_none())
            .map(|snap| snap.target);
        let bubble = self.feedback(entity.read(cx), snap, badges, window, cx);
        if let Some(bubble) = bubble {
            bubble.paint(window, cx);
        }
        let (code_resizing, selected_custom) = {
            let app = entity.read(cx);
            self.paint_resize_handles(app, window);
            (
                app.code_resizing(),
                app.reading_pair
                    .as_ref()
                    .and_then(|pair| pair.anchors.blocks.selected_custom_port.as_ref())
                    .map(|selected| selected.key.clone()),
            )
        };
        if code_resizing {
            window.set_window_cursor_style(CursorStyle::ResizeRow);
        }
        let mut labels = self.counts.iter().peekable();
        let mut handles = self.handles.iter().peekable();
        let hovered = self.nearest_hovered_port(window);
        for (index, port) in self.ports.iter().enumerate() {
            let handle = handles.next_if(|(i, _)| *i == index);
            if !port.enabled {
                self.paint_readonly_end(index, entity.read(cx), window);
                continue;
            }
            if handle.is_none() && !self.passive_ports {
                continue;
            }
            let key = self.key(index);
            let selected = selected_custom.as_ref() == Some(&key);
            let focused = selected
                || Some(index) == target
                || (target.is_none() && hovered == Some(index) && !paper_box_active);
            let radius = px(ports::PORT_RADIUS);
            let offset = point(radius, radius);
            let circle = Bounds::from_corners(port.center - offset, port.center + offset);
            if let Some((_, hitbox)) = handle {
                window.set_cursor_style(CursorStyle::Crosshair, hitbox);
            }
            let label = labels.next_if(|label| label.index == index);
            // 三态图标只挂在拖拽落点那一个端口上：+ 可新建、− 可断开、拒绝态端口变灰。
            let glyph = snap
                .as_ref()
                .filter(|snap| snap.target == index)
                .map_or(feedback::Glyph::None, |snap| snap.glyph);
            let tone = if glyph == feedback::Glyph::Refuse {
                MUTED
            } else {
                port.color
            };
            if focused {
                let halo = px(ports::PORT_RADIUS + 3.);
                let halo_offset = point(halo, halo);
                window.paint_quad(
                    fill(
                        Bounds::from_corners(port.center - halo_offset, port.center + halo_offset),
                        rgba(0),
                    )
                    .border_color(rgb(tone))
                    .border_widths(px(1.25))
                    .corner_radii(halo),
                );
            }
            let solid = port.active || focused || glyph != feedback::Glyph::None;
            let (inside, outline) = if solid { (tone, PANEL) } else { (PANEL, tone) };
            if solid {
                window.paint_quad(
                    fill(circle, rgb(inside))
                        .border_color(rgb(outline))
                        .border_widths(px(1.25))
                        .corner_radii(radius),
                );
            } else {
                window.paint_quad(
                    fill(circle, rgb(inside))
                        .border_color(rgba((outline << 8) | 0x99))
                        .border_widths(px(1.))
                        .corner_radii(radius),
                );
            }
            if matches!(glyph, feedback::Glyph::Plus | feedback::Glyph::Minus) {
                let ink = rgb(PANEL);
                let thickness = px(1.6);
                let arm = px(3.4);
                window.paint_quad(fill(
                    Bounds::from_corners(
                        point(port.center.x - arm, port.center.y - thickness * 0.5),
                        point(port.center.x + arm, port.center.y + thickness * 0.5),
                    ),
                    ink,
                ));
                if glyph == feedback::Glyph::Plus {
                    window.paint_quad(fill(
                        Bounds::from_corners(
                            point(port.center.x - thickness * 0.5, port.center.y - arm),
                            point(port.center.x + thickness * 0.5, port.center.y + arm),
                        ),
                        ink,
                    ));
                }
            }
            if let Some(label) = label {
                label.paint(port, focused, window, cx);
            }
        }
        self.paint_bundles(&entity, window, cx);
        self.paint_alternative(window);
        if self.bundling
            || !self.handles.is_empty()
            || self.strip.is_some()
            || !self.targets.is_empty()
            || !self.resize_handles.is_empty()
            || !self.resize_bands.is_empty()
            || entity.read(cx).code_resizing()
            || entity.read(cx).wire_drag().is_some()
        {
            self.capture(entity, window);
        }
    }

    pub(in crate::app::reading_pair::anchors) fn prepare_leads(
        &mut self,
        view: Bounds<Pixels>,
        window: &mut Window,
    ) {
        let leads = std::mem::take(&mut self.leads);
        let points = leads
            .into_iter()
            .filter_map(|lead| {
                let port = self.ports.get(lead.paper)?;
                Some((port.center, lead.label, lead.color, lead.hit))
            })
            .collect();
        self.destinations = HeronApp::prepare_destinations(points, view, window);
    }
}
