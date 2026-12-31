use super::*;
use crate::app::reading_pair::{drag_box, page_loaded};
use crate::app::tests::{click, pump_visual_until, setup_pdf_project};
use gpui::{Modifiers, ScrollDelta, ScrollEvent, TestAppContext, VisualTestContext};

const PAPER: &str = "papers/fixture.pdf";

fn wheel(view: &mut VisualTestContext, horizontal: f32, vertical: f32) {
    let position = view.debug_bounds("pdf-scroll").unwrap().center();
    view.simulate_event(ScrollEvent {
        position,
        delta: ScrollDelta::Pixels(point(px(horizontal), px(vertical))),
        modifiers: Modifiers::none(),
        touch_phase: gpui::TouchPhase::Moved,
        source: gpui::ScrollSource::Pointer,
    });
    view.run_until_parked();
}

fn viewer(app: &HeronApp) -> &PdfViewerState {
    app.document.as_ref().unwrap().pdf.as_ref().unwrap()
}

#[gpui::test]
fn neighboring_rasters_keep_their_origins_on_click_and_reverse_scroll(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    app.update_in(view, |app, _, cx| app.open_document(PAPER, cx));
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    click(view, "desk-edit-source");
    assert!(view.debug_bounds("desk-pair-inspector").is_none());
    click(view, "desk-toggle-inspector");
    click(view, "desk-toggle-sidebar");
    click(view, "desk-toggle-inspector");
    app.update_in(view, |app, _, cx| app.go_to_pdf_page(3, cx));
    pump_visual_until(view, &app, |app| page_loaded(app, 3));
    let original = view.debug_bounds("pdf-page").unwrap();
    let paper = app.read_with(&*view, |app, _| {
        f32::from(app.reading_pair.as_ref().unwrap().paper_pane_width())
    });
    assert!(
        (f32::from(original.size.width) - (paper - 2. * crate::app::design::tokens::PAGE_PAD))
            .abs()
            <= 2.,
        "page {}px must fill the {paper}px paper pane",
        f32::from(original.size.width)
    );
    let page_height = f32::from(original.size.height);
    let step = page_height * 0.5085;
    wheel(view, 0., -step);
    pump_visual_until(view, &app, |app| viewer(app).pages.contains_key(&4));
    let top = view.debug_bounds("pdf-page").unwrap();
    let bottom = view.debug_bounds("pdf-preview-5").unwrap();
    assert!((original.top() - px(step) - top.top()).abs() < px(1.5));
    assert!((bottom.top() - top.bottom() - top.size.width / 64.).abs() < px(1.5));
    view.simulate_click(bottom.origin + point(px(110.), px(45.)), Modifiers::none());
    view.run_until_parked();
    assert_eq!(view.debug_bounds("pdf-page"), Some(bottom));
    assert_eq!(view.debug_bounds("pdf-preview-4"), Some(top));
    wheel(view, -100., 0.);
    app.read_with(&*view, |app, _| {
        assert_eq!(viewer(app).current_page, 4);
        assert!(!app.paper_box_active());
        assert_eq!(app.saved_reading_position(PAPER).unwrap().pdf_page, Some(5));
    });
    wheel(view, 0., -page_height * 0.2251);
    wheel(view, 0., -page_height * 0.3835);
    app.read_with(&*view, |app, _| assert_eq!(viewer(app).first_page, 4));
    wheel(view, 0., page_height * 0.3835);
    wheel(view, 0., page_height * 0.2251);
    pump_visual_until(view, &app, |app| page_loaded(app, 3));
    assert!((view.debug_bounds("pdf-page").unwrap().top() - top.top()).abs() < px(1.5));
    wheel(view, 0., -page_height * 0.2251);
    pump_visual_until(view, &app, |app| page_loaded(app, 4));
    app.update_in(view, |app, _, cx| assert!(app.go_to_pdf_page(4, cx)));
    view.run_until_parked();
    assert_eq!(view.debug_bounds("pdf-page").unwrap().top(), original.top());
    drag_box(view);
    wheel(view, 0., -5000.);
    app.read_with(&*view, |app, _| {
        assert!(app.paper_box_active());
        assert_eq!(viewer(app).current_page, 4);
        assert!(app.paired_pdf_scroll().unwrap().offset().y < px(0.));
    });
}

#[gpui::test]
fn unpaired_zoom_horizontal_pan_ime_and_saved_page(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(true);
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1440.), px(900.)));
    app.update_in(view, |app, _, cx| app.open_document(PAPER, cx));
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    let initial = view.debug_bounds("pdf-page").unwrap();
    for _ in 0..5 {
        click(view, "pdf-zoom-in");
    }
    let page = view.debug_bounds("pdf-page").unwrap();
    assert_eq!(page.size.width, initial.size.width * 1.5);
    assert_eq!(page.center().x, initial.center().x);
    assert_eq!(page.top(), initial.top());
    let step = f32::from(page.size.height + page.size.width / GAP_RATIO);
    wheel(view, -100., 0.);
    let left = view.debug_bounds("pdf-page").unwrap().left();
    assert!(left < page.left());
    app.update_in(view, |app, _, _| app.editor_marked_range = Some(0..0));
    wheel(view, 0., -step);
    app.update_in(view, |app, _, _| {
        assert_eq!(viewer(app).current_page, 0);
        app.editor_marked_range = None;
    });
    wheel(view, 0., step);
    wheel(view, 0., -step - 50.);
    pump_visual_until(view, &app, |app| page_loaded(app, 1));
    let next = view.debug_bounds("pdf-page").unwrap();
    assert_eq!(next.left(), left);
    assert!((next.top() - page.top() + px(50.)).abs() < px(1.5));
    app.update_in(view, |app, _, cx| {
        assert_eq!(app.saved_reading_position(PAPER).unwrap().pdf_page, Some(2));
        app.open_document(PAPER, cx);
    });
    pump_visual_until(view, &app, |app| page_loaded(app, 1));
    let reopened = view.debug_bounds("pdf-page").unwrap();
    let viewport = view.debug_bounds("pdf-scroll").unwrap();
    let expected_left =
        viewport.left() + ((viewport.size.width - reopened.size.width) * 0.5).max(px(16.));
    assert_eq!(reopened.left(), expected_left);
    assert_eq!(reopened.top(), initial.top());
    assert_eq!(reopened.size.width, page.size.width);
    app.update_in(view, |app, _, cx| {
        assert_eq!(viewer(app).scroll.offset(), point(px(0.), px(0.)));
        assert!(viewer(app).highlights.is_empty());
        app.open_document(PAPER, cx);
        app.select_region("reg_noise", cx);
    });
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    app.read_with(&*view, |app, _| assert_eq!(viewer(app).highlights.len(), 1));
}
