use super::locked::paired;
use super::*;
use heron_domain::links::{FrameOwner, FrameSide};

fn region_custom_ports(app: &HeronApp, region_id: &str) -> Vec<heron_domain::links::FramePort> {
    app.session
        .as_ref()
        .unwrap()
        .registry()
        .file
        .frame_ports_for_owner(&FrameOwner::region(region_id))
        .to_vec()
}

fn linked_region(app: &HeronApp) -> (String, String) {
    let file = &app.session.as_ref().unwrap().registry().file;
    let link = file.links.first().expect("linked region wire");
    (
        link.region_id.clone().expect("region link"),
        link.id.clone(),
    )
}

fn paper_binding(app: &HeronApp, link_id: &str) -> Option<String> {
    app.session
        .as_ref()
        .unwrap()
        .registry()
        .file
        .port_binding(link_id)
        .and_then(|binding| binding.paper_port.clone())
}

fn drag_to(view: &mut VisualTestContext, start: Point<Pixels>, target: Point<Pixels>) {
    let middle = point(
        start.x + (target.x - start.x) * 0.5,
        start.y + (target.y - start.y) * 0.5,
    );
    view.simulate_mouse_move(start, None, Modifiers::none());
    view.run_until_parked();
    view.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    view.simulate_mouse_move(middle, Some(MouseButton::Left), Modifiers::none());
    view.run_until_parked();
    view.simulate_mouse_move(target, Some(MouseButton::Left), Modifiers::none());
    view.run_until_parked();
}

#[test]
fn port_radius_stroke_weight_and_dot_hit_are_consistent() {
    assert_eq!(ports::PORT_RADIUS, 5.);
    assert!(super::super::overlay::stroke_width(false) >= 1.5);
    assert!(super::super::overlay::stroke_width(true) > super::super::overlay::stroke_width(false));
    let bounds = Bounds::new(at(100., 50.), size(px(200.), px(100.)));
    let ports_list = [
        Port {
            endpoint: ports::Endpoint {
                id: "r".into(),
                paper: true,
            },
            bounds,
            center: at(100., 60.),
            color: 1,
            active: true,
            enabled: true,
        },
        Port {
            endpoint: ports::Endpoint {
                id: "r".into(),
                paper: true,
            },
            bounds,
            center: at(114., 60.),
            color: 1,
            active: false,
            enabled: true,
        },
    ];
    assert_eq!(ports::port_dot_at(&ports_list, at(114., 60.)), Some(1));
    assert_eq!(ports::port_dot_at(&ports_list, at(101., 60.)), Some(0));
    assert_eq!(ports::port_dot_at(&ports_list, at(200., 60.)), None);
}

#[test]
fn wire_ink_is_opaque_lighter_when_resting_and_faint_in_review() {
    let ink = super::super::overlay::wire_ink;
    let tone = crate::app::design::tokens::MUTED;
    let active = ink(tone, true, false);
    let resting = ink(tone, false, false);
    assert_eq!(active.a, 1., "active wires paint fully opaque");
    assert_eq!(resting.a, 1., "resting wires paint fully opaque");
    assert!(
        resting.l > active.l,
        "resting {} stays lighter than active {}",
        resting.l,
        active.l
    );
    for review in [ink(tone, true, true), ink(tone, false, true)] {
        assert!(
            (review.a - 0.32).abs() < 0.001,
            "review wire alpha {} should stay near 0.32",
            review.a
        );
    }
}

#[gpui::test]
fn auto_port_drag_promotes_binds_and_moves_as_one_undoable_change(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    drag_box(view);
    click(view, "desk-connect");
    wait_saved(view, &app);

    let (region_id, link_id) = app.read_with(&*view, |app, _| linked_region(app));
    let auto_key = PortKey::auto(FrameKey::Region(region_id.clone()));
    let initial_auto_center = drawn_paper_port(view, &app, auto_key.clone());
    let frame = app.read_with(&*view, |app, _| paper_frame(app));
    let target = point(frame.left() + frame.size.width * 0.3, frame.top());
    let (side, offset) = ports::snap_frame_port(frame, target).unwrap();
    assert_eq!(side, FrameSide::Top);
    let revision_before = app.read_with(&*view, |app, _| revision(app));
    assert_eq!(
        app.read_with(&*view, |app, _| paper_binding(app, &link_id)),
        None
    );

    drag_to(view, initial_auto_center, target);
    app.read_with(&*view, |app, _| {
        assert!(app.wire_drag().is_some(), "dragging auto port starts drag");
        assert_eq!(
            revision(app),
            revision_before,
            "preview must not write SQLite"
        );
        assert_eq!(region_custom_ports(app, &region_id).len(), 0);
    });
    view.simulate_mouse_up(target, MouseButton::Left, Modifiers::none());
    wait_saved(view, &app);

    let port = app.read_with(&*view, |app, _| {
        assert_eq!(revision(app), revision_before + 1, "{}", app.status.message);
        let ports = region_custom_ports(app, &region_id);
        assert_eq!(ports.len(), 1);
        assert_eq!(ports[0].side, side);
        assert_eq!(ports[0].offset_milli, offset);
        assert_eq!(
            paper_binding(app, &link_id).as_deref(),
            Some(ports[0].id.as_str())
        );
        ports[0].clone()
    });
    let moved_key = PortKey::custom(FrameKey::Region(region_id.clone()), port.id.clone());
    let expected_center = ports::custom_port_center(frame, &port);
    assert_eq!(
        drawn_paper_port(view, &app, moved_key.clone()),
        expected_center
    );

    click(view, "btn-undo");
    wait_saved(view, &app);
    app.read_with(&*view, |app, _| {
        assert!(region_custom_ports(app, &region_id).is_empty());
        assert_eq!(paper_binding(app, &link_id), None);
    });
    assert_eq!(drawn_paper_port(view, &app, auto_key), initial_auto_center);

    click(view, "btn-redo");
    wait_saved(view, &app);
    app.read_with(&*view, |app, _| {
        let ports = region_custom_ports(app, &region_id);
        assert_eq!(ports, vec![port.clone()]);
        assert_eq!(
            paper_binding(app, &link_id).as_deref(),
            Some(port.id.as_str())
        );
    });
}

#[gpui::test]
fn custom_ports_stay_enabled_and_move_across_edges_with_escape_cancel(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    drag_box(view);
    click(view, "desk-connect");
    wait_saved(view, &app);

    let (region_id, _) = app.read_with(&*view, |app, _| linked_region(app));
    let frame = app.read_with(&*view, |app, _| paper_frame(app));
    let start = point(frame.left(), frame.top() + frame.size.height * 0.25);
    app.update_in(view, |app, _, cx| {
        app.add_custom_port_at(region_id.clone(), true, frame, start, cx);
    });
    let port = app.read_with(&*view, |app, _| {
        let ports = region_custom_ports(app, &region_id);
        assert_eq!(ports.len(), 1, "{}", app.status.message);
        ports[0].clone()
    });
    let key = PortKey::custom(FrameKey::Region(region_id.clone()), port.id.clone());
    let center = drawn_paper_port(view, &app, key.clone());
    let target = point(frame.left() + frame.size.width * 0.6, frame.bottom());

    drag_to(view, center, target);
    app.read_with(&*view, |app, _| {
        assert!(app.wire_drag().is_some(), "custom port drag preview active");
        assert_eq!(
            region_port_by_id(app, &region_id, &port.id),
            port,
            "preview must not commit before release"
        );
    });
    view.simulate_mouse_up(target, MouseButton::Left, Modifiers::none());
    wait_saved(view, &app);
    let moved = app.read_with(&*view, |app, _| {
        let moved = region_port_by_id(app, &region_id, &port.id);
        assert_eq!(moved.side, FrameSide::Bottom, "{}", app.status.message);
        moved
    });
    assert_ne!(moved, port);

    let before_cancel_revision = app.read_with(&*view, |app, _| revision(app));
    let moved_center = drawn_paper_port(view, &app, key);
    let cancel_target = point(frame.left() + frame.size.width * 0.8, frame.top());
    drag_to(view, moved_center, cancel_target);
    view.simulate_keystrokes("escape");
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert!(app.wire_drag().is_none());
        assert_eq!(region_port_by_id(app, &region_id, &port.id), moved);
    });
    view.simulate_mouse_up(cancel_target, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert_eq!(revision(app), before_cancel_revision);
        assert_eq!(region_port_by_id(app, &region_id, &port.id), moved);
    });
}

fn region_port_by_id(
    app: &HeronApp,
    region_id: &str,
    port_id: &str,
) -> heron_domain::links::FramePort {
    region_custom_ports(app, region_id)
        .into_iter()
        .find(|port| port.id == port_id)
        .expect("custom port exists")
}
