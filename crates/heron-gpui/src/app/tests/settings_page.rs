use super::*;

fn open_with(cx: &mut TestAppContext, data: PathBuf) -> (Entity<HeronApp>, &mut VisualTestContext) {
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(None, data, cx));
    view.simulate_resize(size(px(1280.), px(800.)));
    view.run_until_parked();
    (app, view)
}

fn open_without_project(
    cx: &mut TestAppContext,
) -> (TempDir, PathBuf, Entity<HeronApp>, &mut VisualTestContext) {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    fs::create_dir_all(&data).unwrap();
    let probe = data.clone();
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(None, data, cx));
    view.simulate_resize(size(px(1280.), px(800.)));
    view.run_until_parked();
    (temp, probe, app, view)
}

#[gpui::test]
fn complete_settings_traversal_includes_switches_and_returns_by_shift_tab(cx: &mut TestAppContext) {
    let (_temp, data, app, view) = open_without_project(cx);
    click(view, "btn-view-settings");
    let before = view.update(|_, cx| cx.reduce_motion());
    view.simulate_keystrokes("shift-tab shift-tab");
    view.run_until_parked();
    let switch = view.update(|window, cx| window.focused(cx).unwrap());
    tab_navigation::press_control(view, "space");
    view.run_until_parked();
    assert_eq!(view.update(|_, cx| cx.reduce_motion()), !before);
    view.simulate_keystrokes("tab");
    assert!(!view.update(|window, _| switch.is_focused(window)));
    view.simulate_keystrokes("shift-tab");
    assert!(view.update(|window, _| switch.is_focused(window)));
    tab_navigation::press_control(view, "enter");
    view.run_until_parked();
    assert_eq!(view.update(|_, cx| cx.reduce_motion()), before);
    assert_eq!(
        app.read_with(&*view, |app, _| app.ui_settings.reduce_motion),
        Some(before)
    );
    assert_eq!(
        heron_app::settings::load_ui_settings(&data)
            .unwrap()
            .settings
            .reduce_motion,
        Some(before)
    );
}

#[gpui::test]
fn settings_view_without_a_project_shows_only_the_selected_group(cx: &mut TestAppContext) {
    let (_temp, _data, app, view) = open_without_project(cx);
    assert!(
        view.debug_bounds("settings-page").is_none(),
        "设置页不该在进入前渲染"
    );
    click(view, "btn-view-settings");
    assert_eq!(
        app.read_with(&*view, |app, _| app.center_view),
        CenterView::Settings
    );
    let root = view.debug_bounds("settings-page").expect("settings page");
    assert!(root.size.width > px(0.));
    let groups: [(&str, &[&str]); 4] = [
        (
            "settings-nav-0",
            &["settings-reduce-motion", "settings-mcp-allowed"],
        ),
        (
            "settings-nav-1",
            &[
                "settings-title-bar",
                "settings-titlebar-custom",
                "settings-titlebar-system",
            ],
        ),
        ("settings-nav-2", &["settings-open-data-dir"]),
        ("settings-nav-3", &["settings-version"]),
    ];
    assert!(view.debug_bounds("settings-reduce-motion").is_some());
    for active in [1, 2, 3, 0] {
        click(view, groups[active].0);
        let heading = view
            .debug_bounds("settings-section-title")
            .expect("the current section has a heading");
        assert!(heading.left() > view.debug_bounds(groups[active].0).unwrap().right());
        for (index, (nav, controls)) in groups.iter().enumerate() {
            let tab = view.debug_bounds(nav).unwrap();
            for &selector in *controls {
                let bounds = view.debug_bounds(selector);
                assert_eq!(
                    bounds.is_some(),
                    index == active,
                    "{selector} in group {active}"
                );
                if let Some(bounds) = bounds {
                    assert!(bounds.size.width > px(0.), "{selector} has zero width");
                    assert!(bounds.size.height > px(0.), "{selector} has zero height");
                    assert!(
                        bounds.left() >= tab.right(),
                        "{selector} overlaps navigation"
                    );
                }
            }
        }
    }
    assert!(view.debug_bounds("settings-save-error").is_none());
    assert!(view.debug_bounds("settings-load-damaged").is_none());
}

#[gpui::test]
fn reduce_motion_toggle_applies_to_the_app_and_persists(cx: &mut TestAppContext) {
    let (_temp, data, app, view) = open_without_project(cx);
    click(view, "btn-view-settings");
    let before = view.update(|_, cx| cx.reduce_motion());
    click(view, "settings-reduce-motion");
    let after = view.update(|_, cx| cx.reduce_motion());
    assert_ne!(before, after, "开关必须真的改到 cx.reduce_motion()");
    assert_eq!(
        app.read_with(&*view, |app, _| app.ui_settings.reduce_motion),
        Some(after)
    );
    let stored = heron_app::settings::load_ui_settings(&data).expect("read back");
    assert_eq!(stored.settings.reduce_motion, Some(after));
    assert!(!stored.damaged);
    // 再点一次回到相反值，并且仍旧落盘。
    click(view, "settings-reduce-motion");
    assert_eq!(view.update(|_, cx| cx.reduce_motion()), before);
    let stored = heron_app::settings::load_ui_settings(&data).expect("read back");
    assert_eq!(stored.settings.reduce_motion, Some(before));
}

#[gpui::test]
fn mcp_toggle_closes_the_gate_persists_and_explains_in_the_panel(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let data = fixture.data.clone();
    let project = fixture.project.clone();
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    view.simulate_resize(size(px(1280.), px(800.)));
    view.run_until_parked();

    click(view, "btn-view-settings");
    click(view, "settings-mcp-allowed");
    assert!(
        !app.read_with(&*view, |app, _| app.ui_settings.mcp_connection_allowed),
        "开关应关掉闸"
    );
    let stored = heron_app::settings::load_ui_settings(&fixture.data).expect("read back");
    assert!(!stored.settings.mcp_connection_allowed);

    // MCP 面板里要看得到原因，但没有第二个开关（面板挂在阅读台，先回文档视图）。
    click(view, "btn-view-document");
    click(view, "btn-mcp");
    assert!(view.debug_bounds("mcp-disabled-notice").is_some());
    assert!(view.debug_bounds("mcp-identify").is_some());

    click(view, "btn-view-settings");
    click(view, "settings-mcp-allowed");
    assert!(app.read_with(&*view, |app, _| app.ui_settings.mcp_connection_allowed));
    let stored = heron_app::settings::load_ui_settings(&fixture.data).expect("read back");
    assert!(stored.settings.mcp_connection_allowed);
}

#[gpui::test]
fn title_bar_style_persists_and_marks_restart(cx: &mut TestAppContext) {
    let (_temp, data, app, view) = open_without_project(cx);
    click(view, "btn-view-settings");
    // 默认自绘。
    assert_eq!(
        app.read_with(&*view, |app, _| app.ui_settings.title_bar_style),
        heron_app::settings::TitleBarStyle::Custom
    );
    click(view, "settings-nav-1");
    click(view, "settings-titlebar-system");
    assert_eq!(
        app.read_with(&*view, |app, _| app.ui_settings.title_bar_style),
        heron_app::settings::TitleBarStyle::System
    );
    let stored = heron_app::settings::load_ui_settings(&data).expect("read back");
    assert_eq!(
        stored.settings.title_bar_style,
        heron_app::settings::TitleBarStyle::System
    );
    click(view, "settings-titlebar-custom");
    let stored = heron_app::settings::load_ui_settings(&data).expect("read back");
    assert_eq!(
        stored.settings.title_bar_style,
        heron_app::settings::TitleBarStyle::Custom
    );
}

#[gpui::test]
fn save_failure_keeps_the_old_value_and_shows_the_banner(cx: &mut TestAppContext) {
    // 数据目录被一个同名文件占住 → 建目录/写盘必然失败。
    let temp = tempdir().unwrap();
    let blocked = temp.path().join("blocked");
    fs::write(&blocked, b"not a directory").unwrap();
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(None, blocked, cx));
    view.simulate_resize(size(px(1280.), px(800.)));
    view.run_until_parked();

    click(view, "btn-view-settings");
    let before = view.update(|_, cx| cx.reduce_motion());
    click(view, "settings-reduce-motion");
    assert_eq!(
        view.update(|_, cx| cx.reduce_motion()),
        before,
        "写盘失败时运行时行为必须回滚"
    );
    assert_eq!(
        app.read_with(&*view, |app, _| app.ui_settings.reduce_motion),
        None
    );
    assert!(view.debug_bounds("settings-save-error").is_some());
}

#[gpui::test]
fn corrupt_config_shows_defaults_and_a_notice(cx: &mut TestAppContext) {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    fs::create_dir_all(&data).unwrap();
    fs::write(data.join("config.json"), b"{ not json").unwrap();
    let (app, view) = open_with(cx, data);
    assert!(app.read_with(&*view, |app, _| app.settings_damaged));
    click(view, "btn-view-settings");
    assert!(view.debug_bounds("settings-load-damaged").is_some());
    assert!(view.debug_bounds("settings-reduce-motion").is_some());
    click(view, "settings-nav-3");
    assert!(view.debug_bounds("settings-version").is_some());
    assert!(view.debug_bounds("settings-load-damaged").is_some());
}

#[gpui::test]
fn window_controls_exist_only_with_the_custom_title_bar(cx: &mut TestAppContext) {
    let (_temp, _data, app, view) = open_without_project(cx);
    // 测试窗口默认报「系统标题栏」：这时最小化/最大化/关闭属于 OS，我们一个都不画。
    assert!(view.debug_bounds("window-controls").is_none());

    app.update(view, |app, cx| {
        app.note_live_title_bar_style(heron_app::settings::TitleBarStyle::Custom);
        cx.notify();
    });
    view.run_until_parked();

    for selector in [
        "window-controls",
        "window-drag",
        "window-minimize",
        "window-maximize",
        "window-close",
    ] {
        let bounds = view
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("missing bounds for {selector}"));
        assert!(bounds.size.width > px(0.), "{selector} has zero width");
        assert!(bounds.size.height > px(0.), "{selector} has zero height");
    }
    // Before opening a project the welcome surface owns the single opener.
    assert!(view.debug_bounds("btn-view-settings").is_some());
    assert!(view.debug_bounds("welcome-open").is_some());
    assert!(view.debug_bounds("btn-search").is_none());

    // 最小宽度 960 下，关闭按钮仍然完整落在窗口内（不能被按钮挤到画面外）。
    view.simulate_resize(size(px(960.), px(640.)));
    view.run_until_parked();
    let root = view.debug_bounds("heron-root").expect("root");
    let close = view.debug_bounds("window-close").expect("close button");
    assert!(close.right() <= root.right(), "关闭按钮越出窗口右边界");
    assert!(close.left() >= root.left(), "关闭按钮越出窗口左边界");
    assert!(close.size.width >= px(32.), "关闭按钮被压得太窄");
}

#[gpui::test]
fn resize_hot_zones_never_cover_the_window_controls(cx: &mut TestAppContext) {
    let (_temp, _data, app, view) = open_without_project(cx);
    app.update(view, |app, cx| {
        app.note_live_title_bar_style(heron_app::settings::TitleBarStyle::Custom);
        cx.notify();
    });
    view.run_until_parked();

    // 五个热区都在（顶边与左上/右上由平台处理，不画浮层）。
    let mut zones = Vec::new();
    for zone in [
        "win-resize-left",
        "win-resize-right",
        "win-resize-bottom",
        "win-resize-bottom-left",
        "win-resize-bottom-right",
    ] {
        zones.push((
            zone,
            view.debug_bounds(zone)
                .unwrap_or_else(|| panic!("missing resize zone {zone}")),
        ));
    }
    // Designer 裁定：热区一律从顶栏下沿起，且不得与任何窗口控制按钮相交，
    // 否则右上角那 12×12 会把关闭按钮的点击变成拉缩放。
    let topbar = px(crate::app::design::tokens::TOPBAR_HEIGHT);
    for (zone, bounds) in &zones {
        assert!(
            bounds.top() >= topbar,
            "{zone} starts at {:?}, above the {topbar:?} top bar",
            bounds.top()
        );
        for button in ["window-minimize", "window-maximize", "window-close"] {
            let control = view
                .debug_bounds(button)
                .unwrap_or_else(|| panic!("missing control {button}"));
            assert!(
                !bounds.intersects(&control),
                "{zone} covers {button}: zone {bounds:?} control {control:?}"
            );
        }
    }
}

#[gpui::test]
fn reading_desk_reaches_settings_from_the_global_bar(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    view.run_until_parked();
    click(view, "link-lnk_noise");
    click(view, "desk-edit-source");
    pump_visual_until(view, &app, |app| app.reading_pair.is_some());

    click(view, "desk-more");
    assert!(
        view.debug_bounds("desk-more-menu").is_some(),
        "更多菜单没打开"
    );
    assert!(view.debug_bounds("desk-return").is_some());
    view.simulate_keystrokes("escape");
    view.run_until_parked();
    assert!(view.debug_bounds("desk-more-menu").is_none());
    click_inside(view, "btn-view-settings", "shell-top-bar");
    assert_eq!(
        app.read_with(&*view, |app, _| app.center_view),
        CenterView::Settings
    );
    assert!(view.debug_bounds("settings-page").is_some());
}

#[gpui::test]
fn settings_page_only_claims_restart_when_the_live_bar_differs(cx: &mut TestAppContext) {
    let (_temp, _data, app, view) = open_without_project(cx);
    app.update(view, |app, cx| {
        app.note_live_title_bar_style(heron_app::settings::TitleBarStyle::Custom);
        cx.notify();
    });
    view.run_until_parked();
    click(view, "btn-view-settings");
    // 设置里是自绘、当前窗口也是自绘 → 不该出现「重启后生效」。
    assert!(app.read_with(&*view, |app, _| {
        app.ui_settings.title_bar_style == app.window_title_bar_style
    }));
    click(view, "settings-nav-1");
    click(view, "settings-titlebar-system");
    assert!(app.read_with(&*view, |app, _| {
        app.ui_settings.title_bar_style != app.window_title_bar_style
    }));
}

#[gpui::test]
fn standalone_pdf_keeps_window_controls_in_the_global_bar(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    view.simulate_resize(size(px(1280.), px(800.)));
    app.update(view, |app, cx| {
        app.note_live_title_bar_style(heron_app::settings::TitleBarStyle::Custom);
        app.open_document("papers/fixture.pdf", cx);
        cx.notify();
    });
    pump_visual_until(view, &app, |app| app.standalone_pdf());
    view.run_until_parked();
    let shell = view.debug_bounds("shell-top-bar").unwrap();
    let desk = view.debug_bounds("desk-top-bar").unwrap();
    assert_eq!(
        shell.size.height,
        px(crate::app::design::tokens::TOPBAR_HEIGHT)
    );
    assert_eq!(desk.top(), shell.bottom());
    assert_eq!(desk.size.height, px(crate::app::design::tokens::BAR));
    for selector in [
        "window-controls",
        "window-drag",
        "window-minimize",
        "window-maximize",
        "window-close",
    ] {
        let control = view.debug_bounds(selector).unwrap();
        assert!(
            control.top() >= shell.top() && control.bottom() <= shell.bottom(),
            "{selector}"
        );
    }
    // 最小窗口宽度 960 下，这条顶栏也必须把关闭按钮完整留在窗口里（不能被论文簇挤出去）。
    view.simulate_resize(size(px(960.), px(640.)));
    view.run_until_parked();
    let root = view.debug_bounds("heron-root").expect("root");
    let close = view.debug_bounds("window-close").expect("close button");
    assert!(
        close.right() <= root.right(),
        "独立 PDF 顶栏：关闭按钮越出右边界"
    );
    assert!(
        close.left() >= root.left(),
        "独立 PDF 顶栏：关闭按钮越出左边界"
    );
    assert!(
        close.size.width >= px(32.),
        "独立 PDF 顶栏：关闭按钮被压得太窄"
    );
    for selector in ["window-drag", "window-minimize"] {
        let bounds = view
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("独立 PDF 顶栏在 960 下缺 {selector}"));
        assert!(bounds.size.width > px(0.), "{selector} 在 960 下宽度为 0");
    }

    // 系统标题栏模式下这条顶栏同样不该画窗口按钮。
    app.update(view, |app, cx| {
        app.note_live_title_bar_style(heron_app::settings::TitleBarStyle::System);
        cx.notify();
    });
    view.run_until_parked();
    assert!(view.debug_bounds("window-controls").is_none());
}

#[gpui::test]
fn workspace_preserves_composition_in_search_and_draft_title(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let (app, view) = open_project_window(cx, &fixture);
    for (tab, field, target) in [
        (
            "btn-view-algorithms",
            "algorithm-search-input",
            InputTarget::Algorithm,
        ),
        (
            "btn-view-writing",
            "writing-new-title",
            InputTarget::Writing,
        ),
    ] {
        click(view, tab);
        click(view, field);
        app.update_in(view, |app, window, cx| {
            assert_eq!(app.active_input_target(window), Some(target));
            app.replace_and_mark_text_in_range(None, "对", Some(0..1), window, cx);
        });
        for shortcut in ["ctrl-t", "ctrl-k", "ctrl-p"] {
            view.simulate_keystrokes(shortcut);
            app.update_in(view, |app, window, cx| {
                assert!(!app.search_open, "{shortcut} interrupted a composition");
                assert_eq!(app.active_input_target(window), Some(target));
                assert_eq!(app.marked_text_range(window, cx), Some(0..1));
            });
        }
        for button in [
            "btn-view-settings",
            "btn-shell-more",
            "btn-search",
            "btn-mcp",
        ] {
            click(view, button);
            app.update_in(view, |app, window, cx| {
                assert_eq!(app.active_input_target(window), Some(target));
                assert_eq!(app.marked_text_range(window, cx), Some(0..1));
                assert!(!app.search_open && !app.shell_menu_open() && !app.mcp_ui.open);
            });
        }
        app.update_in(view, |app, window, cx| {
            app.replace_text_in_range(None, "对照", window, cx);
        });
        click(view, "btn-view-settings");
        assert_eq!(
            app.read_with(&*view, |app, _| app.center_view),
            CenterView::Settings
        );
    }
}

#[gpui::test]
fn workspace_owns_the_frame_across_all_pages_and_widths(cx: &mut TestAppContext) {
    use crate::app::reading_pair::{drag_box, page_loaded};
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
    assert!(view.debug_bounds("desk-route-paper").is_some());
    assert!(view.debug_bounds("desk-route-code").is_some());
    let link = app.read_with(&*view, |app, _| app.selected_link.clone().unwrap());
    for (width, height) in [(960., 640.), (1440., 900.), (1920., 1080.), (2560., 1440.)] {
        view.simulate_resize(size(px(width), px(height)));
        view.run_until_parked();
        let bar = view.debug_bounds("shell-top-bar").unwrap();
        let status = view.debug_bounds("status-bar").unwrap();
        let fixed = chrome::PRIMARY_NAV
            .iter()
            .map(|&(_, id, _)| id)
            .chain(["btn-search", "btn-mcp", "btn-shell-more"])
            .map(|id| (id, view.debug_bounds(id).unwrap()))
            .collect::<Vec<_>>();
        for (_, id, page) in chrome::PRIMARY_NAV.into_iter().cycle().skip(1).take(5) {
            click_inside(view, id, "shell-top-bar");
            assert_eq!(app.read_with(&*view, |app, _| app.center_view), page);
            assert_eq!(view.debug_bounds("shell-top-bar"), Some(bar));
            assert_eq!(view.debug_bounds("status-bar"), Some(status));
            for &(item, before) in &fixed {
                assert_eq!(
                    view.debug_bounds(item),
                    Some(before),
                    "{item} moved on {page:?} at {width}"
                );
                assert_eq!(bar.intersect(&before), before);
            }
            let content = view.debug_bounds("workspace-content").unwrap();
            let body = view.debug_bounds("workspace-body").unwrap();
            assert_eq!(content.intersect(&body), body);
            assert!(body.size.width > px(0.) && body.size.height > px(0.));
            assert!(content.top() >= bar.bottom());
            assert_eq!(content.bottom(), status.top());
            assert_eq!(
                view.debug_bounds("desk-top-bar").is_some(),
                page == CenterView::Document
            );
            if page != CenterView::Document {
                assert!(view.debug_bounds("sidebar").is_none());
                assert!(view.debug_bounds("desk-more").is_none());
            }
            if page == CenterView::Settings {
                assert_eq!(content.top(), bar.bottom());
                click(view, "settings-nav-1");
                assert!(view.debug_bounds("settings-nav-1").unwrap().right() <= body.left());
            }
        }
        app.read_with(&*view, |app, _| {
            assert_eq!(app.selected_link.as_deref(), Some(link.as_str()))
        });
        assert!(view.debug_bounds("desk-route-code").is_some());
    }
}

#[gpui::test]
fn empty_document_offers_one_file_opener_and_no_empty_inspector(cx: &mut TestAppContext) {
    let temp = tempdir().unwrap();
    let project = temp.path().join("project");
    let data = temp.path().join("data");
    fs::create_dir_all(project.join("src")).unwrap();
    fs::write(project.join("src/first.py"), "pass\n").unwrap();
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    view.simulate_resize(size(px(960.), px(640.)));
    view.run_until_parked();
    let body = view.debug_bounds("workspace-body").unwrap();
    assert_eq!(
        body.right(),
        view.debug_bounds("workspace-content").unwrap().right()
    );
    assert!(view.debug_bounds("tree-src").is_some());
    assert!(view.debug_bounds("sidebar-regions").is_none());
    assert!(view.debug_bounds("document-empty").is_some());
    click(view, "btn-shell-more");
    assert!(view.debug_bounds("btn-quick-open").is_none());
    view.simulate_keystrokes("escape");
    view.run_until_parked();
    click(view, "empty-quick-open");
    app.read_with(&*view, |app, _| {
        assert!(app.search_open && app.search_mode == SearchMode::QuickOpen);
    });
}

#[gpui::test]
fn five_tabs_and_global_actions_fit_and_stay_in_order(cx: &mut TestAppContext) {
    let (_temp, _data, app, view) = open_without_project(cx);
    let tabs = [
        "btn-view-document",
        "btn-view-algorithms",
        "btn-view-snapshots",
        "btn-view-writing",
        "btn-view-settings",
    ];
    assert_eq!(chrome::PRIMARY_NAV.map(|(_, id, _)| id), tabs);
    for (width, height) in [(960., 640.), (1440., 900.), (1920., 1080.), (2560., 1440.)] {
        view.simulate_resize(size(px(width), px(height)));
        view.run_until_parked();
        for page in ["btn-view-settings", "btn-view-document"] {
            click(view, page);
            let bar = view.debug_bounds("shell-top-bar").unwrap();
            let mut edge = bar.left();
            let settings = page == "btn-view-settings";
            assert_eq!(view.debug_bounds("btn-open-project").is_some(), settings);
            assert_eq!(view.debug_bounds("welcome-open").is_none(), settings);
            for id in ["btn-search", "btn-mcp", "btn-shell-more"] {
                assert!(view.debug_bounds(id).is_none(), "{id} without a project");
            }
            for id in tabs {
                let item = view.debug_bounds(id).unwrap();
                assert!(
                    item.left() >= edge && item.right() <= bar.right() && item.size.width > px(0.),
                    "{id} at {width}"
                );
                assert!(item.top() >= bar.top() && item.bottom() <= bar.bottom());
                edge = item.right();
            }
        }
        click(view, "welcome-open");
        assert!(view.did_prompt_for_paths());
        view.simulate_path_prompt_response(|_| None);
        view.run_until_parked();
        for id in ["btn-quick-open", "btn-import", "btn-export", "btn-reload"] {
            assert!(
                view.debug_bounds(id).is_none(),
                "{id} without a project at {width}"
            );
        }
        view.simulate_keystrokes("escape");
        view.run_until_parked();
        assert!(view.debug_bounds("shell-file-menu").is_none());
        app.update_in(view, |app, window, _| {
            assert!(app.root_focus.is_focused(window))
        });
    }
}
