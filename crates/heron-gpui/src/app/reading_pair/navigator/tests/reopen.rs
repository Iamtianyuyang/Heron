use super::*;
use std::fs;

#[gpui::test]
fn tree_reopen_follows_the_verified_pdf_link_once(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let source = fixture.project.join("src/train.py");
    let contents = (1..=245)
        .map(|line| format!("sample_step_{line}()\n"))
        .collect::<String>();
    fs::write(&source, &contents).unwrap();
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1150.), px(696.)));
    app.update_in(view, |app, _, cx| {
        app.open_document("papers/fixture.pdf", cx)
    });
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    click(view, "desk-edit-source");
    app.update_in(view, |app, _, cx| app.jump_to_source_line(194, cx));
    view.run_until_parked();
    drag_box(view);
    click(view, "desk-connect");
    click(view, "desk-return");
    assert!(view.debug_bounds("tree-src").is_some());
    click(view, "tree-src/train.py");
    assert!(view.debug_bounds("desk-route-lines").is_some());
    app.read_with(&*view, |app, _| {
        assert_eq!(app.editor_cursor_position().unwrap().line, 193);
        let link = app.page_links().next().unwrap().1;
        assert_eq!(link.code.start, 194);
        assert!(app.visible_code_bounds(&link.code).is_some());
    });
    app.update_in(view, |app, _, cx| app.jump_to_source_line(1, cx));
    view.run_until_parked();
    click(view, "tree-src/train.py");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.editor_cursor_position().unwrap().line, 0);
        assert_eq!(app.editor_scroll.offset().y, px(0.));
    });
    view.simulate_input("draft ");
    click(view, "tree-src/train.py");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.editor_cursor_position().unwrap().line, 0);
        assert!(app.editor.as_ref().unwrap().text().starts_with("draft "));
    });
    view.simulate_keystrokes("ctrl-z");
    click(view, "btn-save");
    click(view, "desk-return");
    fs::write(&source, contents.replace("sample_step_194", "stale")).unwrap();
    click(view, "tree-src/train.py");
    assert!(view.debug_bounds("desk-route-review").is_some());
    app.read_with(&*view, |app, _| {
        assert_eq!(app.editor_cursor_position().unwrap().line, 0);
    });
}

#[gpui::test]
fn tree_reopen_honors_verified_markdown_and_leaves_other_files_alone(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let source = fixture.project.join("src/train.py");
    let contents = fs::read_to_string(&source).unwrap();
    fs::write(
        &source,
        contents.replace("return model(x, t)", "model(x,t)"),
    )
    .unwrap();
    fs::write(fixture.project.join("src/other.py"), "other()\n").unwrap();
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(960.), px(640.)));
    view.run_until_parked();
    click(view, "link-lnk_noise");
    click(view, "desk-edit-source");
    pump_visual_until(view, &app, |app| {
        app.tree.index_of("src/train.py").is_some()
    });
    click(view, "desk-return");
    app.read_with(&*view, |app, _| {
        assert!(app.reading_pair.is_none(), "{}", app.status.message);
        assert_eq!(app.center_view, CenterView::Document);
    });
    assert!(view.debug_bounds("sidebar").is_some());
    assert!(view.debug_bounds("tree-src").is_some());
    assert!(view.debug_bounds("tree-theory/ddpm.md").is_some());
    click(view, "tree-src/train.py");
    assert!(view.debug_bounds("desk-route-lines").is_some());
    app.read_with(&*view, |app, _| {
        assert_eq!(app.editor_cursor_position().unwrap().line, 9);
        assert_eq!(app.highlight, Some((3, 3)));
    });
    click(view, "desk-toggle-sidebar");
    click(view, "tree-src/other.py");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.editor_cursor_position().unwrap().line, 0);
        assert_eq!(app.reading_pair.as_ref().unwrap().path, "src/other.py");
    });
    click(view, "desk-toggle-sidebar");
    click(view, "tree-src/train.py");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.editor_cursor_position().unwrap().line, 9);
    });
}
