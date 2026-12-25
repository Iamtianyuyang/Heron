use super::*;
use crate::app::tests::Fixture;

fn pending<'a>(
    cx: &'a mut TestAppContext,
    fixture: &Fixture,
) -> (Entity<HeronApp>, &'a mut VisualTestContext, Draft) {
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    app.update_in(view, |app, _, cx| {
        app.open_document("papers/fixture.pdf", cx)
    });
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    click(view, "desk-edit-source");
    drag_box(view);
    let draft = app.read_with(&*view, |app, _| {
        app.reading_pair.as_ref().unwrap().anchors.draft.unwrap()
    });
    (app, view, draft)
}

fn assert_preserved(app: &HeronApp, draft: Draft) {
    let pair = app.reading_pair.as_ref().expect("lost the paper pair");
    assert!(pair.anchors.draft == Some(draft), "changed the pending box");
    assert_eq!(pair.path, "src/train.py");
    assert_eq!(app.document.as_ref().unwrap().path, "papers/fixture.pdf");
    assert_eq!(app.session.as_ref().unwrap().state().registry_revision, 1);
    assert!(app.editing && app.status.tone == Tone::Warn);
    assert!(app.status.message.contains("Esc"), "{}", app.status.message);
}

#[gpui::test]
fn pending_box_blocks_return_until_cancelled(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, draft) = pending(cx, &fixture);
    click(view, "desk-return");
    app.read_with(&*view, |app, _| assert_preserved(app, draft));
    assert!(view.debug_bounds("desk-connect").is_some());
    view.simulate_keystrokes("escape");
    assert!(view.debug_bounds("desk-cancel").is_none());
    click(view, "desk-return");
    app.read_with(&*view, |app, _| {
        assert!(app.reading_pair.is_none() && !app.editing);
        assert_eq!(app.session.as_ref().unwrap().state().registry_revision, 1);
    });
}

#[gpui::test]
fn pending_box_survives_quick_open_and_can_still_be_saved(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, draft) = pending(cx, &fixture);
    view.simulate_keystrokes("ctrl-p escape");
    app.read_with(&*view, |app, _| {
        assert!(!app.search_open && app.paper_box_active())
    });
    view.simulate_keystrokes("ctrl-p");
    view.simulate_input("ddpm.md");
    pump_visual_until(view, &app, |app| {
        !app.search_loading && !app.search_results.is_empty()
    });
    view.simulate_keystrokes("enter");
    app.read_with(&*view, |app, _| {
        assert!(!app.search_open);
        assert_preserved(app, draft);
    });
    click(view, "desk-paper-block");
    pump_visual_until(view, &app, |app| !app.paper_box_active());
    click(view, "desk-return");
    app.read_with(&*view, |app, _| {
        assert!(app.reading_pair.is_none());
        assert_eq!(app.session.as_ref().unwrap().state().registry_revision, 2);
    });
}

#[gpui::test]
fn pending_box_protects_parameter_pick_on_close_and_document_switch(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, mut draft) = pending(cx, &fixture);
    click(view, "desk-parameter");
    draft.parameter = true;
    app.update_in(view, |app, window, cx| {
        assert!(!app.on_window_should_close(window, cx));
        assert_preserved(app, draft);
        app.switch_center_view(CenterView::Snapshots, window, cx);
        assert!(app.center_view == CenterView::Document);
        assert_preserved(app, draft);
        app.select_region("reg_noise", cx);
        assert_preserved(app, draft);
        app.open_document("theory/ddpm.md", cx);
        assert_preserved(app, draft);
    });
    view.simulate_keystrokes("escape");
    app.update_in(view, |app, _, cx| {
        assert!(!app.paper_box_active());
        app.open_document("theory/ddpm.md", cx);
        assert_eq!(app.document.as_ref().unwrap().path, "theory/ddpm.md");
    });
}
