use super::*;

#[gpui::test]
fn canvas_wire_creation_rejects_stale_pdf_region(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(true);
    let yaml_before = fs::read(fixture.project.join(LINKS_PATH)).unwrap();
    let (app, cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    app.update_in(cx, |app, _, cx| {
        app.open_document("papers/fixture.pdf", cx);
    });
    pump_visual_until(cx, &app, |app| {
        app.document
            .as_ref()
            .and_then(|document| document.pdf.as_ref())
            .is_some_and(|pdf| {
                !pdf.pages.is_empty() && app.document.as_ref().unwrap().pdf_digest.is_some()
            })
    });
    click(cx, "btn-canvas-mode");
    let (from, code_port, revision_before) = app.read_with(&*cx, |app, _| {
        let bounds = app.canvas.bounds.get();
        let scene = app.canvas_scene(super::canvas::CanvasViewport {
            width: bounds.width.round() as u32,
            height: bounds.height.round() as u32,
        });
        let region = scene.region("reg_noise").expect("stale region");
        let code = scene.code_cards.first().expect("code card");
        assert!(region.stale);
        let to_window = |content: super::canvas::CanvasPoint| {
            canvas_window_position(bounds, content, app.canvas.scroll_y)
        };
        (
            to_window(region.output_port),
            to_window(code.input_port),
            app.session.as_ref().unwrap().state().registry_revision,
        )
    });
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    app.read_with(&*cx, |app, _| {
        assert!(app.canvas.drag.is_none());
        assert!(app.status.message.contains("PDF 指纹已变化"));
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before
        );
        assert_eq!(app.session.as_ref().unwrap().registry().file.links.len(), 1);
    });
    cx.simulate_mouse_down(code_port, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(from, Some(MouseButton::Left), Modifiers::none());
    app.read_with(&*cx, |app, _| match app.canvas.drag.as_ref() {
        Some(super::canvas::CanvasDrag::Wire {
            origin: super::canvas::CanvasWireEnd::Code(_),
            target: Some(super::canvas::CanvasWireEnd::Region(region_id)),
            rejected,
            ..
        }) => {
            assert_eq!(region_id, "reg_noise");
            assert_eq!(rejected.as_deref(), Some("stale"));
        }
        other => panic!("expected stale reverse wire preview, got {other:?}"),
    });
    cx.simulate_mouse_up(from, MouseButton::Left, Modifiers::none());
    app.read_with(&*cx, |app, _| {
        assert!(app.canvas.drag.is_none());
        assert!(app.status.message.contains("不能连接到旧框"));
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before
        );
        assert_eq!(app.session.as_ref().unwrap().registry().file.links.len(), 1);
    });
    assert_eq!(
        fs::read(fixture.project.join(LINKS_PATH)).unwrap(),
        yaml_before
    );
    app.update(&mut *cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn canvas_rewire_region_and_code_endpoints_preserve_identity_and_undo_atomically(
    cx: &mut TestAppContext,
) {
    let fixture = setup_project();
    let mut file = legacy_contract_file();
    file.evidence.clear();
    let mut extra = file.regions[0].clone();
    extra.id = "reg_extra".to_string();
    extra.label = "新区域".to_string();
    extra.summary = String::new();
    file.regions.push(extra);
    let original_code = file.links[0].code.clone();
    let mut other_code = original_code.clone();
    other_code.start = 11;
    other_code.end = 11;
    other_code.snippet = "other(x,t)".to_string();
    other_code.hash = "sha256:2222".to_string();
    file.code_blocks.push(CodeBlock {
        id: "blk_other".to_string(),
        color: 3,
        code: other_code.clone(),
    });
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
    cx.run_until_parked();
    let revision_before = app.read_with(&*cx, |app, _| {
        app.session.as_ref().unwrap().state().registry_revision
    });

    let (_, _, wire_midpoint, _) = canvas_wire_points(&app, cx, "lnk_noise");
    let target_region = canvas_region_point(&app, cx, "reg_extra");
    cx.simulate_mouse_down(wire_midpoint, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(target_region, Some(MouseButton::Left), Modifiers::none());
    app.read_with(&*cx, |app, _| match app.canvas.drag.as_ref() {
        Some(super::canvas::CanvasDrag::Rewire {
            endpoint: super::canvas::CanvasWireEnd::Region(_),
            target: Some(super::canvas::CanvasWireEnd::Region(region_id)),
            rejected,
            ..
        }) => {
            assert_eq!(region_id, "reg_extra");
            assert!(rejected.is_none());
        }
        other => panic!("expected region rewire preview, got {other:?}"),
    });
    cx.simulate_mouse_up(target_region, MouseButton::Left, Modifiers::none());
    app.read_with(&*cx, |app, _| {
        let session = app.session.as_ref().unwrap();
        assert_eq!(session.state().registry_revision, revision_before + 1);
        let link = session
            .registry()
            .file
            .links
            .iter()
            .find(|link| link.id == "lnk_noise")
            .unwrap();
        assert_eq!(link.region_id.as_deref(), Some("reg_extra"));
        assert_eq!(link.code, original_code);
        assert_eq!(app.selected_link.as_deref(), Some("lnk_noise"));
        assert_eq!(app.selected_region.as_deref(), Some("reg_extra"));
        assert!(app.status.message.contains("已改接连线"));
    });
    assert_eq!(
        fs::read(fixture.project.join(LINKS_PATH)).unwrap(),
        yaml_before
    );

    click(cx, "btn-undo");
    app.read_with(&*cx, |app, _| {
        let session = app.session.as_ref().unwrap();
        assert_eq!(session.state().registry_revision, revision_before + 2);
        let link = session
            .registry()
            .file
            .links
            .iter()
            .find(|link| link.id == "lnk_noise")
            .unwrap();
        assert_eq!(link.region_id.as_deref(), Some("reg_noise"));
    });
    click(cx, "btn-redo");
    app.read_with(&*cx, |app, _| {
        let session = app.session.as_ref().unwrap();
        assert_eq!(session.state().registry_revision, revision_before + 3);
        let link = session
            .registry()
            .file
            .links
            .iter()
            .find(|link| link.id == "lnk_noise")
            .unwrap();
        assert_eq!(link.region_id.as_deref(), Some("reg_extra"));
    });

    let (_, _, wire_midpoint, _) = canvas_wire_points(&app, cx, "lnk_noise");
    let other_code_key = super::canvas::code_key(&other_code);
    let target_code = canvas_code_point(&app, cx, &other_code_key);
    cx.simulate_mouse_down(wire_midpoint, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(target_code, Some(MouseButton::Left), Modifiers::none());
    app.read_with(&*cx, |app, _| match app.canvas.drag.as_ref() {
        Some(super::canvas::CanvasDrag::Rewire {
            endpoint: super::canvas::CanvasWireEnd::Code(_),
            target: Some(super::canvas::CanvasWireEnd::Code(code_key)),
            rejected,
            ..
        }) => {
            assert_eq!(code_key, &other_code_key);
            assert!(rejected.is_none());
        }
        other => panic!("expected code rewire preview, got {other:?}"),
    });
    cx.simulate_mouse_up(target_code, MouseButton::Left, Modifiers::none());
    app.read_with(&*cx, |app, _| {
        let session = app.session.as_ref().unwrap();
        assert_eq!(session.state().registry_revision, revision_before + 4);
        let file = &session.registry().file;
        let link = file
            .links
            .iter()
            .find(|link| link.id == "lnk_noise")
            .unwrap();
        assert_eq!(link.region_id.as_deref(), Some("reg_extra"));
        assert_eq!(link.code, other_code);
        assert_eq!(file.links.len(), 1);
        let detached = file
            .code_blocks
            .iter()
            .find(|block| block.code == original_code && block.id != "blk_other")
            .expect("detached original code block");
        assert!(detached.id.starts_with("code_gpui_"));
        assert_eq!(file.code_blocks.len(), 2);
        assert!(app.status.message.contains("原代码块已保留"));
    });
    assert_eq!(
        fs::read(fixture.project.join(LINKS_PATH)).unwrap(),
        yaml_before
    );

    click(cx, "btn-undo");
    app.read_with(&*cx, |app, _| {
        let session = app.session.as_ref().unwrap();
        assert_eq!(session.state().registry_revision, revision_before + 5);
        let file = &session.registry().file;
        let link = file
            .links
            .iter()
            .find(|link| link.id == "lnk_noise")
            .unwrap();
        assert_eq!(link.code, original_code);
        assert_eq!(link.region_id.as_deref(), Some("reg_extra"));
        assert_eq!(file.code_blocks.len(), 1);
        assert_eq!(file.code_blocks[0].id, "blk_other");
    });
    app.update(&mut *cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn canvas_menu_rewire_cancel_and_disconnect_actions(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let mut file = legacy_contract_file();
    file.evidence.clear();
    let mut extra = file.regions[0].clone();
    extra.id = "reg_extra".to_string();
    extra.label = "新区域".to_string();
    extra.summary = String::new();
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
    click(cx, "link-lnk_noise");
    click(cx, "btn-canvas-mode");
    cx.run_until_parked();
    let revision_before = app.read_with(&*cx, |app, _| {
        assert_eq!(app.selected_link.as_deref(), Some("lnk_noise"));
        app.session.as_ref().unwrap().state().registry_revision
    });

    cx.simulate_keystrokes("shift-f10");
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| {
        assert!(matches!(
            app.canvas.menu.as_ref().map(|menu| &menu.subject),
            Some(super::canvas::CanvasMenuSubject::Link { link_id }) if link_id == "lnk_noise"
        ));
    });
    click(cx, "canvas-menu-rewire");
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.canvas.pending_rewire.as_deref(), Some("lnk_noise"));
        assert!(app.canvas.menu.is_none());
        assert!(app.status.message.contains("改接"));
    });
    cx.simulate_keystrokes("escape");
    app.read_with(&*cx, |app, _| {
        assert!(app.canvas.pending_rewire.is_none());
        assert!(app.status.message.contains("已取消改接"));
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before
        );
    });

    cx.simulate_keystrokes("shift-f10");
    cx.run_until_parked();
    click(cx, "canvas-menu-rewire");
    let target_region = canvas_region_point(&app, cx, "reg_extra");
    cx.simulate_click(target_region, Modifiers::none());
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| {
        assert!(app.canvas.pending_rewire.is_none());
        let session = app.session.as_ref().unwrap();
        assert_eq!(session.state().registry_revision, revision_before + 1);
        let link = session
            .registry()
            .file
            .links
            .iter()
            .find(|link| link.id == "lnk_noise")
            .unwrap();
        assert_eq!(link.region_id.as_deref(), Some("reg_extra"));
        assert_eq!(app.selected_link.as_deref(), Some("lnk_noise"));
        assert!(app.status.message.contains("已改接连线"));
    });
    assert_eq!(
        fs::read(fixture.project.join(LINKS_PATH)).unwrap(),
        yaml_before
    );

    cx.simulate_keystrokes("shift-f10");
    cx.run_until_parked();
    click(cx, "canvas-menu-disconnect");
    app.read_with(&*cx, |app, _| {
        assert!(app.selected_link.is_none());
        let session = app.session.as_ref().unwrap();
        assert!(session.registry().file.links.is_empty());
        assert_eq!(session.state().registry_revision, revision_before + 2);
        assert!(app.status.message.contains("已断开关联"));
    });
    click(cx, "btn-undo");
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.session.as_ref().unwrap().registry().file.links.len(), 1);
        assert_eq!(app.selected_link.as_deref(), Some("lnk_noise"));
        assert_eq!(app.selected_region.as_deref(), Some("reg_extra"));
    });
    app.update(&mut *cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}
