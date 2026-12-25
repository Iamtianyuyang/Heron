use super::*;
use heron_pdf::PageInfo;

mod cache;
pub(super) mod continuous;
mod recovery;
mod schedule;
pub(super) mod selection;
#[cfg(test)]
mod tests;
pub(super) mod zoom;

pub(super) use schedule::Schedule;

const PAGE_PIXELS: u64 = 8 * 1024 * 1024;
const CACHE_PIXELS: u64 = 2 * PAGE_PIXELS;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Request {
    page: usize,
    scale: f32,
}

fn raster_width(width: f32, dpi: f32) -> u32 {
    (width * dpi.max(2.)).round() as u32
}

fn render_scale(info: PageInfo, width: Option<u32>) -> f32 {
    scale_with_budget(info, width, PAGE_PIXELS)
}

fn scale_with_budget(info: PageInfo, width: Option<u32>, budget: u64) -> f32 {
    let target = width.map_or(RenderOptions::default().scale, |pixels| {
        pixels as f32 / info.width
    });
    let max_side = heron_pdf::DEFAULT_MAX_RENDER_SIDE - 1;
    let area = (budget - 2 * u64::from(max_side)) as f32;
    target
        .min(max_side as f32 / info.width.max(info.height))
        .min((area / (info.width * info.height)).sqrt())
}

impl PdfViewerState {
    fn request(&self, page: usize) -> Option<Request> {
        let info = self.document.page(page).ok()?;
        Some(Request {
            page,
            scale: render_scale(info, self.raster_width),
        })
    }
}

impl HeronApp {
    pub(super) fn pdf_width_probe(&self, cx: &Context<Self>) -> impl IntoElement {
        let generation = self.pdf_generation;
        let entity = cx.weak_entity();
        gpui::canvas(
            move |bounds, window, cx| {
                let width = raster_width(bounds.size.width.into(), window.scale_factor());
                if width == 0 {
                    return;
                }
                let Some(app) = entity.upgrade() else {
                    return;
                };
                if app
                    .read(cx)
                    .document
                    .as_ref()
                    .and_then(|doc| doc.pdf.as_ref())
                    .is_some_and(|pdf| pdf.raster_width == Some(width))
                {
                    return;
                }
                cx.defer(move |cx| {
                    app.update(cx, |app, cx| {
                        if generation != app.pdf_generation {
                            return;
                        }
                        if let Some(pdf) = app.document.as_mut().and_then(|doc| doc.pdf.as_mut()) {
                            pdf.raster_width = Some(width);
                            let page = pdf.current_page;
                            app.ensure_pdf_page(page, cx);
                        }
                    });
                });
            },
            |_, _, _, _| (),
        )
        .absolute()
        .size_full()
    }

    pub(super) fn ensure_pdf_page(&mut self, page: usize, cx: &mut Context<Self>) {
        let Some(document) = &mut self.document else {
            return;
        };
        let Some(pdf) = &mut document.pdf else {
            return;
        };
        if page != pdf.current_page {
            return;
        }
        if self.pdf_render_busy {
            pdf.sync_anchor();
            return;
        }
        let had_error = pdf.error.is_some();
        let next = pdf.next_request();
        if had_error && pdf.error.is_none() {
            cx.notify();
        }
        let Some(request) = next else {
            return;
        };
        self.pdf_render_busy = true;
        pdf.rendering = Some(request);
        let pdf_document = pdf.document.clone();
        let path = document.path.clone();
        let generation = self.pdf_generation;
        let task = cx.background_executor().spawn(async move {
            let options = RenderOptions {
                scale: request.scale,
                max_pixels: PAGE_PIXELS,
                ..Default::default()
            };
            pdf_document
                .render_page(request.page, options)
                .map_err(|error| error.to_string())
                .and_then(rendered_page_image)
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                this.pdf_render_busy = false;
                let Some(document) = &mut this.document else {
                    return;
                };
                let Some(pdf) = &mut document.pdf else {
                    return;
                };
                if generation == this.pdf_generation
                    && document.path == path
                    && pdf.rendering.take() == Some(request)
                    && pdf.finish_request(request, result, cx)
                {
                    cx.notify();
                }
                let current = pdf.current_page;
                this.ensure_pdf_page(current, cx);
            });
        })
        .detach();
    }
}
