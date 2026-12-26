use super::*;
use crate::app::reading_pair::{drag_box, page_loaded};
use crate::app::tests::{click, pump_visual_until, setup_pdf_project, setup_project};
use gpui::TestAppContext;

mod reopen;

#[gpui::test]
fn menu_preserves_the_editor_and_blocks_clicks_underneath(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1440.), px(900.)));
    view.run_until_parked();
    assert!(view.debug_bounds("desk-more").is_none());
    assert!(view.debug_bounds("btn-view-writing").is_some());
    click(view, "link-lnk_noise");
    click(view, "desk-edit-source");
    view.simulate_input("draft ");
    view.run_until_parked();
    let draft = app.read_with(&*view, |app, _| app.editor.as_ref().unwrap().text());
    assert!(draft.contains("draft "));
    assert!(view.debug_bounds("btn-view-writing").is_none());
    click(view, "desk-more");
    assert!(view.debug_bounds("btn-view-writing").is_some());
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
    click(view, "btn-view-snapshots");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.center_view, CenterView::Snapshots)
    });
    click(view, "btn-view-document");
    app.read_with(&*view, |app, _| {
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
        let bar = view.debug_bounds("desk-top-bar").unwrap();
        let left = view.debug_bounds("desk-route-paper").unwrap();
        let right = view.debug_bounds("desk-route-code").unwrap();
        let lines = view.debug_bounds("desk-route-lines").unwrap();
        assert!(view.debug_bounds("desk-paper-tools").is_none());
        let tools = view.debug_bounds("desk-page-tools").unwrap();
        let chip = view.debug_bounds("desk-route-chip").unwrap();
        let note = view.debug_bounds("desk-associations").unwrap();
        let navigation = view.debug_bounds("desk-toggle-sidebar").unwrap();
        assert_eq!(bar.size.height, px(48.));
        assert_eq!(navigation.center().x, bar.left() + px(24.));
        assert!(tools.right() <= left.left() && right.right() <= note.left());
        assert!(chip.contains(&left.center()) && chip.contains(&right.center()));
        assert!(chip.size.width <= px(360.));
        assert!(right.contains(&lines.center()) && lines.size.width >= px(28.));
        if width < 1200. {
            assert!(view.debug_bounds("desk-hint-chip").is_none());
            assert!(right.size.width >= px(68.), "{width} · {right:?}");
        }
        assert!(
            left.size.width >= px(32.) && right.size.width >= px(32.),
            "{width} · {left:?} · {right:?}"
        );
        assert!(view
            .debug_bounds("btn-shell-more")
            .is_some_and(|files| files.right() <= bar.right()));
        assert!(view.debug_bounds("btn-undo").is_none());
        assert!(view.debug_bounds("btn-redo").is_none());
        assert!(view.debug_bounds("desk-return").is_none());
        click(view, "desk-more");
        let menu = view.debug_bounds("desk-more-menu").unwrap();
        let items = vec![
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
            assert!(menu.contains(&view.debug_bounds(selector).unwrap().center()));
        }
        view.simulate_keystrokes("escape");
        view.run_until_parked();
        let search = view.debug_bounds("btn-search").unwrap();
        assert!(right.right() <= search.left() && bar.contains(&search.center()));
        assert!(note.right() <= search.left());
    }
    click(view, "pdf-next");
    pump_visual_until(view, &app, |app| page_loaded(app, 1));
    assert!(view.debug_bounds("desk-route-lines").is_none());
    app.update_in(view, |app, window, cx| {
        app.jump_to_source_line(1, cx);
        window.focus(&app.editor_focus, cx);
    });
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
