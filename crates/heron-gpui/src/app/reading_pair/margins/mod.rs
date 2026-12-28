use gpui::{CursorStyle, MouseButton, MouseMoveEvent, MouseUpEvent, Point};
use heron_app::session::MarginChange;
use heron_store::MarginPosition;

use super::*;
use crate::app::canvas::CanvasNoteTarget;
use crate::app::pdf::zoom;
use crate::markdown_view::paper_text_font;

mod gesture;
mod grip;
mod layout;
mod queue;
#[cfg(test)]
mod tests;

use gesture::Drag;
use layout::{Card, Layout};

const KEY_PREFIX: &str = "pdf-link-note:";
const REGION_PREFIX: &str = "pdf-region-note:";

#[derive(Default)]
pub(in crate::app) struct MarginCards {
    layout: RefCell<Layout>,
    drag: Option<Drag>,
    grip: Option<grip::Grip>,
    queue: Option<queue::MarginQueue>,
}

impl MarginCards {
    pub(super) fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    pub(super) fn cancel_drag(&mut self) -> bool {
        self.drag.take().is_some()
    }
}

fn position_key(link_id: &str) -> String {
    format!("{KEY_PREFIX}{link_id}")
}

fn region_key(region: &str) -> String {
    format!("{REGION_PREFIX}{region}")
}

impl Card {
    fn editing(&self, target: &CanvasNoteTarget) -> bool {
        match target {
            CanvasNoteTarget::Sticky { .. } => false,
            CanvasNoteTarget::LinkNote { link_id } => {
                self.link_index.is_some() && self.id == *link_id
            }
            CanvasNoteTarget::RegionSummary { region_id } => {
                self.link_index.is_none() && self.id == *region_id
            }
        }
    }

    fn bounds(&self, margins: &MarginCards, number: u32, page: Bounds<Pixels>) -> Bounds<Pixels> {
        let origin = margins.origin(self, number);
        Bounds::new(
            page.origin + point(page.size.width * origin.x, page.size.height * origin.y),
            size(page.size.width * self.width, self.height),
        )
    }
}

pub(super) struct NoteAnchor {
    pub(super) frame: Bounds<Pixels>,
    pub(super) card: Option<Bounds<Pixels>>,
}

impl HeronApp {
    pub(super) fn paper_note_anchor(&self) -> Option<NoteAnchor> {
        let target = self.canvas.note_edit.as_ref()?.target();
        let page = self.paper_page_bounds()?;
        let margins = &self.reading_pair.as_ref()?.margins;
        let layout = self.margin_layout()?;
        let (_, number) = layout.key?;
        let card = layout
            .cards
            .iter()
            .find(|card| card.editing(target))
            .map(|card| card.bounds(margins, number, page));
        let area = match target {
            CanvasNoteTarget::Sticky { .. } => return None,
            CanvasNoteTarget::LinkNote { link_id } => {
                self.page_links()
                    .find(|(_, link, _)| link.id == *link_id)?
                    .0
            }
            CanvasNoteTarget::RegionSummary { region_id } => {
                self.page_frames()
                    .find(|(_, id, _)| *id == region_id.as_str())?
                    .0
            }
        };
        Some(NoteAnchor {
            frame: layout::frame(page, area),
            card,
        })
    }

    pub(super) fn reserve_margin_cards(
        &self,
        page: Bounds<Pixels>,
        occupied: &mut Vec<Bounds<Pixels>>,
    ) {
        self.visit_margin_cards(page, |bounds| occupied.push(bounds));
    }

    pub(super) fn visit_margin_cards(
        &self,
        page: Bounds<Pixels>,
        mut visit: impl FnMut(Bounds<Pixels>),
    ) {
        let Some(pair) = &self.reading_pair else {
            return;
        };
        let layout = pair.margins.layout.borrow();
        let Some((_, number)) = layout.key else {
            return;
        };
        for card in &layout.cards {
            visit(card.bounds(&pair.margins, number, page));
        }
    }

    fn margin_layout(&self) -> Option<std::cell::RefMut<'_, Layout>> {
        let pair = self.reading_pair.as_ref()?;
        Some(pair.margins.layout.borrow_mut())
    }

    fn prepare_margin_cards(&self, window: &Window) -> Option<()> {
        let pair = self.reading_pair.as_ref()?;
        let session = self.session.as_ref()?;
        let document = self.document.as_ref()?;
        let pdf = document.pdf.as_ref()?;
        let image = pdf.pages.get(&pdf.current_page)?;
        let mut layout = pair.margins.layout.borrow_mut();
        let page = pdf.current_page as u32 + 1;
        let revision = session.state().registry_revision;
        let dragging = pair.margins.dragging() && layout.key.is_some_and(|key| key.1 == page);
        let width = zoom::width(pair.split.paper_width, self.pdf_zoom.factor());
        if !dragging
            && (layout.key != Some((revision, page))
                || layout.surface
                    != Some((image.id, width, pdf.texts.contains_key(&pdf.current_page))))
        {
            layout.refresh(self, session, image, page, width, window);
        }
        let visible = if self.pdf_zoom.factor() > 1. && width > px(0.) {
            let x = -zoom::sheet_left(
                pair.paper_pane_width(),
                width,
                pair.anchors.scroll.offset().x,
            ) / width;
            Some((x.max(0.), (x + pair.split.paper_width / width).min(1.)))
        } else {
            None
        };
        for card in &mut layout.cards {
            card.visible = visible;
        }
        Some(())
    }

    pub(in crate::app) fn selected_margin_fallback(&self) -> Option<String> {
        let selected = self
            .selected_link
            .as_deref()
            .or(self.selected_region.as_deref())?;
        let mut layout = self.margin_layout()?;
        if layout.fallback.as_ref().map(|(id, _)| id.as_str()) != Some(selected) {
            let note = if layout.cards.iter().any(|card| card.id == selected) {
                None
            } else {
                self.page_links()
                    .find(|(_, link, _)| link.id == selected && !link.note.trim().is_empty())
                    .map(|(_, link, _)| crate::app::mcp::reading_summary(&link.note))
                    .or_else(|| {
                        self.paper_summaries()
                            .find(|(region, _)| region.id == selected)
                            .map(|(region, _)| crate::app::mcp::reading_summary(&region.summary))
                    })
                    .map(|text| text.trim().to_owned())
            };
            layout.fallback = Some((selected.to_owned(), note));
        }
        layout.fallback.as_ref()?.1.clone()
    }

    // When no clear area can hold the selected note, reserve space above
    // the sheet instead of covering print or requiring a tooltip to read it.
    pub(in crate::app) fn unplaced_margin_notes(&self) -> Option<AnyElement> {
        let mut layout = self.margin_layout()?;
        let pdf = self.document.as_ref()?.pdf.as_ref()?;
        if layout.key?.1 != pdf.current_page as u32 + 1
            || !pdf.pages.contains_key(&pdf.current_page)
        {
            return None;
        }
        // Selecting a frame starts on mouse-down. Reflowing the page before
        // release would invalidate the gesture's page coordinates.
        if !self.paper_gesture_active() {
            for card in &mut layout.unplaced {
                let selected = if card.link_index.is_some() {
                    self.selected_link.as_ref()
                } else {
                    self.selected_region.as_ref()
                };
                card.in_header = selected == Some(&card.id)
                    && !self
                        .canvas
                        .note_edit
                        .as_ref()
                        .is_some_and(|edit| card.editing(edit.target()));
            }
        }
        let mut notes = layout
            .unplaced
            .iter()
            .filter(|card| card.in_header)
            .peekable();
        let key = notes.peek()?.id.clone();
        // Match the visible paper edges, including centering at low zoom
        // and the exposed gutter at either end of horizontal scrolling.
        let pair = self.reading_pair.as_ref()?;
        let pane = pair.paper_pane_width();
        let sheet = zoom::width(pane, self.pdf_zoom.factor());
        let x = zoom::sheet_left(pane, sheet, pair.anchors.scroll.offset().x);
        let left = x.max(px(0.));
        let right = (x + sheet).min(pane);

        Some(
            div()
                .id(SharedString::from(format!("paper-notes-{key}")))
                .debug_selector(|| "paper-full-note".into())
                .mt(px(zoom::INSET))
                .ml(left)
                .w((right - left).max(px(1.)))
                .max_h(relative(0.3))
                .overflow_y_scroll()
                .bg(rgb(tokens::PANEL))
                .children(notes.map(|card| {
                    div()
                        .w_full()
                        .px(px(zoom::INSET))
                        .py(px(2. * tokens::GRID))
                        .font_family(paper_text_font())
                        .text_size(card.font)
                        .line_height(card.line)
                        .text_color(rgb(tokens::TEXT))
                        .child(card.note.clone())
                }))
                .into_any_element(),
        )
    }

    pub(in crate::app) fn render_margin_cards(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        self.prepare_margin_cards(window);
        let (Some(layout), Some(pair)) = (self.margin_layout(), &self.reading_pair) else {
            return Vec::new();
        };
        let Some((_, page)) = layout.key else {
            return Vec::new();
        };
        layout
            .cards
            .iter()
            .filter(|card| {
                !self
                    .canvas
                    .note_edit
                    .as_ref()
                    .is_some_and(|edit| card.editing(edit.target()))
            })
            .map(|card| self.render_margin_card(card, &pair.margins, page, cx))
            .collect()
    }

    fn render_margin_card(
        &self,
        card: &Card,
        margins: &MarginCards,
        page: u32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let drag = margins
            .drag
            .as_ref()
            .filter(|drag| drag.matches(card, page));
        let origin = margins.origin(card, page);
        let region = card.link_index.is_none();
        let heading = card.link_index.map(|index| {
            self.session
                .as_ref()
                .and_then(|session| session.registry().file.links.get(index))
                .filter(|link| link.id == card.id)
                .and_then(|link| self.margin_source_line(link))
                .map_or_else(|| "待核对".to_string(), |line| format!("L{line}"))
        });
        let selected = if region {
            self.selected_link.is_none() && self.selected_region.as_ref() == Some(&card.id)
        } else {
            self.selected_link.as_ref() == Some(&card.id)
        };
        let id = card.id.clone();
        let label = format!("paper-note-{}", card.id);
        let text = div().min_w(px(0.)).flex_1().child(card.note.clone());
        let active = selected || drag.is_some();
        let content = div()
            .debug_selector(move || label.clone())
            .group("margin-card")
            .flex()
            .items_center()
            .pr(px(2. * tokens::GRID))
            .pl(px(2.))
            .bg(rgb(tokens::PANEL))
            .when(drag.is_some(), |note| note.bg(rgb(tokens::BG)))
            .font_family(paper_text_font())
            .text_size(card.font)
            .line_height(card.line)
            .text_color(rgb(tokens::TEXT))
            .overflow_hidden();
        let grip = margins.render_grip(card, page, origin, cx);
        let heading = heading.map(|heading| {
            let heading_label = format!("paper-note-heading-{}-{heading}", card.id);
            div()
                .flex_none()
                .w(card.label_width)
                .font_family(ui_font())
                .font_features(self.numerals.features())
                .text_size(card.font.min(px(tokens::CAPTION)))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(rgb(if active { card.color } else { tokens::MUTED }))
                .debug_selector(move || heading_label.clone())
                .child(heading)
        });
        let render = move |show_grip| {
            content
                .when(show_grip, |card| card.child(grip))
                .children(heading)
                .child(text)
        };
        let width = card.width;
        let height = card.height;
        let card = if self.pdf_zoom.factor() > 1. {
            div().child(layout::fit_in_view(render))
        } else {
            render(true)
        };
        card.absolute()
            .when(self.sticky_hit_needed(), |card| card.occlude())
            .left(relative(origin.x))
            .top(relative(origin.y))
            .w(relative(width))
            .h(height)
            .cursor(if drag.is_some() {
                CursorStyle::ClosedHand
            } else {
                CursorStyle::OpenHand
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |app, event: &gpui::MouseDownEvent, window, cx| {
                    let drag = Drag::new(&id, region, page, origin, event.position)
                        .with_size(width, height);
                    app.start_margin_drag(drag, false, window, cx);
                }),
            )
            .on_mouse_up(MouseButton::Left, cx.listener(Self::finish_margin_card))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::finish_margin_card))
            .into_any_element()
    }
}
