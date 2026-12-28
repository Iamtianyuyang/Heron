use super::*;

const HEIGHT: f32 = 7. * tokens::GRID;
const WIDTH: f32 = 32. * tokens::GRID;

pub(super) fn card_origin(
    pin: Point<Pixels>,
    anchor: &StickyAnchor,
    viewport: Bounds<Pixels>,
    seam: Pixels,
) -> Option<Point<Pixels>> {
    if viewport.size.height < px(HEIGHT) {
        return None;
    }
    let (start, end) = match anchor {
        StickyAnchor::Paper { .. } => (
            viewport.left(),
            seam.min(viewport.right()) - px(tokens::GRID),
        ),
        StickyAnchor::Source { .. } => (seam + px(tokens::GRID), viewport.right()),
    };
    if end - start < px(WIDTH) {
        return None;
    }
    Some(point(
        pin.x.clamp(start, end - px(WIDTH)),
        pin.y.clamp(viewport.top(), viewport.bottom() - px(HEIGHT)),
    ))
}

pub(super) fn preview(note: &StickyNote) -> String {
    note.body
        .trim()
        .lines()
        .next()
        .unwrap_or_default()
        .chars()
        .take(64)
        .collect()
}

fn pin_card(
    entity: &Entity<HeronApp>,
    note: &StickyNote,
    anchor: &StickyAnchor,
    selected: bool,
    version: Rc<Version>,
) -> AnyElement {
    let selector = match anchor {
        StickyAnchor::Source { .. } => "desk-source-note-pin",
        StickyAnchor::Paper { .. } => "desk-paper-note-pin",
    };
    let action = |grip| {
        let entity = entity.clone();
        let id = note.id.clone();
        let anchor = anchor.clone();
        let version = version.clone();
        move |event: &gpui::MouseDownEvent, window: &mut Window, cx: &mut App| {
            entity.update(cx, |app, cx| {
                app.start_sticky(
                    version.clone(),
                    Some(id.clone()),
                    anchor.clone(),
                    grip,
                    event.position,
                    window,
                    cx,
                );
            });
        }
    };
    let context = {
        let entity = entity.clone();
        let id = note.id.clone();
        move |event: &gpui::MouseDownEvent, window: &mut Window, cx: &mut App| {
            window.prevent_default();
            entity.update(cx, |app, cx| {
                cx.stop_propagation();
                app.show_sticky_actions(&id, event.position, cx);
            });
        }
    };
    div()
        .id(format!("sticky-pin-{}", note.id))
        .debug_selector(move || selector.to_string())
        .occlude()
        .flex()
        .items_center()
        .overflow_hidden()
        .w(px(WIDTH))
        .h(px(HEIGHT))
        .rounded(px(tokens::CONTROL_RADIUS))
        .bg(rgb(tokens::PANEL))
        .border_1()
        .border_color(if selected {
            rgb(tokens::ACCENT)
        } else {
            rgba(tokens::BORDER_RGBA)
        })
        .when(selected, |pin| pin.shadow_md())
        .text_size(px(tokens::BODY))
        .on_mouse_down(MouseButton::Right, context)
        .child(
            div()
                .debug_selector(|| "desk-note-grip".into())
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .w(px(6. * tokens::GRID))
                .h_full()
                .bg(rgb(if selected { tokens::ACCENT } else { tokens::BG }))
                .text_color(rgb(if selected {
                    tokens::PANEL
                } else {
                    tokens::MUTED
                }))
                .cursor(gpui::CursorStyle::OpenHand)
                .on_mouse_down(MouseButton::Left, action(true))
                .child("⠿"),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .h_full()
                .flex()
                .items_center()
                .px(px(2. * tokens::GRID))
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, action(false))
                .child(
                    div()
                        .truncate()
                        .text_color(rgb(tokens::TEXT))
                        .child(preview(note)),
                ),
        )
        .into_any_element()
}

impl HeronApp {
    pub(in crate::app::reading_pair) fn sticky_pins(
        &self,
        left: Pixels,
        width: impl Into<gpui::Length> + Clone,
        paper: Pixels,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let entity = cx.entity();
        gpui::canvas(
            move |viewport, window, cx| {
                let app = entity.read(cx);
                app.finish_sticky_layout(cx);
                let active = app
                    .stickies
                    .armed
                    .as_ref()
                    .or_else(|| app.stickies.press.as_ref().map(|press| &press.version));
                *app.stickies.ready.borrow_mut() =
                    active.filter(|version| version.current(app)).cloned();
                let seam = if app.reading_pair.is_some() {
                    paper
                } else {
                    viewport.size.width
                };
                let mut cards = app.visible_sticky_cards(&entity, viewport, seam, cx);
                for (origin, card) in &mut cards {
                    card.prepaint_as_root(*origin, size(px(WIDTH), px(HEIGHT)).into(), window, cx);
                }
                cards
            },
            |_, cards, window, cx| {
                for (_, mut card) in cards {
                    card.paint(window, cx);
                }
            },
        )
        .absolute()
        .top(px(0.))
        .left(left)
        .w(width)
        .h_full()
    }

    fn visible_sticky_cards(
        &self,
        entity: &Entity<Self>,
        viewport: Bounds<Pixels>,
        paper: Pixels,
        cx: &App,
    ) -> Vec<(Point<Pixels>, AnyElement)> {
        let mut cards = Vec::new();
        let Some(session) = self
            .session
            .as_ref()
            .filter(|session| !session.stickies().is_empty())
        else {
            return cards;
        };
        let Some(version) = Version::read(self) else {
            return cards;
        };
        let seam = viewport.left() + paper;
        for note in session.stickies() {
            if crate::app::tex::is_record(note)
                || (matches!(note.anchor, StickyAnchor::Paper { .. }) && self.alternate_paper())
            {
                continue;
            }
            let editing = self.canvas.note_edit.as_ref().is_some_and(|edit| {
                matches!(&edit.target, CanvasNoteTarget::Sticky { id: Some(id), .. } if id == &note.id)
            });
            if editing {
                continue;
            }
            let effective_anchor = self
                .stickies
                .optimistic
                .as_ref()
                .filter(|(id, _)| id == &note.id)
                .map(|(_, anchor)| anchor)
                .unwrap_or(&note.anchor);
            if let Some(pointer) = self
                .stickies
                .press
                .as_ref()
                .and_then(|press| press.preview(&note.id))
            {
                let preview_pin = self
                    .sticky_menu_anchor(pointer, cx)
                    .and_then(|anchor| self.visible_sticky_pin(&anchor, cx))
                    .unwrap_or(pointer);
                let Some(origin) = card_origin(preview_pin, effective_anchor, viewport, seam)
                else {
                    continue;
                };
                let ghost = div()
                    .id(format!("sticky-ghost-{}", note.id))
                    .debug_selector(|| "desk-note-ghost".into())
                    .rounded(px(tokens::CONTROL_RADIUS))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .bg(rgb(tokens::ACCENT_SOFT))
                    .text_color(rgb(tokens::ACCENT))
                    .text_size(px(tokens::CAPTION))
                    .px(px(2. * tokens::GRID))
                    .w(px(WIDTH))
                    .h(px(HEIGHT))
                    .truncate()
                    .child(preview(note))
                    .into_any_element();
                cards.push((origin, ghost));
                continue;
            }
            let Some(pin) = self.visible_sticky_pin(effective_anchor, cx) else {
                continue;
            };
            let Some(origin) = card_origin(pin, effective_anchor, viewport, seam) else {
                continue;
            };
            let selected = self.stickies.selected.as_ref() == Some(&note.id);
            cards.push((
                origin,
                pin_card(entity, note, effective_anchor, selected, version.clone()),
            ));
        }
        cards
    }

    pub(super) fn sticky_card_origin_for(
        &self,
        anchor: &StickyAnchor,
        pin: Point<Pixels>,
    ) -> Point<Pixels> {
        let page_bounds = *self.pdf_annotations.page_bounds.borrow();
        let viewport = self
            .sticky_action_viewport(anchor)
            .or(page_bounds)
            .unwrap_or_else(|| Bounds::new(pin, size(px(WIDTH), px(HEIGHT))));
        let seam = self
            .paper_page_bounds()
            .map(|bounds| bounds.right())
            .or_else(|| page_bounds.map(|bounds| bounds.right()))
            .unwrap_or(viewport.right());
        card_origin(pin, anchor, viewport, seam).unwrap_or(pin)
    }
}
