use super::*;
use crate::app::tests::{pump_visual_until, setup_pdf_project};
use gpui::TestAppContext;

fn viewer() -> PdfViewerState {
    let fixture = setup_pdf_project(false);
    let document = PdfDocument::open(fixture.project.join("papers/fixture.pdf")).unwrap();
    PdfViewerState::new(document)
}

fn raster(pdf: &PdfViewerState, request: Request) -> Arc<RenderImage> {
    let (width, height) = request.dimensions(&pdf.document);
    Arc::new(RenderImage::new([image::Frame::new(
        image::RgbaImage::new(width, height),
    )]))
}

#[test]
fn demand_is_ordered_bounded_and_reset_when_jumping() {
    let mut pdf = viewer();
    assert!(!pdf.set_pdf_neighbors(&[0, 3, usize::MAX]));
    assert!(pdf.set_pdf_neighbors(&[0, 2, 2, 1]));
    assert!(!pdf.set_pdf_neighbors(&[2, 1]));
    let pages = pdf.requests().map(|request| request.map(|item| item.page));
    assert_eq!(pages, [Some(0), Some(2), Some(1)]);
    pdf.current_page = pdf.document.page_count() - 1;
    let current = pdf.current_page;
    assert_eq!(pdf.next_request().unwrap().page, current);
    assert_eq!(pdf.requests()[1..], [None, None]);
    assert!(pdf.set_pdf_neighbors(&[current + 1, current - 1, current - 2]));
    assert_eq!(pdf.requests()[1].unwrap().page, current - 1);
}

#[gpui::test]
fn high_zoom_converges_without_evicting_the_anchor_or_upgrading_on_every_scroll(
    cx: &mut TestAppContext,
) {
    let mut pdf = viewer();
    pdf.raster_width = Some(40_000);
    pdf.set_pdf_neighbors(&[1]);
    cx.update(|cx| {
        for page in [0, 1] {
            let request = pdf.next_request().unwrap();
            assert_eq!(request.page, page);
            assert_eq!(Some(request), pdf.request(page));
            pdf.finish_request(request, Ok(raster(&pdf, request)), cx);
        }
        let anchor = Arc::downgrade(&pdf.pages[&0]);
        pdf.set_pdf_neighbors(&[1, 2]);
        for _ in 0..2 {
            let request = pdf.next_request().unwrap();
            assert_ne!(request.page, 0);
            pdf.finish_request(request, Ok(raster(&pdf, request)), cx);
            assert!(pdf.cached_pixels() <= CACHE_PIXELS);
        }
        assert!(pdf.next_request().is_none());
        assert_eq!(pdf.pages.len(), 3);
        assert!(anchor.upgrade().is_some());
        for pages in [&[1][..], &[2, 1], &[2], &[1, 2]] {
            pdf.set_pdf_neighbors(pages);
            assert!(pdf.next_request().is_none());
        }
        pdf.current_page = 1;
        pdf.set_pdf_neighbors(&[2, 0]);
        assert_eq!(pdf.next_request(), pdf.request(1));
    });
}

#[gpui::test]
fn stale_results_and_neighbor_errors_cannot_publish_to_the_current_page(cx: &mut TestAppContext) {
    let mut pdf = viewer();
    pdf.raster_width = Some(48);
    let old = pdf.next_request().unwrap();
    pdf.current_page = 3;
    pdf.set_pdf_neighbors(&[4, 2]);
    cx.update(|cx| {
        assert!(!pdf.finish_request(old, Ok(raster(&pdf, old)), cx));
        assert!(!pdf.finish_request(old, Err("obsolete".into()), cx));
        assert!(pdf.pages.is_empty());
        assert!(pdf.error.is_none());
        let current = pdf.next_request().unwrap();
        assert!(pdf.finish_request(current, Err("current".into()), cx));
        let neighbor = pdf.next_request().unwrap();
        assert_eq!(neighbor.page, 4);
        assert!(!pdf.finish_request(neighbor, Err("neighbor".into()), cx));
        let last = pdf.next_request().unwrap();
        assert_eq!(last.page, 2);
        assert!(pdf.finish_request(last, Ok(raster(&pdf, last)), cx));
        assert!(pdf.error.as_deref().unwrap().contains("current"));
        assert!(pdf.next_request().is_none());
        pdf.raster_width = Some(96);
        assert_eq!(pdf.next_request(), pdf.request(3));
    });
}

#[gpui::test]
fn retrying_the_active_page_keeps_neighbor_failures_and_demand(cx: &mut TestAppContext) {
    let mut pdf = viewer();
    pdf.raster_width = Some(48);
    pdf.set_pdf_neighbors(&[1, 2]);
    cx.update(|cx| {
        let active = pdf.next_request().unwrap();
        assert!(pdf.finish_request(active, Err("active".into()), cx));
        let neighbor = pdf.next_request().unwrap();
        assert!(!pdf.finish_request(neighbor, Err("neighbor".into()), cx));
        let remaining = pdf.next_request().unwrap();
        assert!(!pdf.retry_failed_page(neighbor));
        assert!(pdf.error.as_deref().unwrap().contains("active"));
        assert!(pdf.retry_failed_page(active));
        assert!(!pdf.retry_failed_page(active));
        assert!(pdf.error.is_none());
        assert!(pdf.finish_request(remaining, Ok(raster(&pdf, remaining)), cx));
        assert_eq!(pdf.next_request(), Some(active));
        assert!(pdf.finish_request(active, Ok(raster(&pdf, active)), cx));
        assert!(pdf.next_request().is_none());
        assert_eq!(pdf.schedule.neighbors, [Some(1), Some(2)]);
    });
}

#[gpui::test]
fn returning_to_the_cached_size_clears_a_failed_zoom_without_retrying(cx: &mut TestAppContext) {
    let mut pdf = viewer();
    pdf.raster_width = Some(64);
    cx.update(|cx| {
        let preview = pdf.next_request().unwrap();
        pdf.raster_width = Some(256);
        assert!(pdf.finish_request(preview, Ok(raster(&pdf, preview)), cx));
        let enlarged = pdf.next_request().unwrap();
        assert!(pdf.finish_request(enlarged, Ok(raster(&pdf, preview)), cx));
        assert!(pdf.next_request().is_none());
        assert!(pdf.error.is_some());
        pdf.raster_width = Some(64);
        assert!(pdf.next_request().is_none());
        assert!(pdf.error.is_none());
        assert!(pdf.matches_cache(preview));
        pdf.raster_width = Some(256);
        assert_eq!(pdf.next_request(), Some(enlarged));
    });
}

#[gpui::test]
fn crossing_a_busy_neighbor_reissues_the_same_visible_demand(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    view.simulate_resize(size(px(1920.), px(680.)));
    app.update_in(view, |app, _, cx| {
        app.open_document("papers/fixture.pdf", cx)
    });
    pump_visual_until(view, &app, |app| {
        app.document
            .as_ref()
            .and_then(|doc| doc.pdf.as_ref())
            .is_some_and(|pdf| {
                pdf.pages.contains_key(&0) && pdf.raster_width.is_some() && !app.pdf_render_busy
            })
    });
    let last = app.update_in(view, |app, _, cx| {
        let pdf = app.document.as_ref().unwrap().pdf.as_ref().unwrap();
        let last = pdf.document.page_count() - 1;
        assert!(app.go_to_pdf_page(last - 2, cx));
        last
    });
    pump_visual_until(view, &app, |app| {
        let pdf = app.document.as_ref().unwrap().pdf.as_ref().unwrap();
        pdf.pages.contains_key(&(last - 2)) && !app.pdf_render_busy
    });
    let page = view.debug_bounds("pdf-page").unwrap();
    let scroll = view.debug_bounds("pdf-scroll").unwrap();
    let distance = (page.size.height + page.size.width / 64.) * 2. - scroll.size.height * 0.2;
    app.update_in(view, |app, _, cx| {
        let pdf = app.document.as_mut().unwrap().pdf.as_mut().unwrap();
        assert!(pdf.set_pdf_neighbors(&[last - 1]));
        app.ensure_pdf_page(last - 2, cx);
        assert!(app.pdf_render_busy);
        app.scroll_pdf_pages(f32::from(distance), cx);
        let pdf = app.document.as_ref().unwrap().pdf.as_ref().unwrap();
        assert_eq!(pdf.current_page, last);
        assert_eq!(pdf.schedule.neighbors, [None, None]);
        assert_eq!(pdf.rendering.unwrap().page, last - 1);
    });
    pump_visual_until(view, &app, |app| {
        let pdf = app.document.as_ref().unwrap().pdf.as_ref().unwrap();
        !app.pdf_render_busy
            && pdf.pages.contains_key(&last)
            && pdf.pages.contains_key(&(last - 1))
            && pdf.schedule.neighbors == [Some(last - 1), None]
    });
}
