use super::*;

#[cfg(test)]
mod tests;

type Rect = Bounds<Pixels>;

pub(super) struct Label {
    pub(super) index: usize,
    count: usize,
    pub(super) rect: Rect,
}

impl Label {
    pub(super) fn paint(
        &self,
        port: &Port,
        focused: bool,
        window: &mut Window,
        cx: &mut gpui::App,
    ) {
        if port.endpoint.paper {
            let text: SharedString = format!("×{}", self.count).into();
            parameters::Badges::paint_label(self.rect, text, port.color, port.active, window, cx);
            return;
        }
        let text: SharedString = self.count.to_string().into();
        let mut font = gpui::font(code_font());
        font.weight = gpui::FontWeight::SEMIBOLD;
        let run = TextRun {
            len: text.len(),
            font,
            color: rgb(tokens::TEXT).into(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let line = window.text_system().shape_line(text, px(11.), &[run], None);
        if line.width() > self.rect.size.width - px(2.)
            || line.ascent + line.descent > self.rect.size.height
        {
            return;
        }
        let background = code_background(port.color, focused || port.active);
        window.paint_quad(
            fill(self.rect, rgb(background))
                .corner_radii(px(tokens::GRID))
                .border_widths(px(if focused { 1.5 } else { 1. }))
                .border_color(rgb(port.color)),
        );
        let origin = point(self.rect.center().x - line.width() * 0.5, self.rect.top());
        let _ = line.paint(
            origin,
            self.rect.size.height,
            gpui::TextAlign::Left,
            None,
            window,
            cx,
        );
    }
}

fn code_background(color: u32, highlighted: bool) -> u32 {
    if !highlighted {
        return tokens::PANEL;
    }
    let channel = |shift: u32| ((((color >> shift) & 255) + 7 * 255) / 8) << shift;
    channel(16) | channel(8) | channel(0)
}

pub(super) fn obstacle(port: &Port) -> Rect {
    let radius = px(if port.endpoint.paper { 5.5 } else { 8.5 });
    let offset = point(radius, radius);
    Bounds::from_corners(port.center - offset, port.center + offset)
}

fn paper_position(
    port: &Port,
    count: usize,
    mut reserve: impl FnMut(Rect) -> bool,
) -> Option<Rect> {
    if count < 2 || !port.enabled || port.glyph() {
        return None;
    }
    let width = px(22. + 7. * count.ilog10() as f32);
    let side = Side::at(port.bounds, port.center);
    [0., -18., 18., -36., 36.].into_iter().find_map(|offset| {
        let delta = match side {
            Side::Right => point(-px(7.) - width, px(offset - 8.)),
            Side::Left => point(px(7.), px(offset - 8.)),
            Side::Top => point(px(offset) - width * 0.5, px(7.)),
            Side::Bottom => point(px(offset) - width * 0.5, -px(23.)),
        };
        let rect = Bounds::new(port.center + delta, size(width, px(16.)));
        (rect.dilate(px(1.)).is_contained_within(&port.bounds) && reserve(rect)).then_some(rect)
    })
}

fn code_position(port: &Port, count: usize, view: Rect, rows: &[Pixels]) -> Option<Rect> {
    if !(2..=9).contains(&count)
        || !port.enabled
        || port.glyph()
        || view.size.width < px(EDITOR_GUTTER_WIDTH)
    {
        return None;
    }
    let center = port.center;
    let first = rows.partition_point(|row| *row <= center.y - px(18.));
    if rows
        .get(first + 1)
        .is_some_and(|row| *row < center.y + px(18.))
    {
        return None;
    }
    let rect = Bounds::new(
        point(center.x.round() - px(8.), center.y - px(8.)),
        size(px(16.), px(16.)),
    );
    (rect.dilate(px(1.)).is_contained_within(&view)
        && rect.top() >= port.bounds.top()
        && rect.bottom() <= port.bounds.bottom())
    .then_some(rect)
}

impl Overlay {
    pub(super) fn shared_ports(&self, blocks: &Blocks) -> Vec<(usize, usize)> {
        self.ports
            .iter()
            .enumerate()
            .filter_map(|(index, port)| {
                let count = blocks.shared_count_key(&self.key(index));
                (count > 1 && port.enabled && !port.glyph()).then_some((index, count))
            })
            .collect()
    }

    pub(super) fn place_counts(
        &mut self,
        app: &HeronApp,
        layout: PageLayout,
        badges: &mut parameters::Badges,
        shared: &[(usize, usize)],
    ) {
        let image = app
            .document
            .as_ref()
            .and_then(|doc| doc.pdf.as_ref())
            .and_then(|pdf| pdf.pages.get(&pdf.current_page));
        let editor = app.editor_scroll.bounds();
        let mut rows = Vec::new();
        if shared
            .iter()
            .any(|&(index, _)| !self.ports[index].endpoint.paper)
            && app
                .editor_visible_layouts
                .last()
                .is_some_and(|(row, _)| app.editor_wrap.row(*row).start.line < 999)
        {
            rows.extend(
                self.ports
                    .iter()
                    .filter(|port| !port.endpoint.paper)
                    .map(|port| port.center.y),
            );
            rows.sort_unstable();
        }
        for &(index, count) in shared {
            let port = &self.ports[index];
            let rect = if port.endpoint.paper {
                let Some(image) = image else { continue };
                paper_position(port, count, |rect| {
                    badges.reserve_count(rect, Some((image, layout.page)))
                })
            } else if !rows.is_empty() {
                code_position(port, count, editor, &rows)
            } else {
                None
            };
            if let Some(rect) = rect {
                self.counts.push(Label { index, count, rect });
            }
        }
    }
}
