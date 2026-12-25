use super::*;
use crate::app::editor::anchors::selection_anchor;
use crate::app::tests::{click, setup_project, Fixture};
use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext};
use std::fs;

const PATH: &str = "src/train.py";
const SOURCE: &str = "pass\n# 😀甲one\n# 乙😀two\nend\n";
const SNIPPET: &str = "甲one\n# 乙😀t";
const START: Position = Position { line: 1, column: 3 };
const END: Position = Position { line: 2, column: 5 };

fn open<'a>(
    cx: &'a mut TestAppContext,
    fixture: &Fixture,
    crlf: bool,
) -> (
    Entity<HeronApp>,
    Entity<EditorState>,
    &'a mut VisualTestContext,
) {
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    fs::write(project.join(PATH), normalize_line_endings(SOURCE, crlf)).unwrap();
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    view.simulate_resize(size(px(1440.), px(900.)));
    view.run_until_parked();
    app.update_in(view, |app, _, cx| app.open_document(PATH, cx));
    view.run_until_parked();
    click(view, "btn-edit");
    let state = app.read_with(&*view, |app, _| {
        app.component.as_ref().unwrap().state.clone()
    });
    (app, state, view)
}

fn bytes() -> Range<usize> {
    let start = SOURCE.find(SNIPPET).unwrap();
    start..start + SNIPPET.len()
}

fn check_selection(app: &HeronApp, reversed: bool) {
    let editor = app.editor.as_ref().unwrap();
    let (anchor, head) = if reversed { (END, START) } else { (START, END) };
    assert_eq!(
        editor.selection(),
        TextRange {
            start: START,
            end: END
        }
    );
    assert_eq!(app.editor_anchor, Some(anchor));
    assert_eq!(app.editor_cursor_position(), Some(head));
    assert_eq!(app.document.as_ref().unwrap().line, head.line as u32 + 1);
    assert_eq!(
        app.component_selection_chars(),
        Some(SNIPPET.chars().count())
    );
    let code = selection_anchor(editor, PATH).unwrap();
    assert_eq!((code.start, code.end), (2, 3));
    assert_eq!((code.start_column, code.end_column), (Some(5), Some(7)));
    assert_eq!(code.snippet, SNIPPET);
}

#[gpui::test]
fn mouse_direction_keyboard_extension_and_collapse(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let (app, state, view) = open(cx, &fixture, true);
    let (start, end) = state.read_with(&*view, |state, _| {
        let caret = |offset| state.range_to_bounds(&(offset..offset)).unwrap().center();
        (caret(bytes().start), caret(bytes().end))
    });
    for (from, to, reversed) in [(start, end, false), (end, start, true)] {
        view.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
        view.simulate_mouse_move(to, Some(MouseButton::Left), Modifiers::none());
        view.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
        view.run_until_parked();
        assert_eq!(
            state.read_with(&*view, |state, _| state.selected_range()),
            bytes()
        );
        app.read_with(&*view, |app, _| check_selection(app, reversed));
    }
    view.simulate_keystrokes("shift-left");
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert_eq!(app.editor_anchor, Some(END));
        assert_eq!(
            app.editor_cursor_position(),
            Some(Position { line: 1, column: 2 })
        );
        assert_eq!(
            app.component_selection_chars(),
            Some(SNIPPET.chars().count() + 1)
        );
    });
    view.simulate_keystrokes("right");
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert_eq!(app.editor_anchor, None);
        assert_eq!(app.component_selection_chars(), None);
        assert_eq!(
            app.editor.as_ref().unwrap().selection(),
            TextRange::cursor(END)
        );
    });
}

#[gpui::test]
fn reverse_primary_survives_save_reentry_edit_and_undo(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let (app, state, view) = open(cx, &fixture, true);
    let selections = vec![(bytes(), true), (0..4, false)];
    state.update_in(view, |state, _, cx| {
        state.set_selections(selections.clone(), cx)
    });
    view.run_until_parked();
    view.simulate_keystrokes("ctrl-s");
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        check_selection(app, true);
        assert_eq!(app.saved_reading_position(PATH).unwrap().line, 2);
    });
    click(view, "btn-stop-edit");
    click(view, "btn-edit");
    assert_eq!(
        state.read_with(&*view, |state, _| state.selections()),
        selections
    );
    app.read_with(&*view, |app, _| check_selection(app, true));
    view.simulate_keystrokes("escape");
    view.run_until_parked();
    assert_eq!(
        state.read_with(&*view, |state, _| state.selections()),
        &selections[..1]
    );
    view.simulate_input("x");
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        let editor = app.editor.as_ref().unwrap();
        assert_eq!(editor.text(), "pass\r\n# 😀xwo\r\nend\r\n");
        assert_eq!(
            editor.selection(),
            TextRange::cursor(Position { line: 1, column: 4 })
        );
        assert_eq!(app.editor_anchor, None);
        assert!(selection_anchor(editor, PATH).is_none());
    });
    view.simulate_keystrokes("ctrl-z");
    view.run_until_parked();
    app.read_with(&*view, |app, _| check_selection(app, true));
    view.simulate_keystrokes("ctrl-y");
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert_eq!(app.component.as_ref().unwrap().state, state);
        assert_eq!(app.component_selection_chars(), None);
        assert_eq!(
            app.editor_cursor_position(),
            Some(Position { line: 1, column: 4 })
        );
    });
}

#[gpui::test]
fn ime_preedit_keeps_last_confirmed_selection(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let (app, state, view) = open(cx, &fixture, false);
    for reversed in [false, true] {
        state.update_in(view, |state, _, cx| {
            state.set_selected_range_with_direction(bytes(), reversed, cx);
        });
        view.run_until_parked();
        app.read_with(&*view, |app, _| check_selection(app, reversed));
    }
    state.update_in(view, |state, window, cx| {
        state.replace_and_mark_text_in_range(None, "ni", Some(2..2), window, cx);
    });
    view.run_until_parked();
    app.read_with(&*view, |app, _| check_selection(app, true));
    state.update_in(view, |state, window, cx| {
        state.replace_text_in_range(None, "你", window, cx);
    });
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        let editor = app.editor.as_ref().unwrap();
        assert_eq!(editor.text(), SOURCE.replace(SNIPPET, "你"));
        assert_eq!(
            editor.selection(),
            TextRange::cursor(Position { line: 1, column: 4 })
        );
        assert_eq!(app.component_selection_chars(), None);
    });
}
