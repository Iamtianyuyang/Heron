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
