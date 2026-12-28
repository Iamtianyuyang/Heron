use super::*;
use layout::{HEIGHT, SCALE, WIDTH};

pub(super) struct Drag {
    pub id: String,
    pub(super) region: bool,
    pub page: u32,
    pub preview: Point<f32>,
    start: Point<Pixels>,
    origin: Point<f32>,
    width: f32,
    height: Pixels,
    moved: bool,
    grip: bool,
    observers: Option<[gpui::Subscription; 2]>,
}

impl Drag {
    pub(super) fn matches(&self, card: &Card, page: u32) -> bool {
        self.id == card.id && self.page == page && self.region == card.link_index.is_none()
    }

    pub(super) fn new(
        id: &str,
        region: bool,
        page: u32,
        origin: Point<f32>,
        start: Point<Pixels>,
    ) -> Self {
        Self {
            id: id.to_string(),
            region,
            page,
            preview: origin,
            width: WIDTH,
            height: px(HEIGHT),
            start,
            origin,
            moved: false,
            grip: false,
            observers: None,
        }
    }

    pub(super) fn with_size(mut self, width: f32, height: Pixels) -> Self {
        self.height = height;
        self.width = width;
        self
    }

    pub(super) fn update(&mut self, point: Point<Pixels>, page: Bounds<Pixels>) {
        let delta = point - self.start;
        if !self.moved && delta.x.abs().max(delta.y.abs()) < px(4.) {
            return;
        }
        self.moved = true;
        self.preview.x = (self.origin.x + delta.x / page.size.width).clamp(0., 1. - self.width);
        let bottom = (1. - self.height / page.size.height).max(0.);
        self.preview.y = (self.origin.y + delta.y / page.size.height).clamp(0., bottom);
    }

    pub(super) fn position(self, path: &str) -> MarginPosition {
        let width = (self.width * SCALE).round() as i32;
        MarginPosition {
            document_path: path.to_string(),
            note_key: if self.region {
                region_key(&self.id)
            } else {
                position_key(&self.id)
            },
            page: self.page,
            x: ((self.preview.x * SCALE).round() as i32).min(SCALE as i32 - width),
            y: (self.preview.y * SCALE).round() as i32,
            width,
            height: None,
            inline: true,
            updated_at: 0,
        }
    }
}

impl HeronApp {
    pub(super) fn start_margin_drag(
        &mut self,
        mut drag: Drag,
        grip: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        window.prevent_default();
        if self.editing_paper_note()
            || self.paper_anchor_active()
            || self.guard_file_composition(cx)
        {
            return;
        }
        if self.margin_queue_blocked() {
            self.guard_margin_queue(cx);
            return;
        }
        let Some(pair) = &mut self.reading_pair else {
            return;
        };
        // Start at the visible position if a resize clamped the card.
        drag.grip = grip;
        drag.observers = Some([
            cx.observe_window_activation(window, |app, window, cx| {
                if !window.is_window_active() {
                    app.cancel_margin_drag(cx);
                }
            }),
            cx.observe_window_bounds(window, |app, _, cx| app.cancel_margin_drag(cx)),
        ]);
        if grip {
            pair.margins.focus_grip(&drag, window, cx);
        } else {
            window.focus(&self.root_focus, cx);
        }
        pair.margins.drag = Some(drag);
        self.status.clear_paper_cancellation();
        cx.notify();
    }

    fn cancel_margin_drag(&mut self, cx: &mut Context<Self>) {
        if self
            .reading_pair
            .as_mut()
            .is_some_and(|pair| pair.margins.cancel_drag())
        {
            cx.notify();
        }
    }

    pub(in crate::app::reading_pair) fn move_margin_card(
        &mut self,
        event: &MouseMoveEvent,
        cx: &mut Context<Self>,
    ) {
        let Some(page) = self.paper_page_bounds() else {
            return;
        };
        let Some(pair) = &mut self.reading_pair else {
            return;
        };
        let Some(drag) = &mut pair.margins.drag else {
            return;
        };
        if event.pressed_button == Some(MouseButton::Left) {
            drag.update(event.position, page);
        } else {
            pair.margins.drag = None;
        }
        cx.notify();
    }

    pub(super) fn finish_margin_card(
        &mut self,
        event: &MouseUpEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(mut drag) = self
            .reading_pair
            .as_mut()
            .and_then(|pair| pair.margins.drag.take())
        else {
            return;
        };
        cx.stop_propagation();
        cx.notify();
        let viewport = window.viewport_size();
        if event.position.x < px(0.)
            || event.position.y < px(0.)
            || event.position.x >= viewport.width
            || event.position.y >= viewport.height
        {
            return;
        }
        let Some(page) = self.paper_page_bounds() else {
            return;
        };
        let present = if drag.region {
            self.paper_summaries().any(|(region, _)| {
                region.id == drag.id
                    && region
                        .theory
                        .area
                        .as_ref()
                        .is_some_and(|area| area.page == drag.page)
            })
        } else {
            self.page_links().any(|(area, link, _)| {
                area.page == drag.page && drag.id == link.id && !link.note.trim().is_empty()
            })
        };
        if !present {
            return;
        }
        drag.update(event.position, page);
        if !drag.moved {
            if drag.grip || self.guard_margin_queue(cx) {
                return;
            }
            if drag.region {
                self.edit_paper_summary(&drag.id, window, cx);
            } else {
                self.edit_paper_note(&drag.id, window, cx);
            }
            return;
        }
        if drag.preview == drag.origin {
            return;
        }
        let Some(document) = &self.document else {
            return;
        };
        self.enqueue_margin_change(MarginChange::Place(drag.position(&document.path)), cx);
    }
}
