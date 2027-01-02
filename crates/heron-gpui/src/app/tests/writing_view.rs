use super::*;

#[gpui::test]
fn empty_writing_page_focuses_title_and_does_not_create_on_spaces(cx: &mut TestAppContext) {
    let fixture = setup_project();
    fs::remove_file(fixture.project.join("theory/ddpm.md")).unwrap();
    let (app, cx) = open_project_window(cx, &fixture);
    enter_writing_view(cx, &app);
    app.read_with(&*cx, |app, _| {
        assert!(app.writing_ui.document.is_none());
        assert_eq!(
            app.writing_ui.active_field,
            Some(writing::WritingField::NewTitle)
        );
        assert!(!app.writing_ui.creating);
        assert!(app.writing_ui.new_title_error.is_none());
    });
    assert!(cx.debug_bounds("writing-empty").is_some());

    // 空白画布本身可以点：点到画布任意位置都应该把焦点放回标题输入。
    app.update_in(cx, |app, window, cx| {
        app.writing_ui.clear_input_focus();
        window.focus(&app.root_focus, cx);
    });
    let bounds = cx.debug_bounds("writing-empty").unwrap();
    cx.simulate_click(
        bounds.origin + gpui::point(px(40.), px(40.)),
        Modifiers::none(),
    );
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| {
        assert_eq!(
            app.writing_ui.active_field,
            Some(writing::WritingField::NewTitle)
        );
    });

    cx.simulate_input(" 研究笔记 ");
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.writing_ui.new_title, " 研究笔记 ");
        assert!(app.writing_ui.document.is_none());
        assert!(!app.writing_ui.creating);
        assert!(app.writing_ui.new_title_error.is_none());
    });
    assert!(!fixture.project.join("theory/研究笔记.md").exists());

    cx.simulate_keystrokes("enter");
    pump_writing_until(cx, &app, |app| {
        !app.writing_ui.creating && app.writing_ui.document.is_some()
    });
    app.read_with(&*cx, |app, _| {
        assert_eq!(
            app.writing_ui.document.as_ref().unwrap().path,
            "theory/研究笔记.md"
        );
        assert_eq!(app.writing_ui.new_title, "");
        assert_eq!(app.editor.as_ref().unwrap().text(), "");
    });
    close_project_session(cx, &app);
}

#[gpui::test]
fn writing_preview_strips_top_level_markers_only(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let refs_hash = "0123456789abcdef".repeat(4);
    let refs_marker = format!("<!-- heron:refs {refs_hash} -->");
    let block_marker = "<!-- heron:block 123e4567-e89b-12d3-a456-426614174000 -->";
    let source = format!(
        "{refs_marker}\n# 预览标题\n\n{block_marker}\n正文 **粗体**\n\n```text\n{refs_marker}\n{block_marker}\n```\n\n{block_marker}\n结尾。\n"
    );
    fs::write(fixture.project.join("theory/ddpm.md"), &source).unwrap();

    let (app, cx) = open_project_window(cx, &fixture);
    enter_writing_view(cx, &app);
    open_writing_draft_row(cx, &app, 0, "theory/ddpm.md");
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.editor.as_ref().unwrap().text(), source);
        assert_eq!(
            app.editor
                .as_ref()
                .unwrap()
                .text()
                .matches(&refs_marker)
                .count(),
            2
        );
        assert_eq!(
            app.editor
                .as_ref()
                .unwrap()
                .text()
                .matches(block_marker)
                .count(),
            3
        );
    });

    app.update_in(cx, |app, window, cx| {
        let len = app.editor.as_ref().unwrap().len_utf16();
        app.set_selected_text_range(len..len, window, cx);
    });
    cx.simulate_input("草稿里新增。");
    let edited = format!("{source}草稿里新增。");
    let expected_preview = clean_markdown(&edited);
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.editor.as_ref().unwrap().text(), edited);
        assert!(app.writing_has_unsaved_changes());
    });

    click(cx, "writing-preview-toggle");
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| {
        assert!(app.writing_ui.preview_open);
        assert_eq!(app.writing_ui.preview_source, expected_preview);
        assert_eq!(
            app.writing_ui.preview_source.matches(&refs_marker).count(),
            1
        );
        assert_eq!(
            app.writing_ui.preview_source.matches(block_marker).count(),
            1
        );
        assert!(!app.writing_ui.preview_source.starts_with("<!-- heron:"));
        let model = app
            .writing_ui
            .preview_model
            .as_ref()
            .expect("preview model");
        assert_eq!(app.writing_preview_list.item_count(), model.blocks().len());
        assert!(model.plain_text().contains("预览标题"));
        assert!(model.plain_text().contains("草稿里新增。"));
        assert!(app.writing_ui.preview_error.is_none());
    });
    assert!(cx.debug_bounds("writing-preview").is_some());
    assert!(cx.debug_bounds("writing-editor").is_none());

    click(cx, "writing-preview-toggle");
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| {
        assert!(!app.writing_ui.preview_open);
        assert_eq!(app.editor.as_ref().unwrap().text(), edited);
        assert!(app.writing_has_unsaved_changes());
    });
    assert!(cx.debug_bounds("writing-editor").is_some());
    assert_eq!(
        fs::read_to_string(fixture.project.join("theory/ddpm.md")).unwrap(),
        source
    );
    close_project_session(cx, &app);
}

#[gpui::test]
fn writing_export_cleans_markdown_without_mutating_source(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let refs_hash = "abcdef0123456789".repeat(4);
    let refs_marker = format!("<!-- heron:refs {refs_hash} -->");
    let block_marker = "<!-- heron:block 123e4567-e89b-12d3-a456-426614174000 -->";
    let source = format!("{refs_marker}\n# 导出标题\n\n{block_marker}\n正文。\n");
    let source_path = fixture.project.join("theory/ddpm.md");
    fs::write(&source_path, &source).unwrap();
    let sidecar_path = fixture
        .project
        .join(format!("theory/ddpm.md.{}.refs.json", &refs_hash[..20]));
    let sidecar = b"{\"refs\":[\"keep\"]}".to_vec();
    fs::write(&sidecar_path, &sidecar).unwrap();

    let (app, cx) = open_project_window(cx, &fixture);
    enter_writing_view(cx, &app);
    open_writing_draft_row(cx, &app, 0, "theory/ddpm.md");
    app.update_in(cx, |app, window, cx| {
        let len = app.editor.as_ref().unwrap().len_utf16();
        app.set_selected_text_range(len..len, window, cx);
    });
    cx.simulate_input("追加。");
    assert!(app.read_with(&*cx, |app, _| app.writing_has_unsaved_changes()));

    click(cx, "writing-export-title");
    cx.simulate_input("DDPM 纯文本");
    click(cx, "writing-export");
    cx.run_until_parked();
    let exported_path = fixture.project.join("theory/DDPM 纯文本.md");
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.writing_ui.export_title, "DDPM 纯文本");
        assert_eq!(
            app.writing_ui.export_error.as_deref(),
            Some("请先保存当前草稿，再导出纯 Markdown。")
        );
        assert!(app.status.tone == Tone::Warn);
    });
    assert!(!exported_path.exists());

    click(cx, "writing-save");
    pump_writing_until(cx, &app, |app| {
        !app.writing_ui.saving && !app.writing_has_unsaved_changes()
    });
    let source_before_export = fs::read(&source_path).unwrap();
    let sidecar_before_export = fs::read(&sidecar_path).unwrap();
    let editor_text = app.read_with(&*cx, |app, _| app.editor.as_ref().unwrap().text());
    assert!(editor_text.contains(&refs_marker));
    assert!(editor_text.contains(block_marker));

    click(cx, "writing-export");
    pump_writing_until(cx, &app, |app| {
        !app.writing_ui.exporting
            && app.writing_ui.export_notice.is_some()
            && app
                .writing_ui
                .drafts
                .iter()
                .any(|entry| entry.path == "theory/DDPM 纯文本.md")
    });
    cx.run_until_parked();
    let exported_bytes = fs::read(&exported_path).unwrap();
    assert_eq!(exported_bytes, clean_markdown(&editor_text).into_bytes());
    assert_eq!(fs::read(&source_path).unwrap(), source_before_export);
    assert_eq!(fs::read(&sidecar_path).unwrap(), sidecar_before_export);
    assert_eq!(fs::read(&sidecar_path).unwrap(), sidecar);
    app.read_with(&*cx, |app, _| {
        assert!(app.writing_ui.export_error.is_none());
        assert_eq!(app.writing_ui.export_title, "");
        assert!(app
            .writing_ui
            .export_notice
            .as_deref()
            .is_some_and(|notice| notice.contains("theory/DDPM 纯文本.md")));
        assert_eq!(
            app.writing_ui.document.as_ref().unwrap().path,
            "theory/ddpm.md"
        );
    });
    assert!(cx.debug_bounds("writing-export-notice").is_some());
    close_project_session(cx, &app);
}

#[gpui::test]
fn writing_title_input_uses_utf16_ime_selection_and_validates_titles(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let ddpm_path = fixture.project.join("theory/ddpm.md");
    let ddpm_before = fs::read(&ddpm_path).unwrap();
    let (app, cx) = open_project_window(cx, &fixture);
    enter_writing_view(cx, &app);
    click(cx, "writing-new-title");

    app.update_in(cx, |app, window, cx| {
        app.replace_and_mark_text_in_range(None, "注意🙂", Some(4..4), window, cx);
        assert_eq!(app.writing_ui.new_title, "注意🙂");
        assert_eq!(app.writing_marked_text_range(), Some(0..4));
        assert_eq!(app.text_length_utf16(window, cx), Some(4));
        assert_eq!(
            app.writing_selection_for_input()
                .map(|selection| selection.range),
            Some(4..4)
        );
        app.replace_and_mark_text_in_range(None, "", Some(0..0), window, cx);
        assert_eq!(app.writing_ui.new_title, "");
        assert_eq!(app.writing_marked_text_range(), None);

        app.replace_and_mark_text_in_range(Some(0..0), "a\nb\tc", Some(1..1), window, cx);
        assert_eq!(app.writing_ui.new_title, "a b c");
        assert_eq!(app.writing_marked_text_range(), Some(0..5));
        app.unmark_text(window, cx);
        assert_eq!(app.writing_marked_text_range(), None);

        app.set_selected_text_range(0..1, window, cx);
        assert_eq!(
            app.writing_selection_for_input()
                .map(|selection| selection.range),
            Some(0..1)
        );
        app.replace_text_in_range(None, "甲", window, cx);
        assert_eq!(app.writing_ui.new_title, "甲 b c");
    });

    app.update_in(cx, |app, window, cx| {
        app.replace_text_in_range(Some(0..5), "坏/标题", window, cx);
        assert_eq!(app.writing_ui.new_title, "坏/标题");
    });
    click(cx, "writing-create");
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| {
        assert_eq!(
            app.writing_ui.new_title_error.as_deref(),
            Some(INVALID_DRAFT_TITLE_MESSAGE)
        );
        assert!(app.status.tone == Tone::Error);
        assert_eq!(
            app.writing_ui.active_field,
            Some(writing::WritingField::NewTitle)
        );
        assert!(app.writing_ui.document.is_none());
    });
    assert!(!fixture.project.join("theory/坏/标题.md").exists());

    click(cx, "writing-new-title");
    cx.simulate_keystrokes("ctrl-a");
    cx.simulate_input("ddpm");
    click(cx, "writing-create");
    pump_writing_until(cx, &app, |app| {
        !app.writing_ui.creating
            && app.writing_ui.new_title_error.as_deref() == Some(DRAFT_EXISTS_MESSAGE)
    });
    app.read_with(&*cx, |app, _| {
        assert!(app.status.tone == Tone::Error);
        assert_eq!(app.status.message, DRAFT_EXISTS_MESSAGE);
        assert!(app.writing_ui.document.is_none());
    });
    assert_eq!(fs::read(&ddpm_path).unwrap(), ddpm_before);
    close_project_session(cx, &app);
}

#[gpui::test]
fn writing_editor_native_input_undo_redo_selection_and_ctrl_s(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let path = fixture.project.join("theory/ddpm.md");
    let (app, cx) = open_project_window(cx, &fixture);
    enter_writing_view(cx, &app);
    open_writing_draft_row(cx, &app, 0, "theory/ddpm.md");

    cx.simulate_input("中文🙂 ");
    app.read_with(&*cx, |app, _| {
        assert!(app
            .editor
            .as_ref()
            .unwrap()
            .text()
            .starts_with("中文🙂 # DDPM"));
    });
    app.update_in(cx, |app, window, cx| {
        app.replace_and_mark_text_in_range(None, "初稿", Some(2..2), window, cx);
        assert!(app
            .editor
            .as_ref()
            .unwrap()
            .text()
            .starts_with("中文🙂 初稿# DDPM"));
        assert!(app.editor_marked_range.is_some());
        app.replace_and_mark_text_in_range(None, "", Some(0..0), window, cx);
        assert!(app
            .editor
            .as_ref()
            .unwrap()
            .text()
            .starts_with("中文🙂 # DDPM"));
        assert_eq!(app.editor_marked_range, None);
    });

    cx.simulate_keystrokes("ctrl-z");
    app.read_with(&*cx, |app, _| {
        assert!(app.editor.as_ref().unwrap().text().starts_with("# DDPM"));
    });
    cx.simulate_keystrokes("ctrl-y");
    app.read_with(&*cx, |app, _| {
        assert!(app
            .editor
            .as_ref()
            .unwrap()
            .text()
            .starts_with("中文🙂 # DDPM"));
    });

    app.update_in(cx, |app, window, cx| {
        app.set_selected_text_range(0..2, window, cx);
        assert_eq!(
            app.editor.as_ref().unwrap().selected_text().unwrap(),
            "中文"
        );
        app.replace_text_in_range(None, "序言", window, cx);
    });
    cx.simulate_keystrokes("ctrl-s");
    pump_writing_until(cx, &app, |app| {
        !app.writing_ui.saving
            && !app.writing_has_unsaved_changes()
            && fs::read(&path).ok() == app.editor.as_ref().map(|editor| editor.text().into_bytes())
    });
    let saved_text = app.read_with(&*cx, |app, _| {
        let editor = app.editor.as_ref().unwrap();
        assert!(editor.text().starts_with("序言🙂 # DDPM"));
        assert!(!app.writing_has_unsaved_changes());
        assert!(app.writing_ui.error.is_none());
        assert!(app.status.message.contains("已保存"));
        assert_eq!(
            app.writing_ui.document.as_ref().unwrap().baseline_text,
            editor.text()
        );
        editor.text()
    });
    assert_eq!(fs::read_to_string(&path).unwrap(), saved_text);

    cx.simulate_keystrokes("ctrl-p");
    cx.simulate_input("other");
    cx.simulate_keystrokes("escape");
    app.update_in(cx, |app, window, _cx| {
        assert!(!app.search_open);
        assert_eq!(app.active_input_target(window), Some(InputTarget::Editor));
    });
    close_project_session(cx, &app);
}

#[gpui::test]
fn first_pointer_click_after_composing_creates_the_draft(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let (app, view) = open_project_window(cx, &fixture);
    view.update(|window, _| window.activate_window());
    click(view, "btn-view-writing");
    click(view, "writing-new-title");
    app.update_in(view, |app, window, cx| {
        app.replace_and_mark_text_in_range(None, "zhong", Some(5..5), window, cx);
        app.replace_text_in_range(None, "中文", window, cx);
        assert_eq!(app.active_input_target(window), Some(InputTarget::Writing));
    });
    view.run_until_parked();
    let center = view.debug_bounds("writing-create").unwrap().center();
    view.simulate_mouse_down(center, gpui::MouseButton::Left, gpui::Modifiers::none());
    view.run_until_parked();
    view.simulate_mouse_up(center, gpui::MouseButton::Left, gpui::Modifiers::none());
    pump_writing_until(view, &app, |app| app.writing_ui.document.is_some());
    assert!(fixture.project.join("theory/中文.md").is_file());
    close_project_session(view, &app);
}

#[gpui::test]
fn mcp_dock_renders_at_both_window_sizes(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let (app, cx) = open_project_window(cx, &fixture);
    assert!(cx.debug_bounds("mcp-dock").is_none());
    click(cx, "btn-mcp");
    app.read_with(&*cx, |app, _| assert!(app.mcp_ui.open));
    assert!(cx.debug_bounds("mcp-dock").is_some());
    assert!(cx.debug_bounds("mcp-access").is_some());
    cx.simulate_resize(size(px(960.), px(640.)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("mcp-dock").is_some());
    assert!(cx.debug_bounds("mcp-close").is_none());
    assert!(cx.debug_bounds("mcp-toggle").is_none());
    click(cx, "mcp-receipt-input");
    app.update_in(cx, |app, window, cx| {
        app.replace_and_mark_text_in_range(None, "对", Some(0..1), window, cx);
    });
    click(cx, "btn-mcp");
    app.update_in(cx, |app, window, cx| {
        assert!(app.mcp_ui.open && app.mcp_focus.is_focused(window));
        assert_eq!(app.mcp_marked_text_range(), Some(0..1));
        app.replace_text_in_range(None, "对照", window, cx);
    });
    click(cx, "btn-mcp");
    app.update_in(cx, |app, window, _| {
        assert!(!app.mcp_ui.open && app.root_focus.is_focused(window));
        assert!(app.mcp_ui.field.active.is_none());
        assert_eq!(app.mcp_ui.receipt, "对照");
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("mcp-dock").is_none());
    close_mcp_app(cx, &app);
}

#[gpui::test]
fn mcp_input_composition_search_and_focus_use_mcp_target(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let (app, cx) = open_project_window(cx, &fixture);
    click(cx, "btn-mcp");
    click(cx, "mcp-receipt-input");
    app.update_in(cx, |app, window, cx| {
        assert_eq!(app.active_input_target(window), Some(InputTarget::Mcp));
        assert!(app.mcp_focus.is_focused(window));
        app.replace_and_mark_text_in_range(None, "注意🙂", Some(4..4), window, cx);
        assert_eq!(app.mcp_ui.receipt, "注意🙂");
        assert_eq!(app.mcp_ui.field.marked_range, Some(0..10));
        assert_eq!(app.mcp_marked_text_range(), Some(0..4));
        assert_eq!(app.text_length_utf16(window, cx), Some(4));
        assert_eq!(
            app.mcp_selection_for_input()
                .map(|selection| selection.range),
            Some(4..4)
        );
        app.replace_and_mark_text_in_range(None, "", Some(0..0), window, cx);
        assert_eq!(app.mcp_ui.receipt, "");
        assert_eq!(app.mcp_ui.field.marked_range, None);
        assert_eq!(app.mcp_marked_text_range(), None);
        assert_eq!(app.text_length_utf16(window, cx), Some(0));
        app.replace_and_mark_text_in_range(Some(0..0), "a\nb\tc", Some(1..1), window, cx);
        assert_eq!(app.mcp_ui.receipt, "a b c");
        assert_eq!(app.mcp_ui.field.marked_range, Some(0..5));
        app.replace_and_mark_text_in_range(None, "", Some(0..0), window, cx);
        assert_eq!(app.mcp_ui.receipt, "");
        assert_eq!(app.mcp_ui.field.marked_range, None);
        app.replace_text_in_range(Some(0..0), "draft receipt", window, cx);
    });
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.mcp_ui.receipt, "draft receipt");
        assert_eq!(app.mcp_ui.field.active, Some(super::mcp::McpField::Receipt));
    });

    cx.simulate_keystrokes("ctrl-p");
    app.read_with(&*cx, |app, _| {
        assert!(app.search_open);
        assert_eq!(app.mcp_ui.receipt, "draft receipt");
    });
    app.update_in(cx, |app, window, _cx| {
        assert_eq!(app.active_input_target(window), Some(InputTarget::Search));
    });
    cx.simulate_input("train");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    app.update_in(cx, |app, window, _cx| {
        assert!(!app.search_open);
        assert_eq!(app.active_input_target(window), Some(InputTarget::Mcp));
        assert!(app.mcp_focus.is_focused(window));
    });
    cx.simulate_input("!");
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.mcp_ui.receipt, "draft receipt!");
    });
    close_mcp_app(cx, &app);
}
