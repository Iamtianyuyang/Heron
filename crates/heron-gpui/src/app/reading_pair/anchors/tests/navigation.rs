use super::*;
use crate::app::tests::Fixture;

fn leave_linked_page<'a>(
    cx: &'a mut TestAppContext,
    fixture: &Fixture,
) -> (Entity<HeronApp>, &'a mut VisualTestContext) {
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let contents = (1..=245)
        .map(|line| format!("sample_step_{line}()\n"))
        .collect::<String>();
    fs::write(project.join("src/train.py"), contents).unwrap();
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    app.update_in(view, |app, _, cx| {
        app.open_document("papers/fixture.pdf", cx)
    });
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    click(view, "desk-edit-source");
    if view.debug_bounds("btn-sidebar-paper").is_some() {
        click(view, "desk-toggle-sidebar");
    }
    for _ in 0..3 {
        click(view, "pdf-next");
    }
    pump_visual_until(view, &app, |app| page_loaded(app, 3));
    app.update_in(view, |app, _, cx| app.jump_to_source_line(194, cx));
    view.run_until_parked();
    drag_box(view);
    click(view, "desk-connect");
    click(view, "desk-toggle-sidebar");
    click(view, "btn-sidebar-paper");
    click(view, "paper-page-5");
    pump_visual_until(view, &app, |app| page_loaded(app, 4));
    (app, view)
}

fn assert_link_aligned(app: &HeronApp) {
    let anchors = &app.reading_pair.as_ref().unwrap().anchors;
    let (area, link, _) = app.page_links().next().unwrap();
    assert_eq!(link.code.start, 194);
    assert_eq!(app.editor_cursor_position().unwrap().line, 193);
    let paper = anchors.layout.get().unwrap().area(area).center();
    let source = app.visible_code_bounds(&link.code).unwrap().center();
    assert!(
        (paper.y - source.y).abs() <= px(EDITOR_LINE_HEIGHT),
        "return to page 4 left L194 at {source:?}, paper box at {paper:?}"
    );
}

#[gpui::test]
fn index_return_realigns_after_reopening_away_from_the_link(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view) = leave_linked_page(cx, &fixture);
    click(view, "paper-grid-toggle");
    click(view, "paper-page-21");
    pump_visual_until(view, &app, |app| page_loaded(app, 20));
    app.update_in(view, |app, _, _| {
        app.session.take().unwrap().close().unwrap();
    });
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    pump_visual_until(view, &app, |app| page_loaded(app, 20));
    // The explicit docked choice survives even on a page without a link.
    assert!(view.debug_bounds("desk-navigation-heading").is_some());
    click(view, "btn-sidebar-paper");
    click(view, "paper-grid-toggle");
    click(view, "paper-page-4");
    pump_visual_until(view, &app, |app| page_loaded(app, 3));
    assert!(view.debug_bounds("btn-sidebar-paper").is_some());
    app.read_with(&*view, |app, _| assert_link_aligned(app));
}

#[gpui::test]
fn index_return_realigns_on_drawer_dismissal_after_resize(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view) = leave_linked_page(cx, &fixture);
    view.simulate_resize(size(px(960.), px(640.)));
    view.run_until_parked();
    click(view, "desk-toggle-sidebar");
    click(view, "paper-page-4");
    pump_visual_until(view, &app, |app| page_loaded(app, 3));
    assert!(view.debug_bounds("btn-sidebar-paper").is_none());
    app.read_with(&*view, |app, _| assert_link_aligned(app));
}

#[gpui::test]
fn index_return_keeps_a_manual_source_scroll(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view) = leave_linked_page(cx, &fixture);
    view.simulate_resize(size(px(1440.), px(900.)));
    view.run_until_parked();
    let manual = app.update_in(view, |app, _, cx| {
        let offset = app.editor_scroll.offset() + point(px(0.), px(EDITOR_LINE_HEIGHT * 2.));
        app.editor_scroll.set_offset(offset);
        cx.notify();
        offset
    });
    view.run_until_parked();
    click(view, "paper-page-4");
    pump_visual_until(view, &app, |app| page_loaded(app, 3));
    app.read_with(&*view, |app, _| {
        assert_eq!(app.editor_scroll.offset(), manual);
        assert_eq!(app.editor_cursor_position().unwrap().line, 193);
    });
}

#[gpui::test]
fn toolbar_return_follows_only_the_original_selection(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view) = leave_linked_page(cx, &fixture);
    view.simulate_resize(size(px(1440.), px(900.)));
    view.run_until_parked();
    assert!(view.debug_bounds("desk-pair-inspector").is_none());
    let closed_editor = view.debug_bounds("editor-scroll").unwrap();
    assert_eq!(
        closed_editor.right(),
        view.debug_bounds("desk-top-bar").unwrap().right()
    );
    click(view, "pdf-prev");
    pump_visual_until(view, &app, |app| page_loaded(app, 3));
    app.read_with(&*view, |app, _| {
        let (area, link, _) = app.page_links().next().unwrap();
        assert_eq!(link.code.start, 194);
        assert_eq!(app.editor_cursor_position().unwrap().line, 193);
        let layout = app
            .reading_pair
            .as_ref()
            .unwrap()
            .anchors
            .layout
            .get()
            .unwrap();
        let viewport = app.editor_scroll.bounds();
        let region = layout.area(area);
        assert!(
            layout.visible.contains(&region.center()),
            "returned region {region:?} left the page viewport {:?}",
            layout.visible
        );
        assert!(
            region.center().y < viewport.top() + viewport.size.height * 0.6,
            "returned region {region:?} sits below the reading band of {viewport:?}"
        );
        let source = app.visible_code_bounds(&link.code).unwrap();
        assert!(
            (source.center().y - region.center().y).abs() <= px(EDITOR_LINE_HEIGHT),
            "return left the source at {source:?} against region {region:?}"
        );
        assert!(source.top() < viewport.top() + viewport.size.height * 0.5);
    });
    click(view, "pdf-next");
    pump_visual_until(view, &app, |app| page_loaded(app, 4));
    click(view, "desk-toggle-inspector");
    assert!(view.debug_bounds("desk-pair-inspector").is_some());
    assert!(view.debug_bounds("editor-scroll").unwrap().right() < closed_editor.right());
    click(view, "desk-toggle-inspector");
    assert!(view.debug_bounds("desk-pair-inspector").is_none());
    assert_eq!(
        view.debug_bounds("editor-scroll").unwrap().right(),
        closed_editor.right()
    );
    click(view, "pdf-prev");
    pump_visual_until(view, &app, |app| page_loaded(app, 3));
    app.read_with(&*view, |app, _| assert_link_aligned(app));
    click(view, "pdf-next");
    pump_visual_until(view, &app, |app| page_loaded(app, 4));
    view.simulate_resize(size(px(1920.), px(1080.)));
    view.run_until_parked();
    app.update_in(view, |app, window, cx| window.focus(&app.editor_focus, cx));
    view.simulate_keystrokes("shift-right");
    view.run_until_parked();
    let (selection, offset) = app.read_with(&*view, |app, _| {
        let selection = app.editor.as_ref().unwrap().selection();
        assert_eq!(selection.start.line, 193);
        assert_eq!(selection.end.line, 193);
        assert_ne!(selection.start, selection.end);
        (selection, app.editor_scroll.offset())
    });
    click(view, "pdf-prev");
    pump_visual_until(view, &app, |app| page_loaded(app, 3));
    app.read_with(&*view, |app, _| {
        assert_eq!(app.editor.as_ref().unwrap().selection(), selection);
        assert_eq!(app.editor_scroll.offset(), offset);
    });
}
