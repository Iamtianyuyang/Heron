use super::*;

#[gpui::test]
fn canvas_nested_region_move_moves_children_atomically_and_rejects_escape(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let mut file = legacy_contract_file();
    let mut parent = file.regions[0].clone();
    parent.id = "reg_parent".to_string();
    parent.parent_id = None;
    parent.label = "外框".to_string();
    parent.summary = "外框第一行\n第二行\n第三行\n第四行\n第五行".to_string();
    let mut child = file.regions[0].clone();
    child.id = "reg_child".to_string();
    child.parent_id = Some("reg_parent".to_string());
    child.label = "子区域".to_string();
    child.summary = String::new();
    file.regions = vec![parent, child];
    file.links[0].region_id = Some("reg_child".to_string());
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
    click(cx, "region-reg_child");
    click(cx, "btn-canvas-mode");
    app.update(&mut *cx, |app, cx| {
        let bounds = app.canvas.bounds.get();
        let viewport = super::canvas::CanvasViewport {
            width: bounds.width.round() as u32,
            height: bounds.height.round() as u32,
        };
        let scene = app.canvas_scene(viewport);
        let parent_auto = scene.region("reg_parent").unwrap().auto_rect;
        let child_auto = scene.region("reg_child").unwrap().auto_rect;
        let document_path = app.document.as_ref().unwrap().path.clone();
        let parent_rect = super::canvas::CanvasRect::new(40.0, 220.0, 520.0, parent_auto.height);
        let child_rect = super::canvas::CanvasRect::new(80.0, 250.0, 320.0, child_auto.height);
        let saved_parent = super::canvas::saved_position_from_rect(
            &document_path,
            &super::canvas::CanvasTarget::Region {
                id: "reg_parent".to_string(),
            },
            parent_rect,
            parent_auto,
            viewport,
            0,
            false,
        )
        .unwrap();
        let saved_child = super::canvas::saved_position_from_rect(
            &document_path,
            &super::canvas::CanvasTarget::Region {
                id: "reg_child".to_string(),
            },
            child_rect,
            child_auto,
            viewport,
            0,
            false,
        )
        .unwrap();
        app.session
            .as_mut()
            .unwrap()
            .upsert_canvas_layout(
                None,
                vec![
                    margin_position_from_saved(saved_parent),
                    margin_position_from_saved(saved_child),
                ],
            )
            .unwrap();
        app.sync_canvas_positions();
        cx.notify();
    });
    cx.run_until_parked();
    let (bounds, revision_before, parent_rect, child_rect, select_point, child_corner) = app
        .read_with(&*cx, |app, _| {
            let bounds = app.canvas.bounds.get();
            let viewport = super::canvas::CanvasViewport {
                width: bounds.width.round() as u32,
                height: bounds.height.round() as u32,
            };
            let scene = app.canvas_scene(viewport);
            let parent = scene.region("reg_parent").unwrap().rect;
            let child = scene.region("reg_child").unwrap();
            assert!(super::canvas::rect_contains_rect(parent, child.rect));
            let select_point =
                super::canvas::CanvasPoint::new(parent.x + 20.0, parent.bottom() - 18.0);
            assert!(matches!(
                scene.hit_test(select_point, 0.0),
                super::canvas::CanvasHit::Region { ref id } if id == "reg_parent"
            ));
            (
                bounds,
                app.session.as_ref().unwrap().state().registry_revision,
                parent,
                child.rect,
                select_point,
                super::canvas::CanvasCorner::TopLeft.point(child.rect),
            )
        });

    let corner_window = canvas_window_position(bounds, child_corner, 0.0);
    cx.simulate_mouse_down(corner_window, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(
        point(corner_window.x - px(50.0), corner_window.y),
        Some(MouseButton::Left),
        Modifiers::none(),
    );
    cx.simulate_mouse_up(
        point(corner_window.x - px(50.0), corner_window.y),
        MouseButton::Left,
        Modifiers::none(),
    );
    app.read_with(&*cx, |app, _| {
        assert!(app.status.message.contains("子区域需要留在父区域内"));
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before
        );
        let bounds = app.canvas.bounds.get();
        let scene = app.canvas_scene(super::canvas::CanvasViewport {
            width: bounds.width.round() as u32,
            height: bounds.height.round() as u32,
        });
        let child_after = scene.region("reg_child").unwrap().rect;
        assert!((child_after.x - child_rect.x).abs() < 0.01);
        assert!(super::canvas::rect_contains_rect(parent_rect, child_after));
    });

    let start = canvas_window_position(bounds, select_point, 0.0);
    let end = point(start.x + px(70.0), start.y + px(30.0));
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(end, Some(MouseButton::Left), Modifiers::none());
    app.read_with(&*cx, |app, _| match app.canvas.drag.as_ref() {
        Some(super::canvas::CanvasDrag::Move {
            preview_rect,
            followers,
            ..
        }) => {
            assert!((preview_rect.x - (parent_rect.x + 70.0)).abs() < 0.01);
            assert!((preview_rect.y - (parent_rect.y + 30.0)).abs() < 0.01);
            assert_eq!(followers.len(), 1);
            assert_eq!(followers[0].id, "reg_child");
            assert!((followers[0].preview_rect.x - (child_rect.x + 70.0)).abs() < 0.01);
            assert!((followers[0].preview_rect.y - (child_rect.y + 30.0)).abs() < 0.01);
        }
        other => panic!("expected nested region move preview, got {other:?}"),
    });
    cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
    app.read_with(&*cx, |app, _| {
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before + 1
        );
        assert!(app.status.message.contains("已保存布局"));
        let bounds = app.canvas.bounds.get();
        let scene = app.canvas_scene(super::canvas::CanvasViewport {
            width: bounds.width.round() as u32,
            height: bounds.height.round() as u32,
        });
        let parent_after = scene.region("reg_parent").unwrap().rect;
        let child_after = scene.region("reg_child").unwrap().rect;
        assert!((parent_after.x - (parent_rect.x + 70.0)).abs() < 0.5);
        assert!((parent_after.y - (parent_rect.y + 30.0)).abs() < 0.5);
        assert!((child_after.x - (child_rect.x + 70.0)).abs() < 0.5);
        assert!((child_after.y - (child_rect.y + 30.0)).abs() < 0.5);
        assert!(super::canvas::rect_contains_rect(parent_after, child_after));
    });
    assert_eq!(
        fs::read(fixture.project.join(LINKS_PATH)).unwrap(),
        yaml_before
    );
    click(cx, "btn-undo");
    app.read_with(&*cx, |app, _| {
        let bounds = app.canvas.bounds.get();
        let scene = app.canvas_scene(super::canvas::CanvasViewport {
            width: bounds.width.round() as u32,
            height: bounds.height.round() as u32,
        });
        let parent_after = scene.region("reg_parent").unwrap().rect;
        let child_after = scene.region("reg_child").unwrap().rect;
        assert!((parent_after.x - parent_rect.x).abs() < 0.5);
        assert!((child_after.x - child_rect.x).abs() < 0.5);
    });
    click(cx, "btn-redo");
    app.read_with(&*cx, |app, _| {
        let bounds = app.canvas.bounds.get();
        let scene = app.canvas_scene(super::canvas::CanvasViewport {
            width: bounds.width.round() as u32,
            height: bounds.height.round() as u32,
        });
        assert!((scene.region("reg_parent").unwrap().rect.x - (parent_rect.x + 70.0)).abs() < 0.5);
        assert!((scene.region("reg_child").unwrap().rect.x - (child_rect.x + 70.0)).abs() < 0.5);
    });
    app.update(&mut *cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });

    let (reopened, cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    reopened.read_with(&*cx, |app, _| {
        assert!(app
            .session
            .as_ref()
            .unwrap()
            .margin_position("theory/ddpm.md", "reg_parent")
            .is_some());
        assert!(app
            .session
            .as_ref()
            .unwrap()
            .margin_position("theory/ddpm.md", "reg_child")
            .is_some());
    });
    reopened.update(&mut *cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn canvas_long_note_scroll_stays_under_pointer_until_cursor_moves(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let mut file = legacy_contract_file();
    file.links[0].note = (1..=36)
        .map(|line| format!("第 {line:02} 行：长批注滚动测试内容"))
        .collect::<Vec<_>>()
        .join("\n");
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
    let edit_point = app.read_with(&*cx, |app, _| {
        let bounds = app.canvas.bounds.get();
        let scene = app.canvas_scene(super::canvas::CanvasViewport {
            width: bounds.width.round() as u32,
            height: bounds.height.round() as u32,
        });
        let note = scene.notes.first().expect("link note card");
        canvas_window_position(bounds, note.edit_button.center(), app.canvas.scroll_y)
    });
    cx.simulate_click(edit_point, Modifiers::none());
    cx.run_until_parked();
    let (before, max_scroll, note_bounds) = app.read_with(&*cx, |app, _| {
        let edit = app.canvas.note_edit.as_ref().expect("note editor open");
        assert!(edit.text.lines().count() >= 36);
        let bounds = app.canvas.note_last_bounds.expect("note element bounds");
        assert!(app.canvas.note_max_scroll > 200.0);
        assert!(app.canvas.note_scroll_y > 100.0);
        (app.canvas.note_scroll_y, app.canvas.note_max_scroll, bounds)
    });
    cx.simulate_event(gpui::ScrollEvent {
        position: point(
            note_bounds.origin.x + px(40.0),
            note_bounds.origin.y + px(30.0),
        ),
        delta: gpui::ScrollDelta::Pixels(point(px(0.0), px(120.0))),
        modifiers: Modifiers::none(),
        touch_phase: gpui::TouchPhase::Moved,
        source: gpui::ScrollSource::Pointer,
    });
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.canvas.note_max_scroll, max_scroll);
        assert!(
            app.canvas.note_scroll_y < before - 100.0,
            "user scroll was pulled back to {:.1} from {:.1}",
            app.canvas.note_scroll_y,
            before
        );
    });
    let scrolled_up = app.read_with(&*cx, |app, _| app.canvas.note_scroll_y);
    cx.simulate_input("续");
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| {
        let edit = app.canvas.note_edit.as_ref().expect("note editor open");
        assert!(edit.text.ends_with('续'));
        assert!(
            app.canvas.note_scroll_y > scrolled_up + 100.0,
            "typing did not reveal the cursor: {:.1} -> {:.1}",
            scrolled_up,
            app.canvas.note_scroll_y
        );
    });
    click(cx, "canvas-note-cancel");
    app.update(&mut *cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}
