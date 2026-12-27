use super::Route;
use gpui::Path;

pub(super) const MAX_PATHS: usize = 256;

#[derive(Clone, PartialEq)]
pub(super) struct Curve {
    route: Route,
    width: f32,
}

impl Curve {
    pub(super) fn routed(route: Route, width: f32) -> Self {
        Self { route, width }
    }

    pub(super) fn build(&self) -> Option<Path> {
        self.route.build(self.width, false)
    }
}

#[derive(Default)]
pub(in crate::app::reading_pair::anchors) struct WirePaths {
    slots: Vec<(Curve, Path)>,
    pub(super) layer: Option<gpui::Entity<super::overlay::WireLayer>>,
}

impl WirePaths {
    pub(super) fn matching(&self, index: usize, curve: &Curve) -> Option<&Path> {
        let (prior, path) = self.slots.get(index)?;
        (prior == curve).then_some(path)
    }

    pub(super) fn get_or_build(
        &mut self,
        index: usize,
        curve: Curve,
        build: impl FnOnce(&Curve) -> Option<Path>,
    ) -> Option<Path> {
        if let Some((prior, path)) = self.slots.get_mut(index) {
            if *prior != curve {
                *path = build(&curve)?;
                *prior = curve;
            }
            return Some(path.clone());
        }
        let path = build(&curve)?;
        if index == self.slots.len() && index < MAX_PATHS {
            self.slots.push((curve, path.clone()));
        }
        Some(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::reading_pair::tests::locked::paired;
    use crate::app::tests::{click, pump_visual_until, setup_pdf_project};
    use gpui::{point, px, Modifiers, MouseButton, TestAppContext};

    fn shape(start: f32, end: f32, width: f32) -> Curve {
        Curve::routed(
            Route::direct(point(px(start), px(42.)), point(px(920.), px(end))),
            width,
        )
    }

    #[test]
    fn reuses_only_identical_endpoints_and_width_in_draw_order() {
        let mut paths = WirePaths::default();
        let mut builds = 0;
        let mut draw = |index, curve: &Curve| {
            paths
                .get_or_build(index, curve.clone(), |key| {
                    builds += 1;
                    key.build()
                })
                .unwrap();
            builds
        };
        let first = &shape(111., 300., 1.25);
        let second = &shape(300., 370., 1.25);
        assert_eq!(draw(0, first), 1);
        assert_eq!(draw(1, second), 2);
        assert_eq!(draw(0, first), 2);
        assert_eq!(draw(1, second), 2);
        assert_eq!(draw(0, second), 3);
        assert_eq!(draw(1, first), 4);
        assert_eq!(draw(0, &shape(300.125, 370., 1.25)), 5);
        assert_eq!(draw(0, &shape(300.125, 370.25, 1.25)), 6);
        assert_eq!(draw(0, &shape(300.125, 370.25, 2.)), 7);
        assert_eq!(draw(1, first), 7);
    }

    #[test]
    fn bounds_slots_without_skipping_overflow_or_retaining_prior_positions() {
        let mut paths = WirePaths::default();
        let first = shape(100., 300., 2.);
        for index in 0..=MAX_PATHS {
            assert!(paths
                .get_or_build(index, first.clone(), Curve::build)
                .is_some());
            assert!(paths
                .get_or_build(0, shape(100. + index as f32, 300., 2.), Curve::build)
                .is_some());
        }
        assert_eq!(paths.slots.len(), MAX_PATHS);
        assert!(paths.get_or_build(0, first.clone(), |_| None).is_none());
        assert!(paths
            .get_or_build(MAX_PATHS, first.clone(), |_| None)
            .is_none());
        assert!(paths.get_or_build(1, first, |_| None).is_some());
    }

    #[test]
    fn dense_drag_rebuilds_only_changed_slots_across_100_wires() {
        let mut paths = WirePaths::default();
        let lines = [
            201, 203, 204, 205, 207, 208, 210, 212, 213, 215, 216, 220, 221, 222,
        ];
        let mut draw = |dx: f32, dy: f32, parent_width| {
            let mut rebuilt = Vec::new();
            for index in 0..100 {
                let (left, top, code, width) = match index {
                    0 => (556. + dx, 426. + dy, 199, 1.25),
                    99 => (634. + dx, 350. + dy, 194, parent_width),
                    _ => {
                        let row = (index - 1) / 7;
                        let column = ((index - 1) % 7) as f32;
                        (
                            156. + 119. * column,
                            528. + 36. * row as f32,
                            lines[row],
                            1.25,
                        )
                    }
                };
                let from = point(px(left), px(top));
                let to = point(px(972.), px(310. + 20. * (code - 194) as f32));
                let curve = Curve::routed(Route::direct(from, to), width);
                paths
                    .get_or_build(index, curve, |key| {
                        rebuilt.push(index);
                        key.build()
                    })
                    .unwrap();
            }
            assert_eq!(paths.slots.len(), 100);
            rebuilt
        };
        assert_eq!(draw(0., 0., 2.), (0..100).collect::<Vec<_>>());
        for (dx, dy) in [(0., 1.), (1., 2.), (0., 1.), (0., 0.), (-1., 0.), (0., 0.)] {
            assert_eq!(draw(dx, dy, 2.), [0, 99]);
            assert!(draw(dx, dy, 2.).is_empty());
        }
        assert_eq!(draw(0., 0., 1.25), [99]);
        assert!(draw(0., 0., 1.25).is_empty());
        assert_eq!(draw(0., 0., 2.), [99]);
    }

    #[gpui::test]
    fn caches_four_visible_wires_only_until_escape_or_release(cx: &mut TestAppContext) {
        let fixture = setup_pdf_project(false);
        let (app, view, _) = paired(cx, &fixture);
        let origin = view.debug_bounds("pdf-page").unwrap().origin;
        let at = |left, top| origin + point(px(left), px(top));
        for index in 0..4 {
            let top = 115. + 120. * index as f32;
            view.simulate_mouse_down(at(120., top), MouseButton::Left, Modifiers::none());
            let corner = at(390., top + 85.);
            view.simulate_mouse_move(corner, Some(MouseButton::Left), Modifiers::none());
            view.simulate_mouse_up(corner, MouseButton::Left, Modifiers::none());
            view.run_until_parked();
            click(view, "desk-connect");
            pump_visual_until(view, &app, |app| app.page_links().count() == index + 1);
        }
        let cases = [
            ("desk-lines-all", 4, true, 10.),
            ("desk-lines-hidden", 0, false, 10.),
            ("desk-lines-all", 4, false, -10.),
        ];
        for (mode, expected, cancel, delta) in cases {
            click(view, "desk-lines");
            click(view, mode);
            pump_visual_until(view, &app, |app| {
                !app.session.as_ref().unwrap().preferences_pending()
            });
            // Moving the frame can change the blank gap and relocate the grip.
            // Start each gesture at the control actually painted this frame.
            let start = view.update(|window, cx| app.read(cx).painted_move_grip(window));
            let target = start + point(px(delta), px(delta));
            view.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
            view.simulate_mouse_move(target, Some(MouseButton::Left), Modifiers::none());
            view.run_until_parked();
            app.read_with(&*view, |app, _| {
                assert_eq!(
                    app.frame_wire_paths()
                        .expect("drag entered the path cache")
                        .borrow()
                        .slots
                        .len(),
                    expected
                );
                app.assert_drag_ports_match(4, 0);
            });
            if cancel {
                view.simulate_keystrokes("escape");
                app.read_with(&*view, |app, _| {
                    assert!(app.frame_wire_paths().is_none());
                    assert!(app.frame_paper_ports().is_none());
                });
            }
            view.simulate_mouse_up(target, MouseButton::Left, Modifiers::none());
            view.run_until_parked();
            app.read_with(&*view, |app, _| {
                assert!(app.frame_wire_paths().is_none());
                assert!(app.frame_paper_ports().is_none());
            });
            pump_visual_until(view, &app, |app| !app.paper_box_active());
        }
    }
}
