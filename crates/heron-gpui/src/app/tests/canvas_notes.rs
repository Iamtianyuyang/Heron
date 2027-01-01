use super::*;

#[gpui::test]
fn canvas_note_edit_cancel_undo_save_limits_and_restart(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let yaml_before = fs::read(fixture.project.join(LINKS_PATH)).unwrap();
    let (app, cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    let revision_before = app.read_with(&*cx, |app, _| {
        app.session.as_ref().unwrap().state().registry_revision
    });

    click(cx, "region-reg_noise");
    click(cx, "btn-canvas-mode");
    app.read_with(&*cx, |app, _| {
        assert!(app.canvas.active);
        assert_eq!(app.selected_region.as_deref(), Some("reg_noise"));
    });
    let region_edit_point = app.read_with(&*cx, |app, _| {
        let bounds = app.canvas.bounds.get();
        let scene = app.canvas_scene(super::canvas::CanvasViewport {
            width: bounds.width.round() as u32,
            height: bounds.height.round() as u32,
        });
        let region = scene.region("reg_noise").expect("region card");
        point(
            px(bounds.origin_x + region.edit_button.center().x),
            px(bounds.origin_y + region.edit_button.center().y - app.canvas.scroll_y),
        )
    });
    cx.simulate_click(region_edit_point, Modifiers::none());
    cx.run_until_parked();
    let editor_bounds = cx
        .debug_bounds("canvas-note-editor")
        .expect("note editor bounds");
    let note_bounds = app
        .read_with(&*cx, |app, _| app.canvas.note_last_bounds)
        .expect("note editor element bounds");
    assert!(note_bounds.size.width > px(200.0));
    assert!(note_bounds.size.height > px(100.0));
    assert!(note_bounds.origin.x >= editor_bounds.origin.x - px(2.0));
    assert!(note_bounds.origin.y >= editor_bounds.origin.y - px(2.0));
    assert!(note_bounds.origin.x <= editor_bounds.origin.x + px(8.0));
    assert!(note_bounds.origin.y <= editor_bounds.origin.y + px(8.0));
    app.update_in(cx, |app, window, _| {
        assert_eq!(
            app.active_input_target(window),
            Some(InputTarget::CanvasNote)
        );
        assert!(app.canvas_focus.is_focused(window));
    });
    let placeholder_lines = app.update_in(cx, |_, window, _| {
        let placeholder = "写下批注（Ctrl+Enter 保存，Esc 取消）";
        window
            .text_system()
            .shape_text(
                SharedString::from(placeholder),
                px(12.5),
                &[TextRun {
                    len: placeholder.len(),
                    font: gpui::font(ui_font()),
                    color: rgb(FAINT).into(),
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                }],
                Some(px(300.0)),
                Some(2),
            )
            .map(|lines| lines.len())
            .unwrap_or(0)
    });
    assert!(
        placeholder_lines > 0,
        "empty canvas note editor placeholder did not shape"
    );
    cx.simulate_input("真实鼠标打开");
    for action in ["btn-view-document", "btn-canvas-mode", "btn-view-settings"] {
        click(cx, action);
        app.read_with(&*cx, |app, _| {
            assert!(app.canvas.active);
            assert_eq!(app.center_view, CenterView::Document);
            assert!(
                app.status.message.contains("未保存"),
                "{action}: {}",
                app.status.message
            );
            assert_eq!(app.canvas.note_edit.as_ref().unwrap().text, "真实鼠标打开");
        });
    }
    app.read_with(&*cx, |app, _| {
        assert_eq!(
            app.canvas.note_edit.as_ref().map(|edit| edit.text.as_str()),
            Some("真实鼠标打开")
        );
    });
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| assert!(app.canvas.note_edit.is_none()));
    cx.simulate_keystrokes("shift-f10");
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| {
        assert!(app.canvas.menu.is_some(), "canvas action menu did not open");
    });
    click(cx, "canvas-menu-edit");
    app.read_with(&*cx, |app, _| {
        assert_eq!(
            app.canvas.note_edit.as_ref().map(|edit| edit.text.as_str()),
            Some("")
        );
    });

    cx.simulate_input("不应保存");
    cx.simulate_keystrokes("ctrl-z");
    app.read_with(&*cx, |app, _| {
        let edit = app
            .canvas
            .note_edit
            .as_ref()
            .expect("note editor remains open");
        assert_eq!(edit.text, "");
        assert!(!edit.is_dirty());
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before
        );
    });
    cx.simulate_keystrokes("escape");
    app.read_with(&*cx, |app, _| {
        assert!(app.canvas.note_edit.is_none());
        assert!(app.session.as_ref().unwrap().registry().file.regions[0]
            .summary
            .is_empty());
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before
        );
    });

    cx.simulate_keystrokes("shift-f10");
    cx.run_until_parked();
    click(cx, "canvas-menu-edit");
    cx.simulate_input("训练目标对应预测噪声");
    cx.simulate_keystrokes("enter");
    cx.simulate_input("第二行 🚀 换行保留");
    app.read_with(&*cx, |app, _| {
        assert_eq!(
            app.canvas.note_edit.as_ref().map(|edit| edit.text.as_str()),
            Some("训练目标对应预测噪声\n第二行 🚀 换行保留")
        );
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before
        );
    });
    cx.simulate_keystrokes("ctrl-enter");
    app.read_with(&*cx, |app, _| {
        assert!(app.canvas.note_edit.is_none());
        assert_eq!(
            app.session.as_ref().unwrap().registry().file.regions[0].summary,
            "训练目标对应预测噪声\n第二行 🚀 换行保留"
        );
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before + 1
        );
    });

    click(cx, "btn-undo");
    app.read_with(&*cx, |app, _| {
        assert!(app.session.as_ref().unwrap().registry().file.regions[0]
            .summary
            .is_empty());
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before + 2
        );
    });
    click(cx, "btn-redo");
    app.read_with(&*cx, |app, _| {
        assert_eq!(
            app.session.as_ref().unwrap().registry().file.regions[0].summary,
            "训练目标对应预测噪声\n第二行 🚀 换行保留"
        );
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before + 3
        );
    });
    assert_eq!(
        fs::read(fixture.project.join(LINKS_PATH)).unwrap(),
        yaml_before
    );

    click(cx, "btn-canvas-mode");
    click(cx, "link-lnk_noise");
    click(cx, "btn-canvas-mode");
    cx.simulate_keystrokes("shift-f10");
    cx.run_until_parked();
    click(cx, "canvas-menu-edit");
    let oversized = "x".repeat(4_097);
    app.update_in(cx, |app, window, cx| {
        app.replace_text_in_range(None, &oversized, window, cx);
    });
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| {
        let edit = app
            .canvas
            .note_edit
            .as_ref()
            .expect("note editor remains open");
        assert_eq!(edit.text.len(), 4_097);
        assert!(edit
            .error
            .as_deref()
            .is_some_and(|error| error.contains("4096")));
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before + 3
        );
    });
    cx.simulate_keystrokes("ctrl-enter");
    app.read_with(&*cx, |app, _| {
        assert!(app.canvas.note_edit.is_some());
        assert!(app.status.tone == Tone::Error);
        assert!(app.status.message.contains("4096"));
        assert!(app.session.as_ref().unwrap().registry().file.links[0]
            .note
            .is_empty());
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before + 3
        );
    });
    click(cx, "canvas-note-cancel");
    app.read_with(&*cx, |app, _| {
        assert!(app.canvas.note_edit.is_none());
        assert!(app.session.as_ref().unwrap().registry().file.links[0]
            .note
            .is_empty());
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before + 3
        );
    });
    app.update(&mut *cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
    assert_eq!(
        fs::read(fixture.project.join(LINKS_PATH)).unwrap(),
        yaml_before
    );

    let (reopened, cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    reopened.read_with(&*cx, |app, _| {
        assert_eq!(
            app.session.as_ref().unwrap().registry().file.regions[0].summary,
            "训练目标对应预测噪声\n第二行 🚀 换行保留"
        );
        assert!(app.session.as_ref().unwrap().registry().file.links[0]
            .note
            .is_empty());
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before + 3
        );
    });
    reopened.update(&mut *cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn canvas_wire_creation_cancel_duplicate_and_undo(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let mut file = legacy_contract_file();
    let mut extra = file.regions[0].clone();
    extra.id = "reg_extra".to_string();
    extra.label = "额外区域".to_string();
    file.regions.push(extra);
    file.sort();
    file.schema = file.canonical_schema();
    fs::write(fixture.project.join(LINKS_PATH), links_yaml(&file).unwrap()).unwrap();
    let yaml_before = fs::read(fixture.project.join(LINKS_PATH)).unwrap();
    let (app, cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    click(cx, "region-reg_noise");
    click(cx, "btn-canvas-mode");
    let revision_before = app.read_with(&*cx, |app, _| {
        assert!(app.canvas.active);
        app.session.as_ref().unwrap().state().registry_revision
    });
    let (from_extra, from_noise, to, blank) = canvas_scene_points(&app, cx);

    cx.simulate_mouse_down(from_extra, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(blank, Some(MouseButton::Left), Modifiers::none());
    cx.simulate_mouse_up(blank, MouseButton::Left, Modifiers::none());
    app.read_with(&*cx, |app, _| {
        assert!(app.canvas.drag.is_none());
        assert!(app.status.message.contains("已取消连线"));
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before
        );
        assert_eq!(app.session.as_ref().unwrap().registry().file.links.len(), 1);
    });

    cx.simulate_mouse_down(from_noise, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(to, Some(MouseButton::Left), Modifiers::none());
    app.read_with(&*cx, |app, _| match app.canvas.drag.as_ref() {
        Some(super::canvas::CanvasDrag::Wire {
            existing_link,
            target,
            ..
        }) => {
            assert_eq!(existing_link.as_deref(), Some("lnk_noise"));
            assert!(matches!(
                target,
                Some(super::canvas::CanvasWireEnd::Code(_))
            ));
        }
        other => panic!("expected duplicate wire preview, got {other:?}"),
    });
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.selected_link.as_deref(), Some("lnk_noise"));
        assert!(app.status.message.contains("已有关联"));
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before
        );
        assert_eq!(app.session.as_ref().unwrap().registry().file.links.len(), 1);
    });

    cx.simulate_mouse_down(from_extra, MouseButton::Left, Modifiers::none());
    app.read_with(&*cx, |app, _| {
        assert!(matches!(
            app.canvas.drag,
            Some(super::canvas::CanvasDrag::Wire {
                origin: super::canvas::CanvasWireEnd::Region(ref id),
                ..
            }) if id == "reg_extra"
        ));
    });
    cx.simulate_mouse_move(to, Some(MouseButton::Left), Modifiers::none());
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
    app.read_with(&*cx, |app, _| {
        let state = &app.session.as_ref().unwrap().state();
        assert_eq!(state.registry_revision, revision_before + 1);
        assert!(app
            .selected_link
            .as_deref()
            .is_some_and(|id| id.starts_with("lnk_gpui_")));
        assert_eq!(app.selected_region.as_deref(), Some("reg_extra"));
        assert!(app.status.message.contains("已建立区域与代码块的关联"));
        let file = &app.session.as_ref().unwrap().registry().file;
        assert_eq!(file.links.len(), 2);
        let created = file
            .links
            .iter()
            .find(|link| link.region_id.as_deref() == Some("reg_extra"))
            .expect("created link");
        assert_eq!(created.role, Role::Implements);
        assert_eq!(created.code, file.links[0].code);
    });
    assert_eq!(
        fs::read(fixture.project.join(LINKS_PATH)).unwrap(),
        yaml_before
    );

    click(cx, "btn-undo");
    app.read_with(&*cx, |app, _| {
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before + 2
        );
        assert_eq!(app.session.as_ref().unwrap().registry().file.links.len(), 1);
    });
    click(cx, "btn-redo");
    app.read_with(&*cx, |app, _| {
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before + 3
        );
        assert_eq!(app.session.as_ref().unwrap().registry().file.links.len(), 2);
    });
    app.update(&mut *cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn canvas_reverse_wire_creation_from_code_port_cancel_duplicate_and_success(
    cx: &mut TestAppContext,
) {
    let fixture = setup_project();
    let mut file = legacy_contract_file();
    let mut extra = file.regions[0].clone();
    extra.id = "reg_extra".to_string();
    extra.label = "额外区域".to_string();
    file.regions.push(extra);
    file.sort();
    file.schema = file.canonical_schema();
    fs::write(fixture.project.join(LINKS_PATH), links_yaml(&file).unwrap()).unwrap();
    let yaml_before = fs::read(fixture.project.join(LINKS_PATH)).unwrap();
    let (app, cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    click(cx, "region-reg_noise");
    click(cx, "btn-canvas-mode");
    let revision_before = app.read_with(&*cx, |app, _| {
        app.session.as_ref().unwrap().state().registry_revision
    });
    let (from_extra, from_noise, code_port, blank) = canvas_scene_points(&app, cx);

    cx.simulate_mouse_down(code_port, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(blank, Some(MouseButton::Left), Modifiers::none());
    cx.simulate_mouse_up(blank, MouseButton::Left, Modifiers::none());
    app.read_with(&*cx, |app, _| {
        assert!(app.canvas.drag.is_none());
        assert!(app.status.message.contains("已取消连线"));
        assert_eq!(app.session.as_ref().unwrap().registry().file.links.len(), 1);
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before
        );
    });

    cx.simulate_mouse_down(code_port, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(from_noise, Some(MouseButton::Left), Modifiers::none());
    app.read_with(&*cx, |app, _| match app.canvas.drag.as_ref() {
        Some(super::canvas::CanvasDrag::Wire {
            origin: super::canvas::CanvasWireEnd::Code(_),
            target: Some(super::canvas::CanvasWireEnd::Region(region_id)),
            existing_link,
            ..
        }) => {
            assert_eq!(region_id, "reg_noise");
            assert_eq!(existing_link.as_deref(), Some("lnk_noise"));
        }
        other => panic!("expected reverse duplicate wire preview, got {other:?}"),
    });
    cx.simulate_mouse_up(from_noise, MouseButton::Left, Modifiers::none());
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.selected_link.as_deref(), Some("lnk_noise"));
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before
        );
    });

    cx.simulate_mouse_down(code_port, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(from_extra, Some(MouseButton::Left), Modifiers::none());
    app.read_with(&*cx, |app, _| match app.canvas.drag.as_ref() {
        Some(super::canvas::CanvasDrag::Wire {
            origin: super::canvas::CanvasWireEnd::Code(_),
            target: Some(super::canvas::CanvasWireEnd::Region(region_id)),
            existing_link: None,
            rejected: None,
            ..
        }) => assert_eq!(region_id, "reg_extra"),
        other => panic!("expected reverse wire preview, got {other:?}"),
    });
    cx.simulate_mouse_up(from_extra, MouseButton::Left, Modifiers::none());
    app.read_with(&*cx, |app, _| {
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before + 1
        );
        assert_eq!(app.selected_region.as_deref(), Some("reg_extra"));
        assert!(app
            .selected_link
            .as_deref()
            .is_some_and(|id| id.starts_with("lnk_gpui_")));
        let file = &app.session.as_ref().unwrap().registry().file;
        assert_eq!(file.links.len(), 2);
        assert!(file
            .links
            .iter()
            .any(|link| link.region_id.as_deref() == Some("reg_extra")));
    });
    assert_eq!(
        fs::read(fixture.project.join(LINKS_PATH)).unwrap(),
        yaml_before
    );
    app.update(&mut *cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}
