use super::*;

fn choose(view: &mut VisualTestContext, frame: Bounds<Pixels>, selector: &'static str) {
    view.simulate_mouse_down(frame.center(), MouseButton::Right, Modifiers::none());
    view.simulate_mouse_up(frame.center(), MouseButton::Right, Modifiers::none());
    view.run_until_parked();
    click(view, "desk-inline-direction");
    for id in [
        "desk-inline-exit-auto",
        "desk-inline-exit-top",
        "desk-inline-exit-bottom",
        "desk-inline-exit-left",
        "desk-inline-exit-right",
    ] {
        assert!(view.debug_bounds(id).is_some());
    }
    click(view, selector);
    assert!(view.debug_bounds("desk-inline-actions").is_none());
}

#[gpui::test]
fn four_paper_exits_drag_without_changing_history_or_losing_the_top_grip(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    let (region, _) = endpoints(&app, view);
    let (frame, line, before) = app.read_with(&*view, |app, _| {
        (paper_frame(app), source_line(app, 4), revision(app))
    });
    for (side, selector) in [
        (Side::Top, "desk-inline-exit-top"),
        (Side::Bottom, "desk-inline-exit-bottom"),
        (Side::Left, "desk-inline-exit-left"),
        (Side::Right, "desk-inline-exit-right"),
    ] {
        choose(view, frame, selector);
        let center = side.center(frame);
        app.read_with(&*view, |app, _| {
            assert_eq!(app.desk.paper_exits.get(&region), Some(&side));
            let anchors = &app.reading_pair.as_ref().unwrap().anchors;
            assert!(!app.hits_adjustment(anchors.layout.get().unwrap(), center));
        });
        drag(view, &app, center, line, true);
        app.read_with(&*view, |app, _| {
            assert_eq!(revision(app), before);
            assert_eq!(app.desk.paper_exits.get(&region), Some(&side));
        });
    }
    choose(view, frame, "desk-inline-exit-auto");
    app.read_with(&*view, |app, _| {
        assert!(!app.desk.paper_exits.contains_key(&region));
        assert_eq!(revision(app), before);
    });
}

#[gpui::test]
fn alternate_exit_latches_only_after_connect_and_reverse_drag_preserves_it(
    cx: &mut TestAppContext,
) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    let (region, _) = endpoints(&app, view);
    let (frame, line, before) = app.read_with(&*view, |app, _| {
        (paper_frame(app), source_line(app, 4), revision(app))
    });
    choose(view, frame, "desk-inline-exit-right");
    click(view, "pdf-mode-wire");
    let upper = Side::Top.center(frame);
    view.simulate_mouse_move(upper, None, Modifiers::none());
    view.run_until_parked();
    drag(view, &app, upper, line, true);
    app.read_with(&*view, |app, _| {
        assert_eq!(revision(app), before);
        assert_eq!(app.desk.paper_exits.get(&region), Some(&Side::Right));
    });
    if !app.read_with(&*view, |app, _| app.pdf_wire_mode()) {
        click(view, "pdf-mode-wire");
    }
    view.simulate_mouse_move(upper, None, Modifiers::none());
    view.run_until_parked();
    drag(view, &app, upper, line, false);
    app.read_with(&*view, |app, _| {
        assert_eq!(revision(app), before + 1, "{}", app.status.message);
        assert_eq!(app.desk.paper_exits.get(&region), Some(&Side::Top));
        assert_eq!(app.page_links().count(), 1);
    });
    choose(view, frame, "desk-inline-exit-left");
    drag(view, &app, Side::Left.center(frame), line, true);
    choose(view, frame, "desk-inline-exit-top");
    let gutter = line - at(EDITOR_GUTTER_WIDTH - 4., 0.);
    drag(view, &app, gutter, upper, false);
    app.read_with(&*view, |app, _| {
        assert_eq!(revision(app), before + 2, "{}", app.status.message);
        assert_eq!(app.desk.paper_exits.get(&region), Some(&Side::Top));
        assert_eq!(app.page_links().count(), 0);
        assert_eq!(app.page_frames().count(), 1);
    });
}

#[test]
fn adjacent_edges_keep_the_real_dot_when_another_exit_is_six_pixels_away() {
    let paper = |left, side: Side| {
        let bounds = Bounds::new(at(left, 185.), size(px(296.), px(149.)));
        Port {
            endpoint: ports::Endpoint {
                id: left.to_string(),
                paper: true,
            },
            bounds,
            center: side.center(bounds),
            color: 0,
            active: false,
            enabled: true,
        }
    };
    let mut pair = [paper(179., Side::Right), paper(481., Side::Left)];
    for (index, port) in pair.iter().enumerate() {
        assert_eq!(ports::wire_drop(&pair, port.center, true), Some(index));
    }
    ports::spread_ports(&mut pair);
    assert_eq!(pair[0].center.x, px(475.));
    assert_eq!(pair[1].center.x, px(481.));
    assert!(!pair[0].hit_area().intersects(&pair[1].hit_area()));
}

#[gpui::test]
fn hollow_click_only_moves_the_exit_and_solid_click_still_opens_actions(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    let (region, code) = endpoints(&app, view);
    app.update_in(view, |app, _, cx| app.connect_blocks(&region, &code, cx));
    wait_saved(view, &app);
    let (frame, saved, link) = app.read_with(&*view, |app, _| {
        (paper_frame(app), revision(app), app.selected_link.clone())
    });
    choose(view, frame, "desk-inline-exit-right");
    click(view, "pdf-mode-wire");
    for side in [Side::Top, Side::Left, Side::Bottom, Side::Right] {
        let socket = side.center(frame);
        view.simulate_mouse_move(socket, None, Modifiers::none());
        view.run_until_parked();
        view.simulate_click(socket, Modifiers::none());
        view.run_until_parked();
        assert!(view.debug_bounds("desk-inline-actions").is_none());
        app.read_with(&*view, |app, _| {
            assert_eq!(app.desk.paper_exits.get(&region), Some(&side));
            assert_eq!(app.selected_link, link);
            assert_eq!(revision(app), saved);
            assert_eq!(app.page_links().count(), 1);
        });
    }
    view.simulate_click(Side::Right.center(frame), Modifiers::none());
    view.run_until_parked();
    assert!(view.debug_bounds("desk-inline-direction").is_some());
}

#[gpui::test]
fn hollow_click_rejects_near_miss_returned_drag_and_late_release(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    view.update(|window, _| window.activate_window());
    view.run_until_parked();
    let (region, _) = endpoints(&app, view);
    let (frame, before) = app.read_with(&*view, |app, _| (paper_frame(app), revision(app)));
    choose(view, frame, "desk-inline-exit-right");
    click(view, "pdf-mode-wire");
    let upper = Side::Top.center(frame);
    for (start, end, deactivate) in [
        (upper + at(9., 0.), upper + at(11., 0.), false),
        (upper, upper, false),
        (upper, upper, true),
    ] {
        view.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
        view.run_until_parked();
        app.read_with(&*view, |app, _| assert!(app.wire_drag().is_some()));
        if deactivate {
            view.deactivate_window();
        } else if start == end {
            view.simulate_mouse_move(start + at(20., 0.), MouseButton::Left, Modifiers::none());
            view.simulate_mouse_move(start, MouseButton::Left, Modifiers::none());
        }
        view.run_until_parked();
        view.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
        view.run_until_parked();
        assert!(view.debug_bounds("desk-inline-actions").is_none());
        app.read_with(&*view, |app, _| {
            assert!(app.wire_drag().is_none());
            assert_eq!(app.desk.paper_exits.get(&region), Some(&Side::Right));
            assert_eq!(revision(app), before);
        });
    }
}
