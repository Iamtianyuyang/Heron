use super::*;
use crate::app::tests::{click, pump_visual_until, setup_project};
use gpui::{ClipboardItem, TestAppContext};
use std::fs;

#[gpui::test]
fn outline_jump_unfolds_only_the_class_hiding_the_method(cx: &mut TestAppContext) {
    let fixture = setup_project();
    fs::write(
        fixture.project.join("src/model.py"),
        concat!(
            "class Model:\n",
            "    def forward(self, x):\n",
            "        return x\n",
            "\n",
            "class Other:\n",
            "    def reset(self):\n",
            "        pass\n",
        ),
    )
    .unwrap();
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    view.run_until_parked();
    app.update_in(view, |app, _, cx| app.open_document("src/model.py", cx));
    view.run_until_parked();
    click(view, "btn-edit");
    click(view, "btn-sidebar-outline");
    let state = app.read_with(&*view, |app, _| {
        app.component.as_ref().unwrap().state.clone()
    });
    state.update(view, |state, cx| {
        assert!(state.set_folded(0, true, cx));
        assert!(state.set_folded(4, true, cx));
    });
    view.run_until_parked();
    state.read_with(&*view, |state, _| {
        assert!(state.display_map().is_buffer_line_hidden(1));
        assert!(state.row_bounds(1).is_none());
    });
    click(view, "outline-row-1");
    state.read_with(&*view, |state, _| {
        assert!(!state.display_map().is_buffer_line_hidden(1));
        assert!(state.display_map().is_buffer_line_hidden(5));
        assert_eq!(state.cursor_position(), EditorPosition::new(1, 0));
        let row = state.row_bounds(1).unwrap();
        assert!(state.input_bounds().contains(&row.center()));
    });
    app.read_with(&*view, |app, _| {
        assert_eq!(app.document.as_ref().unwrap().line, 2);
        assert!(!app.editor.as_ref().unwrap().dirty());
    });
}

#[gpui::test]
fn quick_open_tree_history_save_and_external_conflict(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let file = fixture.project.join("src/train.py");
    let original = "\u{feff}label = '中文😀'\r\n";
    fs::write(&file, original).unwrap();
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1440.), px(900.)));
    view.run_until_parked();
    app.update_in(view, |app, window, cx| window.focus(&app.root_focus, cx));
    view.simulate_keystrokes("ctrl-p");
    view.simulate_input("train.py");
    assert!(app.read_with(&*view, |app, _| app.search_open
        && app.search_query == "train.py"));
    pump_visual_until(view, &app, |app| {
        !app.search_loading && !app.search_results.is_empty()
    });
    view.simulate_keystrokes("enter");
    view.run_until_parked();
    let component = app.read_with(&*view, |app, _| {
        app.component.as_ref().unwrap().state.clone()
    });
    assert_eq!(
        component.read_with(&*view, |state, _| state.value()),
        "label = '中文😀'\n"
    );
    view.simulate_keystrokes("ctrl-f");
    view.run_until_parked();
    view.update(|window, cx| assert!(!component.read(cx).focus_handle(cx).is_focused(window)));
    view.write_to_clipboard(ClipboardItem::new_string("label\r\nnext".into()));
    view.simulate_keystrokes("ctrl-v");
    view.run_until_parked();
    assert_eq!(
        component.read_with(&*view, |state, _| state.value()),
        "label = '中文😀'\n"
    );
    assert!(!app.read_with(&*view, |app, _| app.editor.as_ref().unwrap().dirty()));
    view.simulate_keystrokes("escape");
    view.run_until_parked();
    view.update(|window, cx| assert!(component.read(cx).focus_handle(cx).is_focused(window)));
    view.write_to_clipboard(ClipboardItem::new_string("# 标注😀\r\n".into()));
    view.simulate_keystrokes("ctrl-v");
    view.run_until_parked();
    let changed = "\u{feff}# 标注😀\r\nlabel = '中文😀'\r\n";
    app.read_with(&*view, |app, _| {
        assert_eq!(
            app.editor.as_ref().unwrap().text(),
            changed.trim_start_matches('\u{feff}')
        );
        assert!(app.editor.as_ref().unwrap().dirty());
    });
    app.update_in(view, |app, window, cx| {
        assert!(!app.on_window_should_close(window, cx))
    });
    click(view, "btn-stop-edit");
    assert!(app.read_with(&*view, |app, _| app.editing));
    view.update(|window, cx| assert!(component.read(cx).focus_handle(cx).is_focused(window)));
    view.simulate_keystrokes("ctrl-z");
    view.run_until_parked();
    assert!(!app.read_with(&*view, |app, _| app.editor.as_ref().unwrap().dirty()));
    view.simulate_keystrokes("ctrl-y");
    view.run_until_parked();
    assert!(app.read_with(&*view, |app, _| app.editor.as_ref().unwrap().dirty()));
    view.simulate_keystrokes("ctrl-s");
    view.run_until_parked();
    assert_eq!(fs::read(&file).unwrap(), changed.as_bytes());
    click(view, "btn-stop-edit");
    click(view, "btn-edit");
    view.simulate_keystrokes("ctrl-z");
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert!(app.editor.as_ref().unwrap().dirty());
        assert_eq!(
            app.editor.as_ref().unwrap().text(),
            original.trim_start_matches('\u{feff}')
        );
    });
    view.simulate_keystrokes("ctrl-shift-z");
    view.run_until_parked();
    assert!(!app.read_with(&*view, |app, _| app.editor.as_ref().unwrap().dirty()));
    click(view, "btn-undo");
    assert!(app.read_with(&*view, |app, _| app.editor.as_ref().unwrap().dirty()));
    click(view, "btn-undo");
    view.simulate_keystrokes("ctrl-z");
    view.run_until_parked();
    click(view, "btn-redo");
    app.read_with(&*view, |app, _| {
        assert!(!app.editor.as_ref().unwrap().dirty());
        assert_eq!(app.session.as_ref().unwrap().state().registry_revision, 1);
    });
    click(view, "btn-stop-edit");
    click(view, "tree-src/train.py");
    assert!(app.read_with(&*view, |app, _| app.editing
        && app.component.as_ref().unwrap().state == component));
    view.simulate_input("x");
    view.run_until_parked();
    fs::write(&file, "external = 1\n").unwrap();
    view.simulate_keystrokes("ctrl-s");
    view.run_until_parked();
    assert!(view.debug_bounds("editor-error").is_some());
    assert!(component.read_with(&*view, |state, _| state.value().contains('x')));
    assert_eq!(fs::read_to_string(&file).unwrap(), "external = 1\n");
    click(view, "btn-reload-file");
    view.simulate_input("y");
    view.run_until_parked();
    assert!(view.debug_bounds("btn-confirm-reload").is_none());
    click(view, "btn-reload-file");
    view.simulate_keystrokes("ctrl-s");
    view.run_until_parked();
    assert!(view.debug_bounds("btn-confirm-reload").is_none());
    click(view, "btn-reload-file");
    click(view, "btn-confirm-reload");
    view.simulate_input("#");
    view.simulate_keystrokes("ctrl-s");
    view.run_until_parked();
    assert_eq!(fs::read_to_string(&file).unwrap(), "#external = 1\n");
}

#[gpui::test]
fn ime_commit_undo_redo_and_mixed_endings_fallback(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let file = fixture.project.join("src/train.py");
    fs::write(&file, "name = '😀'\r\n").unwrap();
    fs::write(fixture.project.join("src/mixed.py"), "first\nsecond\r\n").unwrap();
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1440.), px(900.)));
    view.run_until_parked();
    app.update_in(view, |app, _, cx| app.open_document("src/train.py", cx));
    view.run_until_parked();
    click(view, "btn-edit");
    let state = app.read_with(&*view, |app, _| {
        app.component.as_ref().unwrap().state.clone()
    });
    state.update_in(view, |state, window, cx| {
        state.set_selections(vec![(12..12, false)], cx);
        state.replace_and_mark_text_in_range(None, "ni", Some(2..2), window, cx);
    });
    view.run_until_parked();
    assert!(!app.read_with(&*view, |app, _| app.editor.as_ref().unwrap().dirty()));
    app.update_in(view, |app, window, cx| {
        assert!(!app.on_window_should_close(window, cx));
        app.save_editor(window, cx);
        app.stop_editing(window, cx);
        app.open_document("src/mixed.py", cx);
        app.go_to_document_line(2, cx);
        app.switch_center_view(CenterView::Writing, window, cx);
        assert_eq!(app.center_view, CenterView::Document);
        assert!(app.editing);
        assert_eq!(app.document.as_ref().unwrap().path, "src/train.py");
    });
    view.simulate_keystrokes("ctrl-p ctrl-f");
    view.run_until_parked();
    assert!(!app.read_with(&*view, |app, _| app.search_open));
    view.update(|window, cx| {
        assert!(state.read(cx).focus_handle(cx).is_focused(window));
        assert!(state.read(cx).is_composing());
    });
    assert_eq!(fs::read_to_string(&file).unwrap(), "name = '😀'\r\n");
    state.update_in(view, |state, window, cx| {
        state.replace_text_in_range(None, "你", window, cx)
    });
    view.run_until_parked();
    assert_eq!(
        app.read_with(&*view, |app, _| app.editor.as_ref().unwrap().text()),
        "name = '😀你'\r\n"
    );
    view.simulate_keystrokes("ctrl-z");
    view.run_until_parked();
    assert!(!app.read_with(&*view, |app, _| app.editor.as_ref().unwrap().dirty()));
    view.simulate_keystrokes("ctrl-y");
    view.run_until_parked();
    assert!(app.read_with(&*view, |app, _| app.editor.as_ref().unwrap().dirty()));
    view.simulate_keystrokes("ctrl-s");
    view.run_until_parked();
    assert_eq!(fs::read_to_string(&file).unwrap(), "name = '😀你'\r\n");
    click(view, "tree-src/mixed.py");
    app.read_with(&*view, |app, _| {
        assert!(app.editing && app.component.is_none());
        assert_eq!(app.editor.as_ref().unwrap().text(), "first\nsecond\r\n");
    });
}
