use super::*;
use heron_app::SourceDraft;

mod signals;

fn tick(view: &mut VisualTestContext) {
    view.run_until_parked();
    view.executor().advance_clock(Duration::from_millis(251));
    view.run_until_parked();
}

fn cached(app: &Entity<HeronApp>, view: &VisualTestContext, path: &str) -> Option<SourceDraft> {
    app.read_with(view, |app, _| {
        app.session.as_ref().unwrap().source_draft(path).unwrap()
    })
}

fn reopen<'a>(
    cx: &'a mut TestAppContext,
    fixture: &Fixture,
) -> (Entity<HeronApp>, &'a mut VisualTestContext) {
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    view.run_until_parked();
    app.update_in(view, |app, window, cx| {
        app.open_document(SOURCE, cx);
        app.start_editing(window, cx);
    });
    view.run_until_parked();
    (app, view)
}

pub(super) fn seed(fixture: &Fixture, text: &str) -> String {
    fs::write(fixture.project.join(SOURCE), PYTHON).unwrap();
    let mut session = open_project(&fixture.project, &fixture.data).unwrap();
    let editor = EditorDocument::open_project(&session, SOURCE).unwrap();
    let base_hash = editor.file_hash().to_string();
    let draft = SourceDraft {
        base_hash: base_hash.clone(),
        encoding: editor.encoding().name().into(),
        text: text.into(),
    };
    session
        .prepare_source_draft(SOURCE)
        .unwrap()
        .run(Some(draft))
        .unwrap();
    session.close().unwrap();
    base_hash
}

#[gpui::test]
fn restart_keeps_latest_parked_and_active_drafts_without_saving_source(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let (app, view) = workspace(cx, &fixture);
    view.simulate_input("# ");
    view.simulate_input("最新 ");
    click(view, "tree-src/scratch.txt");
    click(view, "btn-edit");
    view.simulate_input("local ");
    assert!(cached(&app, view, SOURCE).is_none());
    tick(view);
    let draft = format!("# 最新 {PYTHON}");
    assert_eq!(cached(&app, view, SOURCE).unwrap().text, draft);
    assert_eq!(
        cached(&app, view, TEXT).unwrap().text,
        format!("local {PLAIN}")
    );
    assert_eq!(
        fs::read_to_string(fixture.project.join(SOURCE)).unwrap(),
        PYTHON
    );
    app.update_in(view, |app, window, cx| {
        assert!(!app.on_window_should_close(window, cx));
        app.session.take().unwrap().close().unwrap();
    });
    let (app, view) = reopen(cx, &fixture);
    assert!(view.debug_bounds("source-draft-restored").is_some());
    app.read_with(&*view, |app, _| {
        assert!(app.component.is_some());
        assert_eq!(app.editor.as_ref().unwrap().text(), draft);
        assert!(app.editor.as_ref().unwrap().dirty());
    });
    view.simulate_keystrokes("ctrl-z");
    tick(view);
    assert!(cached(&app, view, SOURCE).is_none());
    assert!(cached(&app, view, TEXT).is_some());
    view.simulate_keystrokes("ctrl-y ctrl-s");
    tick(view);
    assert_eq!(
        fs::read_to_string(fixture.project.join(SOURCE)).unwrap(),
        draft
    );
    assert!(cached(&app, view, SOURCE).is_none());
    click(view, "tree-src/scratch.txt");
    if view.debug_bounds("btn-edit").is_some() {
        click(view, "btn-edit");
    }
    app.read_with(&*view, |app, _| {
        assert_eq!(
            app.editor.as_ref().unwrap().text(),
            format!("local {PLAIN}")
        );
    });
    click(view, "btn-revert-file");
    click(view, "btn-confirm-reload");
    tick(view);
    assert!(cached(&app, view, TEXT).is_none());
    assert_eq!(
        fs::read_to_string(fixture.project.join(TEXT)).unwrap(),
        PLAIN
    );
}

#[gpui::test]
fn external_change_keeps_old_hash_through_undo_redo_copy_and_parking(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let text = format!("# 保留 {PYTHON}");
    let original = seed(&fixture, &text);
    let file = fixture.project.join(SOURCE);
    let external = "label = '外改'\r\n";
    fs::write(&file, external).unwrap();
    fs::write(fixture.project.join(TEXT), PLAIN).unwrap();
    let (app, view) = reopen(cx, &fixture);
    assert!(view.debug_bounds("editor-error").is_some());
    view.simulate_keystrokes("ctrl-a ctrl-c");
    let clipboard = view.read_from_clipboard().unwrap().text().unwrap();
    assert_eq!(clipboard.replace("\r\n", "\n"), text.replace("\r\n", "\n"));
    view.simulate_keystrokes("ctrl-z ctrl-s");
    tick(view);
    assert_eq!(cached(&app, view, SOURCE).unwrap().text, text);
    app.update_in(view, |app, window, cx| {
        assert!(!app.on_window_should_close(window, cx));
    });
    view.simulate_keystrokes("ctrl-y");
    click(view, "tree-src/scratch.txt");
    click(view, "desk-drafts");
    view.simulate_keystrokes("ctrl-home");
    view.simulate_input("# ");
    view.simulate_keystrokes("ctrl-s");
    tick(view);
    let latest = cached(&app, view, SOURCE).unwrap();
    assert_eq!(latest.base_hash, original);
    assert_eq!(latest.text, format!("# {text}"));
    assert_eq!(fs::read_to_string(&file).unwrap(), external);
    click(view, "btn-reload-file");
    click(view, "btn-cancel-reload");
    assert!(cached(&app, view, SOURCE).is_some());
    click(view, "btn-reload-file");
    click(view, "btn-confirm-reload");
    tick(view);
    assert!(cached(&app, view, SOURCE).is_none());
    assert_eq!(fs::read_to_string(&file).unwrap(), external);
    assert!(view.debug_bounds("editor-error").is_none());
}

#[gpui::test]
fn already_saved_text_clears_stale_backup_without_dirtying_editor(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let text = format!("# saved {PYTHON}");
    seed(&fixture, &text);
    fs::write(fixture.project.join(SOURCE), &text).unwrap();
    let (app, view) = reopen(cx, &fixture);
    tick(view);
    assert!(cached(&app, view, SOURCE).is_none());
    app.read_with(&*view, |app, _| {
        assert!(!app.editor.as_ref().unwrap().dirty());
        assert!(app.editor_error.is_none());
    });
}

#[gpui::test]
fn paired_draft_restores_as_one_edit_and_skips_uncommitted_ime(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let text = format!("# pending {PYTHON}");
    seed(&fixture, &text);
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    view.simulate_resize(size(px(1440.), px(900.)));
    view.run_until_parked();
    app.update_in(view, |app, window, cx| {
        app.open_document("theory/ddpm.md", cx);
        assert!(app.open_tree_source(SOURCE, window, cx));
        assert_eq!(app.editor.as_ref().unwrap().text(), text);
        app.replace_and_mark_text_in_range(None, "ni", Some(2..2), window, cx);
    });
    tick(view);
    assert_eq!(cached(&app, view, SOURCE).unwrap().text, text);
    app.update_in(view, |app, window, cx| {
        app.replace_text_in_range(None, "你", window, cx);
    });
    tick(view);
    assert_eq!(
        cached(&app, view, SOURCE).unwrap().text,
        format!("你{text}")
    );
    view.simulate_keystrokes("ctrl-z ctrl-z");
    tick(view);
    assert!(cached(&app, view, SOURCE).is_none());
    app.read_with(&*view, |app, _| {
        assert_eq!(app.editor.as_ref().unwrap().text(), PYTHON);
        assert!(!app.editor.as_ref().unwrap().dirty());
    });
}

#[gpui::test]
fn saved_linked_draft_cannot_resurrect_while_cleanup_is_pending(cx: &mut TestAppContext) {
    let fixture = setup_project();
    seed(&fixture, "# recovered\r\n");
    fs::write(fixture.project.join(TEXT), PLAIN).unwrap();
    fs::write(fixture.project.join("src/other.py"), "other()\n").unwrap();
    let (app, view) = reopen(cx, &fixture);
    view.simulate_input("# 新 ");
    click(view, "tree-src/scratch.txt");
    click(view, "btn-edit");
    view.simulate_input("乙稿 ");
    quick_open(view, &app, "ddpm.md");
    app.update_in(view, |app, window, cx| {
        assert!(app.open_paired_source(SOURCE, None, window, cx));
        let saved = app.editor.as_ref().unwrap().text();
        assert!(saved.contains("新") && saved.contains("recovered"));
        app.save_editor(window, cx);
        assert!(app.guard_source_backups(cx));
        assert!(app.open_tree_source("src/other.py", window, cx));
        assert!(app.open_tree_source(SOURCE, window, cx));
        let editor = app.editor.as_ref().unwrap();
        assert_eq!(editor.text(), saved);
        assert!(!editor.dirty() && app.editor_error.is_none());
        assert!(app.has_parked_source_draft(TEXT));
    });
    tick(view);
    assert!(cached(&app, view, SOURCE).is_none());
    assert_eq!(
        cached(&app, view, TEXT).unwrap().text,
        format!("乙稿 {PLAIN}")
    );
}

#[gpui::test]
fn pending_delete_blocks_close_and_never_restores_a_discarded_row(cx: &mut TestAppContext) {
    let fixture = setup_project();
    seed(&fixture, "# discard me\r\n");
    fs::write(fixture.project.join(TEXT), PLAIN).unwrap();
    let (app, view) = reopen(cx, &fixture);
    app.update_in(view, |app, window, cx| {
        assert!(app.editor.as_ref().unwrap().dirty());
        app.reload_editor(window, cx);
        assert!(!app.on_window_should_close(window, cx));
        assert!(app.status.message.contains("草稿"));
        app.open_document(TEXT, cx);
        app.open_document(SOURCE, cx);
        app.start_editing(window, cx);
        assert_eq!(app.editor.as_ref().unwrap().text(), PYTHON);
    });
    view.run_until_parked();
    view.simulate_input("# new ");
    tick(view);
    let latest = cached(&app, view, SOURCE).unwrap();
    assert_eq!(latest.text, format!("# new {PYTHON}"));
    view.simulate_input("newer ");
    view.simulate_keystrokes("ctrl-s");
    tick(view);
    assert!(cached(&app, view, SOURCE).is_none());
    assert_eq!(
        fs::read_to_string(fixture.project.join(SOURCE)).unwrap(),
        format!("# new newer {PYTHON}")
    );
}
