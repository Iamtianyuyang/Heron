use super::*;

mod clearance;
mod ddpm;
mod sides;

fn at(left: f32, top: f32) -> Pos {
    point(px(left), px(top))
}

fn rect(left: f32, top: f32, width: f32, height: f32) -> Rect {
    Rect::new(at(left, top), size(px(width), px(height)))
}

fn image(ink: &[Rect]) -> RenderImage {
    let mut page = image::RgbaImage::from_pixel(944, 480, image::Rgba([255; 4]));
    for area in ink {
        for row in f32::from(area.top()) as u32..f32::from(area.bottom()) as u32 {
            for column in f32::from(area.left()) as u32..f32::from(area.right()) as u32 {
                page.put_pixel(column, row, image::Rgba([0, 0, 0, 255]));
            }
        }
    }
    RenderImage::new([image::Frame::new(page)])
}

fn layout() -> PageLayout {
    PageLayout {
        page: rect(0., 0., 944., 480.),
        visible: rect(0., 48., 960., 432.),
    }
}

fn route(ink: &[Rect], frames: &[Rect], target: Pos) -> Route {
    let raster = image(ink);
    let mut mask = routing::InkRows::default();
    let mut scene = Scene::new(layout(), Some(&raster), &mut mask, frames, Some(frames[0]));
    scene.route(at(475., 260.), target)
}

#[test]
fn review_uses_one_continuous_route_and_never_joins_unrelated_fragments() {
    let mut mask = routing::InkRows::default();
    let paper = rect(350., 220., 110., 16.);
    let from = Side::Right.center(paper);
    let target = at(972., 228.);
    let blank = image(&[]);
    let mut clear = Scene::new(layout(), Some(&blank), &mut mask, &[paper], Some(paper));
    let direct = clear.review_route(paper, from, target);
    assert!(direct.is_direct() && direct.continuous_between(from, target));
    let other = rect(464., 162., 300., 140.);
    let mut columns = Scene::new(
        layout(),
        Some(&blank),
        &mut mask,
        &[paper, other],
        Some(paper),
    );
    let route = columns.review_route(paper, from, target);
    let start = route.at(0.).expect("visible departure");
    assert!(route.continuous_between(start, target));
    assert!(!route.crosses(other));
    assert!(route.build(1.75, true).is_some());

    let clipped = Route::clipped(from, target, &[(0., 0.2), (0.72, 1.)]);
    assert!(!clipped.continuous_between(from, target));
}

#[test]
fn nearby_rails_preserve_endpoints_and_do_not_cache_conflicts_after_the_neighbor_leaves() {
    let paper = rect(305., 230., 80., 23.);
    let other = rect(389., 198., 330., 105.);
    let raster = image(&[]);
    let mut mask = routing::InkRows::default();
    let mut scene = Scene::new(
        layout(),
        Some(&raster),
        &mut mask,
        &[paper, other],
        Some(paper),
    );
    let from = Side::Top.center(paper);
    let to = at(972., 229.);
    let route = scene.route(from, to);
    let y = route.horizontal_rail().expect("upper rail").top();
    let mut rails = spacing::Rails::default();
    assert_eq!(rails.fit(&mut scene, route.clone()).0, route);
    let (next, spacing) = rails.fit(&mut scene, route.clone());
    assert!(next.continuous_between(from, to));
    assert!((next.horizontal_rail().unwrap().top() - y).abs() >= px(3.25));
    assert!(scene.route_clear(&next));
    assert!(!next.crosses(other));
    let saved = Cached {
        endpoints: (from, to, paper),
        watch: scene.watch,
        route: next,
        spacing,
    };
    let mut fresh = spacing::Rails::default();
    assert!(!fresh.reuse(&saved));
    fresh.fit(&mut scene, route);
    assert!(fresh.reuse(&saved));
    // A tight gap between printed lines must never force a large detour
    // or a move onto text, even when two routes have to share the space.
    let mut tight = spacing::Rails::default();
    let original = scene.route(from, to);
    tight.fit(&mut scene, original.clone());
    scene.obstacles.extend([
        rect(470., f32::from(y) - 11., 60., 9.),
        rect(470., f32::from(y) + 2., 60., 9.),
    ]);
    assert_eq!(tight.fit(&mut scene, original.clone()).0, original);
    let direct = Route::direct(at(756., 244.), at(972., 244.));
    assert_eq!(fresh.fit(&mut scene, direct.clone()).0, direct);
}

fn source() -> Rect {
    rect(180., 185., 295., 149.)
}

fn samples(route: &Route) -> impl Iterator<Item = Option<Pos>> + '_ {
    (0..=1024).map(|step| route.at(step as f32 / 1024.))
}

#[test]
fn short_and_reversed_curves_stay_between_the_ports() {
    for dx in [24., 50., -64.] {
        let wire = Route::direct(at(300., 90.), at(300. + dx, 400.));
        let mut previous = px(300.);
        for current in samples(&wire).map(Option::unwrap) {
            assert!(f32::from(current.x - previous) * dx.signum() >= -0.001);
            previous = current.x;
        }
    }
}

#[test]
fn aligned_side_ports_share_one_rounded_return_outside_both_frames() {
    let first = rect(150., 120., 160., 45.);
    let second = rect(150., 320., 160., 45.);
    let raster = image(&[]);
    let mut mask = routing::InkRows::default();
    let mut scene = Scene::new(layout(), Some(&raster), &mut mask, &[], Some(first));
    let start = Side::Left.center(first);
    let end = Side::Left.center(second);
    let wire = scene.frame_route(start, end, second);
    assert_eq!(wire.at(0.), Some(start));
    assert_eq!(wire.at(1.), Some(end));
    let middle = wire.at(0.5).unwrap();
    assert!(middle.x < first.left());
    for step in 2..=8 {
        let point = wire.at(step as f32 / 10.).unwrap();
        assert_eq!(point.x, middle.x);
        assert!(wire.distance(point, 6.) < 0.1);
    }
}

#[test]
fn long_detour_enters_the_code_port_horizontally() {
    let raster = image(&[rect(150., 190., 720., 140.)]);
    let mut ink = routing::InkRows::default();
    let mut scene = Scene::new(layout(), Some(&raster), &mut ink, &[], Some(source()));
    let end = at(972., 80.);
    let wire = scene.route(Side::Bottom.center(source()), end);
    assert_eq!(wire.at(1.), Some(end));
    let approach = wire.at(0.995).unwrap();
    assert!(approach.x < end.x && (approach.y - end.y).abs() < px(0.1));
    assert!(wire.distance(approach, 6.) < 0.5);
}

#[test]
fn neighboring_algorithm_uses_the_three_clear_pixels_then_the_top_margin() {
    let neighbor = rect(480., 185., 307., 150.);
    let ink = [
        rect(180., 191., 297., 2.),
        rect(180., 330., 297., 1.),
        rect(180., 342., 609., 48.),
    ];
    let target = at(972., 260.);
    let wire = route(&ink, &[source(), neighbor], target);
    let path = samples(&wire).map(Option::unwrap).collect::<Vec<_>>();
    assert_eq!(path[0], at(475., 260.));
    assert_eq!(*path.last().unwrap(), target);
    assert!(path.iter().any(|position| {
        position.x > px(478.) && position.x < px(479.) && position.y < px(200.)
    }));
    assert!(path.iter().any(|position| {
        position.y < px(180.) && position.x > px(500.) && position.x < px(760.)
    }));
    for position in path {
        assert!(!neighbor.dilate(px(1.)).contains(&position));
        assert!(!ink
            .iter()
            .any(|area| area.dilate(px(1.)).contains(&position)));
    }
}

#[test]
fn actual_curve_not_just_the_departure_row_must_be_clear() {
    let target = at(972., 100.);
    let direct = Route::direct(at(475., 260.), target);
    let frames = [source(), rect(30., 70., 760., 320.)];
    assert_eq!(route(&[], &frames, target), direct);
    let ink = rect(680., 154., 88., 54.);
    assert!(samples(&direct).flatten().any(|point| ink.contains(&point)));
    let wire = route(&[ink], &frames, target);
    assert_ne!(wire, direct);
    for position in samples(&wire).map(Option::unwrap) {
        assert!(!ink.dilate(px(1.)).contains(&position));
        assert!(position.y >= layout().visible.top());
    }
}

#[test]
fn clipped_top_edge_routes_below_a_block_and_a_sealed_page_keeps_the_seam() {
    let target = at(972., 260.);
    let touching = rect(489., 48., 260., 236.);
    let bend = route(&[], &[source(), touching], target);
    assert!(samples(&bend)
        .map(Option::unwrap)
        .any(|position| position.y > touching.bottom() && position.x > touching.left()));
    let wall = rect(520., 0., 300., 480.);
    let partial = route(&[wall], &[source()], target);
    assert_eq!(partial.at(0.), Some(at(475., 260.)));
    assert_eq!(partial.at(1.), Some(target));
    assert!(!samples(&partial)
        .flatten()
        .any(|point| wall.contains(&point)));
    if samples(&partial).any(|position| position.is_none()) {
        assert!(samples(&partial)
            .flatten()
            .any(|position| (position.x - px(960.)).abs() <= px(1.)));
    } else {
        assert!(samples(&partial).flatten().all(|position| {
            position.y >= layout().visible.top() - px(16.)
                && position.y <= layout().visible.bottom() + px(16.)
        }));
    }
}

#[test]
fn horizontal_text_and_margin_card_leave_a_continuous_path_above_both() {
    let text = rect(540., 240., 116., 68.);
    let card = rect(719., 232., 110., 128.);
    let raster = image(&[text]);
    let mut mask = routing::InkRows::default();
    let mut scene = Scene::new(layout(), Some(&raster), &mut mask, &[], Some(source()));
    scene.obstacles.push(card);
    let wire = scene.route(at(475., 260.), at(972., 260.));
    for position in samples(&wire).map(Option::unwrap) {
        assert!(!text.dilate(px(1.)).contains(&position));
        assert!(!card.dilate(px(1.)).contains(&position));
    }
}

#[test]
fn cache_reuses_unaffected_routes_but_checks_old_and_new_obstacles_and_page() {
    let mut cache = Cache::default();
    let from = at(475., 260.);
    let to = at(972., 260.);
    let key = (
        PortKey::auto(ports::FrameKey::Region("paper-a".to_owned())),
        PortKey::auto(ports::FrameKey::Region("paper-b".to_owned())),
    );
    let add = |cache: &mut Cache| {
        cache.routes.insert(
            key.clone(),
            Cached {
                endpoints: (from, to, source()),
                spacing: None,
                watch: rect(473., 258., 501., 4.),
                route: Route::direct(from, to),
            },
        );
    };
    let away = rect(520., 60., 64., 48.);
    let near = rect(520., 250., 64., 48.);
    cache.prepare(layout(), None, vec![away], vec![away]);
    add(&mut cache);
    cache.prepare(layout(), None, vec![rect(518., 62., 64., 48.)], vec![away]);
    assert_eq!(cache.routes.len(), 1);
    cache.prepare(layout(), None, vec![near], vec![away]);
    assert!(cache.routes.is_empty());
    add(&mut cache);
    cache.prepare(layout(), None, vec![away], vec![away]);
    assert!(cache.routes.is_empty());
    add(&mut cache);
    cache.prepare(layout(), None, vec![away], vec![near]);
    assert!(cache.routes.is_empty());
    add(&mut cache);
    let id = Some(image(&[]).id);
    cache.prepare(layout(), id, vec![away], vec![near]);
    assert!(cache.routes.is_empty());
    add(&mut cache);
    let mut moved = layout();
    moved.page.origin.y -= px(1.);
    cache.prepare(moved, id, vec![away], vec![near]);
    assert!(cache.routes.is_empty());
}
