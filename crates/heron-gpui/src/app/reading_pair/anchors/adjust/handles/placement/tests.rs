use super::*;

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::new(point(px(x), px(y)), size(px(width), px(height)))
}

#[test]
fn ddpm_down_shift_down_and_home_keep_the_entire_move_target_clear() {
    let view = rect(16., 168., 927., 886.);
    let frame = rect(480., 289., 306., 150.);
    let preferred = rect(621., 276., 24., 10.);
    for (top, left) in [(225., 621.), (233., 621.), (257., 690.), (225., 621.)] {
        let note = rect(480., top, 204., 40.);
        let mut obstacles = [note, rect(472., 283., 8., 8.), rect(786., 283., 8., 8.)];
        let grip = place(preferred, frame, view, &mut obstacles);
        assert_eq!(grip, rect(left, 276., 24., 10.));
        assert!(obstacles.iter().all(|other| !hit(grip).intersects(other)));
        obstacles.reverse();
        assert_eq!(place(preferred, frame, view, &mut obstacles), grip);
    }
}

#[test]
fn nearest_gap_can_be_to_the_left_and_never_takes_a_corner_target() {
    let view = rect(0., 0., 500., 500.);
    let frame = rect(50., 150., 400., 150.);
    let grip = rect(238., 137., 24., 10.);
    let mut obstacles = [rect(230., 110., 170., 40.), rect(450., 144., 8., 8.)];
    assert_eq!(
        place(grip, frame, view, &mut obstacles),
        rect(200., 137., 24., 10.)
    );
    obstacles[0] = rect(50., 110., 370., 40.);
    let placed = place(grip, frame, view, &mut obstacles);
    assert_eq!(placed, rect(238., 303., 24., 10.));
    assert!(!hit(placed).intersects(&hit(obstacles[1])));
}

#[test]
fn multiple_notes_zoom_and_clipping_keep_the_grip_on_screen() {
    for zoom in [0.75, 1., 1.5] {
        let frame = rect(80., 120., 306. * zoom, 150. * zoom);
        let grip = rect(68. + 153. * zoom, 107., 24., 10.);
        let view = rect(0., 0., 640., 420.);
        let mut notes = [rect(80., 88., 204., 40.), rect(284., 88., 204., 40.)];
        let placed = place(grip, frame, view, &mut notes);
        assert!(hit(placed).is_contained_within(&view));
        assert!(notes.iter().all(|card| !hit(placed).intersects(card)));
        assert_eq!(
            placed.top(),
            if zoom > 1. {
                grip.top()
            } else {
                frame.bottom() + px(3.)
            }
        );
        let clipped = rect(80., 85., 180., 95.);
        let alternate = place(grip, frame, clipped, &mut notes);
        assert!(hit(alternate).is_contained_within(&clipped));
        assert!(notes.iter().all(|card| !hit(alternate).intersects(card)));
    }
}

#[test]
fn covered_tiny_frame_has_a_nearby_target_without_stealing_a_corner() {
    let view = rect(0., 0., 500., 500.);
    let frame = rect(100., 120., 16., 10.);
    let grip = rect(104., 118., 8., 3.);
    let mut obstacles = [rect(70., 100., 160., 40.), rect(98., 118., 3., 3.)];
    let placed = place(grip, frame, view, &mut obstacles);
    assert_eq!(placed.size, grip.size);
    assert_eq!(placed.left(), grip.left());
    assert!(obstacles.iter().all(|other| !hit(placed).intersects(other)));
    assert!(hit(placed).is_contained_within(&view));
}
