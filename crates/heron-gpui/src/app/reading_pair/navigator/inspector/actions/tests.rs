use super::*;
use crate::app::reading_pair::page_loaded;
use crate::app::tests::{click, pump_visual_until, setup_pdf_project};
use gpui::TestAppContext;
use std::fs;

#[gpui::test]
fn retrying_a_failed_open_keeps_the_dirty_source_and_rejects_stale_clicks(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let paper = fixture.project.join("papers/待修复.pdf");
    let valid = fixture.project.join("papers/fixture.pdf");
    fs::write(&paper, b"broken").unwrap();
    let source = fixture.project.join("src/train.py");
    let original = fs::read(&source).unwrap();
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    app.update_in(view, |app, window, cx| {
        app.open_document("papers/待修复.pdf", cx);
        assert!(app.open_tree_source("src/train.py", window, cx));
        assert!(app.inspector_loading());
        assert!(app.inspector_failure().is_none());
    });
    pump_visual_until(view, &app, |app| {
        app.document.as_ref().unwrap().error.is_some()
    });
    assert!(view.debug_bounds("desk-pair-inspector").is_none());
    click(view, "desk-toggle-inspector");
    view.simulate_input("# 保留草稿 ");
    view.simulate_keystrokes("shift-left shift-left");
    view.run_until_parked();
    assert!(view.debug_bounds("pair-inspector-loading").is_none());
    let (event, generation, text, selection) = app.update_in(view, |app, window, cx| {
        let failure = app.document.as_ref().unwrap().error.as_deref().unwrap();
        assert_eq!(app.inspector_failure(), Some(failure));
        assert!(!app.inspector_loading());
        let event = app.inspector_event().unwrap();
        let generation = app.pdf_generation;
        app.editor_marked_range = Some(0..1);
        app.run_inspector_action(&event, Action::Retry, window, cx);
        assert_eq!(app.pdf_generation, generation);
        assert_eq!(app.editor_marked_range, Some(0..1));
        app.editor_marked_range = None;
        let editor = app.editor.as_ref().unwrap();
        assert!(editor.dirty() && editor.text().contains("保留草稿"));
        (event, generation, editor.text(), editor.selection())
    });
    click(view, "pair-inspector-retry");
    pump_visual_until(view, &app, |app| {
        app.pdf_generation != generation && app.inspector_failure().is_some()
    });
    app.update_in(view, |app, window, cx| {
        let current = app.pdf_generation;
        assert!(!app.inspector_event_current(&event));
        app.run_inspector_action(&event, Action::Retry, window, cx);
        assert_eq!(app.pdf_generation, current);
        assert!(app.inspector_failure().is_some());
    });
    fs::copy(valid, &paper).unwrap();
    click(view, "pdf-open-retry");
    pump_visual_until(view, &app, |app| {
        page_loaded(app, 0) && !app.inspector_loading()
    });
    app.read_with(&*view, |app, _| {
        assert!(app.inspector_failure().is_none());
        assert_eq!(app.reading_pair.as_ref().unwrap().path, "src/train.py");
        let editor = app.editor.as_ref().unwrap();
        assert!(editor.dirty());
        assert_eq!(editor.text(), text);
        assert_eq!(editor.selection(), selection);
    });
    assert!(view.debug_bounds("pdf-open-retry").is_none());
    assert_eq!(fs::read(source).unwrap(), original);
}
