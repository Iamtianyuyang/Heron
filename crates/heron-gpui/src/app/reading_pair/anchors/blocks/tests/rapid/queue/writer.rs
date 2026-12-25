use super::*;

#[gpui::test]
fn busy_writer_keeps_verified_paper_queue_interactive(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, start) = paired(cx, &fixture);
    let mut expected = Vec::new();
    let (blocker, baseline) = with_busy_writer(&fixture, view, &app, |view, initial| {
        app.update_in(view, |app, window, cx| {
            draw_and_retain(app, window, cx, start, start + at(140., 35.));
        });
        advance_to_write_dispatch(view, &app);
        app.update_in(view, |app, window, cx| {
            let second = start + at(0., 80.);
            draw_and_retain(app, window, cx, second, second + at(140., 35.));
            app.start_paper_box(&press(start + at(0., 160.)), window, cx);
            assert!(app.paper_gesture_active());
        });
        view.update(|window, cx| {
            window.dispatch_keystroke(gpui::Keystroke::parse("escape").unwrap(), cx);
        });
        app.update_in(view, |app, window, cx| {
            assert!(!app.paper_gesture_active());
            assert!(!app.on_window_should_close(window, cx));
            assert!(fixture.project.join(".heron.lock").exists());
            assert_eq!(revision(app), initial);
            assert!(!paused(app));
            expected.extend(
                app.paper_queue()
                    .unwrap()
                    .previews()
                    .map(|(area, _)| area.clone()),
            );
            assert_eq!(expected.len(), 2);
            assert!(expected[0].top < expected[1].top);
        });
    });
    wait_saved(view, &app);
    app.update_in(view, |app, _, cx| {
        let committed = baseline + expected.len() as u64;
        for (undone, remaining) in (0..=expected.len()).rev().enumerate() {
            let session = app.session.as_ref().unwrap();
            let saved = blocker.load_registry(session.project_key()).unwrap();
            assert_eq!(session.registry(), &saved);
            assert_eq!(revision(app), committed + undone as u64);
            let mut areas: Vec<_> = saved
                .file
                .regions
                .into_iter()
                .filter_map(|item| item.theory.area)
                .collect();
            areas.sort_by_key(|area| area.top);
            assert_eq!(areas, expected[..remaining]);
            if remaining > 0 {
                app.undo_action(cx);
            }
        }
    });
}

#[gpui::test]
fn paper_replacement_after_verification_pauses_before_insert(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, start) = paired(cx, &fixture);
    let paper = fixture.project.join(PAPER);
    let bytes = fs::read(&paper).unwrap();
    view.run_until_parked();
    app.update_in(view, |app, window, cx| {
        draw_and_retain(app, window, cx, start, start + at(140., 35.));
    });
    advance_to_write_dispatch(view, &app);
    fs::write(&paper, b"replacement with a different length").unwrap();
    pump_visual_until(view, &app, paused);
    let id = app.read_with(&*view, |app, _| {
        let session = app.session.as_ref().unwrap();
        let db = Database::open(fixture.data.join("heron.db")).unwrap();
        assert_eq!(revision(app), 1);
        assert_eq!(
            session.registry(),
            &db.load_registry(session.project_key()).unwrap()
        );
        app.paper_queue().unwrap().failed_head().unwrap().id.clone()
    });
    fs::write(&paper, bytes).unwrap();
    click(view, "desk-paper-retry");
    wait_saved(view, &app);
    app.read_with(&*view, |app, _| {
        assert_eq!(revision(app), 2);
        assert_eq!(app.selected_region.as_ref(), Some(&id));
        let saved = app.session.as_ref().unwrap().reading_state().unwrap();
        assert_eq!(saved.selection.unwrap().region_id, Some(id));
    });
}

#[gpui::test]
fn undo_before_selection_ack_keeps_the_latest_reading_target(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, start) = paired(cx, &fixture);
    app.update_in(view, |app, window, cx| {
        draw_and_retain(app, window, cx, start, start + at(140., 35.));
    });
    let scheduler = view.cx.dispatcher.scheduler();
    while app.read_with(&*view, |app, _| app.paper_queue().is_some()) {
        assert!(
            scheduler.tick(),
            "paper queue stopped before automatic selection"
        );
    }
    while scheduler.tick_background_only() {}
    app.update_in(view, |app, _, cx| {
        assert!(app.reading_write_pending());
        let saved = app.session.as_ref().unwrap().reading_state().unwrap();
        assert!(app.selected_region.is_some());
        assert_eq!(saved.selection.unwrap().region_id, app.selected_region);
        app.undo_action(cx);
        assert_eq!(revision(app), 3);
        assert!(app.selected_region.is_none());
    });
    pump_visual_until(view, &app, |app| !app.reading_write_pending());
    app.read_with(&*view, |app, _| {
        let saved = app.session.as_ref().unwrap().reading_state().unwrap();
        assert!(app.selected_region.is_none());
        assert_eq!(saved.selection, app.pending_reading_selection);
        let selection = saved.selection.unwrap();
        assert_eq!(selection.document_path.as_deref(), Some(PAPER));
        assert!(selection.region_id.is_none());
        assert!(selection.link_id.is_none());
    });
}
