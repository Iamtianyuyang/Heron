use super::*;

#[gpui::test]
fn mcp_inline_ask_keeps_the_draft_out_of_storage_and_does_not_share_parked_views(
    cx: &mut TestAppContext,
) {
    let (_fixture, app, view) = open(cx);
    drag_box(view);
    let before = app.read_with(&*view, |app, _| {
        assert!(app.paper_draft_ready());
        app.session.as_ref().unwrap().registry().clone()
    });
    click(view, "desk-inline-ask");
    assert!(view.debug_bounds("mcp-receipt-input").is_some());
    app.update(view, |app, _| {
        let selection = app.current_selection_snapshot(true).unwrap();
        assert_eq!(selection.theory_ranges.len(), 1);
        let paper = &selection.theory_ranges[0];
        assert_eq!(paper.path, "papers/fixture.pdf");
        assert!(paper.saved_region_id.is_none());
        assert!(selection.links.is_empty() && selection.code_ranges.is_empty());
        app.center_view = CenterView::Settings;
        assert!(app.current_selection_snapshot(true).is_err());
        app.center_view = CenterView::Document;
    });
    click(view, "mcp-collapse");
    assert!(view.debug_bounds("mcp-dock").is_none());
    app.read_with(&*view, |app, _| {
        assert!(app.paper_draft_ready());
        assert_eq!(app.session.as_ref().unwrap().registry(), &before);
    });
}

#[gpui::test]
fn inline_actions_tab_focus_keeps_text_keys_and_escape_restores_focus(cx: &mut TestAppContext) {
    let (_fixture, app, view) = open(cx);
    drag_box(view);
    assert!(view.debug_bounds("desk-inline-actions").is_some());
    assert_eq!(focused_inline_action(&app, view), None);

    view.simulate_keystrokes("tab");
    view.run_until_parked();
    assert_eq!(focused_inline_action(&app, view), Some(0));
    view.simulate_keystrokes("tab");
    view.run_until_parked();
    assert_eq!(focused_inline_action(&app, view), Some(1));
    view.simulate_keystrokes("shift-tab");
    view.run_until_parked();
    assert_eq!(focused_inline_action(&app, view), Some(0));

    view.simulate_keystrokes("x");
    view.run_until_parked();
    assert!(view.debug_bounds("desk-inline-actions").is_some());
    assert_eq!(focused_inline_action(&app, view), Some(0));

    view.simulate_keystrokes("escape");
    view.run_until_parked();
    assert!(view.debug_bounds("desk-inline-actions").is_none());
    app.read_with(&*view, |app, _| {
        assert!(!app.paper_box_active());
        assert!(!app.paper_draft_ready());
        assert!(app.reading_pair.as_ref().unwrap().anchors.draft.is_none());
    });
    view.update(|window, cx| {
        assert!(app.read(cx).root_focus.is_focused(window));
    });
}

#[gpui::test]
fn inline_actions_tab_never_escapes_to_top_bar_buttons(cx: &mut TestAppContext) {
    let (_fixture, app, view) = open(cx);
    drag_box(view);
    assert!(view.debug_bounds("desk-inline-actions").is_some());

    for key in ["tab", "shift-tab"] {
        for _ in 0..12 {
            view.simulate_keystrokes(key);
            view.run_until_parked();
            assert!(
                focused_inline_action(&app, view).is_some(),
                "{key} escaped inline card focus"
            );
            assert!(app.read_with(&*view, |app, _| app.inline_actions_open()));
        }
    }
}

#[gpui::test]
fn inline_actions_activate_the_focused_button_from_enter_or_space(cx: &mut TestAppContext) {
    let (_fixture, app, view) = open(cx);
    for key in ["enter", "space"] {
        drag_box(view);
        let frame = app.read_with(&*view, |app, _| {
            let anchors = &app.reading_pair.as_ref().unwrap().anchors;
            let draft = anchors.draft.unwrap();
            anchors.layout.get().unwrap().rect(draft.start, draft.end)
        });
        right_click(view, frame.center());
        for _ in 0..4 {
            view.simulate_keystrokes("tab");
            view.run_until_parked();
        }
        assert_eq!(focused_inline_action(&app, view), Some(3), "{key}");
        press_key(view, key);
        assert!(view.debug_bounds("desk-inline-actions").is_none(), "{key}");
        app.read_with(&*view, |app, _| {
            assert!(!app.paper_box_active(), "{key}: {}", app.status.message);
        });
    }
}

#[gpui::test]
fn escape_cancels_wire_drag_without_touching_the_selection(cx: &mut TestAppContext) {
    let (_fixture, app, view) = open(cx);
    drag_box(view);
    click(view, "desk-connect");
    wait_saved(view, &app);
    // 无模式：不点顶栏任何按钮，直接压圆点起拖。
    let port = app.read_with(&*view, |app, _| {
        let layout = app
            .reading_pair
            .as_ref()
            .unwrap()
            .anchors
            .layout
            .get()
            .unwrap();
        let frame = paper_frame(app);
        let (_, link, _) = app.page_links().next().unwrap();
        point(frame.right(), app.paper_port(layout, frame, link))
    });
    let rev_before_down = app.read_with(&*view, |app, _| {
        app.session.as_ref().unwrap().state().registry_revision
    });
    view.simulate_mouse_down(port, MouseButton::Left, Modifiers::none());
    let rev_after_down = app.read_with(&*view, |app, _| {
        app.session.as_ref().unwrap().state().registry_revision
    });
    view.simulate_mouse_move(
        port + at(36., 8.),
        Some(MouseButton::Left),
        Modifiers::none(),
    );
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert!(app.wire_drag().is_some());
    });

    view.simulate_keystrokes("escape");
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert!(app.wire_drag().is_none());
        // Esc 只收手势：选中的关联还在，可以直接重拖。
        assert!(app.selected_link.is_some());
    });
    view.simulate_mouse_up(port + at(36., 8.), MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert!(app.wire_drag().is_none());
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            rev_before_down,
            "Esc 取消连线手势后 revision 不应变化：down={rev_after_down} links={} frames={} msg={}",
            app.page_links().count(),
            app.page_frames().count(),
            app.status.message
        );
    });
}

#[gpui::test]
fn pdf_draft_actions_follow_the_box_and_do_not_consume_the_next_drag(cx: &mut TestAppContext) {
    let (_fixture, app, view) = open(cx);
    drag_box(view);
    let frame = app.read_with(&*view, |app, _| {
        let anchors = &app.reading_pair.as_ref().unwrap().anchors;
        let draft = anchors.draft.unwrap();
        anchors.layout.get().unwrap().rect(draft.start, draft.end)
    });
    let menu = draft_actions(view, true);
    assert!(!menu.intersects(&frame));
    assert!((menu.top() - frame.bottom()).abs() <= px(12.));
    right_click(view, frame.center());
    let context = draft_actions(view, true);
    assert!((context.left() - frame.center().x).abs() <= px(12.));
    assert!((context.top() - frame.center().y).abs() <= px(12.));
    view.simulate_keystrokes("escape");
    view.run_until_parked();
    assert!(view.debug_bounds("desk-inline-actions").is_none());
    app.read_with(&*view, |app, _| {
        assert!(!app.paper_box_active());
        assert!(app.reading_pair.as_ref().unwrap().anchors.draft.is_none());
    });
    drag_box(view);
    drag_box(view);
    click(view, "desk-paper-block");
    wait_saved(view, &app);
    let stored = app.read_with(&*view, |app, _| paper_frame(app));
    view.simulate_click(stored.center(), Modifiers::none());
    view.run_until_parked();
    assert!(view.debug_bounds("desk-inline-note").is_some());
    right_click(view, stored.center());
    click(view, "desk-inline-note");
    app.read_with(&*view, |app, _| assert!(app.editing_paper_note()));
}

#[gpui::test]
fn paper_and_code_inline_escape_preserve_selection(cx: &mut TestAppContext) {
    let (_fixture, app, view) = open(cx);
    drag_box(view);
    click(view, "desk-paper-block");
    wait_saved(view, &app);
    let stored = app.read_with(&*view, |app, _| paper_frame(app));
    view.simulate_click(stored.center(), Modifiers::none());
    view.run_until_parked();
    assert!(view.debug_bounds("desk-inline-note").is_some());
    let paper_selection = app.read_with(&*view, |app, _| {
        (app.selected_region.clone(), app.selected_link.clone())
    });
    view.simulate_keystrokes("escape");
    view.run_until_parked();
    assert!(view.debug_bounds("desk-inline-actions").is_none());
    app.read_with(&*view, |app, _| {
        assert_eq!(
            (app.selected_region.clone(), app.selected_link.clone()),
            paper_selection
        );
    });

    app.update_in(view, |app, _, cx| app.jump_to_source_line(4, cx));
    view.run_until_parked();
    click(view, "desk-code-block");
    wait_saved(view, &app);
    let gutter = app.read_with(&*view, |app, _| {
        source_line(app, 4) - at(EDITOR_GUTTER_WIDTH - 4., 0.)
    });
    view.simulate_click(gutter, Modifiers::none());
    view.run_until_parked();
    assert!(view.debug_bounds("desk-inline-remove-code").is_some());
    let code_selection = app.read_with(&*view, |app, _| app.selected_code_id().map(str::to_owned));
    assert!(code_selection.is_some());
    view.simulate_keystrokes("escape");
    view.run_until_parked();
    assert!(view.debug_bounds("desk-inline-actions").is_none());
    app.read_with(&*view, |app, _| {
        assert_eq!(app.selected_code_id(), code_selection.as_deref());
    });
}

#[gpui::test]
fn draft_scroll_restores_toolbar_and_multiline_context_connects_once(cx: &mut TestAppContext) {
    let (_fixture, app, view) = open(cx);
    drag_box(view);
    draft_actions(view, true);
    let (start, end) = app.read_with(&*view, |app, _| {
        (source_line(app, 3), source_line(app, 7) + at(20., 0.))
    });
    view.simulate_event(gpui::ScrollEvent {
        position: start,
        delta: gpui::ScrollDelta::Pixels(point(px(0.), px(36.))),
        modifiers: Modifiers::none(),
        touch_phase: gpui::TouchPhase::Moved,
        source: gpui::ScrollSource::Pointer,
    });
    view.run_until_parked();
    draft_actions(view, false);
    view.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    view.simulate_mouse_move(end, Some(MouseButton::Left), Modifiers::none());
    view.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    let expected = app.read_with(&*view, |app, _| app.active_code_anchor().unwrap());
    assert!(expected.end > expected.start);
    right_click(view, start + at(0., EDITOR_LINE_HEIGHT));
    let menu = view.debug_bounds("desk-inline-actions").unwrap();
    assert!(view.debug_bounds("desk-draft-fallback").is_none());
    assert!(view
        .debug_bounds("desk-connect")
        .unwrap()
        .is_contained_within(&menu));
    click(view, "desk-connect");
    wait_saved(view, &app);
    app.read_with(&*view, |app, _| {
        assert_eq!(revision(app), 2, "{}", app.status.message);
        assert_eq!(app.page_links().count(), 1);
        assert_eq!(app.page_links().next().unwrap().1.code, expected);
    });
}

#[gpui::test]
fn code_actions_hide_on_scroll_and_reject_a_changed_selection(cx: &mut TestAppContext) {
    let (_fixture, app, view) = open(cx);
    let position = app.read_with(&*view, |app, _| source_line(app, 10));
    right_click(view, position);
    assert!(view.debug_bounds("desk-inline-save-code").is_some());
    view.simulate_event(gpui::ScrollEvent {
        position,
        delta: gpui::ScrollDelta::Pixels(point(px(0.), px(36.))),
        modifiers: Modifiers::none(),
        touch_phase: gpui::TouchPhase::Moved,
        source: gpui::ScrollSource::Pointer,
    });
    view.run_until_parked();
    assert!(view.debug_bounds("desk-inline-actions").is_none());
    right_click(view, position);
    let save = view.debug_bounds("desk-inline-save-code").unwrap();
    let before = app.update_in(view, |app, _, _| {
        let editor = app.editor.as_mut().unwrap();
        editor
            .set_selection(TextRange::cursor(Position::default()))
            .unwrap();
        revision(app)
    });
    view.simulate_click(save.center(), Modifiers::none());
    wait_saved(view, &app);
    app.read_with(&*view, |app, _| assert_eq!(revision(app), before));
}

#[gpui::test]
fn shared_endpoints_cycle_in_place_and_disconnect_only_the_chosen_wire(cx: &mut TestAppContext) {
    let (_fixture, app, view) = open(cx);
    let origin = view.debug_bounds("pdf-page").unwrap().origin;
    let regions = [120., 280.].map(|top| {
        let start = origin + at(110., top);
        let end = start + at(170., 60.);
        view.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
        view.simulate_mouse_move(end, Some(MouseButton::Left), Modifiers::none());
        view.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
        view.run_until_parked();
        click(view, "desk-paper-block");
        wait_saved(view, &app);
        app.read_with(&*view, |app, _| app.selected_region.clone().unwrap())
    });
    let blocks = [3, 7].map(|line| {
        app.update_in(view, |app, _, cx| app.jump_to_source_line(line, cx));
        view.run_until_parked();
        click(view, "desk-code-block");
        wait_saved(view, &app);
        app.read_with(&*view, |app, _| app.selected_code_id().unwrap().to_owned())
    });
    for (paper, code) in [(0, 0), (0, 1), (1, 0)] {
        app.update_in(view, |app, _, cx| {
            app.connect_blocks(&regions[paper], &blocks[code], cx)
        });
        wait_saved(view, &app);
    }
    let (before, gutter) = app.read_with(&*view, |app, _| {
        assert_eq!(app.page_links().count(), 3, "{}", app.status.message);
        let gutter = source_line(app, 3) - at(EDITOR_GUTTER_WIDTH - 4., 0.);
        (revision(app), gutter)
    });
    for position in [origin + at(180., 145.), gutter] {
        right_click(view, position);
        let bounds = view.debug_bounds("desk-inline-actions").unwrap();
        let first = app.read_with(&*view, |app, _| app.selected_link.clone().unwrap());
        click(view, "desk-inline-cycle");
        assert_eq!(view.debug_bounds("desk-inline-actions"), Some(bounds));
        app.read_with(&*view, |app, _| {
            assert_ne!(app.selected_link.as_ref(), Some(&first));
            assert_eq!(revision(app), before);
            assert_eq!(app.page_links().count(), 3);
        });
    }
    let selected = app.read_with(&*view, |app, _| app.selected_link.clone().unwrap());
    click(view, "desk-inline-disconnect");
    wait_saved(view, &app);
    app.read_with(&*view, |app, _| {
        assert_eq!(revision(app), before + 1, "{}", app.status.message);
        assert_eq!(app.page_links().count(), 2);
        assert!(app.page_links().all(|(_, link, _)| link.id != selected));
    });
}

#[gpui::test]
fn wire_context_uses_the_clicked_wire_and_waits_for_an_explicit_action(cx: &mut TestAppContext) {
    let (_fixture, app, view) = open(cx);
    drag_box(view);
    click(view, "desk-connect");
    wait_saved(view, &app);
    let (id, before) = app.read_with(&*view, |app, _| {
        let (_, link, _) = app.page_links().next().unwrap();
        (link.id.clone(), revision(app))
    });
    let position = painted_point(&app, view, &id);
    app.update_in(view, |app, _, cx| {
        assert!(app.clear_block_selection(cx));
    });
    view.run_until_parked();
    let after_clear = app.read_with(&*view, |app, _| revision(app));
    assert_eq!(after_clear, before);

    right_click(view, position);
    assert!(view.debug_bounds("desk-inline-actions").is_some());
    assert!(view.debug_bounds("desk-inline-note").is_some());
    assert!(view.debug_bounds("desk-inline-disconnect").is_some());
    assert!(view.debug_bounds("desk-inline-sticky").is_none());
    assert!(view.debug_bounds("desk-inline-direction").is_none());
    let note = view.debug_bounds("desk-inline-note").unwrap();
    let separator = view.debug_bounds("desk-inline-actions-separator").unwrap();
    let disconnect = view.debug_bounds("desk-inline-disconnect").unwrap();
    assert!(note.bottom() <= separator.top(), "{note:?} {separator:?}");
    assert!(
        separator.bottom() <= disconnect.top(),
        "{separator:?} {disconnect:?}"
    );
    app.read_with(&*view, |app, _| {
        assert_eq!(app.selected_link.as_deref(), Some(id.as_str()));
        assert_eq!(revision(app), after_clear);
        assert_eq!(app.page_links().count(), 1);
    });

    view.simulate_keystrokes("escape");
    view.run_until_parked();
    assert!(view.debug_bounds("desk-inline-actions").is_none());
    app.read_with(&*view, |app, _| {
        assert_eq!(revision(app), after_clear);
        assert_eq!(app.page_links().count(), 1);
    });

    right_click(view, position);
    click(view, "desk-inline-disconnect");
    wait_saved(view, &app);
    app.read_with(&*view, |app, _| {
        assert_eq!(revision(app), after_clear + 1, "{}", app.status.message);
        assert_eq!(app.page_links().count(), 0);
    });
}

#[gpui::test]
fn code_removal_is_hidden_while_linked_and_returns_after_disconnect(cx: &mut TestAppContext) {
    let (_fixture, app, view) = open(cx);
    drag_box(view);
    click(view, "desk-paper-block");
    wait_saved(view, &app);
    let region = app.read_with(&*view, |app, _| app.selected_region.clone().unwrap());
    app.update_in(view, |app, _, cx| app.jump_to_source_line(4, cx));
    view.run_until_parked();
    click(view, "desk-code-block");
    wait_saved(view, &app);
    let (code, position, before) = app.read_with(&*view, |app, _| {
        let code = app.session.as_ref().unwrap().registry().file.code_blocks[0]
            .id
            .clone();
        (code, source_line(app, 4), revision(app))
    });
    app.update_in(view, |app, _, cx| app.connect_blocks(&region, &code, cx));
    wait_saved(view, &app);
    let linked_revision = app.read_with(&*view, |app, _| {
        let linked_revision = revision(app);
        assert_eq!(linked_revision, before + 1, "{}", app.status.message);
        linked_revision
    });
    let link = app.read_with(&*view, |app, _| {
        app.page_links().next().unwrap().1.id.clone()
    });

    app.update_in(view, |app, _, cx| {
        app.select_code_block(Some(code.clone()));
        app.show_code_actions(Some(&code), position, true, cx);
    });
    view.run_until_parked();
    assert!(view.debug_bounds("desk-inline-actions").is_some());
    assert!(view.debug_bounds("desk-inline-sticky").is_some());
    assert!(view.debug_bounds("desk-inline-deselect").is_some());
    assert!(
        view.debug_bounds("desk-inline-remove-code").is_none(),
        "linked code block cannot be removed"
    );
    app.read_with(&*view, |app, _| {
        assert_eq!(revision(app), linked_revision);
        assert_eq!(app.page_links().count(), 1);
    });
    view.simulate_keystrokes("escape");
    view.run_until_parked();

    app.update_in(view, |app, window, cx| {
        app.select_link(&link, cx);
        app.choose_wire_command(false, window, cx);
    });
    wait_saved(view, &app);
    app.read_with(&*view, |app, _| {
        assert_eq!(app.page_links().count(), 0);
        assert_eq!(revision(app), linked_revision + 1, "{}", app.status.message);
    });

    app.update_in(view, |app, _, cx| {
        app.select_code_block(Some(code.clone()));
        app.show_code_actions(Some(&code), position, true, cx);
    });
    view.run_until_parked();
    assert!(view.debug_bounds("desk-inline-remove-code").is_some());
    let before_remove = app.read_with(&*view, |app, _| revision(app));
    click(view, "desk-inline-remove-code");
    wait_saved(view, &app);
    app.read_with(&*view, |app, _| {
        assert_eq!(revision(app), before_remove + 1, "{}", app.status.message);
        assert!(app
            .session
            .as_ref()
            .unwrap()
            .registry()
            .file
            .code_blocks
            .is_empty());
    });
}
