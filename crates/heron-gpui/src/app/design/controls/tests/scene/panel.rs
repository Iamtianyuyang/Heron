use gpui::{
    point, px, rgb, size, Bounds, Hsla, MouseButton, MouseDownEvent, MouseUpEvent, PlatformInput,
};

use super::super::{tokens, TextToolbar, Toolbar};
use super::Desk;

impl Desk {
    fn assert_panel(&mut self, factor: f32, alpha: f32, colors: [u32; 2]) {
        let (scene, scale) = self.commands();
        assert_eq!(scene.sprites.len(), 2);
        assert_ne!(scene.sprites[0].tile, scene.sprites[1].tile);
        let expected = Bounds::new(point(px(0.), px(0.)), size(px(32.), px(32.))).scale(scale);
        for color in colors {
            let sprite = scene
                .sprites
                .iter()
                .find(|sprite| sprite.color == Hsla::from(rgb(color)).opacity(alpha))
                .expect("missing plate or icon");
            assert_eq!(sprite.bounds, expected);
            assert_eq!(expected.intersect(&sprite.content_mask.bounds), expected);
            let matrix = sprite.transformation;
            assert_eq!(matrix.rotation_scale, [[factor, 0.], [0., factor]]);
            let center = expected.center();
            for (coordinate, translation) in
                [center.x.0, center.y.0].into_iter().zip(matrix.translation)
            {
                assert!((factor * coordinate + translation - coordinate).abs() < 0.001);
            }
        }
    }

    fn press_edge(&mut self, down: bool) {
        // Inside the 32px hitbox, outside the pressed face's 31.68px right edge.
        let position = point(px(31.9), px(16.));
        let event = if down {
            PlatformInput::MouseDown(MouseDownEvent {
                button: MouseButton::Left,
                position,
                click_count: 1,
                ..Default::default()
            })
        } else {
            PlatformInput::MouseUp(MouseUpEvent {
                button: MouseButton::Left,
                position,
                click_count: 1,
                ..Default::default()
            })
        };
        self.update(|window, cx| window.dispatch_event(event, cx));
    }
}

#[test]
fn panel_paints_both_layers_about_the_fixed_hit_center() {
    let mut desk = Desk::open(Toolbar {
        enabled: true,
        activations: 0,
    });
    let normal = [tokens::BG, tokens::TEXT];
    let expanded = [tokens::ACCENT_SOFT, tokens::ACCENT];
    desk.assert_panel(1., 1., normal);
    desk.press_edge(true);
    assert!(desk.frame(1000) > 0);
    desk.assert_panel(0.98, 1., normal);
    desk.assert_idle();
    desk.press_edge(false);
    desk.frame(1000);
    desk.assert_panel(1., 1., expanded);
    desk.press_edge(true);
    assert!(desk.frame(45) > 0);
    desk.update(|_, cx| cx.set_reduce_motion(true));
    desk.assert_panel(1., 0.78, expanded);
    desk.frame(16);
    desk.assert_idle();
    desk.press_edge(false);
    desk.assert_panel(1., 1., normal);
    desk.update(|_, cx| cx.set_reduce_motion(false));
    desk.assert_panel(1., 1., normal);
    desk.assert_idle();
}

#[test]
fn text_button_scales_only_the_plate_and_stops_at_rest() {
    let toolbar = TextToolbar {
        target: Some("save"),
        ..Default::default()
    };
    let activations = toolbar.activations.clone();
    let label = toolbar.label.clone();
    let mut desk = Desk::open(toolbar);
    let initial = label.get().unwrap();
    assert!(initial.size.width > px(0.) && initial.size.width < px(32.));
    let plate = |desk: &mut Desk| {
        let (scene, scale) = desk.commands();
        assert_eq!(label.get(), Some(initial));
        let tint = Hsla::from(rgb(tokens::ACCENT));
        let sprite = scene
            .sprites
            .iter()
            .find(|sprite| sprite.color == tint.opacity(sprite.color.a))?;
        assert_eq!(sprite.color, tint.opacity(0.14));
        let expected = Bounds::new(point(px(0.), px(0.)), size(px(32.), px(28.))).scale(scale);
        assert_eq!(sprite.bounds, expected);
        let matrix = sprite.transformation;
        let factor = matrix.rotation_scale[0][0];
        assert_eq!(matrix.rotation_scale, [[factor, 0.], [0., factor]]);
        let center = expected.center();
        for (coordinate, translation) in
            [center.x.0, center.y.0].into_iter().zip(matrix.translation)
        {
            assert!((factor * coordinate + translation - coordinate).abs() < 0.001);
        }
        Some(factor)
    };
    assert_eq!(plate(&mut desk), None);
    desk.press_edge(true);
    assert!(desk.frame(45) > 0);
    let factor = plate(&mut desk).unwrap();
    assert!(factor > 0.98 && factor < 1.);
    desk.frame(1000);
    assert_eq!(plate(&mut desk), Some(0.98));
    desk.assert_idle();
    desk.press_edge(false);
    assert_eq!(activations.get(), 1);
    desk.frame(1000);
    assert_eq!(plate(&mut desk), None);
    desk.assert_idle();
    desk.press_edge(true);
    assert!(desk.frame(45) > 0);
    desk.update(|_, cx| cx.set_reduce_motion(true));
    assert_eq!(plate(&mut desk), Some(1.));
    desk.frame(16);
    desk.assert_idle();
    desk.press_edge(false);
    assert_eq!(activations.get(), 2);
    assert_eq!(plate(&mut desk), None);
    desk.assert_idle();
}
