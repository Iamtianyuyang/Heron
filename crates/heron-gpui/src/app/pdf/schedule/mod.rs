use super::*;

#[cfg(test)]
mod tests;

#[derive(Default)]
pub(in crate::app) struct Schedule {
    anchor: usize,
    pub(super) neighbors: [Option<usize>; 2],
    failed: Vec<Request>,
}

impl PdfViewerState {
    pub(super) fn sync_anchor(&mut self) {
        if self.schedule.anchor != self.current_page {
            self.schedule = Schedule {
                anchor: self.current_page,
                ..Default::default()
            };
            self.error = None;
        }
    }

    pub(in crate::app) fn set_pdf_neighbors(&mut self, pages: &[usize]) -> bool {
        self.sync_anchor();
        let mut neighbors = [None; 2];
        for &page in pages {
            if page >= self.document.page_count()
                || page == self.current_page
                || page.abs_diff(self.current_page) > 2
                || neighbors[0] == Some(page)
            {
                continue;
            }
            if neighbors[0].is_none() {
                neighbors[0] = Some(page);
            } else {
                neighbors[1] = Some(page);
                break;
            }
        }
        let changed = neighbors != self.schedule.neighbors;
        self.schedule.neighbors = neighbors;
        changed
    }

    pub(super) fn requests(&self) -> [Option<Request>; 3] {
        let current = self.request(self.current_page);
        let [first, second] = self.schedule.neighbors;
        let mut requests = [
            current,
            first.and_then(|page| self.request(page)),
            second.and_then(|page| self.request(page)),
        ];
        if first.is_none() {
            return requests;
        }
        let pixels = |request: Request| {
            let (width, height) = request.dimensions(&self.document);
            u64::from(width) * u64::from(height)
        };
        let preview_pixels = self.pages.get(&self.current_page).map_or(0, |image| {
            let size = image.size(0);
            size.width.0 as u64 * size.height.0 as u64
        });
        let reserved = current
            .map_or(0, pixels)
            .max(preview_pixels)
            .min(PAGE_PIXELS);
        let room = CACHE_PIXELS - reserved;
        let reduce = requests[1..]
            .iter()
            .flatten()
            .copied()
            .map(pixels)
            .sum::<u64>()
            > room;
        for request in requests[1..].iter_mut().flatten() {
            if pixels(*request) <= room / 2 {
                continue;
            }
            let info = self.document.pages()[request.page];
            let limited = Request {
                page: request.page,
                scale: scale_with_budget(info, self.raster_width, room / 2),
            };
            if reduce || self.matches_cache(limited) {
                *request = limited;
            }
        }
        requests
    }

    pub(in crate::app) fn failed_page_request(&self) -> Option<Request> {
        self.error.as_ref()?;
        let current = self.request(self.current_page)?;
        self.schedule.failed.contains(&current).then_some(current)
    }

    pub(super) fn retry_failed_page(&mut self, request: Request) -> bool {
        if self.failed_page_request() != Some(request) {
            return false;
        }
        self.schedule.failed.retain(|failed| *failed != request);
        self.error = None;
        true
    }

    pub(super) fn next_request(&mut self) -> Option<Request> {
        self.sync_anchor();
        let requests = self.requests();
        self.schedule
            .failed
            .retain(|failed| requests.contains(&Some(*failed)));
        if !self
            .schedule
            .failed
            .iter()
            .any(|failed| failed.page == self.current_page)
        {
            self.error = None;
        }
        requests
            .into_iter()
            .flatten()
            .find(|request| !self.cached(*request) && !self.schedule.failed.contains(request))
    }

    pub(super) fn finish_request(
        &mut self,
        request: Request,
        result: Result<Arc<RenderImage>, String>,
        cx: &mut gpui::App,
    ) -> bool {
        self.sync_anchor();
        let current = self.current_page == request.page;
        let wanted = self.requests().contains(&Some(request));
        let preview = current && !self.pages.contains_key(&request.page) && result.is_ok();
        if !wanted && !preview {
            return false;
        }
        let result = result.and_then(|image| {
            if request.matches(&self.document, &image) {
                Ok(image)
            } else {
                Err("PDF 渲染尺寸不符".to_string())
            }
        });
        match result {
            Ok(image) => {
                self.insert_page(request.page, image, cx);
                if current {
                    self.error = None;
                }
                true
            }
            Err(error) if wanted => {
                self.schedule.failed.push(request);
                if current {
                    self.error = Some(format!("第 {} 页渲染失败：{error}", request.page + 1));
                }
                current
            }
            Err(_) => false,
        }
    }
}
