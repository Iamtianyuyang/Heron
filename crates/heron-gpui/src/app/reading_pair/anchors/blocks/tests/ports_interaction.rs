use super::locked::paired;
use super::*;
use heron_domain::links::{FrameOwner, FramePort, FrameSide};

fn right_click(view: &mut VisualTestContext, position: Point<Pixels>) {
    view.simulate_mouse_down(position, MouseButton::Right, Modifiers::none());
    view.simulate_mouse_up(position, MouseButton::Right, Modifiers::none());
    view.run_until_parked();
}

fn region_ports(app: &HeronApp, region_id: &str) -> Vec<FramePort> {
    app.session
        .as_ref()
        .unwrap()
        .registry()
        .file
        .frame_ports_for_owner(&FrameOwner::Region {
            id: region_id.to_owned(),
        })
        .to_vec()
}

fn region_port(app: &HeronApp, region_id: &str, port_id: &str) -> FramePort {
    region_ports(app, region_id)
        .into_iter()
        .find(|port| port.id == port_id)
        .expect("custom port exists")
}

fn add_paper_port_at_menu(
    view: &mut VisualTestContext,
    app: &Entity<HeronApp>,
    region_id: &str,
    frame: Bounds<Pixels>,
    position: Point<Pixels>,
) -> FramePort {
    let (before_ids, before_revision) = app.read_with(&*view, |app, _| {
        (
            region_ports(app, region_id)
                .into_iter()
                .map(|port| port.id)
                .collect::<Vec<_>>(),
            revision(app),
        )
    });
    right_click(view, position);
    assert!(
        view.debug_bounds("desk-inline-add-port").is_some(),
        "paper context menu lacks add-port at {position:?}: {}",
        app.read_with(&*view, |app, _| app.status.message.clone())
    );
    click(view, "desk-inline-add-port");
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert_eq!(revision(app), before_revision + 1, "{}", app.status.message);
        let added = region_ports(app, region_id)
            .into_iter()
            .filter(|port| !before_ids.contains(&port.id))
            .collect::<Vec<_>>();
        assert_eq!(added.len(), 1, "{}", app.status.message);
        let (side, offset) = ports::snap_frame_port(frame, position).unwrap();
        assert_eq!(added[0].side, side);
        assert_eq!(added[0].offset_milli, offset);
        added[0].clone()
    })
}

fn create_paper_block(view: &mut VisualTestContext, app: &Entity<HeronApp>) -> String {
    drag_box(view);
    click(view, "desk-paper-block");
    wait_saved(view, app);
    app.read_with(&*view, |app, _| {
        let region_id = app.selected_region.clone().unwrap();
        assert_eq!(app.page_frames().count(), 1, "{}", app.status.message);
        paper_frame(app);
        region_id
    })
}

fn close_session(view: &mut VisualTestContext, app: &Entity<HeronApp>) {
    app.update_in(view, |app, _, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn custom_ports_menu_add_drag_save_undo_redo_and_restart(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    let region_id = create_paper_block(view, &app);
    let frame = app.read_with(&*view, |app, _| paper_frame(app));
    let width = frame.size.width;
    let first_position = point(frame.left() + width * 0.2, frame.top() + px(3.));
    let second_position = point(frame.left() + width * 0.76, frame.top() + px(3.));
    let _first = add_paper_port_at_menu(view, &app, &region_id, frame, first_position);
    let second = add_paper_port_at_menu(view, &app, &region_id, frame, second_position);
    assert_eq!(second.side, FrameSide::Top);
    app.read_with(&*view, |app, _| {
        assert_eq!(region_ports(app, &region_id).len(), 2);
    });

    let start = ports::custom_port_center(frame, &second);
    let target = start - at(14., 0.);
    let revision_before = app.read_with(&*view, |app, _| revision(app));
    view.simulate_mouse_move(start, None, Modifiers::none());
    view.run_until_parked();
    view.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    view.simulate_mouse_move(target, Some(MouseButton::Left), Modifiers::none());
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert!(app.wire_drag().is_some(), "custom port did not start drag");
        assert_eq!(revision(app), revision_before);
        assert_eq!(region_port(app, &region_id, &second.id), second);
    });
    view.simulate_mouse_up(target, MouseButton::Left, Modifiers::none());
    wait_saved(view, &app);
    let moved = app.read_with(&*view, |app, _| {
        assert_eq!(revision(app), revision_before + 1, "{}", app.status.message);
        assert_eq!(app.status.message, "已移动连线点 · 可撤销");
        region_port(app, &region_id, &second.id)
    });
    assert_ne!(moved, second);

    click(view, "btn-undo");
    app.read_with(&*view, |app, _| {
        assert_eq!(region_port(app, &region_id, &second.id), second);
    });
    click(view, "btn-redo");
    let saved_ports = app.read_with(&*view, |app, _| {
        assert_eq!(region_port(app, &region_id, &second.id), moved);
        region_ports(app, &region_id)
    });
    let saved_revision = app.read_with(&*view, |app, _| revision(app));
    close_session(view, &app);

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
        assert_eq!(revision(app), saved_revision);
        let mut actual = region_ports(app, &region_id);
        let mut expected = saved_ports.clone();
        actual.sort_by(|left, right| left.id.cmp(&right.id));
        expected.sort_by(|left, right| left.id.cmp(&right.id));
        assert_eq!(actual, expected);
    });
    close_session(reopened_view, &reopened);
}

#[gpui::test]
fn custom_port_menu_connect_rewire_auto_and_referenced_delete_guard(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    let region_id = create_paper_block(view, &app);
    app.update_in(view, |app, _, cx| app.jump_to_source_line(4, cx));
    view.run_until_parked();
    click(view, "desk-code-block");
    wait_saved(view, &app);
    let target_anchor = app.read_with(&*view, |app, _| {
        assert_eq!(
            app.session
                .as_ref()
                .unwrap()
                .registry()
                .file
                .code_blocks
                .len(),
            1
        );
        app.session.as_ref().unwrap().registry().file.code_blocks[0]
            .code
            .clone()
    });
    let frame = app.read_with(&*view, |app, _| paper_frame(app));
    let initial_links = app.read_with(&*view, |app, _| {
        app.session.as_ref().unwrap().registry().file.links.len()
    });
    let width = frame.size.width;
    let port_a = add_paper_port_at_menu(
        view,
        &app,
        &region_id,
        frame,
        point(frame.left() + width * 0.22, frame.top() + px(3.)),
    );
    let port_b = add_paper_port_at_menu(
        view,
        &app,
        &region_id,
        frame,
        point(frame.left() + width * 0.78, frame.top() + px(3.)),
    );

    let point_a = ports::custom_port_center(frame, &port_a);
    right_click(view, point_a);
    assert!(view.debug_bounds("desk-port-connect").is_some());
    click(view, "desk-port-connect");
    app.read_with(&*view, |app, _| {
        assert!(
            app.pending_port_connect().is_some(),
            "{}",
            app.status.message
        );
    });
    let target_point = drawn_paper_port(
        view,
        &app,
        PortKey::auto(FrameKey::from_anchor(&target_anchor)),
    );
    view.simulate_click(target_point, Modifiers::none());
    view.run_until_parked();
    pump_visual_until(view, &app, |app| {
        app.session.as_ref().unwrap().registry().file.links.len() == initial_links + 1
    });
    wait_saved(view, &app);
    let new_link_id = app.read_with(&*view, |app, _| {
        assert!(
            app.pending_port_connect().is_none(),
            "{}",
            app.status.message
        );
        let file = &app.session.as_ref().unwrap().registry().file;
        let link = file
            .links
            .iter()
            .find(|link| {
                file.port_binding(&link.id)
                    .and_then(|binding| binding.paper_port.as_deref())
                    == Some(port_a.id.as_str())
            })
            .unwrap_or_else(|| panic!("missing custom-port link: {:?}", file.links));
        assert_eq!(link.code, target_anchor);
        link.id.clone()
    });

    app.update_in(view, |app, _, cx| app.select_link(&new_link_id, cx));
    view.run_until_parked();
    let point_b = ports::custom_port_center(frame, &port_b);
    right_click(view, point_b);
    assert!(
        view.debug_bounds("desk-port-rewire").is_some(),
        "missing rewire item: {}",
        app.read_with(&*view, |app, _| app.status.message.clone())
    );
    click(view, "desk-port-rewire");
    app.read_with(&*view, |app, _| {
        let file = &app.session.as_ref().unwrap().registry().file;
        assert_eq!(
            file.port_binding(&new_link_id)
                .and_then(|binding| binding.paper_port.as_deref()),
            Some(port_b.id.as_str()),
            "{}",
            app.status.message
        );
    });

    let (revision_before_guard, ports_before_guard, file_before_guard) =
        app.read_with(&*view, |app, _| {
            let file = app.session.as_ref().unwrap().registry().file.clone();
            (revision(app), region_ports(app, &region_id), file)
        });
    right_click(view, point_b);
    assert!(view.debug_bounds("desk-port-delete").is_some());
    click(view, "desk-port-delete");
    app.read_with(&*view, |app, _| {
        assert!(app.status.tone == Tone::Warn, "{}", app.status.message);
        assert!(
            app.status.message.contains("仍被关联"),
            "{}",
            app.status.message
        );
        assert_eq!(revision(app), revision_before_guard);
        assert_eq!(region_ports(app, &region_id), ports_before_guard);
        assert_eq!(
            app.session.as_ref().unwrap().registry().file.port_bindings,
            file_before_guard.port_bindings
        );
    });

    right_click(view, point_b);
    assert!(view.debug_bounds("desk-port-auto").is_some());
    click(view, "desk-port-auto");
    app.read_with(&*view, |app, _| {
        let file = &app.session.as_ref().unwrap().registry().file;
        assert!(
            file.port_binding(&new_link_id)
                .is_none_or(|binding| binding.paper_port.is_none()),
            "{}",
            app.status.message
        );
    });

    right_click(view, point_b);
    assert!(view.debug_bounds("desk-port-delete").is_some());
    click(view, "desk-port-delete");
    app.read_with(&*view, |app, _| {
        assert!(app.status.tone == Tone::Success, "{}", app.status.message);
        let ports = region_ports(app, &region_id);
        assert_eq!(ports.len(), 1);
        assert_eq!(ports[0].id, port_a.id);
    });
}
