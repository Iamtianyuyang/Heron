use super::*;

#[gpui::test]
fn docked_inspector_keeps_the_note_and_shifted_frame_grip_across_reopen(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    click(view, "desk-toggle-inspector");
    let page = view.debug_bounds("pdf-page").unwrap();
    let start = page.origin + point(px(238.), px(121.));
    let end = start + point(px(306.), px(150.));
    view.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    view.simulate_mouse_move(end, Some(MouseButton::Left), Modifiers::none());
    view.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    let (id, card) = annotate_frame(&app, view);
    clear_title(&app, view);
    grip(view, card);
    view.simulate_keystrokes("down shift-down");
    view.run_until_parked();

    let state = |app: &HeronApp, _: &gpui::App| {
        assert!(page_loaded(app, 0));
        assert_eq!(app.selected_link.as_ref(), Some(&id));
        let (area, link, _) = app.page_links().find(|(_, link, _)| link.id == id).unwrap();
        assert_eq!(area.page, 1);
        assert!(link.region_id.is_some());
        assert_eq!(app.selected_region, link.region_id);
        let session = app.session.as_ref().unwrap();
        let note = session.margin_position(PAPER, &position_key(&id)).unwrap();
        (
            area.clone(),
            note.clone(),
            session.state().registry_revision,
        )
    };
    let saved = app.read_with(&*view, state);
    assert_eq!(saved.2, 5);
    let probe = |app: &Entity<HeronApp>, view: &mut VisualTestContext| {
        assert!(view.debug_bounds("desk-pair-inspector").is_some());
        let page = view.debug_bounds("pdf-page").unwrap();
        let paper = app.read_with(&*view, |app, _| {
            f32::from(app.reading_pair.as_ref().unwrap().paper_pane_width())
        });
        assert!(
            (f32::from(page.size.width) - (paper - 2. * crate::app::design::tokens::PAGE_PAD))
                .abs()
                <= 2.,
            "page {}px must fill the {paper}px paper pane",
            f32::from(page.size.width)
        );
        assert_eq!(app.read_with(&*view, state), saved);
        let note = view.debug_bounds(card).unwrap();
        let origin = layout::saved_origin(&saved.1);
        assert!((note.left() - page.left() - page.size.width * origin.x).abs() <= px(1.));
        assert!((note.top() - page.top() - page.size.height * origin.y).abs() <= px(1.));
        let frame = layout::frame(page, &saved.0);
        // 笔记卡宽度随页面收窄而变窄，不能再用「覆盖 frame 中心」来判定；
        // 语义是「卡片左缘对齐 frame 左缘，垂直跨度从 frame 上方 32px 到其顶边下方 8px」。
        let band = frame.top() - px(8.);
        assert!(
            (note.left() - frame.left()).abs() <= px(1.),
            "note {note:?}"
        );
        assert!(
            note.top() <= band && band < note.bottom(),
            "note {note:?} must sit over the frame top band {frame:?}"
        );
        let moved = begin_drag(view, card);
        app.read_with(&*view, |app, _| {
            assert!(app.reading_pair.as_ref().unwrap().margins.dragging());
            assert!(app.frame_editor_cache().is_none());
        });
        view.simulate_keystrokes("escape");
        view.simulate_mouse_up(moved, MouseButton::Left, Modifiers::none());
        view.run_until_parked();
        assert_eq!(view.debug_bounds(card), Some(note));

        let handle = view.update(|window, cx| app.read(cx).painted_move_grip(window));
        assert!(!note.dilate(px(3.)).contains(&handle));
        let moved = handle + point(px(16.), px(12.));
        view.simulate_mouse_move(handle, None, Modifiers::none());
        view.simulate_mouse_down(handle, MouseButton::Left, Modifiers::none());
        view.simulate_mouse_move(moved, Some(MouseButton::Left), Modifiers::none());
        view.run_until_parked();
        assert!(app.read_with(&*view, |app, _| app.frame_editor_cache().is_some()));
        let preview = app.read_with(&*view, state).0;
        assert!(preview.left > saved.0.left && preview.top > saved.0.top);
        assert_eq!(view.debug_bounds(card), Some(note));
        view.simulate_keystrokes("escape");
        view.simulate_mouse_up(moved, MouseButton::Left, Modifiers::none());
        view.run_until_parked();
        assert_eq!(app.read_with(&*view, state), saved);
        assert_eq!(view.debug_bounds(card), Some(note));
        note
    };
    let both = probe(&app, view);
    click(view, "desk-toggle-sidebar");
    let right = probe(&app, view);
    app.update_in(view, |app, _, _| {
        app.session.take().unwrap().close().unwrap()
    });
    let (app, view) = cx.add_window_view(move |_, cx| {
        HeronApp::new(Some(fixture.project.clone()), fixture.data.clone(), cx)
    });
    view.simulate_resize(size(px(1920.), px(1080.)));
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    assert!(view.debug_bounds("desk-pair-inspector").is_none());
    let page = view.debug_bounds("pdf-page").unwrap();
    let paper = app.read_with(&*view, |app, _| {
        f32::from(app.reading_pair.as_ref().unwrap().paper_pane_width())
    });
    assert!(
        (f32::from(page.size.width) - (paper - 2. * crate::app::design::tokens::PAGE_PAD)).abs()
            <= 2.,
        "page {}px must fill the {paper}px paper pane",
        f32::from(page.size.width)
    );
    click(view, "desk-toggle-inspector");
    assert_eq!(probe(&app, view), right);
    click(view, "desk-toggle-sidebar");
    assert_eq!(probe(&app, view), both);
}
