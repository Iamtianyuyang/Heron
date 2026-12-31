use super::*;
use crate::app::reading_pair::tests::locked::paired;
use crate::app::tests::{click, pump_visual_until, setup_pdf_project, Fixture};
use gpui::{Modifiers, TestAppContext, VisualTestContext};

mod editor_cache;
mod interaction;
mod writer;

fn at(left: f32, top: f32) -> Point<Pixels> {
    point(px(left), px(top))
}

fn drag(view: &mut VisualTestContext, start: Point<Pixels>, end: Point<Pixels>) {
    drag_with(view, start, end, Modifiers::none());
}

fn drag_with(
    view: &mut VisualTestContext,
    start: Point<Pixels>,
    end: Point<Pixels>,
    modifiers: Modifiers,
) {
    view.simulate_mouse_down(start, MouseButton::Left, modifiers);
    view.simulate_mouse_move(end, Some(MouseButton::Left), modifiers);
    view.run_until_parked();
}

fn release(view: &mut VisualTestContext, end: Point<Pixels>) {
    view.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
}

fn boxes(app: &HeronApp) -> Vec<(String, PageArea, u32)> {
    let mut values = app
        .page_links()
        .map(|(area, link, color)| (link.region_id.clone().unwrap(), area.clone(), color))
        .collect::<Vec<_>>();
    values.sort_by_key(|(_, area, _)| std::cmp::Reverse(area.right - area.left));
    values
}

fn revision(app: &HeronApp) -> u64 {
    app.session.as_ref().unwrap().state().registry_revision
}

/// The move grip the app paints for this frame, wherever placement put it.
fn grip_at(app: &Entity<HeronApp>, view: &VisualTestContext, area: &PageArea) -> Point<Pixels> {
    app.read_with(view, |app, _| {
        let layout = app
            .reading_pair
            .as_ref()
            .unwrap()
            .anchors
            .layout
            .get()
            .unwrap();
        super::geometry::Handle::controls(app, screen_of(app, area), layout)[0]
            .1
            .center()
    })
}

fn screen_of(app: &HeronApp, area: &PageArea) -> Bounds<Pixels> {
    app.reading_pair
        .as_ref()
        .unwrap()
        .anchors
        .layout
        .get()
        .unwrap()
        .area(area)
}

fn nested_frames<'a>(
    cx: &'a mut TestAppContext,
    fixture: &Fixture,
) -> (Entity<HeronApp>, &'a mut VisualTestContext) {
    let (app, view, _) = paired(cx, fixture);
    let origin = view.debug_bounds("pdf-page").unwrap().origin;
    for (index, (start, end)) in [
        (at(120., 115.), at(390., 290.)),
        (at(150., 145.), at(360., 270.)),
        (at(210., 170.), at(300., 225.)),
    ]
    .into_iter()
    .enumerate()
    {
        let modifiers = if index == 0 {
            Modifiers::none()
        } else {
            Modifiers {
                shift: true,
                ..Modifiers::none()
            }
        };
        drag_with(view, origin + start, origin + end, modifiers);
        release(view, origin + end);
        click(view, "desk-connect");
        app.read_with(&*view, |app, _| {
            assert_eq!(boxes(app).len(), index + 1, "{}", app.status.message)
        });
    }
    (app, view)
}

#[gpui::test]
fn neighboring_nested_blocks_restart_their_numbers_but_never_share_a_cue(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    let origin = view.debug_bounds("pdf-page").unwrap().origin;
    for (index, (y, child)) in [(98., false), (126., true), (288., false), (322., true)]
        .into_iter()
        .enumerate()
    {
        app.update_in(view, |app, _, cx| {
            app.jump_to_source_line((index + 1) as u32, cx)
        });
        view.run_until_parked();
        let start = origin + at(if child { 152. } else { 120. }, y);
        let end = start + if child { at(88., 30.) } else { at(266., 125.) };
        drag_with(
            view,
            start,
            end,
            Modifiers {
                shift: child,
                ..Modifiers::none()
            },
        );
        release(view, end);
        click(view, "desk-connect");
        pump_visual_until(view, &app, |a| {
            !a.paper_box_active() && a.page_links().count() == index + 1
        });
    }
    let children = app.read_with(&*view, |app, _| {
        let mut children = Vec::new();
        for (_, link, _) in app.page_links() {
            if let Some(label) = app.reading_label(&link.id) {
                assert!(
                    app.parameter_mark(&link.id).is_none(),
                    "a block keeps its edit semantics"
                );
                assert_eq!(label.number, 1);
                assert!(app.drawn_wire(&link.id).is_empty());
                children.push((link.id.clone(), label));
            } else {
                assert!(!app.drawn_wire(&link.id).is_empty());
            }
        }
        assert_eq!(children.len(), 2);
        assert_ne!(children[0].1.key, children[1].1.key);
        assert_ne!(children[0].1.tone, children[1].1.tone);
        children
    });
    for (id, _) in children {
        for paper in [true, false] {
            let center = app.read_with(&*view, |a, _| a.drawn_marker(&id, paper).unwrap().center());
            view.simulate_click(center, Modifiers::none());
            view.run_until_parked();
            app.read_with(&*view, |a, _| {
                assert_eq!(a.selected_link.as_ref(), Some(&id));
                let cue = a
                    .reading_pair
                    .as_ref()
                    .unwrap()
                    .anchors
                    .cue
                    .as_ref()
                    .unwrap();
                assert_eq!((&cue.0, cue.2), (&id, paper));
                assert!(a.drawn_wire(&id).is_empty());
            });
        }
    }
}

#[gpui::test]
fn starting_a_box_clears_only_the_previous_paper_cancellation(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, start) = paired(cx, &fixture);
    let end = start + at(100., 60.);
    drag(view, start, end);
    view.simulate_keystrokes("escape");
    release(view, end);
    app.read_with(&*view, |app, _| {
        assert!(app.status.tone == Tone::PaperCancelled);
        assert_eq!(app.status.message, "已取消操作");
    });
    drag(view, start, end);
    app.read_with(&*view, |app, _| {
        assert!(app.paper_gesture_active());
        assert!(app.status.tone == Tone::Info);
        assert_eq!(app.status.message, Status::ready().message);
    });
    for tone in [Tone::Info, Tone::Warn, Tone::Error, Tone::EditorSaved] {
        view.simulate_keystrokes("escape");
        release(view, end);
        app.update_in(view, |app, _, _| {
            app.status = Status {
                tone: tone.clone(),
                message: "已取消操作".into(),
            };
        });
        drag(view, start, end);
        app.read_with(&*view, |app, _| {
            assert!(app.paper_gesture_active());
            assert!(app.status.tone == tone);
            assert_eq!(app.status.message, "已取消操作");
        });
    }
    view.simulate_keystrokes("escape");
    release(view, end);
}

#[gpui::test]
fn nested_box_drag_preview_cancel_commit_and_history(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view) = nested_frames(cx, &fixture);
    let page = view.debug_bounds("pdf-page").unwrap();
    let (original, initial) = app.read_with(&*view, |app, _| {
        let boxes = boxes(app);
        let file = &app.session.as_ref().unwrap().registry().file;
        for pair in boxes.windows(2) {
            let child = file
                .regions
                .iter()
                .find(|region| region.id == pair[1].0)
                .unwrap();
            assert_eq!(child.parent_id.as_ref(), Some(&pair[0].0));
            assert_ne!(pair[0].2, pair[1].2);
        }
        (boxes, revision(app))
    });
    // The page reflows with the window, so every press comes from the frames
    // this document actually draws instead of absolute page points.
    let frame = |index: usize| app.read_with(&*view, |app, _| screen_of(app, &original[index].1));
    let frames = [frame(0), frame(1), frame(2)];
    for (index, position) in [
        (0, frames[0].origin + at(15., 30.)),
        (2, frames[2].center()),
        (0, frames[0].origin + at(15., 130.)),
    ] {
        view.simulate_click(position, Modifiers::none());
        view.run_until_parked();
        app.read_with(&*view, |app, _| {
            assert_eq!(app.selected_region.as_ref(), Some(&original[index].0))
        });
    }
    let handle = grip_at(&app, view, &original[0].1);
    let destination = handle + at(40., 65.);
    drag(view, handle, destination);
    let preview = app.read_with(&*view, |app, _| {
        let updated = boxes(app);
        let file = &app.session.as_ref().unwrap().registry().file;
        assert!(app.frame_drag().is_some());
        assert!(app.paper_gesture_active());
        assert_eq!(revision(app), initial);
        for ((id, area, _), (_, before, _)) in updated.iter().zip(&original) {
            let persisted = file.regions.iter().find(|region| &region.id == id).unwrap();
            assert_eq!(persisted.theory.area.as_ref(), Some(before));
            assert_eq!(
                area.left - before.left,
                (px(40.) / page.size.width * UNIT).round() as u32
            );
            assert_eq!(
                area.bottom - before.bottom,
                (px(65.) / page.size.height * UNIT).round() as u32
            );
        }
        updated
    });
    view.simulate_keystrokes("escape");
    release(view, destination);
    app.read_with(&*view, |app, _| {
        assert_eq!(boxes(app), original);
        assert_eq!(revision(app), initial);
        assert!(app.status.tone == Tone::PaperCancelled);
    });
    drag(view, handle, destination);
    app.read_with(&*view, |app, _| {
        assert!(app.frame_drag().is_some());
        assert!(app.status.tone == Tone::Info);
        assert_eq!(app.status.message, Status::ready().message);
    });
    release(view, destination);
    pump_visual_until(view, &app, |app| !app.paper_box_active());
    app.read_with(&*view, |app, _| {
        assert_eq!(revision(app), initial + 1, "{}", app.status.message);
        assert_eq!(boxes(app), preview);
    });
    click(view, "btn-undo");
    app.read_with(&*view, |app, _| assert_eq!(boxes(app), original));
    click(view, "btn-redo");
    app.read_with(&*view, |app, _| assert_eq!(boxes(app), preview));
    let corner = app
        .read_with(&*view, |app, _| screen_of(app, &preview[0].1))
        .origin;
    let inner = corner + at(105., 75.);
    drag(view, corner, inner);
    release(view, inner);
    pump_visual_until(view, &app, |app| !app.paper_box_active());
    app.read_with(&*view, |app, _| {
        let resized = boxes(app);
        assert_eq!(
            resized[0].1.left, preview[1].1.left,
            "{}",
            app.status.message
        );
        assert_eq!(resized[0].1.top, preview[1].1.top);
        assert_eq!(resized[0].1.right, preview[0].1.right);
        assert_eq!(resized[1..], preview[1..]);
    });
    let inner = app.read_with(&*view, |app, _| screen_of(app, &preview[2].1));
    view.simulate_click(inner.center(), Modifiers::none());
    view.run_until_parked();
    let handle = grip_at(&app, view, &preview[2].1);
    let end = app.read_with(&*view, |app, _| {
        let parent = screen_of(app, &preview[1].1);
        point(parent.right() + px(120.), parent.bottom() + px(120.))
    });
    drag(view, handle, end);
    app.read_with(&*view, |app, _| {
        let moved = boxes(app);
        assert_eq!(moved[2].1.right, moved[1].1.right);
        assert_eq!(moved[2].1.bottom, moved[1].1.bottom);
    });
    view.simulate_resize(size(px(1440.), px(900.)));
    release(view, end);
    app.read_with(&*view, |app, _| {
        assert_eq!(boxes(app)[2], preview[2]);
        assert!(!app.paper_box_active());
    });
}
