use super::*;
use heron_domain::links::PageArea;

mod placement;

pub(super) use placement::frame;

pub(super) const WIDTH: f32 = 0.45;
pub(super) const HEIGHT: f32 = 40.;
pub(super) const SCALE: f32 = 1_000_000.;

pub(super) fn fit_in_view(render: impl FnOnce(bool) -> gpui::Div + 'static) -> impl IntoElement {
    gpui::canvas(
        move |bounds, window, cx| {
            let visible = bounds.intersect(&window.content_mask().bounds);
            if visible.is_empty() {
                return None;
            }
            let origin = point(visible.left(), bounds.top());
            let size = size(visible.size.width, bounds.size.height);
            let mut card = render(size.width >= px(grip::MIN_CARD_WIDTH))
                .w(size.width)
                .h(size.height)
                .when(size.width < px(40.), |card| card.px_0())
                .into_any_element();
            card.prepaint_as_root(origin, size.into(), window, cx);
            Some(card)
        },
        |_, card, window, cx| {
            if let Some(mut card) = card {
                card.paint(window, cx);
            }
        },
    )
    .size_full()
}

#[derive(Default)]
pub(super) struct Layout {
    pub key: Option<(u64, u32)>,
    pub surface: Option<(gpui::ImageId, Pixels)>,
    pub cards: Vec<Card>,
    pub fallback: Option<(String, Option<String>)>,
    pub(super) blank_slots: [Option<bool>; 22],
}

pub(super) struct Card {
    pub id: String,
    pub link_index: Option<usize>,
    pub note: SharedString,
    pub color: u32,
    pub origin: Point<f32>,
    pub width: f32,
}

impl Card {
    fn new(
        id: &str,
        link_index: Option<usize>,
        text: &str,
        color: u32,
        origin: Point<f32>,
        sheet: Pixels,
    ) -> Self {
        let mut characters = text.trim().chars();
        let mut preview = characters.by_ref().take(256).collect::<String>();
        if let Some((end, _)) = preview.match_indices('\n').nth(1) {
            preview.truncate(end);
            preview.push('…');
        } else if characters.next().is_some() {
            preview.push('…');
        }
        let width = (px(preview_width(&preview)) / sheet).min(1. - origin.x);
        Self {
            id: id.to_owned(),
            width,
            link_index,
            note: preview.into(),
            color,
            origin,
        }
    }
}

// Allow for the grip, L-number, padding and two lines of 12px text. The
// renderer applies ellipsis to the preview only. Editing reads the full note.
fn preview_width(text: &str) -> f32 {
    let longest = text
        .lines()
        .map(|line| {
            line.chars()
                .map(|ch| if ch.is_ascii() { 7 } else { 12 })
                .sum::<usize>()
        })
        .max()
        .unwrap_or_default();
    (76. + longest as f32).clamp(120., 204.)
}

impl Layout {
    pub(super) fn refresh(
        &mut self,
        app: &HeronApp,
        session: &ProjectSession,
        image: &RenderImage,
        page: u32,
        path: &str,
        width: Pixels,
    ) {
        if self.surface != Some((image.id, width)) {
            self.blank_slots.fill(None);
        }
        self.surface = Some((image.id, width));
        self.key = Some((session.state().registry_revision, page));
        self.fallback = None;
        self.cards.clear();
        let sheet = placement::sheet_bounds(image, width);
        let mut pending = Vec::new();
        let notes = app
            .indexed_page_links()
            .filter(|(_, _, link, _)| !link.note.trim().is_empty())
            .map(|(index, area, link, color)| {
                (
                    link.id.as_str(),
                    Some(index),
                    crate::app::mcp::reading_summary(&link.note),
                    color,
                    area,
                )
            });
        let summaries = app.paper_summaries().filter_map(|(region, color)| {
            Some((
                region.id.as_str(),
                None,
                crate::app::mcp::reading_summary(&region.summary),
                color,
                region.theory.area.as_ref()?,
            ))
        });
        for (id, link_index, text, color, area) in notes.chain(summaries) {
            let key = if link_index.is_some() {
                position_key(id)
            } else {
                region_key(id)
            };
            let origin = app
                .reading_pair
                .as_ref()
                .and_then(|pair| pair.margins.placement(session, path, &key, page))
                .map(saved_origin);
            if let Some(origin) = origin {
                // A manual note may cover print or a frame. Only the sheet
                // boundary can constrain it when the available size changes.
                let mut card = Card::new(id, link_index, text, color, origin, width);
                let minimum = (px(grip::MIN_CARD_WIDTH) / width).min(1.);
                card.width = card.width.max(minimum);
                card.origin.x = origin.x.min(1. - card.width);
                card.origin.y = origin.y.min((1. - px(HEIGHT) / sheet.size.height).max(0.));
                self.cards.push(card);
            } else if !app.numbered_note(id) {
                // The number owns the paper margin; the full note remains
                // in the relation panel and the selected-note fallback.
                pending.push((id, link_index, text, color, area));
            }
        }
        if pending.is_empty() {
            return;
        }
        let mut places = placement::Places::new(app, image, width, &self.cards);
        for (id, link_index, text, color, area) in pending {
            let mut card = Card::new(id, link_index, text, color, Point::default(), width);
            if let Some(origin) = places.near(area, card.width, &mut self.blank_slots) {
                card.origin = origin;
                self.cards.push(card);
            }
        }
    }
}

pub(super) fn saved_origin(position: &MarginPosition) -> Point<f32> {
    point(position.x as f32 / SCALE, position.y as f32 / SCALE)
}
