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
fn settings_view_opens_without_a_project_and_shows_every_control(cx: &mut TestAppContext) {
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
    for selector in [
        "settings-reduce-motion",
        "settings-mcp-allowed",
        "settings-title-bar",
        "settings-titlebar-custom",
        "settings-titlebar-system",
        "settings-open-data-dir",
        "settings-version",
    ] {
        let bounds = view
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("missing bounds for {selector}"));
        assert!(bounds.size.width > px(0.), "{selector} has zero width");
        assert!(bounds.size.height > px(0.), "{selector} has zero height");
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
    for selector in ["settings-reduce-motion", "settings-version"] {
        assert!(view.debug_bounds(selector).is_some(), "{selector} missing");
    }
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
    // 窗口条与外壳顶栏是同一条：原有按钮没有被顶掉。
    assert!(view.debug_bounds("btn-view-settings").is_some());
    assert!(view.debug_bounds("btn-search").is_some());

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
fn reading_desk_more_menu_reaches_the_same_settings_page(cx: &mut TestAppContext) {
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
    assert!(
        view.debug_bounds("menu-view-settings").is_some(),
        "阅读台「更多」里没有设置入口"
    );
    click(view, "menu-view-settings");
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
    click(view, "settings-titlebar-system");
    assert!(app.read_with(&*view, |app, _| {
        app.ui_settings.title_bar_style != app.window_title_bar_style
    }));
}

#[gpui::test]
fn standalone_pdf_bar_also_draws_the_window_controls(cx: &mut TestAppContext) {
    // 单开一篇 PDF 时走的是 pdf_bar（desk_row 的另一条分支）：它也得是窗口条，
    // 否则这个视图下窗口既不能拖、也没有最小化/关闭按钮。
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
    assert!(
        view.debug_bounds("desk-top-bar").is_some(),
        "独立 PDF 顶栏没渲染"
    );
    for selector in [
        "window-controls",
        "window-drag",
        "window-minimize",
        "window-close",
    ] {
        assert!(
            view.debug_bounds(selector).is_some(),
            "独立 PDF 顶栏缺 {selector}"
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
            for id in tabs
                .into_iter()
                .chain(["btn-search", "btn-mcp", "btn-shell-more"])
            {
                let item = view.debug_bounds(id).unwrap();
                assert!(
                    item.left() >= edge && item.right() <= bar.right() && item.size.width > px(0.),
                    "{id} at {width}"
                );
                assert!(item.top() >= bar.top() && item.bottom() <= bar.bottom());
                edge = item.right();
            }
        }
        assert!(view.debug_bounds("welcome-open").is_some());
        click(view, "btn-shell-more");
        for id in [
            "btn-open-project",
            "btn-quick-open",
            "btn-import",
            "btn-export",
            "btn-reload",
        ] {
            assert!(view.debug_bounds(id).is_some(), "{id} at {width}");
        }
        view.simulate_keystrokes("escape");
        view.run_until_parked();
        assert!(view.debug_bounds("shell-file-menu").is_none());
        app.update_in(view, |app, window, _| {
            assert!(app.root_focus.is_focused(window))
        });
    }
}
