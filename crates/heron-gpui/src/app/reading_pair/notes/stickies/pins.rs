use super::*;

pub(super) const HEIGHT: f32 = 7. * tokens::GRID;
pub(super) const WIDTH: f32 = 32. * tokens::GRID;
/// Warm ivory paper for a pinned note: quieter than a white panel and
/// distinct from the neutral reading surfaces around it.
const PIN_PAPER: u32 = 0xFBF6E8;
/// The left inset that carries the paperclip flourish. `tool_motion::clip`
/// paints its cream sheet inside a 2 DIP margin, so 8 GRID keeps a 24×18
/// sheet whole and still leaves the text clear of it.
const CLIP_WIDTH: f32 = 8. * tokens::GRID;
const CLIP_INSET: f32 = 2.;

#[derive(Clone, Copy, PartialEq, Eq)]
enum CardKind {
    Pinned { selected: bool },
    Ghost,
}

/// The single card frame shared by both sides and by the drag preview, so a
/// note looks the same wherever it is pinned.
fn card_shell(id: String, selector: &'static str, kind: CardKind) -> gpui::Stateful<gpui::Div> {
    let ghost = kind == CardKind::Ghost;
    let selected = matches!(kind, CardKind::Pinned { selected: true });
    div()
        .id(id)
        .debug_selector(move || selector.to_string())
        .flex()
        .items_center()
        .overflow_hidden()
        .w(px(WIDTH))
        .h(px(HEIGHT))
        .rounded(px(tokens::GRID))
        .bg(rgb(if ghost {
            tokens::ACCENT_SOFT
        } else {
            PIN_PAPER
        }))
        .border_1()
        .border_color(if ghost || selected {
            rgb(tokens::ACCENT)
        } else {
            rgba(tokens::BORDER_RGBA)
        })
        .text_size(px(tokens::BODY))
}

/// The flourish box. Every edge stays inside the card and the clip is drawn
/// at the note's left inset instead of inside a separate grip thumbnail.
pub(super) fn clip_rect(bounds: Bounds<Pixels>) -> Bounds<Pixels> {
    Bounds::new(
        bounds.origin + point(px(CLIP_INSET), px(CLIP_INSET)),
        size(
            bounds.size.width.min(px(CLIP_WIDTH)) - px(2. * CLIP_INSET),
            bounds.size.height - px(2. * CLIP_INSET),
        ),
    )
}

fn clip_canvas(entity: &Entity<HeronApp>, clip_id: String) -> AnyElement {
    let clip_entity = entity.clone();
    gpui::canvas(
        |_, _, _| (),
        move |bounds, _, window, cx| {
            let start = clip_entity
                .read(cx)
                .tool_effects
                .clip
                .as_ref()
                .filter(|(id, _)| id == &clip_id)
                .map(|(_, start)| *start);
            let progress = crate::app::tool_motion::progress(start, 210., window, cx);
            crate::app::tool_motion::clip(
                window,
                clip_rect(bounds),
                progress,
                clip_entity.read(cx).tool_library[3].pack.as_ref(),
            );
        },
    )
    .flex_none()
    .w(px(CLIP_WIDTH))
    .h_full()
    .into_any_element()
}

/// One line of the note in the card. The full body stays behind the existing
/// expanded editor, which a click on this text opens.
fn card_text(note: &StickyNote, color: u32) -> gpui::Div {
    div()
        .flex_1()
        .min_w(px(0.))
        .h_full()
        .flex()
        .items_center()
        .pl(px(tokens::GRID))
        .pr(px(2. * tokens::GRID))
        .child(div().truncate().text_color(rgb(color)).child(preview(note)))
}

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
    card_shell(
        format!("sticky-pin-{}", note.id),
        selector,
        CardKind::Pinned { selected },
    )
    .occlude()
    .on_mouse_down(MouseButton::Right, context)
    .child(
        div()
            .debug_selector(|| "desk-note-grip".into())
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .w(px(CLIP_WIDTH))
            .h_full()
            .cursor(gpui::CursorStyle::OpenHand)
            .on_mouse_down(MouseButton::Left, action(true))
            .child(clip_canvas(entity, note.id.clone())),
    )
    .child(
        card_text(note, tokens::TEXT)
            .cursor_pointer()
            .hover(|d| d.bg(rgba(tokens::HOVER_RGBA)))
            .on_mouse_down(MouseButton::Left, action(false)),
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
                let ghost = card_shell(
                    format!("sticky-ghost-{}", note.id),
                    "desk-note-ghost",
                    CardKind::Ghost,
                )
                .child(clip_canvas(entity, note.id.clone()))
                .child(
                    card_text(note, tokens::ACCENT)
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_size(px(tokens::CAPTION)),
                )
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
