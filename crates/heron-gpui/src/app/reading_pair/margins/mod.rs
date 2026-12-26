use gpui::{CursorStyle, MouseButton, MouseMoveEvent, MouseUpEvent, Point};
use heron_app::session::MarginChange;
use heron_store::MarginPosition;

use super::*;
use crate::app::canvas::CanvasNoteTarget;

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
            size(page.size.width * self.width, px(layout::HEIGHT)),
        )
    }
}

impl HeronApp {
    pub(super) fn paper_note_anchor(&self) -> Option<Bounds<Pixels>> {
        let target = self.canvas.note_edit.as_ref()?.target();
        let page = self.paper_page_bounds()?;
        let margins = &self.reading_pair.as_ref()?.margins;
        let layout = self.margin_layout()?;
        let (_, number) = layout.key?;
        if let Some(card) = layout.cards.iter().find(|card| card.editing(target)) {
            return Some(card.bounds(margins, number, page));
        }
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
        Some(layout::frame(page, area))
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
        let session = self.session.as_ref()?;
        let document = self.document.as_ref()?;
        let pdf = document.pdf.as_ref()?;
        let image = pdf.pages.get(&pdf.current_page)?;
        let mut layout = pair.margins.layout.borrow_mut();
        let page = pdf.current_page as u32 + 1;
        let revision = session.state().registry_revision;
        let dragging = pair.margins.dragging() && layout.key.is_some_and(|key| key.1 == page);
        let width = crate::app::pdf::zoom::width(pair.split.paper_width, self.pdf_zoom.factor());
        if !dragging
            && (layout.key != Some((revision, page)) || layout.surface != Some((image.id, width)))
        {
            layout.refresh(self, session, image, page, &document.path, width);
        }
        Some(layout)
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
                    .map(|(_, link, _)| link.note.as_str())
                    .or_else(|| {
                        self.paper_summaries()
                            .find(|(region, _)| region.id == selected)
                            .map(|(region, _)| region.summary.as_str())
                    })
                    .map(|text| {
                        text.trim()
                            .chars()
                            .take(90)
                            .collect::<String>()
                            .replace(['\r', '\n'], " ")
                    })
            };
            layout.fallback = Some((selected.to_owned(), note));
        }
        layout.fallback.as_ref()?.1.clone()
    }

    pub(in crate::app) fn render_margin_cards(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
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
        let heading = match card.link_index {
            None => "原文".to_string(),
            Some(index) => self
                .session
                .as_ref()
                .and_then(|session| session.registry().file.links.get(index))
                .filter(|link| link.id == card.id)
                .and_then(|link| self.margin_source_line(link))
                .map_or_else(|| "待核对".to_string(), |line| format!("L{line}")),
        };
        let heading_label = format!("paper-note-heading-{}-{heading}", card.id);
        let selected = if region {
            self.selected_link.is_none() && self.selected_region.as_ref() == Some(&card.id)
        } else {
            self.selected_link.as_ref() == Some(&card.id)
        };
        let id = card.id.clone();
        let label = format!("paper-note-{}", card.id);
        let text = div()
            .min_w(px(0.))
            .flex_1()
            .max_h(px(36.))
            .overflow_hidden();
        let text = if card.note.contains('\n') {
            text.flex().flex_col().children(
                card.note
                    .lines()
                    .take(2)
                    .map(|line| div().h(px(18.)).w_full().truncate().child(line.to_owned())),
            )
        } else {
            text.line_clamp(2).text_ellipsis().child(card.note.clone())
        };
        let active = selected || drag.is_some();
        let content = div()
            .debug_selector(move || label.clone())
            .group("margin-card")
            .flex()
            .items_center()
            .pr(px(2. * tokens::GRID))
            .rounded(px(tokens::GRID))
            .bg(rgb(if active {
                tokens::ACCENT_SOFT
            } else {
                tokens::PANEL
            }))
            .border_l_2()
            .border_color(rgb(card.color))
            .text_size(px(tokens::BODY))
            .line_height(px(18.))
            .text_color(rgb(tokens::TEXT))
            .overflow_hidden();
        let grip = margins.render_grip(card, page, origin, cx);
        let heading = div()
            .flex_none()
            .mr(px(tokens::GRID))
            .text_size(px(tokens::CAPTION))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .text_color(rgb(if active {
                tokens::ACCENT
            } else {
                tokens::MUTED
            }))
            .border_b_2()
            .border_color(rgb(card.color))
            .debug_selector(move || heading_label.clone())
            .child(heading);
        let render = move |show_grip| {
            content
                .when(show_grip, |card| card.child(grip))
                .child(heading)
                .child(text)
        };
        let width = card.width;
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
            .h(px(layout::HEIGHT))
            .cursor(if drag.is_some() {
                CursorStyle::ClosedHand
            } else {
                CursorStyle::OpenHand
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |app, event: &gpui::MouseDownEvent, window, cx| {
                    let drag =
                        Drag::new(&id, region, page, origin, event.position).with_width(width);
                    app.start_margin_drag(drag, false, window, cx);
                }),
            )
            .on_mouse_up(MouseButton::Left, cx.listener(Self::finish_margin_card))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::finish_margin_card))
            .into_any_element()
    }
}
