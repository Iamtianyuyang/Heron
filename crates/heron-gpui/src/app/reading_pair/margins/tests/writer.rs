use super::*;
use crate::app::reading_pair::tests::locked::{paired, with_busy_writer, PAPER};
use gpui::{InputEvent, VisualTestContext};

pub(super) fn note(app: &Entity<HeronApp>, view: &mut VisualTestContext) -> (String, &'static str) {
    drag_box(view);
    click(view, "desk-connect");
    open_link_note(view);
    view.simulate_input("检查参数");
    click(view, "desk-note-save");
    let id = app.read_with(&*view, |app, _| app.selected_link.clone().unwrap());
    let card: &'static str = Box::leak(format!("paper-note-{id}").into_boxed_str());
    (id, card)
}

fn release_without_waiting(view: &mut VisualTestContext, card: &'static str) {
    let position = view.debug_bounds(card).unwrap().center();
    let down = gpui::MouseDownEvent {
        position,
        button: MouseButton::Left,
        modifiers: Modifiers::none(),
        click_count: 1,
        first_mouse: false,
    };
    let up = MouseUpEvent {
        position: position + point(px(0.), px(12.)),
        button: MouseButton::Left,
        modifiers: Modifiers::none(),
        click_count: 1,
    };
    view.update(|window, cx| {
        window.dispatch_event(down.to_platform_input(), cx);
        window.draw(cx).clear(cx);
        window.dispatch_event(up.to_platform_input(), cx);
        window.draw(cx).clear(cx);
    });
}

#[gpui::test]
fn busy_writer_keeps_released_margin_card_at_the_drop_point(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    let (id, card) = note(&app, view);
    let initial = view.debug_bounds(card).unwrap();
    let drop_point = initial.center() + point(px(60.), px(44.));
    view.simulate_mouse_down(initial.center(), MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    view.simulate_mouse_move(drop_point, Some(MouseButton::Left), Modifiers::none());
    view.run_until_parked();
    let preview = view.debug_bounds(card).unwrap();
    assert_ne!(initial, preview);
    let (database, baseline) = with_busy_writer(&fixture, view, &app, |view, before| {
        let release = MouseUpEvent {
            position: drop_point,
            button: MouseButton::Left,
            modifiers: Modifiers::none(),
            click_count: 1,
        };
        let started = Instant::now();
        view.update(|window, cx| window.dispatch_event(release.to_platform_input(), cx));
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "SQLite writer contention blocked GPUI margin release: {:?}",
            started.elapsed()
        );
        view.update(|window, cx| {
            window.dispatch_keystroke(gpui::Keystroke::parse("escape").unwrap(), cx);
            window.draw(cx).clear(cx);
        });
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
        app.update_in(view, |app, window, cx| {
            assert!(!app.paper_gesture_active());
            assert!(!app.go_to_pdf_page(1, cx));
            assert!(!app.load_paired_source("theory/ddpm.md", None, cx));
            app.undo_action(cx);
            assert!(!app.on_window_should_close(window, cx));
            assert!(fixture.project.join(".heron.lock").exists());
            let session = app.session.as_ref().unwrap();
            assert_eq!(session.state().registry_revision, before);
            assert!(session.margin_position(PAPER, &position_key(&id)).is_none());
        });
    });
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        let session = app.session.as_ref().unwrap();
        assert_eq!(session.state().registry_revision, baseline + 1);
        let saved = database
            .load_margin_positions(session.project_key())
            .unwrap();
        assert_eq!(session.margin_positions(), saved);
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].note_key, position_key(&id));
        assert_eq!(app.selected_link.as_ref(), Some(&id));
        assert_eq!(app.page_links().next().unwrap().1.note, "检查参数");
    });
    click(view, "btn-undo");
    assert_eq!(view.debug_bounds(card), Some(initial));
    click(view, "btn-redo");
    let restored = view.debug_bounds(card).unwrap().center();
    assert!((restored.x - preview.center().x).abs() <= px(1.));
    assert!((restored.y - preview.center().y).abs() <= px(1.));
}

#[gpui::test]
fn rapid_drops_use_the_latest_origin_and_stop_at_eight(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    let (_, card) = note(&app, view);
    let top = view.debug_bounds(card).unwrap().top();
    let (_, before) = with_busy_writer(&fixture, view, &app, |view, before| {
        for index in 1..=9 {
            release_without_waiting(view, card);
            let delta = view.debug_bounds(card).unwrap().top() - top;
            assert!((delta - px(index.min(8) as f32 * 12.)).abs() <= px(1.));
        }
        app.read_with(&*view, |app, _| {
            assert!(app.margin_queue_blocked());
            assert_eq!(
                app.session.as_ref().unwrap().state().registry_revision,
                before
            );
        });
    });
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert!(!app.margin_write_pending());
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            before + 8
        );
    });
    for index in (0..8).rev() {
        click(view, "btn-undo");
        let delta = view.debug_bounds(card).unwrap().top() - top;
        assert!((delta - px(index as f32 * 12.)).abs() <= px(1.));
    }
    click(view, "btn-redo");
    assert!((view.debug_bounds(card).unwrap().top() - top - px(12.)).abs() <= px(1.));
}

#[gpui::test]
fn locked_margin_retry_preserves_the_preview_and_the_rest_of_the_queue(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    let (_, card) = note(&app, view);
    let top = view.debug_bounds(card).unwrap().top();
    let (_, before) = with_busy_writer(&fixture, view, &app, |view, _| {
        release_without_waiting(view, card);
        release_without_waiting(view, card);
        view.run_until_parked();
    });
    view.simulate_keystrokes("escape");
    view.run_until_parked();
    assert!((view.debug_bounds(card).unwrap().top() - top - px(24.)).abs() <= px(1.));
    assert!(view.debug_bounds("desk-margin-retry").is_some());
    click(view, "desk-margin-retry");
    app.read_with(&*view, |app, _| {
        assert!(!app.margin_write_pending());
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            before + 2
        );
    });
    assert!((view.debug_bounds(card).unwrap().top() - top - px(24.)).abs() <= px(1.));
}

#[gpui::test]
fn queued_margin_keeps_its_slot_when_the_page_has_no_blank_space(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    let (_, card) = note(&app, view);
    release_without_waiting(view, card);
    let preview = view.debug_bounds(card).unwrap();
    app.update_in(view, |app, _, cx| {
        let pair = app.reading_pair.as_mut().unwrap();
        let layout = pair.margins.layout.get_mut();
        layout.key = Some((u64::MAX, 1));
        layout.blank_slots.fill(Some(false));
        cx.notify();
    });
    view.update(|window, cx| window.draw(cx).clear(cx));
    assert!(app.read_with(&*view, |app, _| app.margin_write_pending()));
    assert_eq!(view.debug_bounds(card), Some(preview));
    view.run_until_parked();
    assert_eq!(view.debug_bounds(card), Some(preview));
}

#[gpui::test]
fn failed_margin_discard_restores_the_last_saved_layout_after_reflow(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    let (id, card) = note(&app, view);
    release_without_waiting(view, card);
    view.run_until_parked();
    let saved = view.debug_bounds(card).unwrap();
    let database = Database::open(fixture.data.join("heron.db")).unwrap();
    let before = app.read_with(&*view, |app, _| {
        let session = app.session.as_ref().unwrap();
        let before = session.state().registry_revision;
        let mut other = session
            .margin_position(PAPER, &position_key(&id))
            .unwrap()
            .clone();
        other.note_key = position_key("external");
        database
            .upsert_margin_position(session.project_key(), before, &other)
            .unwrap();
        before
    });
    release_without_waiting(view, card);
    release_without_waiting(view, card);
    app.update_in(view, |app, _, cx| {
        app.reading_pair
            .as_mut()
            .unwrap()
            .margins
            .layout
            .get_mut()
            .key = None;
        cx.notify();
    });
    view.run_until_parked();
    assert_ne!(view.debug_bounds(card), Some(saved));
    click(view, "desk-margin-discard");
    assert_eq!(view.debug_bounds(card), Some(saved));
    app.read_with(&*view, |app, _| {
        assert!(!app.margin_write_pending());
        let session = app.session.as_ref().unwrap();
        assert_eq!(session.state().registry_revision, before);
        assert_eq!(
            database
                .load_registry(session.project_key())
                .unwrap()
                .state
                .registry_revision,
            before + 1
        );
    });
}
