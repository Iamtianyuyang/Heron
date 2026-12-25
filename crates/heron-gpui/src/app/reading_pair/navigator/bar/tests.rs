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
        // 左簇：论文 + 文件名，页码与翻页是一个紧凑控件。
        let mut edge = bar.left() + px(INSET);
        let mut selectors = vec![
            "desk-toggle-sidebar",
            "desk-source-path",
            "pdf-prev",
            "pdf-page-indicator",
            "pdf-next",
            "desk-paper-tools",
        ];
        for selector in selectors.drain(..) {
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
        let pages = view.debug_bounds("desk-page-tools").unwrap();
        assert!((pages.size.width - px(layout::PAGE_GROUP)).abs() <= px(2.));
        // 中簇：框选 / 连线 / 选字 是一个互斥单选的胶囊。
        let mode = view.debug_bounds("desk-mode-group").unwrap();
        assert_eq!(mode.size.width, px(3. * controls::TOOL_WIDTH));
        for selector in ["pdf-mode-wire", "pdf-mode-box", "pdf-mode-text"] {
            let item = view.debug_bounds(selector).unwrap();
            assert_eq!(mode.intersect(&item), item, "{selector}");
        }
        assert!(view.debug_bounds("pdf-mode-wire").is_some());
        // 页码组之后直接接模式分段：原来夹在中间的缩放组已经收进「⋯」，
        // 常驻行里再没有别的东西隔开左簇与中簇。
        assert!(pages.right() < mode.left());
        // 右簇：关联入口 + 搜索 + 更多，贴着右端收尾。
        let more = view.debug_bounds("desk-more").unwrap();
        let search = view.debug_bounds("btn-search").unwrap();
        let associations = view.debug_bounds("desk-associations").unwrap();
        assert_eq!(more.right(), bar.right() - px(INSET));
        assert_eq!(search.right() + px(tokens::GRID), more.left());
        assert_eq!(associations.right() + px(tokens::GRID), search.left());
        assert!(associations.left() > mode.right());
        for item in [associations, search, more] {
            assert!(item.top() >= bar.top() && item.bottom() <= bar.bottom());
        }
        let region = view.debug_bounds("desk-current-pair").unwrap();
        let chip = view.debug_bounds("desk-route-chip").unwrap();
        assert!(chip.size.width <= px(layout::ROUTE_MAX));
        assert_eq!(region.intersect(&chip), chip);
        assert!(chip.right() <= associations.left());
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
        // `desk-lines`（自动显示）：常驻行里没有，菜单里有。
        assert!(view.debug_bounds("desk-lines").is_none());
        assert!(view.debug_bounds("pdf-zoom-in").is_none());
        click(view, "desk-more");
        let menu = view.debug_bounds("desk-more-menu").unwrap();
        assert_eq!(menu.right(), bar.right() - px(INSET));
        assert!(view.debug_bounds("desk-lines").is_some());
        for selector in [
            "btn-undo",
            "btn-redo",
            "desk-code-block",
            "desk-lines",
            "desk-zoom-tools",
            "desk-view-tools",
            "desk-annotate-group",
            "desk-place-note",
            "btn-save",
            "desk-toggle-inspector",
            "pdf-zoom-out",
            "pdf-zoom-reset",
            "pdf-zoom-in",
            "desk-more-dev-info",
        ] {
            let item = view.debug_bounds(selector).unwrap();
            assert_eq!(menu.intersect(&item), item, "{selector}");
        }
        let zoom = view.debug_bounds("desk-zoom-tools").unwrap();
        assert!((zoom.size.width - px(layout::ZOOM_GROUP)).abs() <= px(2.));
        // 原来夹在中簇与标注组之间的分隔条随标注组一起离开了常驻行；
        // 低频块内部三组仍要按行堆叠、互不重叠，并且整体落在菜单里。
        let low = view.debug_bounds("desk-more-low-frequency").unwrap();
        assert_eq!(menu.intersect(&low), low);
        let annotate = view.debug_bounds("desk-annotate-group").unwrap();
        let lines = view.debug_bounds("desk-view-tools").unwrap();
        assert_eq!(low.intersect(&annotate), annotate);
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
