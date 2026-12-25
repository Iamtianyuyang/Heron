use super::*;
use crate::app::reading_pair::page_loaded;
use crate::app::tests::{pump_visual_until, setup_pdf_project};

#[gpui::test]
fn parked_source_protects_the_paper_and_snapshot_until_recovered(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let other = setup_project();
    let source = fixture.project.join("src/train.py");
    let expected = fs::read_to_string(&source)
        .unwrap()
        .replace("    return model(x, t)", "draft     return model(x, t)");
    fs::write(fixture.project.join("src/other.py"), "other()\n").unwrap();
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    app.update_in(view, |app, _, cx| {
        app.open_document("papers/fixture.pdf", cx)
    });
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    click(view, "desk-edit-source");
    pump_visual_until(view, &app, |app| {
        app.tree.index_of("src/other.py").is_some()
    });
    app.read_with(&*view, |app, _| {
        assert_eq!(app.editor_cursor_position().unwrap().line, 9);
    });
    view.simulate_input("draft ");
    click(view, "tree-src/other.py");
    app.update_in(view, |app, window, cx| {
        assert_eq!(app.current_file(), Some("src/other.py"));
        assert!(!app.editor.as_ref().unwrap().dirty());
        assert!(app.snapshot_has_draft_for("src\\train.py"));
        assert!(!app.snapshot_has_draft_for("src/other.py"));
        app.capture_project_snapshot(window, cx);
        assert!(app.status.message.contains("草稿"));
        assert!(!app.on_window_should_close(window, cx));
        assert!(!app.open_search_target("theory/ddpm.md", cx));
        app.load_project(other.project.clone(), cx);
        app.stop_editing(window, cx);
        app.toggle_canvas_mode_action(cx);
        assert!(!app.canvas.active);
        assert!(!app.begin_writing_view(window, cx));
        assert!(app.editing && app.center_view == CenterView::Document);
        assert_eq!(app.current_file(), Some("src/other.py"));
        assert!(app.has_parked_source_drafts());
    });
    fs::write(&source, "external()\n").unwrap();
    click(view, "tree-src/train.py");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.editor.as_ref().unwrap().text(), expected);
        assert!(app.snapshot_has_draft_for("src/train.py"));
        assert!(!app.has_parked_source_drafts());
        assert!(app.editor_error.is_some());
    });
    view.simulate_keystrokes("ctrl-z");
    app.update_in(view, |app, window, cx| {
        assert!(!app.editor.as_ref().unwrap().dirty());
        app.save_editor(window, cx);
        assert!(app.editor_error.is_some());
        assert!(app.status.message.contains("重新载入"));
        app.reload_editor(window, cx);
        assert!(app.editor_error.is_none());
        assert_eq!(app.editor.as_ref().unwrap().text(), "external()\n");
    });
    assert_eq!(fs::read_to_string(&source).unwrap(), "external()\n");
}

#[gpui::test]
fn tree_does_not_take_focus_from_paired_ime(cx: &mut TestAppContext) {
    let fixture = setup_project();
    fs::write(fixture.project.join("src/other.py"), "other()\n").unwrap();
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    view.run_until_parked();
    click(view, "link-lnk_noise");
    click(view, "desk-edit-source");
    pump_visual_until(view, &app, |app| {
        app.tree.index_of("src/other.py").is_some()
    });
    app.update_in(view, |app, window, cx| {
        app.replace_and_mark_text_in_range(None, "词", Some(1..1), window, cx);
        assert!(app.editor_marked_range.is_some());
    });
    click(view, "tree-src/other.py");
    app.update_in(view, |app, window, _| {
        assert_eq!(app.current_file(), Some("src/train.py"));
        assert!(app.editor_marked_range.is_some());
        assert!(app.editor_focus.is_focused(window));
        assert!(!app.has_parked_source_drafts());
    });
}
