use super::*;
use crate::app::tests::{pump_visual_until, Fixture};
use gpui::VisualTestContext;

const SOURCE: &str = "src/train.py";
const MIXED: &str = "first\nsecond\r\n";
const EXTERNAL: &str = "external()\n";

fn standalone<'a>(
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
        assert!(app.reading_pair.is_none());
        assert_eq!(app.component.is_none(), original == MIXED);
    });
    view.run_until_parked();
    (app, view)
}

#[gpui::test]
fn fallback_draft_blocks_close(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let (app, view) = standalone(cx, &fixture, MIXED);
    view.simulate_input("local ");
    app.update_in(view, |app, window, cx| {
        assert!(app.editor.as_ref().unwrap().dirty());
        assert!(!app.on_window_should_close(window, cx));
        assert!(app.status.message.contains("未保存"));
    });
    view.simulate_keystrokes("ctrl-z");
    app.update_in(view, |app, window, cx| {
        assert!(app.on_window_should_close(window, cx));
    });
}

#[gpui::test]
fn fallback_draft_blocks_project_switch(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let other = setup_project();
    let (app, view) = standalone(cx, &fixture, MIXED);
    view.simulate_input("local ");
    app.update_in(view, |app, _, cx| {
        let generation = app.session.as_ref().unwrap().generation();
        app.load_project(other.project, cx);
        assert_eq!(app.session.as_ref().unwrap().generation(), generation);
        assert_eq!(
            app.editor.as_ref().unwrap().text(),
            format!("local {MIXED}")
        );
        assert!(app.status.message.contains("未保存"));
    });
}

#[gpui::test]
fn close_cleanup_rechecks_new_standalone_draft(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let (app, view) = standalone(cx, &fixture, MIXED);
    app.update_in(view, |app, window, cx| {
        app.start_window_close_cleanup_with_timeout(window, cx, Duration::from_secs(1));
        assert!(app.window_close_waiting);
        app.editor
            .as_mut()
            .unwrap()
            .replace_selection("local ")
            .unwrap();
    });
    view.run_until_parked();
    view.executor().advance_clock(Duration::from_millis(100));
    pump_visual_until(view, &app, |app| !app.window_close_waiting);
    app.read_with(&*view, |app, _| {
        assert!(
            app.status.message.contains("未保存"),
            "{}",
            app.status.message
        );
        assert_eq!(
            app.editor.as_ref().unwrap().text(),
            format!("local {MIXED}")
        );
    });
}

fn conflict(view: &mut VisualTestContext, fixture: &Fixture) {
    view.simulate_input("local ");
    view.run_until_parked();
    fs::write(fixture.project.join(SOURCE), EXTERNAL).unwrap();
    view.simulate_keystrokes("ctrl-s");
    view.run_until_parked();
    assert!(view.debug_bounds("editor-error").is_some());
}

fn undo_and_save(view: &mut VisualTestContext, app: &Entity<HeronApp>) {
    view.simulate_keystrokes("ctrl-z");
    view.run_until_parked();
    view.simulate_keystrokes("ctrl-s");
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert!(!app.editor.as_ref().unwrap().dirty());
        assert!(app.editor_error.is_some(), "{}", app.status.message);
        assert!(app.status.message.contains("重新载入"));
    });
    assert!(view.debug_bounds("btn-reload-file").is_some());
}

#[gpui::test]
fn writing_round_trip_preserves_the_original_file_conflict(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let (app, view) = standalone(cx, &fixture, MIXED);
    conflict(view, &fixture);
    click(view, "btn-reload-file");
    view.simulate_keystrokes("ctrl-z");
    view.run_until_parked();
    let error = app.update_in(view, |app, window, cx| {
        let error = app.editor_error.clone().unwrap();
        assert!(!app.editor.as_ref().unwrap().dirty());
        app.switch_center_view(CenterView::Writing, window, cx);
        assert!(app.center_view == CenterView::Writing);
        assert!(app.editor_error.is_none());
        error
    });
    app.update_in(view, |app, window, cx| {
        app.switch_center_view(CenterView::Document, window, cx);
        assert!(app.center_view == CenterView::Document);
        assert_eq!(app.editor.as_ref().unwrap().text(), MIXED);
        assert_eq!(app.editor_error.as_deref(), Some(error.as_str()));
        assert!(!app.confirming_file_reload());
        app.save_editor(window, cx);
        assert!(app.status.message.contains("重新载入"));
    });
    assert_eq!(
        fs::read_to_string(fixture.project.join(SOURCE)).unwrap(),
        EXTERNAL
    );
}

#[gpui::test]
fn fallback_conflict_survives_undo_clean_save_and_reload_failure(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let path = fixture.project.join(SOURCE);
    let (app, view) = standalone(cx, &fixture, MIXED);
    conflict(view, &fixture);
    undo_and_save(view, &app);
    assert_eq!(fs::read_to_string(&path).unwrap(), EXTERNAL);
    fs::write(&path, b"\0\0\0\0").unwrap();
    click(view, "btn-reload-file");
    app.read_with(&*view, |app, _| {
        assert!(app.editor_error.is_some());
        assert_eq!(app.editor.as_ref().unwrap().text(), MIXED);
    });
    fs::write(&path, EXTERNAL).unwrap();
    click(view, "btn-reload-file");
    app.read_with(&*view, |app, _| {
        assert!(app.editor_error.is_none());
        assert_eq!(app.editor.as_ref().unwrap().text(), EXTERNAL);
    });
}

#[gpui::test]
fn component_conflict_survives_undo_clean_save_and_can_retry(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let original = "first()\r\n";
    let path = fixture.project.join(SOURCE);
    let (app, view) = standalone(cx, &fixture, original);
    conflict(view, &fixture);
    undo_and_save(view, &app);
    assert_eq!(fs::read_to_string(&path).unwrap(), EXTERNAL);
    fs::write(&path, original).unwrap();
    view.simulate_keystrokes("ctrl-y");
    view.run_until_parked();
    view.simulate_keystrokes("ctrl-s");
    view.run_until_parked();
    assert_eq!(
        fs::read_to_string(path).unwrap(),
        format!("local {original}")
    );
    assert!(view.debug_bounds("editor-error").is_none());
}

#[gpui::test]
fn fallback_preedit_blocks_file_actions(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let (app, view) = standalone(cx, &fixture, MIXED);
    app.update_in(view, |app, window, cx| {
        app.replace_and_mark_text_in_range(None, "词", Some(1..1), window, cx);
        assert!(app.editor_marked_range.is_some());
        app.save_editor(window, cx);
        assert_eq!(
            fs::read_to_string(fixture.project.join(SOURCE)).unwrap(),
            MIXED
        );
        app.reload_editor_action(window, cx);
        assert!(!app.on_window_should_close(window, cx));
        assert!(app.editor_marked_range.is_some());
        assert!(app.status.message.contains("选字"));
    });
}

#[gpui::test]
fn dirty_reload_confirmation_preserves_draft_on_cancel_or_failure(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let (app, view) = standalone(cx, &fixture, MIXED);
    conflict(view, &fixture);
    click(view, "btn-reload-file");
    assert!(view.debug_bounds("btn-confirm-reload").is_some());
    app.update_in(view, |app, window, cx| {
        assert!(!app.begin_writing_view(window, cx));
    });
    view.simulate_keystrokes("escape");
    view.run_until_parked();
    assert!(view.debug_bounds("btn-confirm-reload").is_none());
    view.simulate_keystrokes("ctrl-z");
    app.update_in(view, |app, window, _| {
        assert!(app.editor_focus.is_focused(window));
        assert_eq!(app.editor.as_ref().unwrap().text(), MIXED);
        assert!(app.editor_error.is_some());
    });
    view.simulate_keystrokes("ctrl-y");
    app.update_in(view, |app, window, _| {
        assert!(app.editor_focus.is_focused(window));
        assert_eq!(
            app.editor.as_ref().unwrap().text(),
            format!("local {MIXED}")
        );
    });
    click(view, "btn-reload-file");
    click(view, "btn-cancel-reload");
    app.update_in(view, |app, window, _| {
        assert!(app.editor_focus.is_focused(window));
        assert_eq!(
            app.editor.as_ref().unwrap().text(),
            format!("local {MIXED}")
        );
    });
    click(view, "btn-reload-file");
    fs::write(fixture.project.join(SOURCE), b"\0\0\0\0").unwrap();
    click(view, "btn-confirm-reload");
    app.read_with(&*view, |app, _| {
        assert!(app.editor_error.is_some());
        assert_eq!(
            app.editor.as_ref().unwrap().text(),
            format!("local {MIXED}")
        );
    });
    view.simulate_keystrokes("ctrl-z");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.editor.as_ref().unwrap().text(), MIXED)
    });
}
