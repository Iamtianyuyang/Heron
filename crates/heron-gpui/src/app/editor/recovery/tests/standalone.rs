use super::*;
use crate::app::tests::Fixture;
use gpui::Focusable;

const PYTHON: &str = "value = 1\r\n";
const MIXED: &str = "first\nsecond\r\n";

fn dirty<'a>(
    cx: &'a mut TestAppContext,
    fixture: &Fixture,
    original: &str,
) -> (Entity<HeronApp>, &'a mut VisualTestContext) {
    fs::write(fixture.project.join(SOURCE), original).unwrap();
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    app.update_in(view, |app, window, cx| {
        app.open_document(SOURCE, cx);
        app.start_editing(window, cx);
        assert_eq!(app.component.is_some(), original == PYTHON);
    });
    view.run_until_parked();
    assert!(view.debug_bounds("btn-revert-file").is_none());
    view.simulate_input("local ");
    view.run_until_parked();
    (app, view)
}

#[gpui::test]
fn recovery_status_external_change(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let (app, view) = dirty(cx, &fixture, PYTHON);
    fs::write(fixture.project.join(SOURCE), "external\n").unwrap();
    view.simulate_keystrokes("ctrl-s");
    view.run_until_parked();
    assert!(view.debug_bounds("editor-error").is_some());
    assert!(view.debug_bounds("btn-reload-file").is_some());
    app.update(view, |app, _| {
        let error = app.editor_error.clone().unwrap();
        assert_eq!(app.status.message, error);
        assert_eq!(app.status_bar_message(), None);
        assert_eq!(app.external_change_path(), Some(SOURCE));
        assert!(app.editor.as_ref().unwrap().dirty());
        app.editing = false;
        assert_eq!(app.status_bar_message(), Some(error.as_str()));
        app.editing = true;
        app.status.message.push('!');
        assert_eq!(app.status_bar_message(), Some(app.status.message.as_str()));
        app.editor_error = Some(app.status.message.clone());
        assert_eq!(app.external_change_path(), None);
        assert_eq!(app.status_bar_message(), Some(app.status.message.as_str()));
    });
}

#[gpui::test]
fn component_cancel_keeps_history_then_reverts_latest_disk(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let path = fixture.project.join(SOURCE);
    let (app, view) = dirty(cx, &fixture, PYTHON);
    view.simulate_keystrokes("shift-left shift-left");
    view.run_until_parked();
    let selection = app.read_with(&*view, |app, _| app.editor.as_ref().unwrap().selection());
    assert_ne!(selection.start, selection.end);
    for escape in [true, false] {
        request_revert(view);
        if escape {
            view.simulate_keystrokes("escape");
            view.run_until_parked();
        } else {
            click(view, "btn-cancel-reload");
        }
        assert!(view.debug_bounds("btn-confirm-reload").is_none());
        app.update_in(view, |app, window, cx| {
            let editor = app.editor.as_ref().unwrap();
            assert!(editor.dirty());
            assert_eq!(editor.selection(), selection);
            assert_eq!(editor.text(), format!("local {PYTHON}"));
            let state = &app.component.as_ref().unwrap().state;
            assert!(state.read(cx).focus_handle(cx).is_focused(window));
        });
        assert_eq!(fs::read_to_string(&path).unwrap(), PYTHON);
    }
    view.simulate_keystrokes("ctrl-z");
    view.run_until_parked();
    assert!(view.debug_bounds("btn-revert-file").is_none());
    view.simulate_keystrokes("ctrl-y");
    view.run_until_parked();
    request_revert(view);
    let external = "external = '新'\r\n";
    fs::write(&path, external).unwrap();
    click(view, "btn-confirm-reload");
    view.simulate_keystrokes("ctrl-z");
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        let editor = app.editor.as_ref().unwrap();
        assert!(app.component.is_some() && !editor.dirty() && app.editor_error.is_none());
        assert_eq!(editor.text(), external);
    });
    assert_eq!(fs::read_to_string(path).unwrap(), external);
    assert!(view.debug_bounds("btn-revert-file").is_none());
}

#[gpui::test]
fn edits_and_component_composition_invalidate_revert(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let (app, view) = dirty(cx, &fixture, PYTHON);
    request_revert(view);
    view.simulate_input("more ");
    view.run_until_parked();
    assert!(view.debug_bounds("btn-confirm-reload").is_none());
    let state = app.read_with(&*view, |app, _| {
        app.component.as_ref().unwrap().state.clone()
    });
    state.update_in(view, |state, window, cx| {
        state.replace_and_mark_text_in_range(None, "ni", Some(2..2), window, cx);
    });
    click(view, "btn-revert-file");
    assert!(view.debug_bounds("btn-confirm-reload").is_none());
    state.update_in(view, |state, window, cx| {
        assert!(state.is_composing() && state.focus_handle(cx).is_focused(window));
        state.replace_text_in_range(None, "你", window, cx);
    });
    view.run_until_parked();
    request_revert(view);
    view.simulate_keystrokes("ctrl-s");
    view.run_until_parked();
    assert!(view.debug_bounds("btn-confirm-reload").is_none());
    assert_eq!(
        fs::read_to_string(fixture.project.join(SOURCE)).unwrap(),
        format!("local more 你{PYTHON}")
    );
}

#[gpui::test]
fn fallback_failed_revert_keeps_draft_and_undo_then_requires_new_consent(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let path = fixture.project.join(SOURCE);
    let (app, view) = dirty(cx, &fixture, MIXED);
    request_revert(view);
    fs::write(&path, b"\0\0\0\0").unwrap();
    click(view, "btn-confirm-reload");
    assert!(view.debug_bounds("btn-confirm-reload").is_none());
    app.update_in(view, |app, window, _| {
        let editor = app.editor.as_ref().unwrap();
        assert!(app.editor_focus.is_focused(window));
        assert!(app.editor_error.is_some() && editor.dirty());
        assert_eq!(editor.text(), format!("local {MIXED}"));
    });
    assert_eq!(fs::read(&path).unwrap().as_slice(), b"\0\0\0\0");
    view.simulate_keystrokes("ctrl-z");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.editor.as_ref().unwrap().text(), MIXED);
    });
    view.simulate_keystrokes("ctrl-y");
    view.run_until_parked();
    fs::write(&path, "latest\n").unwrap();
    click(view, "btn-reload-file");
    click(view, "btn-confirm-reload");
    app.read_with(&*view, |app, _| {
        let editor = app.editor.as_ref().unwrap();
        assert!(!editor.dirty() && app.editor_error.is_none());
        assert_eq!(editor.text(), "latest\n");
    });
}
