use super::*;

#[gpui::test]
fn window_close_preserves_dirty_editor_and_allows_exit_after_save(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let (app, cx) = open_project_window(cx, &fixture);
    click(cx, "btn-edit");
    cx.simulate_input("draft");
    app.update_in(cx, |app, window, cx| {
        assert!(!app.on_window_should_close(window, cx));
        assert!(app.session.is_some());
        assert!(app.editor.as_ref().unwrap().dirty());
        assert_eq!(app.active_input_target(window), Some(InputTarget::Editor));
    });
    let lock = fixture.project.join(".heron.lock");
    assert!(lock.exists());
    let path = fixture.project.join("theory/ddpm.md");
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "# DDPM\n\npredict noise\n"
    );
    cx.simulate_input("!");
    cx.simulate_keystrokes("ctrl-s");
    cx.run_until_parked();
    assert_eq!(
        fs::read_to_string(path).unwrap(),
        "draft!# DDPM\n\npredict noise\n"
    );
    pump_visual_until(cx, &app, |app| {
        !app.reading_write_pending() && !app.session.as_ref().unwrap().preferences_pending()
    });
    app.update_in(cx, |app, window, cx| {
        assert!(!app.editor.as_ref().unwrap().dirty());
        assert!(app.on_window_should_close(window, cx));
    });
    close_project_session(cx, &app);
    assert!(!lock.exists());
}

#[gpui::test]
fn document_search_overlay_preserves_draft_and_restores_focus(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let (app, cx) = open_project_window(cx, &fixture);
    click(cx, "btn-edit");
    cx.simulate_input("draft");
    click(cx, "btn-shell-more");
    cx.simulate_keystrokes("down down enter");
    cx.run_until_parked();
    app.update_in(cx, |app, window, _| {
        assert!(!app.shell_menu_open());
        assert!(app.search_open);
        assert_eq!(app.search_mode, SearchMode::QuickOpen);
        assert_eq!(app.active_input_target(window), Some(InputTarget::Search));
    });
    cx.simulate_input("train");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    app.update_in(cx, |app, window, _| {
        assert!(!app.search_open);
        assert_eq!(app.search_query, "train");
        assert_eq!(app.active_input_target(window), Some(InputTarget::Editor));
        assert_eq!(
            app.editor.as_ref().unwrap().text(),
            "draft# DDPM\n\npredict noise\n"
        );
    });
    cx.simulate_input("!");
    app.read_with(&*cx, |app, _| {
        assert!(app
            .editor
            .as_ref()
            .unwrap()
            .text()
            .starts_with("draft!# DDPM"));
    });
    close_project_session(cx, &app);
}

#[gpui::test]
fn snapshots_view_preserves_dirty_document_draft_when_returning_to_same_file(
    cx: &mut TestAppContext,
) {
    let fixture = setup_project();
    let (app, cx) = open_project_window(cx, &fixture);
    click(cx, "btn-edit");
    cx.simulate_input("draft ");
    app.read_with(&*cx, |app, _| {
        assert!(app.editing);
        assert!(app.editor.as_ref().unwrap().dirty());
        assert!(app
            .editor
            .as_ref()
            .unwrap()
            .text()
            .starts_with("draft # DDPM"));
    });

    click(cx, "btn-view-snapshots");
    assert!(cx.debug_bounds("btn-undo").is_none());
    assert!(cx.debug_bounds("btn-redo").is_none());
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.center_view, CenterView::Snapshots);
        assert!(app.editing);
        assert!(app.editor.as_ref().unwrap().dirty());
        assert!(app
            .editor
            .as_ref()
            .unwrap()
            .text()
            .starts_with("draft # DDPM"));
    });

    assert!(cx.debug_bounds("tree-theory").is_none());
    click_inside(cx, "btn-view-document", "shell-top-bar");
    assert!(cx.debug_bounds("tree-theory").is_some());
    click(cx, "tree-theory/ddpm.md");
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.center_view, CenterView::Document);
        assert!(app.editing);
        assert!(app.editor.as_ref().unwrap().dirty());
        assert!(app
            .editor
            .as_ref()
            .unwrap()
            .text()
            .starts_with("draft # DDPM"));
    });
    assert_eq!(
        fs::read_to_string(fixture.project.join("theory/ddpm.md")).unwrap(),
        "# DDPM\n\npredict noise\n"
    );
    close_project_session(cx, &app);
}

#[gpui::test]
fn writing_view_renders_drafts_at_both_window_sizes(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let (app, cx) = open_project_window(cx, &fixture);
    enter_writing_view(cx, &app);
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.writing_ui.drafts.len(), 1);
        assert_eq!(app.writing_ui.drafts[0].path, "theory/ddpm.md");
        assert!(!app.writing_ui.drafts_truncated);
        assert!(app.writing_ui.drafts_error.is_none());
    });
    assert_writing_bounds(cx, 1440., 900., false);

    open_writing_draft_row(cx, &app, 0, "theory/ddpm.md");
    assert_writing_bounds(cx, 1440., 900., true);

    cx.simulate_resize(size(px(960.), px(640.)));
    cx.run_until_parked();
    assert_writing_bounds(cx, 960., 640., true);
    close_project_session(cx, &app);
}

#[gpui::test]
fn writing_create_type_save_and_reuse_is_byte_exact(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let (app, cx) = open_project_window(cx, &fixture);
    enter_writing_view(cx, &app);

    click(cx, "writing-new-title");
    cx.simulate_input("A 迁移笔记🙂");
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.writing_ui.new_title, "A 迁移笔记🙂");
        assert_eq!(
            app.writing_ui.active_field,
            Some(super::writing::WritingField::NewTitle)
        );
    });
    click(cx, "writing-create");
    pump_writing_until(cx, &app, |app| {
        !app.writing_ui.creating
            && app
                .writing_ui
                .document
                .as_ref()
                .is_some_and(|document| document.path == "theory/A 迁移笔记🙂.md")
            && app.editor.is_some()
            && app.editing
    });

    let path = fixture.project.join("theory/A 迁移笔记🙂.md");
    assert_eq!(fs::read(&path).unwrap(), Vec::<u8>::new());
    cx.simulate_input("正文🙂 ");
    cx.simulate_keystrokes("enter enter");
    cx.simulate_input("第二段");
    let expected = "正文🙂 \n\n第二段";
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.editor.as_ref().unwrap().text(), expected);
        assert!(app.writing_has_unsaved_changes());
        assert_eq!(app.writing_ui.error, None);
    });

    click(cx, "writing-save");
    pump_writing_until(cx, &app, |app| {
        !app.writing_ui.saving
            && !app.writing_has_unsaved_changes()
            && fs::read(&path).ok().as_deref() == Some(expected.as_bytes())
    });
    app.read_with(&*cx, |app, _| {
        assert!(app.writing_ui.error.is_none());
        assert!(app.writing_ui.document.as_ref().unwrap().saved);
        assert!(app.status.message.contains("已保存"));
    });
    let saved_bytes = fs::read(&path).unwrap();
    assert_eq!(saved_bytes, expected.as_bytes());
    close_project_session(cx, &app);

    let (reopened, cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    enter_writing_view(cx, &reopened);
    reopened.read_with(&*cx, |app, _| {
        let titles = app
            .writing_ui
            .drafts
            .iter()
            .map(|entry| entry.title.as_str())
            .collect::<Vec<_>>();
        assert_eq!(titles, vec!["A 迁移笔记🙂", "ddpm"]);
    });
    open_writing_draft_row(cx, &reopened, 0, "theory/A 迁移笔记🙂.md");
    reopened.read_with(&*cx, |app, _| {
        assert_eq!(app.editor.as_ref().unwrap().text(), expected);
        assert_eq!(
            app.writing_ui.document.as_ref().unwrap().baseline_text,
            expected
        );
        assert!(!app.writing_has_unsaved_changes());
    });
    assert_eq!(fs::read(&path).unwrap(), saved_bytes);
    close_project_session(cx, &reopened);
}

#[gpui::test]
fn writing_preserves_bom_and_crlf_when_saving(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let path = fixture.project.join("theory/ddpm.md");
    let mut original = vec![0xEF, 0xBB, 0xBF];
    original.extend_from_slice(b"# DDPM\r\n\r\npredict noise\r\n");
    fs::write(&path, &original).unwrap();

    let (app, cx) = open_project_window(cx, &fixture);
    enter_writing_view(cx, &app);
    open_writing_draft_row(cx, &app, 0, "theory/ddpm.md");
    app.read_with(&*cx, |app, _| {
        let document = app.writing_ui.document.as_ref().unwrap();
        assert!(document.has_bom);
        assert_eq!(document.baseline_text, "# DDPM\r\n\r\npredict noise\r\n");
        assert_eq!(
            app.editor.as_ref().unwrap().text(),
            "# DDPM\r\n\r\npredict noise\r\n"
        );
        assert!(app.editor_crlf);
    });

    cx.simulate_keystrokes("end enter");
    cx.simulate_input("插入");
    let expected = "# DDPM\r\n插入\r\n\r\npredict noise\r\n";
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.editor.as_ref().unwrap().text(), expected);
        assert!(app.writing_has_unsaved_changes());
    });
    let mut expected_bytes = vec![0xEF, 0xBB, 0xBF];
    expected_bytes.extend_from_slice(expected.as_bytes());
    click(cx, "writing-save");
    pump_writing_until(cx, &app, |app| {
        !app.writing_ui.saving
            && !app.writing_has_unsaved_changes()
            && fs::read(&path).ok().as_deref() == Some(expected_bytes.as_slice())
    });
    let saved = fs::read(&path).unwrap();
    assert_eq!(saved, expected_bytes);
    assert_eq!(
        app.read_with(&*cx, |app, _| {
            app.writing_ui.document.as_ref().unwrap().bytes
        }),
        expected_bytes.len() as u64
    );
    assert!(!expected.replace("\r\n", "").contains('\n'));
    close_project_session(cx, &app);
}

#[gpui::test]
fn writing_conflict_preserves_local_draft_then_reloads_external(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let path = fixture.project.join("theory/ddpm.md");
    let (app, cx) = open_project_window(cx, &fixture);
    enter_writing_view(cx, &app);
    open_writing_draft_row(cx, &app, 0, "theory/ddpm.md");

    cx.simulate_input("本地 ");
    app.read_with(&*cx, |app, _| {
        assert_eq!(
            app.editor.as_ref().unwrap().text(),
            "本地 # DDPM\n\npredict noise\n"
        );
    });
    fs::write(&path, "外部版本\n").unwrap();
    cx.simulate_keystrokes("ctrl-s");
    pump_writing_until(cx, &app, |app| {
        !app.writing_ui.saving && app.writing_ui.error.as_deref() == Some(DRAFT_CONFLICT_MESSAGE)
    });
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| {
        assert_eq!(
            app.editor.as_ref().unwrap().text(),
            "本地 # DDPM\n\npredict noise\n"
        );
        assert!(app.writing_has_unsaved_changes());
        assert!(app.status.tone == Tone::Error);
        assert_eq!(app.status.message, DRAFT_CONFLICT_MESSAGE);
    });
    assert_eq!(fs::read_to_string(&path).unwrap(), "外部版本\n");
    assert!(cx.debug_bounds("writing-conflict").is_some());

    click(cx, "writing-reload-external");
    pump_writing_until(cx, &app, |app| {
        !app.writing_ui.reloading
            && app.writing_ui.error.is_none()
            && app
                .editor
                .as_ref()
                .is_some_and(|editor| editor.text() == "外部版本\n")
    });
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| {
        let document = app.writing_ui.document.as_ref().unwrap();
        assert_eq!(document.baseline_text, "外部版本\n");
        assert!(!app.writing_has_unsaved_changes());
        assert!(app.status.tone == Tone::Success);
        assert!(app.status.message.contains("外部版本"));
    });
    assert!(cx.debug_bounds("writing-conflict").is_none());
    assert_eq!(fs::read_to_string(&path).unwrap(), "外部版本\n");
    close_project_session(cx, &app);
}

#[gpui::test]
fn writing_unsaved_guard_keeps_drafts_and_restores_saved_work(cx: &mut TestAppContext) {
    let fixture = setup_project();
    fs::write(fixture.project.join("theory/other.md"), "# Other\n").unwrap();
    let source_path = fixture.project.join("theory/ddpm.md");
    let (app, cx) = open_project_window(cx, &fixture);
    enter_writing_view(cx, &app);
    open_writing_draft_row(cx, &app, 0, "theory/ddpm.md");

    cx.simulate_input("本地 ");
    app.read_with(&*cx, |app, _| {
        assert_eq!(
            app.editor.as_ref().unwrap().text(),
            "本地 # DDPM\n\npredict noise\n"
        );
        assert!(app.writing_has_unsaved_changes());
    });

    click(cx, "writing-draft-1");
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.center_view, CenterView::Writing);
        assert_eq!(
            app.writing_ui.document.as_ref().unwrap().path,
            "theory/ddpm.md"
        );
        assert_eq!(
            app.editor.as_ref().unwrap().text(),
            "本地 # DDPM\n\npredict noise\n"
        );
        assert!(app.status.tone == Tone::Warn);
        assert!(app.status.message.contains("已保留草稿"));
        assert!(app.status.message.contains("切换草稿"));
    });

    click(cx, "btn-view-document");
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.center_view, CenterView::Writing);
        assert!(app.status.message.contains("切换到文档"));
        assert_eq!(
            app.editor.as_ref().unwrap().text(),
            "本地 # DDPM\n\npredict noise\n"
        );
    });

    click(cx, "btn-view-snapshots");
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.center_view, CenterView::Writing);
        assert!(app.status.message.contains("切换到快照"));
    });

    click(cx, "btn-reload");
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.center_view, CenterView::Writing);
        assert!(app.status.message.contains("重新载入"));
        assert_eq!(
            app.editor.as_ref().unwrap().text(),
            "本地 # DDPM\n\npredict noise\n"
        );
    });

    app.update(cx, |app, cx| {
        assert!(!app.open_search_target("theory/other.md", cx));
    });
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.center_view, CenterView::Writing);
        assert_eq!(
            app.writing_ui.document.as_ref().unwrap().path,
            "theory/ddpm.md"
        );
        assert_eq!(
            app.editor.as_ref().unwrap().text(),
            "本地 # DDPM\n\npredict noise\n"
        );
        assert!(app.status.message.contains("打开搜索结果"));
    });

    let second_project = fixture.project.parent().unwrap().join("second-project");
    fs::create_dir_all(second_project.join("theory")).unwrap();
    fs::write(second_project.join("theory/other.md"), "# Second\n").unwrap();
    app.update(cx, |app, cx| {
        app.load_project(second_project.clone(), cx);
    });
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.center_view, CenterView::Writing);
        assert_ne!(
            app.session.as_ref().unwrap().root().to_path_buf(),
            second_project
        );
        assert_eq!(
            app.writing_ui.document.as_ref().unwrap().path,
            "theory/ddpm.md"
        );
        assert_eq!(
            app.editor.as_ref().unwrap().text(),
            "本地 # DDPM\n\npredict noise\n"
        );
        assert!(app.status.message.contains("切换项目"));
    });

    cx.simulate_keystrokes("ctrl-s");
    pump_writing_until(cx, &app, |app| {
        !app.writing_ui.saving
            && !app.writing_has_unsaved_changes()
            && fs::read(&source_path).ok().as_deref()
                == Some(b"\xe6\x9c\xac\xe5\x9c\xb0 # DDPM\n\npredict noise\n".as_slice())
    });

    click(cx, "btn-view-document");
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.center_view, CenterView::Document);
        assert!(app
            .document
            .as_ref()
            .unwrap()
            .lines
            .first()
            .unwrap()
            .starts_with("本地 # DDPM"));
        assert!(!app.editing);
    });

    click(cx, "btn-view-writing");
    pump_writing_until(cx, &app, |app| {
        app.center_view == CenterView::Writing
            && app.writing_ui.drafts_loaded
            && !app.writing_ui.drafts_loading
    });
    app.read_with(&*cx, |app, _| {
        assert_eq!(
            app.writing_ui.document.as_ref().unwrap().path,
            "theory/ddpm.md"
        );
        assert_eq!(
            app.editor.as_ref().unwrap().text(),
            "本地 # DDPM\n\npredict noise\n"
        );
        assert!(!app.writing_has_unsaved_changes());
    });

    click(cx, "btn-view-document");
    click(cx, "btn-edit");
    cx.simulate_input("文档草稿 ");
    app.read_with(&*cx, |app, _| {
        assert!(app.editing);
        assert!(app.editor.as_ref().unwrap().text().starts_with("文档草稿 "));
    });
    click(cx, "btn-view-writing");
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.center_view, CenterView::Document);
        assert!(app.editing);
        assert!(app.editor.as_ref().unwrap().text().starts_with("文档草稿 "));
        assert!(app.status.tone == Tone::Warn);
        assert!(app.status.message.contains("切换到写作"));
    });
    close_project_session(cx, &app);
}
