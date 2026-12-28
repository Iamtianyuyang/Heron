use super::*;

type Rect = Bounds<Pixels>;
const GAP: f32 = 8.;

pub(super) fn sheet_bounds(image: &RenderImage, width: Pixels) -> Rect {
    let pixels = image.size(0);
    let height = width * (pixels.height.0 as f32 / pixels.width.0.max(1) as f32);
    Rect::new(Point::default(), size(width, height))
}

pub(super) struct Places<'a> {
    image: &'a RenderImage,
    sheet: Rect,
    occupied: Vec<Rect>,
    zoom: f32,
}

pub(in crate::app::reading_pair::margins) fn frame(sheet: Rect, area: &PageArea) -> Rect {
    let position = |x: u32, y: u32| {
        point(
            sheet.left() + sheet.size.width * (x as f32 / SCALE),
            sheet.top() + sheet.size.height * (y as f32 / SCALE),
        )
    };
    Rect::from_corners(
        position(area.left, area.top),
        position(area.right, area.bottom),
    )
}

impl<'a> Places<'a> {
    pub(super) fn new(
        app: &HeronApp,
        image: &'a RenderImage,
        width: Pixels,
        saved: &[Card],
    ) -> Self {
        // Use the fitted sheet as a stable coordinate system when zooming in.
        let zoom = app.pdf_zoom.factor().max(1.);
        let width = width * zoom.recip();
        let sheet = sheet_bounds(image, width);
        let mut occupied: Vec<_> = app
            .page_frames()
            .map(|(area, _, _)| frame(sheet, area))
            .collect();
        occupied.extend(saved.iter().map(|card| {
            Rect::new(
                point(width * card.origin.x, sheet.size.height * card.origin.y),
                size(width * card.width, card.height * zoom.recip()),
            )
        }));
        Self {
            image,
            sheet,
            occupied,
            zoom,
        }
    }

    fn free(&self, rect: Rect) -> bool {
        rect.is_contained_within(&self.sheet)
            && !self.occupied.iter().any(|other| other.intersects(&rect))
    }

    fn reserve(&mut self, rect: Rect) -> Point<f32> {
        self.occupied.push(rect);
        point(
            rect.left() / self.sheet.size.width,
            rect.top() / self.sheet.size.height,
        )
    }

    pub(super) fn near(
        &mut self,
        area: &PageArea,
        fraction: f32,
        height: Pixels,
        cache: &mut [Option<bool>; 22],
    ) -> Option<Point<f32>> {
        let anchor = frame(self.sheet, area);
        let width = self.sheet.size.width * fraction;
        let height = height * self.zoom.recip();
        let size = size(width, height);
        let gap = px(GAP);
        // GPUI excludes the bottom-right corner in bounds containment.
        let right = self.sheet.right() - px(1.);
        let limit = right - width - gap;
        if limit < gap {
            return None;
        }
        let x = anchor.left().clamp(gap, limit);
        let above = anchor.top() - height - px(24.);
        let below = anchor.bottom() + px(16.);
        // Short labels for the first section can share the clear page header.
        let header = (anchor.top() < self.sheet.size.height * 0.25 && width <= px(144.))
            .then_some(point(x, gap));
        for origin in header.into_iter().chain([
            point(x, above),
            point(anchor.left() - width - px(16.), anchor.top()),
            point(x, below),
            point(anchor.right() + px(20.), anchor.top()),
        ]) {
            let rect = Rect::new(origin, size);
            let padded = rect.dilate(gap);
            if self.free(padded) && anchors::blank_paper(self.image, self.sheet, padded) {
                return Some(self.reserve(rect));
            }
        }
        let mut nearest = None;
        let mut distance = f32::INFINITY;
        for (index, cached) in cache.iter_mut().enumerate() {
            let origin = point(
                if index % 2 == 0 { gap } else { limit },
                gap + self.sheet.size.height * ((index / 2) as f32 * 0.09),
            );
            let rect = Rect::new(origin, size);
            let padded = rect.dilate(gap);
            let delta = rect.center() - anchor.center();
            let cost = f32::from(delta.x).hypot(delta.y.into());
            if cost >= distance || !self.free(padded) {
                continue;
            }
            // A clear maximum-width slot is also safe for every shorter note.
            let mut full = padded;
            full.size.width = px(204. + 2. * GAP).min(self.sheet.size.width);
            if index % 2 == 1 {
                full.origin.x = right - full.size.width;
            }
            full.size.height = px(HEIGHT + 2. * GAP);
            if (padded.size.width <= full.size.width
                && padded.size.height <= full.size.height
                && *cached
                    .get_or_insert_with(|| anchors::blank_paper(self.image, self.sheet, full)))
                || anchors::blank_paper(self.image, self.sheet, padded)
            {
                nearest = Some(rect);
                distance = cost;
            }
        }
        nearest.map(|rect| self.reserve(rect))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nearby_notes_avoid_print_and_other_cards_and_respect_content_width() {
        let mut pixels = image::RgbaImage::from_pixel(500, 700, image::Rgba([255; 4]));
        pixels.put_pixel(220, 300, image::Rgba([0, 0, 0, 255]));
        let image = RenderImage::new([image::Frame::new(pixels)]);
        let sheet = Rect::new(Point::default(), size(px(500.), px(700.)));
        let area = PageArea {
            page: 1,
            left: 400_000,
            top: 500_000,
            right: 600_000,
            bottom: 600_000,
            digest: String::new(),
        };
        let mut places = Places {
            image: &image,
            sheet,
            occupied: vec![frame(sheet, &area)],
            zoom: 1.,
        };
        let mut cache = [None; 22];
        let width = f32::from(note_width(px(46.), px(500.)));
        assert_eq!(width, 120.);
        assert_eq!(note_width(px(600.), px(500.)), px(220.));
        let left = places
            .near(&area, width / 500., px(HEIGHT), &mut cache)
            .unwrap();
        assert!(left.x < 0.4 && left.y == 0.5);
        let next = places
            .near(&area, width / 500., px(HEIGHT), &mut cache)
            .unwrap();
        assert!(next.y > 0.6);
        places.occupied.push(sheet);
        assert!(places
            .near(&area, width / 500., px(HEIGHT), &mut cache)
            .is_none());
    }

    #[test]
    fn second_full_note_fits_the_right_side_of_a_clear_page_header() {
        let mut pixels = image::RgbaImage::from_pixel(600, 800, image::Rgba([255; 4]));
        for y in 80..800 {
            for x in [90, 510] {
                pixels.put_pixel(x, y, image::Rgba([0, 0, 0, 255]));
            }
        }
        let image = RenderImage::new([image::Frame::new(pixels)]);
        let sheet = sheet_bounds(&image, px(600.));
        let area = PageArea {
            page: 1,
            left: 160_000,
            top: 450_000,
            right: 840_000,
            bottom: 500_000,
            digest: String::new(),
        };
        let mut places = Places {
            image: &image,
            sheet,
            occupied: vec![frame(sheet, &area)],
            zoom: 1.,
        };
        let mut cache = [None; 22];
        let first = places.near(&area, 0.44, px(56.), &mut cache).unwrap();
        let second = places.near(&area, 0.44, px(56.), &mut cache).unwrap();
        assert!((first.x - second.x).abs() > 0.44 && first.y == second.y);
    }
}
