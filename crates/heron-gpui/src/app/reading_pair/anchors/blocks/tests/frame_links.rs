use super::*;

fn open(
    cx: &mut TestAppContext,
) -> (
    crate::app::tests::Fixture,
    Entity<HeronApp>,
    &mut VisualTestContext,
) {
    let fixture = setup_pdf_project(false);
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    app.update_in(view, |app, _, cx| {
        app.open_document("papers/fixture.pdf", cx)
    });
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    click(view, "desk-edit-source");
    (fixture, app, view)
}

fn right_click(view: &mut VisualTestContext, position: Point<Pixels>) {
    view.simulate_mouse_down(position, MouseButton::Right, Modifiers::none());
    view.simulate_mouse_up(position, MouseButton::Right, Modifiers::none());
    view.run_until_parked();
}

fn painted_point(app: &Entity<HeronApp>, view: &mut VisualTestContext, id: &str) -> Point<Pixels> {
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        let anchors = &app.reading_pair.as_ref().unwrap().anchors;
        let routes = anchors.blocks.painted_routes.borrow();
        let route = routes
            .get(id)
            .unwrap_or_else(|| panic!("wire was not painted: {id}"));
        [64, 56, 72, 48, 80, 40, 84, 36, 88, 32, 92, 28]
            .into_iter()
            .find_map(|step| route.at(step as f32 / 100.))
            .unwrap_or_else(|| panic!("wire has no visible interior sample: {id}"))
    })
}

fn frame_bounds(app: &HeronApp, id: &str) -> Bounds<Pixels> {
    let layout = app
        .reading_pair
        .as_ref()
        .unwrap()
        .anchors
        .layout
        .get()
        .unwrap();
    let area = app
        .page_frames()
        .find(|(_, region, _)| *region == id)
        .map(|(area, _, _)| area)
        .unwrap_or_else(|| panic!("missing frame {id}"));
    layout.area(area)
}

fn draw_box(
    view: &mut VisualTestContext,
    app: &Entity<HeronApp>,
    start: Point<Pixels>,
    end: Point<Pixels>,
) -> String {
    view.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    view.simulate_mouse_move(end, Some(MouseButton::Left), Modifiers::none());
    view.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    click(view, "desk-paper-block");
    wait_saved(view, app);
    app.read_with(&*view, |app, _| app.selected_region.clone().unwrap())
}

fn region_parent(app: &Entity<HeronApp>, view: &VisualTestContext, id: &str) -> Option<String> {
    app.read_with(view, |app, _| {
        app.session
            .as_ref()
            .unwrap()
            .registry()
            .file
            .regions
            .iter()
            .find(|region| region.id == id)
            .unwrap()
            .parent_id
            .clone()
    })
}

#[gpui::test]
fn nested_frames_create_three_levels_move_family_undo_redo(cx: &mut TestAppContext) {
    let (_fixture, app, view) = open(cx);
    let origin = view.debug_bounds("pdf-page").unwrap().origin;
    let outer = draw_box(view, &app, origin + at(110., 120.), origin + at(280., 180.));
    let outer_bounds = app.read_with(&*view, |app, _| frame_bounds(app, &outer));
    let child_start = outer_bounds.origin + at(30., 15.);
    let child_end = outer_bounds.origin + at(105., 45.);
    // 无模式：框内新建子框由 Shift 拖动进入（S1 动词「画子框」）。
    view.simulate_mouse_down(
        child_start,
        MouseButton::Left,
        Modifiers {
            shift: true,
            ..Modifiers::none()
        },
    );
    view.simulate_mouse_move(
        child_end,
        Some(MouseButton::Left),
        Modifiers {
            shift: true,
            ..Modifiers::none()
        },
    );
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert!(
            app.status.message.contains("新建子框"),
            "{}",
            app.status.message
        );
        assert!(app.reading_pair.as_ref().unwrap().anchors.draft.is_some());
    });
    view.simulate_mouse_up(
        child_end,
        MouseButton::Left,
        Modifiers {
            shift: true,
            ..Modifiers::none()
        },
    );
    view.run_until_parked();
    click(view, "desk-paper-block");
    wait_saved(view, &app);
    let child = app.read_with(&*view, |app, _| app.selected_region.clone().unwrap());
    assert_ne!(child, outer);
    assert_eq!(
        region_parent(&app, view, &child).as_deref(),
        Some(outer.as_str())
    );
    let child_bounds = app.read_with(&*view, |app, _| frame_bounds(app, &child));
    let center = child_bounds.center();
    let grand_start = center - at(14., 6.);
    let grand_end = center + at(14., 6.);
    view.simulate_mouse_down(
        grand_start,
        MouseButton::Left,
        Modifiers {
            shift: true,
            ..Modifiers::none()
        },
    );
    view.simulate_mouse_move(
        grand_end,
        Some(MouseButton::Left),
        Modifiers {
            shift: true,
            ..Modifiers::none()
        },
    );
    view.simulate_mouse_up(
        grand_end,
        MouseButton::Left,
        Modifiers {
            shift: true,
            ..Modifiers::none()
        },
    );
    view.run_until_parked();
    click(view, "desk-paper-block");
    wait_saved(view, &app);
    let leaf = app.read_with(&*view, |app, _| app.selected_region.clone().unwrap());
    assert_ne!(leaf, child);
    assert_eq!(
        region_parent(&app, view, &leaf).as_deref(),
        Some(child.as_str())
    );
    app.read_with(&*view, |app, _| {
        assert_eq!(app.page_frames().count(), 3);
        app.session
            .as_ref()
            .unwrap()
            .registry()
            .file
            .validate()
            .unwrap();
    });

    click(view, "btn-undo");
    pump_visual_until(view, &app, |app| {
        app.session.as_ref().unwrap().registry().file.regions.len() == 3
    });
    click(view, "btn-redo");
    pump_visual_until(view, &app, |app| {
        app.session.as_ref().unwrap().registry().file.regions.len() == 4
    });
    assert_eq!(
        region_parent(&app, view, &leaf).as_deref(),
        Some(child.as_str())
    );

    let before = app.read_with(&*view, |app, _| {
        [
            frame_bounds(app, &outer),
            frame_bounds(app, &child),
            frame_bounds(app, &leaf),
        ]
    });
    let revision_before = app.read_with(&*view, |app, _| revision(app));
    let start = point(before[0].left() + px(15.), before[0].center().y);
    let end = start + at(12., 8.);
    // 无模式：压框体直接拖 = 移动整框（连同子框），不需要修饰键。
    let plain = Modifiers::none();
    view.simulate_mouse_down(start, MouseButton::Left, plain);
    view.simulate_mouse_move(end, Some(MouseButton::Left), plain);
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        let anchors = &app.reading_pair.as_ref().unwrap().anchors;
        assert!(anchors.adjustment.is_some(), "{}", app.status.message);
        assert!(anchors.draft.is_none(), "plain child draft was created");
    });
    view.simulate_mouse_up(end, MouseButton::Left, plain);
    pump_visual_until(view, &app, move |app| {
        revision(app) > revision_before
            && app
                .reading_pair
                .as_ref()
                .unwrap()
                .anchors
                .adjustment
                .is_none()
    });
    let (after, revision_after_move) = app.read_with(&*view, |app, _| {
        (
            [
                frame_bounds(app, &outer),
                frame_bounds(app, &child),
                frame_bounds(app, &leaf),
            ],
            revision(app),
        )
    });
    for (before, after) in before.iter().zip(after.iter()) {
        let dx = after.origin.x - before.origin.x;
        let dy = after.origin.y - before.origin.y;
        assert!((dx - px(12.)).abs() <= px(1.5), "{dx:?}");
        assert!((dy - px(8.)).abs() <= px(1.5), "{dy:?}");
        assert!((after.size.width - before.size.width).abs() <= px(0.05));
        assert!((after.size.height - before.size.height).abs() <= px(0.05));
    }
    assert_eq!(
        region_parent(&app, view, &child).as_deref(),
        Some(outer.as_str())
    );
    assert_eq!(
        region_parent(&app, view, &leaf).as_deref(),
        Some(child.as_str())
    );

    click(view, "btn-undo");
    pump_visual_until(view, &app, move |app| {
        revision(app) > revision_after_move
            && app
                .reading_pair
                .as_ref()
                .unwrap()
                .anchors
                .adjustment
                .is_none()
    });
    let restored = app.read_with(&*view, |app, _| {
        [
            frame_bounds(app, &outer),
            frame_bounds(app, &child),
            frame_bounds(app, &leaf),
        ]
    });
    for (before, restored) in before.iter().zip(restored.iter()) {
        assert!((restored.left() - before.left()).abs() <= px(1.));
        assert!((restored.top() - before.top()).abs() <= px(1.));
    }
}

#[gpui::test]
fn frame_links_connect_select_rewire_disconnect_and_escape(cx: &mut TestAppContext) {
    let (_fixture, app, view) = open(cx);
    let origin = view.debug_bounds("pdf-page").unwrap().origin;
    let a = draw_box(view, &app, origin + at(110., 120.), origin + at(280., 180.));
    let b = draw_box(view, &app, origin + at(110., 280.), origin + at(280., 340.));
    let c = draw_box(view, &app, origin + at(110., 440.), origin + at(280., 500.));
    let key_a = PortKey::auto(FrameKey::Region(a.clone()));
    let port_a = drawn_paper_port(view, &app, key_a.clone());
    let center_b = app.read_with(&*view, |app, _| frame_bounds(app, &b).center());
    drag(view, &app, port_a, center_b, false);
    let (id, revision_before) = app.read_with(&*view, |app, _| {
        let file = &app.session.as_ref().unwrap().registry().file;
        assert_eq!(file.frame_links.len(), 1, "{}", app.status.message);
        let link = &file.frame_links[0];
        assert_eq!(link.from_region_id, a);
        assert_eq!(link.to_region_id, b);
        assert_eq!(app.selected_frame_link.as_deref(), Some(link.id.as_str()));
        assert!(
            app.status.message.contains("已连接框"),
            "{}",
            app.status.message
        );
        (link.id.clone(), revision(app))
    });

    let point = painted_point(&app, view, &id);
    right_click(view, point);
    assert!(view.debug_bounds("desk-frame-rewire-from").is_some());
    assert!(view.debug_bounds("desk-frame-rewire-to").is_some());
    assert!(view.debug_bounds("desk-frame-disconnect").is_some());
    view.simulate_keystrokes("escape");
    view.run_until_parked();
    assert!(view.debug_bounds("desk-inline-actions").is_none());

    right_click(view, point);
    click(view, "desk-frame-rewire-to");
    app.read_with(&*view, |app, _| {
        assert!(app
            .reading_pair
            .as_ref()
            .unwrap()
            .anchors
            .blocks
            .operation
            .is_some());
    });
    view.simulate_keystrokes("escape");
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert!(app
            .reading_pair
            .as_ref()
            .unwrap()
            .anchors
            .blocks
            .operation
            .is_none());
        assert_eq!(revision(app), revision_before);
        let link = &app.session.as_ref().unwrap().registry().file.frame_links[0];
        assert_eq!(link.to_region_id, b);
    });

    right_click(view, point);
    click(view, "desk-frame-rewire-to");
    let center_c = app.read_with(&*view, |app, _| frame_bounds(app, &c).center());
    view.simulate_mouse_down(center_c, MouseButton::Left, Modifiers::none());
    view.simulate_mouse_up(center_c, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    wait_saved(view, &app);
    app.read_with(&*view, |app, _| {
        assert_eq!(revision(app), revision_before + 1, "{}", app.status.message);
        let link = &app.session.as_ref().unwrap().registry().file.frame_links[0];
        assert_eq!(link.id, id);
        assert_eq!(link.from_region_id, a);
        assert_eq!(link.to_region_id, c);
        assert!(
            app.status.message.contains("已改接"),
            "{}",
            app.status.message
        );
        assert_eq!(app.selected_frame_link.as_deref(), Some(id.as_str()));
    });
    click(view, "btn-undo");
    pump_visual_until(view, &app, |app| {
        app.session.as_ref().unwrap().registry().file.frame_links[0].to_region_id == b
    });
    click(view, "btn-redo");
    pump_visual_until(view, &app, |app| {
        app.session.as_ref().unwrap().registry().file.frame_links[0].to_region_id == c
    });

    let center_c = app.read_with(&*view, |app, _| frame_bounds(app, &c).center());
    let port_a = drawn_paper_port(view, &app, key_a.clone());
    drag(view, &app, port_a, center_c, false);
    let after_disconnect = app.read_with(&*view, |app, _| {
        assert!(app
            .session
            .as_ref()
            .unwrap()
            .registry()
            .file
            .frame_links
            .is_empty());
        assert!(
            app.status.message.contains("已断开"),
            "{}",
            app.status.message
        );
        assert!(app.selected_frame_link.is_none());
        revision(app)
    });
    let port_a = drawn_paper_port(view, &app, key_a.clone());
    drag(view, &app, port_a, center_c, false);
    let (second, revision_after) = app.read_with(&*view, |app, _| {
        let file = &app.session.as_ref().unwrap().registry().file;
        assert_eq!(file.frame_links.len(), 1, "{}", app.status.message);
        let link = &file.frame_links[0];
        assert_eq!(link.from_region_id, a);
        assert_eq!(link.to_region_id, c);
        assert_ne!(link.id, id);
        assert!(revision(app) > after_disconnect);
        (link.id.clone(), revision(app))
    });
    assert_eq!(revision_after, after_disconnect + 1);
    click(view, "btn-undo");
    pump_visual_until(view, &app, |app| {
        app.session
            .as_ref()
            .unwrap()
            .registry()
            .file
            .frame_links
            .is_empty()
    });
    click(view, "btn-redo");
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
    let point = painted_point(&app, view, &second);
    right_click(view, point);
    click(view, "desk-frame-disconnect");
    wait_saved(view, &app);
    let disconnected = app.read_with(&*view, |app, _| {
        assert!(app
            .session
            .as_ref()
            .unwrap()
            .registry()
            .file
            .frame_links
            .is_empty());
        revision(app)
    });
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
    let port_a = drawn_paper_port(view, &app, key_a.clone());
    let before_cancel = app.read_with(&*view, |app, _| revision(app));
    drag(view, &app, port_a, center_c, true);
    app.read_with(&*view, |app, _| {
        assert_eq!(revision(app), before_cancel);
        assert_eq!(
            app.session
                .as_ref()
                .unwrap()
                .registry()
                .file
                .frame_links
                .len(),
            1
        );
    });
    assert!(disconnected > after_disconnect);
}

#[gpui::test]
fn side_by_side_frames_to_one_code_line_keep_separate_gutter_lanes(cx: &mut TestAppContext) {
    let (_fixture, app, view) = open(cx);
    let origin = view.debug_bounds("pdf-page").unwrap().origin;
    let left = draw_box(view, &app, origin + at(30., 140.), origin + at(130., 200.));
    let right = draw_box(view, &app, origin + at(150., 140.), origin + at(250., 200.));
    app.update_in(view, |app, _, cx| app.jump_to_source_line(3, cx));
    view.run_until_parked();
    click(view, "desk-code-block");
    wait_saved(view, &app);
    let code = app.read_with(&*view, |app, _| app.selected_code_id().unwrap().to_owned());
    for region in [&left, &right] {
        app.update_in(view, |app, _, cx| app.connect_blocks(region, &code, cx));
        wait_saved(view, &app);
    }
    let (ids, frames) = app.read_with(&*view, |app, _| {
        let links: Vec<String> = app
            .page_links()
            .map(|(_, link, _)| link.id.clone())
            .collect();
        assert_eq!(links.len(), 2, "{}", app.status.message);
        (
            links,
            [
                frame_bounds(app, &left).inset(px(1.5)),
                frame_bounds(app, &right).inset(px(1.5)),
            ],
        )
    });
    let sample = |app: &Entity<HeronApp>, view: &VisualTestContext, id: &str| {
        app.read_with(view, |app, _| {
            let anchors = &app.reading_pair.as_ref().unwrap().anchors;
            let routes = anchors.blocks.painted_routes.borrow();
            let route = routes.get(id).unwrap_or_else(|| panic!("unpainted {id}"));
            let points: Vec<Point<Pixels>> = (0..=400)
                .filter_map(|step| route.at(step as f32 / 400.))
                .collect();
            (points, route.at(1.).unwrap())
        })
    };
    let lane_gap = |a: &[Point<Pixels>], b: &[Point<Pixels>], target: Point<Pixels>| {
        let in_lane = |points: &[Point<Pixels>]| -> Vec<Point<Pixels>> {
            points
                .iter()
                .copied()
                .filter(|point| point.x >= target.x - px(22.) && point.x <= target.x - px(12.))
                .collect()
        };
        let left = in_lane(a);
        let right = in_lane(b);
        assert!(!left.is_empty() && !right.is_empty());
        left.iter()
            .flat_map(|left| right.iter().map(move |right| (left.y - right.y).abs()))
            .fold(px(0.), |best, gap| best.max(gap))
    };
    view.run_until_parked();
    let (a, target_a) = sample(&app, &*view, &ids[0]);
    let (b, target_b) = sample(&app, &*view, &ids[1]);
    assert_eq!(target_a, target_b);
    for point in a.iter().chain(b.iter()) {
        assert!(
            !frames[0].contains(point) && !frames[1].contains(point),
            "{point:?}"
        );
    }
    let gap = lane_gap(&a, &b, target_a);
    assert!(gap >= px(5.5) && gap <= px(8.5), "lane gap {gap:?}");

    app.update_in(view, |app, _, cx| {
        let scroll = app.paired_pdf_scroll().unwrap();
        scroll.set_offset(scroll.offset() - at(0., 28.));
        cx.notify();
    });
    view.run_until_parked();
    let (a, target_a) = sample(&app, &*view, &ids[0]);
    let (b, target_b) = sample(&app, &*view, &ids[1]);
    assert_eq!(target_a, target_b);
    let gap = lane_gap(&a, &b, target_a);
    assert!(
        gap >= px(5.5) && gap <= px(8.5),
        "lane gap after scroll {gap:?}"
    );
    // The scroll moved the frames with the page, so the lanes must clear the
    // frames as they are now, not where they were before the scroll.
    let frames = app.read_with(&*view, |app, _| {
        [
            frame_bounds(app, &left).inset(px(1.5)),
            frame_bounds(app, &right).inset(px(1.5)),
        ]
    });
    for point in a.iter().chain(b.iter()) {
        assert!(!frames[0].contains(point) && !frames[1].contains(point));
    }
}

fn region_ports(app: &HeronApp, region_id: &str) -> Vec<heron_domain::links::FramePort> {
    app.session
        .as_ref()
        .unwrap()
        .registry()
        .file
        .frame_ports_for_owner(&heron_domain::links::FrameOwner::Region {
            id: region_id.to_owned(),
        })
        .to_vec()
}

fn add_frame_port_at_menu(
    view: &mut VisualTestContext,
    app: &Entity<HeronApp>,
    region_id: &str,
    frame: Bounds<Pixels>,
    position: Point<Pixels>,
) -> heron_domain::links::FramePort {
    let before: Vec<String> = app.read_with(&*view, |app, _| {
        region_ports(app, region_id)
            .into_iter()
            .map(|port| port.id)
            .collect()
    });
    right_click(view, position);
    assert!(
        view.debug_bounds("desk-inline-add-port").is_some(),
        "paper context menu lacks add-port at {position:?}"
    );
    click(view, "desk-inline-add-port");
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        let added: Vec<_> = region_ports(app, region_id)
            .into_iter()
            .filter(|port| !before.contains(&port.id))
            .collect();
        assert_eq!(added.len(), 1, "{}`", app.status.message);
        let (side, offset) = ports::snap_frame_port(frame, position).unwrap();
        assert_eq!(added[0].side, side);
        assert_eq!(added[0].offset_milli, offset);
        added[0].clone()
    })
}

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
