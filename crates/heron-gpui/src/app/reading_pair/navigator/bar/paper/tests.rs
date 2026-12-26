use super::*;
use crate::app::reading_pair::page_loaded;
use crate::app::tests::{click, pump_visual_until, setup_pdf_project};
use gpui::{TestAppContext, VisualTestContext};

fn assert_row(view: &mut VisualTestContext) {
    let bar = view.debug_bounds("desk-top-bar").unwrap();
    assert_eq!(bar.size.height, px(tokens::TOPBAR_HEIGHT));
    let mut edge = bar.left() + px(INSET);
    for id in [
        "desk-toggle-sidebar",
        "btn-quick-open",
        "pdf-prev",
        "pdf-page-indicator",
        "pdf-next",
        "pdf-zoom-out",
        "pdf-zoom-reset",
        "pdf-zoom-in",
        "pdf-mode-text",
        "desk-place-note",
        "btn-search",
        "btn-mcp",
        "btn-shell-more",
        "desk-more",
    ] {
        let bounds = view.debug_bounds(id).unwrap_or_else(|| panic!("{id}"));
        assert!(
            bounds.left() >= edge && bounds.size.width > px(0.),
            "{id} overlaps the previous group"
        );
        assert!(
            bounds.top() >= bar.top() && bounds.bottom() <= bar.bottom(),
            "{id} leaves the bar"
        );
        edge = bounds.right();
    }
    assert_eq!(edge, bar.right() - px(INSET));
    let pages = view.debug_bounds("desk-page-tools").unwrap();
    let zoom = view.debug_bounds("desk-zoom-tools").unwrap();
    assert!((pages.size.width - px(layout::PAGE_GROUP)).abs() <= px(2.));
    assert!((zoom.size.width - px(layout::ZOOM_GROUP)).abs() <= px(2.));
    assert_eq!(zoom.left() - pages.right(), px(tokens::GRID));
    assert_eq!(
        view.debug_bounds("pdf-page-indicator").unwrap().size.width,
        px(layout::PAGE_COUNTER)
    );
    let reset = view.debug_bounds("pdf-zoom-reset").unwrap();
    assert_eq!(reset.size, size(px(56.), px(24.)));
    assert!(view.debug_bounds("btn-undo").is_none());
    assert!(view.debug_bounds("btn-redo").is_none());
    assert!(view.debug_bounds("btn-open-project").is_none());
}

#[gpui::test]
fn single_pdf_uses_only_its_own_targets_and_keeps_navigation(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let linked = "papers/fixture.pdf";
    let other = "theory/fixture.pdf";
    std::fs::copy(fixture.project.join(linked), fixture.project.join(other)).unwrap();
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    app.update_in(view, |app, _, cx| app.open_document(other, cx));
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    for (width, height, paper_left, paper_width) in [
        (1706.67, 1066.67, 415.335, 1100.),
        (1920., 1080., 522., 1100.),
        (960., 640., 240., 704.),
    ] {
        view.simulate_resize(size(px(width), px(height)));
        view.run_until_parked();
        assert_row(view);
        let scroll = view.debug_bounds("pdf-scroll").unwrap();
        assert_eq!(scroll.top(), px(tokens::TOPBAR_HEIGHT));
        assert_eq!(scroll.left(), px(tokens::SIDEBAR_WIDTH));
        let page = view.debug_bounds("pdf-page").unwrap();
        assert!((page.left() - px(paper_left)).abs() <= px(1.));
        assert!((page.size.width - px(paper_width)).abs() <= px(1.));
        assert_eq!(page.top(), scroll.top() + px(16.));
        for id in [
            "desk-toggle-inspector",
            "document-inspector",
            "desk-edit-source",
            "pdf-mode-box",
            "pdf-mode-wire",
        ] {
            assert!(view.debug_bounds(id).is_none(), "{id}");
        }
    }
    click(view, "sidebar-width");
    app.update_in(view, |app, window, _| {
        assert!(app.sidebar.handle_focused(window))
    });
    click(view, "desk-toggle-sidebar");
    assert_eq!(view.debug_bounds("pdf-scroll").unwrap().left(), px(0.));
    app.update_in(view, |app, window, _| {
        assert!(!app.sidebar.handle_focused(window));
        assert!(app.root_focus.is_focused(window));
    });
    click(view, "desk-toggle-sidebar");
    assert!(view.debug_bounds("btn-canvas-mode").is_some());
    click(view, "desk-more");
    assert!(view.debug_bounds("btn-view-snapshots").is_some());
    let menu = view.debug_bounds("desk-more-menu").unwrap();
    assert_eq!(menu.top(), px(tokens::TOPBAR_HEIGHT + tokens::GRID));
    assert_eq!(menu.right(), px(960. - INSET));
    click(view, "btn-view-snapshots");
    click(view, "btn-view-document");
    click(view, "btn-search");
    app.read_with(&*view, |app, _| assert!(app.search_open));
    view.simulate_keystrokes("escape");
    view.run_until_parked();
    app.update_in(view, |app, _, cx| app.open_document(linked, cx));
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    assert!(view.debug_bounds("document-inspector").is_none());
    assert!(view.debug_bounds("pdf-page").unwrap().size.width > px(416.));
    click(view, "desk-toggle-inspector");
    assert_eq!(
        view.debug_bounds("document-inspector").unwrap().size.width,
        px(tokens::INSPECTOR_WIDTH)
    );
    assert_eq!(view.debug_bounds("pdf-page").unwrap().size.width, px(416.));
    assert_row(view);
    click(view, "desk-toggle-inspector");
    assert!(view.debug_bounds("document-inspector").is_none());
    assert!(view.debug_bounds("btn-canvas-mode").is_some());
    click(view, "desk-edit-source");
    assert!(view.debug_bounds("editor-scroll").is_some());
}
