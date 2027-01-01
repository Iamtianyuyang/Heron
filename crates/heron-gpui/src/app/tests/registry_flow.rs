use super::*;

#[gpui::test]
fn yaml_import_confirmation_expires_when_the_registry_changes(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let (app, view) = open_project_window(cx, &fixture);
    click(view, "btn-import");
    let local = app.update_in(view, |app, _, _| {
        let session = app.session.as_mut().unwrap();
        let mut region = session.registry().file.regions[0].clone();
        region.label = "刚刚保存的本地修改".into();
        session.upsert_region(region).unwrap();
        (
            session.state().registry_revision,
            session.registry().file.clone(),
        )
    });
    click(view, "btn-confirm-import");
    app.read_with(&*view, |app, _| {
        let session = app.session.as_ref().unwrap();
        assert!(app.status.message.contains("已取消导入"));
        assert_eq!(session.state().registry_revision, local.0);
        assert_eq!(session.registry().file, local.1);
    });
}

#[gpui::test]
fn external_yaml_conflict_is_visible_then_import_allows_export(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let app = cx.new(|cx| HeronApp::new(Some(fixture.project.clone()), fixture.data.clone(), cx));
    let mut external = legacy_contract_file();
    external.regions[0].label = "外部程序修改".to_string();
    let external_yaml = links_yaml(&external).unwrap();
    fs::write(fixture.project.join(LINKS_PATH), &external_yaml).unwrap();

    app.update(cx, |app, cx| app.export_action(cx));
    app.read_with(cx, |app, _| {
        assert!(app.status.tone == Tone::Error);
        assert!(app.status.message.contains("changed outside Heron"));
    });
    assert_eq!(
        fs::read_to_string(fixture.project.join(LINKS_PATH)).unwrap(),
        external_yaml
    );

    app.update(cx, |app, cx| app.import_action(cx));
    app.read_with(cx, |app, _| {
        assert!(app.status.tone == Tone::Success);
        assert!(app.status.message.contains("已从 theory/links.yaml 导入"));
        assert_eq!(
            app.session.as_ref().unwrap().registry().file.regions[0].label,
            "外部程序修改"
        );
    });

    app.update(cx, |app, cx| app.export_action(cx));
    app.read_with(cx, |app, _| {
        assert!(app.status.tone == Tone::Success);
        assert!(app.status.message.contains("已导出 theory/links.yaml"));
    });
    assert!(fs::read_to_string(fixture.project.join(LINKS_PATH))
        .unwrap()
        .contains("外部程序修改"));

    app.update(cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn visual_click_flow_and_both_window_sizes(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let (app, cx) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    assert_layout(cx, 1440., 900.);

    click(cx, "link-lnk_noise");
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.selected_link.as_deref(), Some("lnk_noise"));
    });

    click(cx, "link-disconnect-lnk_noise");
    app.read_with(&*cx, |app, _| {
        assert!(app
            .session
            .as_ref()
            .unwrap()
            .registry()
            .file
            .links
            .is_empty());
        assert_eq!(app.selected_link, None);
    });

    click(cx, "btn-undo");
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.session.as_ref().unwrap().registry().file.links.len(), 1);
    });

    click(cx, "region-delete");
    app.read_with(&*cx, |app, _| {
        assert!(app
            .session
            .as_ref()
            .unwrap()
            .registry()
            .file
            .regions
            .is_empty());
    });

    click(cx, "btn-undo");
    app.read_with(&*cx, |app, _| {
        assert_eq!(
            app.session.as_ref().unwrap().registry().file.regions.len(),
            1
        );
    });

    click(cx, "region-reg_noise");
    cx.simulate_resize(size(px(960.), px(640.)));
    cx.run_until_parked();
    assert_layout(cx, 960., 640.);
    click(cx, "region-edit");
    let root = cx.debug_bounds("heron-root").expect("root bounds");
    for selector in [
        "region-edit-label",
        "region-edit-summary",
        "region-edit-save",
        "region-edit-cancel",
    ] {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("missing bounds for {selector} at 960x640"));
        assert!(bounds.size.width > px(0.), "{selector} has zero width");
        assert!(bounds.size.height > px(0.), "{selector} has zero height");
        assert!(bounds.origin.y >= root.origin.y, "{selector} escapes top");
        assert!(
            bounds.bottom() <= root.bottom(),
            "{selector} escapes bottom"
        );
    }
    click(cx, "region-edit-cancel");

    app.update(&mut *cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
    assert!(!fixture.project.join(".heron.lock").exists());
}

#[gpui::test]
fn reading_position_and_selection_resume_across_restart_without_registry_writes(
    cx: &mut TestAppContext,
) {
    let fixture = setup_project();
    let yaml_before = fs::read(fixture.project.join(LINKS_PATH)).unwrap();
    let revision_before = {
        let app =
            cx.new(|cx| HeronApp::new(Some(fixture.project.clone()), fixture.data.clone(), cx));
        app.update(cx, |app, cx| {
            app.go_to_document_line(3, cx);
            app.select_link("lnk_noise", cx);
        });
        let revision = app.read_with(cx, |app, _| {
            let document = app.document.as_ref().unwrap();
            assert_eq!(document.path, "theory/ddpm.md");
            assert_eq!(document.line, 3);
            assert_eq!(app.selected_region.as_deref(), Some("reg_noise"));
            assert_eq!(app.selected_link.as_deref(), Some("lnk_noise"));
            app.session.as_ref().unwrap().state().registry_revision
        });
        app.update(cx, |app, _| {
            app.session.take().unwrap().close().unwrap();
        });
        revision
    };

    let reopened =
        cx.new(|cx| HeronApp::new(Some(fixture.project.clone()), fixture.data.clone(), cx));
    reopened.read_with(cx, |app, _| {
        let document = app.document.as_ref().unwrap();
        assert_eq!(document.path, "theory/ddpm.md");
        assert_eq!(document.line, 3);
        assert_eq!(app.selected_region.as_deref(), Some("reg_noise"));
        assert_eq!(app.selected_link.as_deref(), Some("lnk_noise"));
        assert_eq!(app.highlight, Some((3, 3)));
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before
        );
    });
    assert_eq!(
        fs::read(fixture.project.join(LINKS_PATH)).unwrap(),
        yaml_before
    );
    reopened.update(cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn quick_open_content_search_and_stale_results(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let app = cx.new(|cx| HeronApp::new(Some(fixture.project.clone()), fixture.data.clone(), cx));
    app.update(cx, |app, cx| {
        app.open_search(SearchMode::QuickOpen);
        app.set_search_query("train".to_string(), cx);
    });
    pump_until(cx, &app, |app| {
        app.search_open && !app.search_loading && !app.search_results.is_empty()
    });
    app.update(cx, |app, cx| app.activate_search_selected(None, cx));
    app.read_with(cx, |app, _| {
        assert!(!app.search_open);
        assert_eq!(
            app.document.as_ref().map(|document| document.path.as_str()),
            Some("src/train.py")
        );
    });

    app.update(cx, |app, cx| {
        app.open_search(SearchMode::Content);
        app.set_search_query("predict".to_string(), cx);
        app.set_search_query("predict noise".to_string(), cx);
    });
    pump_until(cx, &app, |app| {
        app.search_open && !app.search_loading && !app.search_results.is_empty()
    });
    let content_index = app.read_with(cx, |app, _| {
        assert!(app.search_results.iter().all(|result| match result {
            SearchResult::Content(hit) => {
                hit.path == "theory/ddpm.md" && hit.line == 3 && hit.text.contains("predict noise")
            }
            _ => false,
        }));
        app.search_results
            .iter()
            .position(|result| matches!(result, SearchResult::Content(_)))
            .expect("content result missing")
    });
    app.update(cx, |app, cx| {
        app.search_selected = content_index;
        app.activate_search_selected(None, cx);
    });
    app.read_with(cx, |app, _| {
        assert!(!app.search_open);
        let document = app.document.as_ref().unwrap();
        assert_eq!(document.path, "theory/ddpm.md");
        assert_eq!(document.line, 3);
        assert_eq!(app.session.as_ref().unwrap().state().registry_revision, 1);
    });
    app.update(cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn symbol_search_ctrl_t_only_searches_current_file(cx: &mut TestAppContext) {
    let fixture = setup_project();
    fs::write(
        fixture.project.join("src/model.py"),
        "class Model:\n    def forward(self, x):\n        return x\n",
    )
    .unwrap();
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
    let model_before = fs::read(fixture.project.join("src/model.py")).unwrap();
    let kernel_before = fs::read(fixture.project.join("src/kernel.cu")).unwrap();
    let links_before = fs::read(fixture.project.join(LINKS_PATH)).unwrap();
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
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.code_outline.provider(), OutlineProvider::Unavailable);
        assert_eq!(
            app.code_outline.provider_text(),
            "本地解析 · 未找到 codebase-memory-mcp"
        );
        let report = app
            .code_outline
            .effective_report()
            .expect("local outline for Python");
        let symbols: Vec<_> = report
            .symbols
            .iter()
            .map(|symbol| (symbol.name.as_str(), symbol.line, symbol.depth))
            .collect();
        assert_eq!(symbols, vec![("Model", 1, 0), ("forward", 2, 1)]);
    });
    click(cx, "btn-sidebar-outline");
    assert!(cx.debug_bounds("outline-panel").is_some());
    assert!(cx.debug_bounds("outline-row-0").is_some());
    assert!(cx.debug_bounds("outline-row-1").is_some());

    cx.simulate_keystrokes("ctrl-t");
    app.read_with(&*cx, |app, _| {
        assert!(app.search_open);
        assert_eq!(app.search_mode, SearchMode::Symbols);
        assert_eq!(app.search_results.len(), 2);
        assert!(app.search_results.iter().all(|result| matches!(
            result,
            SearchResult::Symbol(hit) if hit.path == "src/model.py"
        )));
    });
    for selector in [
        "search-mode-open",
        "search-mode-content",
        "search-mode-symbols",
    ] {
        assert!(
            cx.debug_bounds(selector).is_some(),
            "missing search mode {selector}"
        );
    }

    app.update(cx, |app, cx| {
        app.set_search_query("forward".to_string(), cx);
    });
    pump_visual_until(cx, &app, |app| {
        !app.search_loading
            && app.search_results.len() == 1
            && app.search_results.iter().any(|result| {
                matches!(
                    result,
                    SearchResult::Symbol(hit)
                        if hit.qualified_name == "Model.forward"
                            && hit.path == "src/model.py"
                            && hit.line == 2
                            && hit.language == "Python"
                )
            })
    });
    click(cx, "search-result-0");
    app.read_with(&*cx, |app, _| {
        assert!(!app.search_open);
        let document = app.document.as_ref().unwrap();
        assert_eq!(document.path, "src/model.py");
        assert_eq!(document.line, 2);
        assert_eq!(app.session.as_ref().unwrap().state().registry_revision, 1);
        assert_eq!(
            app.code_outline.active_symbol_id(2),
            Some("2:method:forward")
        );
    });

    app.update(cx, |app, cx| app.open_document("src/kernel.cu", cx));
    pump_visual_until(cx, &app, |app| {
        app.code_outline.error.is_some() && !app.code_outline.loading
    });
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.code_outline.provider(), OutlineProvider::Unavailable);
        assert_eq!(
            app.code_outline.provider_text(),
            "本地解析 · 未找到 codebase-memory-mcp"
        );
        assert!(app
            .code_outline
            .effective_report()
            .is_some_and(|report| report.symbols.is_empty()));
        assert_eq!(
            app.code_outline
                .local_report
                .as_ref()
                .map(|report| report.language),
            Some(CodeSymbolLanguage::Plain)
        );
        assert_eq!(
            app.document.as_ref().map(|document| document.path.as_str()),
            Some("src/kernel.cu")
        );
    });
    assert!(cx.debug_bounds("outline-empty").is_some());
    cx.simulate_keystrokes("ctrl-t");
    app.read_with(&*cx, |app, _| {
        assert!(app.search_open);
        assert_eq!(app.search_mode, SearchMode::Symbols);
        assert!(app.search_results.is_empty());
        assert!(app.search_error.is_none());
    });
    assert!(cx.debug_bounds("search-empty").is_some());
    cx.simulate_keystrokes("escape");

    assert_eq!(
        fs::read(fixture.project.join("src/model.py")).unwrap(),
        model_before
    );
    assert_eq!(
        fs::read(fixture.project.join("src/kernel.cu")).unwrap(),
        kernel_before
    );
    assert_eq!(
        fs::read(fixture.project.join(LINKS_PATH)).unwrap(),
        links_before
    );
    app.update(cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}
