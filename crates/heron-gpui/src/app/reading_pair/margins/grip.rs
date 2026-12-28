use super::*;

pub(super) const MIN_CARD_WIDTH: f32 = 56.;
pub(super) const TARGET: f32 = 24.;

pub(super) struct Grip {
    focus: FocusHandle,
    id: String,
    page: u32,
    region: bool,
    _activation: gpui::Subscription,
}

impl Grip {
    fn matches(&self, card: &Card, page: u32) -> bool {
        self.page == page && self.id == card.id && self.region == card.link_index.is_none()
    }
}

impl MarginCards {
    pub(super) fn focus_grip(
        &mut self,
        drag: &Drag,
        window: &mut Window,
        cx: &mut Context<HeronApp>,
    ) {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        self.grip = Some(Grip {
            focus,
            id: drag.id.clone(),
            page: drag.page,
            region: drag.region,
            _activation: cx.observe_window_activation(window, |app, window, cx| {
                if !window.is_window_active() && app.focused_grip(window).is_some() {
                    window.focus(&app.root_focus, cx);
                    cx.notify();
                }
            }),
        });
    }

    pub(super) fn render_grip(
        &self,
        card: &Card,
        page: u32,
        origin: Point<f32>,
        cx: &mut Context<HeronApp>,
    ) -> AnyElement {
        let id = card.id.clone();
        let width = card.width;
        let height = card.height;
        let region = card.link_index.is_none();
        let label = format!("paper-grip-{region}-{id}");
        let focus = self.grip.as_ref().filter(|grip| grip.matches(card, page));
        let handle = focus.map(|grip| grip.focus.clone());
        div()
            .id(SharedString::from(label.clone()))
            .debug_selector(move || label.clone())
            .flex_none()
            .size(px(TARGET))
            .rounded(px(tokens::GRID))
            .text_color(rgba(0))
            .group_hover("margin-card", |style| style.text_color(rgb(tokens::MUTED)))
            .hover(|style| {
                style
                    .bg(rgb(tokens::ACCENT_SOFT))
                    .text_color(rgb(tokens::ACCENT))
            })
            .when_some(focus, |item, grip| {
                item.track_focus(&grip.focus)
                    .on_key_down(cx.listener(HeronApp::on_margin_key))
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |app, event: &gpui::MouseDownEvent, window, cx| {
                    let drag = Drag::new(&id, region, page, origin, event.position)
                        .with_size(width, height);
                    app.start_margin_drag(drag, true, window, cx);
                }),
            )
            .child(dots(handle))
            .into_any_element()
    }
}

fn dots(handle: Option<FocusHandle>) -> impl IntoElement {
    gpui::canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let active = handle
                .as_ref()
                .is_some_and(|focus| focus.is_focused(window));
            let color = if active {
                window.paint_quad(
                    fill(bounds, rgb(tokens::ACCENT_SOFT))
                        .border_color(rgb(tokens::ACCENT))
                        .border_widths(px(2.))
                        .corner_radii(px(3.)),
                );
                rgb(tokens::ACCENT).into()
            } else if window.last_input_was_touch() {
                rgb(tokens::MUTED).into()
            } else {
                window.text_style().color
            };
            if color.a == 0. {
                return;
            }
            for row in [-5., 0., 5.] {
                for column in [-2.5, 2.5] {
                    let start = bounds.center() + point(px(column - 1.), px(row - 1.));
                    let dot = Bounds::new(start, size(px(2.), px(2.)));
                    window.paint_quad(fill(dot, color).corner_radii(px(1.)));
                }
            }
        },
    )
    .size_full()
}

impl HeronApp {
    fn focused_grip(&self, window: &Window) -> Option<&Grip> {
        self.reading_pair
            .as_ref()?
            .margins
            .grip
            .as_ref()
            .filter(|grip| grip.focus.is_focused(window))
    }

    fn on_margin_key(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let modifiers = event.keystroke.modifiers;
        let key = event.keystroke.key.as_str();
        if modifiers.control
            || modifiers.alt
            || modifiers.platform
            || self.editing_paper_note()
            || self.paper_gesture_active()
            || self.paper_anchor_active()
            || self.pair_menu_open()
            || self.search_open
            || self.guard_file_composition(cx)
        {
            return;
        }
        let step = if modifiers.shift { 24. } else { 8. };
        let delta = match key {
            "up" => point(px(0.), px(-step)),
            "down" => point(px(0.), px(step)),
            "left" => point(px(-step), px(0.)),
            "right" => point(px(step), px(0.)),
            "home" if !modifiers.shift => Point::default(),
            _ => return,
        };
        let Some(change) = self.margin_key_change(window, delta, event.is_held, cx) else {
            return;
        };
        if self.margin_queue_blocked() {
            self.guard_margin_queue(cx);
            return;
        }
        self.enqueue_margin_change(change, cx);
    }

    fn margin_key_change(
        &self,
        window: &Window,
        delta: Point<Pixels>,
        held: bool,
        cx: &mut Context<Self>,
    ) -> Option<MarginChange> {
        let margins = &self.reading_pair.as_ref()?.margins;
        let grip = self.focused_grip(window)?;
        let layout = self.margin_layout()?;
        let (_, page) = layout.key?;
        let card = layout.cards.iter().find(|card| grip.matches(card, page))?;
        let origin = margins.origin(card, page);
        let paper = self.paper_page_bounds()?;
        let position =
            paper.origin + point(paper.size.width * origin.x, paper.size.height * origin.y);
        let bounds = Bounds::new(position, size(paper.size.width * card.width, card.height));
        let visible = bounds.intersect(&self.paired_pdf_scroll()?.bounds());
        let inset = (card.height - px(TARGET)) * 0.5;
        if visible.size.width < px(MIN_CARD_WIDTH)
            || visible.bottom() <= bounds.top() + inset
            || visible.top() >= bounds.bottom() - inset
        {
            return None;
        }
        cx.stop_propagation();
        let path = &self.document.as_ref()?.path;
        let key = if grip.region {
            region_key(&card.id)
        } else {
            position_key(&card.id)
        };
        let manual = margins.placement(self.session.as_ref()?, path, &key, page);
        if delta == Point::default() {
            if held {
                return None;
            }
            return Some(MarginChange::Reset(manual?.clone()));
        }
        // Use the latest queued position, even across a sheet resize.
        let origin = manual.map(layout::saved_origin).unwrap_or(origin);
        let width = card.width.min(1. - origin.x);
        let mut movement = Drag::new(&card.id, grip.region, page, origin, Point::default())
            .with_size(width, card.height);
        movement.update(delta, paper);
        if delta.y == px(0.) {
            movement.preview.y = origin.y;
        }
        (movement.preview != origin).then(|| MarginChange::Place(movement.position(path)))
    }
}
