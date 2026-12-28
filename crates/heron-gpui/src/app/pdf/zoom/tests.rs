use super::*;
use crate::app::reading_pair::page_loaded;
use crate::app::tests::{click, pump_visual_until, setup_pdf_project};
use gpui::{Modifiers, MouseButton, ScrollDelta, TestAppContext, VisualTestContext};

const PAPER: &str = "papers/fixture.pdf";

fn wheel(
    view: &mut VisualTestContext,
    position: Point<Pixels>,
    delta: Point<Pixels>,
    modifiers: Modifiers,
) {
    view.simulate_event(ScrollEvent {
        position,
        delta: ScrollDelta::Pixels(delta),
        modifiers,
        touch_phase: gpui::TouchPhase::Moved,
        source: gpui::ScrollSource::Pointer,
    });
}

fn control() -> Modifiers {
    Modifiers {
        control: true,
        ..Modifiers::none()
    }
}

#[track_caller]
fn assert_close(actual: Pixels, expected: Pixels) {
    assert!(
        (actual - expected).abs() < px(1.25),
        "{actual:?} vs {expected:?}"
    );
}

#[test]
fn overlay_edges_follow_the_painted_page_even_after_excess_wheel_input() {
    let pane = px(740.);
    let page = width(pane, 1.3);
    assert_close(sheet_left(pane, page, px(78.)), px(INSET));
    assert_close(sheet_left(pane, page, px(-400.)) + page, pane - px(INSET));
    assert_close(sheet_left(pane, page, px(-100.)), px(INSET - 100.));
    let small = width(pane, 0.8);
    assert_close(sheet_left(pane, small, px(-100.)), (pane - small) * 0.5);
}

#[test]
fn button_round_trips_never_scale_the_blank_inset() {
    let pane = px(832.);
    let focus = point(pane * 0.5, px(0.));
    for start in [0., -8., -16., -200.] {
        let mut offset = point(px(0.), px(start));
        for scales in [1., 1.1, 0.9, 2., 1.].windows(2) {
            offset = zoom_offset(pane, offset, focus, scales[0], scales[1]);
            if start >= -INSET {
                assert_eq!(offset.y, px(start));
            } else {
                let expected = (start + INSET) * scales[1] - INSET;
                assert!((offset.y - px(expected)).abs() < px(0.001));
            }
        }
        assert!((offset.y - px(start)).abs() < px(0.001));
    }
    let cursor = point(px(240.), px(INSET + 100.));
    let next = zoom_offset(pane, Point::default(), cursor, 1., 2.);
    assert_eq!(next.y, px(-100.));
}

#[test]
fn rounds_five_percent_and_reflows_the_top_center() {
    assert_eq!(Zoom::default().adjusted(2), Zoom(100));
    assert_eq!(Zoom::default().adjusted(3), Zoom(105));
    assert_eq!(Zoom(50).adjusted(-STEP), Zoom(50));
    assert_eq!(Zoom(300).adjusted(STEP), Zoom(300));
    let offset = point(px(-200.), px(-400.));
    let next = reflow_offset(px(832.), px(432.), offset, 2.);
    assert_eq!(next, point(px(-100.), px(-200.)));
    assert_eq!(reflow_offset(px(432.), px(832.), next, 2.), offset);
}

#[gpui::test]
fn pending_page_loading_stays_in_the_viewport_while_scrolling_at_max_zoom(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(960.), px(640.)));
    app.update_in(view, |app, _, cx| app.open_document(PAPER, cx));
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    assert!(view.debug_bounds("document-inspector").is_none());
    pump_visual_until(view, &app, |app| !app.pdf_render_busy);
    let viewport = view.debug_bounds("pdf-scroll").unwrap();
    assert_close(viewport.size.width, px(736.));
    app.update_in(view, |app, _, cx| {
        let pdf = app.document.as_ref().unwrap().pdf.as_ref().unwrap();
        let last = pdf.document.page_count() - 1;
        assert!(!pdf.pages.contains_key(&last));
        app.pdf_render_busy = true;
        app.change_pdf_zoom(Zoom(MAX), None, cx);
        assert!(app.go_to_pdf_page(last, cx));
    });
    view.run_until_parked();
    let loading = view.debug_bounds("pdf-loading").unwrap();
    assert_eq!(loading.intersect(&viewport), loading);
    assert_close(loading.center().x, viewport.center().x);
    assert_close(loading.center().y, viewport.center().y);
    let paper = view.debug_bounds("pdf-page-placeholder").unwrap();
    assert_close(paper.size.width, px(2112.));
    app.update_in(view, |app, window, _| {
        let pdf = app.document.as_mut().unwrap().pdf.as_mut().unwrap();
        let info = pdf.document.pages()[pdf.current_page];
        assert_close(
            paper.size.height,
            paper.size.width * (info.height / info.width),
        );
        assert_eq!(
            pdf.raster_width,
            Some(raster_width(paper.size.width.into(), window.scale_factor()))
        );
        let pending = pdf.next_request().unwrap();
        assert_eq!(pending.page, pdf.current_page);
        pdf.rendering = Some(pending);
    });
    wheel(
        view,
        loading.center(),
        point(px(0.), px(-96.)),
        Modifiers::none(),
    );
    view.run_until_parked();
    assert!(view.debug_bounds("pdf-page-placeholder").unwrap().top() < paper.top());
    assert_eq!(view.debug_bounds("pdf-loading"), Some(loading));
    app.update_in(view, |app, _, cx| {
        app.pdf_render_busy = false;
        let pdf = app.document.as_mut().unwrap().pdf.as_mut().unwrap();
        let request = pdf.rendering.take().unwrap();
        assert!(pdf.finish_request(request, Err("render failed".into()), cx));
        cx.notify();
    });
    view.run_until_parked();
    assert!(view.debug_bounds("pdf-loading").is_none());
    assert!(view.debug_bounds("pdf-page-retry").is_some());
    click(view, "pdf-page-retry");
    pump_visual_until(view, &app, |app| {
        let pdf = app.document.as_ref().unwrap().pdf.as_ref().unwrap();
        pdf.pages.contains_key(&pdf.current_page)
    });
    assert!(view.debug_bounds("pdf-loading").is_none());
    assert!(view.debug_bounds("pdf-page-retry").is_none());
}

#[gpui::test]
fn wheel_keeps_formula_under_pointer_and_both_painted_edges_reachable(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1440.), px(900.)));
    app.update_in(view, |app, window, cx| {
        app.root_focus().focus(window, cx);
        app.open_document(PAPER, cx);
    });
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    let viewport = view.debug_bounds("pdf-scroll").unwrap();
    let original = view.debug_bounds("pdf-page").unwrap();
    assert_close(original.top() - viewport.top(), px(INSET));
    for button in ["pdf-zoom-in", "pdf-zoom-out", "pdf-zoom-out"] {
        click(view, button);
        assert_eq!(view.debug_bounds("pdf-page").unwrap().top(), original.top());
    }
    click(view, "pdf-zoom-reset");
    assert_eq!(view.debug_bounds("pdf-page"), Some(original));
    app.update_in(view, |app, _, cx| app.change_pdf_zoom(Zoom(200), None, cx));
    view.run_until_parked();
    click(view, "pdf-zoom-reset");
    assert_eq!(view.debug_bounds("pdf-page"), Some(original));
    let pointer = original.origin + point(original.size.width * 0.5, original.size.height * 0.28);
    for step in 1..=5 {
        wheel(view, pointer, point(px(0.), px(80.)), control());
        let page = view.debug_bounds("pdf-page").unwrap();
        assert_close(
            page.size.width,
            original.size.width * (1. + step as f32 / 10.),
        );
        assert_close(page.left() + page.size.width * 0.5, pointer.x);
        assert_close(page.top() + page.size.height * 0.28, pointer.y);
        assert!(app.read_with(&*view, |app, _| page_loaded(app, 0)));
    }
    let handle = view.debug_bounds("sidebar-width").unwrap().center();
    let moved = handle + point(px(80.), px(0.));
    let anchored = view.debug_bounds("pdf-page").unwrap();
    view.simulate_mouse_down(handle, MouseButton::Left, Modifiers::none());
    view.simulate_mouse_move(moved, MouseButton::Left, Modifiers::none());
    wheel(view, pointer, point(px(0.), px(80.)), control());
    app.read_with(&*view, |app, _| assert_eq!(app.pdf_zoom, Zoom(150)));
    view.simulate_keystrokes("escape");
    assert_eq!(view.debug_bounds("pdf-scroll"), Some(viewport));
    view.simulate_mouse_up(moved, MouseButton::Left, Modifiers::none());
    let restored = view.debug_bounds("pdf-page").unwrap();
    assert_close(restored.left(), anchored.left());
    assert_close(restored.top(), anchored.top());
    let shift = Modifiers {
        shift: true,
        ..Modifiers::none()
    };
    for _ in 0..2 {
        wheel(view, pointer, point(px(5000.), px(0.)), shift);
        let left = view.debug_bounds("pdf-page").unwrap();
        assert_close(left.left() - viewport.left(), px(INSET));
        wheel(view, pointer, point(px(-5000.), px(0.)), shift);
        let right = view.debug_bounds("pdf-page").unwrap();
        assert_close(viewport.right() - right.right(), px(INSET));
        assert_close(left.top(), right.top());
        if right.size.width < original.size.width * 1.8 {
            for _ in 0..5 {
                click(view, "pdf-zoom-in");
            }
        }
    }
    click(view, "pdf-zoom-reset");
    let page = view.debug_bounds("pdf-page").unwrap();
    assert_close(page.size.width, original.size.width);
    wheel(view, pointer, point(px(0.), px(-40.)), Modifiers::none());
    let down = view.debug_bounds("pdf-page").unwrap();
    assert_close(down.top(), page.top() - px(40.));
    click(view, "pdf-zoom-in");
    let enlarged = view.debug_bounds("pdf-page").unwrap();
    assert_close(enlarged.center().x, viewport.center().x);
    assert_close(
        enlarged.top(),
        viewport.top() + (down.top() - viewport.top()) * 1.1,
    );
    click(view, "pdf-zoom-reset");
    assert_close(view.debug_bounds("pdf-page").unwrap().top(), down.top());
    for _ in 0..5 {
        click(view, "pdf-zoom-out");
    }
    let small = view.debug_bounds("pdf-page").unwrap();
    assert_close(small.size.width, original.size.width * 0.5);
    assert_close(small.center().x, viewport.center().x);
    wheel(view, pointer, point(px(0.), px(-80.)), control());
    assert_eq!(view.debug_bounds("pdf-page"), Some(small));
    app.update_in(view, |app, _, cx| app.change_pdf_zoom(Zoom(MAX), None, cx));
    view.run_until_parked();
    wheel(view, pointer, point(px(0.), px(-160.)), Modifiers::none());
    let maximum = view.debug_bounds("pdf-page").unwrap();
    assert_close(maximum.size.width, original.size.width * 3.);
    wheel(view, pointer, point(px(0.), px(80.)), control());
    assert_eq!(view.debug_bounds("pdf-page"), Some(maximum));
    let outside = view.debug_bounds("pdf-next").unwrap().center();
    wheel(view, outside, point(px(0.), px(-80.)), control());
    assert_eq!(view.debug_bounds("pdf-page"), Some(maximum));
}

#[gpui::test]
fn paired_zoom_preserves_input_and_allows_drawing_over_the_scaled_page(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    app.update_in(view, |app, _, cx| app.open_document(PAPER, cx));
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    click(view, "desk-edit-source");
    view.simulate_input("# draft ");
    // 缩放现在住在「⋯」里：先打开菜单，再在选字进行中缩放。
    click(view, "desk-more");
    let selection = app.update_in(view, |app, window, cx| {
        app.replace_and_mark_text_in_range(None, "初稿", Some(2..2), window, cx);
        assert!(app.editor_marked_range.is_some());
        app.editor.as_ref().unwrap().selection()
    });
    click(view, "pdf-zoom-in");
    app.update_in(view, |app, window, cx| {
        assert_eq!(app.pdf_zoom, Zoom(110));
        assert!(app.editor_focus.is_focused(window));
        assert!(app.editor_marked_range.is_some());
        let editor = app.editor.as_ref().unwrap();
        assert!(editor.text().contains("# draft 初稿"));
        assert_eq!(editor.selection(), selection);
        app.replace_and_mark_text_in_range(None, "", Some(0..0), window, cx);
    });
    for (width, height) in [(1920., 1080.), (960., 640.)] {
        view.simulate_resize(size(px(width), px(height)));
        view.run_until_parked();
        let indicator = view.debug_bounds("pdf-page-indicator").unwrap();
        let next = view.debug_bounds("pdf-next").unwrap();
        assert!(indicator.right() <= next.left());
        // 页码组之外，缩放整套收在「⋯」里，六个宽度下都不挤占常驻行。
        assert!(view.debug_bounds("pdf-zoom-out").is_none());
        click(view, "desk-more");
        let menu = view.debug_bounds("desk-more-menu").unwrap();
        let smaller = view.debug_bounds("pdf-zoom-out").unwrap();
        let larger = view.debug_bounds("pdf-zoom-in").unwrap();
        assert!(menu.contains(&smaller.center()) && menu.contains(&larger.center()));
        assert!(smaller.right() <= larger.left());
        // 原来断言缩放组与页码组上下对齐；现在它们分居菜单与常驻行，
        // 组内 −/+ 仍然同在一行、垂直居中对齐。
        assert_close(larger.center().y, smaller.center().y);
        view.simulate_keystrokes("escape");
        view.run_until_parked();
    }
    let scroll = view.debug_bounds("pdf-scroll").unwrap();
    let start = scroll.origin + point(px(65.), px(120.));
    let end = start + point(px(100.), px(30.));
    let before = view.debug_bounds("pdf-page").unwrap();
    view.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    view.simulate_mouse_move(end, MouseButton::Left, Modifiers::none());
    wheel(view, end, point(px(0.), px(-80.)), control());
    wheel(view, end, point(px(0.), px(-80.)), Modifiers::none());
    assert_eq!(view.debug_bounds("pdf-page"), Some(before));
    view.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
    assert!(view.debug_bounds("desk-connect").is_some());
    click(view, "pdf-zoom-out");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.pdf_zoom, Zoom::default());
        assert!(app.paper_box_active());
        assert!(app.editor.as_ref().unwrap().text().contains("# draft"));
    });
}

#[gpui::test]
fn zoom_follows_the_session_but_old_rasters_do_not(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let other = "papers/second.pdf";
    std::fs::copy(fixture.project.join(PAPER), fixture.project.join(other)).unwrap();
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1440.), px(900.)));
    app.update_in(view, |app, _, cx| app.open_document(PAPER, cx));
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    assert!(view.debug_bounds("document-inspector").is_none());
    assert_eq!(view.debug_bounds("pdf-page").unwrap().size.width, px(1100.));
    click(view, "desk-toggle-inspector");
    assert!(view.debug_bounds("document-inspector").is_some());
    assert_eq!(view.debug_bounds("pdf-page").unwrap().size.width, px(896.));
    click(view, "desk-toggle-inspector");
    assert!(view.debug_bounds("document-inspector").is_none());
    let width = view.debug_bounds("pdf-page").unwrap().size.width;
    assert_eq!(width, px(1100.));
    app.update_in(view, |app, _, cx| {
        app.change_pdf_zoom(Zoom(150), None, cx);
        app.go_to_pdf_page(2, cx);
        app.open_document(other, cx);
    });
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    let page = view.debug_bounds("pdf-page").unwrap();
    assert!(view.debug_bounds("desk-toggle-inspector").is_none());
    assert_eq!(page.size.width, px(1650.));
    assert_close(page.size.width, width * 1.5);
    app.read_with(&*view, |app, _| {
        let document = app.document.as_ref().unwrap();
        let pdf = document.pdf.as_ref().unwrap();
        assert_eq!(document.path, other);
        assert_eq!(pdf.pages.len(), 1);
        assert_eq!(pdf.scroll.offset(), point(px(0.), px(0.)));
    });
}

#[gpui::test]
fn cut_paper_uses_pdf_zoom_and_horizontal_scroll(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(960.), px(640.)));
    app.update_in(view, |app, _, cx| app.open_document(PAPER, cx));
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    click(view, "tex-cut");
    let viewport = view.debug_bounds("tex-paper").unwrap();
    let start = view.debug_bounds("tex-page-stack").unwrap();
    assert_close(start.size.width, width(viewport.size.width, 1.));
    click(view, "pdf-zoom-out");
    let smaller = view.debug_bounds("tex-page-stack").unwrap();
    assert_close(smaller.size.width, start.size.width * 0.9);
    assert_close(smaller.center().x, viewport.center().x);
    click(view, "pdf-zoom-reset");
    wheel(view, viewport.center(), point(px(0.), px(120.)), control());
    view.run_until_parked();
    let larger = view.debug_bounds("tex-page-stack").unwrap();
    assert_close(larger.size.width, start.size.width * 1.1);
    assert_close(larger.center().x, viewport.center().x);
    assert!(larger.left() < viewport.left());
    click(view, "pdf-zoom-reset");
    assert_close(
        view.debug_bounds("tex-page-stack").unwrap().left(),
        start.left(),
    );
}
