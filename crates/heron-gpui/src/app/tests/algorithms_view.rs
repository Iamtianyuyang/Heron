use super::*;

#[gpui::test]
fn inspector_duplicates_historical_region_as_other_without_retyping_original(
    cx: &mut TestAppContext,
) {
    let fixture = setup_project();
    let mut file = legacy_contract_file();
    file.regions[0].kind = RegionKind::Experiment;
    let original = file.regions[0].clone();
    let path = fixture.project.join(LINKS_PATH);
    let yaml = links_yaml(&file).unwrap();
    fs::write(&path, &yaml).unwrap();
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1440.), px(900.)));
    view.run_until_parked();
    click(view, "region-duplicate");
    app.read_with(&*view, |app, _| {
        let regions = &app.session.as_ref().unwrap().registry().file.regions;
        assert_eq!(regions.len(), 2, "{}", app.status.message);
        let old = regions.iter().find(|r| r.id == original.id).unwrap();
        let copy = regions.iter().find(|r| r.id != original.id).unwrap();
        assert_eq!(old.kind, RegionKind::Experiment);
        assert_eq!(copy.kind, RegionKind::Other);
        assert_eq!(copy.theory, original.theory);
        assert_eq!(copy.summary, original.summary);
    });
    assert_eq!(fs::read_to_string(path).unwrap(), yaml);
    app.update(view, |app, _| app.session.take().unwrap().close().unwrap());
}

#[gpui::test]
fn inspector_duplicate_region_creates_new_record_without_yaml_write(cx: &mut TestAppContext) {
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

    click(cx, "region-duplicate");
    let new_id = app.read_with(&*cx, |app, _| {
        let regions = &app.session.as_ref().unwrap().registry().file.regions;
        assert_eq!(regions.len(), 2);
        let original = regions
            .iter()
            .find(|region| region.id == "reg_noise")
            .unwrap();
        let copy = regions
            .iter()
            .find(|region| region.id != "reg_noise")
            .unwrap();
        assert_eq!(copy.label, "预测噪声（副本）");
        assert_eq!(copy.summary, original.summary);
        assert_eq!(copy.theory, original.theory);
        assert_eq!(copy.color, Some(1));
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before + 1
        );
        assert_eq!(app.selected_region.as_deref(), Some(copy.id.as_str()));
        assert!(app.status.message.contains("已新增区域"));
        copy.id.clone()
    });
    assert_ne!(new_id, "reg_noise");
    assert_eq!(
        fs::read(fixture.project.join(LINKS_PATH)).unwrap(),
        yaml_before
    );

    click(cx, "btn-undo");
    app.read_with(&*cx, |app, _| {
        assert_eq!(
            app.session.as_ref().unwrap().registry().file.regions.len(),
            1
        );
        assert_eq!(app.selected_region, None);
    });
    click(cx, "btn-redo");
    app.read_with(&*cx, |app, _| {
        assert_eq!(
            app.session.as_ref().unwrap().registry().file.regions.len(),
            2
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
fn algorithms_reveal_unregistered_files_and_visit_filtered_modules_by_keyboard(
    cx: &mut TestAppContext,
) {
    let fixture = setup_algorithm_project();
    for n in 0..27 {
        let folder = fixture.project.join(format!("code/group{n:02}"));
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("shared.py"), "def compute():\n    return 1\n").unwrap();
    }
    let (app, view) = open_algorithm_window(cx, &fixture);
    view.simulate_resize(size(px(960.), px(640.)));
    enter_algorithms_view(view, &app);
    click(view, "algorithm-unregistered-toggle");
    let list = view.debug_bounds("algorithm-module-list").unwrap();
    let first = view.debug_bounds("algorithm-unregistered-0").unwrap();
    assert!(
        first.is_contained_within(&list),
        "hidden expanded files {first:?}, {list:?}"
    );
    click(view, "algorithm-unregistered-toggle");
    let top = view.debug_bounds("algorithm-module-0").unwrap();
    assert!(top.is_contained_within(&list));
    click(view, "algorithm-search-input");
    view.simulate_input("shared");
    view.run_until_parked();
    view.simulate_keystrokes("enter");
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert_eq!(
            app.algorithm_ui.selected_id.as_deref(),
            Some("code/group00/shared.py")
        );
    });
    view.simulate_keystrokes("end");
    view.run_until_parked();
    let last = view.debug_bounds("algorithm-module-26").unwrap();
    assert!(
        // The last visible row may share the viewport's exclusive lower edge.
        last.intersect(&list) == last,
        "selected {:?}: last {last:?}, list {list:?}",
        app.read_with(&*view, |app, _| app.algorithm_ui.selected_id.clone())
    );
    app.read_with(&*view, |app, _| {
        assert_eq!(
            app.algorithm_ui.selected_id.as_deref(),
            Some("code/group26/shared.py")
        )
    });
    view.simulate_keystrokes("up");
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert_eq!(
            app.algorithm_ui.selected_id.as_deref(),
            Some("code/group25/shared.py")
        )
    });
    view.simulate_keystrokes("home down");
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert_eq!(
            app.algorithm_ui.selected_id.as_deref(),
            Some("code/group01/shared.py")
        )
    });
    close_project_session(view, &app);
}

#[gpui::test]
fn algorithms_lazy_load_filter_search_select_and_compact_layout(cx: &mut TestAppContext) {
    let fixture = setup_algorithm_project();
    let (app, cx) = open_algorithm_window(cx, &fixture);
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.center_view, CenterView::Document);
        assert!(!app.algorithm_ui.requested);
        assert!(app.algorithm_ui.index.is_none());
    });

    enter_algorithms_view(cx, &app);
    app.read_with(&*cx, |app, _| {
        let index = app.algorithm_ui.index.as_ref().unwrap();
        assert_eq!(index.counts.modules, 3);
        assert_eq!(index.counts.linked, 1);
        assert_eq!(index.counts.partial, 1);
        assert_eq!(index.counts.pending, 1);
        assert_eq!(index.unregistered_total, 2);
        assert_eq!(
            app.algorithm_ui.selected_id.as_deref(),
            Some("code/ddpm.py")
        );
    });
    assert!(cx.debug_bounds("algorithm-module-2").is_some());
    for width in [1152., 960., 1280., 1440.] {
        cx.simulate_resize(size(px(width), px(900.)));
        cx.run_until_parked();
        assert_algorithm_bounds(cx, width, 900.);
        let modules = cx.debug_bounds("algorithm-module-list").unwrap();
        let main = cx.debug_bounds("algorithm-detail").unwrap();
        let evidence = cx.debug_bounds("algorithm-inspector");
        assert!(modules.right() <= main.left());
        assert_eq!(evidence.is_some(), width >= 1280.);
        let sources = cx.debug_bounds("algorithm-candidates-find").unwrap();
        assert!(sources.is_contained_within(&evidence.unwrap_or(main)));
        if let Some(details) = evidence {
            assert_eq!(main.right(), details.left());
            assert_eq!(main.top(), details.top());
            assert_eq!(main.bottom(), details.bottom());
        }
    }
    click(cx, "algorithm-filter-linked");
    assert!(cx.debug_bounds("algorithm-module-0").is_some());
    assert!(cx.debug_bounds("algorithm-module-1").is_none());
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.algorithm_ui.filter, AlgorithmStatusFilter::Linked);
        assert_eq!(
            app.algorithm_ui.selected_id.as_deref(),
            Some("code/ddpm.py")
        );
    });

    click(cx, "algorithm-filter-attention");
    assert!(cx.debug_bounds("algorithm-module-1").is_some());
    assert!(cx.debug_bounds("algorithm-module-2").is_none());
    assert!(cx.debug_bounds("algorithm-detail-placeholder").is_some());
    click(cx, "algorithm-module-0");
    app.read_with(&*cx, |app, _| {
        assert_eq!(
            app.algorithm_ui.selected_id.as_deref(),
            Some("code/partial.py")
        );
    });

    click(cx, "algorithm-search-input");
    cx.simulate_input("no-such-module");
    cx.run_until_parked();
    assert!(cx.debug_bounds("algorithm-filter-empty").is_some());
    assert!(cx.debug_bounds("algorithm-reset-filters").is_some());
    click(cx, "algorithm-reset-filters");
    app.read_with(&*cx, |app, _| {
        assert!(app.algorithm_ui.query.is_empty());
        assert_eq!(app.algorithm_ui.filter, AlgorithmStatusFilter::All);
        assert_eq!(
            app.algorithm_ui.selected_id.as_deref(),
            Some("code/partial.py")
        );
    });
    assert!(cx.debug_bounds("algorithm-module-2").is_some());

    click(cx, "algorithm-module-0");
    click(cx, "algorithm-unregistered-toggle");
    assert!(cx.debug_bounds("algorithm-unregistered-0").is_some());
    assert!(cx.debug_bounds("algorithm-unregistered-1").is_some());
    app.read_with(&*cx, |app, _| {
        assert_eq!(
            app.algorithm_ui.selected_id.as_deref(),
            Some("code/ddpm.py")
        );
        assert!(app.algorithm_ui.unregistered_open);
    });

    assert_algorithm_bounds(cx, 1440., 900.);
    cx.simulate_resize(size(px(960.), px(640.)));
    cx.run_until_parked();
    assert_algorithm_bounds(cx, 960., 640.);
    close_project_session(cx, &app);
}

#[gpui::test]
fn algorithms_open_source_theory_and_validation_locations(cx: &mut TestAppContext) {
    let fixture = setup_algorithm_project();
    let (app, cx) = open_algorithm_window(cx, &fixture);
    enter_algorithms_view(cx, &app);
    let initial_request = app.read_with(&*cx, |app, _| app.algorithm_ui.request);

    click(cx, "algorithm-interface-line-0");
    app.read_with(&*cx, |app, _| {
        let document = app.document.as_ref().unwrap();
        assert_eq!(app.center_view, CenterView::Document);
        assert_eq!(document.path, "code/ddpm.py");
        assert_eq!(document.line, 3);
    });

    click_inside(cx, "btn-view-algorithms", "shell-top-bar");
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.algorithm_ui.request, initial_request);
    });
    click(cx, "algorithm-interface-0-theory-0");
    app.read_with(&*cx, |app, _| {
        let document = app.document.as_ref().unwrap();
        assert_eq!(app.center_view, CenterView::Document);
        assert_eq!(document.path, "theory/algorithm.md");
        assert!(document.error.is_none());
    });

    click(cx, "btn-view-algorithms");
    click(cx, "algorithm-interface-0-validation-0");
    app.read_with(&*cx, |app, _| {
        let document = app.document.as_ref().unwrap();
        assert_eq!(app.center_view, CenterView::Document);
        assert_eq!(document.path, "code/tests/test_ddpm.py");
        assert_eq!(document.line, 3);
    });
    close_project_session(cx, &app);
}

#[gpui::test]
fn algorithms_reload_rejects_stale_results_and_recovers_from_errors(cx: &mut TestAppContext) {
    let fixture = setup_algorithm_project();
    let (app, cx) = open_algorithm_window(cx, &fixture);
    enter_algorithms_view(cx, &app);
    let (generation, request) = app.read_with(&*cx, |app, _| {
        (app.algorithm_generation, app.algorithm_ui.request)
    });
    app.update(cx, |app, _| {
        assert!(!app.apply_algorithm_index_result(
            generation,
            request.wrapping_sub(1),
            Ok(heron_app::AlgorithmIndex::default()),
        ));
        assert!(!app.apply_algorithm_index_result(
            generation.wrapping_add(1),
            request,
            Err("stale project".to_string()),
        ));
        assert_eq!(app.algorithm_ui.index.as_ref().unwrap().counts.modules, 3);
        assert!(app.algorithm_ui.error.is_none());
    });

    fs::write(
        fixture.project.join("code/added.py"),
        "def added():\n    return 1\n",
    )
    .unwrap();
    click(cx, "algorithm-reload");
    pump_visual_until(cx, &app, |app| {
        !app.algorithm_ui.loading
            && app
                .algorithm_ui
                .index
                .as_ref()
                .is_some_and(|index| index.counts.modules == 4)
    });

    fs::write(fixture.project.join("project.yaml"), "schema_version: [\n").unwrap();
    click(cx, "algorithm-reload");
    pump_visual_until(cx, &app, |app| {
        !app.algorithm_ui.loading && app.algorithm_ui.error.is_some()
    });
    assert!(cx.debug_bounds("algorithm-error").is_some());

    fs::write(fixture.project.join("project.yaml"), ALGORITHM_MANIFEST).unwrap();
    click(cx, "algorithm-retry");
    pump_visual_until(cx, &app, |app| {
        !app.algorithm_ui.loading
            && app.algorithm_ui.error.is_none()
            && app
                .algorithm_ui
                .index
                .as_ref()
                .is_some_and(|index| index.counts.modules == 4)
    });

    let (generation, request) = app.read_with(&*cx, |app, _| {
        (app.algorithm_generation, app.algorithm_ui.request)
    });
    app.update(cx, |app, _| {
        app.reset_algorithms_for_project();
        assert!(!app.apply_algorithm_index_result(
            generation,
            request,
            Ok(heron_app::AlgorithmIndex::default()),
        ));
        assert!(app.algorithm_ui.index.is_none());
        assert!(!app.algorithm_ui.requested);
    });
    close_project_session(cx, &app);
}

#[gpui::test]
fn algorithms_render_empty_and_unreadable_modules(cx: &mut TestAppContext) {
    let fixture = setup_algorithm_project();
    let (app, cx) = open_algorithm_window(cx, &fixture);
    app.update(cx, |app, cx| {
        app.center_view = CenterView::Algorithms;
        app.algorithm_ui.requested = true;
        app.algorithm_ui.index = Some(heron_app::AlgorithmIndex::default());
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("algorithm-empty").is_some());

    let unreadable = heron_app::build_algorithm_index_from_entries(
        &[heron_app::AlgorithmTreeEntry::file(
            "code/broken.py",
            Some(10),
        )],
        &heron_app::AlgorithmIndexOptions::default(),
        |_| Err("无法解码".to_string()),
    );
    app.update(cx, |app, cx| {
        app.algorithm_ui.selected_id = Some("code/broken.py".to_string());
        app.algorithm_ui.index = Some(unreadable);
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("algorithm-empty").is_none());
    assert!(cx.debug_bounds("algorithm-module-error").is_some());
    app.read_with(&*cx, |app, _| {
        let index = app.algorithm_ui.index.as_ref().unwrap();
        assert_eq!(index.counts.unreadable, 1);
        assert_eq!(index.modules[0].status, ModuleStatus::Unreadable);
    });
    close_project_session(cx, &app);
}

#[gpui::test]
fn algorithms_code_memory_candidates_open_source_and_stop_on_project_reset(
    cx: &mut TestAppContext,
) {
    let Some(node) = code_memory_node() else {
        eprintln!("skipping GPUI code-memory test: node is required");
        return;
    };
    let fixture = setup_algorithm_project();
    fs::write(
        fixture.project.join("code/related.py"),
        concat!(
            "\"\"\"Related kernel.\"\"\"\n\n",
            "def run():\n",
            "    \"\"\"Attention kernel helper.\"\"\"\n",
            "    return 1\n",
        ),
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

    assert!(cx.debug_bounds("algorithm-candidates").is_some());
    click(cx, "algorithm-candidates-find");
    pump_visual_until(cx, &app, |app| {
        app.algorithm_ui.candidates.completed && !app.algorithm_ui.candidates.loading
    });
    app.read_with(&*cx, |app, _| {
        let status = app.algorithm_ui.code_memory_status.as_ref().unwrap();
        assert!(status.available);
        assert!(status.indexed);
        assert_eq!(status.version.as_deref(), Some("gpui-test"));
        assert_eq!(status.project.as_deref(), Some("gpui-index"));
        let lookup = &app.algorithm_ui.candidates;
        assert_eq!(lookup.module_id.as_deref(), Some("code/ddpm.py"));
        assert!(lookup.provider_error.is_none());
        assert!(lookup.memory_hits >= 1);
        assert_eq!(lookup.candidates[0].source, CandidateSource::CodeMemory);
        assert_eq!(lookup.candidates[0].candidate.path, "code/related.py");
        assert_eq!(lookup.candidates[0].candidate.symbol, "run");
        assert_eq!(lookup.candidates[0].candidate.start, 3);
        assert_eq!(lookup.candidates[0].candidate.end, 5);
        assert!(lookup.candidates[0]
            .candidate
            .reason
            .contains("codebase-memory-mcp"));
    });
    let entries = read_code_memory_log(&log);
    let graph_query = entries
        .iter()
        .find(|entry| entry["event"] == "tool" && entry["name"] == "search_graph")
        .and_then(|entry| entry["query"].as_str())
        .expect("candidate lookup should query search_graph");
    assert!(graph_query.contains("Denoising diffusion"));
    assert!(graph_query.contains("diffuse"));

    click(cx, "algorithm-candidate-0");
    app.read_with(&*cx, |app, _| {
        let document = app.document.as_ref().expect("candidate should open source");
        assert_eq!(app.center_view, CenterView::Document);
        assert_eq!(document.path, "code/related.py");
        assert_eq!(document.line, 3);
        assert!(document.error.is_none());
    });

    clear_code_memory_log(&log);
    app.update(cx, |app, _| app.reset_algorithms_for_project());
    let stopped = wait_code_memory_log(&log, |entries| {
        entries.iter().any(|entry| entry["event"] == "exit")
    });
    assert!(
        !stopped.iter().any(|entry| entry["event"] == "start"),
        "resetting the project must stop the old MCP session without respawning it"
    );
    app.read_with(&*cx, |app, _| {
        assert!(app.algorithm_ui.index.is_none());
        assert!(app.algorithm_ui.candidates.module_id.is_none());
    });
    close_project_session(cx, &app);
}
