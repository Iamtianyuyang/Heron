use super::*;
use crate::app::reading_pair::tests::locked::{advance_verified_write, with_busy_writer, PAPER};
use std::fs;

fn move_parent(view: &mut VisualTestContext) -> Point<Pixels> {
    let origin = view.debug_bounds("pdf-page").unwrap().origin;
    view.simulate_click(origin + at(134., 190.), Modifiers::none());
    let grip = origin + at(255., 107.);
    let end = grip + at(40., 65.);
    drag(view, grip, end);
    end
}

fn dispatch(view: &mut VisualTestContext, app: &Entity<HeronApp>, end: Point<Pixels>) {
    app.update_in(view, |app, _, cx| {
        assert!(app.frame_drag().is_some());
        app.update_adjustment(end, true, cx);
    });
    advance_verified_write(view, || {
        app.read_with(&*view, |app, _| {
            assert!(app.paper_box_active(), "{}", app.status.message);
        });
    });
}

#[gpui::test]
fn busy_writer_keeps_nested_move_pending_until_receipt(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view) = nested_frames(cx, &fixture);
    let original = app.read_with(&*view, |app, _| {
        app.session.as_ref().unwrap().registry().clone()
    });
    let end = move_parent(view);
    app.update_in(view, |app, _, cx| {
        app.update_adjustment(end, true, cx);
        assert!(app.cancel_paper_box(cx));
    });
    release(view, end);
    app.read_with(&*view, |app, _| {
        assert!(!app.paper_box_active());
        assert_eq!(app.session.as_ref().unwrap().registry(), &original);
    });
    let end = move_parent(view);
    let preview = app.read_with(&*view, |app, _| boxes(app));
    let (database, baseline) = with_busy_writer(&fixture, view, &app, |view, initial| {
        dispatch(view, &app, end);
        view.update(|window, cx| {
            window.dispatch_keystroke(gpui::Keystroke::parse("escape").unwrap(), cx);
        });
        app.update_in(view, |app, window, cx| {
            assert!(!app.clear_paper_box());
            assert!(!app.paper_gesture_active() && app.paper_box_active());
            assert!(!app.go_to_pdf_page(1, cx));
            assert!(!app.load_paired_source("theory/ddpm.md", None, cx));
            app.undo_action(cx);
            app.reload_action(cx);
            assert!(!app.on_window_should_close(window, cx));
            assert!(fixture.project.join(".heron.lock").exists());
            assert_eq!(revision(app), initial);
            assert_eq!(app.session.as_ref().unwrap().registry(), &original);
            assert_eq!(boxes(app), preview);
        });
    });
    let scheduler = view.cx.dispatcher.scheduler();
    while scheduler.tick_background_only() {}
    let saved = app.read_with(&*view, |app, _| {
        let session = app.session.as_ref().unwrap();
        assert!(app.paper_box_active());
        assert_eq!(session.registry(), &original);
        let saved = database.load_registry(session.project_key()).unwrap();
        assert_eq!(saved.state.registry_revision, baseline + 1);
        saved
    });
    release(view, end);
    pump_visual_until(view, &app, |app| !app.paper_box_active());
    app.update_in(view, |app, _, cx| {
        assert_eq!(app.session.as_ref().unwrap().registry(), &saved);
        assert_eq!(boxes(app), preview);
        assert_eq!(preview.len(), 3);
        for (id, area, _) in &preview {
            let region = saved
                .file
                .regions
                .iter()
                .find(|item| &item.id == id)
                .unwrap();
            assert_eq!(region.theory.area.as_ref(), Some(area));
            let link = saved
                .file
                .links
                .iter()
                .find(|link| link.region_id.as_ref() == Some(id))
                .unwrap();
            assert_eq!(link.theory.quote, region.theory.start);
        }
        app.undo_action(cx);
        assert_eq!(revision(app), baseline + 2);
        assert_eq!(app.session.as_ref().unwrap().registry().file, original.file);
        app.redo_action(cx);
        assert_eq!(revision(app), baseline + 3);
        assert_eq!(app.session.as_ref().unwrap().registry().file, saved.file);
    });
}

#[gpui::test]
fn replaced_pdf_after_verification_rolls_back_the_whole_move(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view) = nested_frames(cx, &fixture);
    let original = app.read_with(&*view, |app, _| boxes(app));
    let end = move_parent(view);
    let (database, baseline) = with_busy_writer(&fixture, view, &app, |view, _| {
        dispatch(view, &app, end);
        fs::write(fixture.project.join(PAPER), b"different PDF").unwrap();
    });
    release(view, end);
    pump_visual_until(view, &app, |app| !app.paper_box_active());
    app.read_with(&*view, |app, _| {
        let session = app.session.as_ref().unwrap();
        assert_eq!(revision(app), baseline);
        assert_eq!(
            session.registry(),
            &database.load_registry(session.project_key()).unwrap()
        );
        assert_eq!(boxes(app), original);
        assert!(app.status.tone == Tone::Warn, "{}", app.status.message);
    });
}
