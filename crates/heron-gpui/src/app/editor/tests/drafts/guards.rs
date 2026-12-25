use super::*;

pub(super) fn activate_path(
    app: &mut HeronApp,
    path: &str,
    window: &mut Window,
    cx: &mut Context<HeronApp>,
) {
    assert!(app.open_search(SearchMode::QuickOpen));
    app.search_results.push(SearchResult::Path(PathSearchEntry {
        path: path.to_owned(),
        name: path.rsplit('/').next().unwrap().into(),
        size: None,
    }));
    app.activate_search_selected(Some(window), cx);
}

#[gpui::test]
fn standalone_tree_switch_preserves_non_editor_messages(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let (app, view) = workspace(cx, &fixture);
    view.simulate_input("# saved ");
    view.simulate_keystrokes("ctrl-s");
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert!(app.status.message.starts_with("已保存 src/train.py · "));
    });
    click(view, "tree-src/scratch.txt");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.document.as_ref().unwrap().path, TEXT);
        assert_eq!(app.status.message, "就绪");
    });
    for (tone, target, path) in [
        (Tone::Warn, "tree-src/train.py", SOURCE),
        (Tone::Error, "tree-src/scratch.txt", TEXT),
        (Tone::Success, "tree-src/train.py", SOURCE),
    ] {
        app.update_in(view, |app, _, _| {
            app.status = Status {
                tone: tone.clone(),
                message: "项目消息".into(),
            };
        });
        click(view, target);
        app.read_with(&*view, |app, _| {
            assert_eq!(app.document.as_ref().unwrap().path, path);
            assert!(app.status.tone == tone);
            assert_eq!(app.status.message, "项目消息");
        });
    }
}

#[gpui::test]
fn parked_draft_blocks_leaving_clean_editor(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let other = setup_project();
    let (app, view) = workspace(cx, &fixture);
    view.simulate_input("# pending ");
    click(view, "tree-src/scratch.txt");
    assert!(view.debug_bounds("desk-drafts").is_some());
    click(view, "btn-edit");
    view.simulate_input("B ");
    click(view, "btn-save");
    click(view, "btn-stop-edit");
    assert!(view.debug_bounds("btn-edit").is_some());
    assert!(view.debug_bounds("desk-drafts").is_some());
    assert_eq!(
        fs::read_to_string(fixture.project.join(SOURCE)).unwrap(),
        PYTHON
    );
    assert_eq!(
        fs::read_to_string(fixture.project.join(TEXT)).unwrap(),
        format!("B {PLAIN}")
    );
    app.update_in(view, |app, window, cx| {
        let generation = app.session.as_ref().unwrap().generation();
        assert!(!app.on_window_should_close(window, cx));
        assert!(app.status.message.contains("草稿"));
        assert!(app.snapshot_has_draft_for("src\\train.py"));
        assert!(!app.snapshot_has_draft_for(TEXT));
        app.capture_project_snapshot(window, cx);
        assert!(!app.snapshot_ui.capturing && app.status.message.contains("草稿"));
        app.toggle_canvas_mode_action(cx);
        assert!(!app.canvas.active);
        assert!(!app.begin_writing_view(window, cx));
        app.load_project(other.project.clone(), cx);
        assert_eq!(app.session.as_ref().unwrap().generation(), generation);
        assert_eq!(app.document.as_ref().unwrap().path, TEXT);
    });
    click(view, "desk-more");
    click(view, "btn-view-snapshots");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.center_view, CenterView::Document)
    });
    app.update_in(view, |app, window, cx| {
        assert!(app.open_search_target("theory/ddpm.md", cx));
        assert!(app.has_parked_source_draft(SOURCE));
        let generation = app.session.as_ref().unwrap().generation();
        assert!(!app.on_window_should_close(window, cx));
        assert!(!app.begin_writing_view(window, cx));
        app.capture_project_snapshot(window, cx);
        assert!(!app.snapshot_ui.capturing);
        app.toggle_canvas_mode_action(cx);
        assert!(!app.canvas.active);
        app.load_project(other.project.clone(), cx);
        assert_eq!(app.session.as_ref().unwrap().generation(), generation);
        assert_eq!(app.document.as_ref().unwrap().path, "theory/ddpm.md");
    });
    click(view, "desk-drafts");
    view.simulate_keystrokes("ctrl-s");
    view.run_until_parked();
    app.update_in(view, |app, window, cx| {
        assert!(app.on_window_should_close(window, cx));
    });
}

#[gpui::test]
fn async_close_rechecks_parked_drafts(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let (app, view) = workspace(cx, &fixture);
    view.simulate_input("# pending ");
    click(view, "tree-src/scratch.txt");
    app.update_in(view, |app, window, cx| {
        assert_eq!(app.document.as_ref().unwrap().path, TEXT);
        assert!(!app.editor.as_ref().unwrap().dirty());
        app.start_window_close_cleanup_with_timeout(window, cx, Duration::from_secs(1));
        assert!(app.window_close_waiting);
    });
    view.run_until_parked();
    view.executor().advance_clock(Duration::from_millis(100));
    pump_visual_until(view, &app, |app| !app.window_close_waiting);
    app.read_with(&*view, |app, _| {
        assert!(app.status.message.contains("草稿"));
        assert!(app.has_parked_source_draft(SOURCE));
    });
    click(view, "desk-drafts");
    app.read_with(&*view, |app, _| {
        assert_eq!(
            app.editor.as_ref().unwrap().text(),
            format!("# pending {PYTHON}")
        );
    });
}

#[gpui::test]
fn ime_and_failed_targets_keep_focus_and_draft(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let (app, view) = workspace(cx, &fixture);
    let state = app.read_with(&*view, |app, _| {
        app.component.as_ref().unwrap().state.clone()
    });
    state.update_in(view, |state, window, cx| {
        state.replace_and_mark_text_in_range(None, "ni", Some(2..2), window, cx);
    });
    click(view, "tree-src/scratch.txt");
    state.update_in(view, |state, window, cx| {
        assert!(state.is_composing() && state.focus_handle(cx).is_focused(window));
        state.replace_text_in_range(None, "你", window, cx);
    });
    view.run_until_parked();
    app.update_in(view, |app, window, cx| {
        activate_path(app, "src/missing.py", window, cx);
        assert_eq!(app.document.as_ref().unwrap().path, SOURCE);
        assert!(state.read(cx).focus_handle(cx).is_focused(window));
        assert!(!app.has_parked_source_drafts());
        assert!(app.editor.as_ref().unwrap().text().starts_with('你'));
    });
    click(view, "tree-src/scratch.txt");
    click(view, "btn-edit");
    app.update_in(view, |app, window, cx| {
        app.replace_and_mark_text_in_range(None, "文本", Some(2..2), window, cx);
    });
    for button in ["desk-drafts", "tree-src/train.py", "btn-quick-open"] {
        click(view, button);
        app.update_in(view, |app, window, _| {
            assert_eq!(app.document.as_ref().unwrap().path, TEXT);
            assert!(app.editor_focus.is_focused(window));
            assert!(app.editor_marked_range.is_some() && !app.search_open);
            assert!(app.has_parked_source_draft(SOURCE));
        });
    }
}

#[gpui::test]
fn capacity_allows_rotation_and_reuses_aliases(cx: &mut TestAppContext) {
    let fixture = setup_project();
    for index in 0..=8 {
        fs::write(fixture.project.join(format!("src/{index}.py")), "pass\n").unwrap();
    }
    let (app, view) = workspace(cx, &fixture);
    view.simulate_input("# original ");
    app.update_in(view, |app, window, cx| {
        let state = app.component.as_ref().unwrap().state.clone();
        activate_path(app, "src/./%74rain.py", window, cx);
        assert!(app.component.as_ref().unwrap().state == state);
        assert!(!app.has_parked_source_drafts());
    });
    for index in 0..8 {
        let path = format!("src/{index}.py");
        app.update_in(view, |app, window, cx| {
            activate_path(app, &path, window, cx);
            assert_eq!(app.document.as_ref().unwrap().path, path);
            assert!(app.has_parked_source_draft("src\\%74rain.py"));
            assert_eq!(app.has_parked_source_draft("SRC/TRAIN.PY"), cfg!(windows));
        });
        view.run_until_parked();
        view.simulate_input(&format!("# {index} "));
    }
    app.update_in(view, |app, window, cx| {
        activate_path(app, "src/8.py", window, cx);
        assert_eq!(app.document.as_ref().unwrap().path, "src/7.py");
        assert_eq!(app.editor.as_ref().unwrap().text(), "# 7 pass\n");
        assert!(app.status.message.contains('8'));
        activate_path(app, "theory/ddpm.md", window, cx);
        assert_eq!(app.document.as_ref().unwrap().path, "src/7.py");
        assert!(app.status.message.contains('8'));
        activate_path(app, "src/%74rain.py", window, cx);
        assert_eq!(app.document.as_ref().unwrap().path, SOURCE);
        assert_eq!(
            app.editor.as_ref().unwrap().text(),
            format!("# original {PYTHON}")
        );
        for index in 0..8 {
            assert!(app.has_parked_source_draft(&format!("src/{index}.py")));
        }
    });
    click(view, "desk-drafts");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.editor.as_ref().unwrap().text(), "# 0 pass\n");
    });
}
