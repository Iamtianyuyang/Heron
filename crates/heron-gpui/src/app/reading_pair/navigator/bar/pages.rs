use super::*;

#[derive(Clone, Copy)]
enum PageArrow {
    Previous,
    Next,
}

impl PageArrow {
    fn enabled(self, page: usize, count: usize) -> bool {
        match self {
            Self::Previous => page > 0 && page < count,
            Self::Next => page < count.saturating_sub(1),
        }
    }

    fn render(self, pdf: &PdfViewerState, cx: &mut Context<HeronApp>) -> impl IntoElement {
        let (symbol, selector, label, reason) = match self {
            Self::Previous => ("‹", "pdf-prev", "上一页", "已到首页，上一页不可用"),
            Self::Next => ("›", "pdf-next", "下一页", "已到末页，下一页不可用"),
        };
        if self.enabled(pdf.current_page, pdf.document.page_count()) {
            button(
                symbol,
                selector,
                move |app, _, cx| match self {
                    Self::Previous => app.previous_pdf_page(cx),
                    Self::Next => app.next_pdf_page(cx),
                },
                cx,
            )
            .w(px(6. * tokens::GRID))
            .text_size(px(18.))
            .accessibility_id(selector)
            .aria_label(label)
            .into_any_element()
        } else {
            div()
                .id(format!("{selector}-disabled"))
                .accessibility_id(selector)
                .debug_selector(move || selector.to_owned())
                .role(gpui::Role::Button)
                .aria_label(label)
                .aria_description(reason)
                .flex_none()
                .w(px(6. * tokens::GRID))
                .h(px(7. * tokens::GRID))
                .flex()
                .items_center()
                .justify_center()
                .text_color(rgb(tokens::DISABLED))
                .text_size(px(18.))
                .child(symbol)
                .into_any_element()
        }
    }
}

fn page_indicator(
    numbers: &tokens::Numerals,
    label: gpui::SharedString,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id("pdf-page-indicator")
        .debug_selector(|| "pdf-page-indicator".into())
        .role(gpui::Role::Label)
        .aria_label(label.clone())
        .flex_1()
        .min_w(px(0.))
        .font_features(numbers.features())
        .text_size(px(tokens::CAPTION))
        .text_center()
        .truncate()
        .child(label)
}

impl HeronApp {
    pub(super) fn desk_pages(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let pdf = self.document.as_ref()?.pdf.as_ref()?;
        let label = format!("{} / {}", pdf.current_page + 1, pdf.document.page_count());
        let pages = tokens::surface()
            .w(px(layout::PAGE_GROUP))
            .flex_none()
            .debug_selector(|| "desk-page-tools".into())
            .flex()
            .items_center()
            .h(px(7. * tokens::GRID))
            .rounded(px(tokens::CONTROL_RADIUS))
            .bg(rgb(tokens::PANEL))
            .px(px(tokens::GRID * 0.5))
            .child(
                div()
                    .flex_none()
                    .w(px(layout::PAGE_GROUP - tokens::GRID))
                    .flex()
                    .items_center()
                    .child(PageArrow::Previous.render(pdf, cx))
                    .child(page_indicator(&self.numerals, label.into()))
                    .child(PageArrow::Next.render(pdf, cx)),
            );
        Some(pages.into_any_element())
    }

    pub(in crate::app::reading_pair::navigator) fn zoom_group(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        self.document.as_ref()?.pdf.as_ref()?;
        Some(
            tokens::surface()
                .flex_none()
                .debug_selector(|| "desk-zoom-tools".into())
                .flex()
                .items_center()
                .h(px(7. * tokens::GRID))
                .rounded(px(tokens::CONTROL_RADIUS))
                .bg(rgb(tokens::PANEL))
                .px(px(tokens::GRID * 0.5))
                .font_features(self.numerals.features())
                .child(self.pdf_zoom_controls(cx))
                .into_any_element(),
        )
    }

    pub(in crate::app::reading_pair::navigator) fn view_group(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let control = self.stroke_button(cx)?;
        Some(
            tokens::surface()
                .flex_none()
                .debug_selector(|| "desk-view-tools".into())
                .flex()
                .items_center()
                .h(px(7. * tokens::GRID))
                .rounded(px(tokens::CONTROL_RADIUS))
                .bg(rgb(tokens::PANEL))
                .px(px(tokens::GRID * 0.5))
                .child(control)
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::reading_pair::page_loaded;
    use crate::app::tests::{click, pump_visual_until, setup_pdf_project};
    use gpui::TestAppContext;

    #[test]
    fn arrows_follow_available_neighbors() {
        for (page, count, previous, next) in [
            (0, 1, false, false),
            (0, 3, false, true),
            (1, 3, true, true),
            (2, 3, true, false),
        ] {
            assert_eq!(PageArrow::Previous.enabled(page, count), previous);
            assert_eq!(PageArrow::Next.enabled(page, count), next);
        }
    }

    #[gpui::test]
    fn end_arrows_keep_their_slots_and_resume_when_leaving_the_boundary(cx: &mut TestAppContext) {
        let fixture = setup_pdf_project(false);
        let (app, view) =
            cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
        view.simulate_resize(size(px(1920.), px(1080.)));
        app.update_in(view, |app, _, cx| {
            app.open_document("papers/fixture.pdf", cx)
        });
        pump_visual_until(view, &app, |app| page_loaded(app, 0));
        let last = app.read_with(&*view, |app, _| {
            app.document
                .as_ref()
                .unwrap()
                .pdf
                .as_ref()
                .unwrap()
                .document
                .page_count()
                - 1
        });
        let previous = view.debug_bounds("pdf-prev").unwrap();
        let next = view.debug_bounds("pdf-next").unwrap();
        assert_eq!(previous.size.width, px(24.));
        assert_eq!(next.size.width, px(24.));
        for (start, blocked, enabled, target) in [
            (0, "pdf-prev", "pdf-next", 1),
            (last, "pdf-next", "pdf-prev", last - 1),
        ] {
            app.update_in(view, |app, _, cx| assert!(app.go_to_pdf_page(start, cx)));
            view.run_until_parked();
            for (selector, expected) in [(blocked, start), (enabled, target), (blocked, start)] {
                click(view, selector);
                app.read_with(&*view, |app, _| {
                    assert_eq!(
                        app.document
                            .as_ref()
                            .unwrap()
                            .pdf
                            .as_ref()
                            .unwrap()
                            .current_page,
                        expected
                    );
                });
                assert_eq!(view.debug_bounds("pdf-prev"), Some(previous));
                assert_eq!(view.debug_bounds("pdf-next"), Some(next));
            }
        }
    }

    #[test]
    fn page_counter_keeps_inherited_features_and_caption_size() {
        let numbers = tokens::Numerals::new(gpui::FontFeatures::disable_ligatures());
        let mut indicator = page_indicator(&numbers, "8 / 18".into());
        let style = indicator.text_style();
        assert_eq!(style.font_size, Some(px(12.).into()));
        let features = style.font_features.as_ref().unwrap();
        assert_eq!(features.is_calt_enabled(), Some(false));
        assert!(std::sync::Arc::ptr_eq(&features.0, &numbers.features().0));
    }
}
