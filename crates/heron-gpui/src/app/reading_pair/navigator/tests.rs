use super::*;
use crate::app::reading_pair::tests::{assert_desk_rows, click_page};
use crate::app::reading_pair::{drag_box, page_loaded};
use crate::app::tests::{click, pump_visual_until, setup_pdf_project, setup_project};
use gpui::TestAppContext;

mod canvas;
mod reopen;

#[gpui::test]
fn menu_preserves_the_editor_and_blocks_clicks_underneath(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1440.), px(900.)));
    view.run_until_parked();
    assert!(view.debug_bounds("desk-more").is_none());
    let writing = view.debug_bounds("btn-view-writing").unwrap();
    click(view, "link-lnk_noise");
    click(view, "desk-edit-source");
    let original = app.read_with(&*view, |app, _| app.editor.as_ref().unwrap().text());
    view.simulate_input("draft ");
    view.run_until_parked();
    let draft = app.read_with(&*view, |app, _| app.editor.as_ref().unwrap().text());
    assert!(draft.contains("draft "));
    assert_desk_rows(view);
    click(view, "desk-more");
    let menu = view.debug_bounds("desk-more-menu").unwrap();
    assert_eq!(view.debug_bounds("btn-view-writing"), Some(writing));
    for id in [
        "desk-undo-source",
        "desk-redo-source",
        "btn-undo",
        "btn-redo",
        "desk-return",
    ] {
        let item = view.debug_bounds(id).unwrap();
        assert_eq!(menu.intersect(&item), item, "{id}");
    }
    view.simulate_keystrokes("escape");
    view.run_until_parked();
    assert!(view.debug_bounds("desk-more-menu").is_none());
    app.update_in(view, |app, window, _| {
        assert!(app.editor_focus.is_focused(window))
    });
    click(view, "desk-more");
    click(view, "desk-more");
    assert!(view.debug_bounds("desk-more-menu").is_none());
    click(view, "desk-more");
    click(view, "desk-toggle-sidebar");
    assert!(view.debug_bounds("desk-more-menu").is_none());
    app.read_with(&*view, |app, _| {
        assert!(app.reading_pair.as_ref().unwrap().sidebar_open)
    });
    click(view, "desk-more");
    view.simulate_keystrokes("home enter");
    view.run_until_parked();
    assert!(view.debug_bounds("desk-more-menu").is_none());
    app.read_with(&*view, |app, _| {
        assert_eq!(app.editor.as_ref().unwrap().text(), original)
    });
    click(view, "desk-more");
    view.simulate_keystrokes("home down enter");
    view.run_until_parked();
    assert!(view.debug_bounds("desk-more-menu").is_none());
    app.read_with(&*view, |app, _| {
        assert_eq!(app.editor.as_ref().unwrap().text(), draft)
    });
    click_page(view, "btn-view-snapshots");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.center_view, CenterView::Snapshots)
    });
    click_page(view, "btn-view-document");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.center_view, CenterView::Document);
        assert_eq!(app.editor.as_ref().unwrap().text(), draft);
        assert!(!app.pair_menu_open());
    });
}

#[gpui::test]
fn route_follows_the_selected_box_and_refuses_unverified_code(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1440.), px(900.)));
    app.update_in(view, |app, _, cx| {
        app.open_document("papers/fixture.pdf", cx)
    });
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    click(view, "desk-edit-source");
    drag_box(view);
    click(view, "desk-connect");
    for (width, height) in [(960., 640.), (1440., 900.), (1920., 1080.), (2560., 1440.)] {
        view.simulate_resize(size(px(width), px(height)));
        view.run_until_parked();
        let bar = assert_desk_rows(view);
        let left = view.debug_bounds("desk-route-paper").unwrap();
        let right = view.debug_bounds("desk-route-code").unwrap();
        let lines = view.debug_bounds("desk-route-lines").unwrap();
        assert!(view.debug_bounds("desk-paper-tools").is_none());
        let tools = view.debug_bounds("desk-page-tools").unwrap();
        let chip = view.debug_bounds("desk-route-chip").unwrap();
        let note = view.debug_bounds("desk-associations").unwrap();
        let navigation = view.debug_bounds("desk-toggle-sidebar").unwrap();
        for item in [navigation, tools, chip, note] {
            assert_eq!(bar.intersect(&item), item);
        }
        assert_eq!(navigation.center().x, bar.left() + px(24.));
        assert!(tools.right() <= left.left() && right.right() <= note.left());
        assert_eq!(chip.intersect(&left), left);
        assert_eq!(chip.intersect(&right), right);
        assert!(left.right() <= right.left());
        assert!(chip.size.width <= px(104. * tokens::GRID));
        assert_eq!(right.intersect(&lines), lines);
        assert!(lines.size.width >= px(28.));
        if width < 1200. {
            assert!(view.debug_bounds("desk-hint-chip").is_none());
            assert!(right.size.width >= px(68.), "{width} · {right:?}");
        }
        assert!(
            left.size.width >= px(32.) && right.size.width >= px(32.),
            "{width} · {left:?} · {right:?}"
        );
        let more = view.debug_bounds("desk-more").unwrap();
        assert_eq!(bar.intersect(&more), more);
        assert!(note.right() <= more.left());
        assert!(view.debug_bounds("btn-undo").is_none());
        assert!(view.debug_bounds("btn-redo").is_none());
        assert!(view.debug_bounds("desk-return").is_none());
        click(view, "desk-more");
        let menu = view.debug_bounds("desk-more-menu").unwrap();
        let items = [
            "btn-undo",
            "btn-redo",
            "desk-code-block",
            "desk-lines",
            "desk-return",
            "desk-place-note",
            "btn-save",
            "pdf-zoom-in",
        ];
        for selector in items {
            let item = view.debug_bounds(selector).unwrap();
            assert_eq!(menu.intersect(&item), item, "{selector}");
        }
        view.simulate_keystrokes("escape");
        view.run_until_parked();
        assert!(view.debug_bounds("desk-more-menu").is_none());
    }
    click(view, "pdf-next");
    pump_visual_until(view, &app, |app| page_loaded(app, 1));
    assert!(view.debug_bounds("desk-route-lines").is_none());
    for width in [960., 1440., 1920.] {
        view.simulate_resize(size(px(width), px(820.)));
        view.run_until_parked();
        let file = view
            .debug_bounds("desk-route-file")
            .expect("source file after paging");
        let back = view
            .debug_bounds("desk-route-return")
            .expect("return to linked page");
        let bar = view.debug_bounds("desk-current-pair").unwrap();
        assert!(
            back.size.width >= px(76.) && file.size.width >= px(48.),
            "{width}: {back:?} {file:?} {bar:?}"
        );
        assert!(!back.intersects(&file));
        assert_eq!(file.intersect(&bar), file);
        assert_eq!(back.intersect(&bar), back);
    }
    app.update_in(view, |app, window, cx| {
        app.jump_to_source_line(1, cx);
        window.focus(&app.editor_focus, cx);
    });
    assert!(view.debug_bounds("desk-revisit").is_none());
    click(view, "desk-route-return");
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    app.update_in(view, |app, window, _| {
        assert_eq!(app.editor_cursor_position().unwrap().line, 9);
        assert!(app.editor_focus.is_focused(window));
    });
    app.update_in(view, |app, _, cx| app.jump_to_source_line(1, cx));
    click(view, "desk-route-code");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.editor_cursor_position().unwrap().line, 9)
    });
    view.simulate_input("# ");
    view.run_until_parked();
    assert!(view.debug_bounds("desk-route-review").is_some());
    assert!(view.debug_bounds("desk-route-file").is_some());
    assert!(view.debug_bounds("desk-route-code").is_none());
    click(view, "btn-save");
    assert!(view.debug_bounds("desk-route-review").is_some());
    app.update_in(view, |app, _, cx| {
        app.selected_link = None;
        cx.notify();
    });
    view.run_until_parked();
    assert!(view.debug_bounds("desk-route-empty").is_some());
}
