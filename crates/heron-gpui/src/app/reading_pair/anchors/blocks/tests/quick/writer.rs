use super::super::locked::*;
use super::*;

#[gpui::test]
fn busy_writer_keeps_verified_quick_link_interactive(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    drag_box(view);
    app.update_in(view, |app, _, cx| {
        app.connect_paper_box(cx);
        assert!(app.cancel_paper_box(cx));
    });
    wait_saved(view, &app);
    let mut original = app.read_with(&*view, |app, _| {
        assert_eq!(revision(app), 1);
        assert!(!app.paper_box_active());
        app.session.as_ref().unwrap().registry().file.clone()
    });
    drag_box(view);
    let (blocker, baseline) = with_busy_writer(&fixture, view, &app, |view, initial| {
        app.update_in(view, |app, _, cx| app.connect_paper_box(cx));
        advance_to_write_dispatch(view, &app);
        view.update(|window, cx| {
            window.dispatch_keystroke(gpui::Keystroke::parse("escape").unwrap(), cx);
        });
        app.update_in(view, |app, window, cx| {
            assert!(app.paper_box_active(), "{}", app.status.message);
            assert!(app.reading_pair.as_ref().unwrap().anchors.blocks.busy());
            assert!(!app.go_to_pdf_page(1, cx));
            assert!(!app.load_paired_source("theory/ddpm.md", None, cx));
            app.undo_action(cx);
            app.reload_action(cx);
            assert!(!app.on_window_should_close(window, cx));
            assert!(fixture.project.join(".heron.lock").exists());
            assert_eq!(revision(app), initial);
            assert_eq!(app.session.as_ref().unwrap().registry().file, original);
        });
    });
    wait_saved(view, &app);
    app.update_in(view, |app, _, cx| {
        let session = app.session.as_ref().unwrap();
        let saved = blocker.load_registry(session.project_key()).unwrap();
        assert_eq!(session.registry(), &saved);
        assert_eq!(revision(app), baseline + 1, "{}", app.status.message);
        assert_eq!(saved.file.regions.len(), original.regions.len() + 1);
        assert_eq!(saved.file.links.len(), original.links.len() + 1);
        let (_, link, _) = app.page_links().next().unwrap();
        assert_eq!(app.selected_link.as_ref(), Some(&link.id));
        assert_eq!(app.selected_region, link.region_id);
        assert!(!app.paper_box_active());
        app.undo_action(cx);
        assert_eq!(revision(app), baseline + 2);
        original.schema = heron_domain::links::DRAWING_SCHEMA;
        let session = app.session.as_ref().unwrap();
        assert_eq!(session.registry().file, original);
        assert_eq!(
            session.registry(),
            &blocker.load_registry(session.project_key()).unwrap()
        );
    });
}

fn model() -> TextRange {
    TextRange {
        start: Position {
            line: 9,
            column: 11,
        },
        end: Position {
            line: 9,
            column: 16,
        },
    }
}

#[gpui::test]
fn replaced_source_preserves_the_parameter_draft_for_retry(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    let path = fixture.project.join("src/train.py");
    let original = fs::read(&path).unwrap();
    drag_box(view);
    click(view, "desk-parameter");
    let (blocker, baseline) = with_busy_writer(&fixture, view, &app, |view, _| {
        app.update_in(view, |app, _, cx| app.connect_parameter(model(), cx));
        advance_to_write_dispatch(view, &app);
        fs::write(&path, b"external edit").unwrap();
    });
    wait_saved(view, &app);
    app.update_in(view, |app, _, cx| {
        let session = app.session.as_ref().unwrap();
        assert_eq!(revision(app), baseline);
        assert_eq!(
            session.registry(),
            &blocker.load_registry(session.project_key()).unwrap()
        );
        assert!(
            app.status.message.contains("已变化"),
            "{}",
            app.status.message
        );
        assert!(app.picking_parameter());
        fs::write(&path, original).unwrap();
        app.connect_parameter(model(), cx);
    });
    let scheduler = view.cx.dispatcher.scheduler();
    while app.read_with(&*view, |app, _| revision(app) == baseline) {
        assert!(scheduler.tick(), "parameter retry did not commit");
    }
    app.read_with(&*view, |app, _| {
        assert!(app.reading_write_pending());
        assert!(!app.paper_box_active());
        let (_, link, _) = app.page_links().next().unwrap();
        assert_eq!(app.selected_link.as_ref(), Some(&link.id));
        assert_eq!(app.editor.as_ref().unwrap().selection(), model());
        assert_eq!(app.parameter_mark(&link.id).unwrap().range, model());
    });
    pump_visual_until(view, &app, |app| !app.reading_write_pending());
    app.read_with(&*view, |app, _| {
        let reading = app.session.as_ref().unwrap().reading_state().unwrap();
        assert_eq!(reading.selection.unwrap().link_id, app.selected_link);
        assert_eq!(revision(app), baseline + 1);
    });
}

#[gpui::test]
fn interrupted_parameter_receipt_preserves_selection_without_a_cue(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    drag_box(view);
    click(view, "desk-parameter");
    app.update_in(view, |app, _, cx| app.connect_parameter(model(), cx));
    advance_to_write_dispatch(view, &app);
    app.update_in(view, |app, _, cx| {
        assert_eq!(revision(app), 1);
        app.interrupt_pair_motion(cx);
    });
    wait_saved(view, &app);
    app.read_with(&*view, |app, _| {
        assert_eq!(revision(app), 2);
        let (_, link, _) = app.page_links().next().unwrap();
        assert_eq!(app.selected_link.as_ref(), Some(&link.id));
        assert_eq!(app.editor.as_ref().unwrap().selection(), model());
        assert_eq!(parameters::Badges::cue_start(app), None);
    });
}

#[gpui::test]
fn parameter_receipt_does_not_follow_after_a_cursor_move(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    drag_box(view);
    click(view, "desk-parameter");
    app.update_in(view, |app, _, cx| app.connect_parameter(model(), cx));
    advance_to_write_dispatch(view, &app);
    while view.cx.dispatcher.scheduler().tick_background_only() {}
    let selected = app.update_in(view, |app, _, cx| {
        assert_eq!(revision(app), 1);
        app.jump_to_source_line(4, cx);
        app.selected_link.clone()
    });
    wait_saved(view, &app);
    app.read_with(&*view, |app, _| {
        assert_eq!(revision(app), 2);
        assert_eq!(app.selected_link, selected);
        assert_eq!(app.editor_cursor_position().unwrap().line, 3);
        assert!(!app.editor.as_ref().unwrap().dirty());
        assert!(!app.paper_box_active());
    });
}

#[gpui::test]
fn late_parameter_receipt_keeps_new_source_edits_focus_and_selection(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    let path = fixture.project.join("src/train.py");
    let original = fs::read(&path).unwrap();
    drag_box(view);
    click(view, "desk-parameter");
    app.update_in(view, |app, _, cx| app.connect_parameter(model(), cx));
    advance_to_write_dispatch(view, &app);
    let (selection, previous_link) = app.update_in(view, |app, window, cx| {
        window.focus(&app.editor_focus, cx);
        app.jump_to_source_line(4, cx);
        app.editor
            .as_mut()
            .unwrap()
            .replace_selection("new")
            .unwrap();
        app.save_editor(window, cx);
        assert_eq!(fs::read(&path).unwrap(), original);
        (
            app.editor.as_ref().unwrap().selection(),
            app.selected_link.clone(),
        )
    });
    wait_saved(view, &app);
    app.update_in(view, |app, window, cx| {
        assert_eq!(revision(app), 2, "{}", app.status.message);
        assert!(!app.paper_box_active());
        assert!(app.editor_focus.is_focused(window));
        assert_eq!(app.selected_link, previous_link);
        assert_eq!(app.editor.as_ref().unwrap().selection(), selection);
        assert!(app.editor.as_ref().unwrap().dirty());
        let (_, link, _) = app.page_links().next().unwrap();
        assert_eq!(link.code.symbol.as_deref(), Some("model"));
        app.save_editor(window, cx);
        assert!(!app.editor.as_ref().unwrap().dirty());
        assert_ne!(fs::read(&path).unwrap(), original);
    });
}
