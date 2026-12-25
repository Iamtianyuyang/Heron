use super::*;

impl Request {
    pub(super) fn dimensions(self, document: &PdfDocument) -> (u32, u32) {
        let info = document.pages()[self.page];
        (
            (info.width * self.scale) as u32,
            (info.height * self.scale) as u32,
        )
    }

    pub(super) fn matches(self, document: &PdfDocument, image: &RenderImage) -> bool {
        let pixels = image.size(0);
        self.dimensions(document) == (pixels.width.0 as u32, pixels.height.0 as u32)
    }
}

impl PdfViewerState {
    fn touch_page(&mut self, page: usize) {
        self.page_lru.retain(|cached| *cached != page);
        self.page_lru.push_back(page);
    }

    pub(super) fn matches_cache(&self, request: Request) -> bool {
        self.pages
            .get(&request.page)
            .is_some_and(|image| request.matches(&self.document, image))
    }

    pub(super) fn cached(&mut self, request: Request) -> bool {
        if !self.matches_cache(request) {
            return false;
        }
        self.touch_page(request.page);
        true
    }

    pub(super) fn insert_page(&mut self, page: usize, image: Arc<RenderImage>, cx: &mut gpui::App) {
        self.touch_page(page);
        if let Some(previous) = self.pages.insert(page, image) {
            cx.drop_image(previous, None);
        }
        while self.page_lru.len() > PDF_CACHE_LIMIT || self.cached_pixels() > CACHE_PIXELS {
            let requests = self.requests();
            let candidate = self
                .page_lru
                .iter()
                .copied()
                .filter(|cached| *cached != self.current_page && *cached != page)
                .min_by_key(|cached| {
                    requests
                        .iter()
                        .flatten()
                        .find(|request| request.page == *cached)
                        .map(|request| self.matches_cache(*request))
                });
            let Some(oldest) = candidate else {
                break;
            };
            self.page_lru.retain(|cached| *cached != oldest);
            if let Some(evicted) = self.pages.remove(&oldest) {
                cx.drop_image(evicted, None);
            }
        }
    }

    pub(super) fn cached_pixels(&self) -> u64 {
        self.pages
            .values()
            .map(|image| {
                let size = image.size(0);
                size.width.0 as u64 * size.height.0 as u64
            })
            .sum()
    }
}
