use super::*;
use crate::app::design::tokens;
use crate::app::tests::{click, pump_visual_until, setup_project};
use gpui::{Modifiers, TestAppContext, VisualTestContext};

fn stored(view: &VisualTestContext, app: &Entity<HeronApp>) -> SidebarLayout {
    app.read_with(view, |app, _| {
        app.session.as_ref().unwrap().sidebar_layout()
    })
}

fn wait_saved(view: &mut VisualTestContext, app: &Entity<HeronApp>) {
    pump_visual_until(view, app, |app| {
        !app.session.as_ref().unwrap().preferences_pending()
    });
}

fn drag(view: &mut VisualTestContext, handle: &'static str, delta: Point<Pixels>) -> Point<Pixels> {
    view.run_until_parked();
    let start = view.debug_bounds(handle).unwrap().center();
    let end = start + delta;
    view.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    view.simulate_mouse_move(end, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    end
}

fn release(view: &mut VisualTestContext, end: Point<Pixels>) {
    view.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
}

fn dimensions(view: &mut VisualTestContext) -> (Pixels, Pixels) {
    view.run_until_parked();
    (
        view.debug_bounds("sidebar").unwrap().size.width,
        view.debug_bounds("sidebar-regions").unwrap().size.height,
    )
}

#[gpui::test]
fn limits_nudges_and_independent_reset_without_a_python_editor(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1440.), px(900.)));
    assert_eq!(dimensions(view), (px(tokens::SIDEBAR_WIDTH), px(256.)));
    let end = drag(view, "sidebar-width", point(px(-240.), px(0.)));
    assert_eq!(dimensions(view), (px(204.), px(256.)));
    assert_eq!(stored(view, &app), SidebarLayout::default());
    release(view, end);
    assert_eq!(stored(view, &app).width, Some(204));
    let mut edge = view.debug_bounds("sidebar").unwrap().left();
    for selector in [
        "btn-sidebar-files",
        "btn-sidebar-outline",
        "btn-sidebar-paper",
        "explorer-refresh",
    ] {
        let bounds = view.debug_bounds(selector).unwrap();
        if selector == "explorer-refresh" {
            assert!(bounds.left() >= edge + px(4.));
        } else {
            assert_eq!(bounds.left(), edge + px(4.), "{selector}");
        }
        edge = bounds.right();
        assert!(bounds.size.width >= px(24.), "{selector}: {bounds:?}");
        assert!(bounds.size.height >= px(24.), "{selector}: {bounds:?}");
        assert!(bounds.right() <= px(204.), "{selector}: {bounds:?}");
    }
    click(view, "sidebar-width");
    view.simulate_keystrokes("right shift-right");
    assert_eq!(dimensions(view), (px(256.), px(256.)));
    let end = drag(view, "sidebar-height", point(px(0.), px(-78.)));
    assert_eq!(dimensions(view), (px(256.), px(334.)));
    assert_eq!(stored(view, &app).regions_height, None);
    release(view, end);
    click(view, "sidebar-height");
    view.simulate_keystrokes("up shift-down");
    assert_eq!(dimensions(view), (px(256.), px(306.)));
    wait_saved(view, &app);
    assert_eq!(stored(view, &app).regions_height, Some(306));
    view.simulate_keystrokes("enter");
    assert_eq!(dimensions(view), (px(256.), px(256.)));
    assert_eq!(stored(view, &app).regions_height, None);
    let position = view.debug_bounds("sidebar-width").unwrap().center();
    view.simulate_event(gpui::MouseDownEvent {
        position,
        button: MouseButton::Left,
        click_count: 2,
        modifiers: Modifiers::none(),
        first_mouse: false,
    });
    release(view, position);
    wait_saved(view, &app);
    assert_eq!(stored(view, &app), SidebarLayout::default());
    assert_eq!(dimensions(view), (px(tokens::SIDEBAR_WIDTH), px(256.)));
}

#[gpui::test]
fn narrow_sidebar_keeps_editor_controls_visible(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(960.), px(640.)));
    view.run_until_parked();
    app.update_in(view, |app, _, cx| app.open_document("src/train.py", cx));
    view.run_until_parked();
    click(view, "btn-edit");
    let end = drag(view, "sidebar-width", point(px(240.), px(0.)));
    release(view, end);
    view.run_until_parked();
    assert_eq!(view.debug_bounds("sidebar").unwrap().size.width, px(403.));
    let editor = view.debug_bounds("editor-scroll").unwrap();
    let save = view.debug_bounds("btn-save").unwrap();
    let stop = view.debug_bounds("btn-stop-edit").unwrap();
    assert!(editor.size.width >= px(204.));
    assert!(save.left() >= editor.left() && stop.right() <= editor.right());
    assert!(save.right() <= stop.left());
    assert!(save.size.width >= px(32.) && stop.size.width >= px(32.));
    wait_saved(view, &app);
}

#[gpui::test]
fn escape_from_drawer_handle_keeps_fullscreen_shortcut(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1440.), px(900.)));
    view.run_until_parked();
    click(view, "link-lnk_noise");
    click(view, "desk-edit-source");
    view.simulate_resize(size(px(960.), px(640.)));
    view.run_until_parked();
    click(view, "desk-toggle-sidebar");
    click(view, "sidebar-height");
    view.simulate_keystrokes("enter");
    view.run_until_parked();
    view.update(|window, cx| {
        assert!(app.read(cx).sidebar.focus(Edge::Regions).is_focused(window));
    });
    view.simulate_keystrokes("escape");
    view.run_until_parked();
    assert!(view.debug_bounds("sidebar-height").is_none());
    view.update(|window, cx| {
        assert!(!app.read(cx).sidebar.handle_focused(window));
        assert!(app.read(cx).editor_focus.is_focused(window));
        assert!(!window.is_fullscreen());
    });
    view.simulate_keystrokes("f11");
    view.run_until_parked();
    view.update(|window, _| assert!(window.is_fullscreen()));
}

#[gpui::test]
fn paired_preview_preserves_draft_focus_and_preference_across_drawer(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    view.run_until_parked();
    click(view, "link-lnk_noise");
    click(view, "desk-edit-source");
    let original = dimensions(view);
    assert_eq!(original.0, px(224.));
    view.simulate_input("draft ");
    view.simulate_keystrokes("shift-left");
    let selected = app.read_with(&*view, |app, _| app.editor.as_ref().unwrap().selection());
    assert_ne!(selected.start, selected.end);
    for cancel in ["escape", "capture", "resize"] {
        let end = drag(view, "sidebar-width", point(px(340.), px(0.)));
        assert_eq!(dimensions(view).0, px(540.));
        assert_eq!(stored(view, &app).width, None);
        match cancel {
            "escape" => view.simulate_keystrokes("escape"),
            "capture" => view.simulate_mouse_move(end, None, Modifiers::none()),
            _ => view.simulate_resize(size(px(1440.), px(900.))),
        }
        view.run_until_parked();
        release(view, end);
        view.simulate_resize(size(px(1920.), px(1080.)));
        assert_eq!(dimensions(view), original);
        assert_eq!(stored(view, &app).width, None);
    }
    let end = drag(view, "sidebar-width", point(px(340.), px(0.)));
    release(view, end);
    let end = drag(view, "sidebar-height", point(px(0.), px(-420.)));
    release(view, end);
    wait_saved(view, &app);
    assert_eq!(dimensions(view), (px(540.), px(620.)));
    view.update(|window, cx| {
        let app = app.read(cx);
        assert!(app.editor_focus.is_focused(window));
        let editor = app.editor.as_ref().unwrap();
        assert!(editor.dirty());
        assert_eq!(editor.selection(), selected);
    });
    view.simulate_resize(size(px(1150.), px(640.)));
    use crate::app::design::tokens;
    let sidebar_height = px(640. - tokens::TOPBAR_HEIGHT - tokens::BAR - tokens::STATUS_BAR);
    let regions_height = sidebar_height - px(TREE_MIN + tokens::BAR + tokens::ROW);
    assert_eq!(dimensions(view), (px(254.), regions_height));
    assert_eq!(
        view.debug_bounds("sidebar").unwrap().size.height,
        sidebar_height
    );
    view.simulate_resize(size(px(960.), px(640.)));
    view.run_until_parked();
    click(view, "desk-toggle-sidebar");
    assert_eq!(dimensions(view), (px(403.), regions_height));
    assert_eq!(
        view.debug_bounds("sidebar").unwrap().size.height,
        sidebar_height
    );
    assert_eq!(stored(view, &app).width, Some(540));
    assert_eq!(stored(view, &app).regions_height, Some(620));
    view.simulate_resize(size(px(1920.), px(1080.)));
    assert_eq!(dimensions(view), (px(540.), px(620.)));
}

#[gpui::test]
fn context_menu_flips_inside_viewport_skips_disabled_and_restores_focus(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(960.), px(640.)));
    view.run_until_parked();
    app.update_in(view, |app, window, cx| {
        let items = vec![
            ContextMenuItem::action("打开文件", |app, _, cx| {
                app.status = Status {
                    tone: Tone::Success,
                    message: "动作一".into(),
                };
                cx.notify();
            }),
            ContextMenuItem::disabled("不可用项", "当前不可用"),
            ContextMenuItem::dangerous("危险动作", |app, _, cx| {
                app.status = Status {
                    tone: Tone::Error,
                    message: "危险动作".into(),
                };
                cx.notify();
            }),
        ];
        app.open_sidebar_context_menu(
            point(px(955.), px(635.)),
            app.root_focus.clone(),
            items,
            window,
            cx,
        );
    });
    view.run_until_parked();
    let menu = view.debug_bounds("sidebar-context-menu").unwrap();
    assert_eq!(menu.size.width, px(224.));
    assert!(menu.left() >= px(8.));
    assert!(menu.top() >= px(8.));
    assert!(menu.right() <= px(960.) - px(8.));
    assert!(menu.bottom() <= px(640.) - px(8.));
    assert!(view.debug_bounds("sidebar-context-separator").is_some());
    assert_eq!(
        view.debug_bounds("sidebar-context-item-0")
            .unwrap()
            .size
            .height,
        px(crate::app::design::tokens::ROW)
    );
    app.update_in(view, |app, window, _| {
        let menu = app.desk.sidebar_menu.as_ref().unwrap();
        assert_eq!(menu.selected, 0);
        assert!(menu.focuses[0].is_focused(window));
    });
    view.simulate_keystrokes("down");
    app.update_in(view, |app, window, _| {
        let menu = app.desk.sidebar_menu.as_ref().unwrap();
        assert_eq!(menu.selected, 2);
        assert!(menu.focuses[2].is_focused(window));
    });
    view.simulate_keystrokes("home");
    app.update_in(view, |app, window, _| {
        let menu = app.desk.sidebar_menu.as_ref().unwrap();
        assert_eq!(menu.selected, 0);
        assert!(menu.focuses[0].is_focused(window));
    });
    view.simulate_keystrokes("end enter");
    view.run_until_parked();
    assert!(view.debug_bounds("sidebar-context-menu").is_none());
    app.update_in(view, |app, window, _| {
        assert_eq!(app.status.message, "危险动作");
        assert!(app.root_focus.is_focused(window));
    });
    app.update_in(view, |app, window, cx| {
        app.open_sidebar_context_menu(
            point(px(120.), px(120.)),
            app.root_focus.clone(),
            vec![ContextMenuItem::disabled("仅禁用", "没有可用动作")],
            window,
            cx,
        );
    });
    view.run_until_parked();
    assert!(view.debug_bounds("sidebar-context-menu").is_some());
    view.simulate_keystrokes("escape");
    view.run_until_parked();
    assert!(view.debug_bounds("sidebar-context-menu").is_none());
    app.update_in(view, |app, window, _| {
        assert!(app.root_focus.is_focused(window));
    });
    app.update_in(view, |app, window, cx| {
        app.open_sidebar_context_menu(
            point(px(300.), px(200.)),
            app.root_focus.clone(),
            vec![ContextMenuItem::action("外点动作", |app, _, cx| {
                app.status = Status {
                    tone: Tone::Info,
                    message: "外点动作".into(),
                };
                cx.notify();
            })],
            window,
            cx,
        );
    });
    view.run_until_parked();
    assert!(view.debug_bounds("sidebar-context-menu").is_some());
    view.simulate_mouse_down(
        point(px(20.), px(20.)),
        MouseButton::Left,
        Modifiers::none(),
    );
    view.simulate_mouse_up(
        point(px(20.), px(20.)),
        MouseButton::Left,
        Modifiers::none(),
    );
    view.run_until_parked();
    assert!(view.debug_bounds("sidebar-context-menu").is_none());
    app.update_in(view, |app, window, _| {
        assert_eq!(app.status.message, "危险动作");
        assert!(app.root_focus.is_focused(window));
    });
}
