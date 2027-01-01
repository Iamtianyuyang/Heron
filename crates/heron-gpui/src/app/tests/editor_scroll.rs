use super::*;

#[gpui::test]
fn editor_virtualizes_visible_lines(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let large = fixture.project.join("src/large.txt");
    let content = (1..=20_000)
        .map(|line| format!("line {line} content"))
        .collect::<Vec<_>>()
        .join("\n");
    fs::write(&large, &content).unwrap();
    let (app, cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    app.update(cx, |app, cx| {
        app.open_document("src/large.txt", cx);
        cx.notify();
    });
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| {
        let document = app.document.as_ref().unwrap();
        assert_eq!(document.path, "src/large.txt");
        assert!(document.error.is_none(), "open error: {:?}", document.error);
        assert!(app.editor.is_some(), "editor should be initialized");
    });
    click(cx, "btn-edit");
    app.read_with(&*cx, |app, _| {
        assert!(app.editing);
        assert!(
            app.editor_visible_layouts.len() < 120,
            "visible layouts should be bounded, got {}",
            app.editor_visible_layouts.len()
        );
        assert!(app.editor.as_ref().unwrap().len_lines() >= 20_000);
    });
    app.update(cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn markdown_renders_structured_blocks_math_and_refreshes_after_edit(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let path = fixture.project.join("theory/ddpm.md");
    fs::write(
        &path,
        "# DDPM 标题\n\n段落包含 **粗体**、*斜体*、`inline`、$x^2$ 与 [说明](docs/ref.md)。\n\n> 提示内容\n\n- [x] 任务一\n- 普通项\n\n| 列一 | 列二 |\n| --- | ---: |\n| 值 | 42 |\n\n$$\n\\frac{a+b}{\\sqrt{x}}\n$$\n\n```rust\nfn main() {}\n```\n",
    )
    .unwrap();
    let yaml_before = fs::read(fixture.project.join(LINKS_PATH)).unwrap();
    let (app, cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| {
        let document = app.document.as_ref().unwrap();
        assert_eq!(document.path, "theory/ddpm.md");
        assert!(document.error.is_none());
        assert!(document.lines[0].starts_with("# DDPM 标题"));
        let model = document.markdown.as_ref().expect("markdown model");
        assert!(model.blocks().len() >= 7);
        assert_eq!(app.markdown_list.item_count(), model.blocks().len());
        assert_eq!(document.markdown_line_ranges.len(), model.blocks().len());
        let plain = model.plain_text();
        assert!(plain.contains("DDPM 标题"));
        assert!(plain.contains("粗体"));
        assert!(!plain.contains("**粗体**"));
        let math = model
            .blocks()
            .iter()
            .find_map(|block| match &block.kind {
                BlockKind::MathBlock { formula } => Some(formula),
                _ => None,
            })
            .expect("display math block");
        assert!(math.is_valid(), "diagnostics: {:?}", math.diagnostics);
        assert!(!math.layout.is_empty());
        assert!(math.fallback_text.contains("a+b"));
        assert!(model.blocks().iter().any(|block| matches!(
            &block.kind,
            BlockKind::Table { header, rows, .. } if header.len() == 2 && rows.len() == 1
        )));
    });
    assert!(cx.debug_bounds("markdown-view").is_some());
    for selector in ["md-quote", "md-table", "md-math-block", "md-code-block"] {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("missing markdown selector {selector}"));
        assert!(bounds.size.width > px(100.));
        assert!(bounds.size.height > px(8.));
    }

    click(cx, "btn-edit");
    cx.simulate_input("前言 ");
    cx.simulate_keystrokes("ctrl-s");
    app.read_with(&*cx, |app, _| {
        assert!(app.editor_error.is_none());
        assert!(fs::read_to_string(&path)
            .unwrap()
            .starts_with("前言 # DDPM"));
        let model = app
            .document
            .as_ref()
            .and_then(|document| document.markdown.as_ref())
            .expect("updated markdown model");
        assert!(model.plain_text().starts_with("前言 # DDPM"));
        assert_eq!(app.session.as_ref().unwrap().state().registry_revision, 1);
    });
    click(cx, "btn-stop-edit");
    cx.run_until_parked();
    assert!(cx.debug_bounds("md-code-block").is_some());
    assert_eq!(
        fs::read(fixture.project.join(LINKS_PATH)).unwrap(),
        yaml_before
    );
    app.update(cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn markdown_long_document_scrolls_to_source_line_without_eager_layout(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let path = fixture.project.join("theory/ddpm.md");
    let content = (0..400)
        .map(|index| format!("## 段落 {index}\n\n内容 {index}\n"))
        .collect::<Vec<_>>()
        .join("\n");
    fs::write(&path, &content).unwrap();
    let (app, cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    cx.simulate_resize(size(px(960.), px(640.)));
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.markdown_list.item_count(), 800);
        assert_eq!(
            app.markdown_list.logical_scroll_top().item_ix,
            0,
            "only the top of the document should be mounted initially"
        );
    });
    app.update(cx, |app, cx| {
        app.go_to_document_line(600, cx);
    });
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| {
        assert!(
            app.markdown_list.logical_scroll_top().item_ix > 250,
            "expected scroll near source line 600, got {}",
            app.markdown_list.logical_scroll_top().item_ix
        );
        assert_eq!(app.document.as_ref().unwrap().line, 600);
    });
    app.update(cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn editor_typing_group_ends_on_search_blur_and_search_restores_editor_focus(
    cx: &mut TestAppContext,
) {
    let fixture = setup_project();
    let (app, cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    click(cx, "btn-edit");
    cx.simulate_input("AB");
    app.read_with(&*cx, |app, _| {
        assert!(app.editor_typing_group);
        assert!(app.editor.as_ref().unwrap().is_group_active());
        assert!(app.editor.as_ref().unwrap().text().starts_with("AB# DDPM"));
    });
    cx.simulate_keystrokes("ctrl-p");
    app.read_with(&*cx, |app, _| {
        assert!(app.search_open);
        assert!(!app.editor_typing_group);
        assert!(!app.editor.as_ref().unwrap().is_group_active());
    });
    cx.simulate_input("train");
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.search_query, "train");
        assert!(app.editor.as_ref().unwrap().text().starts_with("AB# DDPM"));
    });
    cx.simulate_keystrokes("escape");
    app.read_with(&*cx, |app, _| {
        assert!(!app.search_open);
        assert!(app.editing);
    });
    cx.simulate_input("C");
    app.read_with(&*cx, |app, _| {
        assert!(app.editor.as_ref().unwrap().text().starts_with("ABC# DDPM"));
        assert!(app.editor_typing_group);
        assert_eq!(app.search_query, "train");
    });
    app.update(cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn inspector_region_edit_cancel_commit_undo_redo_and_reopen(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let yaml_before = fs::read(fixture.project.join(LINKS_PATH)).unwrap();
    let (app, cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    let revision_before = app.read_with(&*cx, |app, _| {
        app.session.as_ref().unwrap().state().registry_revision
    });
    assert!(cx.debug_bounds("region-edit").is_some());

    click(cx, "region-edit");
    app.read_with(&*cx, |app, _| {
        assert!(matches!(
            app.inspector_edit,
            Some(InspectorEdit::Region { .. })
        ));
    });
    cx.simulate_keystrokes("ctrl-a");
    cx.simulate_input("临时名称🙂");
    app.read_with(&*cx, |app, _| {
        let Some(InspectorEdit::Region { label, error, .. }) = app.inspector_edit.as_ref() else {
            panic!("region editor should remain open");
        };
        assert_eq!(label, "临时名称🙂");
        assert!(error.is_none());
        assert_eq!(
            app.session.as_ref().unwrap().registry().file.regions[0].label,
            "预测噪声"
        );
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before
        );
    });
    app.update_in(cx, |app, window, cx| {
        app.replace_and_mark_text_in_range(None, "草稿", Some(2..2), window, cx);
        assert!(app.inspector_marked_range.is_some());
        let length = app.text_length_utf16(window, cx).unwrap();
        assert!(length >= 8);
        app.replace_and_mark_text_in_range(None, "", Some(0..0), window, cx);
        assert!(app.inspector_marked_range.is_none());
        assert_eq!(app.text_length_utf16(window, cx), Some(length - 2));
    });
    cx.simulate_keystrokes("escape");
    app.read_with(&*cx, |app, _| {
        assert!(app.inspector_edit.is_none());
        assert_eq!(
            app.session.as_ref().unwrap().registry().file.regions[0].label,
            "预测噪声"
        );
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before
        );
        assert!(app.status.message.contains("已取消编辑"));
    });
    assert_eq!(
        fs::read(fixture.project.join(LINKS_PATH)).unwrap(),
        yaml_before
    );

    click(cx, "region-edit");
    cx.simulate_keystrokes("ctrl-a");
    cx.simulate_keystrokes("backspace");
    click(cx, "region-edit-save");
    app.read_with(&*cx, |app, _| {
        let Some(InspectorEdit::Region { error, .. }) = app.inspector_edit.as_ref() else {
            panic!("invalid region edit should stay open");
        };
        assert!(error
            .as_deref()
            .is_some_and(|error| error.contains("请填写区域名称")));
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before
        );
    });
    click(cx, "region-edit-cancel");

    click(cx, "region-edit");
    cx.simulate_keystrokes("ctrl-a");
    cx.simulate_input("前向过程");
    click(cx, "region-edit-summary");
    cx.simulate_input("预测噪声分支");
    click(cx, "region-kind-2");
    click(cx, "region-color-2");
    app.read_with(&*cx, |app, _| {
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before
        );
        assert!(app.session.as_ref().unwrap().registry().file.regions[0]
            .summary
            .is_empty());
    });
    click(cx, "region-edit-save");
    app.read_with(&*cx, |app, _| {
        let region = &app.session.as_ref().unwrap().registry().file.regions[0];
        assert_eq!(region.label, "前向过程");
        assert_eq!(region.summary, "预测噪声分支");
        assert_eq!(region.kind, RegionKind::Derivation);
        assert_eq!(region.color, Some(2));
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before + 1
        );
        assert!(app.inspector_edit.is_none());
        assert!(app.status.message.contains("已更新区域"));
    });
    assert_eq!(
        fs::read(fixture.project.join(LINKS_PATH)).unwrap(),
        yaml_before
    );

    click(cx, "btn-undo");
    app.read_with(&*cx, |app, _| {
        let region = &app.session.as_ref().unwrap().registry().file.regions[0];
        assert_eq!(region.label, "预测噪声");
        assert!(region.summary.is_empty());
        assert_eq!(region.kind, RegionKind::Objective);
        assert_eq!(region.color, Some(0));
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before + 2
        );
    });
    click(cx, "btn-redo");
    app.read_with(&*cx, |app, _| {
        let region = &app.session.as_ref().unwrap().registry().file.regions[0];
        assert_eq!(region.label, "前向过程");
        assert_eq!(region.summary, "预测噪声分支");
        assert_eq!(region.kind, RegionKind::Derivation);
        assert_eq!(region.color, Some(2));
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before + 3
        );
    });
    app.update(&mut *cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
    assert_eq!(
        fs::read(fixture.project.join(LINKS_PATH)).unwrap(),
        yaml_before
    );

    let (reopened, cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    reopened.read_with(&*cx, |app, _| {
        let region = &app.session.as_ref().unwrap().registry().file.regions[0];
        assert_eq!(region.label, "前向过程");
        assert_eq!(region.summary, "预测噪声分支");
        assert_eq!(region.kind, RegionKind::Derivation);
        assert_eq!(region.color, Some(2));
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before + 3
        );
        assert!(app.inspector_edit.is_none());
    });
    assert_eq!(
        fs::read(fixture.project.join(LINKS_PATH)).unwrap(),
        yaml_before
    );
    reopened.update(&mut *cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn inspector_link_note_and_role_edit_form_one_undo_step(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let yaml_before = fs::read(fixture.project.join(LINKS_PATH)).unwrap();
    let (app, cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    let revision_before = app.read_with(&*cx, |app, _| {
        app.session.as_ref().unwrap().state().registry_revision
    });

    click(cx, "link-edit-lnk_noise");
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.selected_link.as_deref(), Some("lnk_noise"));
        assert!(matches!(
            app.inspector_edit,
            Some(InspectorEdit::Link { .. })
        ));
    });
    cx.simulate_input("不应保存");
    cx.simulate_keystrokes("escape");
    app.read_with(&*cx, |app, _| {
        assert!(app.inspector_edit.is_none());
        let link = &app.session.as_ref().unwrap().registry().file.links[0];
        assert!(link.note.is_empty());
        assert_eq!(link.role, Role::Implements);
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before
        );
    });

    click(cx, "link-edit-lnk_noise");
    cx.simulate_input("中文批注：对应模型前向");
    click(cx, "link-role-2");
    click(cx, "link-note-input");
    cx.simulate_keystrokes("enter");
    app.read_with(&*cx, |app, _| {
        let link = &app.session.as_ref().unwrap().registry().file.links[0];
        assert_eq!(link.note, "中文批注：对应模型前向");
        assert_eq!(link.role, Role::Validates);
        assert_eq!(app.selected_link.as_deref(), Some("lnk_noise"));
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before + 1
        );
        assert!(app.inspector_edit.is_none());
        assert!(app.status.message.contains("已更新关联批注"));
    });
    assert_eq!(
        fs::read(fixture.project.join(LINKS_PATH)).unwrap(),
        yaml_before
    );

    click(cx, "btn-undo");
    app.read_with(&*cx, |app, _| {
        let link = &app.session.as_ref().unwrap().registry().file.links[0];
        assert!(link.note.is_empty());
        assert_eq!(link.role, Role::Implements);
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before + 2
        );
    });
    click(cx, "btn-redo");
    app.read_with(&*cx, |app, _| {
        let link = &app.session.as_ref().unwrap().registry().file.links[0];
        assert_eq!(link.note, "中文批注：对应模型前向");
        assert_eq!(link.role, Role::Validates);
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before + 3
        );
    });
    app.update(&mut *cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
    assert_eq!(
        fs::read(fixture.project.join(LINKS_PATH)).unwrap(),
        yaml_before
    );

    let (reopened, cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    reopened.read_with(&*cx, |app, _| {
        let link = &app.session.as_ref().unwrap().registry().file.links[0];
        assert_eq!(link.note, "中文批注：对应模型前向");
        assert_eq!(link.role, Role::Validates);
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before + 3
        );
    });
    assert_eq!(
        fs::read(fixture.project.join(LINKS_PATH)).unwrap(),
        yaml_before
    );
    reopened.update(&mut *cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}
