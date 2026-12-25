use super::*;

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
