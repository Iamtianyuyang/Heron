use super::*;
use crate::app::tests::{pump_visual_until, Fixture};
use gpui::{Focusable, VisualTestContext};

mod close;
mod guards;
mod paper;
mod restart;
mod search;

const SOURCE: &str = "src/train.py";
const TEXT: &str = "src/scratch.txt";
const PYTHON: &str = "label = '中文'\r\n";
const PLAIN: &str = "scratch\r\n";

fn workspace<'a>(
    cx: &'a mut TestAppContext,
    fixture: &Fixture,
) -> (Entity<HeronApp>, &'a mut VisualTestContext) {
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    fs::write(project.join(SOURCE), PYTHON).unwrap();
    fs::write(project.join(TEXT), PLAIN).unwrap();
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    app.update_in(view, |app, window, cx| {
        app.open_document(SOURCE, cx);
        app.start_editing(window, cx);
    });
    pump_visual_until(view, &app, |app| app.tree.index_of(TEXT).is_some());
    (app, view)
}

fn quick_open(view: &mut VisualTestContext, app: &Entity<HeronApp>, name: &str) {
    click(view, "btn-quick-open");
    view.simulate_input(name);
    pump_visual_until(view, app, |app| {
        !app.search_loading && !app.search_results.is_empty()
    });
    view.simulate_keystrokes("enter");
    view.run_until_parked();
    assert!(!app.read_with(&*view, |app, _| app.search_open));
}

#[gpui::test]
fn tree_round_trip_preserves_both_editors_and_saves_only_current(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let (app, view) = workspace(cx, &fixture);
    let source = fixture.project.join(SOURCE);
    let text = fixture.project.join(TEXT);
    view.simulate_input("# A ");
    view.simulate_keystrokes("shift-left shift-left");
    view.run_until_parked();
    let selection = app.read_with(&*view, |app, _| app.editor.as_ref().unwrap().selection());
    assert_ne!(selection.start, selection.end);
    click(view, "tree-src/scratch.txt");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.document.as_ref().unwrap().path, TEXT);
        assert!(!app.editing && app.reading_pair.is_none());
        assert!(app.has_parked_source_draft(SOURCE));
    });
    assert!(view.debug_bounds("desk-drafts").is_some());
    click(view, "btn-edit");
    view.simulate_input("B ");
    view.simulate_keystrokes("shift-left");
    let (range, anchor) = app.read_with(&*view, |app, _| {
        (app.editor.as_ref().unwrap().selection(), app.editor_anchor)
    });
    assert_ne!(range.start, range.end);
    click(view, "tree-src/train.py");
    app.update_in(view, |app, window, cx| {
        assert_eq!(app.document.as_ref().unwrap().path, SOURCE);
        assert!(app.has_parked_source_draft(TEXT));
        assert_eq!(app.editor.as_ref().unwrap().selection(), selection);
        assert_eq!(app.editor.as_ref().unwrap().text(), format!("# A {PYTHON}"));
        let state = &app.component.as_ref().unwrap().state;
        assert!(state.read(cx).focus_handle(cx).is_focused(window));
    });
    assert_eq!(fs::read_to_string(&source).unwrap(), PYTHON);
    assert_eq!(fs::read_to_string(&text).unwrap(), PLAIN);
    view.simulate_keystrokes("ctrl-z");
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert_eq!(app.editor.as_ref().unwrap().text(), PYTHON);
    });
    view.simulate_keystrokes("ctrl-y ctrl-s");
    view.run_until_parked();
    assert_eq!(
        fs::read_to_string(&source).unwrap(),
        format!("# A {PYTHON}")
    );
    assert_eq!(fs::read_to_string(&text).unwrap(), PLAIN);
    click(view, "desk-drafts");
    assert!(view.debug_bounds("desk-drafts").is_none());
    app.update_in(view, |app, window, _| {
        assert!(app.editing && app.editor_focus.is_focused(window));
        assert!(app.component.is_none());
        assert_eq!(app.editor.as_ref().unwrap().selection(), range);
        assert_eq!(app.editor_anchor, anchor);
        assert_eq!(app.editor.as_ref().unwrap().text(), format!("B {PLAIN}"));
    });
    click(view, "btn-undo");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.editor.as_ref().unwrap().text(), PLAIN);
    });
    click(view, "btn-redo");
    view.simulate_keystrokes("ctrl-s");
    assert_eq!(fs::read_to_string(text).unwrap(), format!("B {PLAIN}"));
    assert_eq!(fs::read_to_string(source).unwrap(), format!("# A {PYTHON}"));
}

#[gpui::test]
fn quick_open_restores_python_identity_and_detects_external_changes(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let source = fixture.project.join(SOURCE);
    let other = fixture.project.join("src/other.py");
    fs::write(&other, "other()\n").unwrap();
    let (app, view) = workspace(cx, &fixture);
    let original = app.read_with(&*view, |app, _| {
        app.component.as_ref().unwrap().state.clone()
    });
    view.simulate_input("# draft ");
    quick_open(view, &app, "other.py");
    app.update_in(view, |app, window, cx| {
        assert_eq!(app.document.as_ref().unwrap().path, "src/other.py");
        let active = &app.component.as_ref().unwrap().state;
        assert!(active != &original);
        assert!(active.read(cx).focus_handle(cx).is_focused(window));
    });
    view.simulate_input("# other ");
    fs::write(&source, "external()\n").unwrap();
    quick_open(view, &app, "train.py");
    app.update_in(view, |app, window, cx| {
        assert!(app.component.as_ref().unwrap().state == original);
        assert!(original.read(cx).focus_handle(cx).is_focused(window));
        assert!(app.editor_error.is_some());
        assert_eq!(
            app.editor.as_ref().unwrap().text(),
            format!("# draft {PYTHON}")
        );
    });
    view.simulate_keystrokes("ctrl-s");
    assert_eq!(fs::read_to_string(&source).unwrap(), "external()\n");
    click(view, "btn-reload-file");
    assert!(view.debug_bounds("btn-confirm-reload").is_some());
    click(view, "desk-drafts");
    assert!(view.debug_bounds("editor-error").is_none());
    view.simulate_keystrokes("ctrl-s");
    assert_eq!(fs::read_to_string(other).unwrap(), "# other other()\n");
    click(view, "desk-drafts");
    assert!(view.debug_bounds("btn-confirm-reload").is_none());
    view.simulate_keystrokes("ctrl-z");
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert!(!app.editor.as_ref().unwrap().dirty() && app.editor_error.is_some());
    });
    quick_open(view, &app, "scratch.txt");
    click(view, "desk-drafts");
    assert!(view.debug_bounds("editor-error").is_some());
    view.simulate_keystrokes("ctrl-y");
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert_eq!(
            app.editor.as_ref().unwrap().text(),
            format!("# draft {PYTHON}")
        );
    });
    assert_eq!(fs::read_to_string(source).unwrap(), "external()\n");
}
