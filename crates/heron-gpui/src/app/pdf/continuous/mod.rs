use super::*;
use geometry::{Layout, Position, GAP_RATIO, WINDOW};

mod geometry;
#[cfg(test)]
mod tests;
mod view;

impl PdfViewerState {
    fn position(&self, scroll: &ScrollHandle) -> Position {
        Position {
            first: self.first_page,
            current: self.current_page,
            offset: -f32::from(scroll.offset().y),
        }
    }

    fn measure<Result>(
        &self,
        scroll: &ScrollHandle,
        zoom: f32,
        calculate: impl FnOnce(&Layout, Position) -> Result,
    ) -> Result {
        let size = scroll.bounds().size;
        let layout = Layout {
            count: self.document.page_count(),
            width: zoom::width(size.width, zoom).into(),
            height: size.height.into(),
            inset: zoom::INSET,
            ratio: &|page| {
                let info = self.document.pages()[page];
                info.height / info.width
            },
        };
        calculate(&layout, self.position(scroll))
    }
}

impl HeronApp {
    fn pdf_scroll_locked(&self, cx: &gpui::App) -> bool {
        self.paper_box_active()
            || self.editing_paper_note()
            || self.editor_marked_range.is_some()
            || self
                .component
                .as_ref()
                .is_some_and(|component| component.state.read(cx).is_composing())
    }

    pub(in crate::app) fn scroll_pdf_pages(&mut self, distance: f32, cx: &mut Context<Self>) {
        let Some(pdf) = self.document.as_ref().and_then(|doc| doc.pdf.as_ref()) else {
            return;
        };
        let scroll = self.paired_pdf_scroll().unwrap_or(&pdf.scroll);
        let locked = self.pdf_scroll_locked(cx);
        let target = pdf.measure(scroll, self.pdf_zoom.factor(), |layout, position| {
            layout.scroll(position, distance, locked)
        });
        if target != pdf.position(scroll) {
            self.apply_pdf_position(target, distance.signum() as i8, cx);
        }
    }

    fn apply_pdf_position(&mut self, target: Position, direction: i8, cx: &mut Context<Self>) {
        let paired = self.paired_pdf_scroll().cloned();
        let Some(pdf) = self.document.as_mut().and_then(|doc| doc.pdf.as_mut()) else {
            return;
        };
        let scroll = paired.as_ref().unwrap_or(&pdf.scroll);
        scroll.set_offset(point(scroll.offset().x, px(-target.offset)));
        pdf.first_page = target.first;
        pdf.scroll_direction = direction;
        if pdf.current_page != target.current {
            pdf.current_page = target.current;
            pdf.error = None;
            self.clear_paper_box();
            self.ensure_pdf_page(target.current, cx);
            self.sync_pdf_selection_inner(cx, false);
            self.save_scroll_position(cx);
        }
        cx.notify();
    }

    fn activate_pdf_preview(&mut self, page: usize, cx: &mut Context<Self>) {
        if self.guard_paper_navigation(cx) {
            return;
        }
        let Some(pdf) = self.document.as_ref().and_then(|doc| doc.pdf.as_ref()) else {
            return;
        };
        let scroll = self.paired_pdf_scroll().unwrap_or(&pdf.scroll);
        let mut target = pdf.position(scroll);
        if !pdf.pages.contains_key(&page)
            || !(target.first..target.first + WINDOW).contains(&page)
            || page == target.current
        {
            return;
        }
        target.current = page;
        self.apply_pdf_position(target, 0, cx);
    }
}
