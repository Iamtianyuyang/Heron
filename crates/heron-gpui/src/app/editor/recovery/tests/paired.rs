use super::*;

#[gpui::test]
fn paired_save_lives_with_the_source_and_disk_conflicts_stay_local(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let source = fixture.project.join(SOURCE);
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1440.), px(900.)));
    view.run_until_parked();
    click(view, "link-lnk_noise");
    click(view, "desk-edit-source");
    view.simulate_keystrokes("ctrl-home");
    view.simulate_input("# 论文 ");
    view.run_until_parked();
    for width in [960., 1440., 1920.] {
        view.simulate_resize(size(px(width), px(720.)));
        view.run_until_parked();
        let save = view.debug_bounds("btn-save").expect("direct source save");
        let paper = view.debug_bounds("desk-source-path").unwrap();
        let file = view.debug_bounds("desk-route-file").unwrap();
        let tools = view.debug_bounds("desk-more").unwrap();
        assert!(paper.right() < file.left() && file.right() <= save.left());
        assert!(save.right() <= tools.left() && tools.right() <= px(width));
    }
    click(view, "btn-save");
    assert!(view.debug_bounds("btn-save").is_none());
    assert!(fs::read_to_string(&source).unwrap().starts_with("# 论文 "));
    view.simulate_input("draft ");
    view.run_until_parked();
    fs::write(&source, "updated()\n").unwrap();
    click(view, "btn-save");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.external_change_path(), Some(SOURCE));
        assert_eq!(app.status_bar_message(), None);
        assert!(app.editor.as_ref().unwrap().dirty());
    });
    assert!(view.debug_bounds("editor-error").is_some());
    click(view, "btn-reload-file");
    click(view, "btn-cancel-reload");
    assert_eq!(fs::read_to_string(source).unwrap(), "updated()\n");
    app.read_with(&*view, |app, _| {
        assert!(app.editor.as_ref().unwrap().text().contains("draft "))
    });
}

#[gpui::test]
fn paired_revert_cannot_follow_same_revision_across_files(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let source = fixture.project.join(SOURCE);
    let other = fixture.project.join("src/other.py");
    let original = fs::read_to_string(&source).unwrap();
    fs::write(&other, "other()\n").unwrap();
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1440.), px(900.)));
    view.run_until_parked();
    click(view, "link-lnk_noise");
    click(view, "desk-edit-source");
    view.simulate_keystrokes("ctrl-home");
    view.simulate_input("# A ");
    view.run_until_parked();
    let revision = app.read_with(&*view, |app, _| app.editor.as_ref().unwrap().revision());
    click(view, "desk-more");
    request_revert(view);
    click(view, "tree-src/other.py");
    view.simulate_input("# B ");
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert_eq!(app.editor.as_ref().unwrap().revision(), revision);
        assert!(app.has_parked_source_draft(SOURCE));
    });
    click(view, "desk-more");
    request_revert(view);
    click(view, "tree-src/train.py");
    view.simulate_resize(size(px(960.), px(640.)));
    view.run_until_parked();
    click(view, "desk-more");
    request_revert(view);
    assert!(view.debug_bounds("btn-cancel-reload").unwrap().right() <= px(960.));
    app.read_with(&*view, |app, _| {
        assert_eq!(
            app.editor.as_ref().unwrap().text(),
            format!("# A {original}")
        );
    });
    click(view, "btn-confirm-reload");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.document.as_ref().unwrap().path, "theory/ddpm.md");
        assert_eq!(app.selected_link.as_deref(), Some("lnk_noise"));
        assert_eq!(app.editor.as_ref().unwrap().text(), original);
        assert!(!app.editor.as_ref().unwrap().dirty());
        assert!(app.has_parked_source_draft("src/other.py"));
    });
    click(view, "desk-drafts");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.editor.as_ref().unwrap().text(), "# B other()\n");
        assert!(app.editor.as_ref().unwrap().dirty());
    });
    assert_eq!(fs::read_to_string(source).unwrap(), original);
    assert_eq!(fs::read_to_string(other).unwrap(), "other()\n");
}
