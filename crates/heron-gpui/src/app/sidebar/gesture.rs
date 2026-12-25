use super::*;

pub(super) struct Press {
    pub(super) edge: Edge,
    pub(super) preview: Option<u16>,
    start: Point<Pixels>,
    initial: Pixels,
    limits: (Pixels, Pixels),
    viewport: Size<Pixels>,
    reset: bool,
    _observers: [gpui::Subscription; 2],
}

impl Press {
    fn target(&self, position: Point<Pixels>) -> Option<u16> {
        let delta = match self.edge {
            Edge::Width => position.x - self.start.x,
            Edge::Regions => self.start.y - position.y,
        };
        if self.preview.is_none() && delta.abs() < px(4.) {
            return None;
        }
        Some(f32::from((self.initial + delta).clamp(self.limits.0, self.limits.1)).round() as u16)
    }
}

impl HeronApp {
    fn set_sidebar_size(&mut self, edge: Edge, value: Option<u16>, cx: &mut Context<Self>) {
        let Some(session) = &self.session else { return };
        self.save_sidebar(edge.change(session.sidebar_layout(), value), cx);
    }

    pub(super) fn adjust_sidebar(
        &mut self,
        edge: Edge,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let modifiers = event.keystroke.modifiers;
        if modifiers.control || modifiers.alt || modifiers.platform {
            return;
        }
        let step = px(if modifiers.shift { 40. } else { 12. });
        let delta = match (edge, event.keystroke.key.as_str()) {
            (Edge::Width, "right") | (Edge::Regions, "up") => step,
            (Edge::Width, "left") | (Edge::Regions, "down") => -step,
            (_, "enter") => {
                if !event.is_held {
                    self.set_sidebar_size(edge, None, cx);
                }
                cx.stop_propagation();
                return;
            }
            _ => return,
        };
        let view = window.viewport_size();
        let (min, max) = edge.limits(self, view);
        let current = edge.current(self, view);
        let target = (current + delta).clamp(min, max);
        if target != current {
            self.set_sidebar_size(edge, Some(f32::from(target).round() as u16), cx);
        }
        cx.stop_propagation();
    }

    pub(super) fn start_sidebar_drag(
        &mut self,
        edge: Edge,
        event: &gpui::MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.sidebar.press.is_some() || self.research_copy_open() || self.pair_menu_open() {
            return;
        }
        let viewport = window.viewport_size();
        self.sidebar.press = Some(Press {
            edge,
            preview: None,
            start: event.position,
            initial: edge.current(self, viewport),
            limits: edge.limits(self, viewport),
            viewport,
            reset: event.click_count == 2,
            _observers: [
                cx.observe_window_activation(window, |app, window, cx| {
                    if !window.is_window_active() {
                        app.cancel_sidebar_drag(cx);
                    }
                }),
                cx.observe_window_bounds(window, |app, _, cx| app.cancel_sidebar_drag(cx)),
            ],
        });
        window.prevent_default();
        cx.stop_propagation();
        cx.notify();
    }

    fn cancel_sidebar_drag(&mut self, cx: &mut Context<Self>) {
        if self.sidebar.press.take().is_some() {
            cx.notify();
        }
    }

    pub(in crate::app) fn on_sidebar_drag_key(
        &mut self,
        event: &gpui::KeyDownEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.sidebar.press.is_some() {
            if event.keystroke.key == "escape" {
                self.cancel_sidebar_drag(cx);
            }
            if event.keystroke.key != "f11" {
                cx.stop_propagation();
            }
        }
    }

    fn finish_sidebar_drag(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(press) = self.sidebar.press.take() else {
            return;
        };
        cx.notify();
        if press.viewport != window.viewport_size() {
            return;
        }
        if let Some(value) = press.target(position) {
            if f32::from(press.initial).round() as u16 != value {
                self.set_sidebar_size(press.edge, Some(value), cx);
            }
        } else if (position.x - press.start.x).abs() >= px(4.)
            || (position.y - press.start.y).abs() >= px(4.)
        {
            return;
        } else if press.reset {
            self.set_sidebar_size(press.edge, None, cx);
        } else {
            window.focus(self.sidebar.focus(press.edge), cx);
        }
    }

    pub(in crate::app) fn sidebar_capture(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let entity = cx.entity();
        let measured = self.sidebar.size.clone();
        gpui::canvas(
            move |bounds, _, _| measured.set(bounds.size),
            move |_, _, window, cx| {
                if let Some(press) = &entity.read(cx).sidebar.press {
                    window.set_window_cursor_style(match press.edge {
                        Edge::Width => gpui::CursorStyle::ResizeColumn,
                        Edge::Regions => gpui::CursorStyle::ResizeRow,
                    });
                }
                let scrolling = entity.clone();
                window.on_mouse_event(move |_: &gpui::ScrollEvent, phase, _, cx| {
                    if phase.capture() && scrolling.read(cx).sidebar.press.is_some() {
                        cx.stop_propagation();
                    }
                });
                let moving = entity.clone();
                window.on_mouse_event(move |event: &gpui::MouseMoveEvent, phase, window, cx| {
                    if phase.capture() && moving.read(cx).sidebar.press.is_some() {
                        moving.update(cx, |app, cx| {
                            let Some(press) = &mut app.sidebar.press else {
                                return;
                            };
                            if event.pressed_button.is_none()
                                || press.viewport != window.viewport_size()
                            {
                                app.cancel_sidebar_drag(cx);
                            } else if event.pressed_button == Some(MouseButton::Left) {
                                let preview = press.target(event.position);
                                if preview != press.preview {
                                    press.preview = preview;
                                    cx.notify();
                                }
                            }
                        });
                        cx.stop_propagation();
                    }
                });
                let exiting = entity.clone();
                window.on_mouse_event(move |event: &gpui::MouseExitEvent, phase, _, cx| {
                    if phase.capture()
                        && event.pressed_button.is_none()
                        && exiting.read(cx).sidebar.press.is_some()
                    {
                        exiting.update(cx, |app, cx| app.cancel_sidebar_drag(cx));
                    }
                });
                window.on_mouse_event(move |event: &gpui::MouseUpEvent, phase, window, cx| {
                    if phase.capture() && entity.read(cx).sidebar.press.is_some() {
                        if event.button == MouseButton::Left {
                            entity.update(cx, |app, cx| {
                                app.finish_sidebar_drag(event.position, window, cx)
                            });
                        }
                        cx.stop_propagation();
                    }
                });
            },
        )
        .absolute()
        .size_full()
    }
}
