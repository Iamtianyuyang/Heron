use super::*;

#[gpui::test]
fn code_outline_uses_memory_mcp_for_nested_cuda_symbols_and_jumps(cx: &mut TestAppContext) {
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
    fs::write(
        fixture.project.join("src/model.py"),
        "class Model:\n    def forward(self, x):\n        return x\n",
    )
    .unwrap();
    let Some((memory, log)) = code_memory_fixture(fixture._temp.path(), &[]) else {
        eprintln!("skipping GPUI code-memory outline test: node is required");
        return;
    };
    let (app, cx) = open_code_memory_window(cx, &fixture, memory);
    app.update(cx, |app, cx| app.open_document("src/kernel.cu", cx));
    pump_visual_until(cx, &app, |app| {
        app.code_outline.memory_report.is_some() && !app.code_outline.loading
    });
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.code_outline.provider(), OutlineProvider::Memory);
        assert_eq!(
            app.code_outline.provider_text(),
            "结构来自 codebase-memory-mcp"
        );
        let report = app
            .code_outline
            .effective_report()
            .expect("remote CUDA outline");
        assert_eq!(report.language, CodeSymbolLanguage::Plain);
        assert_eq!(
            code_language_label("src/kernel.cu", report.language),
            "CUDA"
        );
        let symbols: Vec<_> = report
            .symbols
            .iter()
            .map(|symbol| {
                (
                    symbol.name.as_str(),
                    symbol.kind,
                    symbol.line,
                    symbol.end_line,
                    symbol.depth,
                    symbol.parent.as_deref(),
                )
            })
            .collect();
        assert_eq!(
            symbols,
            vec![
                ("Kernel", CodeSymbolKind::Struct, 1, 5, 0, None),
                ("launch", CodeSymbolKind::Method, 2, 4, 1, Some("Kernel")),
                ("softmax_kernel", CodeSymbolKind::Function, 7, 9, 0, None),
            ]
        );
        assert!(report.symbols[0].detail.contains("struct Kernel"));
    });
    click(cx, "btn-sidebar-outline");
    for selector in ["outline-row-0", "outline-row-1", "outline-row-2"] {
        assert!(
            cx.debug_bounds(selector).is_some(),
            "missing outline row {selector}"
        );
    }
    click(cx, "outline-row-1");
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.document.as_ref().unwrap().line, 2);
        assert_eq!(
            app.code_outline.active_symbol_id(2),
            Some("2:method:launch")
        );
    });

    click(cx, "outline-filter");
    cx.simulate_input("softmax");
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.code_outline.filter, "softmax");
        let visible: Vec<_> = app
            .code_outline
            .visible_symbols
            .iter()
            .map(|symbol| symbol.name.as_str())
            .collect();
        assert_eq!(visible, vec!["softmax_kernel"]);
    });
    click(cx, "outline-row-0");
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.document.as_ref().unwrap().line, 7);
        assert_eq!(
            app.code_outline.active_symbol_id(7),
            Some("7:function:softmax_kernel")
        );
    });
    click(cx, "outline-filter");
    cx.simulate_keystrokes("ctrl-a");
    cx.simulate_keystrokes("backspace");
    cx.simulate_keystrokes("escape");
    app.read_with(&*cx, |app, _| {
        assert!(app.code_outline.filter.is_empty());
        assert_eq!(app.code_outline.visible_symbols.len(), 3);
    });

    cx.simulate_keystrokes("ctrl-t");
    app.read_with(&*cx, |app, _| {
        assert!(app.search_open);
        assert_eq!(app.search_mode, SearchMode::Symbols);
        assert_eq!(app.search_results.len(), 3);
        assert!(app.search_results.iter().all(|result| matches!(
            result,
            SearchResult::Symbol(hit) if hit.path == "src/kernel.cu" && hit.language == "CUDA"
        )));
    });
    app.update(cx, |app, cx| {
        app.set_search_query("launch".to_string(), cx);
    });
    pump_visual_until(cx, &app, |app| {
        app.search_results.len() == 1
            && app.search_results.iter().all(|result| {
                matches!(
                    result,
                    SearchResult::Symbol(hit)
                        if hit.qualified_name == "Kernel.launch"
                            && hit.line == 2
                            && hit.kind == CodeSymbolKind::Method
                            && code_symbol_kind_label(hit.kind) == "方法"
                )
            })
    });
    click(cx, "search-result-0");
    app.read_with(&*cx, |app, _| {
        assert!(!app.search_open);
        assert_eq!(app.document.as_ref().unwrap().line, 2);
    });

    let entries = read_code_memory_log(&log);
    assert!(entries.iter().any(|entry| {
        entry["event"] == "tool"
            && entry["name"] == "check_index_coverage"
            && entry["paths"] == serde_json::json!(["src/kernel.cu"])
    }));
    assert!(entries.iter().any(|entry| {
        entry["event"] == "tool"
            && entry["name"] == "get_file_outline"
            && entry["file_path"] == "src/kernel.cu"
    }));

    app.update(cx, |app, cx| app.open_document("src/model.py", cx));
    pump_visual_until(cx, &app, |app| {
        app.code_outline.source_path.as_deref() == Some("src/model.py")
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
        assert_eq!(names, vec!["Model", "forward"]);
        assert!(app
            .code_outline
            .visible_symbols
            .iter()
            .all(|symbol| symbol.name != "softmax_kernel"));
    });
    close_code_memory_app(cx, &app, &log);
}

#[gpui::test]
fn code_outline_empty_remote_falls_back_only_for_local_or_unsupported_files(
    cx: &mut TestAppContext,
) {
    let fixture = setup_project();
    fs::write(
        fixture.project.join("src/model.py"),
        "class Model:\n    def forward(self, x):\n        return x\n",
    )
    .unwrap();
    fs::write(
        fixture.project.join("src/kernel.cu"),
        "__global__ void softmax_kernel(float *x) {\n    x[0] = 0.0f;\n}\n",
    )
    .unwrap();
    fs::write(fixture.project.join("src/notes.txt"), "notes\n").unwrap();
    let (app, cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();

    app.update(cx, |app, cx| app.open_document("src/model.py", cx));
    pump_visual_until(cx, &app, |app| {
        app.code_outline.error.is_some() && !app.code_outline.loading
    });
    let (generation, request) = app.read_with(&*cx, |app, _| {
        (app.code_outline.generation, app.code_outline.request)
    });
    app.update(cx, |app, _| {
        assert!(app.apply_code_outline_result(
            generation,
            request,
            "src/model.py",
            Ok(Outline::default())
        ));
    });
    app.read_with(&*cx, |app, _| {
        assert!(app.code_outline.memory_report.is_none());
        assert_eq!(app.code_outline.provider(), OutlineProvider::Local);
        assert_eq!(app.code_outline.provider_text(), "本地解析");
        let names: Vec<_> = app
            .code_outline
            .visible_symbols
            .iter()
            .map(|symbol| symbol.name.as_str())
            .collect();
        assert_eq!(names, vec!["Model", "forward"]);
    });

    app.update(cx, |app, cx| app.open_document("src/kernel.cu", cx));
    pump_visual_until(cx, &app, |app| {
        app.code_outline.error.is_some() && !app.code_outline.loading
    });
    let (generation, request) = app.read_with(&*cx, |app, _| {
        (app.code_outline.generation, app.code_outline.request)
    });
    app.update(cx, |app, _| {
        assert!(app.apply_code_outline_result(
            generation,
            request,
            "src/kernel.cu",
            Ok(Outline::default())
        ));
    });
    app.read_with(&*cx, |app, _| {
        assert!(app.code_outline.memory_report.is_some());
        assert!(app.code_outline.visible_symbols.is_empty());
        assert_eq!(app.code_outline.provider(), OutlineProvider::Memory);
    });

    app.update(cx, |app, cx| app.open_document("src/notes.txt", cx));
    pump_visual_until(cx, &app, |app| {
        app.code_outline.error.is_some() && !app.code_outline.loading
    });
    let (generation, request) = app.read_with(&*cx, |app, _| {
        (app.code_outline.generation, app.code_outline.request)
    });
    app.update(cx, |app, _| {
        assert!(app.apply_code_outline_result(
            generation,
            request,
            "src/notes.txt",
            Ok(Outline::default())
        ));
        assert!(app.apply_code_outline_result(
            generation,
            request,
            "src/notes.txt",
            Err("codebase-memory-mcp 建立索引失败".to_string())
        ));
    });
    app.read_with(&*cx, |app, _| {
        assert!(app.code_outline.memory_report.is_none());
        assert_eq!(app.code_outline.provider(), OutlineProvider::Error);
        assert_eq!(
            app.code_outline.provider_text(),
            "本地解析 · codebase-memory-mcp 暂不可用"
        );
    });
    app.update(cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn code_outline_unsaved_edit_uses_local_symbols_and_save_refreshes_remote(cx: &mut TestAppContext) {
    let fixture = setup_project();
    fs::write(
        fixture.project.join("src/model.py"),
        "class Model:\n    def forward(self, x):\n        return x\n",
    )
    .unwrap();
    let Some((memory, log)) = code_memory_fixture(fixture._temp.path(), &[]) else {
        eprintln!("skipping GPUI code-memory draft outline test: node is required");
        return;
    };
    let (app, cx) = open_code_memory_window(cx, &fixture, memory);
    app.update(cx, |app, cx| app.open_document("src/model.py", cx));
    pump_visual_until(cx, &app, |app| {
        app.code_outline.memory_report.is_some() && !app.code_outline.loading
    });
    click(cx, "btn-sidebar-outline");
    click(cx, "btn-edit");
    clear_code_memory_log(&log);
    let insert_at = app.read_with(&*cx, |app, _| {
        app.editor.as_ref().expect("editor").len_utf16()
    });
    app.update_in(cx, |app, window, cx| {
        app.replace_editor_utf16(
            insert_at..insert_at,
            "\ndef draft_helper():\n    return 1\n",
            window,
            cx,
        );
    });
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| {
        assert!(app.editor.as_ref().unwrap().dirty());
        assert!(app.code_outline.dirty);
        assert!(app.code_outline.memory_report.is_none());
        assert_eq!(app.code_outline.provider(), OutlineProvider::Local);
        assert_eq!(app.code_outline.provider_text(), "本地解析");
        let names: Vec<_> = app
            .code_outline
            .visible_symbols
            .iter()
            .map(|symbol| symbol.name.as_str())
            .collect();
        assert_eq!(names, vec!["Model", "forward", "draft_helper"]);
    });
    assert!(cx.debug_bounds("outline-row-2").is_some());
    std::thread::sleep(Duration::from_millis(150));
    cx.run_until_parked();
    assert!(!read_code_memory_log(&log)
        .iter()
        .any(|entry| { entry["event"] == "tool" && entry["name"] == "get_file_outline" }));

    cx.simulate_keystrokes("ctrl-t");
    app.read_with(&*cx, |app, _| {
        assert!(app.search_open);
        assert_eq!(app.search_mode, SearchMode::Symbols);
        assert!(app.search_results.iter().any(|result| matches!(
            result,
            SearchResult::Symbol(hit) if hit.qualified_name == "draft_helper"
        )));
    });
    cx.simulate_keystrokes("escape");
    cx.simulate_keystrokes("ctrl-s");
    wait_code_memory_log(&log, |entries| {
        entries.iter().any(|entry| {
            entry["event"] == "tool"
                && entry["name"] == "get_file_outline"
                && entry["file_path"] == "src/model.py"
        })
    });
    pump_visual_until(cx, &app, |app| {
        app.code_outline.memory_report.is_some() && !app.code_outline.loading
    });
    app.read_with(&*cx, |app, _| {
        assert!(!app.editor.as_ref().unwrap().dirty());
        assert!(!app.code_outline.dirty);
        assert_eq!(app.code_outline.provider(), OutlineProvider::Memory);
        assert_eq!(
            app.code_outline.provider_text(),
            "结构来自 codebase-memory-mcp"
        );
        let names: Vec<_> = app
            .code_outline
            .visible_symbols
            .iter()
            .map(|symbol| symbol.name.as_str())
            .collect();
        assert_eq!(names, vec!["Model", "forward"]);
    });
    assert!(fs::read_to_string(fixture.project.join("src/model.py"))
        .unwrap()
        .contains("def draft_helper"));
    close_code_memory_app(cx, &app, &log);
}

#[gpui::test]
fn code_outline_rejects_stale_result_tickets_and_dirty_state(cx: &mut TestAppContext) {
    let fixture = setup_project();
    fs::write(
        fixture.project.join("src/model.py"),
        "class Model:\n    def forward(self, x):\n        return x\n",
    )
    .unwrap();
    let (app, cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    app.update(cx, |app, cx| app.open_document("src/model.py", cx));
    pump_visual_until(cx, &app, |app| {
        app.code_outline.error.is_some() && !app.code_outline.loading
    });
    let (generation, request) = app.read_with(&*cx, |app, _| {
        (app.code_outline.generation, app.code_outline.request)
    });
    let stale = Outline {
        symbols: vec![OutlineSymbol {
            name: "remote_only".to_string(),
            kind: "function".to_string(),
            line: 1,
            end_line: 1,
            depth: 0,
            parent: None,
        }],
        truncated: false,
    };
    app.update(cx, |app, _| {
        assert!(!app.apply_code_outline_result(
            generation.wrapping_sub(1),
            request,
            "src/model.py",
            Ok(stale.clone())
        ));
        assert!(!app.apply_code_outline_result(
            generation,
            request.wrapping_add(1),
            "src/model.py",
            Ok(stale.clone())
        ));
        assert!(!app.apply_code_outline_result(
            generation,
            request,
            "src/other.py",
            Ok(stale.clone())
        ));
        app.code_outline.dirty = true;
        assert!(!app.apply_code_outline_result(
            generation,
            request,
            "src/model.py",
            Ok(stale.clone())
        ));
        app.code_outline.dirty = false;
        app.code_outline.stale = true;
        assert!(!app.apply_code_outline_result(
            generation,
            request,
            "src/model.py",
            Ok(stale.clone())
        ));
        app.code_outline.stale = false;
        assert!(app.code_outline.memory_report.is_none());
        assert_eq!(app.code_outline.provider(), OutlineProvider::Unavailable);
        assert!(app.apply_code_outline_result(generation, request, "src/model.py", Ok(stale)));
    });
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.code_outline.provider(), OutlineProvider::Memory);
        assert!(app.code_outline.error.is_none());
        let names: Vec<_> = app
            .code_outline
            .visible_symbols
            .iter()
            .map(|symbol| symbol.name.as_str())
            .collect();
        assert_eq!(names, vec!["remote_only"]);
    });
    app.update(cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}
