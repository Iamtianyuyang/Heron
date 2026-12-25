use super::super::super::queue::LIMIT;
use super::super::locked::*;
use super::*;

mod writer;

#[gpui::test]
fn pending_confirmation_protects_navigation_history_and_the_new_drag(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, start) = paired(cx, &fixture);
    let latest = start + at(0., 240.);
    app.update_in(view, |app, window, cx| {
        draw_and_retain(app, window, cx, start, start + at(140., 35.));
        app.start_paper_box(&press(start + at(0., 80.)), window, cx);
        assert!(app.paper_gesture_active());
        assert!(app.cancel_paper_box(cx));
        assert!(app.cancel_paper_box(cx));
        assert!(app.paper_box_active());
        assert!(!app.paper_gesture_active());
        app.go_to_pdf_page(1, cx);
        app.undo_action(cx);
        app.redo_action(cx);
        app.reload_action(cx);
        app.import_action(cx);
        app.open_document("theory/ddpm.md", cx);
        assert!(!app.on_window_should_close(window, cx));
        assert!(page_loaded(app, 0));
        assert_eq!(app.document.as_ref().unwrap().path, PAPER);
        assert_eq!(revision(app), 1);
        app.start_paper_box(&press(latest), window, cx);
    });
    wait_saved(view, &app);
    app.read_with(&*view, |app, _| {
        assert_eq!(revision(app), 2);
        let anchors = &app.reading_pair.as_ref().unwrap().anchors;
        assert!(app.paper_gesture_active());
        assert_eq!(
            anchors.draft.unwrap().start,
            anchors.layout.get().unwrap().normalized(latest)
        );
    });
    view.simulate_mouse_up(latest + at(120., 40.), MouseButton::Left, Modifiers::none());
    view.simulate_keystrokes("enter");
    wait_saved(view, &app);
    app.read_with(&*view, |app, _| assert_eq!(revision(app), 3));
}

#[gpui::test]
fn failed_head_keeps_later_boxes_and_retries_the_original_pdf_only(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, start) = paired(cx, &fixture);
    let path = fixture.project.join(PAPER);
    let original = fs::read(&path).unwrap();
    fs::write(&path, b"changed PDF").unwrap();
    app.update_in(view, |app, window, cx| {
        draw_and_retain(app, window, cx, start + at(20., 15.), start + at(90., 55.));
        draw_and_retain(app, window, cx, start + at(140., 90.), start);
        assert_eq!(app.paper_queue().unwrap().previews().count(), 2);
        assert_eq!(app.page_frames().count(), 0);
    });
    pump_visual_until(view, &app, paused);
    view.simulate_keystrokes("escape");
    click(view, "desk-paper-retry");
    pump_visual_until(view, &app, paused);
    app.update_in(view, |app, window, cx| {
        assert!(!app.on_window_should_close(window, cx));
        assert_eq!(revision(app), 1);
        let colors: Vec<_> = app
            .paper_queue()
            .unwrap()
            .previews()
            .map(|(_, color)| color)
            .collect();
        assert_eq!(colors, [ERROR, WARN]);
    });
    fs::write(&path, original).unwrap();
    click(view, "desk-paper-retry");
    wait_saved(view, &app);
    app.update_in(view, |app, _, cx| {
        assert_eq!(revision(app), 3);
        let regions = &app.session.as_ref().unwrap().registry().file.regions;
        let child = regions
            .iter()
            .find(|item| item.parent_id.is_some())
            .unwrap();
        let id = child.id.clone();
        assert_eq!(child.parent_id, app.selected_region);
        app.undo_action(cx);
        let regions = &app.session.as_ref().unwrap().registry().file.regions;
        assert!(regions
            .iter()
            .any(|item| item.id == id && item.parent_id.is_none()));
        app.redo_action(cx);
        let regions = &app.session.as_ref().unwrap().registry().file.regions;
        assert!(regions
            .iter()
            .any(|item| item.id == id && item.parent_id.is_some()));
    });
}

#[gpui::test]
fn stale_queue_cannot_rebase_on_an_external_revision_or_discard_later_boxes(
    cx: &mut TestAppContext,
) {
    let fixture = setup_pdf_project(false);
    let (app, view, start) = paired(cx, &fixture);
    app.update_in(view, |app, window, cx| {
        for top in [0., 80.] {
            let origin = start + at(0., top);
            draw_and_retain(app, window, cx, origin, origin + at(120., 40.));
        }
        let session = app.session.as_mut().unwrap();
        let mut region = session.registry().file.regions[0].clone();
        region.summary = "外部变更".into();
        session.upsert_region(region).unwrap();
    });
    pump_visual_until(view, &app, paused);
    click(view, "desk-paper-retry");
    pump_visual_until(view, &app, paused);
    let discard = view.debug_bounds("desk-paper-discard").unwrap().center();
    view.update(|window, cx| {
        click_before_frame(discard, window, cx);
        click_before_frame(discard, window, cx);
    });
    app.read_with(&*view, |app, _| {
        assert!(paused(app));
        assert_eq!(app.paper_queue().unwrap().previews().count(), 1);
    });
    click(view, "desk-paper-retry");
    pump_visual_until(view, &app, paused);
    click(view, "desk-paper-discard");
    app.read_with(&*view, |app, _| {
        assert!(!app.paper_box_active());
        assert_eq!(revision(app), 2);
        assert_eq!(app.page_frames().count(), 0);
    });
}

#[gpui::test]
fn full_paper_queue_keeps_the_next_draft_for_manual_confirmation(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, start) = paired(cx, &fixture);
    let draft = app.update_in(view, |app, window, cx| {
        for index in 0..=LIMIT {
            let origin = start + at(0., index as f32 * 46.);
            draw_and_retain(app, window, cx, origin, origin + at(120., 40.));
        }
        assert!(app.paper_queue().unwrap().full());
        assert!(app.status.message.contains("稍后"));
        let draft = app.reading_pair.as_ref().unwrap().anchors.draft.unwrap();
        app.start_paper_box(&press(start), window, cx);
        assert!(!app.paper_gesture_active());
        draft
    });
    wait_saved(view, &app);
    app.read_with(&*view, |app, _| {
        assert_eq!(revision(app), 1 + LIMIT as u64);
        assert!(app.reading_pair.as_ref().unwrap().anchors.draft == Some(draft));
    });
    click(view, "desk-paper-block");
    wait_saved(view, &app);
    app.read_with(&*view, |app, _| {
        assert_eq!(revision(app), 2 + LIMIT as u64);
        assert_eq!(app.page_frames().count(), LIMIT + 1);
    });
}
