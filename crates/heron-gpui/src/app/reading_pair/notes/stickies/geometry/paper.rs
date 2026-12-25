use super::*;

const PAGE_UNITS: u32 = 1_000_000;

pub(super) struct Paper {
    pub(super) target: Target,
    digest: String,
    page: u32,
    count: u32,
    bounds: Bounds<Pixels>,
    scroll: Point<Pixels>,
    viewport: Bounds<Pixels>,
    zoom: f32,
}

fn document_page(app: &HeronApp) -> Option<(&str, u32, u32)> {
    let document = app.document.as_ref()?;
    let pdf = document.pdf.as_ref()?;
    let digest = document.pdf_digest.as_deref()?;
    if !document.is_pdf
        || document.error.is_some()
        || pdf.error.is_some()
        || !pdf.pages.contains_key(&pdf.current_page)
        || !digest_valid(digest)
    {
        return None;
    }
    let count = u32::try_from(pdf.document.page_count()).ok()?;
    let page = u32::try_from(pdf.current_page).ok()?.checked_add(1)?;
    (page <= count).then_some((digest, page, count))
}

impl Paper {
    fn measure(
        app: &HeronApp,
        bounds: Bounds<Pixels>,
        visible: Bounds<Pixels>,
        window: &mut Window,
        collecting: bool,
    ) -> Option<Self> {
        let (digest, page, count) = document_page(app)?;
        let scroll = app.sticky_paper_scroll()?;
        let viewport = scroll.bounds();
        let area = bounds.intersect(&visible).intersect(&viewport);
        Some(Self {
            target: Target::new(area, window, collecting)?,
            digest: digest.to_owned(),
            page,
            count,
            bounds,
            scroll: scroll.offset(),
            viewport,
            zoom: app.pdf_zoom.factor(),
        })
    }

    fn current(&self, app: &HeronApp) -> bool {
        document_page(app) == Some((self.digest.as_str(), self.page, self.count))
            && (app.reading_pair.is_none() || app.paper_page_bounds() == Some(self.bounds))
            && app.pdf_zoom.factor() == self.zoom
            && app.sticky_paper_scroll().is_some_and(|scroll| {
                scroll.bounds() == self.viewport && scroll.offset() == self.scroll
            })
    }

    pub(super) fn hit(&self, app: &HeronApp, position: Point<Pixels>) -> Option<StickyAnchor> {
        if !self.current(app) || !self.target.visible.contains(&position) {
            return None;
        }
        let offset = position - self.bounds.origin;
        let anchor = StickyAnchor::Paper {
            path: app.document.as_ref()?.path.clone(),
            digest: self.digest.clone(),
            page: self.page,
            page_count: self.count,
            x_ppm: (offset.x / self.bounds.size.width * PAGE_UNITS as f32).round() as u32,
            y_ppm: (offset.y / self.bounds.size.height * PAGE_UNITS as f32).round() as u32,
        };
        self.pin(app, &anchor)?;
        Some(anchor)
    }

    pub(super) fn pin(&self, app: &HeronApp, anchor: &StickyAnchor) -> Option<Point<Pixels>> {
        let StickyAnchor::Paper {
            page, x_ppm, y_ppm, ..
        } = *anchor
        else {
            return None;
        };
        if !self.current(app) || page != self.page || !app.sticky_matches(anchor) {
            return None;
        }
        let position = self.bounds.origin
            + point(
                self.bounds.size.width * (x_ppm as f32 / PAGE_UNITS as f32),
                self.bounds.size.height * (y_ppm as f32 / PAGE_UNITS as f32),
            );
        self.target.visible.contains(&position).then_some(position)
    }
}

impl HeronApp {
    fn sticky_paper_scroll(&self) -> Option<&gpui::ScrollHandle> {
        self.paired_pdf_scroll()
            .or_else(|| Some(&self.document.as_ref()?.pdf.as_ref()?.scroll))
    }

    pub(in crate::app) fn record_sticky_paper(
        &self,
        page: Bounds<Pixels>,
        visible: Bounds<Pixels>,
        window: &mut Window,
    ) {
        let mut slot = self.sticky_geometry().frame.borrow_mut();
        if let Some(frame) = slot.as_mut().filter(|frame| !frame.ready) {
            frame.paper = Paper::measure(self, page, visible, window, frame.collecting);
        }
    }
}
