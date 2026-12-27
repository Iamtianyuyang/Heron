use super::*;
use crate::app::reading_pair::anchors::blocks::paths::{Curve, WirePaths};

fn location(left: f32, top: f32) -> Point<Pixels> {
    point(px(left), px(top))
}

fn bypass(top: f32) -> Route {
    Route::via(
        &[
            location(475., 259.),
            location(475., top),
            location(815., top),
        ],
        location(972., 260.),
        10.,
    )
}

#[test]
fn reserved_curve_leaves_space_for_numbers_outside_the_stroke() {
    let route = Route::direct(location(150., 75.), location(450., 260.));
    let label = Bounds::from_corners(location(165., 195.), location(181., 211.));
    assert!(!route.crosses(label));
    assert!(route.obstacles().all(|band| !band.intersects(&label)));
    for index in 0..=100 {
        let sample = route.at(index as f32 / 100.).unwrap();
        assert!(route
            .obstacles()
            .any(|band| band.dilate(px(0.5)).contains(&sample)));
        assert!(route.distance(sample, 5.) < 0.7);
    }
}

#[test]
fn routed_trace_and_pick_follow_the_blank_lane_not_the_formula() {
    let route = bypass(172.);
    let formula = Bounds::from_corners(location(481., 185.), location(787., 335.));
    assert_eq!(route.at(0.), Some(location(475., 259.)));
    assert_eq!(route.at(1.), Some(location(972., 260.)));
    assert!(route.distance(location(685., 172.), 6.) < 0.1);
    assert!(route.distance(location(685., 260.), 6.) > 6.);
    for step in 0..=200 {
        let position = route.at(step as f32 / 200.).unwrap();
        assert!(!formula.contains(&position));
        assert!(route.distance(position, 6.) < 0.5);
    }
    assert!(route.build(1.5, false).is_some());
    assert!(route.build(1.5, true).is_some());
}

#[test]
fn clipped_trace_leaves_the_gap_unpainted_and_unclickable() {
    let start = location(475., 259.);
    let end = location(972., 395.);
    let full = Route::direct(start, end);
    let clipped = Route::clipped(start, end, &[(0., 0.12), (0.75, 1.)]);
    assert!(clipped.at(0.5).is_none());
    assert!(clipped.distance(full.at(0.5).unwrap(), 7.) > 7.);
    for fraction in [0., 0.05, 0.11, 0.77, 0.9, 1.] {
        let expected = full.at(fraction).unwrap();
        assert!(clipped.distance(expected, 7.) < 0.5);
        assert!(canvas(clipped.at(fraction).unwrap()).distance(canvas(expected)) < 0.01);
    }
    assert!(clipped.build(1.5, false).is_some());
    assert!(Route::hidden().at(0.).is_none());
    assert!(Route::hidden().build(1.5, false).is_none());
}

#[test]
fn side_fragments_never_draw_pick_or_animate_through_the_gap() {
    let route = Route::fragments(&[
        vec![location(327., 185.), location(327., 170.)],
        vec![location(910., 260.), location(972., 260.)],
    ]);
    assert_eq!(route.at(0.), Some(location(327., 185.)));
    assert_eq!(route.at(1.), Some(location(972., 260.)));
    assert_eq!(route.at(0.5), None);
    assert!(route.distance(location(618., 215.), 6.) > 6.);
    assert!(!route.crosses(Bounds::from_corners(
        location(470., 180.),
        location(784., 330.)
    )));
    assert!(route.build(1.5, false).is_some());
}

#[test]
fn moving_only_the_detour_invalidates_cached_geometry() {
    let mut cache = WirePaths::default();
    let first = Curve::routed(bypass(172.), 1.25);
    cache.get_or_build(0, first, Curve::build).unwrap();
    assert!(cache
        .matching(0, &Curve::routed(bypass(172.), 1.25))
        .is_some());
    assert!(cache
        .matching(0, &Curve::routed(bypass(171.), 1.25))
        .is_none());
}
