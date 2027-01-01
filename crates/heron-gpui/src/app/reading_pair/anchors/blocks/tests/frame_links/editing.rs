use super::*;

#[gpui::test]
fn frame_link_delete_key_disconnects_keeps_frames_undo_redo_and_reload(cx: &mut TestAppContext) {
    let (fixture, app, view) = open(cx);
    let origin = view.debug_bounds("pdf-page").unwrap().origin;
    let a = draw_box(view, &app, origin + at(110., 120.), origin + at(280., 180.));
    let b = draw_box(view, &app, origin + at(110., 280.), origin + at(280., 340.));
    let key_a = PortKey::auto(FrameKey::Region(a.clone()));
    let port_a = drawn_paper_port(view, &app, key_a);
    let center_b = app.read_with(&*view, |app, _| frame_bounds(app, &b).center());
    drag(view, &app, port_a, center_b, false);
    let (id, connected) = app.read_with(&*view, |app, _| {
        let file = &app.session.as_ref().unwrap().registry().file;
        assert_eq!(file.frame_links.len(), 1, "{}", app.status.message);
        let link = &file.frame_links[0];
        assert_eq!(app.selected_frame_link.as_deref(), Some(link.id.as_str()));
        (link.id.clone(), revision(app))
    });

    // 选中一条连线按 Delete：只断线，不删框。
    let (frames_before, regions_before) = app.read_with(&*view, |app, _| {
        (
            app.page_frames().count(),
            app.session.as_ref().unwrap().registry().file.regions.len(),
        )
    });
    view.simulate_keystrokes("delete");
    view.run_until_parked();
    let deleted = app.read_with(&*view, |app, _| {
        let file = &app.session.as_ref().unwrap().registry().file;
        assert!(file.frame_links.is_empty(), "{}", app.status.message);
        assert_eq!(
            app.page_frames().count(),
            frames_before,
            "Delete 连线不许带走框"
        );
        assert!(
            app.status.message.contains("已断开"),
            "{}",
            app.status.message
        );
        revision(app)
    });
    assert!(deleted > connected, "断线没有进历史时间线");

    click(view, "btn-undo");
    pump_visual_until(view, &app, |app| {
        app.session
            .as_ref()
            .unwrap()
            .registry()
            .file
            .frame_links
            .len()
            == 1
    });
    app.read_with(&*view, |app, _| {
        let file = &app.session.as_ref().unwrap().registry().file;
        assert_eq!(file.frame_links[0].id, id);
        assert_eq!(app.page_frames().count(), frames_before);
    });
    click(view, "btn-redo");
    pump_visual_until(view, &app, |app| {
        app.session
            .as_ref()
            .unwrap()
            .registry()
            .file
            .frame_links
            .is_empty()
    });
    let saved = app.read_with(&*view, |app, _| revision(app));

    app.update_in(view, |app, _, _| {
        app.session.take().unwrap().close().unwrap()
    });
    let (reopened, reopened_view) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    reopened_view.simulate_resize(size(px(1920.), px(1080.)));
    reopened.update_in(reopened_view, |app, _, cx| {
        app.open_document("papers/fixture.pdf", cx)
    });
    pump_visual_until(reopened_view, &reopened, |app| page_loaded(app, 0));
    reopened.read_with(reopened_view, |app, _| {
        assert_eq!(revision(app), saved);
        let file = &app.session.as_ref().unwrap().registry().file;
        assert!(file.frame_links.is_empty(), "刷新后断掉的线又回来了");
        assert_eq!(file.regions.len(), regions_before);
    });
}

#[gpui::test]
fn frame_link_drop_on_another_port_of_the_same_frame_disconnects(cx: &mut TestAppContext) {
    let (_fixture, app, view) = open(cx);
    let origin = view.debug_bounds("pdf-page").unwrap().origin;
    let a = draw_box(view, &app, origin + at(110., 120.), origin + at(280., 180.));
    let b = draw_box(view, &app, origin + at(110., 280.), origin + at(280., 340.));
    let key_a = PortKey::auto(FrameKey::Region(a.clone()));
    let port_a = drawn_paper_port(view, &app, key_a.clone());
    let center_b = app.read_with(&*view, |app, _| frame_bounds(app, &b).center());
    drag(view, &app, port_a, center_b, false);
    app.read_with(&*view, |app, _| {
        let file = &app.session.as_ref().unwrap().registry().file;
        assert_eq!(file.frame_links.len(), 1, "{}", app.status.message);
    });

    // B 的另一个端口：落点换了，动词不许换（仍是断开）。
    let frame_b = app.read_with(&*view, |app, _| frame_bounds(app, &b));
    let port = add_frame_port_at_menu(
        view,
        &app,
        &b,
        frame_b,
        point(frame_b.right() - px(6.), frame_b.center().y),
    );
    let key_b = PortKey::custom(FrameKey::Region(b.clone()), port.id.clone());
    let target = drawn_paper_port(view, &app, key_b);
    let port_a = drawn_paper_port(view, &app, key_a);
    let before = app.read_with(&*view, |app, _| revision(app));
    drag(view, &app, port_a, target, false);
    app.read_with(&*view, |app, _| {
        let file = &app.session.as_ref().unwrap().registry().file;
        assert!(
            file.frame_links.is_empty(),
            "落 B 的另一个端口又存了一条线：{}",
            app.status.message
        );
        assert!(
            app.status.message.contains("已断开"),
            "{}",
            app.status.message
        );
        assert!(revision(app) > before);
        assert_eq!(app.page_frames().count(), 2);
    });
}

#[gpui::test]
fn unselected_frame_corner_drag_resizes_region_without_creating_one(cx: &mut TestAppContext) {
    let (_fixture, app, view) = open(cx);
    let origin = view.debug_bounds("pdf-page").unwrap().origin;
    let a = draw_box(view, &app, origin + at(110., 120.), origin + at(280., 180.));
    let b = draw_box(view, &app, origin + at(110., 280.), origin + at(280., 340.));
    let (before_a, before_b, before_revision, before_frames, before_regions) =
        app.read_with(&*view, |app, _| {
            assert_eq!(app.selected_region.as_deref(), Some(b.as_str()));
            (
                frame_bounds(app, &a),
                frame_bounds(app, &b),
                revision(app),
                app.page_frames().count(),
                app.session.as_ref().unwrap().registry().file.regions.len(),
            )
        });

    // 未选中的框：悬停出现把手，拖右下角 = 改大小。
    let corner = point(before_a.right(), before_a.bottom());
    let target = corner + at(40., 30.);
    view.simulate_mouse_down(corner, MouseButton::Left, Modifiers::none());
    view.simulate_mouse_move(target, Some(MouseButton::Left), Modifiers::none());
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert!(
            app.reading_pair
                .as_ref()
                .unwrap()
                .anchors
                .adjustment
                .is_some(),
            "未选中框的角没有变成改大小：{}",
            app.status.message
        );
        assert_eq!(
            app.selected_region.as_deref(),
            Some(b.as_str()),
            "拖角不许改当前选中项"
        );
    });
    view.simulate_mouse_up(target, MouseButton::Left, Modifiers::none());
    pump_visual_until(view, &app, move |app| {
        revision(app) > before_revision
            && app
                .reading_pair
                .as_ref()
                .unwrap()
                .anchors
                .adjustment
                .is_none()
    });
    let (after_a, after_b, resized) = app.read_with(&*view, |app, _| {
        assert_eq!(
            app.page_frames().count(),
            before_frames,
            "改大小不许新建 region"
        );
        assert_eq!(
            app.session.as_ref().unwrap().registry().file.regions.len(),
            before_regions
        );
        (frame_bounds(app, &a), frame_bounds(app, &b), revision(app))
    });
    assert!((after_a.size.width - before_a.size.width - px(40.)).abs() <= px(2.));
    assert!((after_a.size.height - before_a.size.height - px(30.)).abs() <= px(2.));
    assert!((after_a.left() - before_a.left()).abs() <= px(1.));
    assert!((after_a.top() - before_a.top()).abs() <= px(1.));
    assert!((after_b.left() - before_b.left()).abs() <= px(1.));
    assert!((after_b.size.width - before_b.size.width).abs() <= px(1.));

    click(view, "btn-undo");
    pump_visual_until(view, &app, move |app| {
        revision(app) > resized
            && app
                .reading_pair
                .as_ref()
                .unwrap()
                .anchors
                .adjustment
                .is_none()
    });
    app.read_with(&*view, |app, _| {
        let restored = frame_bounds(app, &a);
        assert!((restored.size.width - before_a.size.width).abs() <= px(2.));
        assert!((restored.size.height - before_a.size.height).abs() <= px(2.));
        assert_eq!(app.page_frames().count(), before_frames);
    });
}

#[gpui::test]
fn frame_link_color_card_undo_and_reopen_persist_color_only(cx: &mut TestAppContext) {
    use super::super::overlay::frame_wire_color;
    assert_eq!(frame_wire_color(None), crate::app::design::tokens::MUTED);
    assert_eq!(crate::app::design::tokens::MUTED, 0x60635F);
    assert_eq!(frame_wire_color(Some(2)), 0x7C3AED);

    let (fixture, app, view) = open(cx);
    let origin = view.debug_bounds("pdf-page").unwrap().origin;
    let a = draw_box(view, &app, origin + at(110., 120.), origin + at(280., 180.));
    let b = draw_box(view, &app, origin + at(110., 280.), origin + at(280., 340.));
    let key_a = PortKey::auto(FrameKey::Region(a.clone()));
    let port_a = drawn_paper_port(view, &app, key_a);
    let center_b = app.read_with(&*view, |app, _| frame_bounds(app, &b).center());
    drag(view, &app, port_a, center_b, false);
    let (id, regions_before) = app.read_with(&*view, |app, _| {
        let file = &app.session.as_ref().unwrap().registry().file;
        assert_eq!(file.frame_links.len(), 1);
        (
            file.frame_links[0].id.clone(),
            file.regions
                .iter()
                .map(|r| (r.id.clone(), r.theory.area.clone()))
                .collect::<Vec<_>>(),
        )
    });
    assert_eq!(
        app.read_with(&*view, |app, _| app.frame_link_color(&id)),
        None
    );

    let wire_point = painted_point(&app, view, &id);
    right_click(view, wire_point);
    assert!(
        view.debug_bounds("desk-inline-actions").is_some(),
        "选中框间线应打开动作卡"
    );
    assert!(view.debug_bounds("desk-frame-colors").is_some());
    assert!(view.debug_bounds("desk-frame-color-default").is_some());
    const CHIPS: [&str; 8] = [
        "desk-frame-color-0",
        "desk-frame-color-1",
        "desk-frame-color-2",
        "desk-frame-color-3",
        "desk-frame-color-4",
        "desk-frame-color-5",
        "desk-frame-color-6",
        "desk-frame-color-7",
    ];
    for selector in CHIPS {
        assert!(view.debug_bounds(selector).is_some(), "缺少色点 {selector}");
    }

    // 第 4 个色点 = 默认后面的第 3 档 = tone 2 = 紫 0x7C3AED。
    click(view, "desk-frame-color-2");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.frame_link_color(&id), Some(2));
        assert_eq!(app.selected_frame_link.as_deref(), Some(id.as_str()));
    });
    assert!(
        view.debug_bounds("desk-inline-actions").is_some(),
        "点色点后卡片不应关闭"
    );
    app.read_with(&*view, |app, _| {
        let regions: Vec<_> = app
            .session
            .as_ref()
            .unwrap()
            .registry()
            .file
            .regions
            .iter()
            .map(|r| (r.id.clone(), r.theory.area.clone()))
            .collect();
        assert_eq!(regions, regions_before, "改线色不能新建或移动 region");
    });

    // Ctrl+Z 一步回灰（默认）。
    click(view, "btn-undo");
    view.run_until_parked();
    assert_eq!(
        app.read_with(&*view, |app, _| app.frame_link_color(&id)),
        None
    );

    // 重新打开卡片，8 档 + 默认逐一点一遍，最后停在紫档用于重开验证。
    let wire_point = painted_point(&app, view, &id);
    right_click(view, wire_point);
    for (tone, selector) in CHIPS.iter().enumerate() {
        let tone = tone as u8;
        click(view, selector);
        assert_eq!(
            app.read_with(&*view, |app, _| app.frame_link_color(&id)),
            Some(tone)
        );
        assert!(view.debug_bounds("desk-inline-actions").is_some());
    }
    click(view, "desk-frame-color-2");
    assert_eq!(
        app.read_with(&*view, |app, _| app.frame_link_color(&id)),
        Some(2)
    );

    // 不撤销直接关项目重开 → 仍是紫。
    app.update_in(view, |app, _, _| {
        app.session.take().unwrap().close().unwrap()
    });
    let (reopened, reopened_view) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    reopened_view.simulate_resize(size(px(1920.), px(1080.)));
    reopened.update_in(reopened_view, |app, _, cx| {
        app.open_document("papers/fixture.pdf", cx)
    });
    pump_visual_until(reopened_view, &reopened, |app| page_loaded(app, 0));
    reopened.read_with(reopened_view, |app, _| {
        assert_eq!(app.frame_link_color(&id), Some(2), "重开后线色没保住");
        let file = &app.session.as_ref().unwrap().registry().file;
        let regions: Vec<_> = file
            .regions
            .iter()
            .map(|r| (r.id.clone(), r.theory.area.clone()))
            .collect();
        assert_eq!(regions, regions_before);
    });
}
