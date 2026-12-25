use super::*;

pub(super) fn search(view: &mut VisualTestContext, app: &Entity<HeronApp>, query: &str) {
    view.simulate_keystrokes("ctrl-shift-f");
    assert!(app.read_with(&*view, |app, _| app.search_open));
    view.simulate_input(query);
    pump_visual_until(view, app, |app| !app.search_loading);
    app.read_with(&*view, |app, _| {
        assert_eq!(app.search_query, query);
        assert!(app.search_error.is_none());
        assert_eq!(app.search_results.len(), 1, "search for {query}");
        assert!(matches!(app.search_results[0], SearchResult::Content(_)));
    });
}

#[gpui::test]
fn content_search_round_trip_preserves_python_and_text_edits(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let (app, view) = workspace(cx, &fixture);
    let text = fixture.project.join(TEXT);
    let plain = "\r\n文本样例\r\n";
    fs::write(&text, plain).unwrap();
    let component = app.read_with(&*view, |app, _| {
        app.component.as_ref().unwrap().state.clone()
    });
    let prefix = "# first\r\n# second\r\n# 样例已核对\r\n";
    view.write_to_clipboard(gpui::ClipboardItem::new_string(prefix.into()));
    view.simulate_keystrokes("ctrl-v ctrl-home");
    view.run_until_parked();
    search(view, &app, "文本样例");
    view.simulate_keystrokes("enter");
    app.update_in(view, |app, window, _| {
        assert_eq!(app.document.as_ref().unwrap().path, TEXT);
        assert_eq!(app.document.as_ref().unwrap().line, 2);
        assert!(!app.editing && app.reading_pair.is_none());
        assert_eq!(app.preview_line_color(1), PANEL);
        assert_eq!(app.preview_line_color(2), EDITOR_CURRENT_LINE);
        assert!(app.highlight.is_none());
        assert!(app.has_parked_source_draft(SOURCE));
        assert!(app.root_focus.is_focused(window));
    });
    click(view, "btn-edit");
    app.update_in(view, |app, window, _| {
        assert!(app.editing && app.editor_focus.is_focused(window));
        assert_eq!(app.editor_cursor_position().unwrap().line, 1);
    });
    view.simulate_input("样例本地修改");
    view.simulate_keystrokes("ctrl-home");
    search(view, &app, "样例已核对");
    view.simulate_keystrokes("enter");
    app.update_in(view, |app, window, cx| {
        assert_eq!(app.document.as_ref().unwrap().path, SOURCE);
        assert!(app.has_parked_source_draft(TEXT));
        assert!(app.component.as_ref().unwrap().state == component);
        assert!(component.read(cx).focus_handle(cx).is_focused(window));
        assert_eq!(app.editor_cursor_position().unwrap().line, 2);
        assert_eq!(app.document.as_ref().unwrap().line, 3);
        assert_eq!(
            app.editor.as_ref().unwrap().text(),
            format!("{prefix}{PYTHON}")
        );
    });
    view.simulate_keystrokes("ctrl-z");
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert_eq!(app.editor.as_ref().unwrap().text(), PYTHON);
    });
    view.simulate_keystrokes("ctrl-y");
    view.run_until_parked();
    search(view, &app, "样例本地修改");
    view.simulate_keystrokes("enter");
    app.update_in(view, |app, window, _| {
        assert_eq!(app.document.as_ref().unwrap().path, TEXT);
        assert!(app.has_parked_source_draft(SOURCE));
        assert!(app.editing && app.editor_focus.is_focused(window));
        assert!(app.component.is_none() && app.reading_pair.is_none());
        assert_eq!(app.editor_cursor_position().unwrap().line, 1);
        assert_eq!(
            app.editor.as_ref().unwrap().text(),
            "\r\n样例本地修改文本样例\r\n"
        );
    });
    view.simulate_keystrokes("ctrl-z");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.editor.as_ref().unwrap().text(), plain);
    });
    assert_eq!(
        fs::read_to_string(fixture.project.join(SOURCE)).unwrap(),
        PYTHON
    );
    assert_eq!(fs::read_to_string(text).unwrap(), plain);
}

#[gpui::test]
fn stale_search_target_keeps_the_original_component_and_composition(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let (app, view) = workspace(cx, &fixture);
    let text = fixture.project.join(TEXT);
    view.simulate_input("# pending ");
    let component = app.read_with(&*view, |app, _| {
        app.component.as_ref().unwrap().state.clone()
    });
    search(view, &app, "scratch");
    fs::write(&text, format!("new line\r\n{PLAIN}")).unwrap();
    view.simulate_keystrokes("enter");
    app.update_in(view, |app, window, cx| {
        assert!(app.status.message.contains("重新搜索"));
        assert!(component.read(cx).focus_handle(cx).is_focused(window));
        assert!(!app.has_parked_source_drafts());
    });
    search(view, &app, "scratch");
    fs::rename(&text, text.with_extension("moved")).unwrap();
    view.simulate_keystrokes("enter");
    app.update_in(view, |app, window, cx| {
        assert_eq!(app.document.as_ref().unwrap().path, SOURCE);
        assert_eq!(
            app.editor.as_ref().unwrap().text(),
            format!("# pending {PYTHON}")
        );
        assert!(!app.has_parked_source_drafts());
        assert!(component.read(cx).focus_handle(cx).is_focused(window));
    });
    component.update_in(view, |state, window, cx| {
        state.replace_and_mark_text_in_range(None, "ni", Some(2..2), window, cx);
    });
    view.simulate_keystrokes("ctrl-shift-f");
    app.update_in(view, |app, window, cx| {
        assert!(!app.search_open && component.read(cx).is_composing());
        assert!(component.read(cx).focus_handle(cx).is_focused(window));
    });
}

#[gpui::test]
fn recovered_python_rejects_old_line_and_searches_active_text(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let recovered = format!("# pending\r\n# local\r\n{PYTHON}");
    restart::seed(&fixture, &recovered);
    fs::write(fixture.project.join(TEXT), PLAIN).unwrap();
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    view.run_until_parked();
    app.update_in(view, |app, window, cx| {
        app.open_document(TEXT, cx);
        app.start_editing(window, cx);
    });
    view.simulate_input("pending ");
    search(view, &app, "label");
    view.simulate_keystrokes("enter");
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert_eq!(app.document.as_ref().unwrap().path, SOURCE);
        assert!(app.has_parked_source_draft(TEXT));
        assert_eq!(app.editor.as_ref().unwrap().text(), recovered);
        assert!(app.status.message.contains("重新搜索"));
    });
    search(view, &app, "label");
    view.simulate_keystrokes("enter");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.editor_cursor_position().unwrap().line, 2);
        assert_eq!(app.document.as_ref().unwrap().line, 3);
        assert_eq!(app.editor.as_ref().unwrap().text(), recovered);
    });
}
