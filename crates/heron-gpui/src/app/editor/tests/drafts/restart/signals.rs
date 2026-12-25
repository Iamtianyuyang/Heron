use super::*;

#[gpui::test]
fn component_unmark_persists_only_committed_text(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let (app, view) = workspace(cx, &fixture);
    let state = app.read_with(&*view, |app, _| {
        app.component.as_ref().unwrap().state.clone()
    });
    state.update_in(view, |state, window, cx| {
        state.replace_and_mark_text_in_range(None, "你", Some(1..1), window, cx);
    });
    tick(view);
    assert!(cached(&app, view, SOURCE).is_none());
    state.update_in(view, |state, window, cx| state.unmark_text(window, cx));
    tick(view);
    assert_eq!(
        cached(&app, view, SOURCE).unwrap().text,
        format!("你{PYTHON}")
    );
}

#[gpui::test]
fn missing_source_is_discoverable_and_copyable_without_recreating_it(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let text = "# recovery\r\n";
    seed(&fixture, text);
    let source = fixture.project.join(SOURCE);
    fs::rename(&source, source.with_extension("moved")).unwrap();
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    view.simulate_resize(size(px(1440.), px(900.)));
    view.run_until_parked();
    assert!(view.debug_bounds("source-draft-available").is_some());
    click(view, "source-draft-copy");
    assert_eq!(view.read_from_clipboard().unwrap().text().unwrap(), text);
    assert!(cached(&app, view, SOURCE).is_some());
    assert!(!source.exists());
}

#[gpui::test]
fn quota_failure_keeps_latest_text_and_retry_does_not_block_the_editor(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let (app, view) = workspace(cx, &fixture);
    app.read_with(&*view, |app, _| {
        let session = app.session.as_ref().unwrap();
        let draft = SourceDraft {
            base_hash: app.editor.as_ref().unwrap().file_hash().into(),
            encoding: "utf-8".into(),
            text: "pending".into(),
        };
        for index in 0..32 {
            session
                .prepare_source_draft(&format!("src/other-{index}.py"))
                .unwrap()
                .run(Some(draft.clone()))
                .unwrap();
        }
    });
    view.simulate_input("# first ");
    tick(view);
    assert!(view.debug_bounds("source-draft-error").is_some());
    view.simulate_input("second ");
    tick(view);
    assert!(cached(&app, view, SOURCE).is_none());
    app.read_with(&*view, |app, _| {
        app.session
            .as_ref()
            .unwrap()
            .prepare_source_draft("src/other-0.py")
            .unwrap()
            .run(None)
            .unwrap();
    });
    click(view, "source-draft-retry");
    tick(view);
    assert!(view.debug_bounds("source-draft-error").is_none());
    assert_eq!(
        cached(&app, view, SOURCE).unwrap().text,
        format!("# first second {PYTHON}")
    );
}
