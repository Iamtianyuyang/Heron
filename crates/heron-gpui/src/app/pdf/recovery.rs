use super::*;

mod view;

impl HeronApp {
    pub(in crate::app) fn pdf_open_error(&self) -> Option<&str> {
        let paper = self.document.as_ref()?;
        if paper.is_pdf && paper.pdf.is_none() {
            paper.error.as_deref()
        } else {
            None
        }
    }

    pub(in crate::app) fn retry_pdf(
        &mut self,
        generation: u64,
        request: Option<Request>,
        cx: &mut Context<Self>,
    ) {
        if generation != self.pdf_generation
            || self.paper_action_guard(cx).is_some()
            || self.guard_paper_navigation(cx)
        {
            return;
        }
        if let Some(request) = request {
            let Some(pdf) = self.document.as_mut().and_then(|paper| paper.pdf.as_mut()) else {
                return;
            };
            if pdf.retry_failed_page(request) {
                self.ensure_pdf_page(request.page, cx);
                cx.notify();
            }
            return;
        }
        if self.pdf_open_error().is_none() {
            return;
        }
        let Some(paper) = &mut self.document else {
            return;
        };
        let path = paper.path.clone();
        paper.error = None;
        self.pdf_generation = self.pdf_generation.wrapping_add(1);
        self.status = Status {
            tone: Tone::Info,
            message: format!("正在重新打开 PDF · {path}"),
        };
        self.open_pdf(path, cx);
        cx.notify();
    }
}
