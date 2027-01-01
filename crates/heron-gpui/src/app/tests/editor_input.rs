use super::*;

#[gpui::test]
fn code_outline_ignores_late_response_after_file_switch_and_project_reset(cx: &mut TestAppContext) {
    let fixture = setup_project();
    fs::write(
        fixture.project.join("src/model.py"),
        "class Model:\n    def forward(self, x):\n        return x\n",
    )
    .unwrap();
    fs::write(
        fixture.project.join("src/other.py"),
        "class Other:\n    pass\n",
    )
    .unwrap();
    let Some((memory, log)) = code_memory_fixture(
        fixture._temp.path(),
        &[("HERON_GPUI_MCP_OUTLINE_DELAY_MS", "250")],
    ) else {
        eprintln!("skipping GPUI code-memory outline race test: node is required");
        return;
    };
    let (app, cx) = open_code_memory_window(cx, &fixture, memory);
    app.update(cx, |app, cx| {
        app.open_document("src/model.py", cx);
        app.open_document("src/other.py", cx);
    });
    pump_visual_until(cx, &app, |app| {
        app.code_outline.source_path.as_deref() == Some("src/other.py")
            && app.code_outline.memory_report.is_some()
            && !app.code_outline.loading
    });
    app.read_with(&*cx, |app, _| {
        let names: Vec<_> = app
            .code_outline
            .visible_symbols
            .iter()
            .map(|symbol| symbol.name.as_str())
            .collect();
        assert_eq!(names, vec!["Other"]);
    });

    clear_code_memory_log(&log);
    app.update(cx, |app, cx| app.open_document("src/model.py", cx));
    cx.run_until_parked();
    wait_code_memory_log(&log, |entries| {
        entries.iter().any(|entry| {
            entry["event"] == "tool"
                && entry["name"] == "get_file_outline"
                && entry["file_path"] == "src/model.py"
        })
    });
    app.update(cx, |app, _| app.reset_algorithms_for_project());
    app.read_with(&*cx, |app, _| {
        assert!(app.code_outline.source_path.is_none());
        assert!(app.code_outline.memory_report.is_none());
        assert!(app.code_outline.visible_symbols.is_empty());
        assert_eq!(app.code_outline.provider(), OutlineProvider::Local);
    });
    let stopped = wait_code_memory_log(&log, |entries| {
        entries.iter().any(|entry| entry["event"] == "exit")
    });
    assert!(!stopped.iter().any(|entry| entry["event"] == "start"));
    std::thread::sleep(Duration::from_millis(350));
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| {
        assert!(app.code_outline.source_path.is_none());
        assert!(app.code_outline.memory_report.is_none());
        assert!(app.code_outline.visible_symbols.is_empty());
        assert_eq!(app.code_outline.provider(), OutlineProvider::Local);
    });
    app.update(cx, |app, _| {
        if let Some(mut session) = app.session.take() {
            session.close().expect("close outline session");
        }
    });
}

#[gpui::test]
fn code_outline_sidebar_fits_desktop_and_compact_layouts(cx: &mut TestAppContext) {
    let fixture = setup_project();
    fs::write(
        fixture.project.join("src/kernel.cu"),
        concat!(
            "struct Kernel {\n",
            "    void launch(float *x) {\n",
            "        x[0] = 1.0f;\n",
            "    }\n",
            "};\n\n",
            "__global__ void softmax_kernel(float *x) {\n",
            "    x[0] = 0.0f;\n",
            "}\n",
        ),
    )
    .unwrap();
    let Some((memory, log)) = code_memory_fixture(fixture._temp.path(), &[]) else {
        eprintln!("skipping GPUI code-memory outline layout test: node is required");
        return;
    };
    let (app, cx) = open_code_memory_window(cx, &fixture, memory);
    app.update(cx, |app, cx| app.open_document("src/kernel.cu", cx));
    pump_visual_until(cx, &app, |app| {
        app.code_outline.memory_report.is_some() && !app.code_outline.loading
    });
    click(cx, "btn-sidebar-outline");
    assert_outline_bounds(cx, 1440., 900.);
    cx.simulate_resize(size(px(960.), px(640.)));
    cx.run_until_parked();
    assert_outline_bounds(cx, 960., 640.);
    click(cx, "outline-row-2");
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.document.as_ref().unwrap().line, 7);
    });
    close_code_memory_app(cx, &app, &log);
}

#[gpui::test]
fn code_outline_local_parser_truncates_large_files_and_shows_note(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let many = (0..3001)
        .map(|index| format!("def function_{index}():\n    return {index}\n"))
        .collect::<Vec<_>>()
        .join("\n");
    fs::write(fixture.project.join("src/many.py"), many).unwrap();
    let (app, cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    app.update(cx, |app, cx| app.open_document("src/many.py", cx));
    pump_visual_until(cx, &app, |app| {
        app.code_outline.error.is_some() && !app.code_outline.loading
    });
    app.read_with(&*cx, |app, _| {
        let report = app
            .code_outline
            .effective_report()
            .expect("local outline for large Python file");
        assert!(report.truncated);
        assert_eq!(report.symbols.len(), 3000);
        assert_eq!(app.code_outline.visible_symbols.len(), 3000);
    });
    click(cx, "btn-sidebar-outline");
    let root = cx.debug_bounds("heron-root").expect("root bounds");
    let note = cx.debug_bounds("outline-note").expect("truncation note");
    assert!(note.size.width > px(0.));
    assert!(note.size.height > px(0.));
    assert!(note.origin.x >= root.origin.x);
    assert!(note.right() <= root.right());
    assert!(note.bottom() <= root.bottom());
    assert!(cx.debug_bounds("outline-row-0").is_some());
    app.update(cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn region_search_opens_theory_document_and_selects_region(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let links_before = fs::read(fixture.project.join(LINKS_PATH)).unwrap();
    let app = cx.new(|cx| HeronApp::new(Some(fixture.project.clone()), fixture.data.clone(), cx));
    app.update(cx, |app, cx| {
        app.open_document("src/train.py", cx);
        app.open_search(SearchMode::Content);
        app.set_search_query("预".to_string(), cx);
    });
    pump_until(cx, &app, |app| {
        app.search_open && !app.search_loading && !app.search_results.is_empty()
    });
    let region_index = app.read_with(cx, |app, _| {
        let index = app
            .search_results
            .iter()
            .position(|result| {
                matches!(
                    result,
                    SearchResult::Region(hit)
                        if hit.region_id == "reg_noise"
                            && hit.path == "theory/ddpm.md"
                            && hit.label == "预测噪声"
                            && hit.quote == "predict"
                )
            })
            .expect("region result missing");
        assert_eq!(index, 0, "label matches should rank ahead of content");
        index
    });
    app.update(cx, |app, cx| {
        app.search_selected = region_index;
        app.activate_search_selected(None, cx);
    });
    app.read_with(cx, |app, _| {
        assert!(!app.search_open);
        let document = app.document.as_ref().unwrap();
        assert_eq!(document.path, "theory/ddpm.md");
        assert_eq!(document.line, 3);
        assert_eq!(app.selected_region.as_deref(), Some("reg_noise"));
        assert_eq!(app.selected_link, None);
        assert_eq!(app.highlight, Some((3, 3)));
        assert_eq!(app.session.as_ref().unwrap().state().registry_revision, 1);
    });
    assert_eq!(
        fs::read(fixture.project.join(LINKS_PATH)).unwrap(),
        links_before
    );
    app.update(cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn search_overlay_modes_fit_the_compact_window(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let (app, cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    cx.simulate_resize(size(px(960.), px(640.)));
    cx.run_until_parked();
    click(cx, "btn-search");
    cx.run_until_parked();
    let root = cx.debug_bounds("heron-root").unwrap();
    for selector in [
        "search-overlay",
        "search-mode-open",
        "search-mode-content",
        "search-mode-symbols",
        "search-input",
    ] {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("missing bounds for {selector} at 960x640"));
        assert!(bounds.size.width > px(0.), "{selector} has zero width");
        assert!(bounds.size.height > px(0.), "{selector} has zero height");
        assert!(bounds.origin.x >= root.origin.x, "{selector} escapes left");
        assert!(bounds.right() <= root.right(), "{selector} escapes right");
        assert!(bounds.origin.y >= root.origin.y, "{selector} escapes top");
        assert!(
            bounds.bottom() <= root.bottom(),
            "{selector} escapes bottom"
        );
    }
    click(cx, "search-mode-open");
    app.update(cx, |app, cx| {
        app.set_search_query("zzzz_no_file_243".to_string(), cx)
    });
    pump_visual_until(cx, &app, |app| {
        !app.search_loading && app.search_results.is_empty()
    });
    assert!(cx.debug_bounds("search-empty").unwrap().bottom() <= root.bottom());
    app.update(cx, |app, cx| app.set_search_query(String::new(), cx));
    click(cx, "search-mode-symbols");
    pump_visual_until(cx, &app, |app| {
        app.search_mode == SearchMode::Symbols && !app.search_loading
    });
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.search_mode, SearchMode::Symbols);
        assert!(app.search_error.is_none());
    });
    app.update(cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn search_input_composition_uses_utf16_ranges(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let (app, cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    app.update_in(cx, |app, window, cx| {
        app.open_search(SearchMode::Content);
        app.focus_search(window, cx);
        app.replace_and_mark_text_in_range(None, "注意🙂", Some(4..4), window, cx);
        assert_eq!(app.search_query, "注意🙂");
        assert_eq!(app.search_marked_range, Some(0..10));
        assert_eq!(app.text_length_utf16(window, cx), Some(4));
        app.replace_and_mark_text_in_range(None, "", Some(0..0), window, cx);
        assert_eq!(app.search_query, "");
        assert_eq!(app.search_marked_range, None);
    });
    app.update(cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn editor_native_input_ime_save_and_reopen(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let yaml_before = fs::read(fixture.project.join(LINKS_PATH)).unwrap();
    let (app, cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    click(cx, "btn-edit");
    app.read_with(&*cx, |app, _| {
        assert!(app.editing);
        assert!(app.editor.is_some());
        assert_eq!(
            app.editor.as_ref().unwrap().selection(),
            TextRange::cursor(Position { line: 0, column: 0 })
        );
    });

    cx.simulate_input("中文🙂 ");
    app.read_with(&*cx, |app, _| {
        let editor = app.editor.as_ref().unwrap();
        assert!(editor.text().starts_with("中文🙂 # DDPM"));
        assert!(editor.dirty());
        assert!(app.status.message.len() < 200);
    });

    app.update_in(cx, |app, window, cx| {
        app.replace_and_mark_text_in_range(None, "初稿", Some(2..2), window, cx);
    });
    app.read_with(&*cx, |app, _| {
        let editor = app.editor.as_ref().unwrap();
        assert!(editor.text().starts_with("中文🙂 初稿# DDPM"));
        assert!(app.editor_marked_range.is_some());
    });

    app.update_in(cx, |app, window, cx| {
        app.replace_and_mark_text_in_range(None, "", Some(0..0), window, cx);
    });
    app.read_with(&*cx, |app, _| {
        let editor = app.editor.as_ref().unwrap();
        assert!(editor.text().starts_with("中文🙂 # DDPM"));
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

    cx.simulate_keystrokes("ctrl-s");
    app.read_with(&*cx, |app, _| {
        assert!(!app.editor.as_ref().unwrap().dirty());
        assert!(app.editor_error.is_none());
        assert!(app.status.message.contains("已保存"));
        assert_eq!(app.session.as_ref().unwrap().state().registry_revision, 1);
    });
    assert_eq!(
        fs::read_to_string(fixture.project.join("theory/ddpm.md")).unwrap(),
        "中文🙂 # DDPM\n\npredict noise\n"
    );
    assert_eq!(
        fs::read(fixture.project.join(LINKS_PATH)).unwrap(),
        yaml_before
    );
    app.update(cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });

    let (reopened, cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    reopened.read_with(&*cx, |app, _| {
        let document = app.document.as_ref().unwrap();
        assert_eq!(document.path, "theory/ddpm.md");
        assert!(document.lines[0].starts_with("中文🙂 # DDPM"));
        assert_eq!(
            app.editor.as_ref().unwrap().text().split('\n').next(),
            Some("中文🙂 # DDPM")
        );
    });
    reopened.update(cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn editor_conflict_refuses_overwrite_and_reloads_external_content(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let path = fixture.project.join("theory/ddpm.md");
    let (app, cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    click(cx, "btn-edit");
    cx.simulate_input("local ");
    fs::write(&path, "external\n").unwrap();
    cx.simulate_keystrokes("ctrl-s");
    app.read_with(&*cx, |app, _| {
        assert!(app.editor.as_ref().unwrap().dirty());
        assert!(app
            .editor_error
            .as_deref()
            .is_some_and(|error| error.contains("外部修改")));
        assert!(app.status.tone == Tone::Error);
    });
    assert_eq!(fs::read_to_string(&path).unwrap(), "external\n");
    click(cx, "btn-reload-file");
    click(cx, "btn-confirm-reload");
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.editor.as_ref().unwrap().text(), "external\n");
        assert!(!app.editor.as_ref().unwrap().dirty());
        assert!(app.editor_error.is_none());
        assert_eq!(app.document.as_ref().unwrap().lines[0], "external");
    });
    app.update(cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn editor_preserves_crlf_and_deletes_whole_line_break(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let path = fixture.project.join("src/crlf.txt");
    fs::write(&path, "one\r\ntwo\r\n").unwrap();
    let (app, cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    app.update(cx, |app, cx| {
        app.open_document("src/crlf.txt", cx);
    });
    click(cx, "btn-edit");
    cx.simulate_keystrokes("end enter");
    cx.simulate_input("new");
    cx.simulate_keystrokes("backspace");
    cx.simulate_keystrokes("ctrl-s");
    app.read_with(&*cx, |app, _| {
        assert!(app.editor_error.is_none());
        let text = app.editor.as_ref().unwrap().text();
        assert_eq!(text, "one\r\nne\r\ntwo\r\n");
        assert!(!text.replace("\r\n", "").contains('\n'));
    });
    assert_eq!(fs::read(&path).unwrap(), b"one\r\nne\r\ntwo\r\n".to_vec());
    app.update(cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn editor_mouse_click_and_utf16_selection_use_visible_layout(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let (app, cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    click(cx, "btn-edit");
    let bounds = cx
        .debug_bounds("editor-scroll")
        .expect("editor scroll bounds");
    let click_point = gpui::point(
        bounds.left() + px(64.),
        bounds.top() + px(EDITOR_TOP_PADDING + EDITOR_LINE_HEIGHT + 8.),
    );
    cx.simulate_click(click_point, Modifiers::none());
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.editor.as_ref().unwrap().selection().start.line, 1);
        assert!(app.editor_visible_layouts.len() <= 4);
    });
    app.update_in(cx, |app, window, cx| {
        app.set_selected_text_range(0..2, window, cx);
        assert_eq!(app.editor.as_ref().unwrap().selected_text().unwrap(), "# ");
        app.replace_text_in_range(None, "", window, cx);
        assert!(app.editor.as_ref().unwrap().text().starts_with("DDPM"));
        assert!(app.editor_error.is_none());
        assert!(app.text_length_utf16(window, cx).is_some_and(|len| len > 0));
    });
    app.update(cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}
