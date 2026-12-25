use super::*;
use crate::app::design::controls;
use crate::app::reading_pair::{drag_box, page_loaded};
use crate::app::tests::{click, pump_visual_until, setup_pdf_project};
use gpui::{TestAppContext, VisualTestContext};

fn open_pair<'a>(
    cx: &'a mut TestAppContext,
    width: f32,
    height: f32,
) -> (gpui::Entity<HeronApp>, &'a mut VisualTestContext) {
    let fixture = setup_pdf_project(false);
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(width), px(height)));
    app.update_in(view, |app, _, cx| {
        app.open_document("papers/fixture.pdf", cx)
    });
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    click(view, "desk-edit-source");
    drag_box(view);
    click(view, "desk-connect");
    pump_visual_until(view, &app, |app| {
        !app.paper_box_active() && app.selected_link.is_some()
    });
    (app, view)
}

#[gpui::test]
fn grouped_row_keeps_every_group_in_one_row_and_moves_low_frequency_actions(
    cx: &mut TestAppContext,
) {
    let (_, view) = open_pair(cx, 1920., 1080.);
    for (width, height) in [(960., 640.), (1366., 768.), (1920., 1080.), (2560., 1440.)] {
        view.simulate_resize(size(px(width), px(height)));
        view.run_until_parked();
        let bar = view.debug_bounds("desk-top-bar").unwrap();
        assert_eq!(bar.size.height, px(tokens::TOPBAR_HEIGHT));
        let mut edge = bar.left() + px(INSET);
        let mut selectors = vec![
            "desk-toggle-sidebar",
            "desk-source-path",
            "pdf-prev",
            "pdf-page-indicator",
            "pdf-next",
            "pdf-zoom-out",
            "pdf-zoom-reset",
            "pdf-zoom-in",
        ];
        if width >= layout::COMPACT_TOOLS {
            selectors.push("desk-view-tools");
        }
        selectors.extend([
            "desk-paper-tools",
            "desk-route-paper",
            "desk-place-note",
            "btn-save",
            "desk-toggle-inspector",
            "desk-more",
        ]);
        for selector in selectors {
            let item = view.debug_bounds(selector).unwrap();
            assert!(
                item.left() >= edge && item.size.width > px(0.),
                "{selector} overlaps the previous group at {width}"
            );
            assert!(
                item.top() >= bar.top() && item.bottom() <= bar.bottom(),
                "{selector} leaves the bar at {width}"
            );
            edge = item.right();
        }
        assert_eq!(edge, bar.right() - px(INSET));
        let pages = view.debug_bounds("desk-page-tools").unwrap();
        let zoom = view.debug_bounds("desk-zoom-tools").unwrap();
        assert!((pages.size.width - px(layout::PAGE_GROUP)).abs() <= px(2.));
        assert!((zoom.size.width - px(layout::ZOOM_GROUP)).abs() <= px(2.));
        assert_eq!(zoom.left() - pages.right(), px(tokens::GRID));
        let mode = view.debug_bounds("desk-mode-group").unwrap();
        assert_eq!(mode.size.width, px(3. * controls::TOOL_WIDTH));
        assert!(view.debug_bounds("pdf-mode-wire").is_some());
        assert_eq!(
            view.debug_bounds("desk-annotate-group").is_some(),
            width >= 1000.
        );
        if width >= 1000. {
            let divider = view.debug_bounds("desk-tools-divider").unwrap();
            assert!(divider.left() > mode.right());
            assert_eq!(divider.size.width, px(1.));
            let annotate = view.debug_bounds("desk-annotate-group").unwrap();
            assert!(annotate.left() > divider.right());
        }
        assert_eq!(view.debug_bounds("btn-undo").is_none(), true);
        assert_eq!(view.debug_bounds("btn-redo").is_none(), true);
        assert_eq!(view.debug_bounds("desk-return").is_none(), true);
        assert_eq!(view.debug_bounds("desk-code-block").is_none(), true);
        assert_eq!(
            view.debug_bounds("desk-lines").is_some(),
            width >= layout::COMPACT_TOOLS
        );
        assert_eq!(view.debug_bounds("desk-wire-target").is_none(), true);
        assert_eq!(
            view.debug_bounds("btn-search").is_some(),
            width >= layout::SEARCH_FROM
        );
        let region = view.debug_bounds("desk-current-pair").unwrap();
        let chip = view.debug_bounds("desk-route-chip").unwrap();
        assert!(chip.size.width <= px(layout::ROUTE_MAX));
        assert_eq!(region.intersect(&chip), chip);
        click(view, "desk-more");
        let menu = view.debug_bounds("desk-more-menu").unwrap();
        assert_eq!(menu.right(), bar.right() - px(INSET));
        for selector in ["btn-undo", "btn-redo", "desk-code-block"] {
            let item = view.debug_bounds(selector).unwrap();
            assert_eq!(menu.intersect(&item), item, "{selector}");
        }
        view.simulate_keystrokes("escape");
        view.run_until_parked();
        assert!(view.debug_bounds("desk-more-menu").is_none());
    }
}

#[gpui::test]
fn fallback_entry_shows_only_while_the_inline_actions_are_hidden(cx: &mut TestAppContext) {
    let (_, view) = open_pair(cx, 1440., 900.);
    assert!(view.debug_bounds("desk-actions").is_some());
    for _ in 0..2 {
        click(view, "desk-actions");
        view.run_until_parked();
        assert!(view.debug_bounds("desk-inline-actions").is_some());
        assert!(view.debug_bounds("desk-actions").is_none());
        view.simulate_keystrokes("escape");
        view.run_until_parked();
        assert!(view.debug_bounds("desk-inline-actions").is_none());
        assert!(view.debug_bounds("desk-actions").is_some());
    }
}

#[gpui::test]
fn density_menu_opens_from_the_more_menu_at_the_right_edge(cx: &mut TestAppContext) {
    let (_, view) = open_pair(cx, 960., 640.);
    click(view, "desk-more");
    click(view, "desk-lines");
    let panel = view.debug_bounds("desk-density-menu").unwrap();
    let bar = view.debug_bounds("desk-top-bar").unwrap();
    assert_eq!(panel.right(), bar.right() - px(INSET));
    assert_eq!(panel.top(), bar.bottom() + px(tokens::GRID));
    for id in [
        "desk-lines-auto",
        "desk-lines-focus",
        "desk-lines-all",
        "desk-lines-hidden",
    ] {
        let item = view.debug_bounds(id).unwrap();
        assert_eq!(panel.intersect(&item), item, "{id}");
    }
    view.simulate_keystrokes("escape");
    view.run_until_parked();
    assert!(view.debug_bounds("desk-density-menu").is_none());
}
