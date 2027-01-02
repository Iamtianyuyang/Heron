use super::*;

#[gpui::test]
fn pdf_fixture_is_removed_before_gpui_teardown(cx: &mut TestAppContext) {
    let root = {
        let fixture = setup_pdf_project(false);
        let (_app, _view) = open_project_window(cx, &fixture);
        assert!(fixture.data.join("heron.db").is_file());
        fixture._temp.path().to_owned()
    };
    assert!(!root.try_exists().unwrap(), "leaked fixture: {root:?}");
}

#[gpui::test]
fn recovery_status_pdf_open_failure(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    fs::write(fixture.project.join("papers/broken.pdf"), b"broken").unwrap();
    let (app, view) = open_project_window(cx, &fixture);
    app.update(view, |app, cx| app.open_document("papers/broken.pdf", cx));
    pump_visual_until(view, &app, |app| {
        app.document.as_ref().unwrap().error.is_some()
    });
    assert!(view.debug_bounds("pdf-open-retry").is_some());
    let open_project = view
        .debug_bounds("pdf-open-project")
        .expect("open-project escape hatch");
    assert!(
        view.debug_bounds("pdf-error-message").unwrap().bottom()
            <= view.debug_bounds("pdf-open-retry").unwrap().top()
    );
    assert!(view.debug_bounds("pdf-error-message").unwrap().bottom() <= open_project.top());
    let message = view.debug_bounds("status-message").expect("status message");
    let summary = view.debug_bounds("status-summary").expect("status summary");
    let regions = view.debug_bounds("status-regions").expect("status regions");
    let links = view.debug_bounds("status-links").expect("status links");
    assert!(regions.right() < links.left());
    assert!(message.right() <= summary.left());
    app.update(view, |app, _| {
        let error = app.document.as_ref().unwrap().error.clone().unwrap();
        assert_eq!(app.status.message, error);
        assert_eq!(app.status_bar_message(), None);
        app.center_view = CenterView::Settings;
        assert_eq!(app.status_bar_message(), Some(error.as_str()));
        app.center_view = CenterView::Document;
        app.canvas.active = true;
        assert_eq!(app.status_bar_message(), Some(error.as_str()));
        app.canvas.active = false;
        app.status.tone = Tone::Warn;
        assert_eq!(app.status_bar_message(), Some(error.as_str()));
    });
    click(view, "pdf-open-project");
    assert!(view.did_prompt_for_paths());
    view.simulate_path_prompt_response(|_| None);
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert!(app.status.message.contains("已取消选择项目目录"));
    });
    assert!(view.debug_bounds("pdf-open-retry").is_some());
}

#[gpui::test]
fn standalone_pdf_history_uses_the_local_menu(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view) = open_project_window(cx, &fixture);
    app.update(view, |app, cx| app.open_document("papers/fixture.pdf", cx));
    pump_visual_until(view, &app, |app| app.standalone_pdf());
    app.update(view, |app, cx| {
        app.disconnect_link_action("lnk_noise".into(), cx)
    });
    view.run_until_parked();
    for (command, before, after) in [("btn-undo", 0, 1), ("btn-redo", 1, 0)] {
        app.read_with(&*view, |app, _| {
            assert!(app.standalone_pdf());
            assert_eq!(
                app.session.as_ref().unwrap().registry().file.links.len(),
                before
            );
        });
        assert!(view.debug_bounds("btn-undo").is_none());
        assert!(view.debug_bounds("btn-redo").is_none());
        click_inside(view, "desk-more", "desk-top-bar");
        click_inside(view, command, "desk-more-menu");
        assert!(view.debug_bounds("desk-more-menu").is_none());
        app.read_with(&*view, |app, _| {
            assert_eq!(
                app.session.as_ref().unwrap().registry().file.links.len(),
                after
            );
        });
    }
    close_project_session(view, &app);
}

#[gpui::test]
fn pdf_area_navigation_highlights_and_bounds_page_cache(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(true);
    let app = cx.new(|cx| HeronApp::new(Some(fixture.project.clone()), fixture.data.clone(), cx));
    app.update(cx, |app, cx| app.open_document("papers/fixture.pdf", cx));
    pump_until(cx, &app, |app| {
        app.document.as_ref().is_some_and(|document| {
            document
                .pdf
                .as_ref()
                .is_some_and(|pdf| pdf.pages.contains_key(&0))
        })
    });
    app.read_with(cx, |app, _| {
        let document = app.document.as_ref().unwrap();
        let pdf = document.pdf.as_ref().unwrap();
        assert!(document.bytes > 1_000_000);
        assert!(pdf.document.page_count() >= 7);
        assert_eq!(pdf.current_page, 0);
        assert_eq!(pdf.highlights.len(), 1);
        assert_eq!(pdf.highlights[0].x, 0.1);
        assert!(pdf.pages.len() <= PDF_CACHE_LIMIT);
        assert!(pdf.rendering.is_none());
    });

    for page in 1..=3 {
        app.update(cx, |app, cx| app.next_pdf_page(cx));
        pump_until(cx, &app, |app| {
            app.document.as_ref().is_some_and(|document| {
                document
                    .pdf
                    .as_ref()
                    .is_some_and(|pdf| pdf.current_page == page && pdf.pages.contains_key(&page))
            })
        });
    }
    app.read_with(cx, |app, _| {
        let pdf = app.document.as_ref().unwrap().pdf.as_ref().unwrap();
        assert_eq!(pdf.current_page, 3);
        assert!(pdf.highlights.is_empty());
        assert_eq!(pdf.pages.len(), PDF_CACHE_LIMIT);
        assert!(!pdf.pages.contains_key(&0));
    });

    app.update(cx, |app, cx| app.select_region("reg_noise", cx));
    pump_until(cx, &app, |app| {
        app.document.as_ref().is_some_and(|document| {
            document.pdf.as_ref().is_some_and(|pdf| {
                pdf.current_page == 0 && pdf.pages.contains_key(&0) && !pdf.highlights.is_empty()
            })
        })
    });
    app.read_with(cx, |app, _| {
        let pdf = app.document.as_ref().unwrap().pdf.as_ref().unwrap();
        assert_eq!(pdf.current_page, 0);
        assert_eq!(pdf.highlights.len(), 1);
        assert!(pdf.pages.len() <= PDF_CACHE_LIMIT);
    });

    app.update(cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn pdf_quote_locating_uses_background_page_text(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let app = cx.new(|cx| HeronApp::new(Some(fixture.project.clone()), fixture.data.clone(), cx));
    app.update(cx, |app, cx| app.open_document("papers/fixture.pdf", cx));
    pump_until(cx, &app, |app| {
        app.document.as_ref().is_some_and(|document| {
            document.pdf.as_ref().is_some_and(|pdf| {
                pdf.pages.contains_key(&0) && !pdf.highlight_loading && pdf.texts.contains_key(&0)
            })
        })
    });
    app.read_with(cx, |app, _| {
        let pdf = app.document.as_ref().unwrap().pdf.as_ref().unwrap();
        assert_eq!(pdf.current_page, 0);
        assert!(!pdf.highlights.is_empty());
        assert!(pdf.highlight_error.is_none());
        assert!(pdf.texts.len() <= PDF_CACHE_LIMIT);
        assert!(pdf
            .highlights
            .iter()
            .all(|rect| rect.x >= 0. && rect.y >= 0. && rect.right() <= 1. && rect.bottom() <= 1.));
    });

    app.update(cx, |app, cx| app.open_document("theory/ddpm.md", cx));
    cx.run_until_parked();
    app.read_with(cx, |app, _| {
        let document = app.document.as_ref().unwrap();
        assert!(!document.is_pdf);
        assert!(document.pdf.is_none());
        assert_eq!(document.path, "theory/ddpm.md");
    });

    app.update(cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn project_picker_switches_projects_and_restores_locks(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let second_project = fixture.project.parent().unwrap().join("second-project");
    fs::create_dir_all(second_project.join("theory")).unwrap();
    fs::write(second_project.join("theory/other.md"), "# Second\n").unwrap();
    let second_root = fs::canonicalize(&second_project).unwrap();
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let (app, cx) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    cx.run_until_parked();

    click(cx, "btn-open-project");
    assert!(cx.did_prompt_for_paths());
    cx.simulate_path_prompt_response(|options| {
        assert!(!options.files);
        assert!(options.directories);
        assert!(!options.multiple);
        None
    });
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| {
        assert!(!app.project_prompt_open);
        assert_eq!(
            app.session.as_ref().unwrap().root(),
            fs::canonicalize(&fixture.project).unwrap()
        );
        assert!(app.status.message.contains("已取消选择项目目录"));
    });
    app.update(cx, |app, cx| {
        app.open_document("src/train.py", cx);
        app.go_to_document_line(4, cx);
    });

    click(cx, "btn-open-project");
    assert!(cx.did_prompt_for_paths());
    cx.simulate_path_prompt_response({
        let second_project = second_project.clone();
        move |_| Some(vec![second_project])
    });
    pump_until(cx, &app, |app| {
        app.session
            .as_ref()
            .is_some_and(|session| session.root() == second_root)
    });
    app.read_with(&*cx, |app, _| {
        assert!(!app.project_prompt_open);
        assert_eq!(
            app.document.as_ref().map(|document| document.path.as_str()),
            Some("theory/other.md")
        );
        assert!(app.status.message.contains("已打开 second-project"));
    });
    assert!(!fixture.project.join(".heron.lock").exists());
    assert!(second_project.join(".heron.lock").exists());

    click(cx, "btn-open-project");
    cx.simulate_path_prompt_response({
        let project = fixture.project.clone();
        move |_| Some(vec![project])
    });
    pump_until(cx, &app, |app| {
        app.document
            .as_ref()
            .is_some_and(|document| document.path == "src/train.py")
    });
    app.read_with(&*cx, |app, _| {
        let document = app.document.as_ref().unwrap();
        assert_eq!(document.path, "src/train.py");
        assert_eq!(document.line, 4);
        assert_eq!(
            app.session.as_ref().unwrap().root(),
            fs::canonicalize(&fixture.project).unwrap()
        );
    });
    assert!(fixture.project.join(".heron.lock").exists());
    assert!(!second_project.join(".heron.lock").exists());
    app.update(cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
    assert!(!fixture.project.join(".heron.lock").exists());
}

#[gpui::test]
fn locked_startup_explains_the_problem_once_and_allows_retry(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let mut competing = open_project(&fixture.project, &fixture.data).unwrap();
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    view.simulate_resize(size(px(960.), px(640.)));
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        let message = app.open_error.as_deref().unwrap();
        assert!(message.contains("项目已被锁定"));
        assert_ne!(message, app.status.message);
        assert!(!message.contains(".heron.lock"));
        assert!(app.session.is_none());
    });
    assert!(view.debug_bounds("welcome-error").is_some());
    competing.close().unwrap();
    click(view, "welcome-open");
    view.simulate_path_prompt_response(move |_| Some(vec![fixture.project]));
    pump_until(view, &app, |app| app.session.is_some());
    assert!(view.debug_bounds("welcome-error").is_none());
    app.update(view, |app, _| {
        assert!(app.open_error.is_none());
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn project_picker_lock_failure_preserves_current_project(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let second_project = fixture.project.parent().unwrap().join("locked-project");
    fs::create_dir_all(second_project.join("theory")).unwrap();
    fs::write(second_project.join("theory/locked.md"), "# Locked\n").unwrap();
    let mut competing = open_project(&second_project, &fixture.data).unwrap();
    let first_root = fs::canonicalize(&fixture.project).unwrap();
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let (app, cx) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    cx.run_until_parked();

    click(cx, "btn-open-project");
    cx.simulate_path_prompt_response({
        let second_project = second_project.clone();
        move |_| Some(vec![second_project])
    });
    pump_until(cx, &app, |app| app.open_error.is_some());
    app.read_with(&*cx, |app, _| {
        assert!(!app.project_prompt_open);
        assert_eq!(app.session.as_ref().unwrap().root(), first_root);
        assert_eq!(
            app.document.as_ref().map(|document| document.path.as_str()),
            Some("theory/ddpm.md")
        );
        assert!(app.status.message.contains("项目已被锁定"));
    });
    assert!(fixture.project.join(".heron.lock").exists());
    assert!(second_project.join(".heron.lock").exists());
    competing.close().unwrap();
    app.update(cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn project_selection_highlight_and_source_excerpt(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let app = cx.new(|cx| HeronApp::new(Some(fixture.project.clone()), fixture.data.clone(), cx));

    pump_until(cx, &app, |app| app.tree.index_of("theory").is_some());
    app.read_with(cx, |app, _| {
        assert!(app.open_error.is_none());
        assert_eq!(app.selected_region.as_deref(), Some("reg_noise"));
        assert_eq!(app.highlight, Some((3, 3)));
        assert!(app.tree.index_of("theory").is_some());
        assert_eq!(
            app.document.as_ref().map(|document| document.path.as_str()),
            Some("theory/ddpm.md")
        );
        assert!(fixture.project.join(".heron.lock").exists());
    });

    app.update(cx, |app, cx| {
        app.select_link("lnk_noise", cx);
        cx.notify();
    });
    app.read_with(cx, |app, _| {
        assert_eq!(app.selected_region.as_deref(), Some("reg_noise"));
        assert_eq!(app.selected_link.as_deref(), Some("lnk_noise"));
        let excerpt = app.excerpt.as_ref().unwrap();
        assert_eq!(excerpt.path, "src/train.py");
        assert_eq!((excerpt.start, excerpt.end), (10, 10));
        assert!(excerpt
            .lines
            .iter()
            .any(|(line, text)| *line == 10 && text.contains("model(x, t)")));
    });

    app.update(cx, |app, cx| {
        app.select_region("reg_noise", cx);
        cx.notify();
    });
    app.read_with(cx, |app, _| {
        assert_eq!(app.selected_link, None);
        assert_eq!(app.highlight, Some((3, 3)));
        assert!(app.excerpt.is_some());
    });

    app.update(cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
    assert!(!fixture.project.join(".heron.lock").exists());
}

#[gpui::test]
fn disconnect_delete_undo_and_redo_keep_registry_consistent(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let app = cx.new(|cx| HeronApp::new(Some(fixture.project.clone()), fixture.data.clone(), cx));

    app.update(cx, |app, cx| {
        app.select_link("lnk_noise", cx);
        app.disconnect_link_action("lnk_noise".to_string(), cx);
    });
    app.read_with(cx, |app, _| {
        let file = &app.session.as_ref().unwrap().registry().file;
        assert!(file.links.is_empty());
        assert_eq!(file.evidence[0].link_id, None);
        assert_eq!(app.selected_link, None);
        assert!(app.status.message.contains("已断开关联"));
    });

    app.update(cx, |app, cx| app.undo_action(cx));
    app.read_with(cx, |app, _| {
        let file = &app.session.as_ref().unwrap().registry().file;
        assert_eq!(file.links.len(), 1);
        assert_eq!(file.evidence[0].link_id.as_deref(), Some("lnk_noise"));
        assert_eq!(app.selected_link.as_deref(), Some("lnk_noise"));
        assert_eq!(app.selected_region.as_deref(), Some("reg_noise"));
    });
    app.update(cx, |app, cx| app.redo_action(cx));
    app.read_with(cx, |app, _| {
        assert!(app
            .session
            .as_ref()
            .unwrap()
            .registry()
            .file
            .links
            .is_empty());
        assert!(app.selected_link.is_none());
    });
    app.update(cx, |app, cx| app.undo_action(cx));

    app.update(cx, |app, cx| {
        app.select_region("reg_noise", cx);
        app.delete_region_action(cx);
    });
    app.read_with(cx, |app, _| {
        let file = &app.session.as_ref().unwrap().registry().file;
        assert!(file.regions.is_empty());
        assert_eq!(file.links[0].region_id, None);
        assert_eq!(app.selected_region, None);
        assert!(app.status.message.contains("已删除区域"));
    });

    app.update(cx, |app, cx| app.undo_action(cx));
    app.read_with(cx, |app, _| {
        let file = &app.session.as_ref().unwrap().registry().file;
        assert_eq!(file.regions.len(), 1);
        assert_eq!(file.links[0].region_id.as_deref(), Some("reg_noise"));
        assert_eq!(app.selected_region.as_deref(), Some("reg_noise"));
        assert!(app.selected_link.is_none());
    });
    app.update(cx, |app, cx| app.redo_action(cx));
    app.read_with(cx, |app, _| {
        assert!(app
            .session
            .as_ref()
            .unwrap()
            .registry()
            .file
            .regions
            .is_empty());
        assert!(app.selected_region.is_none());
        assert!(app.selected_link.is_none());
    });
    app.update(cx, |app, cx| app.undo_action(cx));
    app.read_with(cx, |app, _| {
        assert_eq!(
            app.session.as_ref().unwrap().registry().file.regions.len(),
            1
        );
        assert!(app.status.message.contains("已撤销"));
    });

    app.update(cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn yaml_import_requires_a_separate_choice_and_keeps_local_changes_on_cancel(
    cx: &mut TestAppContext,
) {
    let fixture = setup_project();
    let (app, view) = open_project_window(cx, &fixture);
    let before = app.read_with(&*view, |app, _| {
        let s = app.session.as_ref().unwrap();
        (s.state().registry_revision, s.registry().file.clone())
    });
    let mut incoming = legacy_contract_file();
    incoming.regions[0].label = "来自文件的标注".into();
    fs::write(
        fixture.project.join(LINKS_PATH),
        links_yaml(&incoming).unwrap(),
    )
    .unwrap();

    for key in ["escape", "enter"] {
        click(view, "btn-import");
        app.read_with(&*view, |app, _| {
            let s = app.session.as_ref().unwrap();
            assert_eq!(
                s.state().registry_revision,
                before.0,
                "opening the import preview replaced local data"
            );
            assert_eq!(s.registry().file, before.1);
        });
        assert!(view.debug_bounds("btn-confirm-import").is_some());
        view.simulate_keystrokes(key);
        view.run_until_parked();
        app.read_with(&*view, |app, _| {
            assert!(!app.shell_menu_open());
            assert_eq!(app.session.as_ref().unwrap().registry().file, before.1);
        });
    }

    click(view, "btn-import");
    click(view, "btn-confirm-import");
    app.read_with(&*view, |app, _| {
        let s = app.session.as_ref().unwrap();
        assert_eq!(s.state().registry_revision, before.0 + 1);
        assert_eq!(s.registry().file.regions[0].label, "来自文件的标注");
    });
}
