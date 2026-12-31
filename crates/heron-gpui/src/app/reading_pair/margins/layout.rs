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
    pub surface: Option<(gpui::ImageId, Pixels, bool)>,
    pub cards: Vec<Card>,
    pub unplaced: Vec<Card>,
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
    pub height: Pixels,
    pub font: Pixels,
    pub line: Pixels,
    pub label_width: Pixels,
    pub visible: Option<(f32, f32)>,
    pub in_header: bool,
}

fn note_width(content: Pixels, sheet: Pixels) -> Pixels {
    let limit = (sheet * 0.44).clamp(px(170.), px(340.));
    content.clamp(px(120.), limit)
}

impl Card {
    fn measure(&mut self, window: &Window, sheet: Pixels, fit: Pixels, max_width: Pixels) {
        let run = TextRun {
            len: self.note.len(),
            font: gpui::font(paper_text_font()),
            color: rgb(tokens::TEXT).into(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let system = window.text_system();
        let longest = self
            .note
            .lines()
            .map(|line| {
                let run = TextRun {
                    len: line.len(),
                    ..run.clone()
                };
                system
                    .shape_line(line.to_owned().into(), self.font, &[run], None)
                    .width
            })
            .max()
            .unwrap_or_default();
        // Match the font and line height of the painted note, leaving room
        // for the grip, source label, inset and fractional-DPI rounding.
        let reserved = self.label_width + px(grip::TARGET + 2. * tokens::GRID + 4.);
        let mut width = note_width(longest + reserved + px(2.), fit)
            .min(max_width)
            .floor()
            .max(px(1.));
        let measure = |width: Pixels| {
            let wrap = (width - reserved).max(px(1.));
            system
                .shape_text(
                    self.note.clone(),
                    self.font,
                    std::slice::from_ref(&run),
                    Some(wrap),
                    None,
                )
                .map(|lines| {
                    lines.iter().fold(px(0.), |sum, line| {
                        sum + line.size(self.line).height.max(self.line)
                    })
                })
                .unwrap_or_else(|_| self.line * self.note.chars().count() as f32)
        };
        let height = measure(width);
        // Keep a short marginal quotation from leaving a few characters
        // alone on its second line. Preserve explicit breaks and line count.
        if self.link_index.is_none() && height == self.line * 2. && !self.note.contains('\n') {
            let balanced = (reserved + longest * 0.6).ceil().max(px(120.));
            if balanced < width && measure(balanced) == height {
                width = balanced;
            }
        }
        self.width = (width / sheet).min(1.);
        self.height = (height + px(2. * tokens::GRID)).max(px(grip::TARGET + 4.));
    }
}

impl Layout {
    pub(super) fn refresh(
        &mut self,
        app: &HeronApp,
        session: &ProjectSession,
        image: &RenderImage,
        page: u32,
        width: Pixels,
        window: &Window,
    ) {
        let Some(doc) = app.document.as_ref() else {
            return;
        };
        let Some(pdf) = doc.pdf.as_ref() else { return };
        let path = &doc.path;
        let info = pdf.document.pages()[pdf.current_page];
        let page_text = pdf.texts.get(&pdf.current_page);
        let surface = Some((image.id, width, page_text.is_some()));
        if self.surface != surface {
            self.blank_slots.fill(None);
        }
        self.surface = surface;
        self.key = Some((session.state().registry_revision, page));
        self.fallback = None;
        self.cards.clear();
        self.unplaced.clear();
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
            if origin.is_none() && app.numbered_note(id) {
                continue;
            }
            let em = page_text
                .and_then(|t| t.body_metrics_at((area.top + area.bottom) as f32 / (2. * SCALE)))
                .map_or(10. / info.height, |m| m.0);
            let font = px(tokens::paper_font(
                em,
                f32::from(width) * info.height / info.width,
            ));
            let fit = width * app.pdf_zoom.factor().max(1.).recip();
            let max_width = app
                .reading_pair
                .as_ref()
                .map_or(width, |pair| pair.paper_pane_width())
                .min(width);
            let mut card = Card {
                id: id.to_owned(),
                link_index,
                note: text.trim().to_owned().into(),
                color,
                origin: origin.unwrap_or_default(),
                width: 0.,
                height: px(HEIGHT),
                font,
                line: px(tokens::paper_leading(f32::from(font))),
                label_width: if link_index.is_some() {
                    font.min(px(tokens::CAPTION)) * 3.7
                } else {
                    px(0.)
                },
                visible: None,
                in_header: false,
            };
            card.measure(window, width, fit, max_width.max(px(1.)));
            if card.height > sheet.size.height {
                self.unplaced.push(card);
            } else if let Some(origin) = origin {
                // Manual positions remain in page coordinates. Clamp only for display.
                card.origin.x = origin.x.min(1. - card.width);
                card.origin.y = origin.y.min((1. - card.height / sheet.size.height).max(0.));
                self.cards.push(card);
            } else {
                pending.push((card, area));
            }
        }
        if pending.is_empty() {
            return;
        }
        let mut places = placement::Places::new(app, image, width, &self.cards);
        for (mut card, area) in pending {
            if let Some(origin) = places.near(area, card.width, card.height, &mut self.blank_slots)
            {
                card.origin = origin;
                self.cards.push(card);
            } else {
                self.unplaced.push(card);
            }
        }
    }
}

pub(super) fn saved_origin(position: &MarginPosition) -> Point<f32> {
    point(position.x as f32 / SCALE, position.y as f32 / SCALE)
}
