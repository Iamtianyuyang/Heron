use super::*;

fn block_close(view: &mut VisualTestContext, app: &Entity<HeronApp>, count: usize) {
    app.update_in(view, |app, window, cx| {
        assert!(!app.on_window_should_close(window, cx));
        let expected = format!("{count} 份未保存草稿");
        assert!(app.status.message.contains(&expected));
        assert!(!app.status.message.contains("Ctrl+S"));
    });
    view.run_until_parked();
    assert!(view.debug_bounds("desk-drafts").is_some());
    assert!(view.debug_bounds("close-draft").is_some());
}

#[gpui::test]
fn reveals_and_focuses_conflicting_draft(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let (app, view) = workspace(cx, &fixture);
    view.simulate_input("# local ");
    click(view, "tree-src/scratch.txt");
    click(view, "btn-edit");
    let save = view.debug_bounds("btn-save").unwrap();
    block_close(view, &app, 1);
    assert_eq!(view.debug_bounds("btn-save").unwrap(), save);
    app.read_with(&*view, |app, _| {
        assert_eq!(app.document.as_ref().unwrap().path, TEXT);
    });
    let source = fixture.project.join(SOURCE);
    fs::write(&source, "external\n").unwrap();
    click(view, "close-draft");
    assert!(view.debug_bounds("close-draft").is_none());
    assert!(view.debug_bounds("desk-drafts").is_none());
    app.update_in(view, |app, window, cx| {
        assert!(app.standalone_conflict());
        assert_eq!(
            app.editor.as_ref().unwrap().text(),
            format!("# local {PYTHON}")
        );
        let state = &app.component.as_ref().unwrap().state;
        assert!(state.read(cx).focus_handle(cx).is_focused(window));
        assert!(!app.on_window_should_close(window, cx));
    });
    view.simulate_keystrokes("ctrl-s");
    view.run_until_parked();
    assert_eq!(fs::read_to_string(source).unwrap(), "external\n");
    assert_eq!(
        fs::read_to_string(fixture.project.join(TEXT)).unwrap(),
        PLAIN
    );
}

#[gpui::test]
fn rotates_multiple_drafts_without_writes(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let third = "src/third.txt";
    fs::write(fixture.project.join(third), "third").unwrap();
    let (app, view) = workspace(cx, &fixture);
    view.simulate_input("# first ");
    click(view, "tree-src/scratch.txt");
    click(view, "btn-edit");
    view.simulate_input("second ");
    click(view, "tree-src/third.txt");
    block_close(view, &app, 2);
    click(view, "close-draft");
    app.update_in(view, |app, window, cx| {
        assert_eq!(app.document.as_ref().unwrap().path, SOURCE);
        assert!(app.has_parked_source_draft(TEXT));
        assert!(!app.on_window_should_close(window, cx));
    });
    view.run_until_parked();
    assert!(view.debug_bounds("close-draft").is_none());
    assert_eq!(
        fs::read_to_string(fixture.project.join(SOURCE)).unwrap(),
        PYTHON
    );
    view.simulate_keystrokes("ctrl-s");
    view.run_until_parked();
    block_close(view, &app, 1);
    click(view, "close-draft");
    app.update_in(view, |app, window, _| {
        assert_eq!(app.document.as_ref().unwrap().path, TEXT);
        assert_eq!(
            app.editor.as_ref().unwrap().text(),
            format!("second {PLAIN}")
        );
        assert!(app.editor_focus.is_focused(window));
    });
    assert_eq!(
        fs::read_to_string(fixture.project.join(TEXT)).unwrap(),
        PLAIN
    );
}

#[gpui::test]
fn invalidates_stale_close_actions(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let other = setup_project();
    let (app, view) = workspace(cx, &fixture);
    view.simulate_input("# local ");
    click(view, "tree-src/scratch.txt");
    click(view, "btn-edit");
    app.update_in(view, |app, _, cx| assert!(app.guard_project_buffers(cx)));
    view.run_until_parked();
    assert!(view.debug_bounds("close-draft").is_none());
    block_close(view, &app, 1);
    let first = app.update_in(view, |app, _, cx| app.close_draft(cx).unwrap().clone());
    block_close(view, &app, 1);
    let second = app.update_in(view, |app, window, cx| {
        app.activate_close_draft(&first, window, cx);
        assert_eq!(app.document.as_ref().unwrap().path, TEXT);
        let pending = app.close_draft(cx).unwrap().clone();
        let mut other_session = open_project(&other.project, &other.data).unwrap();
        std::mem::swap(app.session.as_mut().unwrap(), &mut other_session);
        app.activate_close_draft(&pending, window, cx);
        assert_eq!(app.document.as_ref().unwrap().path, TEXT);
        std::mem::swap(app.session.as_mut().unwrap(), &mut other_session);
        other_session.close().unwrap();
        pending
    });
    view.simulate_input("updated ");
    view.run_until_parked();
    assert!(view.debug_bounds("close-draft").is_none());
    app.update_in(view, |app, window, cx| {
        app.activate_close_draft(&second, window, cx);
        assert_eq!(app.document.as_ref().unwrap().path, TEXT);
        assert!(!app.status.message.contains("查看"));
        assert!(!app.on_window_should_close(window, cx));
        assert!(app.close_draft(cx).is_none());
    });
    view.simulate_keystrokes("ctrl-z");
    view.run_until_parked();
    assert!(view.debug_bounds("close-draft").is_none());
    block_close(view, &app, 1);
    click(view, "desk-drafts");
    click(view, "tree-src/scratch.txt");
    assert!(view.debug_bounds("close-draft").is_none());
    app.update_in(view, |app, window, cx| {
        app.activate_close_draft(&second, window, cx);
        assert_eq!(app.document.as_ref().unwrap().path, TEXT);
        app.start_editing(window, cx);
        assert!(!app.on_window_should_close(window, cx));
        let pending = app.close_draft(cx).unwrap().clone();
        app.replace_and_mark_text_in_range(None, "ni", Some(2..2), window, cx);
        app.activate_close_draft(&pending, window, cx);
        assert_eq!(app.document.as_ref().unwrap().path, TEXT);
        assert!(app.editor_marked_range.is_some());
        assert!(!app.on_window_should_close(window, cx));
        assert!(app.close_draft(cx).is_none());
        assert!(app.status.message.contains("输入法"));
    });
}

#[gpui::test]
fn keeps_controls_visible_with_long_paths(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let path = format!("src/{}-tail.py", "long-".repeat(18));
    fs::write(fixture.project.join(&path), PYTHON).unwrap();
    let (app, view) = workspace(cx, &fixture);
    app.update_in(view, |app, window, cx| {
        app.open_document(&path, cx);
        app.start_editing(window, cx);
    });
    view.run_until_parked();
    view.simulate_input("# long ");
    click(view, "tree-src/scratch.txt");
    block_close(view, &app, 1);
    let pending = app.update_in(view, |app, _, cx| app.close_draft(cx).unwrap().clone());
    click(view, "btn-edit");
    app.update_in(view, |app, _, cx| {
        assert!(app.editing && !app.editor.as_ref().unwrap().dirty());
        assert!(app
            .close_draft(cx)
            .is_some_and(|current| Arc::ptr_eq(&pending, current)));
    });
    for (width, height) in [(1920., 1080.), (960., 640.)] {
        view.simulate_resize(size(px(width), px(height)));
        view.run_until_parked();
        let button = view
            .debug_bounds("close-draft")
            .unwrap_or_else(|| panic!("missing close action at {width} × {height}"));
        let label = view.debug_bounds("close-draft-label").unwrap();
        let path = view.debug_bounds("close-draft-path").unwrap();
        let action = view.debug_bounds("close-draft-view").unwrap();
        let save = view.debug_bounds("btn-save").unwrap();
        let done = view.debug_bounds("btn-stop-edit").unwrap();
        assert!(button.size.width >= px(96.) && button.size.width <= px(240.));
        assert!(button.left() <= label.left() && label.right() <= path.left());
        assert!(path.size.width >= px(48.) && path.right() <= action.left());
        assert!(action.right() <= button.right());
        assert!(button.right() <= save.left() && save.right() <= done.left());
        assert!(save.size.width >= px(32.) && done.size.width >= px(32.));
        assert!(done.right() <= px(width));
    }
    click(view, "close-draft");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.document.as_ref().unwrap().path, path);
        assert!(app.editor.as_ref().unwrap().text().starts_with("# long "));
    });
}
