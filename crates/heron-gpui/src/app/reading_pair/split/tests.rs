use super::*;
use crate::app::tests::{click, pump_visual_until, setup_pdf_project, setup_project};
use gpui::{Modifiers, TestAppContext, VisualTestContext};

#[track_caller]
fn divider(view: &mut VisualTestContext) -> Point<Pixels> {
    view.run_until_parked();
    // 起拖点用分隔条本体（接缝 ±2px 的最上层热区）：S3b 之后 chrome 压在线与端口之上，
    // 用底层 6px 热区的中心点起拖证明不了「分隔条能抓住」。
    let core = view
        .debug_bounds("desk-split-core")
        .expect("分隔条本体热区必须在");
    let handle = view.debug_bounds("desk-split").unwrap();
    assert_eq!(core.center().x, handle.center().x, "本体热区要压在接缝上");
    point(core.center().x, handle.center().y)
}

fn stored(view: &VisualTestContext, app: &Entity<HeronApp>) -> SplitLayout {
    app.read_with(view, |app, _| app.session.as_ref().unwrap().split_layout())
}

fn wait_saved(view: &mut VisualTestContext, app: &Entity<HeronApp>) {
    pump_visual_until(view, app, |app| {
        !app.session.as_ref().unwrap().preferences_pending()
    });
}

#[test]
fn physical_limits_apply_to_available_width_without_subtracting_a_second_rail() {
    for (width, center) in [(896., 416.), (960., 480.), (1150., 575.), (1920., 960.)] {
        let geometry = Geometry {
            width: px(width),
            left: px(218.),
            has_aux: false,
        };
        assert!(!geometry.single());
        assert_eq!(geometry.paper(0.5), px(center));
        assert_eq!(geometry.paper(0.1), px(400.));
        assert_eq!(geometry.paper(0.9), px(width - 480.));
        assert_eq!(geometry.target(px(218. + center), 0.5).collapsed, None);
        assert_eq!(
            geometry.target(px(218.), 0.4),
            SplitLayout {
                ratio: 0.4,
                collapsed: Some(CollapsedPane::Paper)
            }
        );
        assert_eq!(
            geometry.target(px(218. + width), 0.6).collapsed,
            Some(CollapsedPane::Source)
        );
    }
}

#[gpui::test]
fn markdown_preview_cancels_on_escape_lost_press_and_resize_without_saving(
    cx: &mut TestAppContext,
) {
    let fixture = setup_project();
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    view.run_until_parked();
    click(view, "link-lnk_noise");
    click(view, "desk-edit-source");
    click(view, "desk-toggle-inspector");
    click(view, "desk-toggle-sidebar");
    let origin = divider(view);
    let inspector = view.debug_bounds("desk-pair-inspector").unwrap();
    assert_eq!(inspector.size.width, px(288.));
    assert_eq!(origin.x, inspector.left() * 0.5);
    let moved = origin + point(px(130.), px(10.));
    for cancellation in ["escape", "capture", "resize"] {
        view.simulate_mouse_down(origin, MouseButton::Left, Modifiers::none());
        view.simulate_mouse_move(moved, MouseButton::Left, Modifiers::none());
        app.update_in(view, |app, window, cx| {
            app.toggle_pair_inspector(window, cx);
            app.toggle_pair_sidebar(cx);
        });
        assert_eq!(divider(view), origin);
        assert_eq!(view.debug_bounds("desk-pair-inspector"), Some(inspector));
        assert!(view.debug_bounds("btn-sidebar-files").is_none());
        assert_eq!(
            view.debug_bounds("desk-split-guide").unwrap().center().x,
            moved.x
        );
        view.simulate_mouse_down(moved, MouseButton::Right, Modifiers::none());
        view.simulate_mouse_up(moved, MouseButton::Right, Modifiers::none());
        view.simulate_keystrokes("right home");
        view.executor().advance_clock(Duration::from_millis(281));
        assert_eq!(divider(view).x, moved.x);
        assert_eq!(stored(view, &app), SplitLayout::default());
        match cancellation {
            "escape" => view.simulate_keystrokes("escape"),
            "capture" => view.simulate_mouse_move(moved, None, Modifiers::none()),
            _ => view.simulate_resize(size(px(1440.), px(900.))),
        }
        view.run_until_parked();
        view.simulate_mouse_up(moved, MouseButton::Left, Modifiers::none());
        view.simulate_resize(size(px(1920.), px(1080.)));
        assert_eq!(divider(view), origin);
        assert!(view.debug_bounds("desk-split-guide").is_none());
        assert_eq!(stored(view, &app), SplitLayout::default());
    }
}

#[gpui::test]
fn keyboard_and_release_preserve_dirty_source_through_collapse_and_temporary_switch(
    cx: &mut TestAppContext,
) {
    let fixture = setup_project();
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    view.run_until_parked();
    click(view, "link-lnk_noise");
    click(view, "desk-edit-source");
    view.simulate_input("draft ");
    click(view, "desk-toggle-sidebar");
    let origin = divider(view);
    view.simulate_mouse_down(origin, MouseButton::Left, Modifiers::none());
    view.simulate_mouse_move(
        point(px(21.), origin.y),
        MouseButton::Left,
        Modifiers::none(),
    );
    view.simulate_mouse_up(
        point(px(864.), origin.y),
        MouseButton::Left,
        Modifiers::none(),
    );
    assert_eq!(divider(view).x, px(864.));
    view.simulate_keystrokes("right");
    assert!((divider(view).x - px(921.6)).abs() < px(1.));
    view.simulate_keystrokes("end");
    view.run_until_parked();
    assert!(view.debug_bounds("editor-scroll").is_none());
    assert!(view.debug_bounds("markdown-view").is_some());
    click(view, "desk-restore-split");
    view.simulate_keystrokes("home");
    view.run_until_parked();
    assert!(view.debug_bounds("markdown-view").is_none());
    assert!(view.debug_bounds("desk-more").is_some());
    view.simulate_keystrokes("enter");
    view.run_until_parked();
    let expected = divider(view);
    let before = stored(view, &app);
    view.simulate_resize(size(px(880.), px(640.)));
    view.run_until_parked();
    assert!(view.debug_bounds("editor-scroll").is_none());
    click(view, "desk-restore-split");
    assert!(view.debug_bounds("editor-scroll").is_some());
    assert!(view.debug_bounds("markdown-view").is_none());
    assert_eq!(stored(view, &app), before);
    view.simulate_resize(size(px(1920.), px(1080.)));
    assert_eq!(divider(view), expected);
    view.simulate_event(gpui::MouseDownEvent {
        position: expected,
        button: MouseButton::Left,
        modifiers: Modifiers::none(),
        click_count: 2,
        first_mouse: false,
    });
    view.simulate_mouse_up(expected, MouseButton::Left, Modifiers::none());
    assert_eq!(divider(view), origin);
    wait_saved(view, &app);
    app.read_with(&*view, |app, _| {
        let editor = app.editor.as_ref().unwrap();
        assert!(editor.dirty() && editor.text().contains("draft "));
        assert_eq!(app.session.as_ref().unwrap().state().registry_revision, 1);
    });
}

#[gpui::test]
fn drawer_yields_to_both_panes_and_returns_to_a_docked_tree(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let (_, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1440.), px(900.)));
    view.run_until_parked();
    click(view, "link-lnk_noise");
    click(view, "desk-edit-source");
    click(view, "desk-toggle-inspector");
    view.simulate_resize(size(px(1150.), px(696.)));
    assert_eq!(divider(view).x, px(543.));
    assert!(view.debug_bounds("btn-sidebar-files").is_some());
    let editor = view.debug_bounds("editor-scroll").unwrap();
    let inspector = view.debug_bounds("desk-pair-inspector").unwrap();
    assert!(editor.size.width >= px(300.));
    assert!(editor.right() <= inspector.left());
    view.simulate_resize(size(px(960.), px(640.)));
    assert_eq!(divider(view).x, px(336.));
    assert!(view.debug_bounds("btn-sidebar-files").is_none());
    click(view, "desk-toggle-sidebar");
    assert_eq!(divider(view).x, px(480.));
    assert!(view.debug_bounds("btn-sidebar-files").is_some());
    assert!(view.debug_bounds("desk-more").unwrap().right() <= px(960.));
    view.simulate_keystrokes("escape");
    view.run_until_parked();
    assert!(view.debug_bounds("btn-sidebar-files").is_none());
    assert_eq!(divider(view).x, px(336.));
    view.simulate_resize(size(px(2560.), px(1440.)));
    let center = divider(view);
    let panel = view.debug_bounds("desk-pair-inspector").unwrap();
    assert_eq!(panel.left(), px(2560. - 288.));
    assert_eq!(center.x, px(224.) + (panel.left() - px(224.)) * 0.5);
    assert!(view.debug_bounds("btn-sidebar-files").is_some());
}

#[gpui::test]
fn zoomed_split_reflow_preserves_both_axes_and_escape_restores_exact_origin(
    cx: &mut TestAppContext,
) {
    let fixture = setup_pdf_project(false);
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    app.update_in(view, |app, _, cx| {
        app.open_document("papers/fixture.pdf", cx)
    });
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    click(view, "desk-edit-source");
    click(view, "desk-toggle-sidebar");
    click(view, "pdf-zoom-in");
    let offset = point(px(-61.), px(-154.));
    let revision = app.update_in(view, |app, _, cx| {
        app.paired_pdf_scroll().unwrap().set_offset(offset);
        cx.notify();
        app.session.as_ref().unwrap().state().registry_revision
    });
    let origin = divider(view);
    let original = view.debug_bounds("pdf-page").unwrap();
    let viewport = view.debug_bounds("pdf-scroll").unwrap();
    let focus = (viewport.center().x - original.left()) / original.size.width;
    let moved = origin - point(px(110.), px(0.));
    view.simulate_mouse_down(origin, MouseButton::Left, Modifiers::none());
    view.simulate_mouse_move(moved, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    view.executor().advance_clock(Duration::from_millis(281));
    assert_eq!(divider(view).x, moved.x);
    let preview = view.debug_bounds("pdf-page").unwrap();
    let pane = view.debug_bounds("pdf-scroll").unwrap();
    view.simulate_event(gpui::ScrollEvent {
        position: pane.center(),
        delta: gpui::ScrollDelta::Pixels(point(px(0.), px(80.))),
        modifiers: Modifiers {
            control: true,
            ..Modifiers::none()
        },
        touch_phase: gpui::TouchPhase::Moved,
        source: gpui::ScrollSource::Pointer,
    });
    view.run_until_parked();
    assert_eq!(view.debug_bounds("pdf-page"), Some(preview));
    assert!((pane.center().x - preview.left() - preview.size.width * focus).abs() <= px(2.));
    app.read_with(&*view, |app, _| {
        let current = app.paired_pdf_scroll().unwrap().offset();
        assert!(
            (current.y - offset.y * (preview.size.width / original.size.width)).abs() <= px(2.)
        );
    });
    view.simulate_keystrokes("escape");
    view.simulate_mouse_up(moved, MouseButton::Left, Modifiers::none());
    assert_eq!(divider(view), origin);
    assert_eq!(view.debug_bounds("pdf-page").unwrap(), original);
    app.read_with(&*view, |app, _| {
        assert_eq!(app.paired_pdf_scroll().unwrap().offset(), offset);
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision
        );
    });
}

#[gpui::test]
fn hidden_pdf_wires_still_allow_drag_and_preserve_page_anchor(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1920.), px(800.)));
    app.update_in(view, |app, _, cx| {
        app.open_document("papers/fixture.pdf", cx)
    });
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    click(view, "desk-edit-source");
    click(view, "desk-toggle-sidebar");
    assert_eq!(divider(view).x, px(960.));
    app.update_in(view, |app, _, cx| {
        app.save_stroke(heron_app::StrokeMode::Hidden, cx);
        app.paired_pdf_scroll()
            .unwrap()
            .set_offset(point(px(0.), px(-170.)));
    });
    let origin = divider(view);
    let original = view.debug_bounds("pdf-page").unwrap();
    assert_eq!(original.size.width, px(797.));
    assert_eq!(
        view.debug_bounds("desk-pair-gap").unwrap().size.width,
        px(260.)
    );
    let moved = origin - point(px(130.), px(0.));
    view.simulate_mouse_down(origin, MouseButton::Left, Modifiers::none());
    view.simulate_mouse_move(moved, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    view.executor().advance_clock(Duration::from_millis(281));
    assert_eq!(divider(view).x, moved.x);
    let preview = view.debug_bounds("pdf-page").unwrap();
    assert!(
        (preview.top()
            - original.top()
            - px(170.) * (1. - preview.size.width / original.size.width))
            .abs()
            <= px(2.)
    );
    view.simulate_keystrokes("escape");
    view.simulate_mouse_up(moved, MouseButton::Left, Modifiers::none());
    assert_eq!(divider(view), origin);
    assert_eq!(view.debug_bounds("pdf-page").unwrap(), original);
    view.simulate_resize(size(px(2560.), px(1440.)));
    let wide = divider(view);
    assert_eq!(wide.x, px(1280.));
    assert_eq!(view.debug_bounds("pdf-page").unwrap().size.width, px(1100.));
    let target = wide - point(px(256.), px(0.));
    view.simulate_mouse_down(wide, MouseButton::Left, Modifiers::none());
    view.simulate_mouse_move(target, MouseButton::Left, Modifiers::none());
    view.simulate_mouse_up(target, MouseButton::Left, Modifiers::none());
    assert_eq!(divider(view), target);
    assert_eq!(view.debug_bounds("pdf-page").unwrap().size.width, px(861.));
    assert_eq!(
        view.debug_bounds("editor-scroll").unwrap().left(),
        target.x + px(130.)
    );
    assert!(view.debug_bounds("desk-more").unwrap().right() < px(2560.));
    wait_saved(view, &app);
}

#[gpui::test]
fn inspector_starts_hidden_and_explicit_open_reclaims_width_and_uses_drawer_when_narrow(
    cx: &mut TestAppContext,
) {
    let fixture = setup_project();
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    view.run_until_parked();
    click(view, "link-lnk_noise");
    click(view, "desk-edit-source");
    view.run_until_parked();
    assert!(view.debug_bounds("desk-pair-inspector").is_none());
    assert_eq!(divider(view).x, px(1072.));
    assert_eq!(
        view.debug_bounds("editor-scroll").unwrap().right(),
        px(1920.)
    );
    app.read_with(&*view, |app, _| {
        let pair = app.reading_pair.as_ref().unwrap();
        assert_eq!(pair.split.inspector_preference, None);
        assert_eq!(pair.split.inspector, Inspector::Hidden);
    });
    click(view, "desk-toggle-inspector");
    assert_eq!(divider(view).x, px(928.));
    let inspector = view.debug_bounds("desk-pair-inspector").unwrap();
    assert_eq!(inspector.left(), px(1632.));
    assert_eq!(inspector.size.width, px(288.));
    assert_eq!(
        view.debug_bounds("editor-scroll").unwrap().right(),
        px(1632.)
    );
    app.read_with(&*view, |app, _| {
        let pair = app.reading_pair.as_ref().unwrap();
        assert_eq!(pair.split.inspector_preference, Some(true));
        assert_eq!(pair.split.inspector, Inspector::Docked);
    });
    click(view, "desk-toggle-inspector");
    assert!(view.debug_bounds("desk-pair-inspector").is_none());
    assert_eq!(divider(view).x, px(1072.));
    assert_eq!(
        view.debug_bounds("editor-scroll").unwrap().right(),
        px(1920.)
    );
    click(view, "desk-toggle-inspector");
    view.simulate_resize(size(px(1366.), px(768.)));
    view.run_until_parked();
    assert_eq!(divider(view).x, px(651.));
    let drawer = view.debug_bounds("desk-pair-inspector").unwrap();
    assert_eq!(drawer.right(), px(1366.));
    assert_eq!(drawer.size.width, px(288.));
    let editor = view.debug_bounds("editor-scroll").unwrap();
    assert!(editor.right() <= drawer.left());
    app.read_with(&*view, |app, _| {
        let pair = app.reading_pair.as_ref().unwrap();
        assert_eq!(pair.split.inspector_preference, Some(true));
        assert_eq!(pair.split.inspector, Inspector::Drawer);
    });
    view.simulate_keystrokes("escape");
    view.run_until_parked();
    assert!(view.debug_bounds("desk-pair-inspector").is_none());
    assert_eq!(divider(view).x, px(795.));
    app.read_with(&*view, |app, _| {
        let pair = app.reading_pair.as_ref().unwrap();
        assert_eq!(pair.split.inspector_preference, Some(false));
        assert_eq!(pair.split.inspector, Inspector::Hidden);
    });
    app.update_in(view, |app, window, _| {
        assert!(app.editor_focus.is_focused(window));
    });
    view.simulate_resize(size(px(1920.), px(1080.)));
    view.run_until_parked();
    assert_eq!(divider(view).x, px(1072.));
    assert!(view.debug_bounds("desk-pair-inspector").is_none());
}

#[gpui::test]
fn shared_aux_slot_keeps_mcp_and_inspector_from_overlapping_the_pair(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let (_, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    view.run_until_parked();
    click(view, "link-lnk_noise");
    click(view, "desk-edit-source");
    view.simulate_resize(size(px(960.), px(640.)));
    view.run_until_parked();
    click(view, "desk-toggle-inspector");
    divider(view);
    let inspector = view.debug_bounds("desk-pair-inspector").unwrap();
    assert!(view.debug_bounds("editor-scroll").unwrap().right() <= inspector.left());
    click(view, "btn-mcp");
    divider(view);
    assert!(view.debug_bounds("desk-pair-inspector").is_none());
    assert!(view.debug_bounds("mcp-header").is_some());
    click(view, "mcp-collapse");
    divider(view);
    assert!(view.debug_bounds("desk-pair-inspector").is_some());
}
