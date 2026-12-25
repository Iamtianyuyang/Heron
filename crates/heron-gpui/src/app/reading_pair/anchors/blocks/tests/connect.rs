use super::locked::{advance_to_write_dispatch, paired, with_busy_writer};
use super::*;

mod sides;

fn endpoints(app: &Entity<HeronApp>, view: &mut VisualTestContext) -> (String, String) {
    drag_box(view);
    click(view, "desk-paper-block");
    wait_saved(view, app);
    let region = app.read_with(&*view, |app, _| app.selected_region.clone().unwrap());
    app.update_in(view, |app, _, cx| app.jump_to_source_line(4, cx));
    view.run_until_parked();
    click(view, "desk-code-block");
    wait_saved(view, app);
    let code = app.read_with(&*view, |app, _| {
        let file = &app.session.as_ref().unwrap().registry().file;
        assert_eq!(file.code_blocks.len(), 1, "{}", app.status.message);
        file.code_blocks[0].id.clone()
    });
    (region, code)
}

#[gpui::test]
fn port_click_deselects_without_history_and_context_removal_is_undoable(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let source = fixture.project.join("src/train.py");
    let original = fs::read(&source).unwrap();
    let (app, view, _) = paired(cx, &fixture);
    let (_, code) = endpoints(&app, view);
    let (gutter, initial, before) = app.read_with(&*view, |app, _| {
        (
            source_line(app, 4) - at(EDITOR_GUTTER_WIDTH - 4., 0.),
            revision(app),
            app.session.as_ref().unwrap().registry().file.clone(),
        )
    });
    view.simulate_click(gutter, Modifiers::none());
    view.run_until_parked();
    click(view, "desk-inline-deselect");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.selected_code_id(), None);
        assert_eq!(revision(app), initial);
    });
    view.simulate_mouse_down(gutter, MouseButton::Right, Modifiers::none());
    view.simulate_mouse_up(gutter, MouseButton::Right, Modifiers::none());
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert_eq!(app.selected_code_id(), Some(code.as_str()));
    });
    click(view, "desk-inline-remove-code");
    app.read_with(&*view, |app, _| {
        assert_eq!(revision(app), initial + 1, "{}", app.status.message);
        assert_eq!(app.selected_code_id(), None);
        let file = &app.session.as_ref().unwrap().registry().file;
        assert!(file.code_blocks.is_empty());
        assert_eq!(file.regions, before.regions);
        assert_eq!(file.links, before.links);
    });
    click(view, "btn-undo");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.session.as_ref().unwrap().registry().file, before);
    });
    click(view, "btn-redo");
    app.read_with(&*view, |app, _| {
        let file = &app.session.as_ref().unwrap().registry().file;
        assert!(file.code_blocks.is_empty());
    });
    assert_eq!(fs::read(source).unwrap(), original);
}

#[gpui::test]
fn busy_writer_keeps_existing_endpoints_interactive_until_connected(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    let (region, code) = endpoints(&app, view);
    let original = app.read_with(&*view, |app, _| {
        app.session.as_ref().unwrap().registry().file.clone()
    });
    let (database, baseline) = with_busy_writer(&fixture, view, &app, |view, before| {
        app.update_in(view, |app, _, cx| app.connect_blocks(&region, &code, cx));
        advance_to_write_dispatch(view, &app);
        view.update(|window, cx| {
            window.dispatch_keystroke(gpui::Keystroke::parse("escape").unwrap(), cx);
        });
        app.update_in(view, |app, window, cx| {
            assert!(app.paper_box_active(), "{}", app.status.message);
            assert!(!app.go_to_pdf_page(1, cx));
            assert!(!app.load_paired_source("theory/ddpm.md", None, cx));
            app.undo_action(cx);
            assert!(!app.on_window_should_close(window, cx));
            assert!(fixture.project.join(".heron.lock").exists());
            assert_eq!(revision(app), before);
            assert_eq!(app.session.as_ref().unwrap().registry().file, original);
        });
    });
    wait_saved(view, &app);
    app.update_in(view, |app, _, cx| {
        let session = app.session.as_ref().unwrap();
        let saved = database.load_registry(session.project_key()).unwrap();
        assert_eq!(session.registry(), &saved);
        assert_eq!(revision(app), baseline + 1, "{}", app.status.message);
        assert_eq!(saved.file.regions, original.regions);
        assert_eq!(saved.file.code_blocks, original.code_blocks);
        assert_eq!(saved.file.links.len(), original.links.len() + 1);
        let (_, link, _) = app.page_links().next().unwrap();
        assert_eq!(app.selected_link.as_ref(), Some(&link.id));
        assert_eq!(link.region_id.as_ref(), Some(&region));
        assert_eq!(link.code, original.code_blocks[0].code);
        app.undo_action(cx);
        assert_eq!(revision(app), baseline + 2);
        assert_eq!(app.session.as_ref().unwrap().registry().file, original);
        app.redo_action(cx);
        assert_eq!(revision(app), baseline + 3);
        assert_eq!(app.session.as_ref().unwrap().registry().file, saved.file);
    });
}

#[gpui::test]
fn changed_source_rejects_a_verified_connection_and_allows_retry(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    let (region, code) = endpoints(&app, view);
    let path = fixture.project.join("src/train.py");
    let original = fs::read(&path).unwrap();
    let (database, baseline) = with_busy_writer(&fixture, view, &app, |view, _| {
        app.update_in(view, |app, _, cx| {
            app.start_block_change(
                commit::Action::Connect(&region, &code, true, Some(Side::Left), None, None),
                cx,
            );
        });
        advance_to_write_dispatch(view, &app);
        fs::write(&path, "external change").unwrap();
    });
    wait_saved(view, &app);
    app.update_in(view, |app, _, cx| {
        let session = app.session.as_ref().unwrap();
        assert_eq!(revision(app), baseline);
        assert_eq!(
            session.registry(),
            &database.load_registry(session.project_key()).unwrap()
        );
        assert!(app.page_links().next().is_none());
        assert!(!app.desk.paper_exits.contains_key(&region));
        assert!(
            app.status.message.contains("已变化"),
            "{}",
            app.status.message
        );
        fs::write(&path, original).unwrap();
        app.connect_blocks(&region, &code, cx);
    });
    wait_saved(view, &app);
    app.read_with(&*view, |app, _| {
        assert_eq!(revision(app), baseline + 1, "{}", app.status.message);
        assert_eq!(app.page_links().count(), 1);
    });
}

#[gpui::test]
fn existing_connection_receipt_preserves_later_edits_and_focus(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    let (region, code) = endpoints(&app, view);
    let path = fixture.project.join("src/train.py");
    let original = fs::read(&path).unwrap();
    app.update_in(view, |app, _, cx| app.connect_blocks(&region, &code, cx));
    advance_to_write_dispatch(view, &app);
    let (selection, old_link) = app.update_in(view, |app, window, cx| {
        window.focus(&app.editor_focus, cx);
        app.jump_to_source_line(7, cx);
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
    app.update_in(view, |app, window, _| {
        assert!(app.editor_focus.is_focused(window));
        assert_eq!(app.selected_link, old_link);
        assert_eq!(app.editor.as_ref().unwrap().selection(), selection);
        assert!(app.editor.as_ref().unwrap().dirty());
        let (_, link, _) = app.page_links().next().unwrap();
        assert_eq!(link.code.start, 4);
        assert_eq!(link.region_id.as_ref(), Some(&region));
    });
}
