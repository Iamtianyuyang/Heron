use super::*;
use crate::app::tests::setup_project;
use gpui::{EntityInputHandler, TestAppContext, VisualTestContext};
use std::fs;

fn switch(view: &mut VisualTestContext, app: &Entity<HeronApp>, page: CenterView) {
    app.update_in(view, |app, window, cx| {
        app.switch_center_view(page, window, cx);
        assert_eq!(app.center_view, page);
    });
    view.run_until_parked();
}

#[gpui::test]
fn saved_writing_restores_selection_scroll_and_history(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let path = project.join("theory/ddpm.md");
    let original = "正文\n".repeat(150);
    fs::write(&path, &original).unwrap();
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    view.simulate_resize(size(px(1440.), px(900.)));
    switch(view, &app, CenterView::Writing);
    app.update_in(view, |app, window, cx| {
        app.open_writing_draft("theory/ddpm.md".into(), window, cx);
    });
    view.run_until_parked();
    view.simulate_input("序章");
    view.simulate_keystrokes("ctrl-s");
    view.run_until_parked();
    let saved = format!("序章{original}");
    assert_eq!(fs::read_to_string(&path).unwrap(), saved);
    let selection = app.update_in(view, |app, window, cx| {
        app.set_selected_text_range(1..3, window, cx);
        let selection = app.editor.as_ref().unwrap().selection();
        app.editor_anchor = Some(selection.start);
        app.editor_scroll.set_offset(point(px(0.), px(-120.)));
        selection
    });
    switch(view, &app, CenterView::Settings);
    switch(view, &app, CenterView::Writing);
    app.read_with(&*view, |app, _| {
        assert_eq!(app.editor.as_ref().unwrap().selection(), selection);
        assert_eq!(
            app.editor.as_ref().unwrap().selected_text().unwrap(),
            "章正"
        );
        assert_eq!(app.editor_anchor, Some(selection.start));
        assert_eq!(app.editor_scroll.offset().y, px(-120.));
    });
    view.simulate_keystrokes("ctrl-z");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.editor.as_ref().unwrap().text(), original);
        assert!(app.writing_has_unsaved_changes());
    });
    view.simulate_keystrokes("ctrl-y");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.editor.as_ref().unwrap().text(), saved);
        assert!(!app.writing_has_unsaved_changes());
    });
    app.update(view, |app, _| app.session.take().unwrap().close().unwrap());
}

#[gpui::test]
fn writing_history_does_not_follow_another_draft_or_project(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    fs::write(project.join("theory/other.md"), "另一稿").unwrap();
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    view.simulate_resize(size(px(1440.), px(900.)));
    switch(view, &app, CenterView::Writing);
    app.update_in(view, |app, window, cx| {
        app.open_writing_draft("theory/ddpm.md".into(), window, cx);
    });
    view.run_until_parked();
    view.simulate_input("保留在第一稿");
    view.simulate_keystrokes("ctrl-z");
    switch(view, &app, CenterView::Snapshots);
    switch(view, &app, CenterView::Writing);
    view.simulate_keystrokes("ctrl-y");
    app.read_with(&*view, |app, _| {
        assert!(app
            .editor
            .as_ref()
            .unwrap()
            .text()
            .starts_with("保留在第一稿"));
    });
    view.simulate_keystrokes("ctrl-z");
    app.update_in(view, |app, window, cx| {
        app.open_writing_draft("theory/other.md".into(), window, cx);
    });
    view.run_until_parked();
    view.simulate_keystrokes("ctrl-y");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.editor.as_ref().unwrap().text(), "另一稿");
    });
    switch(view, &app, CenterView::Settings);
    app.update(view, |app, _| app.reset_writing_for_project());
    switch(view, &app, CenterView::Writing);
    app.update(view, |app, _| {
        assert!(app.writing_ui.document.is_none());
        assert!(app.editor.is_none());
        app.session.take().unwrap().close().unwrap();
    });
}
