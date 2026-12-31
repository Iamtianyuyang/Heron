use super::*;

const SLOP: f32 = 4.;

pub(super) struct Press {
    start: Point<Pixels>,
    grab_offset: Pixels,
    wire: Option<String>,
    reset: bool,
    /// Base gap when the strip grip started this press; `None` for the seam.
    pub(super) gap: Option<Pixels>,
    pub(super) gap_preview: Option<Pixels>,
    pub(super) pane_width: Pixels,
    pub(super) page_offset: Point<Pixels>,
    pub(super) guide: Option<Pixels>,
    pub(super) preview: Option<f32>,
    timer: Option<gpui::Task<()>>,
    _observers: [gpui::Subscription; 2],
}

impl Press {
    fn dragged(&self, position: Point<Pixels>) -> bool {
        self.guide.is_some() || (position.x - self.start.x).abs() >= px(SLOP)
    }

    fn moved(&self, position: Point<Pixels>) -> bool {
        f32::from(position.x - self.start.x).hypot(f32::from(position.y - self.start.y)) >= SLOP
    }

    pub(super) fn hint_top(&self) -> Pixels {
        use crate::app::design::tokens;
        (self.start.y - px(tokens::TOPBAR_HEIGHT + tokens::BAR + 38.)).max(px(6.))
    }
}

impl HeronApp {
    pub(super) fn pressing_split(&self) -> bool {
        self.reading_pair
            .as_ref()
            .is_some_and(|pair| pair.split.press.is_some())
    }

    pub(in crate::app::reading_pair) fn start_split(
        &mut self,
        event: &gpui::MouseDownEvent,
        wire: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.paper_box_active()
            || self.pair_menu_open()
            || self.research_copy_open()
            || self.editing_paper_note()
            || self.editor_marked_range.is_some()
            || self.pressing_split()
        {
            return;
        }
        let (Some(pair), Some(session)) = (&mut self.reading_pair, &self.session) else {
            return;
        };
        let geometry = pair.split.geometry;
        let grab_offset =
            event.position.x - geometry.left - geometry.paper(session.split_layout().ratio);
        let pane_width = pair.split.paper_width;
        let page_offset = pair.anchors.scroll.offset();
        let observers = [
            cx.observe_window_activation(window, |app, window, cx| {
                if !window.is_window_active() {
                    app.cancel_split(cx);
                }
            }),
            cx.observe_window_bounds(window, |app, _, cx| app.cancel_split(cx)),
        ];
        pair.split.press = Some(Press {
            start: event.position,
            grab_offset,
            wire: wire.map(str::to_owned),
            reset: event.click_count == 2,
            gap: None,
            gap_preview: None,
            pane_width,
            page_offset,
            guide: None,
            preview: None,
            timer: None,
            _observers: observers,
        });
        self.status.clear_paper_cancellation();
        window.prevent_default();
        window.focus(&pair.split.focus, cx);
        cx.stop_propagation();
        cx.notify();
    }

    /// The strip grip reuses [`Self::start_split`] and then marks the press as
    /// a gap drag: the split ratio keeps its stored center, only the strip
    /// width changes.
    pub(super) fn start_gap_split(
        &mut self,
        event: &gpui::MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.start_split(event, None, window, cx);
        let Some(pair) = self.reading_pair.as_mut() else {
            return;
        };
        let base = pair.split.wire_gap;
        let Some(press) = pair.split.press.as_mut() else {
            return;
        };
        if press.start == event.position {
            press.gap = Some(base);
            press.gap_preview = None;
        }
    }

    fn move_split(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let ratio = self
            .session
            .as_ref()
            .map_or(0.5, |session| session.split_layout().ratio);
        let Some(pair) = &mut self.reading_pair else {
            return;
        };
        let Some(press) = &mut pair.split.press else {
            return;
        };
        if press.moved(position) {
            press.wire = None;
            press.reset = false;
        }
        if let Some(base) = press.gap {
            if press.moved(position) {
                // The strip grows by twice the pointer travel so both panes give
                // up the same width and the split center stays put.
                let preferred = base + (position.x - press.start.x) * 2.;
                press.gap_preview = Some(layout::manual_gap_for(
                    pair.split.geometry.width,
                    pair.split.geometry.paper(ratio),
                    preferred,
                    false,
                    None,
                ));
                cx.notify();
            }
            return;
        }
        let divider = position.x - press.grab_offset;
        if !press.dragged(position) || press.guide == Some(divider) {
            return;
        }
        press.guide = Some(divider);
        let target = pair.split.geometry.target(divider, 0.5);
        press.timer = target.collapsed.is_none().then(|| {
            let delay = cx.background_executor().timer(Duration::from_millis(280));
            cx.spawn(async move |this, cx| {
                delay.await;
                let _ = this.update(cx, |app, cx| {
                    if let Some(press) = app
                        .reading_pair
                        .as_mut()
                        .and_then(|pair| pair.split.press.as_mut())
                    {
                        if press.guide == Some(divider) {
                            press.preview = Some(target.ratio);
                            cx.notify();
                        }
                    }
                });
            })
        });
        cx.notify();
    }

    fn take_press(&mut self, cx: &mut Context<Self>) -> Option<(Geometry, Press)> {
        let pair = self.reading_pair.as_mut()?;
        let press = pair.split.press.take()?;
        if press.preview.is_some() || press.gap_preview.is_some() {
            pair.anchors.scroll.set_offset(press.page_offset);
            pair.split.paper_width = press.pane_width;
        }
        cx.notify();
        Some((pair.split.geometry, press))
    }

    pub(super) fn cancel_split(&mut self, cx: &mut Context<Self>) {
        self.take_press(cx);
    }

    fn finish_split(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((geometry, press)) = self.take_press(cx) else {
            return;
        };
        if let Some(base) = press.gap {
            let moved = press.moved(position);
            let next = moved.then(|| {
                let ratio = self
                    .session
                    .as_ref()
                    .map_or(0.5, |session| session.split_layout().ratio);
                layout::manual_gap_for(
                    geometry.width,
                    geometry.paper(ratio),
                    base + (position.x - press.start.x) * 2.,
                    false,
                    None,
                )
            });
            if let Some(pair) = self.reading_pair.as_mut() {
                if moved {
                    pair.split.gap_width = next;
                } else if press.reset {
                    pair.split.gap_width = None;
                }
                cx.notify();
            }
            return;
        }
        if press.dragged(position) {
            let Some(session) = &self.session else { return };
            self.save_split(
                geometry.target(position.x - press.grab_offset, session.split_layout().ratio),
                cx,
            );
        } else if !press.moved(position) {
            if let Some(id) = &press.wire {
                self.select_link(id, cx);
                window.focus(&self.root_focus, cx);
            } else if press.reset {
                self.save_split(SplitLayout::default(), cx);
            }
        }
    }

    pub(super) fn capture_split(entity: Entity<Self>, window: &mut Window) {
        let pressed = entity.clone();
        window.on_mouse_event(move |_: &gpui::MouseDownEvent, phase, _, cx| {
            if phase.capture() && pressed.read(cx).pressing_split() {
                cx.stop_propagation();
            }
        });
        let moving = entity.clone();
        window.on_mouse_event(move |event: &gpui::MouseMoveEvent, phase, _, cx| {
            if phase.capture() && moving.read(cx).pressing_split() {
                moving.update(cx, |app, cx| {
                    if event.pressed_button == Some(MouseButton::Left) {
                        app.move_split(event.position, cx);
                    } else if event.pressed_button.is_none() {
                        app.cancel_split(cx);
                    }
                });
                cx.stop_propagation();
            }
        });
        let exiting = entity.clone();
        window.on_mouse_event(move |event: &gpui::MouseExitEvent, phase, _, cx| {
            if phase.capture()
                && event.pressed_button.is_none()
                && exiting.read(cx).pressing_split()
            {
                exiting.update(cx, |app, cx| app.cancel_split(cx));
            }
        });
        let scrolling = entity.clone();
        window.on_mouse_event(move |_: &gpui::ScrollEvent, phase, _, cx| {
            if phase.capture() && scrolling.read(cx).pressing_split() {
                cx.stop_propagation();
            }
        });
        window.on_mouse_event(move |event: &gpui::MouseUpEvent, phase, window, cx| {
            if phase.capture() && entity.read(cx).pressing_split() {
                if event.button == MouseButton::Left {
                    entity.update(cx, |app, cx| app.finish_split(event.position, window, cx));
                }
                cx.stop_propagation();
            }
        });
    }
}
