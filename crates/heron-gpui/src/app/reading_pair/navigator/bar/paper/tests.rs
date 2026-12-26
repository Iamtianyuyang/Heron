use super::*;
use crate::app::reading_pair::page_loaded;
use crate::app::reading_pair::tests::{assert_desk_rows, click_page};
use crate::app::tests::{click, pump_visual_until, setup_pdf_project};
use gpui::{TestAppContext, VisualTestContext};

fn assert_row(view: &mut VisualTestContext, linked: bool) {
    let bar = assert_desk_rows(view);
    let pages = view.debug_bounds("desk-page-tools").unwrap();
    let zoom = view.debug_bounds("desk-zoom-tools").unwrap();
    assert_eq!(bar.intersect(&pages), pages);
    assert_eq!(bar.intersect(&zoom), zoom);
    let mut edge = bar.left() + px(INSET);
    let tools = [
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
    ];
    let linked_tools = ["desk-edit-source", "desk-toggle-inspector"];
    let extra = if linked { &linked_tools[..] } else { &[] };
    for id in tools
        .into_iter()
        .chain(extra.iter().copied())
        .chain(["desk-more"])
    {
        let bounds = view.debug_bounds(id).unwrap_or_else(|| panic!("{id}"));
        assert!(
            bounds.left() >= edge && bounds.size.width > px(0.),
            "{id} overlaps the previous group"
        );
        assert!(bounds.size.height > px(0.), "{id}");
        let group = match id {
            "pdf-prev" | "pdf-page-indicator" | "pdf-next" => pages,
            "pdf-zoom-out" | "pdf-zoom-reset" | "pdf-zoom-in" => zoom,
            _ => bar,
        };
        assert_eq!(group.intersect(&bounds), bounds, "{id}");
        match id {
            "pdf-page-indicator" => assert_eq!(bounds.size.width, px(layout::PAGE_COUNTER)),
            "pdf-zoom-reset" => assert_eq!(bounds.size, size(px(56.), px(24.))),
            _ => {}
        }
        edge = bounds.right();
    }
    assert_eq!(edge, bar.right() - px(INSET));
    assert!((pages.size.width - px(layout::PAGE_GROUP)).abs() <= px(2.));
    assert!((zoom.size.width - px(layout::ZOOM_GROUP)).abs() <= px(2.));
    assert_eq!(zoom.left() - pages.right(), px(tokens::GRID));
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
        assert_row(view, false);
        let scroll = view.debug_bounds("pdf-scroll").unwrap();
        assert_eq!(scroll.top(), px(tokens::TOPBAR_HEIGHT + tokens::BAR));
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
    let menu = view.debug_bounds("desk-more-menu").unwrap();
    assert_eq!(
        menu.top(),
        px(tokens::TOPBAR_HEIGHT + tokens::BAR + tokens::GRID)
    );
    assert_eq!(menu.right(), px(960. - INSET));
    for id in ["btn-undo", "btn-redo", "desk-more-dev-info"] {
        let item = view.debug_bounds(id).unwrap();
        assert_eq!(menu.intersect(&item), item, "{id}");
    }
    view.simulate_keystrokes("escape");
    view.run_until_parked();
    assert!(view.debug_bounds("desk-more-menu").is_none());
    click_page(view, "btn-view-snapshots");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.center_view, CenterView::Snapshots)
    });
    click_page(view, "btn-view-document");
    assert_row(view, false);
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
    assert_row(view, true);
    click(view, "desk-toggle-inspector");
    assert!(view.debug_bounds("document-inspector").is_none());
    assert!(view.debug_bounds("btn-canvas-mode").is_some());
    click(view, "desk-edit-source");
    assert!(view.debug_bounds("editor-scroll").is_some());
}
