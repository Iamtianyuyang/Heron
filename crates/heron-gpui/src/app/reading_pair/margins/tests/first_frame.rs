use super::writer::note;
use super::*;
use crate::app::reading_pair::tests::locked::{paired, PAPER};
use gpui::{InputEvent, MouseDownEvent, VisualTestContext};

fn drag_before_draw(
    app: &Entity<HeronApp>,
    view: &mut VisualTestContext,
    card: &'static str,
    start: Point<Pixels>,
) -> Point<Pixels> {
    let initial = view.debug_bounds(card).unwrap();
    let step = point(px(8.), px(6.));
    let mut position = start;
    view.update(|window, cx| {
        let down = MouseDownEvent {
            position,
            button: MouseButton::Left,
            modifiers: Modifiers::none(),
            click_count: 1,
            first_mouse: false,
        };
        window.dispatch_event(down.to_platform_input(), cx);
        let preview = |cx: &gpui::App| {
            let pair = app.read(cx).reading_pair.as_ref().unwrap();
            pair.margins.drag.as_ref().unwrap().preview
        };
        let origin = preview(cx);
        let page = app.read(cx).paper_page_bounds().unwrap();
        let mut samples = Vec::new();
        for _ in 0..8 {
            position += step;
            let movement = MouseMoveEvent {
                position,
                pressed_button: Some(MouseButton::Left),
                modifiers: Modifiers::none(),
            };
            window.dispatch_event(movement.to_platform_input(), cx);
            samples.push((position - start, preview(cx) - origin));
        }
        for (expected, delta) in samples {
            let actual = point(page.size.width * delta.x, page.size.height * delta.y);
            assert!(
                (actual.x - expected.x).abs() < px(0.1),
                "{actual:?} vs {expected:?}"
            );
            assert!(
                (actual.y - expected.y).abs() < px(0.1),
                "{actual:?} vs {expected:?}"
            );
        }
        window.draw(cx).clear(cx);
    });
    let offset = view.debug_bounds(card).unwrap().origin - initial.origin;
    assert!((offset.x - px(64.)).abs() <= px(1.), "{offset:?}");
    assert!((offset.y - px(48.)).abs() <= px(1.), "{offset:?}");
    app.read_with(&*view, |app, _| {
        assert!(app.paper_gesture_active());
        assert!(!app.margin_write_pending());
        let session = app.session.as_ref().unwrap();
        assert_eq!(session.state().registry_revision, 3);
        assert!(session.margin_positions().is_empty());
    });
    position
}

#[gpui::test]
fn grip_tracks_every_move_before_first_draw_and_commits_once(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    let (id, card) = note(&app, view);
    let initial = view.debug_bounds(card).unwrap();
    let start = initial.origin + point(px(12.), px(20.));
    let end = drag_before_draw(&app, view, card, start);
    let preview = view.debug_bounds(card).unwrap();
    view.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    let settled = view.debug_bounds(card).unwrap();
    assert!(
        (settled.origin.x - preview.origin.x).abs() <= px(1.),
        "{settled:?} vs {preview:?}"
    );
    assert!(
        (settled.origin.y - preview.origin.y).abs() <= px(1.),
        "{settled:?} vs {preview:?}"
    );
    assert_eq!(settled.size, preview.size);
    app.read_with(&*view, |app, _| {
        assert!(!app.paper_gesture_active());
        assert!(!app.margin_write_pending());
        let session = app.session.as_ref().unwrap();
        assert_eq!(session.state().registry_revision, 4);
        assert!(session.margin_position(PAPER, &position_key(&id)).is_some());
    });
    click(view, "btn-undo");
    assert_eq!(view.debug_bounds(card), Some(initial));
}

#[gpui::test]
fn body_drag_before_first_draw_can_be_cancelled_without_history(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    let (_, card) = note(&app, view);
    let initial = view.debug_bounds(card).unwrap();
    for attempt in 0..2 {
        let end = drag_before_draw(&app, view, card, initial.center());
        if attempt == 1 {
            app.read_with(&*view, |app, _| {
                assert!(app.status.tone == Tone::Info);
                assert_eq!(app.status.message, Status::ready().message);
            });
        }
        view.simulate_keystrokes("escape");
        view.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
        view.run_until_parked();
        assert_eq!(view.debug_bounds(card), Some(initial));
        app.read_with(&*view, |app, _| {
            assert!(app.status.tone == Tone::PaperCancelled);
        });
    }
    app.read_with(&*view, |app, _| {
        assert!(!app.paper_gesture_active());
        assert!(!app.margin_write_pending());
        assert!(!app.editing_paper_note());
        let session = app.session.as_ref().unwrap();
        assert_eq!(session.state().registry_revision, 3);
        assert!(session.margin_positions().is_empty());
    });
}
