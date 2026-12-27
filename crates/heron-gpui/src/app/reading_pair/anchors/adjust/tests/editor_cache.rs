use super::*;

#[cfg(debug_assertions)]
#[gpui::test]
fn frame_drag_probe_distinguishes_replay_rows_and_rebuild(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view) = nested_frames(cx, &fixture);
    let page = view.debug_bounds("pdf-page").unwrap().origin;
    view.simulate_click(page + at(134., 190.), Modifiers::none());
    let grip = page + at(255., 107.);
    let start = grip + at(10., 20.);
    drag(view, grip, start);
    let probe = app.update_in(view, |app, _, cx| {
        let anchors = &mut app.reading_pair.as_mut().unwrap().anchors;
        let Phase::Dragging(drag) = &mut anchors.adjustment.as_mut().unwrap().phase else {
            panic!("expected active frame drag");
        };
        let probe = drag.editor.test_probe();
        cx.notify();
        probe
    });
    view.run_until_parked();
    assert_eq!(probe.new_layer.get(), 1);
    assert_eq!(probe.row_builds.get(), 1);
    let fresh = probe.fresh_paints.get();
    assert!(fresh > 0);
    let replays = probe.replays.get();
    let hits = probe.row_hits.get();
    let end = start + at(3., 3.);
    view.simulate_mouse_move(end, Some(MouseButton::Left), Modifiers::none());
    view.run_until_parked();
    assert!(probe.moves.get() > 0 && probe.roots.get() > 0);
    assert!(probe.same_layer.get() > 0 && probe.replays.get() > replays);
    assert_eq!(probe.fresh_paints.get(), fresh);
    assert_eq!(probe.row_hits.get(), hits);
    let port_requests = probe.port_cached.get();
    let port_builds = probe.port_builds.get();
    assert!(port_builds > 0);
    app.update_in(view, |_, window, _| window.refresh());
    view.run_until_parked();
    assert!(probe.port_cached.get() > port_requests);
    assert_eq!(probe.port_builds.get(), port_builds);
    app.read_with(&*view, |app, _| app.assert_drag_ports_match(3, 2));
    assert!(probe.row_hits.get() > hits && probe.fresh_paints.get() > fresh);
    assert_eq!(probe.row_builds.get(), 1);
    app.update_in(view, |app, _, cx| {
        app.editor
            .as_mut()
            .unwrap()
            .set_selection_utf16(0..3)
            .unwrap();
        cx.notify();
    });
    view.run_until_parked();
    assert_eq!(probe.new_layer.get(), 2);
    assert_eq!(probe.row_builds.get(), 2);
    assert_eq!(probe.row_paints.get(), probe.fresh_paints.get());
    assert_eq!(probe.layer_renders.get(), probe.row_paints.get());
    assert_eq!(probe.wire_direct.get(), probe.wire_paints.get());
    assert!(probe.wire_direct.get() > 0);
    app.update_in(view, |app, _, cx| {
        app.editor_marked_range = Some(0..3);
        cx.notify();
    });
    view.run_until_parked();
    assert!(probe.live.get() > 0);
    app.update_in(view, |app, _, _| app.editor_marked_range = None);
    view.simulate_keystrokes("escape");
    release(view, end);
    app.read_with(&*view, |app, _| assert!(app.frame_editor_cache().is_none()));
}

#[gpui::test]
fn frame_drag_reuses_prepared_lines_on_full_refresh(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view) = nested_frames(cx, &fixture);
    let page = view.debug_bounds("pdf-page").unwrap().origin;
    view.simulate_click(page + at(134., 190.), Modifiers::none());
    let grip = page + at(255., 107.);
    let start = grip + at(10., 20.);
    drag(view, grip, start);
    let stats = |view: &VisualTestContext| {
        app.read_with(view, |app, cx| {
            let cache = app.frame_editor_cache()?;
            Some((cache.stats(cx)?, cache.line_counts(cx)?))
        })
    };
    let ((initial, renders), (preparations, paints)) = stats(view).unwrap();
    assert_eq!(preparations, 1);
    assert!(paints > 0);
    for step in 1..=3 {
        app.update_in(view, |_, window, _| window.refresh());
        view.run_until_parked();
        let ((layer, rendered), (prepared, painted)) = stats(view).unwrap();
        assert_eq!(layer, initial);
        assert!(rendered >= renders + step);
        assert_eq!(prepared, preparations);
        assert!(painted >= paints + step);
    }
    app.update_in(view, |app, window, _| {
        app.editor
            .as_mut()
            .unwrap()
            .set_selection_utf16(0..3)
            .unwrap();
        window.refresh();
    });
    view.run_until_parked();
    let ((changed, _), (prepared, painted)) = stats(view).unwrap();
    assert_ne!(changed, initial);
    assert_eq!(prepared, 1);
    assert!(painted > 0);
    view.simulate_keystrokes("escape");
    release(view, start);
    assert!(stats(view).is_none());
    drag(view, grip, start);
    let ((next, _), (prepared, _)) = stats(view).unwrap();
    assert_ne!(next, changed);
    assert_eq!(prepared, 1);
    release(view, start);
    app.read_with(&*view, |app, _| assert!(app.frame_editor_cache().is_none()));
}

#[gpui::test]
fn frame_drag_replays_only_stable_source_and_restores_first_input(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view) = nested_frames(cx, &fixture);
    let page = view.debug_bounds("pdf-page").unwrap().origin;
    view.simulate_click(page + at(134., 190.), Modifiers::none());
    let grip = page + at(255., 107.);
    let start = grip + at(10., 20.);
    drag(view, grip, start);
    let stats = |view: &VisualTestContext| {
        app.read_with(view, |app, cx| app.frame_editor_cache()?.stats(cx))
    };
    let initial = stats(view).expect("first complete source render");
    assert!(initial.1 > 0);
    let before = app.read_with(&*view, |app, _| boxes(app));
    for step in 1..=8 {
        view.simulate_mouse_move(
            start + at(step as f32, step as f32),
            Some(MouseButton::Left),
            Modifiers::none(),
        );
        assert_eq!(stats(view), Some(initial));
    }
    app.update_in(view, |app, _, cx| {
        for (prior, current) in before.iter().zip(boxes(app)) {
            assert!(current.1.top > prior.1.top);
        }
        app.editor
            .as_mut()
            .unwrap()
            .set_selection_utf16(0..3)
            .unwrap();
        cx.notify();
    });
    view.run_until_parked();
    let changed = stats(view).expect("changed selection rendered");
    assert_ne!(changed.0, initial.0);
    assert!(changed.1 > 0);
    app.update_in(view, |app, _, cx| {
        app.editor_marked_range = Some(0..3);
        cx.notify();
    });
    view.run_until_parked();
    assert!(stats(view).is_none());
    app.update_in(view, |app, _, cx| {
        app.editor_marked_range = None;
        cx.notify();
    });
    view.run_until_parked();
    assert!(stats(view).is_some());
    view.simulate_keystrokes("escape");
    release(view, start + at(8., 8.));
    app.read_with(&*view, |app, _| assert!(app.frame_editor_cache().is_none()));
    let editor = view.debug_bounds("editor-scroll").unwrap();
    view.simulate_click(editor.origin + at(72., 14.), Modifiers::none());
    view.simulate_input("Z");
    app.read_with(&*view, |app, _| {
        assert!(app.editor.as_ref().unwrap().text().contains('Z'));
        assert!(app
            .editor_visible_layouts
            .iter()
            .any(|(_, layout)| layout.text.contains('Z')));
    });
}
