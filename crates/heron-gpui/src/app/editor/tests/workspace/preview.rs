use super::*;

#[gpui::test]
fn standalone_preview_tracks_current_line_without_region_highlight(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let (app, view) = workspace(cx, &fixture, true);
    fs::write(fixture.project.join(TEXT_FILE), "first\r\nsecond\r\nthird").unwrap();
    open(view, &app, TEXT_FILE);
    app.update_in(view, |app, _, cx| {
        app.go_to_document_line(2, cx);
        assert!(app.highlight.is_none());
        assert_eq!(app.preview_line_color(1), PANEL);
        assert_eq!(app.preview_line_color(2), EDITOR_CURRENT_LINE);
        assert_eq!(app.preview_line_color(3), PANEL);
        app.highlight = Some((2, 3));
        assert_eq!(app.preview_line_color(2), HIGHLIGHT);
        assert_eq!(app.preview_line_color(3), HIGHLIGHT);
    });
    open(view, &app, PYTHON);
    app.read_with(&*view, |app, _| {
        assert_eq!(app.preview_line_color(1), EDITOR_CURRENT_LINE);
        assert_eq!(app.preview_line_color(2), PANEL);
    });
    open(view, &app, "theory/ddpm.md");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.preview_line_color(1), PANEL)
    });
}

#[gpui::test]
fn standalone_preview_keeps_edit_button_visible_with_long_path(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let (app, view) = workspace(cx, &fixture, true);
    let path = format!("src/{}.txt", "W".repeat(112));
    fs::write(fixture.project.join(&path), "test").unwrap();
    open(view, &app, &path);
    app.read_with(&*view, |app, _| {
        let document = app.document.as_ref().unwrap();
        assert_eq!(document.reading_meta(), "1 行 · utf-8 · 4 字节");
    });
    for (width, height) in [(1920., 1080.), (960., 640.)] {
        view.simulate_resize(size(px(width), px(height)));
        view.run_until_parked();
        let edit = view.debug_bounds("btn-edit").unwrap();
        let meta = view.debug_bounds("document-meta").unwrap();
        let tools = view.debug_bounds("desk-top-bar").unwrap();
        assert_eq!(tools.intersect(&edit), edit);
        assert_eq!(tools.intersect(&meta), meta);
        assert!(view.debug_bounds("document-header").is_none());
        assert!(edit.size.width >= px(32.));
        assert!(edit.right() <= meta.left() && meta.right() <= px(width));
        click(view, "btn-edit");
        assert!(view.debug_bounds("editor-scroll").is_some());
        click(view, "btn-stop-edit");
    }
}

#[gpui::test]
fn standalone_reentry_updates_status_and_preserves_recovery_warning(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let (app, view) = workspace(cx, &fixture, true);
    for path in [TEXT_FILE, PYTHON] {
        open(view, &app, path);
        click(view, "btn-edit");
        app.update_in(view, |app, _, _| {
            assert_eq!(app.component.is_some(), path == PYTHON);
            app.status = Status {
                tone: Tone::Success,
                message: "已保存".into(),
            };
        });
        click(view, "btn-stop-edit");
        click(view, "btn-edit");
        app.update_in(view, |app, _, _| {
            assert!(app.editing);
            assert_eq!(app.status.message, "就绪");
            app.status = Status {
                tone: Tone::Warn,
                message: "草稿待核对".into(),
            };
        });
        click(view, "btn-stop-edit");
        click(view, "btn-edit");
        app.read_with(&*view, |app, _| {
            assert!(app.editing && app.status.tone == Tone::Warn);
            assert_eq!(app.status.message, "草稿待核对");
        });
        click(view, "btn-stop-edit");
    }
}
