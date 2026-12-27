use super::*;

fn pair(view: &mut VisualTestContext, app: &Entity<HeronApp>) -> (String, String) {
    view.simulate_resize(size(px(1920.), px(1080.)));
    app.update_in(view, |app, _, cx| {
        app.open_document("papers/fixture.pdf", cx)
    });
    pump_visual_until(view, app, |app| page_loaded(app, 0));
    click(view, "desk-edit-source");
    drag_box(view);
    click(view, "desk-parameter");
    let target = app.read_with(&*view, |app, _| {
        let (_, row) = app
            .editor_visible_layouts
            .iter()
            .find(|(index, _)| *index == 9)
            .unwrap();
        let offset = row.x_for_index(row.text.find("model").unwrap());
        let viewport = app.editor_scroll.bounds();
        point(
            viewport.left() + px(EDITOR_GUTTER_WIDTH + 3.) + offset,
            source_line(app, 10).y,
        )
    });
    view.simulate_click(target, Modifiers::none());
    wait_saved(view, app);
    assert!(view.debug_bounds("desk-actions").is_some());
    assert!(view.debug_bounds("desk-rewire").is_none());
    assert!(view.debug_bounds("desk-disconnect").is_none());
    app.read_with(&*view, |app, _| {
        // The fixture already has a legacy text link on this paper.
        assert_eq!(app.paper_link_count(), 2);
        let id = app.selected_link.clone().unwrap();
        assert_eq!(app.parameter_mark(&id).unwrap().number, 1);
        (id, app.selected_region.clone().unwrap())
    })
}

fn unpair_available(view: &mut VisualTestContext) -> bool {
    if view.debug_bounds("desk-actions").is_none() {
        return false;
    }
    click(view, "desk-actions");
    view.run_until_parked();
    let found = view.debug_bounds("desk-inline-unpair").is_some();
    view.simulate_keystrokes("escape");
    view.run_until_parked();
    found
}

#[gpui::test]
fn numbered_pair_detaches_without_rewiring(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    let (id, region) = pair(view, &app);
    let before = app.read_with(&*view, |app, _| {
        app.session.as_ref().unwrap().registry().clone()
    });
    for (width, height, action_width) in [(1920., 1080., 64.), (960., 640., 32.)] {
        view.simulate_resize(size(px(width), px(height)));
        view.run_until_parked();
        let bar = view.debug_bounds("desk-top-bar").unwrap();
        let actions = view.debug_bounds("desk-actions").unwrap();
        assert_eq!(actions.size, size(px(action_width), px(28.)));
        assert!(
            bar.contains(&actions.center()),
            "{width} × {height}: actions={actions:?}, bar={bar:?}"
        );
        assert!(
            actions.size.width >= px(32.)
                && actions.left() >= px(0.)
                && actions.right() <= px(width)
                && actions.top() >= px(0.)
                && actions.bottom() <= px(height)
                && actions.size.height <= px(28.),
            "{width} × {height}: actions={actions:?}"
        );
    }
    click(view, "desk-unpair");
    wait_saved(view, &app);
    assert!(!unpair_available(view));
    let after = app.read_with(&*view, |app, _| {
        assert_eq!(revision(app), before.state.registry_revision + 1);
        assert_eq!(app.selected_region.as_ref(), Some(&region));
        assert!(app.selected_link.is_none());
        assert_eq!(app.paper_link_count(), 1);
        let file = &app.session.as_ref().unwrap().registry().file;
        assert_eq!(file.regions, before.file.regions);
        assert_eq!(file.code_blocks.len(), 1);
        let removed = before.file.links.iter().find(|link| link.id == id).unwrap();
        assert_eq!(file.code_blocks[0].code, removed.code);
        let mut expected = before.file.links.clone();
        expected.retain(|link| link.id != id);
        assert_eq!(file.links, expected);
        file.clone()
    });
    click(view, "desk-more");
    click(view, "btn-undo");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.selected_link.as_ref(), Some(&id));
        assert_eq!(app.paper_link_count(), 2);
        assert_eq!(app.session.as_ref().unwrap().registry().file, before.file);
    });
    assert!(unpair_available(view));
    click(view, "desk-more");
    click(view, "btn-redo");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.selected_region.as_ref(), Some(&region));
        assert!(app.selected_link.is_none());
        assert_eq!(app.session.as_ref().unwrap().registry().file, after);
    });
}

#[gpui::test]
fn unpair_transfer_waits_for_confirmation(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    let (id, region) = pair(view, &app);
    click(view, "desk-note-edit");
    view.simulate_input("变量说明");
    click(view, "desk-note-save");
    let initial = app.read_with(&*view, |app, _| revision(app));
    click(view, "desk-unpair");
    assert!(view.debug_bounds("desk-wire-transfer").is_some());
    click(view, "desk-wire-cancel");
    app.read_with(&*view, |app, _| {
        assert_eq!(revision(app), initial);
        assert!(app.parameter_mark(&id).is_some());
    });
    click(view, "desk-unpair");
    app.update_in(view, |app, _, cx| app.jump_to_source_line(1, cx));
    view.run_until_parked();
    click(view, "desk-wire-transfer");
    wait_saved(view, &app);
    app.read_with(&*view, |app, _| {
        assert_eq!(revision(app), initial);
        assert!(app.parameter_mark(&id).is_some());
    });
    click(view, "desk-unpair");
    click(view, "desk-wire-transfer");
    wait_saved(view, &app);
    app.read_with(&*view, |app, _| {
        assert_eq!(revision(app), initial + 1, "{}", app.status.message);
        assert_eq!(app.selected_region.as_ref(), Some(&region));
        assert_eq!(app.paper_summaries().next().unwrap().0.summary, "变量说明");
        assert!(app.selected_link.is_none());
    });
}

#[gpui::test]
fn unpair_rechecks_selection_and_source(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let source = fixture.project.join("src/train.py");
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    let (id, _) = pair(view, &app);
    let initial = app.read_with(&*view, |app, _| revision(app));
    app.update_in(view, |app, window, cx| {
        let link = app.page_links().next().unwrap().1;
        let request = app.unpair_request(link).unwrap();
        app.jump_to_source_line(1, cx);
        app.choose_unpair(&request, window, cx);
        assert!(!app.paper_box_active());
        app.editor_marked_range = Some(0..1);
        cx.notify();
    });
    view.run_until_parked();
    assert!(!unpair_available(view));
    app.update_in(view, |app, _, cx| {
        app.editor_marked_range = None;
        app.editor
            .as_mut()
            .unwrap()
            .replace_selection("edit")
            .unwrap();
        cx.notify();
    });
    view.run_until_parked();
    assert!(!unpair_available(view));
    app.update_in(view, |app, _, cx| {
        app.editor.as_mut().unwrap().undo().unwrap();
        app.select_link(&id, cx);
        cx.notify();
    });
    view.run_until_parked();
    fs::write(&source, "outside\n").unwrap();
    click(view, "desk-unpair");
    wait_saved(view, &app);
    app.read_with(&*view, |app, _| {
        assert_eq!(revision(app), initial);
        assert!(app.status.tone == Tone::Warn);
        assert_eq!(app.selected_link.as_ref(), Some(&id));
    });
    assert_eq!(fs::read_to_string(source).unwrap(), "outside\n");
}
