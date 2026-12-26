use super::*;
use crate::app::tests::{pump_visual_until, setup_project};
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
fn quick_open_after_save_restores_document_and_keeps_writing_undo(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    fs::write(project.join("theory/other.md"), "另一稿").unwrap();
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    view.simulate_resize(size(px(1440.), px(900.)));
    view.run_until_parked();
    for (query, target) in [("ddpm", "theory/ddpm.md"), ("other", "theory/other.md")] {
        switch(view, &app, CenterView::Writing);
        app.update_in(view, |app, window, cx| {
            app.open_writing_draft("theory/ddpm.md".into(), window, cx);
        });
        view.run_until_parked();
        let before = app.read_with(&*view, |app, _| app.editor.as_ref().unwrap().text());
        view.simulate_input("序章");
        app.update(view, |app, cx| {
            assert!(!app.open_search_target(target, cx));
            assert_eq!(app.center_view, CenterView::Writing);
        });
        view.simulate_keystrokes("ctrl-s");
        pump_visual_until(view, &app, |app| !app.writing_ui.saving);
        view.simulate_keystrokes("ctrl-p");
        view.simulate_input(query);
        pump_visual_until(view, &app, |app| {
            !app.search_loading && !app.search_results.is_empty()
        });
        view.simulate_keystrokes("enter");
        view.run_until_parked();
        app.read_with(&*view, |app, _| {
            assert_eq!(app.center_view, CenterView::Document);
            assert_eq!(app.document.as_ref().unwrap().path, target);
            let editor = app.editor.as_ref().unwrap();
            assert!(!editor.dirty());
            assert_eq!(
                editor.text(),
                fs::read_to_string(fixture.project.join(target)).unwrap()
            );
            assert!(!app.reload_document_on_return);
            assert!(
                !app.status.message.starts_with("已保存 theory/"),
                "{}",
                app.status.message
            );
        });
        switch(view, &app, CenterView::Writing);
        view.simulate_keystrokes("ctrl-z");
        app.read_with(&*view, |app, _| {
            assert_eq!(app.editor.as_ref().unwrap().text(), before)
        });
        view.simulate_keystrokes("ctrl-y");
    }
    app.update(view, |app, _| app.session.take().unwrap().close().unwrap());
}

#[gpui::test]
fn writing_create_and_reload_cannot_replace_editor_after_leaving(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    view.simulate_resize(size(px(1440.), px(900.)));
    switch(view, &app, CenterView::Writing);
    app.update_in(view, |app, window, cx| {
        app.focus_writing_field(WritingField::NewTitle, window, cx);
        app.replace_and_mark_text_in_range(None, "cao", Some(3..3), window, cx);
        assert!(!app.open_search_target("theory/ddpm.md", cx));
        assert_eq!(app.center_view, CenterView::Writing);
        app.replace_text_in_range(None, "草稿", window, cx);
        app.create_writing_draft(window, cx);
    });
    view.run_until_parked();
    app.update_in(view, |app, window, cx| {
        assert_eq!(
            app.writing_ui.document.as_ref().unwrap().path,
            "theory/草稿.md"
        );
        app.writing_ui.new_title = "第二稿".into();
        app.create_writing_draft(window, cx);
        assert!(app.writing_ui.creating);
        app.switch_center_view(CenterView::Settings, window, cx);
    });
    view.run_until_parked();
    switch(view, &app, CenterView::Writing);
    fs::write(fixture.project.join("theory/草稿.md"), "外部版本").unwrap();
    app.update_in(view, |app, window, cx| {
        assert!(!app.writing_ui.creating);
        app.reload_writing_from_disk(window, cx);
        assert!(app.writing_ui.reloading);
        app.switch_center_view(CenterView::Settings, window, cx);
        app.switch_center_view(CenterView::Writing, window, cx);
    });
    view.run_until_parked();
    app.update_in(view, |app, window, cx| {
        assert!(!app.writing_ui.reloading);
        assert_eq!(app.editor.as_ref().unwrap().text(), "");
        app.reload_writing_from_disk(window, cx);
    });
    view.run_until_parked();
    app.update(view, |app, _| {
        assert_eq!(app.editor.as_ref().unwrap().text(), "外部版本");
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn pending_draft_reads_keep_later_edits_and_undo(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let original = fs::read_to_string(project.join("theory/ddpm.md")).unwrap();
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    switch(view, &app, CenterView::Writing);
    app.update_in(view, |app, window, cx| {
        app.open_writing_draft("theory/ddpm.md".into(), window, cx);
    });
    view.run_until_parked();
    for operation in ["create", "open", "reload"] {
        app.update_in(view, |app, window, cx| {
            match operation {
                "create" => {
                    app.writing_ui.new_title = "新稿".into();
                    app.create_writing_draft(window, cx);
                    assert!(app.writing_ui.creating);
                }
                "open" => {
                    app.open_writing_draft("theory/新稿.md".into(), window, cx);
                    assert!(app.writing_ui.opening_path.is_some());
                }
                _ => {
                    fs::write(fixture.project.join("theory/ddpm.md"), "外部版本").unwrap();
                    app.writing_ui.error = Some(DRAFT_CONFLICT_MESSAGE.into());
                    app.reload_writing_from_disk(window, cx);
                    assert!(app.writing_ui.reloading);
                }
            }
            // Deliver input in the same event turn, before any disk callback can run.
            app.focus_writing_editor(window, cx);
            app.replace_text_in_range(None, "继续输入", window, cx);
            assert!(app.writing_has_unsaved_changes());
        });
        view.run_until_parked();
        app.read_with(&*view, |app, _| {
            let ui = &app.writing_ui;
            assert!(!ui.creating && !ui.reloading && ui.opening_path.is_none());
            assert_eq!(
                ui.document.as_ref().unwrap().path,
                "theory/ddpm.md",
                "{operation}"
            );
            assert_eq!(
                app.editor.as_ref().unwrap().text(),
                format!("继续输入{original}")
            );
            assert!(fixture.project.join("theory/新稿.md").is_file());
            if operation == "reload" {
                assert_eq!(ui.error.as_deref(), Some(DRAFT_CONFLICT_MESSAGE));
                assert_eq!(
                    fs::read_to_string(fixture.project.join("theory/ddpm.md")).unwrap(),
                    "外部版本"
                );
            }
        });
        view.simulate_keystrokes("ctrl-z");
        app.read_with(&*view, |app, _| {
            assert_eq!(app.editor.as_ref().unwrap().text(), original)
        });
    }
    app.update(view, |app, _| app.session.take().unwrap().close().unwrap());
}

#[gpui::test]
fn writing_save_keeps_new_edits_and_reports_what_reached_disk(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    switch(view, &app, CenterView::Writing);
    app.update_in(view, |app, window, cx| {
        app.writing_ui.new_title = "保存验证".into();
        app.create_writing_draft(window, cx);
    });
    view.run_until_parked();
    app.update_in(view, |app, window, cx| {
        app.replace_text_in_range(None, "已提交", window, cx);
        app.save_writing(window, cx);
        assert!(app.writing_ui.saving);
        app.replace_text_in_range(Some(0..3), "", window, cx);
        assert!(!app.writing_has_unsaved_changes());
        assert!(!app.on_window_should_close(window, cx));
        app.switch_center_view(CenterView::Settings, window, cx);
        assert_eq!(app.center_view, CenterView::Writing);
        app.replace_text_in_range(None, "新输入", window, cx);
    });
    view.run_until_parked();
    let path = fixture.project.join("theory/保存验证.md");
    assert_eq!(fs::read_to_string(&path).unwrap(), "已提交");
    app.read_with(&*view, |app, _| {
        assert!(app.status.tone == Tone::Warn);
        assert!(app.writing_has_unsaved_changes());
        assert_eq!(app.editor.as_ref().unwrap().text(), "新输入");
    });
    view.simulate_keystrokes("ctrl-s");
    view.run_until_parked();
    assert_eq!(fs::read_to_string(path).unwrap(), "新输入");
    app.update(view, |app, _| app.session.take().unwrap().close().unwrap());
}

#[gpui::test]
fn pending_create_does_not_follow_project_reset(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    view.simulate_resize(size(px(1440.), px(900.)));
    switch(view, &app, CenterView::Writing);
    app.update_in(view, |app, window, cx| {
        app.writing_ui.new_title = "旧项目".into();
        app.create_writing_draft(window, cx);
        assert!(app.writing_ui.creating);
        app.switch_center_view(CenterView::Settings, window, cx);
        app.reset_writing_for_project();
        app.switch_center_view(CenterView::Writing, window, cx);
        // The next project can reuse the old request number.
        app.open_writing_draft("theory/ddpm.md".into(), window, cx);
    });
    view.run_until_parked();
    app.update(view, |app, _| {
        assert_eq!(
            app.writing_ui.document.as_ref().unwrap().path,
            "theory/ddpm.md"
        );
        assert!(app.editor.as_ref().unwrap().text().starts_with("# DDPM"));
        app.session.take().unwrap().close().unwrap();
    });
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
