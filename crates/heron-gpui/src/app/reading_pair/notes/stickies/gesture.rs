use super::*;

mod capture;

pub(super) struct Press {
    pub(super) version: Rc<Version>,
    id: Option<String>,
    anchor: StickyAnchor,
    start: Point<Pixels>,
    pointer: Point<Pixels>,
    dragging: bool,
    grip: bool,
    _observers: [gpui::Subscription; 2],
}

impl Press {
    fn moved(&self, point: Point<Pixels>) -> bool {
        let delta = point - self.start;
        delta.x.abs().max(delta.y.abs()) >= px(tokens::GRID)
    }

    pub(super) fn preview(&self, id: &str) -> Option<Point<Pixels>> {
        (self.grip && self.dragging && self.id.as_deref() == Some(id)).then_some(self.pointer)
    }
}

impl HeronApp {
    pub(super) fn sticky_blocked(&mut self, cx: &mut Context<Self>) -> bool {
        !self.sticky_surface()
            || self.center_view != CenterView::Document
            || self.search_open
            || self.research_copy_open()
            || self.pair_menu_open()
            || self.choosing_stroke()
            || self.confirming_file_reload()
            || self.editing_paper_note()
            || self.guard_panel_toggle(cx)
            || self.guard_paper_box(cx)
            || self.guard_dirty_inspector("操作便签")
    }

    pub(in crate::app::reading_pair) fn toggle_sticky(
        &mut self,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.cancel_sticky(cx) || self.sticky_blocked(cx) {
            return;
        }
        self.stickies.ready.get_mut().take();
        self.stickies.armed = Version::read(self);
        if self.stickies.armed.is_some() {
            self.status = Status {
                tone: Tone::Info,
                message: if self.reading_pair.is_some() {
                    "点击论文或代码放置便签，Esc 取消"
                } else {
                    "点击论文放置便签，Esc 取消"
                }
                .into(),
            };
            cx.notify();
        }
    }

    pub(in crate::app) fn on_sticky_key(
        &mut self,
        event: &gpui::KeyDownEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.cancel_sticky(cx) && event.keystroke.key == "escape" {
            cx.stop_propagation();
        }
    }

    pub(in crate::app) fn expire_sticky_gesture(&mut self, cx: &mut Context<Self>) {
        let active = self
            .stickies
            .armed
            .as_ref()
            .or_else(|| self.stickies.press.as_ref().map(|press| &press.version));
        if active.is_some_and(|version| {
            !version.current(self)
                || self.search_open
                || self.pair_menu_open()
                || self.choosing_stroke()
                || self.research_copy_open()
                || self.confirming_file_reload()
        }) {
            self.cancel_sticky(cx);
        }
    }

    fn cancel_sticky(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.sticky_hit_needed() {
            return false;
        }
        self.stickies.armed = None;
        self.stickies.press = None;
        self.status = Status {
            tone: Tone::Info,
            message: "已取消便签操作".into(),
        };
        cx.notify();
        true
    }

    #[allow(clippy::too_many_arguments)] // debt: 参数聚合后再去掉
    pub(super) fn start_sticky(
        &mut self,
        version: Rc<Version>,
        id: Option<String>,
        anchor: StickyAnchor,
        grip: bool,
        start: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.prevent_default();
        cx.stop_propagation();
        self.stickies.armed = None;
        if !version.current(self) || !self.sticky_matches(&anchor) {
            return self.sticky_error("请核对便签位置后重试", cx);
        }
        if self.sticky_blocked(cx) {
            return;
        }
        if id.is_some() {
            self.stickies.ready.get_mut().take();
        }
        self.stickies.selected = id.clone();
        self.tool_effects.clip = id.clone().map(|id| (id, std::time::Instant::now()));
        self.stickies.press = Some(Press {
            version,
            id,
            anchor,
            start,
            pointer: start,
            grip,
            dragging: false,
            _observers: [
                cx.observe_window_activation(window, |app, window, cx| {
                    if !window.is_window_active() {
                        app.cancel_sticky(cx);
                    }
                }),
                cx.observe_window_bounds(window, |app, _, cx| {
                    app.cancel_sticky(cx);
                }),
            ],
        });
        cx.notify();
    }

    fn sticky_hit(
        &self,
        position: Point<Pixels>,
        version: &Rc<Version>,
        window: &Window,
        cx: &App,
    ) -> Option<StickyAnchor> {
        if !version.current(self)
            || !self
                .stickies
                .ready
                .borrow()
                .as_ref()
                .is_some_and(|ready| Rc::ptr_eq(version, ready))
            || !self.sticky_uncovered(position, window)
        {
            return None;
        }
        self.hit_sticky_anchor(position, cx)
    }

    fn release_sticky(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(active) = self.stickies.press.as_ref() else {
            return;
        };
        let target = self.sticky_hit(position, &active.version, window, cx);
        let Some(press) = self.stickies.press.take() else {
            return;
        };
        cx.notify();
        let moved = press.dragging || press.moved(position);
        if !press.version.current(self) || !self.sticky_matches(&press.anchor) {
            return self.sticky_error("位置已变化，请重新选择", cx);
        }
        if let Some(id) = &press.id {
            if !self
                .session
                .as_ref()
                .and_then(|session| session.sticky(id))
                .is_some_and(|note| note.anchor == press.anchor)
            {
                return self.sticky_error("便签已变化，请重新选择", cx);
            }
            if !moved {
                if !press.grip && self.visible_sticky_pin(&press.anchor, cx).is_some() {
                    self.open_sticky(press.version, press.id, press.anchor, window, cx);
                }
                return;
            }
            if !press.grip {
                return;
            }
        }
        let Some(target) = target.filter(|anchor| self.sticky_matches(anchor)) else {
            return self.sticky_error("请在已核对的论文或已保存的源码中落点", cx);
        };
        if let Some(id) = press.id {
            if target != press.anchor {
                self.change_sticky(
                    press.version,
                    StickyChange::Move { id, anchor: target },
                    window,
                    cx,
                );
            }
        } else {
            self.open_sticky(press.version, None, target, window, cx);
        }
    }
}
