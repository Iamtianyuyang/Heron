use crate::app::tests::{click, pump_visual_until, setup_pdf_project};
use gpui::{Modifiers, MouseButton, TestAppContext};

use super::*;

#[test]
fn rendered_page_reuses_rgba_storage_as_gpui_bgra() {
    let page = RenderedPage {
        page_index: 0,
        width: 2,
        height: 1,
        rgba: vec![0, 0, 255, 255, 93, 51, 17, 127],
    };
    let allocation = page.rgba.as_ptr();
    let image = rendered_page_image(page).unwrap();
    let bytes = image.as_bytes(0).unwrap();
    assert_eq!(bytes, &[255, 0, 0, 255, 17, 51, 93, 127]);
    assert_eq!(bytes.as_ptr(), allocation);
}

#[test]
fn rendered_page_rejects_short_and_oversized_rgba_buffers() {
    for length in [7, 9, 12] {
        let page = RenderedPage {
            page_index: 0,
            width: 2,
            height: 1,
            rgba: vec![0; length],
        };
        assert!(rendered_page_image(page).is_err(), "length {length}");
    }
}

#[gpui::test]
fn late_pdf_open_cannot_replace_the_same_path_in_another_project(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let other = crate::app::tests::setup_project();
    let path = "papers/fixture.pdf";
    let other_root = std::fs::canonicalize(&other.project).unwrap();
    let app = cx.new(|cx| HeronApp::new(Some(fixture.project.clone()), fixture.data.clone(), cx));
    cx.run_until_parked();
    let failure = app.update(cx, |app, cx| {
        app.open_document(path, cx);
        let generation = app.pdf_generation;
        assert!(app.document.as_ref().unwrap().error.is_none());
        app.load_project(other.project.clone(), cx);
        assert_eq!(app.session.as_ref().unwrap().root(), other_root);
        app.open_document(path, cx);
        assert_ne!(generation, app.pdf_generation);
        let current = app.pdf_generation;
        app.retry_pdf(generation, None, cx);
        assert_eq!(app.pdf_generation, current);
        app.document.as_ref().unwrap().error.clone().unwrap()
    });
    cx.run_until_parked();
    app.read_with(cx, |app, _| {
        let paper = app.document.as_ref().unwrap();
        assert_eq!(paper.path, path);
        assert_eq!(paper.error.as_ref(), Some(&failure));
        assert!(paper.pdf.is_none() && paper.pdf_digest.is_none());
    });
}

#[test]
fn raster_size_tracks_scale_and_stays_within_limits() {
    let letter = PageInfo {
        width: 612.,
        height: 792.,
    };
    for (dpi, expected) in [(1., 1854), (1.5, 1854), (2., 1854), (2.5, 2318)] {
        let width = raster_width(927., dpi);
        assert_eq!(width, expected);
        let scale = render_scale(letter, Some(width));
        assert!((letter.width * scale - expected as f32).abs() < 0.01);
    }
    for info in [
        letter,
        PageInfo {
            width: 1.,
            height: 100.,
        },
        PageInfo {
            width: 100.,
            height: 1.,
        },
    ] {
        let scale = render_scale(info, Some(40_000));
        let width = (info.width * scale).ceil() as u64;
        let height = (info.height * scale).ceil() as u64;
        assert!(width * height <= PAGE_PIXELS);
        assert!(width.max(height) <= u64::from(heron_pdf::DEFAULT_MAX_RENDER_SIDE));
    }
}

#[gpui::test]
fn page_cache_evicts_by_pixel_budget_and_releases_replacements(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let document = PdfDocument::open(fixture.project.join("papers/fixture.pdf")).unwrap();
    let mut pdf = PdfViewerState::new(document);
    cx.update(|cx| {
        let image = || {
            Arc::new(RenderImage::new([image::Frame::new(
                image::RgbaImage::new(2048, 3072),
            )]))
        };
        pdf.insert_page(0, image(), cx);
        let first = Arc::downgrade(&pdf.pages[&0]);
        pdf.insert_page(0, image(), cx);
        assert!(first.upgrade().is_none());
        let replacement = Arc::downgrade(&pdf.pages[&0]);
        for page in 1..=2 {
            pdf.current_page = page;
            pdf.insert_page(page, image(), cx);
        }
        assert_eq!(pdf.page_lru, [1, 2]);
        assert_eq!(pdf.pages.len(), 2);
        assert!(replacement.upgrade().is_none());
    });
}

#[gpui::test]
fn raster_follows_the_paired_page_width(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let (app, cx) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    cx.simulate_resize(size(px(1920.), px(1080.)));
    app.update_in(cx, |app, _, cx| app.open_document("papers/fixture.pdf", cx));
    pump_visual_until(cx, &app, |app| {
        app.document
            .as_ref()
            .and_then(|document| document.pdf.as_ref())
            .is_some_and(|pdf| pdf.pages.contains_key(&0) && !pdf.highlight_loading)
    });
    click(cx, "desk-edit-source");
    assert!(cx.debug_bounds("desk-pair-inspector").is_none());
    click(cx, "desk-toggle-inspector");
    for toggle in ["desk-toggle-sidebar", "desk-toggle-inspector"] {
        pump_visual_until(cx, &app, |app| {
            let pdf = app.document.as_ref().unwrap().pdf.as_ref().unwrap();
            pdf.rendering.is_none() && pdf.raster_width.is_some()
        });
        let paper = app.read_with(&*cx, |app, _| {
            f32::from(app.reading_pair.as_ref().unwrap().paper_pane_width())
        });
        let width = f32::from(cx.debug_bounds("pdf-page").unwrap().size.width);
        assert!(
            (width - (paper - 2. * crate::app::design::tokens::PAGE_PAD)).abs() <= 2.,
            "page {width}px must fill the {paper}px paper pane"
        );
        app.read_with(&*cx, |app, _| {
            let pdf = app.document.as_ref().unwrap().pdf.as_ref().unwrap();
            assert!((pdf.pages[&0].size(0).width.0 as f32 - width * 2.).abs() <= 1.);
        });
        click(cx, toggle);
    }
    pump_visual_until(cx, &app, |app| {
        let pdf = app.document.as_ref().unwrap().pdf.as_ref().unwrap();
        pdf.rendering.is_none() && pdf.raster_width.is_some()
    });
    let page = cx.debug_bounds("pdf-page").unwrap();
    let width = f32::from(page.size.width);
    let paper = app.read_with(&*cx, |app, _| {
        f32::from(app.reading_pair.as_ref().unwrap().paper_pane_width())
    });
    assert!(
        (width - (paper - 2. * crate::app::design::tokens::PAGE_PAD)).abs() <= 2.,
        "paired page {width}px must fill the {paper}px paper pane"
    );
    app.read_with(&*cx, |app, _| {
        let pdf = app.document.as_ref().unwrap().pdf.as_ref().unwrap();
        let pixels = pdf.pages[&0].size(0).width.0;
        assert!(
            (pixels as f32 - width * 2.).abs() <= 1.,
            "{pixels} raster pixels for {width}px page"
        );
    });
    let prior = app.update_in(cx, |app, _, cx| {
        app.ensure_pdf_page(0, cx);
        let pdf = app.document.as_ref().unwrap().pdf.as_ref().unwrap();
        assert!(pdf.rendering.is_none(), "a matching raster must be reused");
        pdf.pages[&0].clone()
    });
    cx.simulate_resize(size(px(1280.), px(800.)));
    cx.simulate_resize(size(px(960.), px(640.)));
    cx.run_until_parked();
    let narrow = cx.debug_bounds("pdf-page").unwrap();
    assert!(narrow.size.width < page.size.width);
    let start = narrow.origin + point(px(95.), px(110.));
    let end = start + point(px(70.), px(25.));
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(end, Some(MouseButton::Left), Modifiers::none());
    pump_visual_until(cx, &app, |app| {
        let pdf = app.document.as_ref().unwrap().pdf.as_ref().unwrap();
        assert!(pdf.pages.contains_key(&0), "old image must not be blanked");
        pdf.rendering.is_none()
    });
    assert_eq!(cx.debug_bounds("pdf-page"), Some(narrow));
    app.read_with(&*cx, |app, _| {
        let pdf = app.document.as_ref().unwrap().pdf.as_ref().unwrap();
        let current = &pdf.pages[&0];
        assert!(!Arc::ptr_eq(&prior, current));
        assert!((current.size(0).width.0 as f32 - f32::from(narrow.size.width) * 2.).abs() <= 1.);
        assert!(app.paper_box_active());
    });
    cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("desk-connect").is_some());
}
