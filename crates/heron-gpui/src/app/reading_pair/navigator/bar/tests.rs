use super::*;
use crate::app::reading_pair::tests::assert_desk_rows;
use crate::app::reading_pair::{drag_box, page_loaded};
use crate::app::tests::{click, pump_visual_until, setup_pdf_project, Fixture};
use gpui::{TestAppContext, VisualTestContext};

fn open_pair(
    cx: &mut TestAppContext,
    width: f32,
    height: f32,
) -> (Fixture, &mut VisualTestContext) {
    let fixture = setup_pdf_project(false);
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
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
    (fixture, view)
}

#[gpui::test]
fn grouped_row_keeps_every_group_in_one_row_and_moves_low_frequency_actions(
    cx: &mut TestAppContext,
) {
    let (_fixture, view) = open_pair(cx, 1920., 1080.);
    for (width, height) in [(960., 640.), (1366., 768.), (1920., 1080.), (2560., 1440.)] {
        view.simulate_resize(size(px(width), px(height)));
        view.run_until_parked();
        let bar = assert_desk_rows(view);
        // 左簇：论文 + 文件名，页码与翻页是一个紧凑控件。
        let mut edge = bar.left() + px(INSET);
        let pages = view.debug_bounds("desk-page-tools").unwrap();
        let selectors = [
            "desk-toggle-sidebar",
            "btn-quick-open",
            "pdf-prev",
            "pdf-page-indicator",
            "pdf-next",
        ];
        for selector in selectors {
            let item = view.debug_bounds(selector).unwrap();
            if selector == "btn-quick-open" {
                let path = view.debug_bounds("desk-source-path").unwrap();
                assert_eq!(item.intersect(&path), path);
                assert!(path.size.width > px(0.));
            }
            assert!(
                item.left() >= edge && item.size.width > px(0.),
                "{selector} overlaps the previous group at {width}"
            );
            assert!(item.size.height > px(0.), "{selector}");
            let group = if selector.starts_with("pdf-") {
                pages
            } else {
                bar
            };
            assert_eq!(group.intersect(&item), item, "{selector}");
            edge = item.right();
        }
        assert!((pages.size.width - px(layout::PAGE_GROUP)).abs() <= px(2.));
        // 无模式：顶栏不再有框选/连线/选字单选胶囊。
        assert!(view.debug_bounds("desk-mode-group").is_none());
        for id in ["pdf-mode-wire", "pdf-mode-box", "pdf-mode-text"] {
            assert!(view.debug_bounds(id).is_none(), "{id}");
        }
        let more = view.debug_bounds("desk-more").unwrap();
        let associations = view.debug_bounds("desk-associations").unwrap();
        assert_eq!(more.right(), bar.right() - px(INSET));
        assert_eq!(associations.right() + px(tokens::GRID), more.left());
        assert!(associations.left() > pages.right());
        for item in [pages, associations, more] {
            assert_eq!(bar.intersect(&item), item);
            assert!(item.size.width > px(0.) && item.size.height > px(0.));
        }
        let region = view.debug_bounds("desk-current-pair").unwrap();
        let chip = view.debug_bounds("desk-route-chip").unwrap();
        assert!(chip.size.width > px(0.) && chip.size.width <= px(layout::ROUTE_MAX));
        assert!(pages.right() <= region.left() && region.right() <= associations.left());
        assert_eq!(region.intersect(&chip), chip);
        assert_eq!(bar.intersect(&region), region);
        // 低频项一律不在常驻行里。
        for selector in [
            "btn-undo",
            "btn-redo",
            "desk-return",
            "desk-code-block",
            "desk-lines",
            "desk-zoom-tools",
            "desk-view-tools",
            "desk-annotate-group",
            "desk-place-note",
            "btn-save",
            "desk-toggle-inspector",
            "pdf-zoom-out",
            "pdf-zoom-in",
            "pdf-zoom-reset",
            "desk-wire-target",
        ] {
            assert!(
                view.debug_bounds(selector).is_none(),
                "{selector} should live in the more menu at {width}"
            );
        }
        click(view, "desk-more");
        let menu = view.debug_bounds("desk-more-menu").unwrap();
        assert_eq!(menu.right(), bar.right() - px(INSET));
        assert_eq!(menu.top(), bar.bottom() + px(tokens::GRID));
        assert!(menu.bottom() <= px(height));
        for selector in [
            "btn-undo",
            "btn-redo",
            "desk-code-block",
            "desk-lines",
            "desk-return",
            "desk-place-note",
            "btn-save",
            "pdf-zoom-out",
            "pdf-zoom-reset",
            "pdf-zoom-in",
            "desk-more-dev-info",
        ] {
            let item = view.debug_bounds(selector).unwrap();
            assert!(
                item.size.width > px(0.) && item.size.height > px(0.),
                "{selector}"
            );
            assert_eq!(menu.intersect(&item), item, "{selector}");
        }
        assert!(view.debug_bounds("desk-toggle-inspector").is_none());
        let zoom = view.debug_bounds("desk-zoom-tools").unwrap();
        assert!((zoom.size.width - px(layout::ZOOM_GROUP)).abs() <= px(2.));
        // 原来夹在中簇与标注组之间的分隔条随标注组一起离开了常驻行；
        // 低频块内部三组仍要按行堆叠、互不重叠，并且整体落在菜单里。
        let low = view.debug_bounds("desk-more-low-frequency").unwrap();
        assert_eq!(menu.intersect(&low), low);
        let annotate = view.debug_bounds("desk-annotate-group").unwrap();
        let lines = view.debug_bounds("desk-view-tools").unwrap();
        for group in [annotate, zoom, lines] {
            assert_eq!(low.intersect(&group), group);
        }
        assert!(annotate.size.width > px(0.) && lines.size.width > px(0.));
        assert!(annotate.bottom() <= zoom.top() || annotate.right() <= zoom.left());
        assert!(zoom.bottom() <= lines.top() || zoom.right() <= lines.left());
        view.simulate_keystrokes("escape");
        view.run_until_parked();
        assert!(view.debug_bounds("desk-more-menu").is_none());
        assert!(view.debug_bounds("desk-lines").is_none());
    }
}

#[gpui::test]
fn fallback_entry_shows_only_while_the_inline_actions_are_hidden(cx: &mut TestAppContext) {
    let (_fixture, view) = open_pair(cx, 1440., 900.);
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
    let (_fixture, view) = open_pair(cx, 960., 640.);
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
