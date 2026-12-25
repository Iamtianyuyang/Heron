use super::*;

impl HeronApp {
    pub(in crate::app::pdf) fn pdf_page_window(
        &self,
        pdf: &PdfViewerState,
        page: AnyElement,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let count = pdf.document.page_count();
        let mut active = Some(page);
        let mut stack = div().relative().w_full().flex().flex_col();
        for index in (pdf.first_page..count).take(WINDOW) {
            if index > pdf.first_page {
                stack = stack.child(div().flex_none().w_full().aspect_ratio(GAP_RATIO));
            }
            if index == pdf.current_page {
                stack = stack.children(active.take());
                continue;
            }
            let info = pdf.document.pages()[index];
            let preview = div()
                .relative()
                .flex_none()
                .w_full()
                .aspect_ratio(info.width / info.height)
                .bg(rgb(PANEL));
            if let Some(image) = pdf.pages.get(&index) {
                stack = stack.child(
                    preview
                        .id(("pdf-preview", index))
                        .debug_selector(move || format!("pdf-preview-{}", index + 1))
                        .cursor_pointer()
                        .on_click(cx.listener(move |app, _, _, cx| {
                            app.activate_pdf_preview(index, cx);
                        }))
                        .child(
                            img(image.clone())
                                .absolute()
                                .left(px(0.))
                                .top(px(0.))
                                .size_full()
                                .object_fit(gpui::ObjectFit::Fill),
                        ),
                );
            } else {
                stack = stack.child(preview);
            }
        }
        let scroll = self.paired_pdf_scroll().unwrap_or(&pdf.scroll);
        if pdf.first_page + 1 < count {
            stack = stack.child(div().flex_none().h(scroll.bounds().size.height));
        }
        stack.child(self.pdf_neighbors_probe(cx))
    }

    fn pdf_neighbors_probe(&self, cx: &Context<Self>) -> impl IntoElement {
        let generation = self.pdf_generation;
        let entity = cx.weak_entity();
        gpui::canvas(
            move |_, _, cx| {
                let Some(entity) = entity.upgrade() else {
                    return;
                };
                let app = entity.read(cx);
                let Some(pdf) = app.document.as_ref().and_then(|doc| doc.pdf.as_ref()) else {
                    return;
                };
                let scroll = app.paired_pdf_scroll().unwrap_or(&pdf.scroll);
                let position = pdf.position(scroll);
                let (target, pages) =
                    pdf.measure(scroll, app.pdf_zoom.factor(), |layout, position| {
                        let target = layout.after_layout(position, app.pdf_scroll_locked(cx));
                        (target, layout.neighbors(target, pdf.scroll_direction))
                    });
                if target == position
                    && pdf
                        .schedule
                        .neighbors
                        .into_iter()
                        .flatten()
                        .eq(pages.iter().copied())
                {
                    return;
                }
                cx.defer(move |cx| {
                    entity.update(cx, |app, cx| {
                        if generation != app.pdf_generation {
                            return;
                        }
                        let paired = app.paired_pdf_scroll().cloned();
                        let Some(pdf) = app.document.as_mut().and_then(|doc| doc.pdf.as_mut())
                        else {
                            return;
                        };
                        if pdf.position(paired.as_ref().unwrap_or(&pdf.scroll)) != position {
                            return;
                        }
                        if target != position {
                            app.apply_pdf_position(target, 0, cx);
                        } else if pdf.set_pdf_neighbors(&pages) {
                            app.ensure_pdf_page(position.current, cx);
                        }
                    });
                });
            },
            |_, _, _, _| (),
        )
        .absolute()
        .size_full()
    }
}
