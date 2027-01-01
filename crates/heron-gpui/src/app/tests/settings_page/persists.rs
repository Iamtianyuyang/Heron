use super::*;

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
        heron_app::load_ui_settings(&data)
            .unwrap()
            .settings
            .reduce_motion,
        Some(before)
    );
}

#[gpui::test]
fn code_font_size_is_interactive_independent_and_resets_to_auto(cx: &mut TestAppContext) {
    let (_temp, data) = {
        let (temp, data, app, view) = open_without_project(cx);
        view.simulate_resize(size(px(960.), px(640.)));
        view.run_until_parked();
        click(view, "btn-view-settings");
        view.run_until_parked();

        let page = view.debug_bounds("settings-page").expect("settings page");
        assert!(page.right() <= px(960.));
        for selector in [
            "code-font-auto",
            "code-font-11",
            "code-font-12",
            "code-font-13",
            "code-font-14",
            "code-font-16",
            "code-font-18",
            "code-font-20",
        ] {
            let bounds = view.debug_bounds(selector).expect("code font segment");
            assert!(
                bounds.left() >= page.left() && bounds.right() <= page.right(),
                "{selector} fits at 960"
            );
            assert!(bounds.size.height > px(0.), "{selector} has zero height");
        }
        // 「自动」保持改动前的行为：没有对照分栏时就是 CODE。
        assert_eq!(
            app.read_with(&*view, |app, _| app.code_font_size()),
            crate::app::design::tokens::CODE
        );

        click(view, "code-font-16");
        view.run_until_parked();
        assert_eq!(app.read_with(&*view, |app, _| app.code_font_size()), 16.);
        assert_eq!(
            heron_app::load_ui_settings(&data).unwrap().code_font,
            Some(16)
        );
        assert!(
            crate::app::design::tokens::source_leading(16.) > 16.,
            "larger code type keeps its leading"
        );
        (temp, data)
    };

    // 用同一份设置重开窗口：字号来自持久化，而不是上个窗口的内存。
    let data_for_window = data.clone();
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(None, data_for_window, cx));
    view.simulate_resize(size(px(960.), px(640.)));
    view.run_until_parked();
    assert_eq!(app.read_with(&*view, |app, _| app.code_font_size()), 16.);

    click(view, "btn-view-settings");
    view.run_until_parked();
    assert!(view.debug_bounds("code-font-16").is_some());
    // 设回「自动」会移除覆盖键，而不是留下旧字号。
    click(view, "code-font-auto");
    view.run_until_parked();
    assert_eq!(
        app.read_with(&*view, |app, _| app.code_font_size()),
        crate::app::design::tokens::CODE
    );
    assert_eq!(heron_app::load_ui_settings(&data).unwrap().code_font, None);
    assert!(view.debug_bounds("settings-save-error").is_none());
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
    let groups: [(&str, &[&str]); 5] = [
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
        ("settings-nav-4", &["skin-0-import"]),
    ];
    assert!(view.debug_bounds("settings-reduce-motion").is_some());
    for active in [1, 2, 3, 4, 0] {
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
fn tool_slots_choose_skins_independently_and_import_single_icons(cx: &mut TestAppContext) {
    let (temp, data, app, view) = open_without_project(cx);
    click(view, "btn-view-settings");
    view.run_until_parked();
    // 工具皮肤在「个性化」（序号 4）里，通用页不该出现导入入口。
    assert!(
        view.debug_bounds("skin-0-import").is_none(),
        "通用页不该出现工具皮肤"
    );
    click(view, "settings-nav-4");
    view.run_until_parked();
    assert!(view.debug_bounds("skin-0-import").is_some());
    assert!(
        view.debug_bounds("skin-0-custom").is_none(),
        "未导入时不该有自定义按钮"
    );

    for (selector, index, key) in [
        ("skin-1-sage", 1, "sage"),
        ("skin-2-titanium", 2, "titanium"),
        ("skin-3-plain", 3, "plain"),
    ] {
        click(view, selector);
        view.run_until_parked();
        app.read_with(&*view, |app, _| {
            assert_eq!(app.tool_library[index].index, index);
            assert_eq!(app.tool_library[index].key, key);
            assert!(app.settings_error.is_none());
        });
        assert_eq!(
            heron_app::load_tool_style(&data, index).unwrap(),
            (key.to_string(), None)
        );
        assert_eq!(
            crate::app::tool_skins::library::Library::load(&data, index).key,
            key
        );
    }
    app.read_with(&*view, |app, _| {
        assert_eq!(app.tool_library[0].key, "brass");
        assert!(app.tool_library[0].pack.is_some());
        assert!(app.tool_library[1].pack.is_some());
        assert!(app.tool_library[2].pack.is_some());
        assert!(app.tool_library[3].pack.is_none());
    });

    // 第 0 位导入四格图，第 3 位导入单图：各自只改自己那格。
    let terracotta: &[u8] =
        include_bytes!("../../../../../../assets/tools/examples/terracotta.png");
    let source = temp.path().join("terracotta.png");
    fs::write(&source, terracotta).unwrap();
    click(view, "skin-0-import");
    assert!(view.did_prompt_for_paths());
    view.simulate_path_prompt_response({
        let source = source.clone();
        move |options| {
            assert!(options.files);
            assert!(!options.directories);
            assert!(!options.multiple);
            Some(vec![source])
        }
    });
    pump_visual_until(view, &app, |app| app.tool_importing.is_none());
    view.run_until_parked();
    let terracotta_digest = heron_store::sha256_hex(terracotta);
    app.read_with(&*view, |app, _| {
        assert!(app.settings_error.is_none());
        assert_eq!(app.tool_library[0].key, "custom");
        assert_eq!(
            app.tool_library[0].custom.as_deref(),
            Some(terracotta_digest.as_str())
        );
        assert_eq!(app.tool_library[1].key, "sage");
        assert_eq!(app.tool_library[3].key, "plain");
    });
    assert!(view.debug_bounds("skin-0-custom").is_some());

    let apricot: &[u8] = include_bytes!("../../../../../../assets/tools/examples/apricot-note.png");
    let single = temp.path().join("apricot-note.png");
    fs::write(&single, apricot).unwrap();
    click(view, "skin-3-import");
    assert!(view.did_prompt_for_paths());
    view.simulate_path_prompt_response(move |_| Some(vec![single.clone()]));
    pump_visual_until(view, &app, |app| app.tool_importing.is_none());
    view.run_until_parked();
    let apricot_digest = heron_store::sha256_hex(apricot);
    app.read_with(&*view, |app, _| {
        assert!(app.settings_error.is_none());
        assert_eq!(app.tool_library[3].key, "custom");
        assert_eq!(
            app.tool_library[3].custom.as_deref(),
            Some(apricot_digest.as_str())
        );
        assert_eq!(
            app.tool_library[0].custom.as_deref(),
            Some(terracotta_digest.as_str())
        );
        assert_eq!(app.tool_library[1].key, "sage");
        assert_eq!(app.tool_library[2].key, "titanium");
        assert!(app.tool_library[2].custom.is_none());
    });
    assert_eq!(
        fs::read(
            data.join("tool-skins")
                .join(format!("{apricot_digest}.png"))
        )
        .unwrap()
        .as_slice(),
        apricot
    );

    // 重开项目：每一格只记得自己的选择。
    let reloaded = (0..4)
        .map(|index| crate::app::tool_skins::library::Library::load(&data, index))
        .collect::<Vec<_>>();
    let expected = [
        ("custom", Some(terracotta_digest.as_str())),
        ("sage", None),
        ("titanium", None),
        ("custom", Some(apricot_digest.as_str())),
    ];
    for (index, (key, digest)) in expected.iter().enumerate() {
        assert_eq!(reloaded[index].index, index);
        assert_eq!(reloaded[index].key, *key, "skin {index} after reload");
        assert_eq!(reloaded[index].custom.as_deref(), *digest, "digest {index}");
    }
    assert!(reloaded[3].pack.is_some());
}

#[gpui::test]
fn imported_skin_survives_source_removal_and_bad_input_preserves_selection(
    cx: &mut TestAppContext,
) {
    let (temp, data, app, view) = open_without_project(cx);
    let bytes: &[u8] = include_bytes!("../../../../../../assets/tools/examples/terracotta.png");
    let source = temp.path().join("terracotta.png");
    fs::write(&source, bytes).unwrap();
    click(view, "btn-view-settings");
    view.run_until_parked();
    click(view, "settings-nav-4");
    view.run_until_parked();
    // 另一个位先选青瓷：导入只动第 0 位。
    click(view, "skin-1-sage");
    view.run_until_parked();

    click(view, "skin-0-import");
    assert!(view.did_prompt_for_paths());
    view.simulate_path_prompt_response({
        let source = source.clone();
        move |options| {
            assert!(options.files);
            assert!(!options.directories);
            assert!(!options.multiple);
            Some(vec![source])
        }
    });
    pump_visual_until(view, &app, |app| app.tool_importing.is_none());
    view.run_until_parked();
    let digest = app.read_with(&*view, |app, _| {
        assert!(app.settings_error.is_none());
        assert_eq!(app.tool_library[0].key, "custom");
        assert!(app.tool_library[0].pack.is_some());
        assert_eq!(app.tool_library[1].key, "sage");
        assert_eq!(app.tool_library[2].key, "brass");
        app.tool_library[0].custom.clone().expect("custom digest")
    });
    assert_eq!(digest.len(), 64);
    assert_eq!(digest, heron_store::sha256_hex(bytes));
    assert!(view.debug_bounds("skin-0-custom").is_some());
    assert_eq!(
        heron_app::load_tool_style(&data, 0).unwrap(),
        ("custom".to_string(), Some(digest.clone()))
    );
    assert_eq!(
        heron_app::load_tool_style(&data, 1).unwrap(),
        ("sage".to_string(), None)
    );
    assert_eq!(
        heron_app::load_tool_style(&data, 2).unwrap(),
        ("brass".to_string(), None)
    );
    let managed = data.join("tool-skins").join(format!("{digest}.png"));
    assert_eq!(fs::read(&managed).unwrap().as_slice(), bytes);

    // 删掉用户选择的源文件后，托管副本仍然可用。
    fs::remove_file(&source).unwrap();
    assert!(!source.exists());
    let reloaded = crate::app::tool_skins::library::Library::load(&data, 0);
    assert_eq!(reloaded.key, "custom");
    assert!(reloaded.pack.is_some());
    assert_eq!(reloaded.custom.as_deref(), Some(digest.as_str()));
    assert_eq!(
        crate::app::tool_skins::library::Library::load(&data, 1).key,
        "sage"
    );

    // 切到线稿后自定义摘要保留，可以切回并从托管副本重新读取。
    click(view, "skin-0-plain");
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert_eq!(app.tool_library[0].key, "plain");
        assert!(app.tool_library[0].pack.is_none());
        assert_eq!(app.tool_library[0].custom.as_deref(), Some(digest.as_str()));
        assert_eq!(app.tool_library[1].key, "sage");
        assert!(app.tool_library[2].custom.is_none());
    });
    assert_eq!(
        heron_app::load_tool_style(&data, 0).unwrap(),
        ("plain".to_string(), Some(digest.clone()))
    );

    // 取消导入：选择、已安装摘要、其他位和错误都不变。
    click(view, "skin-0-import");
    assert!(view.did_prompt_for_paths());
    view.simulate_path_prompt_response(|_| None);
    pump_visual_until(view, &app, |app| app.tool_importing.is_none());
    app.read_with(&*view, |app, _| {
        assert_eq!(app.tool_library[0].key, "plain");
        assert_eq!(app.tool_library[0].custom.as_deref(), Some(digest.as_str()));
        assert_eq!(app.tool_library[1].key, "sage");
        assert!(app.settings_error.is_none());
    });
    assert_eq!(
        heron_app::load_tool_style(&data, 1).unwrap(),
        ("sage".to_string(), None)
    );
    assert_eq!(
        heron_app::load_tool_style(&data, 3).unwrap(),
        ("brass".to_string(), None)
    );

    // 无效文件：给出错误，但当前选择、已安装皮肤与其他位保持不变。
    let invalid = temp.path().join("invalid.png");
    fs::write(&invalid, b"not a png").unwrap();
    click(view, "skin-0-import");
    assert!(view.did_prompt_for_paths());
    view.simulate_path_prompt_response(move |_| Some(vec![invalid.clone()]));
    pump_visual_until(view, &app, |app| app.tool_importing.is_none());
    app.read_with(&*view, |app, _| {
        assert!(app
            .settings_error
            .as_deref()
            .is_some_and(|error| error.starts_with("皮肤未能导入：")));
        assert_eq!(app.tool_library[0].key, "plain");
        assert_eq!(app.tool_library[0].custom.as_deref(), Some(digest.as_str()));
        assert_eq!(app.tool_library[1].key, "sage");
        assert!(app.tool_library[2].custom.is_none());
    });
    assert_eq!(
        heron_app::load_tool_style(&data, 0).unwrap(),
        ("plain".to_string(), Some(digest.clone()))
    );
    assert_eq!(
        heron_app::load_tool_style(&data, 1).unwrap(),
        ("sage".to_string(), None)
    );

    click(view, "skin-0-custom");
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert_eq!(app.tool_library[0].key, "custom");
        assert!(app.tool_library[0].pack.is_some());
        assert!(app.settings_error.is_none());
        assert_eq!(app.tool_library[1].key, "sage");
    });
    assert_eq!(
        heron_app::load_tool_style(&data, 0).unwrap(),
        ("custom".to_string(), Some(digest.clone()))
    );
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
    let stored = heron_app::load_ui_settings(&data).expect("read back");
    assert_eq!(stored.settings.reduce_motion, Some(after));
    assert!(!stored.damaged);
    // 再点一次回到相反值，并且仍旧落盘。
    click(view, "settings-reduce-motion");
    assert_eq!(view.update(|_, cx| cx.reduce_motion()), before);
    let stored = heron_app::load_ui_settings(&data).expect("read back");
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
    let stored = heron_app::load_ui_settings(&fixture.data).expect("read back");
    assert!(!stored.settings.mcp_connection_allowed);

    // MCP 面板里要看得到原因，但没有第二个开关（面板挂在阅读台，先回文档视图）。
    click(view, "btn-view-document");
    click(view, "btn-mcp");
    assert!(view.debug_bounds("mcp-disabled-notice").is_some());
    assert!(view.debug_bounds("mcp-identify").is_some());

    click(view, "btn-view-settings");
    click(view, "settings-mcp-allowed");
    assert!(app.read_with(&*view, |app, _| app.ui_settings.mcp_connection_allowed));
    let stored = heron_app::load_ui_settings(&fixture.data).expect("read back");
    assert!(stored.settings.mcp_connection_allowed);
}

#[gpui::test]
fn title_bar_style_persists_and_marks_restart(cx: &mut TestAppContext) {
    let (_temp, data, app, view) = open_without_project(cx);
    click(view, "btn-view-settings");
    // 默认自绘。
    assert_eq!(
        app.read_with(&*view, |app, _| app.ui_settings.title_bar_style),
        heron_app::TitleBarStyle::Custom
    );
    click(view, "settings-nav-1");
    click(view, "settings-titlebar-system");
    assert_eq!(
        app.read_with(&*view, |app, _| app.ui_settings.title_bar_style),
        heron_app::TitleBarStyle::System
    );
    let stored = heron_app::load_ui_settings(&data).expect("read back");
    assert_eq!(
        stored.settings.title_bar_style,
        heron_app::TitleBarStyle::System
    );
    click(view, "settings-titlebar-custom");
    let stored = heron_app::load_ui_settings(&data).expect("read back");
    assert_eq!(
        stored.settings.title_bar_style,
        heron_app::TitleBarStyle::Custom
    );
}
