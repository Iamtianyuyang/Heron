use super::*;

#[gpui::test]
fn canvas_two_dimensional_resize_persists_height_across_restart(cx: &mut TestAppContext) {
    let fixture = setup_project();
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

    let (bounds, project_key, revision_before, region_rect, region_handle) =
        app.read_with(&*cx, |app, _| {
            let bounds = app.canvas.bounds.get();
            let viewport = super::canvas::CanvasViewport {
                width: bounds.width.round() as u32,
                height: bounds.height.round() as u32,
            };
            let scene = app.canvas_scene(viewport);
            let region = scene.region("reg_noise").expect("region card");
            let corner = super::canvas::CanvasCorner::BottomRight.point(region.rect);
            assert!(matches!(
                scene.hit_test(corner.shifted(0.0, -app.canvas.scroll_y), app.canvas.scroll_y),
                super::canvas::CanvasHit::ResizeHandle {
                    target: super::canvas::CanvasTarget::Region { ref id },
                    corner: super::canvas::CanvasCorner::BottomRight,
                } if id == "reg_noise"
            ));
            (
                bounds,
                app.session.as_ref().unwrap().project_key().to_string(),
                app.session.as_ref().unwrap().state().registry_revision,
                region.rect,
                canvas_window_position(bounds, corner, app.canvas.scroll_y),
            )
        });

    let region_end = point(region_handle.x + px(42.0), region_handle.y + px(36.0));
    cx.simulate_mouse_down(region_handle, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(region_end, Some(MouseButton::Left), Modifiers::none());
    app.read_with(&*cx, |app, _| {
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before
        );
        assert!(app.session.as_ref().unwrap().margin_positions().is_empty());
        match app.canvas.drag.as_ref() {
            Some(super::canvas::CanvasDrag::Resize { preview_rect, .. }) => {
                assert!((preview_rect.width - (region_rect.width + 42.0)).abs() < 0.5);
                assert!((preview_rect.height - (region_rect.height + 36.0)).abs() < 0.5);
            }
            other => panic!("expected resize preview, got {other:?}"),
        }
    });
    cx.simulate_mouse_up(region_end, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    let (saved_region, region_after) = app.read_with(&*cx, |app, _| {
        let revision = app.session.as_ref().unwrap().state().registry_revision;
        assert_eq!(revision, revision_before + 1);
        assert!(app.status.message.contains("已保存布局"));
        let saved = app
            .session
            .as_ref()
            .unwrap()
            .margin_position("theory/ddpm.md", "reg_noise")
            .expect("saved region position")
            .clone();
        assert!(saved.height.is_some());
        let viewport = super::canvas::CanvasViewport {
            width: bounds.width.round() as u32,
            height: bounds.height.round() as u32,
        };
        let scene = app.canvas_scene(viewport);
        (saved, scene.region("reg_noise").unwrap().rect)
    });
    assert!((region_after.width - (region_rect.width + 42.0)).abs() < 1.0);
    assert!((region_after.height - (region_rect.height + 36.0)).abs() < 1.0);

    let note_select = app.read_with(&*cx, |app, _| {
        let bounds = app.canvas.bounds.get();
        let viewport = super::canvas::CanvasViewport {
            width: bounds.width.round() as u32,
            height: bounds.height.round() as u32,
        };
        let scene = app.canvas_scene(viewport);
        let note = scene.note("link-note:lnk_noise").expect("link note card");
        let candidates = [
            super::canvas::CanvasPoint::new(
                note.rect.x + note.rect.width * 0.5,
                note.rect.y + note.rect.height * 0.5,
            ),
            super::canvas::CanvasPoint::new(
                note.rect.x + note.rect.width - 24.0,
                note.rect.y + 26.0,
            ),
            super::canvas::CanvasPoint::new(note.rect.x + 96.0, note.rect.y + 26.0),
        ];
        let chosen = candidates
            .into_iter()
            .find(|candidate| {
                matches!(
                    scene.hit_test(
                        candidate.shifted(0.0, -app.canvas.scroll_y),
                        app.canvas.scroll_y
                    ),
                    super::canvas::CanvasHit::LinkNote { ref link_id } if link_id == "lnk_noise"
                )
            })
            .expect("a selectable note card point");
        let corner = super::canvas::CanvasCorner::BottomRight.point(note.rect);
        assert!(matches!(
            scene.hit_test(corner.shifted(0.0, -app.canvas.scroll_y), app.canvas.scroll_y),
            super::canvas::CanvasHit::ResizeHandle {
                target: super::canvas::CanvasTarget::LinkNote { ref link_id },
                corner: super::canvas::CanvasCorner::BottomRight,
            } if link_id == "lnk_noise"
        ));
        (
            canvas_window_position(bounds, chosen, app.canvas.scroll_y),
            canvas_window_position(bounds, corner, app.canvas.scroll_y),
            note.rect,
        )
    });
    cx.simulate_click(note_select.0, Modifiers::none());
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.selected_link.as_deref(), Some("lnk_noise"));
    });
    let note_end = point(note_select.1.x + px(18.0), note_select.1.y + px(40.0));
    cx.simulate_mouse_down(note_select.1, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(note_end, Some(MouseButton::Left), Modifiers::none());
    cx.simulate_mouse_up(note_end, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    let (note_saved, note_after) = app.read_with(&*cx, |app, _| {
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before + 2
        );
        let saved = app
            .session
            .as_ref()
            .unwrap()
            .margin_position("theory/ddpm.md", "link-note:lnk_noise")
            .expect("saved note position")
            .clone();
        assert!(saved.height.is_some());
        let bounds = app.canvas.bounds.get();
        let scene = app.canvas_scene(super::canvas::CanvasViewport {
            width: bounds.width.round() as u32,
            height: bounds.height.round() as u32,
        });
        (saved, scene.note("link-note:lnk_noise").unwrap().rect)
    });
    assert!((note_after.width - (note_select.2.width + 18.0)).abs() < 1.0);
    assert!((note_after.height - (note_select.2.height + 40.0)).abs() < 1.0);

    let database = heron_store::Database::open(fixture.data.join("heron.db")).unwrap();
    let stored = database.load_margin_positions(&project_key).unwrap();
    assert_eq!(stored.len(), 2);
    assert_eq!(
        stored
            .iter()
            .find(|position| position.note_key == "reg_noise")
            .unwrap()
            .height,
        saved_region.height
    );
    assert_eq!(
        stored
            .iter()
            .find(|position| position.note_key == "link-note:lnk_noise")
            .unwrap()
            .height,
        note_saved.height
    );
    drop(database);

    click(cx, "btn-undo");
    app.read_with(&*cx, |app, _| {
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before + 3
        );
        assert!(app
            .session
            .as_ref()
            .unwrap()
            .margin_position("theory/ddpm.md", "link-note:lnk_noise")
            .is_none());
        let bounds = app.canvas.bounds.get();
        let scene = app.canvas_scene(super::canvas::CanvasViewport {
            width: bounds.width.round() as u32,
            height: bounds.height.round() as u32,
        });
        let note = scene.note("link-note:lnk_noise").unwrap();
        assert!((note.rect.height - note.auto_rect.height).abs() < 0.5);
    });
    click(cx, "btn-redo");
    app.read_with(&*cx, |app, _| {
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before + 4
        );
        let bounds = app.canvas.bounds.get();
        let scene = app.canvas_scene(super::canvas::CanvasViewport {
            width: bounds.width.round() as u32,
            height: bounds.height.round() as u32,
        });
        let note = scene.note("link-note:lnk_noise").unwrap();
        assert!((note.rect.height - note_after.height).abs() < 1.0);
    });
    assert_eq!(
        fs::read(fixture.project.join(LINKS_PATH)).unwrap(),
        yaml_before
    );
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
    click(cx, "region-reg_noise");
    click(cx, "btn-canvas-mode");
    reopened.read_with(&*cx, |app, _| {
        assert_eq!(app.session.as_ref().unwrap().margin_positions().len(), 2);
        let bounds = app.canvas.bounds.get();
        let scene = app.canvas_scene(super::canvas::CanvasViewport {
            width: bounds.width.round() as u32,
            height: bounds.height.round() as u32,
        });
        let region = scene.region("reg_noise").unwrap();
        let note = scene.note("link-note:lnk_noise").unwrap();
        assert!((region.rect.width - region_after.width).abs() < 1.0);
        assert!((region.rect.height - region_after.height).abs() < 1.0);
        assert!((note.rect.width - note_after.width).abs() < 1.0);
        assert!((note.rect.height - note_after.height).abs() < 1.0);
    });
    reopened.update(&mut *cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn canvas_nested_region_resize_requires_vertical_containment(cx: &mut TestAppContext) {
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
    let (bounds, revision_before, parent_rect, child_rect, parent_handle, child_handle) = app
        .read_with(&*cx, |app, _| {
            let bounds = app.canvas.bounds.get();
            let scene = app.canvas_scene(super::canvas::CanvasViewport {
                width: bounds.width.round() as u32,
                height: bounds.height.round() as u32,
            });
            let parent = scene.region("reg_parent").unwrap().rect;
            let child = scene.region("reg_child").unwrap().rect;
            assert!(super::canvas::rect_contains_rect(parent, child));
            assert!(parent.bottom() - child.bottom() >= 20.0);
            let parent_corner = super::canvas::CanvasCorner::BottomRight.point(parent);
            let child_corner = super::canvas::CanvasCorner::BottomRight.point(child);
            (
                bounds,
                app.session.as_ref().unwrap().state().registry_revision,
                parent,
                child,
                canvas_window_position(bounds, parent_corner, app.canvas.scroll_y),
                canvas_window_position(bounds, child_corner, app.canvas.scroll_y),
            )
        });

    let child_end = point(child_handle.x, child_handle.y + px(90.0));
    cx.simulate_mouse_down(child_handle, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(child_end, Some(MouseButton::Left), Modifiers::none());
    cx.simulate_mouse_up(child_end, MouseButton::Left, Modifiers::none());
    app.read_with(&*cx, |app, _| {
        assert!(app.status.message.contains("子区域需要留在父区域内"));
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before
        );
        let scene = app.canvas_scene(super::canvas::CanvasViewport {
            width: bounds.width.round() as u32,
            height: bounds.height.round() as u32,
        });
        let child_after = scene.region("reg_child").unwrap().rect;
        assert!((child_after.y - child_rect.y).abs() < 0.5);
        assert!((child_after.height - child_rect.height).abs() < 0.5);
    });

    let parent_shrink_end = point(parent_handle.x, parent_handle.y - px(70.0));
    cx.simulate_mouse_down(parent_handle, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(
        parent_shrink_end,
        Some(MouseButton::Left),
        Modifiers::none(),
    );
    cx.simulate_mouse_up(parent_shrink_end, MouseButton::Left, Modifiers::none());
    app.read_with(&*cx, |app, _| {
        assert!(app.status.message.contains("外框需要包含所有子区域"));
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before
        );
        let scene = app.canvas_scene(super::canvas::CanvasViewport {
            width: bounds.width.round() as u32,
            height: bounds.height.round() as u32,
        });
        let parent_after = scene.region("reg_parent").unwrap().rect;
        assert!((parent_after.y - parent_rect.y).abs() < 0.5);
        assert!((parent_after.height - parent_rect.height).abs() < 0.5);
    });

    let parent_grow_end = point(parent_handle.x, parent_handle.y + px(46.0));
    cx.simulate_mouse_down(parent_handle, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(parent_grow_end, Some(MouseButton::Left), Modifiers::none());
    cx.simulate_mouse_up(parent_grow_end, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| {
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before + 1
        );
        let saved = app
            .session
            .as_ref()
            .unwrap()
            .margin_position("theory/ddpm.md", "reg_parent")
            .unwrap();
        assert!(saved.height.is_some());
        let scene = app.canvas_scene(super::canvas::CanvasViewport {
            width: bounds.width.round() as u32,
            height: bounds.height.round() as u32,
        });
        let parent_after = scene.region("reg_parent").unwrap().rect;
        let child_after = scene.region("reg_child").unwrap().rect;
        assert!((parent_after.height - (parent_rect.height + 46.0)).abs() < 1.0);
        assert!(super::canvas::rect_contains_rect(parent_after, child_after));
    });
    click(cx, "btn-undo");
    app.read_with(&*cx, |app, _| {
        let scene = app.canvas_scene(super::canvas::CanvasViewport {
            width: bounds.width.round() as u32,
            height: bounds.height.round() as u32,
        });
        let parent_after = scene.region("reg_parent").unwrap().rect;
        assert!((parent_after.height - parent_rect.height).abs() < 1.0);
    });
    click(cx, "btn-redo");
    app.update(&mut *cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}
