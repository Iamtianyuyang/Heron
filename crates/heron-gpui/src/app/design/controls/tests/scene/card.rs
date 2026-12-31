use gpui::{point, px, rgb, size, AppContext, Background, Bounds, Empty, Pixels, Point};

use super::super::Summary;
use super::{Commands, Desk};

fn assert_surface(scene: &Commands, scale: f32, top: f32) -> Bounds<Pixels> {
    let surface = Bounds::new(point(px(0.), px(top)), size(px(180.), px(56.)));
    assert!(scene.quads.iter().any(|quad| {
        quad.background == Background::from(rgb(crate::app::design::tokens::SHEET))
            && quad.bounds == surface.scale(scale)
            && quad
                .content_mask
                .bounds
                .contains(&surface.center().scale(scale))
    }));
    surface
}

impl Desk {
    fn move_to(&mut self, position: Point<Pixels>) {
        self.update(|window, cx| window.simulate_mouse_move(position, cx));
    }

    fn assert_card_transition(&mut self, pointer: Point<Pixels>) {
        let (scene, scale) = self.commands();
        assert_surface(&scene, scale, 7.);
        for (blur, peak) in [(8., 24.), (20., 40.)] {
            let shadow = scene
                .shadows
                .iter()
                .find(|shadow| {
                    !shadow.inset.as_bool() && shadow.blur_radius == px(blur).scale(scale)
                })
                .unwrap();
            assert!(shadow.color.a > 0. && shadow.color.a < peak / 255.);
            if blur == 20. {
                assert_eq!(shadow.shape_bounds.center(), pointer.scale(scale));
                assert!(shadow.content_mask.bounds.contains(&pointer.scale(scale)));
            }
        }
    }

    fn assert_card(&mut self, resting_top: f32, pointer: Option<Point<Pixels>>) {
        let (scene, scale) = self.commands();
        let top = if pointer.is_some() {
            resting_top - 2.
        } else {
            resting_top
        };
        let surface = assert_surface(&scene, scale, top);
        let outer: Vec<_> = scene
            .shadows
            .iter()
            .filter(|s| !s.inset.as_bool())
            .collect();
        let Some(pointer) = pointer else {
            assert!(outer.is_empty());
            return;
        };
        assert_eq!(outer.len(), 2);
        let glow = outer
            .iter()
            .find(|s| s.blur_radius == px(20.).scale(scale))
            .unwrap();
        assert_eq!(glow.shape_bounds.center(), pointer.scale(scale));
        assert_eq!(glow.shape_bounds.size, size(px(48.), px(48.)).scale(scale));
        assert_eq!(glow.content_mask.bounds, surface.inset(px(4.)).scale(scale));
        assert!(glow.color.a > 0.);
        let lift = outer
            .iter()
            .find(|s| s.blur_radius == px(8.).scale(scale))
            .unwrap();
        assert_eq!(
            lift.shape_bounds,
            (surface + point(px(0.), px(3.))).scale(scale)
        );
    }
}

#[test]
fn glow_follows_the_pointer_and_clears_on_exit() {
    let mut desk = Desk::open(Summary { top: 8. });
    let first = point(px(36.), px(32.));
    let second = point(px(144.), px(44.));
    desk.assert_card(8., None);
    desk.move_to(first);
    assert!(desk.frame(75) > 0);
    desk.assert_card_transition(first);
    assert!(desk.frame(1000) > 0);
    desk.assert_card(8., Some(first));
    desk.move_to(second);
    desk.assert_card(8., Some(second));
    desk.assert_idle();
    desk.move_to(point(px(208.), px(32.)));
    assert!(desk.frame(75) > 0);
    desk.assert_card_transition(second);
    assert!(desk.frame(1000) > 0);
    desk.assert_card(8., None);
    desk.assert_idle();
}

#[test]
fn glow_resumes_at_current_pointer() {
    let mut desk = Desk::open(Summary { top: 8. });
    let first = point(px(36.), px(32.));
    let second = point(px(144.), px(44.));
    desk.move_to(first);
    assert!(desk.frame(45) > 0);
    desk.update(|_, cx| cx.set_reduce_motion(true));
    desk.assert_card(8., None);
    desk.move_to(second);
    desk.frame(16);
    desk.assert_idle();
    desk.update(|_, cx| cx.set_reduce_motion(false));
    assert!(desk.frame(1000) > 0);
    desk.assert_card(8., Some(second));
    desk.move_to(first);
    desk.assert_card(8., Some(first));
    desk.assert_idle();
}

#[test]
fn reactivated_card_uses_the_platform_pointer_without_a_new_move() {
    // TestWindow reports (0, 0) on activation. Keep that point inside the
    // card so an enter event cannot accidentally repair a stale position.
    let mut desk = Desk::open(Summary { top: 0. });
    let first = point(px(36.), px(32.));
    let second = point(px(144.), px(44.));
    desk.move_to(first);
    desk.frame(1000);
    desk.assert_card(0., Some(first));
    let other = desk
        .app
        .open_window(size(px(80.), px(80.)), |_, cx| cx.new(|_| Empty))
        .unwrap();
    desk.app
        .update_window(other.into(), |_, window, _| window.activate_window())
        .unwrap();
    desk.app.run_until_parked();
    assert!(!desk.update(|window, _| window.is_window_active()));
    desk.move_to(second);
    desk.assert_card(0., None);
    desk.assert_idle();
    desk.activate();
    let restored = desk.update(|window, _| window.mouse_position());
    assert_eq!(restored, point(px(0.), px(0.)));
    assert!(desk.frame(1000) > 0);
    desk.assert_card(0., Some(restored));
    desk.assert_idle();
}
