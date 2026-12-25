use super::*;

#[gpui::test]
fn text_mode_reveals_zoomed_link_before_switching_back_to_boxes(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    app.update_in(view, |app, _, cx| {
        app.open_document("papers/fixture.pdf", cx)
    });
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    click(view, "desk-edit-source");
    drag_box(view);
    click(view, "desk-connect");
    wait_saved(view, &app);
    let (area, link, saved) = app.read_with(&*view, |app, _| {
        let (area, link, _) = app.page_links().next().unwrap();
        (area.clone(), link.clone(), revision(app))
    });
    click(view, "pdf-mode-text");
    for _ in 0..5 {
        click(view, "pdf-zoom-in");
    }
    app.update_in(view, |app, _, cx| app.scroll_pdf_pages(480., cx));
    view.run_until_parked();
    let visible = view.debug_bounds("pdf-scroll").unwrap();
    let before = view.debug_bounds("pdf-page").unwrap();
    let layout = PageLayout {
        page: before,
        visible,
    };
    assert!(layout.area(&area).bottom() < visible.top());
    click(view, "desk-route-paper");
    view.update(|window, cx| window.simulate_next_frame(cx));
    view.run_until_parked();
    let page = view.debug_bounds("pdf-page").unwrap();
    let frame = PageLayout { page, visible }.area(&area);
    assert!(
        frame.is_contained_within(&visible),
        "still clipped: {frame:?}"
    );
    app.read_with(&*view, |app, _| {
        assert!(app.pdf_text_mode());
        assert_eq!(paper_frame(app), frame);
        let anchors = &app.reading_pair.as_ref().unwrap().anchors;
        assert!(anchors.reveal.take().is_none());
    });
    app.update_in(view, |app, _, cx| app.jump_to_source_line(1, cx));
    view.simulate_click(frame.center(), Modifiers::none());
    assert!(view.debug_bounds("desk-connect").is_none());
    app.read_with(&*view, |app, _| {
        assert_eq!(app.editor_cursor_position().unwrap().line, 0);
    });
    click(view, "pdf-mode-box");
    assert_eq!(view.debug_bounds("pdf-page"), Some(page));
    view.simulate_click(frame.center(), Modifiers::none());
    app.read_with(&*view, |app, _| {
        assert!(!app.paper_box_active());
        assert_eq!(app.selected_link.as_ref(), Some(&link.id));
        assert_eq!(
            app.editor_cursor_position().unwrap().line + 1,
            link.code.start as usize
        );
        assert_eq!(revision(app), saved);
    });
}

#[gpui::test]
fn blank_paper_click_clears_selection_and_preserves_the_editor_cursor(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    app.update_in(view, |app, _, cx| {
        app.open_document("papers/fixture.pdf", cx)
    });
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    click(view, "desk-edit-source");
    drag_box(view);
    click(view, "desk-connect");
    wait_saved(view, &app);

    let page = view.debug_bounds("pdf-page").unwrap();
    let frame = app.read_with(&*view, |app, _| paper_frame(app));
    let blank = page.origin + at(18., 18.);
    assert!(!frame.contains(&blank));
    let cursor = app.update_in(view, |app, _, cx| {
        let cursor = TextRange::cursor(Position { line: 9, column: 2 });
        app.editor.as_mut().unwrap().set_selection(cursor).unwrap();
        cx.notify();
        app.editor.as_ref().unwrap().selection()
    });
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert!(app.selected_link.is_some());
        assert!(app.selected_region.is_some());
    });

    view.simulate_click(blank, Modifiers::none());
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert_eq!(app.selected_link, None);
        assert_eq!(app.selected_region, None);
        assert_eq!(app.editor.as_ref().unwrap().selection(), cursor);
    });
}
