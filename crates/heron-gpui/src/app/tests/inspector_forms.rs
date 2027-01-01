use super::*;

#[gpui::test]
fn algorithms_code_memory_missing_binary_falls_back_to_local_candidates(cx: &mut TestAppContext) {
    let fixture = setup_algorithm_project();
    fs::write(
        fixture.project.join("code/diffusion_fallback.py"),
        concat!(
            "\"\"\"Denoising diffusion fallback.\"\"\"\n\n",
            "def diffuse_local(sample: int) -> int:\n",
            "    \"\"\"Diffuse a sample locally.\"\"\"\n",
            "    return sample\n",
        ),
    )
    .unwrap();
    let missing = fixture._temp.path().join("missing-codebase-memory-mcp.exe");
    let memory = Arc::new(CodeMemory::with_launch(missing, Vec::new(), Vec::new()));
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let (app, cx) = cx.add_window_view(move |_, cx| {
        HeronApp::new_with_code_memory(Some(project), data, memory, cx)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    enter_algorithms_view(cx, &app);
    pump_visual_until(cx, &app, |app| {
        app.algorithm_ui.code_memory_status.is_some()
    });
    click(cx, "algorithm-candidates-find");
    pump_visual_until(cx, &app, |app| {
        app.algorithm_ui.candidates.completed && !app.algorithm_ui.candidates.loading
    });
    app.read_with(&*cx, |app, _| {
        let status = app.algorithm_ui.code_memory_status.as_ref().unwrap();
        assert!(!status.available);
        let lookup = &app.algorithm_ui.candidates;
        assert_eq!(lookup.memory_hits, 0);
        assert!(lookup.local_hits >= 1);
        assert!(lookup
            .provider_error
            .as_deref()
            .is_some_and(|error| error.contains("未找到 codebase-memory-mcp")));
        assert!(lookup
            .candidates
            .iter()
            .all(|item| item.source == CandidateSource::Local));
        assert_eq!(
            lookup.candidates[0].candidate.path,
            "code/diffusion_fallback.py"
        );
        assert_eq!(lookup.candidates[0].candidate.start, 3);
        assert!(lookup.candidates[0].candidate.reason.contains("diffuse"));
    });
    assert!(cx.debug_bounds("algorithm-candidates-error").is_some());
    click(cx, "algorithm-candidate-0");
    app.read_with(&*cx, |app, _| {
        let document = app
            .document
            .as_ref()
            .expect("fallback candidate should open");
        assert_eq!(app.center_view, CenterView::Document);
        assert_eq!(document.path, "code/diffusion_fallback.py");
        assert_eq!(document.line, 3);
        assert!(document.error.is_none());
    });
    close_project_session(cx, &app);
}

#[gpui::test]
fn algorithms_code_memory_rejects_stale_results_after_selection_change(cx: &mut TestAppContext) {
    let Some(node) = code_memory_node() else {
        eprintln!("skipping GPUI code-memory stale test: node is required");
        return;
    };
    let fixture = setup_algorithm_project();
    fs::write(
        fixture.project.join("code/related.py"),
        "\"\"\"Related kernel.\"\"\"\n\ndef run():\n    return 1\n",
    )
    .unwrap();
    let script = write_gpui_code_memory_server(fixture._temp.path());
    let log = fixture._temp.path().join("gpui-code-memory.ndjson");
    let memory = Arc::new(CodeMemory::with_launch(
        node,
        vec![script.display().to_string()],
        vec![
            ("HERON_GPUI_MCP_LOG".to_string(), log.display().to_string()),
            ("HERON_GPUI_MCP_DELAY_MS".to_string(), "0".to_string()),
        ],
    ));
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let (app, cx) = cx.add_window_view(move |_, cx| {
        HeronApp::new_with_code_memory(Some(project), data, memory, cx)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    enter_algorithms_view(cx, &app);
    pump_visual_until(cx, &app, |app| {
        app.algorithm_ui.code_memory_status.is_some()
    });
    app.update(cx, |app, cx| app.lookup_algorithm_candidates(cx));
    let (generation, request) = app.read_with(&*cx, |app, _| {
        assert!(app.algorithm_ui.candidates.loading);
        assert_eq!(
            app.algorithm_ui.candidates.module_id.as_deref(),
            Some("code/ddpm.py")
        );
        (app.algorithm_generation, app.algorithm_ui.candidate_request)
    });
    app.update(cx, |app, cx| {
        app.select_algorithm_module("code/partial.py", cx);
    });
    app.update(cx, |app, _| {
        let stale = CandidateLookupResult {
            candidates: Vec::new(),
            provider_error: Some("stale".to_string()),
            memory_hits: 0,
            local_hits: 0,
        };
        assert!(!app.apply_algorithm_candidates_result(
            generation.wrapping_sub(1),
            request,
            "code/ddpm.py",
            stale,
        ));
        let stale = CandidateLookupResult {
            candidates: Vec::new(),
            provider_error: Some("stale".to_string()),
            memory_hits: 0,
            local_hits: 0,
        };
        assert!(!app.apply_algorithm_candidates_result(
            generation,
            request,
            "code/ddpm.py",
            stale,
        ));
        assert!(app.algorithm_ui.candidates.provider_error.is_none());
    });
    cx.run_until_parked();
    wait_code_memory_log(&log, |entries| {
        entries
            .iter()
            .any(|entry| entry["event"] == "tool" && entry["name"] == "search_graph")
    });
    for _ in 0..20 {
        std::thread::sleep(Duration::from_millis(25));
        cx.run_until_parked();
    }
    app.read_with(&*cx, |app, _| {
        assert_eq!(
            app.algorithm_ui.selected_id.as_deref(),
            Some("code/partial.py")
        );
        assert!(app.algorithm_ui.candidates.module_id.is_none());
        assert!(app.algorithm_ui.candidates.candidates.is_empty());
    });

    clear_code_memory_log(&log);
    app.update(cx, |app, _| app.reset_algorithms_for_project());
    let stopped = wait_code_memory_log(&log, |entries| {
        entries.iter().any(|entry| entry["event"] == "exit")
    });
    assert!(!stopped.iter().any(|entry| entry["event"] == "start"));
    close_project_session(cx, &app);
}

#[gpui::test]
fn inspector_multiline_existing_note_opens_without_rewriting(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let mut file = legacy_contract_file();
    file.links[0].note = "第一行\n第二行".to_string();
    let yaml = links_yaml(&file).unwrap();
    fs::write(fixture.project.join(LINKS_PATH), &yaml).unwrap();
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
        let Some(InspectorEdit::Link { note, .. }) = app.inspector_edit.as_ref() else {
            panic!("link editor should open for multiline note");
        };
        assert_eq!(note, "第一行\n第二行");
    });
    click(cx, "link-edit-cancel");
    app.read_with(&*cx, |app, _| {
        let link = &app.session.as_ref().unwrap().registry().file.links[0];
        assert_eq!(link.note, "第一行\n第二行");
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before
        );
    });
    assert_eq!(
        fs::read(fixture.project.join(LINKS_PATH)).unwrap(),
        yaml.as_bytes()
    );
    app.update(&mut *cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn inspector_dirty_edit_blocks_navigation_and_preserves_draft(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let mut file = legacy_contract_file();
    let mut extra_region = file.regions[0].clone();
    extra_region.id = "reg_other".to_string();
    extra_region.label = "其他区域".to_string();
    file.regions.push(extra_region);
    let mut extra_link = file.links[0].clone();
    extra_link.id = "lnk_other".to_string();
    extra_link.note = "另一条批注".to_string();
    extra_link.role = Role::Assumes;
    file.links.push(extra_link);
    fs::write(fixture.project.join(LINKS_PATH), links_yaml(&file).unwrap()).unwrap();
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
    cx.simulate_input("未保存草稿");
    click(cx, "link-role-3");
    assert_link_draft(&app, cx, "未保存草稿", Role::Caveat);

    click(cx, "link-edit-lnk_noise");
    assert_link_draft(&app, cx, "未保存草稿", Role::Caveat);

    click(cx, "link-note-input");
    for shortcut in ["ctrl-p", "ctrl-k", "ctrl-t"] {
        cx.simulate_keystrokes(shortcut);
        cx.run_until_parked();
        app.read_with(&*cx, |app, _| {
            assert!(!app.search_open);
            assert!(!app.search_loading);
        });
        assert_dirty_link_draft(&app, cx, "未保存草稿", Role::Caveat);
    }

    app.update_in(cx, |app, _, _| {
        assert!(!app.open_search(SearchMode::QuickOpen));
    });
    assert_dirty_link_draft(&app, cx, "未保存草稿", Role::Caveat);

    for selector in ["btn-quick-open", "btn-search"] {
        click(cx, selector);
        app.read_with(&*cx, |app, _| assert!(!app.search_open));
        assert_dirty_link_draft(&app, cx, "未保存草稿", Role::Caveat);
    }

    for selector in ["btn-undo", "btn-redo", "btn-import", "btn-reload"] {
        click(cx, selector);
        app.read_with(&*cx, |app, _| {
            assert_eq!(
                app.session.as_ref().unwrap().state().registry_revision,
                revision_before
            );
        });
        assert_eq!(
            fs::read(fixture.project.join(LINKS_PATH)).unwrap(),
            yaml_before
        );
        assert_dirty_link_draft(&app, cx, "未保存草稿", Role::Caveat);
    }

    for selector in [
        "region-reg_other",
        "link-lnk_other",
        "link-edit-lnk_other",
        "region-edit",
        "region-delete",
        "region-duplicate",
        "link-disconnect-lnk_noise",
    ] {
        click(cx, selector);
        app.read_with(&*cx, |app, _| {
            assert_eq!(app.selected_region.as_deref(), Some("reg_noise"));
            assert_eq!(app.selected_link.as_deref(), Some("lnk_noise"));
            assert_eq!(
                app.session.as_ref().unwrap().registry().file.regions.len(),
                2
            );
            assert_eq!(app.session.as_ref().unwrap().registry().file.links.len(), 2);
            assert_eq!(
                app.session.as_ref().unwrap().state().registry_revision,
                revision_before
            );
        });
        assert_dirty_link_draft(&app, cx, "未保存草稿", Role::Caveat);
    }

    click(cx, "btn-edit");
    app.read_with(&*cx, |app, _| assert!(!app.editing));
    assert_dirty_link_draft(&app, cx, "未保存草稿", Role::Caveat);

    app.update(cx, |app, cx| app.open_document("src/train.py", cx));
    app.read_with(&*cx, |app, _| {
        assert_eq!(
            app.document.as_ref().map(|document| document.path.as_str()),
            Some("theory/ddpm.md")
        );
    });
    assert_dirty_link_draft(&app, cx, "未保存草稿", Role::Caveat);
    assert_eq!(
        fs::read(fixture.project.join(LINKS_PATH)).unwrap(),
        yaml_before
    );

    click(cx, "link-edit-cancel");
    app.read_with(&*cx, |app, _| {
        assert!(app.inspector_edit.is_none());
        assert!(app.status.message.contains("已取消编辑"));
        let link = app
            .session
            .as_ref()
            .unwrap()
            .registry()
            .file
            .links
            .iter()
            .find(|link| link.id == "lnk_noise")
            .unwrap();
        assert!(link.note.is_empty());
        assert_eq!(link.role, Role::Implements);
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before
        );
    });

    click(cx, "btn-quick-open");
    app.read_with(&*cx, |app, _| {
        assert!(app.search_open);
        assert_eq!(app.search_mode, SearchMode::QuickOpen);
    });
    app.update(cx, |app, cx| app.close_search(None, cx));
    app.update(cx, |app, cx| app.open_document("src/train.py", cx));
    app.read_with(&*cx, |app, _| {
        assert_eq!(
            app.document.as_ref().map(|document| document.path.as_str()),
            Some("src/train.py")
        );
    });
    assert_eq!(
        fs::read(fixture.project.join(LINKS_PATH)).unwrap(),
        yaml_before
    );
    app.update(&mut *cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn inspector_reopening_same_record_keeps_draft_and_saves(cx: &mut TestAppContext) {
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
    cx.simulate_input("第一版草稿");
    click(cx, "link-role-2");
    click(cx, "link-note-input");
    click(cx, "link-edit-lnk_noise");
    app.read_with(&*cx, |app, _| {
        let Some(InspectorEdit::Link {
            note,
            role,
            original_note,
            original_role,
            ..
        }) = app.inspector_edit.as_ref()
        else {
            panic!("link editor should remain open");
        };
        assert_eq!(note, "第一版草稿");
        assert_eq!(*role, Role::Validates);
        assert!(original_note.is_empty());
        assert_eq!(*original_role, Role::Implements);
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before
        );
    });

    click(cx, "link-edit-save");
    app.read_with(&*cx, |app, _| {
        let link = &app.session.as_ref().unwrap().registry().file.links[0];
        assert_eq!(link.note, "第一版草稿");
        assert_eq!(link.role, Role::Validates);
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before + 1
        );
        assert!(app.inspector_edit.is_none());
        assert!(app.status.message.contains("已更新关联批注"));
    });

    click(cx, "btn-quick-open");
    app.read_with(&*cx, |app, _| assert!(app.search_open));
    app.update(cx, |app, cx| app.close_search(None, cx));

    click(cx, "region-edit");
    cx.simulate_keystrokes("ctrl-a");
    cx.simulate_input("草稿区域");
    click(cx, "region-edit-summary");
    cx.simulate_input("草稿摘要");
    click(cx, "region-kind-2");
    click(cx, "region-color-2");
    app.update_in(cx, |app, window, cx| {
        app.start_region_edit("reg_noise".to_string(), window, cx);
    });
    app.read_with(&*cx, |app, _| {
        let Some(InspectorEdit::Region {
            label,
            summary,
            kind,
            color,
            original_label,
            original_summary,
            original_kind,
            original_color,
            error,
            ..
        }) = app.inspector_edit.as_ref()
        else {
            panic!("region editor should remain open");
        };
        assert_eq!(label, "草稿区域");
        assert_eq!(summary, "草稿摘要");
        assert_eq!(*kind, RegionKind::Derivation);
        assert_eq!(*color, Some(2));
        assert_eq!(original_label, "预测噪声");
        assert!(original_summary.is_empty());
        assert_eq!(*original_kind, RegionKind::Objective);
        assert_eq!(*original_color, Some(0));
        assert!(error.is_none());
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before + 1
        );
    });

    click(cx, "region-edit-save");
    app.read_with(&*cx, |app, _| {
        let region = &app.session.as_ref().unwrap().registry().file.regions[0];
        assert_eq!(region.label, "草稿区域");
        assert_eq!(region.summary, "草稿摘要");
        assert_eq!(region.kind, RegionKind::Derivation);
        assert_eq!(region.color, Some(2));
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before + 2
        );
        assert!(app.inspector_edit.is_none());
        assert!(app.status.message.contains("已更新区域"));
    });
    assert_eq!(
        fs::read(fixture.project.join(LINKS_PATH)).unwrap(),
        yaml_before
    );
    app.update(&mut *cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}
