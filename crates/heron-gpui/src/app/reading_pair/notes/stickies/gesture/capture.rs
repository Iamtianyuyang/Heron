use super::*;

impl HeronApp {
    pub(in crate::app::reading_pair) fn sticky_capture(
        &self,
        left: Pixels,
        width: impl Into<gpui::Length> + Clone,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let layout = cx.entity();
        let entity = layout.clone();
        gpui::canvas(
            move |_, _, cx| {
                let app = layout.read(cx);
                app.stickies.ready.borrow_mut().take();
                app.begin_sticky_layout();
            },
            move |bounds, _, window, cx| {
                let start = entity.clone();
                window.on_mouse_event(move |event: &gpui::MouseDownEvent, phase, window, cx| {
                    if !phase.capture()
                        || event.button != MouseButton::Left
                        || !bounds.contains(&event.position)
                    {
                        return;
                    }
                    let Some(version) = start.read(cx).stickies.armed.clone() else {
                        return;
                    };
                    start.update(cx, |app, cx| {
                        window.prevent_default();
                        cx.stop_propagation();
                        if let Some(anchor) = app.sticky_hit(event.position, &version, window, cx) {
                            app.start_sticky(
                                version,
                                None,
                                anchor,
                                false,
                                event.position,
                                window,
                                cx,
                            );
                        } else {
                            app.cancel_sticky(cx);
                            app.sticky_error("请先保存源码，或避开控件在已加载的页面上贴签", cx);
                        }
                    });
                });
                if !entity.read(cx).sticky_layout_needed() {
                    return;
                }
                let moving = entity.clone();
                window.on_mouse_event(move |event: &gpui::MouseMoveEvent, phase, _, cx| {
                    if !phase.capture() || !moving.read(cx).sticky_pressed() {
                        return;
                    }
                    moving.update(cx, |app, cx| {
                        if event.pressed_button != Some(MouseButton::Left) {
                            app.cancel_sticky(cx);
                        } else if let Some(press) = &mut app.stickies.press {
                            press.pointer = event.position;
                            press.dragging = press.dragging || press.moved(event.position);
                            if press.dragging && press.grip {
                                cx.notify();
                            }
                        }
                    });
                    cx.stop_propagation();
                });
                let exiting = entity.clone();
                window.on_mouse_event(move |event: &gpui::MouseExitEvent, phase, _, cx| {
                    if phase.capture()
                        && event.pressed_button.is_none()
                        && exiting.read(cx).sticky_pressed()
                    {
                        exiting.update(cx, |app, cx| app.cancel_sticky(cx));
                    }
                });
                let scrolling = entity.clone();
                window.on_mouse_event(move |_: &gpui::ScrollEvent, phase, _, cx| {
                    if phase.capture() && scrolling.read(cx).sticky_pressed() {
                        scrolling.update(cx, |app, cx| app.cancel_sticky(cx));
                        cx.stop_propagation();
                    }
                });
                window.on_mouse_event(move |event: &gpui::MouseUpEvent, phase, window, cx| {
                    if !phase.capture() || !entity.read(cx).sticky_pressed() {
                        return;
                    }
                    entity.update(cx, |app, cx| {
                        if event.button == MouseButton::Left && bounds.contains(&event.position) {
                            app.release_sticky(event.position, window, cx);
                        } else {
                            app.cancel_sticky(cx);
                        }
                    });
                    cx.stop_propagation();
                });
            },
        )
        .absolute()
        .top(px(0.))
        .left(left)
        .w(width)
        .h_full()
    }
}
