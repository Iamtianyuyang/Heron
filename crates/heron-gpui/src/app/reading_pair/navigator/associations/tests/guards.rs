use super::*;
use crate::app::reading_pair::tests::locked::paired;

#[gpui::test]
fn dirty_same_path_preserves_text_undo_and_disk(cx: &mut TestAppContext) {
    let fixture = two_papers();
    let source = fixture.project.join(TRAIN);
    let before = fs::read_to_string(&source).unwrap();
    let (app, view) = desk(cx, &fixture);
    app.update_in(view, |app, window, cx| {
        assert!(app.open_paired_source(TRAIN, Some(1), window, cx));
        app.select_link("lnk_noise", cx);
    });
    view.run_until_parked();
    view.simulate_input("临时修改");
    let draft = app.read_with(&*view, |app, _| app.editor.as_ref().unwrap().text());
    assert_ne!(draft, before);
    open(view, &app, "推导第31项", 1);
    view.simulate_keystrokes("enter");
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert!(app.search_open && app.search_error.is_some());
        assert_eq!(app.selected_link.as_deref(), Some("lnk_noise"));
        assert_eq!(app.editor.as_ref().unwrap().text(), draft);
    });
    assert_eq!(fs::read_to_string(&source).unwrap(), before);
    view.simulate_keystrokes("escape");
    view.simulate_keystrokes("ctrl-z");
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert_eq!(app.editor.as_ref().unwrap().text(), before)
    });
}

#[gpui::test]
fn dirty_standalone_source_refuses_a_mouse_jump_to_the_same_file(cx: &mut TestAppContext) {
    let fixture = two_papers();
    let (app, view) = desk(cx, &fixture);
    app.update_in(view, |app, window, cx| {
        app.open_document(TRAIN, cx);
        app.start_editing(window, cx);
    });
    view.run_until_parked();
    view.simulate_input("# 本地 ");
    let before = fs::read_to_string(fixture.project.join(TRAIN)).unwrap();
    open(view, &app, "推导第31项", 1);
    click(view, "association-lnk_noise_31");
    app.read_with(&*view, |app, _| {
        assert!(app.search_open && app.search_error.is_some());
        assert!(app.reading_pair.is_none());
        assert_eq!(app.document.as_ref().unwrap().path, TRAIN);
        assert_eq!(
            app.editor.as_ref().unwrap().text(),
            format!("# 本地 {before}")
        );
    });
    assert_eq!(
        fs::read_to_string(fixture.project.join(TRAIN)).unwrap(),
        before
    );
}

#[gpui::test]
fn stale_code_anchor_never_follows_a_similar_symbol(cx: &mut TestAppContext) {
    let fixture = two_papers();
    let path = fixture.project.join(BRANCH);
    let text = fs::read_to_string(&path).unwrap();
    fs::write(path, text.replacen("model(x,t)", "model(y,t)", 1)).unwrap();
    let (app, view) = desk(cx, &fixture);
    open(view, &app, "推导第65项", 1);
    click(view, "association-lnk_noise_65");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.selected_link.as_deref(), Some("lnk_noise_65"));
        assert!(!app.located_wire("lnk_noise_65"));
        assert_eq!(app.status.message, "关联位置待核对");
        assert_eq!(app.editor_cursor_position().unwrap().line, 0);
    });
}

#[gpui::test]
fn ime_requires_commit_before_click_or_enter(cx: &mut TestAppContext) {
    let fixture = two_papers();
    let (app, view) = desk(cx, &fixture);
    click(view, "btn-search");
    click(view, "search-mode-associations");
    let query = "推导第31项";
    app.update_in(view, |app, window, cx| {
        app.replace_and_mark_text_in_range(None, query, Some(6..6), window, cx);
        assert!(app.search_marked_range.is_some());
    });
    results(view, &app, 1);
    view.simulate_keystrokes("enter");
    click(view, "association-lnk_noise_31");
    results(view, &app, 1);
    app.update_in(view, |app, window, cx| {
        assert!(app.search_marked_range.is_some());
        app.replace_text_in_range(None, query, window, cx);
        assert!(app.search_marked_range.is_none());
    });
    results(view, &app, 1);
    view.simulate_keystrokes("enter");
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        check_pair(app, "lnk_noise_31", FIRST, TRAIN, 10)
    });
}

#[gpui::test]
fn independent_sticky_retains_input_and_pending_save(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, paper) = paired(cx, &fixture);
    click(view, "desk-place-note");
    view.simulate_click(paper, Modifiers::none());
    view.run_until_parked();
    view.simulate_input("未提交");
    app.update_in(view, |app, window, cx| {
        assert!(!app.open_search(SearchMode::Content));
        assert_eq!(app.canvas.note_edit.as_ref().unwrap().text, "未提交");
        app.commit_canvas_note_edit(Some(window), cx);
        assert!(app.sticky_pending());
        assert!(!app.open_search(SearchMode::Content));
        assert!(!app.search_open);
    });
    pump_visual_until(view, &app, |app| !app.sticky_pending());
    app.read_with(&*view, |app, _| {
        let notes = app.session.as_ref().unwrap().stickies();
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].body, "未提交");
    });
    open(view, &app, "未提交", 0);
}
