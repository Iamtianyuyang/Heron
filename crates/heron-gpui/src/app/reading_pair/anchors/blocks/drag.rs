use super::*;
use heron_domain::links::FramePort;
use ports::Endpoint;

mod port;
mod redirect;
mod sides;

enum Origin {
    Port(Box<port::Source>),
    Curve(Box<redirect::Redirect>),
}

/// 端口三态图标（design/s3-toggle-and-resize.md §一）：落点上会新建就画加号，
/// 会断线就画减号，被拒绝就把端口描成灰。
fn port_glyph(action: &port::DropAction<'_>) -> overlay::Glyph {
    match action {
        port::DropAction::Connect => overlay::Glyph::Plus,
        port::DropAction::Disconnect(_) => overlay::Glyph::Minus,
        port::DropAction::Blocked(_) => overlay::Glyph::Refuse,
    }
}

pub(super) struct WireDrag {
    origin: Origin,
    start: Point<Pixels>,
    position: Point<Pixels>,
    crossed_threshold: bool,
    port_hint: Option<&'static str>,
    _observers: [gpui::Subscription; 2],
}

impl WireDrag {
    pub(super) fn hint(&self) -> &'static str {
        if let Some(hint) = self.port_hint {
            return hint;
        }
        match &self.origin {
            Origin::Port(source) if source.side.is_some() && !self.crossed_threshold => {
                "松开换边 · 拖动连线 · Esc 取消"
            }
            Origin::Port(source) if source.key.port.is_some() && !self.crossed_threshold => {
                "拖动定位连线点 · 拖到另一侧连线 · Esc 取消"
            }
            Origin::Port(source) if source.endpoint.paper => "拖到代码块或另一个框 · Esc 取消",
            Origin::Port(_) => "拖到左侧论文块 · Esc 取消",
            Origin::Curve(redirect) => redirect.hint(),
        }
    }

    pub(super) fn redirecting(&self) -> Option<&str> {
        match &self.origin {
            Origin::Curve(redirect) if redirect.dragging() => Some(redirect.id()),
            _ => None,
        }
    }

    fn moved(&self, position: Point<Pixels>) -> bool {
        (position.x - self.start.x)
            .abs()
            .max((position.y - self.start.y).abs())
            >= px(4.)
    }
}

impl ReadingPair {
    pub(in crate::app) fn cancel_wire_drag(&mut self) {
        self.anchors.blocks.drag = None;
    }
}

impl HeronApp {
    pub(super) fn wire_drag(&self) -> Option<&WireDrag> {
        self.reading_pair.as_ref()?.anchors.blocks.drag.as_ref()
    }

    fn start_wire_drag(
        &mut self,
        origin: Origin,
        start: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.paper_box_active()
            || self.pair_menu_open()
            || self.research_copy_open()
            || self.editing_paper_note()
            || self.editor.as_ref().is_none_or(EditorDocument::dirty)
        {
            return;
        }
        let Some(pair) = &mut self.reading_pair else {
            return;
        };
        let observers = [
            cx.observe_window_activation(window, |app, window, cx| {
                if !window.is_window_active() {
                    app.cancel_paper_box(cx);
                }
            }),
            cx.observe_window_bounds(window, |app, _, cx| {
                app.cancel_paper_box(cx);
            }),
        ];
        pair.anchors.blocks.drag = Some(WireDrag {
            origin,
            start,
            position: start,
            crossed_threshold: false,
            port_hint: None,
            _observers: observers,
        });
        self.status.clear_paper_cancellation();
        window.focus(&self.root_focus, cx);
        cx.notify();
    }
}

impl Overlay {
    pub(super) fn custom_move_preview(
        &self,
        drag: &WireDrag,
    ) -> Option<(ports::PortKey, Point<Pixels>)> {
        let Origin::Port(source) = &drag.origin else {
            return None;
        };
        if !drag.moved(drag.position) {
            return None;
        }
        let index = self.find_port(&source.key)?;
        let bounds = self.ports[index].bounds;
        if !bounds
            .dilate(ports::port_move_band())
            .contains(&drag.position)
        {
            return None;
        }
        let (side, offset_milli) = ports::snap_frame_port(bounds, drag.position)?;
        let center = ports::custom_port_center(
            bounds,
            &FramePort {
                id: source.key.port.clone().unwrap_or_default(),
                side,
                offset_milli,
            },
        );
        Some((source.key.clone(), center))
    }

    pub(super) fn pending_connect_target(
        &self,
        position: Point<Pixels>,
        paper: bool,
    ) -> Option<ports::CustomPortSelection> {
        let index =
            ports::wire_drop_keyed(&self.ports, &self.keys, position, paper).or_else(|| {
                self.ports
                    .iter()
                    .enumerate()
                    .filter(|(index, port)| {
                        port.enabled
                            && port.endpoint.paper == paper
                            && self.key(*index).automatic()
                            && port.bounds.contains(&position)
                    })
                    .min_by(|(_, left), (_, right)| {
                        let left_area =
                            f32::from(left.bounds.size.width) * f32::from(left.bounds.size.height);
                        let right_area = f32::from(right.bounds.size.width)
                            * f32::from(right.bounds.size.height);
                        left_area.total_cmp(&right_area)
                    })
                    .map(|(index, _)| index)
            })?;
        self.port_selection(index)
    }

    fn target(&self, drag: &WireDrag, position: Point<Pixels>) -> Option<(usize, usize)> {
        let Origin::Port(source) = &drag.origin else {
            return None;
        };
        let endpoint = &source.endpoint;
        if !drag.moved(position) {
            return None;
        }
        let source = self.find_port(&source.key)?;
        if endpoint.paper {
            let target =
                ports::wire_drop_keyed(&self.ports, &self.keys, position, false).or_else(|| {
                    ports::wire_drop_excluding(
                        &self.ports,
                        &self.keys,
                        position,
                        true,
                        &endpoint.id,
                    )
                })?;
            return Some((source, target));
        }
        let target = ports::wire_drop_keyed(&self.ports, &self.keys, position, true)?;
        Some((target, source))
    }

    #[allow(dead_code)]
    pub(super) fn connected(&self, (paper, code): (usize, usize)) -> bool {
        let keys = (self.key(paper), self.key(code));
        let frame_pair = self.ports[paper].endpoint.paper && self.ports[code].endpoint.paper;
        self.wires.iter().any(|wire| {
            let existing = self.key_pair(wire);
            existing == keys || (frame_pair && existing == (keys.1.clone(), keys.0.clone()))
        })
    }

    pub(super) fn preview(&self, app: &HeronApp, window: &mut Window) -> Option<overlay::Snap> {
        let drag = app.wire_drag()?;
        window.set_window_cursor_style(gpui::CursorStyle::Crosshair);
        let endpoint = match &drag.origin {
            Origin::Curve(redirect) => {
                return self.preview_redirect(app, redirect, drag.position, window)
            }
            Origin::Port(source) => &source.endpoint,
        };
        let Origin::Port(source_info) = &drag.origin else {
            unreachable!()
        };
        let source = self.find_port(&source_info.key)?;
        if !drag.moved(drag.position) {
            return None;
        }
        if let Some((paper, code)) = self.target(drag, drag.position) {
            let action = self.port_action(app, (paper, code));
            let glyph = port_glyph(&action);
            return Some(overlay::Snap {
                target: if endpoint.paper { code } else { paper },
                paper,
                code,
                color: self.ports[paper].color,
                verb: action.verb(),
                refused: action.refusal(),
                glyph,
            });
        }
        if self.ports[source]
            .bounds
            .dilate(ports::port_move_band())
            .contains(&drag.position)
        {
            if let Some((side, offset)) =
                ports::snap_frame_port(self.ports[source].bounds, drag.position)
            {
                let center = ports::custom_port_center(
                    self.ports[source].bounds,
                    &heron_domain::links::FramePort {
                        id: source_info
                            .key
                            .port
                            .clone()
                            .unwrap_or_else(|| "preview".into()),
                        side,
                        offset_milli: offset,
                    },
                );
                let radius = px(ports::PORT_RADIUS);
                let dot = Bounds::from_corners(
                    center - point(radius, radius),
                    center + point(radius, radius),
                );
                window.paint_quad(
                    fill(dot, rgb(self.ports[source].color))
                        .border_color(rgb(PANEL))
                        .border_widths(px(1.5))
                        .corner_radii(radius),
                );
                return None;
            }
        }
        if let Some(path) = self.free_route(app, source, drag.position).build(2., false) {
            window.paint_path(path, rgb(self.ports[source].color));
        }
        None
    }

    pub(super) fn capture(self, entity: Entity<HeronApp>, window: &mut Window) {
        let overlay = std::rc::Rc::new(self);
        if overlay.bundling {
            overlay.capture_bundles(entity.clone(), window);
        }
        let scrolling = entity.clone();
        window.on_mouse_event(move |_: &gpui::ScrollEvent, phase, _window, cx| {
            let resizing = scrolling.read(cx).code_resizing();
            if phase.capture() && (scrolling.read(cx).wire_drag().is_some() || resizing) {
                scrolling.update(cx, |app, cx| {
                    app.cancel_paper_box(cx);
                });
            }
        });
        let exiting = entity.clone();
        window.on_mouse_event(move |event: &gpui::MouseExitEvent, phase, _window, cx| {
            let resizing = exiting.read(cx).code_resizing();
            if phase.capture()
                && event.pressed_button.is_none()
                && (exiting.read(cx).wire_drag().is_some() || resizing)
            {
                exiting.update(cx, |app, cx| app.cancel_paper_box(cx));
            }
        });
        let starting = entity.clone();
        let hitboxes = overlay.clone();
        window.on_mouse_event(move |event: &gpui::MouseDownEvent, phase, window, cx| {
            if !phase.bubble() || !matches!(event.button, MouseButton::Left | MouseButton::Right) {
                return;
            }
            if event.button == MouseButton::Left {
                let pending = starting.read(cx).pending_port_connect().cloned();
                if let Some(source) = pending {
                    if let Some(target) =
                        hitboxes.pending_connect_target(event.position, !source.endpoint.paper)
                    {
                        starting.update(cx, |app, cx| {
                            cx.stop_propagation();
                            app.finish_custom_port_connect(&source, &target, cx);
                        });
                        return;
                    }
                }
                let rewire = starting.read(cx).frame_rewire_pending();
                if let Some((id, end)) = rewire {
                    let target = hitboxes.pending_connect_target(event.position, true);
                    starting.update(cx, |app, cx| {
                        cx.stop_propagation();
                        app.clear_frame_rewire_pending();
                        if let Some(target) = target {
                            app.rewire_frame_link_action(
                                &id,
                                end,
                                &target.endpoint,
                                target.key.port.clone(),
                                cx,
                            );
                        } else {
                            app.status = Status {
                                tone: Tone::PaperCancelled,
                                message: "已取消改接".into(),
                            };
                            cx.notify();
                        }
                    });
                    return;
                }
            }
            let alternative = hitboxes.alternative_at(event.position, window);
            let primary = hitboxes
                .handles
                .iter()
                .filter(|(_, hitbox)| {
                    hitbox.contains(&event.position) && hitbox.is_hovered_at(event.position, window)
                })
                .min_by(|(left_index, _), (right_index, _)| {
                    let distance = |index: usize| {
                        let center = hitboxes.ports[index].center;
                        (center.x - event.position.x).abs() + (center.y - event.position.y).abs()
                    };
                    let custom = |index: usize| hitboxes.key(index).port.is_some();
                    f32::from(distance(*left_index))
                        .total_cmp(&f32::from(distance(*right_index)))
                        .then_with(|| custom(*right_index).cmp(&custom(*left_index)))
                })
                .map(|(index, _)| (*index, None));
            if event.button == MouseButton::Left && alternative.is_none() && primary.is_none() {
                if let Some(handle) = hitboxes.resize_handle_at(event.position, window) {
                    let endpoint_id = handle.endpoint_id.clone();
                    let anchor = handle.anchor.clone();
                    let edge = handle.edge;
                    let bounds = handle.bounds;
                    starting.update(cx, |app, cx| {
                        cx.stop_propagation();
                        app.start_code_resize(&endpoint_id, &anchor, edge, bounds, window, cx);
                    });
                    return;
                }
            }
            if event.button == MouseButton::Left
                && alternative.is_none()
                && hitboxes.select_or_replace(&starting, event, window, cx)
            {
                cx.stop_propagation();
                return;
            }
            let Some((index, side)) =
                primary.or_else(|| alternative.map(|(index, side)| (index, Some(side))))
            else {
                if event.button == MouseButton::Right {
                    if let Some(id) = hitboxes.closest_wire(event.position).map(str::to_owned) {
                        window.prevent_default();
                        starting.update(cx, |app, cx| {
                            cx.stop_propagation();
                            app.show_wire_actions(&id, event.position, cx);
                        });
                    }
                }
                return;
            };
            starting.update(cx, |app, cx| {
                let endpoint = &hitboxes.ports[index].endpoint;
                let key = hitboxes.key(index);
                if event.button == MouseButton::Right {
                    if key.port.is_some() {
                        let selection = hitboxes
                            .port_selection(index)
                            .expect("enabled port has an identity");
                        app.show_custom_port_actions(&selection, event.position, true, cx);
                    } else {
                        app.activate_block_port(
                            &endpoint.id,
                            endpoint.paper,
                            event.position,
                            true,
                            cx,
                        );
                    }
                    cx.stop_propagation();
                    return;
                }
                let on_dot = primary.is_some_and(|(index, _)| {
                    let center = hitboxes.ports[index].center;
                    let delta = event.position - center;
                    delta.x.abs() <= px(8.) && delta.y.abs() <= px(8.)
                });
                if endpoint.paper
                    && !on_dot
                    && app
                        .reading_pair
                        .as_ref()
                        .and_then(|pair| pair.anchors.layout.get())
                        .is_some_and(|layout| app.hits_adjustment(layout, event.position))
                {
                    return;
                }
                let side = key.port.is_none().then_some(side).flatten();
                let Some(source) = port::Source::capture(app, key, endpoint, side) else {
                    return;
                };
                app.start_wire_drag(Origin::Port(Box::new(source)), event.position, window, cx);
                cx.stop_propagation();
            });
        });
        let moving = entity.clone();
        let previous = overlay.hovered_port(window);
        let alternative = overlay.hovered_alternative(window);
        let preview = overlay.clone();
        window.on_mouse_event(move |event: &gpui::MouseMoveEvent, phase, window, cx| {
            if phase.capture()
                && (moving.read(cx).replacing_wire().is_some()
                    || previous != preview.hovered_port(window)
                    || alternative != preview.hovered_alternative(window)
                    || preview.resize_hovered != preview.resize_hover_at(event.position))
            {
                moving.update(cx, |_, cx| cx.notify());
            }
            if phase.capture() && moving.read(cx).code_resizing() {
                moving.update(cx, |app, cx| {
                    if event.pressed_button != Some(MouseButton::Left) {
                        app.cancel_paper_box(cx);
                    } else {
                        app.update_code_resize(event.position, cx);
                    }
                });
                cx.stop_propagation();
                return;
            }
            if phase.capture() && moving.read(cx).wire_drag().is_some() {
                moving.update(cx, |app, cx| {
                    let port_hint = app
                        .wire_drag()
                        .and_then(|drag| preview.target(drag, event.position))
                        .map(|pair| preview.port_action(app, pair).hint())
                        .or_else(|| preview.port_move_hint(app, event.position));
                    if event.pressed_button != Some(MouseButton::Left) {
                        app.cancel_paper_box(cx);
                    } else if let Some(drag) = app
                        .reading_pair
                        .as_mut()
                        .and_then(|pair| pair.anchors.blocks.drag.as_mut())
                    {
                        drag.position = event.position;
                        let moved = drag.moved(event.position);
                        drag.crossed_threshold |= moved;
                        if let Origin::Curve(redirect) = &mut drag.origin {
                            if moved || redirect.dragging() {
                                redirect.update(&preview, event.position, window);
                            }
                        } else {
                            drag.port_hint = port_hint;
                        }
                        cx.notify();
                    }
                });
                cx.stop_propagation();
            }
        });
        window.on_mouse_event(move |event: &gpui::MouseUpEvent, phase, window, cx| {
            if phase.capture()
                && entity
                    .read(cx)
                    .reading_pair
                    .as_ref()
                    .is_some_and(|pair| pair.anchors.blocks.refusal.is_some())
            {
                entity.update(cx, |app, cx| {
                    if let Some(pair) = &mut app.reading_pair {
                        pair.anchors.blocks.refusal = None;
                    }
                    cx.notify();
                });
            }
            if phase.capture() && entity.read(cx).code_resizing() {
                entity.update(cx, |app, cx| {
                    if event.button == MouseButton::Left {
                        app.finish_code_resize(event.position, window, cx);
                    } else {
                        app.cancel_paper_box(cx);
                    }
                });
                cx.stop_propagation();
                return;
            }
            if phase.capture() && entity.read(cx).wire_drag().is_some() {
                entity.update(cx, |app, cx| {
                    let Some(drag) = app
                        .reading_pair
                        .as_mut()
                        .and_then(|pair| pair.anchors.blocks.drag.take())
                    else {
                        return;
                    };
                    cx.notify();
                    if event.button != MouseButton::Left {
                        return;
                    }
                    if let Origin::Curve(redirect) = &drag.origin {
                        redirect.finish(
                            app,
                            &overlay,
                            event.position,
                            drag.moved(event.position),
                            window,
                            cx,
                        );
                        return;
                    }
                    overlay.finish_port_drag(app, &drag, event.position, window, cx);
                });
                cx.stop_propagation();
            }
        });
    }
}

#[cfg(test)]
mod glyph_tests {
    use super::*;

    /// 端口三态图标（design/s3-toggle-and-resize.md §一）：新建画 +、断开画 −、
    /// 被拒绝（含注释的跨区 Link）端口描灰。三种态各自对应一个真实的 DropAction。
    #[test]
    fn port_glyph_maps_three_states_to_plus_minus_and_refuse() {
        assert_eq!(port_glyph(&port::DropAction::Connect), overlay::Glyph::Plus);
        assert_eq!(
            port_glyph(&port::DropAction::Disconnect("lnk_1")),
            overlay::Glyph::Minus
        );
        assert_eq!(
            port_glyph(&port::DropAction::Blocked(WIRE_CONTENT_REFUSAL)),
            overlay::Glyph::Refuse
        );
        // 拒绝态的理由就是设计里那句，而不是「已有关联」。
        assert_eq!(WIRE_CONTENT_REFUSAL, "含注释 · 先清除再断开");
    }
}
