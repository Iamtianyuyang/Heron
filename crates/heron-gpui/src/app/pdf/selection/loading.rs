use super::*;
use std::sync::OnceLock;

type TextResult = Result<Arc<PageText>, String>;

pub(in crate::app) struct TextRequest {
    page: usize,
    result: Arc<OnceLock<TextResult>>,
}

impl PdfViewerState {
    pub(in crate::app) fn request_page_text(
        &mut self,
        page: usize,
    ) -> impl FnOnce() -> TextResult + Send + 'static {
        let cached = self.texts.get(&page).cloned();
        let document = self.document.clone();
        self.text_request.take_if(|job| job.page != page);
        let result = self
            .text_request
            .get_or_insert_with(|| TextRequest {
                page,
                result: Arc::default(),
            })
            .result
            .clone();
        move || {
            if let Some(text) = cached {
                return Ok(text);
            }
            result
                .get_or_init(|| {
                    document
                        .page_text(page)
                        .map(Arc::new)
                        .map_err(|error| error.to_string())
                })
                .clone()
        }
    }
}

impl HeronApp {
    pub(in crate::app) fn prepare_pdf_selection(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let target = self.selection_target();
        let reader = &mut self.pdf_text;
        if reader.target != target {
            reader.target = target;
            reader.epoch = reader.epoch.wrapping_add(1);
            reader.layer = Layer::Waiting;
            reader.bounds.set(None);
            reader.clear();
            if reader.focus.is_focused(window) {
                window.focus(&self.root_focus, cx);
            }
        } else if !reader.focus.is_focused(window) {
            reader.clear();
        }
        let Some(target) = target else { return };
        if reader.loading || !matches!(reader.layer, Layer::Waiting) {
            return;
        }
        let Some(pdf) = self.document.as_mut().and_then(|doc| doc.pdf.as_mut()) else {
            return;
        };
        let read_text = pdf.request_page_text(target.page);
        let epoch = reader.epoch;
        reader.loading = true;
        let task = cx.background_executor().spawn(async move {
            match read_text() {
                Ok(text) => {
                    let selectable = text.has_selectable_text();
                    Some((text, selectable))
                }
                Err(_) => None,
            }
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |app, cx| {
                app.pdf_text.loading = false;
                cx.notify();
                if app.pdf_text.epoch != epoch || app.selection_target() != Some(target) {
                    return;
                }
                let Some(pdf) = app.document.as_mut().and_then(|doc| doc.pdf.as_mut()) else {
                    return;
                };
                let reader = &mut app.pdf_text;
                reader.layer = match result {
                    Some((text, selectable)) => {
                        pdf.insert_text(target.page, text.clone());
                        if selectable {
                            Layer::Ready(text)
                        } else {
                            Layer::Empty
                        }
                    }
                    None => Layer::Failed,
                };
                reader.update_drag();
            });
        })
        .detach();
    }
}
