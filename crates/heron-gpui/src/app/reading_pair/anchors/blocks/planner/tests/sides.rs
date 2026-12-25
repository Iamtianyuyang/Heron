use super::*;

fn automatic(frame: Rect, obstacles: &[Rect], ink: &[Rect], end: Pos) -> Side {
    let raster = image(ink);
    let mut mask = routing::InkRows::default();
    let mut scene = Scene::new(layout(), Some(&raster), &mut mask, obstacles, Some(frame));
    scene.automatic(frame, Side::Right.center(frame), end)
}

fn assert_departure(wire: &Route, frame: Rect, side: Side, end: Pos) {
    let start = side.center(frame);
    assert_eq!(Side::at(frame, start), side);
    assert_eq!(wire.at(0.), Some(start));
    assert_eq!(wire.at(1.), Some(end));
    let next = wire.at(0.001).unwrap();
    let delta = next - start;
    match side {
        Side::Right => assert!(delta.x > px(0.) && delta.y.abs() < px(0.01)),
        Side::Left => assert!(delta.x < px(0.) && delta.y.abs() < px(0.01)),
        Side::Top => assert!(delta.y < px(0.) && delta.x.abs() < px(0.01)),
        Side::Bottom => assert!(delta.y > px(0.) && delta.x.abs() < px(0.01)),
    }
    let interior = frame.inset(px(1.5));
    assert!(!interior.is_empty());
    for band in wire.segment_bands() {
        assert!(!band.intersects(&interior), "{side:?} {band:?}");
    }
}

#[test]
fn every_side_leaves_on_its_normal_and_never_crosses_its_frame() {
    let raster = image(&[]);
    let mut mask = routing::InkRows::default();
    for frame in [source(), rect(84., 84., 135., 60.)] {
        let end = at(972., 260.);
        for side in [Side::Top, Side::Bottom, Side::Left, Side::Right] {
            let mut scene = Scene::new(layout(), Some(&raster), &mut mask, &[frame], Some(frame));
            let wire = scene.route(side.center(frame), end);
            assert_departure(&wire, frame, side, end);
        }
    }
}

#[test]
fn first_algorithm_uses_the_top_without_a_link_and_the_second_stays_direct() {
    let neighbor = rect(480., 185., 307., 150.);
    let ink = [rect(180., 342., 609., 48.)];
    let end = at(972., 260.);
    let frames = [source(), neighbor];
    assert_eq!(automatic(source(), &frames, &ink, end), Side::Top);
    assert_eq!(automatic(neighbor, &frames, &ink, end), Side::Right);
    let raster = image(&ink);
    let mut mask = routing::InkRows::default();
    let mut scene = Scene::new(layout(), Some(&raster), &mut mask, &frames, Some(source()));
    let wire = scene.route(Side::Top.center(source()), end);
    assert_departure(&wire, source(), Side::Top, end);
    for position in samples(&wire).flatten() {
        assert!(!neighbor.dilate(px(1.)).contains(&position));
    }
}

#[test]
fn top_clipping_prefers_bottom_and_obstructed_centers_can_escape_left() {
    let end = at(972., 260.);
    let cropped = rect(180., 48., 295., 285.);
    let neighbor = rect(475., 48., 307., 287.);
    assert_eq!(automatic(cropped, &[neighbor], &[], end), Side::Bottom);
    let wall = rect(475., 185., 305., 152.);
    let ink = [rect(302., 180., 50., 5.), rect(302., 334., 50., 5.)];
    assert_eq!(automatic(source(), &[wall], &ink, end), Side::Left);
    let raster = image(&ink);
    let mut mask = routing::InkRows::default();
    let mut scene = Scene::new(layout(), Some(&raster), &mut mask, &[wall], Some(source()));
    let wire = scene.route(Side::Left.center(source()), end);
    assert_departure(&wire, source(), Side::Left, end);
    for position in samples(&wire).flatten() {
        assert!(!ink.iter().any(|area| area.contains(&position)));
        assert!(!wall.contains(&position));
    }
}

#[test]
fn a_sealed_manual_exit_keeps_the_chosen_side_without_a_shortcut_through_ink() {
    let wall = rect(520., 0., 300., 480.);
    let raster = image(&[wall]);
    let mut mask = routing::InkRows::default();
    let mut scene = Scene::new(layout(), Some(&raster), &mut mask, &[], Some(source()));
    let end = at(972., 260.);
    for side in [Side::Top, Side::Bottom, Side::Left] {
        let start = side.center(source());
        let wire = scene.route(start, end);
        assert_eq!(wire.at(0.), Some(start));
        assert_eq!(wire.at(1.), Some(end));
        for position in samples(&wire).flatten().skip(1) {
            assert!(!wall.contains(&position));
            assert!(!source().contains(&position));
        }
    }
}

#[test]
fn moving_an_unrelated_card_keeps_the_side_but_entering_a_lane_replans_it() {
    let mut cache = Cache::default();
    let card = rect(604., 60., 100., 80.);
    let to = at(972., 260.);
    let right = Side::Right.center(source());
    let raster = image(&[]);
    let mut mask = routing::InkRows::default();
    let mut scene = Scene::new(layout(), Some(&raster), &mut mask, &[], Some(source()));
    scene.obstacles.push(card);
    let side = scene.automatic(source(), right, to);
    assert_eq!(side, Side::Right);
    cache.prepare(layout(), Some(raster.id), vec![source()], vec![card]);
    cache.sides.insert(
        PortKey::auto(ports::FrameKey::Region("paper".to_owned())),
        placement::Choice {
            endpoints: (right, to, source()),
            watch: scene.watch,
            side,
        },
    );
    let moved = rect(608., 136., 100., 32.);
    cache.prepare(layout(), Some(raster.id), vec![source()], vec![moved]);
    assert_eq!(cache.sides.len(), 1);
    let blocking = rect(608., 216., 100., 90.);
    cache.prepare(layout(), Some(raster.id), vec![source()], vec![blocking]);
    assert!(cache.sides.is_empty());
    assert_ne!(automatic(source(), &[blocking], &[], to), Side::Right);
}

#[test]
fn shared_frame_uses_the_same_target_even_when_selection_reorders_wires() {
    let port = |paper: bool, center| Port {
        endpoint: ports::Endpoint {
            id: String::new(),
            paper,
        },
        center,
        bounds: source(),
        color: 0,
        active: false,
        enabled: true,
    };
    let ports = [
        port(true, Side::Right.center(source())),
        port(false, at(972., 240.)),
        port(false, at(972., 279.)),
        port(false, at(972., 356.)),
    ];
    let mut wires = [1, 2, 3].map(|code| overlay::Wire {
        id: code.to_string(),
        paper: 0,
        code,
        active: false,
        stroke: density::Stroke::Full,
        color: 0x2563EB,
    });
    let targets = placement::destinations(&ports, &wires);
    assert_eq!(targets[0], Some(ports[1].center));
    wires.reverse();
    assert_eq!(placement::destinations(&ports, &wires), targets);
}
