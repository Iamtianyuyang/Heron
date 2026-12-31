use super::*;
use crate::app::reading_pair::anchors::motion::tests::{assert_idle, frame};
use crate::app::reading_pair::{drag_box, tests::locked::paired};
use crate::app::tests::{click, pump_visual_until, setup_pdf_project};
use gpui::{Modifiers, TestAppContext, VisualTestContext};

impl HeronApp {
    pub(in crate::app::reading_pair) fn painted_move_grip(
        &self,
        window: &mut Window,
    ) -> Point<Pixels> {
        let layout = self
            .reading_pair
            .as_ref()
            .unwrap()
            .anchors
            .layout
            .get()
            .unwrap();
        let (area, _, _) = self
            .controls_frame(layout, window)
            .expect("frame with controls");
        let grip = Handle::controls(self, layout.area(area), layout)[0].1;
        assert!(matches!(
            self.frame_handle_at(layout, grip.center()),
            Some((Handle::Move, ..))
        ));
        let scaled = grip.scale(window.scale_factor());
        let quads = window.painted_quads();
        assert!(
            quads
                .iter()
                .any(|quad| quad.bounds.size == scaled.size
                    && quad.bounds.contains(&scaled.center())),
            "expected {scaled:?}, painted {:?}",
            quads
                .iter()
                .filter(|q| q.bounds.size == scaled.size)
                .map(|q| q.bounds)
                .collect::<Vec<_>>()
        );
        eprintln!("move target {:?}", grip.center());
        grip.center()
    }

    pub(in crate::app::reading_pair) fn check_flash_controls(&self) -> Point<Pixels> {
        let pair = self.reading_pair.as_ref().unwrap();
        let layout = pair.anchors.layout.get().unwrap();
        let (area, _, _) = self.selected_frame(layout).unwrap();
        let frame = layout.area(area);
        let pdf = self.document.as_ref().unwrap().pdf.as_ref().unwrap();
        let image = pdf.pages.get(&pdf.current_page).unwrap();
        let controls = Handle::controls(self, frame, layout);
        for (handle, bounds) in &controls {
            if matches!(handle, Handle::Corner { .. }) {
                continue;
            }
            assert!(
                pair.anchors
                    .ink
                    .borrow_mut()
                    .blank_band(image, layout.page, *bounds),
                "control at {bounds:?} masks printed text in {frame:?}"
            );
            assert!(hit(*bounds).size.height >= px(12.));
            assert!(self.handle_at(layout, area, bounds.center()) == Some(*handle));
        }
        controls[0].1.center()
    }
}

fn grip_visible(view: &mut VisualTestContext, grip: Point<Pixels>) -> bool {
    view.update(|window, _| {
        let scale = window.scale_factor();
        window.painted_quads().iter().any(|quad| {
            quad.bounds.contains(&grip.scale(scale))
                && quad.bounds.size == size(px(24.), px(10.)).scale(scale)
        })
    })
}

#[gpui::test]
fn reduced_motion_finishes_the_held_grip_without_restarting_it(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    drag_box(view);
    click(view, "desk-connect");
    pump_visual_until(view, &app, |app| !app.paper_box_active());
    frame(view, 1000);
    let grip = app.read_with(&*view, |app, _| {
        let anchors = &app.reading_pair.as_ref().unwrap().anchors;
        let layout = anchors.layout.get().unwrap();
        let (area, _, _) = app.page_links().next().unwrap();
        Handle::controls(app, layout.area(area), layout)[0]
            .1
            .center()
    });
    let opacity = |view: &mut VisualTestContext| {
        view.update(|window, _| {
            let scale = window.scale_factor();
            window
                .painted_quads()
                .into_iter()
                .find(|quad| {
                    quad.bounds.contains(&grip.scale(scale))
                        && quad.bounds.size == size(px(24.), px(10.)).scale(scale)
                })
                .unwrap()
                .background
                .as_solid()
                .unwrap()
                .a
        })
    };
    view.simulate_mouse_down(grip, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    assert!(frame(view, 35) > 0);
    let amount = (180. + 75. * motion::ease(0.35)) as u32;
    assert!((opacity(view) - amount as f32 / 255.).abs() < 0.005);
    for reduced in [true, false] {
        view.update(|_, cx| cx.set_reduce_motion(reduced));
        view.run_until_parked();
        assert_eq!(opacity(view), 1.);
        assert!(app.read_with(&*view, |app, _| app.frame_drag().is_some()));
        frame(view, 0);
        assert_idle(view);
    }
    view.simulate_keystrokes("escape");
    view.simulate_mouse_up(grip, MouseButton::Left, Modifiers::none());
    assert!(app.read_with(&*view, |app, _| !app.paper_box_active()));
}

#[gpui::test]
fn settled_frame_fades_without_changing_the_saved_area(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    drag_box(view);
    click(view, "desk-connect");
    pump_visual_until(view, &app, |app| !app.paper_box_active());
    frame(view, 1000);
    let saved = app.update_in(view, |app, _, cx| {
        let region: Arc<str> = app.selected_region.as_deref().unwrap().into();
        let anchors = &mut app.reading_pair.as_mut().unwrap().anchors;
        let now = cx.background_executor().now();
        anchors
            .motion
            .confirm_frame(anchors.motion.epoch, region, now);
        let layout = anchors.layout.get().unwrap();
        cx.notify();
        let (area, _, _) = app.page_links().next().unwrap();
        layout.area(area)
    });
    view.run_until_parked();
    assert!(frame(view, 77) > 0);
    view.update(|window, _| {
        let scale = window.scale_factor();
        let inner = saved.dilate(px(0.5)).scale(scale);
        let outer = saved.dilate(px(2.5)).scale(scale);
        let quads = window.painted_quads();
        let halo = quads
            .iter()
            .find(|quad| {
                inner.is_contained_within(&quad.bounds) && quad.bounds.is_contained_within(&outer)
            })
            .unwrap();
        assert!((0.003..0.03).contains(&halo.border_color.a));
    });
    frame(view, 78);
    assert_idle(view);
    app.read_with(&*view, |app, _| {
        let anchors = &app.reading_pair.as_ref().unwrap().anchors;
        let (area, _, _) = app.page_links().next().unwrap();
        assert_eq!(anchors.layout.get().unwrap().area(area), saved);
    });
}

#[gpui::test]
fn selected_pair_shows_persistent_controls_until_selection_clears(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    drag_box(view);
    click(view, "desk-connect");
    pump_visual_until(view, &app, |app| !app.paper_box_active());
    let (frame, code, color, grip) = app.read_with(&*view, |app, _| {
        let pair = app.reading_pair.as_ref().unwrap();
        let layout = pair.anchors.layout.get().unwrap();
        let (area, link, color) = app.page_links().next().unwrap();
        assert_eq!(app.selected_link.as_ref(), Some(&link.id));
        let frame = layout.area(area);
        let grip = Handle::controls(app, frame, layout)[0].1.center();
        assert!(!app.hits_adjustment(layout, frame.center()));
        assert!(!app.hits_adjustment(layout, point(grip.x - px(18.), grip.y)));
        assert!(app.hits_adjustment(layout, grip));
        assert!(app.hits_adjustment(layout, point(frame.left(), frame.top())));
        let code = app.visible_code_bounds(&link.code).unwrap();
        (frame, code, color, grip)
    });
    view.simulate_mouse_move(code.center(), None, Modifiers::none());
    assert!(grip_visible(view, grip));
    view.update(|window, _| {
        let quads = window.painted_quads();
        let scale = window.scale_factor();
        for bounds in [frame, code] {
            let stripe = point(bounds.left() + px(1.), bounds.center().y).scale(scale);
            let quad = quads
                .iter()
                .find(|quad| {
                    quad.bounds.contains(&bounds.center().scale(scale))
                        && quad.content_mask.bounds.contains(&stripe)
                        && quad.border_color == gpui::Hsla::from(rgba((color << 8) | 0xda))
                })
                .expect("missing linked region");
            assert_eq!(quad.border_widths.left, px(2.).scale(scale));
            assert_eq!(quad.border_widths.top, px(1.).scale(scale));
            assert_eq!(quad.border_widths.right, px(1.).scale(scale));
            assert_eq!(quad.border_widths.bottom, px(1.).scale(scale));
        }
    });
    for position in [frame.center(), point(grip.x - px(18.), grip.y), grip] {
        view.simulate_mouse_move(position, None, Modifiers::none());
        assert!(grip_visible(view, grip));
    }
    view.simulate_mouse_move(code.center(), None, Modifiers::none());
    assert!(grip_visible(view, grip));
    view.simulate_mouse_down(grip, MouseButton::Left, Modifiers::none());
    assert!(app.read_with(&*view, |app, _| app.frame_drag().is_some()));
    assert!(grip_visible(view, grip));
    view.simulate_keystrokes("escape");
    view.simulate_mouse_up(grip, MouseButton::Left, Modifiers::none());
    assert!(app.read_with(&*view, |app, _| !app.paper_box_active()));
    assert!(grip_visible(view, grip));
    app.update_in(view, |app, _, cx| {
        assert!(app.clear_block_selection(cx));
    });
    view.run_until_parked();
    // S3：未选中的框在悬停时也出把手，所以指针还压在把手上时它是可见的。
    assert!(grip_visible(view, grip));
    view.simulate_mouse_move(code.center(), None, Modifiers::none());
    assert!(!grip_visible(view, grip));
}
