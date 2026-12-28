use super::*;

fn enter_from_pair(view: &mut gpui::VisualTestContext) {
    if view.debug_bounds("btn-sidebar-relations").is_none() {
        click(view, "desk-toggle-sidebar");
    }
    click(view, "btn-sidebar-relations");
    click(view, "btn-canvas-mode");
    assert!(view.debug_bounds("document-canvas").is_some());
    assert!(view.debug_bounds("editor-scroll").is_none());
}

#[gpui::test]
fn canvas_document_tab_returns_to_the_same_pdf_pair_and_source_position(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let contents = (1..=245)
        .map(|line| format!("sample_step_{line}()\n"))
        .collect::<String>();
    std::fs::write(fixture.project.join("src/train.py"), contents).unwrap();
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1440.), px(900.)));
    app.update_in(view, |app, _, cx| {
        app.open_document("papers/fixture.pdf", cx)
    });
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    click(view, "desk-edit-source");
    app.update_in(view, |app, _, cx| app.jump_to_source_line(194, cx));
    view.run_until_parked();
    let original = app.read_with(&*view, |app, _| {
        assert_eq!(app.editor_cursor_position().unwrap().line, 193);
        (
            app.selected_region.clone(),
            app.selected_link.clone(),
            app.session.as_ref().unwrap().state().registry_revision,
        )
    });
    for via in [
        "btn-view-document",
        "canvas-return",
        "btn-canvas-mode",
        "escape",
        "btn-view-settings",
        "btn-view-writing",
        "btn-view-snapshots",
        "btn-view-algorithms",
    ] {
        enter_from_pair(view);
        match via {
            "btn-view-document" => click_page(view, via),
            "escape" => {
                view.simulate_keystrokes("escape");
                view.run_until_parked();
            }
            "btn-canvas-mode" | "canvas-return" => click(view, via),
            _ => {
                click_page(view, via);
                assert!(view.debug_bounds("document-canvas").is_none());
                click_page(view, "btn-view-document");
            }
        }
        app.read_with(&*view, |app, _| {
            assert!(!app.canvas.active, "{via} left the canvas active");
            assert_eq!(
                app.reading_pair.as_ref().map(|p| p.path.as_str()),
                Some("src/train.py"),
                "{via}"
            );
            assert!(page_loaded(app, 0));
            assert_eq!(app.editor_cursor_position().unwrap().line, 193, "{via}");
            assert_eq!(
                (
                    app.selected_region.clone(),
                    app.selected_link.clone(),
                    app.session.as_ref().unwrap().state().registry_revision
                ),
                original
            );
        });
        assert!(view.debug_bounds("editor-scroll").is_some());
        assert!(view.debug_bounds("canvas-return").is_none());
        assert_desk_rows(view);
    }
}

#[gpui::test]
fn canvas_return_is_visible_without_sidebar_and_respects_the_single_document(
    cx: &mut TestAppContext,
) {
    let fixture = setup_project();
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1440.), px(900.)));
    view.run_until_parked();
    click(view, "region-reg_noise");
    click(view, "btn-canvas-mode");
    click(view, "btn-sidebar-outline");
    for (width, height) in [(960., 640.), (1440., 900.), (1920., 1080.), (2560., 1440.)] {
        view.simulate_resize(size(px(width), px(height)));
        view.run_until_parked();
        let back = view
            .debug_bounds("canvas-return")
            .expect("visible return control");
        let canvas = view.debug_bounds("document-canvas").unwrap();
        let header = view.debug_bounds("document-header").unwrap();
        assert_eq!(header.intersect(&back), back);
        let file = view.debug_bounds("document-path").unwrap();
        assert!(back.right() <= file.left() && file.size.width > px(0.));
        assert!(back.bottom() <= canvas.top() && back.size.height >= px(24.));
    }
    click(view, "canvas-return");
    app.read_with(&*view, |app, _| {
        assert!(!app.canvas.active);
        assert!(app.reading_pair.is_none());
        assert_eq!(app.document.as_ref().unwrap().path, "theory/ddpm.md");
    });
}

#[gpui::test]
fn canvas_does_not_follow_a_different_document_or_overwrite_its_editor(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1440.), px(900.)));
    app.update_in(view, |app, _, cx| {
        app.open_document("papers/fixture.pdf", cx)
    });
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    click(view, "desk-edit-source");
    enter_from_pair(view);
    app.update_in(view, |app, _, cx| app.open_document("theory/ddpm.md", cx));
    view.run_until_parked();
    click_page(view, "btn-view-settings");
    click_page(view, "btn-view-document");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.document.as_ref().unwrap().path, "theory/ddpm.md");
        assert!(!app.canvas.active && app.canvas.return_pair.is_none());
        assert!(app.reading_pair.is_none());
        assert!(app.editor.as_ref().unwrap().text().starts_with("# DDPM"));
    });
}
