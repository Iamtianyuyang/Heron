use super::*;

#[gpui::test]
fn canvas_rewire_cancel_escape_refuses_invalid_targets_and_receipts(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let mut file = legacy_contract_file();
    file.evidence.clear();
    let mut extra = file.regions[0].clone();
    extra.id = "reg_extra".to_string();
    extra.label = "已有目标".to_string();
    extra.summary = String::new();
    let mut free = file.regions[0].clone();
    free.id = "reg_free".to_string();
    free.label = "空闲目标".to_string();
    free.summary = String::new();
    file.regions.extend([extra, free]);
    let mut blocker = file.links[0].clone();
    blocker.id = "lnk_extra".to_string();
    blocker.region_id = Some("reg_extra".to_string());
    blocker.note = String::new();
    file.links.push(blocker);
    file.sort();
    file.schema = file.canonical_schema();
    fs::write(fixture.project.join(LINKS_PATH), links_yaml(&file).unwrap()).unwrap();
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
    let (_, _, wire_midpoint, blank) = canvas_wire_points(&app, cx, "lnk_noise");
    let original_region = canvas_region_point(&app, cx, "reg_noise");
    let occupied_region = canvas_region_point(&app, cx, "reg_extra");
    let free_region = canvas_region_point(&app, cx, "reg_free");

    cx.simulate_mouse_down(wire_midpoint, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(free_region, Some(MouseButton::Left), Modifiers::none());
    cx.simulate_keystrokes("escape");
    cx.simulate_mouse_up(free_region, MouseButton::Left, Modifiers::none());
    app.read_with(&*cx, |app, _| {
        assert!(app.canvas.drag.is_none());
        assert!(app.status.message.contains("已取消操作"));
        let session = app.session.as_ref().unwrap();
        assert_eq!(session.state().registry_revision, revision_before);
        let link = session
            .registry()
            .file
            .links
            .iter()
            .find(|link| link.id == "lnk_noise")
            .unwrap();
        assert_eq!(link.region_id.as_deref(), Some("reg_noise"));
    });

    cx.simulate_mouse_down(wire_midpoint, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(original_region, Some(MouseButton::Left), Modifiers::none());
    app.read_with(&*cx, |app, _| match app.canvas.drag.as_ref() {
        Some(super::canvas::CanvasDrag::Rewire {
            target: Some(super::canvas::CanvasWireEnd::Region(region_id)),
            rejected,
            ..
        }) => {
            assert_eq!(region_id, "reg_noise");
            assert_eq!(rejected.as_deref(), Some("current"));
        }
        other => panic!("expected current-endpoint rejection, got {other:?}"),
    });
    cx.simulate_mouse_up(original_region, MouseButton::Left, Modifiers::none());
    app.read_with(&*cx, |app, _| {
        assert!(app.status.message.contains("当前端点"));
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before
        );
    });

    cx.simulate_mouse_down(wire_midpoint, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(occupied_region, Some(MouseButton::Left), Modifiers::none());
    app.read_with(&*cx, |app, _| match app.canvas.drag.as_ref() {
        Some(super::canvas::CanvasDrag::Rewire {
            target: Some(super::canvas::CanvasWireEnd::Region(region_id)),
            rejected,
            ..
        }) => {
            assert_eq!(region_id, "reg_extra");
            assert_eq!(rejected.as_deref(), Some("duplicate"));
        }
        other => panic!("expected duplicate-target rejection, got {other:?}"),
    });
    cx.simulate_mouse_up(occupied_region, MouseButton::Left, Modifiers::none());
    app.read_with(&*cx, |app, _| {
        assert!(app.status.message.contains("目标已有关联"));
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before
        );
    });

    cx.simulate_mouse_down(wire_midpoint, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(blank, Some(MouseButton::Left), Modifiers::none());
    cx.simulate_mouse_up(blank, MouseButton::Left, Modifiers::none());
    app.read_with(&*cx, |app, _| {
        assert!(app.status.message.contains("已保留原连线"));
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before
        );
    });

    app.update_in(cx, |app, _, _| {
        let session = app.session.as_mut().unwrap();
        let mut link = session
            .registry()
            .file
            .links
            .iter()
            .find(|link| link.id == "lnk_noise")
            .cloned()
            .unwrap();
        link.note = "review".to_string();
        session.upsert_link(link).unwrap();
    });
    cx.run_until_parked();
    let revision_with_note = app.read_with(&*cx, |app, _| {
        app.session.as_ref().unwrap().state().registry_revision
    });
    let (_, _, wire_midpoint, _) = canvas_wire_points(&app, cx, "lnk_noise");
    cx.simulate_mouse_down(wire_midpoint, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(free_region, Some(MouseButton::Left), Modifiers::none());
    app.read_with(&*cx, |app, _| match app.canvas.drag.as_ref() {
        Some(super::canvas::CanvasDrag::Rewire {
            target: Some(super::canvas::CanvasWireEnd::Region(region_id)),
            rejected,
            ..
        }) => {
            assert_eq!(region_id, "reg_free");
            assert_eq!(rejected.as_deref(), Some("note"));
        }
        other => panic!("expected note rejection, got {other:?}"),
    });
    cx.simulate_mouse_up(free_region, MouseButton::Left, Modifiers::none());
    app.read_with(&*cx, |app, _| {
        assert!(app.status.message.contains("请先处理备注"));
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_with_note
        );
    });

    app.update_in(cx, |app, _, _| {
        let session = app.session.as_mut().unwrap();
        let mut link = session
            .registry()
            .file
            .links
            .iter()
            .find(|link| link.id == "lnk_noise")
            .cloned()
            .unwrap();
        link.note.clear();
        session.upsert_link(link).unwrap();
        session
            .upsert_evidence(Evidence {
                id: "ev_rewire".to_string(),
                link_id: Some("lnk_noise".to_string()),
                region_id: None,
                path: "metrics/loss.json".to_string(),
                note: "loss".to_string(),
                created_at: String::new(),
            })
            .unwrap();
    });
    cx.run_until_parked();
    let revision_with_evidence = app.read_with(&*cx, |app, _| {
        app.session.as_ref().unwrap().state().registry_revision
    });
    let (_, _, wire_midpoint, _) = canvas_wire_points(&app, cx, "lnk_noise");
    cx.simulate_mouse_down(wire_midpoint, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(free_region, Some(MouseButton::Left), Modifiers::none());
    app.read_with(&*cx, |app, _| match app.canvas.drag.as_ref() {
        Some(super::canvas::CanvasDrag::Rewire {
            target: Some(super::canvas::CanvasWireEnd::Region(region_id)),
            rejected,
            ..
        }) => {
            assert_eq!(region_id, "reg_free");
            assert_eq!(rejected.as_deref(), Some("evidence"));
        }
        other => panic!("expected evidence rejection, got {other:?}"),
    });
    cx.simulate_mouse_up(free_region, MouseButton::Left, Modifiers::none());
    app.read_with(&*cx, |app, _| {
        assert!(app.status.message.contains("请先处理证据"));
        let session = app.session.as_ref().unwrap();
        assert_eq!(session.state().registry_revision, revision_with_evidence);
        let link = session
            .registry()
            .file
            .links
            .iter()
            .find(|link| link.id == "lnk_noise")
            .unwrap();
        assert_eq!(link.region_id.as_deref(), Some("reg_noise"));
    });
    app.update(&mut *cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn canvas_rewire_rejects_stale_pdf_region(cx: &mut TestAppContext) {
    let fixture = setup_project();
    fs::create_dir_all(fixture.project.join("papers")).unwrap();
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/flash-attention/papers/flash-attention.pdf");
    fs::copy(source, fixture.project.join("papers/fixture.pdf")).unwrap();
    let mut file = legacy_contract_file();
    file.evidence.clear();
    file.regions[0].theory.path = "papers/fixture.pdf".to_string();
    file.regions[0].theory.start.text = "FlashAttention".to_string();
    file.regions[0].theory.end.text = "FlashAttention".to_string();
    file.regions[0].theory.area = None;
    file.links[0].theory.path = "papers/fixture.pdf".to_string();
    let mut stale = file.regions[0].clone();
    stale.id = "reg_stale".to_string();
    stale.label = "旧区域".to_string();
    stale.summary = String::new();
    stale.theory.area = Some(PageArea {
        page: 1,
        left: 100_000,
        top: 100_000,
        right: 400_000,
        bottom: 200_000,
        digest: "ab".repeat(32),
    });
    file.regions.push(stale);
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
    cx.run_until_parked();
    let revision_before = app.read_with(&*cx, |app, _| {
        let bounds = app.canvas.bounds.get();
        let scene = app.canvas_scene(super::canvas::CanvasViewport {
            width: bounds.width.round() as u32,
            height: bounds.height.round() as u32,
        });
        assert!(!scene.region("reg_noise").unwrap().stale);
        assert!(scene.region("reg_stale").unwrap().stale);
        app.session.as_ref().unwrap().state().registry_revision
    });
    let (_, _, wire_midpoint, _) = canvas_wire_points(&app, cx, "lnk_noise");
    let stale_region = canvas_region_point(&app, cx, "reg_stale");
    cx.simulate_mouse_down(wire_midpoint, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(stale_region, Some(MouseButton::Left), Modifiers::none());
    app.read_with(&*cx, |app, _| match app.canvas.drag.as_ref() {
        Some(super::canvas::CanvasDrag::Rewire {
            target: Some(super::canvas::CanvasWireEnd::Region(region_id)),
            rejected,
            ..
        }) => {
            assert_eq!(region_id, "reg_stale");
            assert_eq!(rejected.as_deref(), Some("stale"));
        }
        other => panic!("expected stale rewire preview, got {other:?}"),
    });
    cx.simulate_mouse_up(stale_region, MouseButton::Left, Modifiers::none());
    app.read_with(&*cx, |app, _| {
        assert!(app.status.message.contains("PDF 指纹已变化"));
        let session = app.session.as_ref().unwrap();
        assert_eq!(session.state().registry_revision, revision_before);
        let link = session
            .registry()
            .file
            .links
            .iter()
            .find(|link| link.id == "lnk_noise")
            .unwrap();
        assert_eq!(link.region_id.as_deref(), Some("reg_noise"));
    });
    assert_eq!(
        fs::read(fixture.project.join(LINKS_PATH)).unwrap(),
        yaml_before
    );
    app.update(&mut *cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}
