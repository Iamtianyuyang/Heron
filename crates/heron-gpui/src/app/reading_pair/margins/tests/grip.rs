use super::writer::note;
use super::*;
use crate::app::reading_pair::tests::locked::{paired, with_busy_writer, PAPER};
use gpui::{InputEvent, VisualTestContext};

mod focus;

fn grip(view: &mut VisualTestContext, card: &'static str) {
    let bounds = view.debug_bounds(card).unwrap();
    let target = point(bounds.left() + px(12.), bounds.center().y);
    view.simulate_click(target, Modifiers::none());
    view.run_until_parked();
}

fn begin_drag(view: &mut VisualTestContext, card: &'static str) -> Point<Pixels> {
    let start = view.debug_bounds(card).unwrap().center();
    let moved = start + point(px(32.), px(44.));
    view.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    view.simulate_mouse_move(moved, Some(MouseButton::Left), Modifiers::none());
    view.run_until_parked();
    assert_ne!(view.debug_bounds(card).unwrap().center(), start);
    moved
}

#[gpui::test]
fn grip_arrows_move_eight_or_twenty_four_pixels_in_a_narrow_window(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    view.simulate_resize(size(px(1150.), px(696.)));
    view.run_until_parked();
    let (_, card) = note(&app, view);
    let initial = view.debug_bounds(card).unwrap();
    grip(view, card);
    view.simulate_keystrokes("down shift-right");
    view.run_until_parked();
    let delta = view.debug_bounds(card).unwrap().origin - initial.origin;
    assert!((delta.y - px(8.)).abs() <= px(1.), "{delta:?}");
    assert!((delta.x - px(24.)).abs() <= px(1.), "{delta:?}");
    app.read_with(&*view, |app, _| {
        assert!(!app.editing_paper_note());
        assert_eq!(app.session.as_ref().unwrap().state().registry_revision, 5);
    });
}

#[gpui::test]
fn grip_home_removes_only_manual_placement_and_can_be_undone(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    let (id, card) = note(&app, view);
    let initial = view.debug_bounds(card).unwrap();
    let moved = begin_drag(view, card);
    view.simulate_mouse_up(moved, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    let saved = view.debug_bounds(card).unwrap();
    grip(view, card);
    view.simulate_keystrokes("home home");
    view.run_until_parked();
    assert_eq!(view.debug_bounds(card), Some(initial));
    app.read_with(&*view, |app, _| {
        let session = app.session.as_ref().unwrap();
        assert_eq!(session.state().registry_revision, 5);
        assert!(session.margin_position(PAPER, &position_key(&id)).is_none());
        assert_eq!(app.page_links().next().unwrap().1.note, "检查参数");
        assert!(!app.editing_paper_note());
    });
    click(view, "btn-undo");
    assert_eq!(view.debug_bounds(card), Some(saved));
    click(view, "btn-redo");
    assert_eq!(view.debug_bounds(card), Some(initial));
}

fn cancel_drag(cx: &mut TestAppContext, reason: &str) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    view.update(|window, _| window.activate_window());
    view.run_until_parked();
    let (_, card) = note(&app, view);
    let initial = view.debug_bounds(card).unwrap();
    let moved = begin_drag(view, card);
    assert!(app.read_with(&*view, |app, _| app.paper_gesture_active()));
    let release = match reason {
        "deactivate" => {
            view.deactivate_window();
            moved
        }
        "resize" => {
            view.simulate_resize(size(px(1440.), px(900.)));
            moved
        }
        _ => point(px(-50.), moved.y),
    };
    view.run_until_parked();
    if release == moved {
        assert!(!app.read_with(&*view, |app, _| app.paper_gesture_active()));
    }
    view.simulate_mouse_up(release, MouseButton::Left, Modifiers::none());
    view.simulate_resize(size(px(1920.), px(1080.)));
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert!(!app.paper_gesture_active());
        assert!(!app.editing_paper_note());
        let session = app.session.as_ref().unwrap();
        assert_eq!(session.state().registry_revision, 3);
        assert!(session.margin_positions().is_empty());
    });
    assert_eq!(view.debug_bounds(card), Some(initial));
}

#[gpui::test]
fn window_deactivation_cancels_the_drag_before_release(cx: &mut TestAppContext) {
    cancel_drag(cx, "deactivate");
}

#[gpui::test]
fn window_resize_cancels_the_drag_before_release(cx: &mut TestAppContext) {
    cancel_drag(cx, "resize");
}

#[gpui::test]
fn outside_window_release_cancels_the_drag_without_history(cx: &mut TestAppContext) {
    cancel_drag(cx, "outside");
}

#[gpui::test]
fn reset_and_repeated_keys_share_the_same_ordered_preview(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    let (_, card) = note(&app, view);
    let initial = view.debug_bounds(card).unwrap();
    grip(view, card);
    with_busy_writer(&fixture, view, &app, |view, _| {
        for (key, offset) in [
            ("home", 0.),
            ("down", 8.),
            ("home", 0.),
            ("home", 0.),
            ("shift-down", 24.),
        ] {
            view.update(|window, cx| {
                window.dispatch_keystroke(gpui::Keystroke::parse(key).unwrap(), cx);
                window.draw(cx).clear(cx);
            });
            let delta = view.debug_bounds(card).unwrap().top() - initial.top();
            assert!((delta - px(offset)).abs() <= px(1.), "{key}: {delta:?}");
        }
        app.read_with(&*view, |app, _| {
            assert!(app.margin_write_pending());
            assert!(app.session.as_ref().unwrap().margin_positions().is_empty());
        });
    });
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert!(!app.margin_write_pending());
        assert_eq!(app.session.as_ref().unwrap().state().registry_revision, 6);
    });
    click(view, "btn-undo");
    assert_eq!(view.debug_bounds(card), Some(initial));
    click(view, "btn-undo");
    let delta = view.debug_bounds(card).unwrap().top() - initial.top();
    assert!((delta - px(8.)).abs() <= px(1.));
}

#[gpui::test]
fn zoomed_grip_releases_keys_to_the_editor_and_respects_composition(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    let (_, card) = note(&app, view);
    click(view, "pdf-zoom-in");
    app.update_in(view, |app, _, cx| {
        let scroll = app.paired_pdf_scroll().unwrap();
        scroll.set_offset(point(-scroll.max_offset().x, px(0.)));
        cx.notify();
    });
    view.run_until_parked();
    let initial = view.debug_bounds(card).unwrap();
    grip(view, card);
    view.simulate_keystrokes("down");
    view.run_until_parked();
    let saved = view.debug_bounds(card).unwrap();
    assert!((saved.top() - initial.top() - px(8.)).abs() <= px(1.));
    app.update_in(view, |app, window, cx| {
        window.focus(&app.editor_focus, cx);
        app.jump_to_source_line(4, cx);
    });
    view.simulate_keystrokes("home down");
    view.run_until_parked();
    app.update_in(view, |app, window, _| {
        assert!(app.editor_focus.is_focused(window));
        assert_eq!(app.editor_cursor_position().unwrap().line, 4);
        app.editor_marked_range = Some(0..1);
    });
    grip(view, card);
    app.update_in(view, |app, window, _| {
        assert!(app.editor_focus.is_focused(window));
        assert_eq!(app.editor_marked_range, Some(0..1));
        app.editor_marked_range = None;
        assert_eq!(app.session.as_ref().unwrap().state().registry_revision, 4);
    });
    assert_eq!(view.debug_bounds(card), Some(saved));
    click(view, card);
    assert!(app.read_with(&*view, |app, _| app.editing_paper_note()));
}

#[gpui::test]
fn home_reflows_a_transferred_region_note_without_deleting_its_summary(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    note(&app, view);
    let region = app.read_with(&*view, |app, _| app.selected_region.clone().unwrap());
    disconnect_link(view);
    click(view, "desk-wire-transfer");
    let retained = Box::leak(format!("paper-note-{region}").into_boxed_str());
    let initial = view.debug_bounds(retained).unwrap();
    grip(view, retained);
    view.simulate_keystrokes("shift-down up right left");
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        let session = app.session.as_ref().unwrap();
        assert!(session
            .margin_position(PAPER, &region_key(&region))
            .is_some());
    });
    view.simulate_keystrokes("home");
    view.run_until_parked();
    assert_eq!(view.debug_bounds(retained), Some(initial));
    app.read_with(&*view, |app, _| {
        let session = app.session.as_ref().unwrap();
        assert!(session.margin_positions().is_empty());
        assert_eq!(app.paper_summaries().next().unwrap().0.summary, "检查参数");
    });
}

#[gpui::test]
fn held_arrow_stops_at_capacity_and_offscreen_grips_ignore_home(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    let (_, card) = note(&app, view);
    for _ in 0..5 {
        click(view, "pdf-zoom-in");
    }
    app.update_in(view, |app, _, cx| {
        app.paired_pdf_scroll()
            .unwrap()
            .set_offset(Point::default());
        cx.notify();
    });
    view.run_until_parked();
    let initial = view.debug_bounds(card).unwrap();
    grip(view, card);
    view.update(|window, cx| {
        for _ in 0..10 {
            let key = gpui::KeyDownEvent {
                keystroke: gpui::Keystroke::parse("down").unwrap(),
                is_held: true,
                prefer_character_input: false,
            };
            window.dispatch_event(key.to_platform_input(), cx);
        }
    });
    view.run_until_parked();
    let delta = view.debug_bounds(card).unwrap().top() - initial.top();
    assert!((delta - px(64.)).abs() <= px(1.));
    app.update_in(view, |app, _, cx| {
        let scroll = app.paired_pdf_scroll().unwrap();
        scroll.set_offset(point(px(0.), -scroll.max_offset().y));
        cx.notify();
    });
    view.run_until_parked();
    assert!(view.debug_bounds(card).is_none());
    view.simulate_keystrokes("home up");
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        let session = app.session.as_ref().unwrap();
        assert_eq!(session.state().registry_revision, 11);
        assert_eq!(session.margin_positions().len(), 1);
    });
}
