use super::*;

fn open(
    cx: &mut TestAppContext,
) -> (
    crate::app::tests::Fixture,
    Entity<HeronApp>,
    &mut VisualTestContext,
) {
    let fixture = setup_pdf_project(false);
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    app.update_in(view, |app, _, cx| {
        app.open_document("papers/fixture.pdf", cx)
    });
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    click(view, "desk-edit-source");
    (fixture, app, view)
}

fn right_click(view: &mut VisualTestContext, position: Point<Pixels>) {
    view.simulate_mouse_down(position, MouseButton::Right, Modifiers::none());
    view.simulate_mouse_up(position, MouseButton::Right, Modifiers::none());
    view.run_until_parked();
}

fn focused_inline_action(app: &Entity<HeronApp>, view: &mut VisualTestContext) -> Option<usize> {
    view.update(|window, cx| {
        let app = app.read(cx);
        let menu = app.reading_pair.as_ref()?.anchors.blocks.actions.as_ref()?;
        (0..8).find(|index| {
            menu.focus(*index)
                .is_some_and(|focus| focus.is_focused(window))
        })
    })
}

fn press_key(view: &mut VisualTestContext, key: &'static str) {
    let keystroke = gpui::Keystroke::parse(key).unwrap();
    view.simulate_event(gpui::KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    view.simulate_event(gpui::KeyUpEvent { keystroke });
    view.run_until_parked();
}

fn draft_actions(view: &mut VisualTestContext, inline: bool) -> Bounds<Pixels> {
    let menu = view.debug_bounds("desk-inline-actions");
    let fallback = view.debug_bounds("desk-draft-fallback");
    assert_eq!(menu.is_some(), inline);
    assert_eq!(fallback.is_some(), !inline);
    let panel = menu.or(fallback).unwrap();
    for selector in [
        "desk-paper-block",
        "desk-connect",
        "desk-parameter",
        "desk-cancel",
    ] {
        let bounds = view.debug_bounds(selector).unwrap();
        assert!(
            bounds.left() >= panel.left()
                && bounds.top() >= panel.top()
                && bounds.right() <= panel.right()
                && bounds.bottom() <= panel.bottom(),
            "{selector}: {bounds:?} outside {panel:?}"
        );
        assert!(
            bounds.size.width >= px(30.) && bounds.size.height >= px(28.),
            "{selector}: {bounds:?}"
        );
    }
    panel
}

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

fn painted_point(app: &Entity<HeronApp>, view: &mut VisualTestContext, id: &str) -> Point<Pixels> {
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        let anchors = &app.reading_pair.as_ref().unwrap().anchors;
        let routes = anchors.blocks.painted_routes.borrow();
        let route = routes
            .get(id)
            .unwrap_or_else(|| panic!("wire was not painted: {id}"));
        [64, 56, 72, 48, 80, 40, 84, 36, 88, 32, 92, 28]
            .into_iter()
            .find_map(|step| route.at(step as f32 / 100.))
            .unwrap_or_else(|| panic!("wire has no visible interior sample: {id}"))
    })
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

fn distinct_wire_point(
    app: &Entity<HeronApp>,
    view: &mut VisualTestContext,
    id: &str,
) -> Point<Pixels> {
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        let anchors = &app.reading_pair.as_ref().unwrap().anchors;
        let routes = anchors.blocks.painted_routes.borrow();
        let route = routes
            .get(id)
            .unwrap_or_else(|| panic!("not painted: {id}"));
        (12..=88)
            .filter_map(|step| route.at(step as f32 / 100.))
            .find(|position| {
                routes.iter().all(|(other, route)| {
                    other.as_str() == id || route.distance(*position, 6.) > 6.
                })
            })
            .unwrap_or_else(|| panic!("no distinct wire sample: {id}"))
    })
}

#[gpui::test]
fn shared_wire_context_only_disconnects_the_clicked_wire(cx: &mut TestAppContext) {
    let (_fixture, app, view) = open(cx);
    drag_box(view);
    click(view, "desk-paper-block");
    wait_saved(view, &app);
    let region = app.read_with(&*view, |app, _| app.selected_region.clone().unwrap());
    let mut codes = Vec::new();
    for line in [3, 7] {
        app.update_in(view, |app, _, cx| app.jump_to_source_line(line, cx));
        view.run_until_parked();
        click(view, "desk-code-block");
        wait_saved(view, &app);
        let id = app.read_with(&*view, |app, _| app.selected_code_id().unwrap().to_owned());
        codes.push(id);
    }
    for code in &codes {
        app.update_in(view, |app, _, cx| app.connect_blocks(&region, code, cx));
        wait_saved(view, &app);
    }
    let (first, second, before) = app.read_with(&*view, |app, _| {
        let mut links = app.page_links().map(|(_, link, _)| link.id.clone());
        (links.next().unwrap(), links.next().unwrap(), revision(app))
    });
    let position = distinct_wire_point(&app, view, &first);
    right_click(view, position);
    assert!(view.debug_bounds("desk-inline-actions").is_some());
    assert!(view.debug_bounds("desk-inline-cycle").is_some());
    assert!(view.debug_bounds("desk-inline-disconnect").is_some());
    app.read_with(&*view, |app, _| {
        assert_eq!(app.selected_link.as_deref(), Some(first.as_str()));
        assert_eq!(revision(app), before);
        assert_eq!(app.page_links().count(), 2);
    });
    click(view, "desk-inline-disconnect");
    wait_saved(view, &app);
    app.read_with(&*view, |app, _| {
        assert_eq!(revision(app), before + 1, "{}", app.status.message);
        assert_eq!(app.page_links().count(), 1);
        assert_eq!(app.page_links().next().unwrap().1.id, second);
    });
}

#[gpui::test]
fn linked_source_delete_warns_without_side_effects_until_disconnected(cx: &mut TestAppContext) {
    let (fixture, app, view) = open(cx);
    drag_box(view);
    click(view, "desk-paper-block");
    wait_saved(view, &app);
    let region = app.read_with(&*view, |app, _| app.selected_region.clone().unwrap());
    app.update_in(view, |app, _, cx| app.jump_to_source_line(4, cx));
    view.run_until_parked();
    click(view, "desk-code-block");
    wait_saved(view, &app);
    let code = app.read_with(&*view, |app, _| app.selected_code_id().unwrap().to_owned());
    app.update_in(view, |app, _, cx| app.connect_blocks(&region, &code, cx));
    wait_saved(view, &app);

    let source = fixture.project.join("src/train.py");
    let source_before = fs::read(&source).unwrap();
    let (link, position, file_before) = app.read_with(&*view, |app, _| {
        let link = app
            .page_links()
            .next()
            .expect("linked code block")
            .1
            .id
            .clone();
        (
            link,
            source_line(app, 4),
            app.session.as_ref().unwrap().registry().file.clone(),
        )
    });

    right_click(view, position);
    assert!(view.debug_bounds("desk-inline-actions").is_some());
    assert!(view.debug_bounds("desk-inline-note").is_some());
    assert!(view.debug_bounds("desk-inline-disconnect").is_some());
    assert!(view.debug_bounds("desk-inline-remove-code").is_none());
    app.read_with(&*view, |app, _| {
        assert_eq!(app.selected_link.as_deref(), Some(link.as_str()));
        assert_eq!(app.selected_region.as_deref(), Some(region.as_str()));
        assert_eq!(
            app.selected_source_code_link_id(),
            Some(link.as_str()),
            "the real source context selection must identify the linked end"
        );
        assert_eq!(app.selected_code_id(), None);
    });

    view.simulate_keystrokes("escape");
    view.run_until_parked();
    assert!(view.debug_bounds("desk-inline-actions").is_none());
    view.update(|window, cx| {
        assert!(
            app.read(cx).root_focus.is_focused(window),
            "closing the code menu must leave workspace-root focus intact"
        );
    });
    let selection_before = app.read_with(&*view, |app, _| app.editor.as_ref().unwrap().selection());

    let before_delete = app.read_with(&*view, |app, _| revision(app));
    view.simulate_keystrokes("delete");
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert_eq!(revision(app), before_delete);
        assert_eq!(app.session.as_ref().unwrap().registry().file, file_before);
        assert!(app.status.tone == Tone::Warn);
        assert_eq!(
            app.status.message,
            "此代码块仍有关联，请先断开连线或解除参数配对。"
        );
        assert_eq!(app.selected_link.as_deref(), Some(link.as_str()));
        assert_eq!(app.selected_region.as_deref(), Some(region.as_str()));
        assert_eq!(app.selected_source_code_link_id(), Some(link.as_str()));
        assert_eq!(app.selected_code_id(), None);
        assert_eq!(app.editor.as_ref().unwrap().selection(), selection_before);
    });
    assert_eq!(fs::read(&source).unwrap(), source_before);

    view.simulate_keystrokes("backspace");
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert!(app.status.tone == Tone::Warn);
        assert_eq!(
            app.status.message,
            "此代码块仍有关联，请先断开连线或解除参数配对。"
        );
        assert_eq!(revision(app), before_delete);
        assert_eq!(app.session.as_ref().unwrap().registry().file, file_before);
        assert_eq!(app.selected_source_code_link_id(), Some(link.as_str()));
        assert_eq!(app.editor.as_ref().unwrap().selection(), selection_before);
    });
    assert_eq!(fs::read(&source).unwrap(), source_before);

    let sentinel = "边界检查".to_string();
    app.update_in(view, |app, window, cx| {
        app.status = Status {
            tone: Tone::Info,
            message: sentinel.clone(),
        };
        app.editor
            .as_mut()
            .unwrap()
            .set_selection(TextRange::cursor(Position { line: 0, column: 0 }))
            .unwrap();
        window.focus(&app.editor_focus, cx);
    });
    view.simulate_keystrokes("backspace");
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert!(app.status.tone == Tone::Info);
        assert_eq!(app.status.message, sentinel);
        assert_eq!(revision(app), before_delete);
        assert_eq!(app.session.as_ref().unwrap().registry().file, file_before);
        assert_eq!(app.selected_source_code_link_id(), Some(link.as_str()));
    });
    assert_eq!(fs::read(&source).unwrap(), source_before);

    let selected_text = TextRange {
        start: Position { line: 0, column: 0 },
        end: Position { line: 0, column: 1 },
    };
    app.update_in(view, |app, window, cx| {
        app.status = Status {
            tone: Tone::Info,
            message: sentinel.clone(),
        };
        app.editor
            .as_mut()
            .unwrap()
            .set_selection(selected_text)
            .unwrap();
        window.focus(&app.root_focus, cx);
    });
    view.simulate_keystrokes("delete");
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert!(app.status.tone == Tone::Info);
        assert_eq!(app.status.message, sentinel);
        assert_eq!(revision(app), before_delete);
        assert_eq!(app.session.as_ref().unwrap().registry().file, file_before);
        assert_eq!(app.editor.as_ref().unwrap().selection(), selected_text);
        assert_eq!(app.selected_source_code_link_id(), Some(link.as_str()));
    });
    assert_eq!(fs::read(&source).unwrap(), source_before);

    right_click(view, position);
    assert!(view.debug_bounds("desk-inline-disconnect").is_some());
    click(view, "desk-inline-disconnect");
    wait_saved(view, &app);
    app.read_with(&*view, |app, _| {
        assert_eq!(app.page_links().count(), 0, "{}", app.status.message);
        assert_eq!(revision(app), before_delete + 1);
        assert_eq!(app.selected_source_code_link_id(), None);
    });

    right_click(view, position);
    assert!(view.debug_bounds("desk-inline-remove-code").is_some());
    click(view, "desk-inline-remove-code");
    wait_saved(view, &app);
    app.read_with(&*view, |app, _| {
        assert!(
            app.session
                .as_ref()
                .unwrap()
                .registry()
                .file
                .code_blocks
                .iter()
                .all(|block| block.id != code),
            "the disconnected code block should now be removable"
        );
        assert_eq!(revision(app), before_delete + 2);
    });
    assert_eq!(fs::read(&source).unwrap(), source_before);
}

#[gpui::test]
fn selected_wire_delete_key_disconnects_only_the_wire(cx: &mut TestAppContext) {
    let (_fixture, app, view) = open(cx);
    drag_box(view);
    click(view, "desk-connect");
    wait_saved(view, &app);
    let (id, before, regions_before, blocks_before) = app.read_with(&*view, |app, _| {
        let (_, link, _) = app.page_links().next().unwrap();
        let file = &app.session.as_ref().unwrap().registry().file;
        (
            link.id.clone(),
            revision(app),
            file.regions.len(),
            file.code_blocks.len(),
        )
    });
    let position = painted_point(&app, view, &id);
    app.update_in(view, |app, _, cx| {
        assert!(app.clear_block_selection(cx));
    });
    view.run_until_parked();
    view.simulate_mouse_down(position, MouseButton::Left, Modifiers::none());
    view.simulate_mouse_up(position, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert_eq!(
            app.selected_link.as_deref(),
            Some(id.as_str()),
            "点线没有选中它：{}",
            app.status.message
        );
        assert_eq!(revision(app), before);
    });

    view.simulate_keystrokes("delete");
    view.run_until_parked();
    let after_delete = app.read_with(&*view, |app, _| {
        assert_eq!(app.page_links().count(), 0, "{}", app.status.message);
        assert_eq!(
            app.session.as_ref().unwrap().registry().file.regions.len(),
            regions_before,
            "Delete 连线不许带走框"
        );
        // 断线会把源码那端留成独立代码块，所以这里只要求不减少。
        assert!(
            app.session
                .as_ref()
                .unwrap()
                .registry()
                .file
                .code_blocks
                .len()
                >= blocks_before,
            "Delete 连线把代码块带走了"
        );
        revision(app)
    });
    assert!(after_delete > before, "断线没有进历史时间线");

    click(view, "btn-undo");
    pump_visual_until(view, &app, |app| app.page_links().count() == 1);
    app.read_with(&*view, |app, _| {
        assert_eq!(app.page_links().next().unwrap().1.id, id);
    });
    click(view, "btn-redo");
    pump_visual_until(view, &app, |app| app.page_links().count() == 0);
}

#[gpui::test]
fn ctrl_z_undoes_desk_wire_delete_with_clean_source_and_ctrl_shift_z_redoes(
    cx: &mut TestAppContext,
) {
    let (_fixture, app, view) = open(cx);
    drag_box(view);
    click(view, "desk-connect");
    wait_saved(view, &app);
    let id = app.read_with(&*view, |app, _| {
        assert!(!app.editor.as_ref().unwrap().dirty(), "前置：源码应干净");
        app.page_links().next().unwrap().1.id.clone()
    });
    let position = painted_point(&app, view, &id);
    view.simulate_mouse_down(position, MouseButton::Left, Modifiers::none());
    view.simulate_mouse_up(position, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    assert_eq!(
        app.read_with(&*view, |app, _| app.selected_link.clone()),
        Some(id.clone())
    );

    view.simulate_keystrokes("delete");
    view.run_until_parked();
    assert_eq!(
        app.read_with(&*view, |app, _| app.page_links().count()),
        0,
        "前置：Delete 已断线"
    );

    // 真实按键 Ctrl+Z（源码干净）→ 撤 registry 时间线，断线回退。
    view.simulate_keystrokes("ctrl-z");
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert_eq!(
            app.page_links().count(),
            1,
            "Ctrl+Z 没撤回断线：{}",
            app.status.message
        );
    });

    view.simulate_keystrokes("ctrl-shift-z");
    view.run_until_parked();
    assert_eq!(
        app.read_with(&*view, |app, _| app.page_links().count()),
        0,
        "Ctrl+Shift+Z 没重做断线"
    );
}

#[gpui::test]
fn ctrl_z_undoes_source_text_when_source_dirty_and_focused_without_touching_wire(
    cx: &mut TestAppContext,
) {
    let (_fixture, app, view) = open(cx);
    drag_box(view);
    click(view, "desk-connect");
    wait_saved(view, &app);
    let (original_text, rev_before) = app.read_with(&*view, |app, _| {
        (app.editor.as_ref().unwrap().text(), revision(app))
    });
    app.update_in(view, |app, window, cx| app.focus_source(window, cx));
    view.simulate_keystrokes("q");
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert!(app.editor.as_ref().unwrap().dirty(), "敲键后源码应 dirty")
    });

    view.simulate_keystrokes("ctrl-z");
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert_eq!(
            app.editor.as_ref().unwrap().text(),
            original_text,
            "dirty 时 Ctrl+Z 应撤源码文本"
        );
        assert_eq!(app.page_links().count(), 1, "源码文本撤销不该撤掉连线");
        assert_eq!(revision(app), rev_before, "源码文本撤销不该写 registry");
    });
}

#[gpui::test]
fn saving_source_never_redirects_its_history_to_a_wire(cx: &mut TestAppContext) {
    let (_fixture, app, view) = open(cx);
    drag_box(view);
    click(view, "desk-connect");
    wait_saved(view, &app);
    app.update_in(view, |app, window, cx| app.focus_source(window, cx));
    let original = app.read_with(&*view, |app, _| app.editor.as_ref().unwrap().text());
    // A single edit makes the second undo hit the end of the source history.
    view.simulate_input("#");
    view.simulate_keystrokes("ctrl-z ctrl-shift-z ctrl-s");
    view.run_until_parked();
    let saved = app.read_with(&*view, |app, _| {
        let editor = app.editor.as_ref().unwrap();
        assert_ne!(editor.text(), original);
        assert!(!editor.dirty() && editor.can_undo());
        assert!(matches!(app.status.tone, Tone::EditorSaved));
        editor.text()
    });
    click(view, "desk-more");
    assert!(view.debug_bounds("desk-undo-source").is_some());
    view.simulate_keystrokes("escape");
    click(view, "btn-view-settings");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.center_view, CenterView::Settings);
        assert!(!matches!(app.status.tone, Tone::EditorSaved));
    });
    click(view, "btn-view-document");
    view.simulate_keystrokes("ctrl-z ctrl-z");
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert_eq!(app.editor.as_ref().unwrap().text(), original);
        assert_eq!(app.page_links().count(), 1);
    });
    view.simulate_keystrokes("ctrl-shift-z");
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert_eq!(app.editor.as_ref().unwrap().text(), saved);
        assert_eq!(app.page_links().count(), 1);
    });
}

/// S3b ③：断线不是淡出，是线在 210ms 内回缩进端口（design/s3 §四.2）。
#[gpui::test]
fn deleting_a_wire_retracts_it_into_the_port_within_210ms(cx: &mut TestAppContext) {
    use crate::app::reading_pair::anchors::motion::tests::frame as motion_frame;

    let (_fixture, app, view) = open(cx);
    drag_box(view);
    click(view, "desk-connect");
    wait_saved(view, &app);
    let id = app.read_with(&*view, |app, _| {
        app.page_links().next().unwrap().1.id.clone()
    });
    let position = painted_point(&app, view, &id);
    view.simulate_mouse_down(position, MouseButton::Left, Modifiers::none());
    view.simulate_mouse_up(position, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    view.simulate_keystrokes("delete");
    pump_visual_until(view, &app, |app| app.page_links().count() == 0);

    let started = app.read_with(&*view, |app, _| {
        app.reading_pair
            .as_ref()
            .unwrap()
            .anchors
            .motion
            .retract
            .borrow()
            .as_ref()
            .map(|retract| (retract.outward, retract.route.is_some()))
    });
    assert_eq!(
        started,
        Some((false, true)),
        "断线后应立刻拿起最后一张几何快照开始回缩：{}",
        app.read_with(&*view, |app, _| app.status.message.clone())
    );
    assert!(
        motion_frame(view, 16) > 0,
        "回缩动画必须自己请求下一帧，不能等下一次输入"
    );
    motion_frame(view, 120);
    let midway = app.read_with(&*view, |app, _| {
        app.reading_pair
            .as_ref()
            .unwrap()
            .anchors
            .motion
            .retract
            .borrow()
            .is_some()
    });
    assert!(midway, "210ms 之内回缩动画应仍在跑");
    motion_frame(view, 120);
    let finished = app.read_with(&*view, |app, _| {
        app.reading_pair
            .as_ref()
            .unwrap()
            .anchors
            .motion
            .retract
            .borrow()
            .is_some()
    });
    assert!(!finished, "210ms 之后回缩必须收干净，不留在树上");

    // 撤销方向一致：Ctrl+Z 把线从同一个端口拉出来（design §四.3）。
    // 这里只断言「翻转被记下来了」这一持久事实；动画本身在 motion 的单元测试里
    // 逐拍验证（这里再 pump 一次就会把 210ms 走完，属于测时钟不是测行为）。
    view.simulate_keystrokes("ctrl-z");
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert_eq!(app.page_links().count(), 1, "Ctrl+Z 没把线撤回来");
        assert_eq!(
            app.dropped_wire(),
            Some((id.clone(), true)),
            "撤销要让「这条线回来了」可被动画读到，方向才对得上"
        );
    });
}

/// S3b ④：接缝 ±2px 是分隔条本体的热区，压在穿过的连线之上——chrome 不参与
/// 「端口 > 把手 > 框体 > 空白」的内容命中（design/s3 §六，Designer 已裁）。
#[gpui::test]
fn seam_core_keeps_the_separator_draggable_under_a_crossing_wire(cx: &mut TestAppContext) {
    let (_fixture, app, view) = open(cx);
    drag_box(view);
    click(view, "desk-connect");
    wait_saved(view, &app);
    let id = app.read_with(&*view, |app, _| {
        app.page_links().next().unwrap().1.id.clone()
    });
    let seam = view
        .debug_bounds("desk-split-core")
        .expect("分隔条本体热区必须在")
        .center();
    let crossing = app.read_with(&*view, |app, _| {
        let anchors = &app.reading_pair.as_ref().unwrap().anchors;
        let routes = anchors.blocks.painted_routes.borrow();
        let route = routes
            .get(&id)
            .unwrap_or_else(|| panic!("wire was not painted: {id}"));
        (0..=400)
            .filter_map(|step| route.at(step as f32 / 400.))
            .find(|position| (position.x - seam.x).abs() <= px(1.5))
            .unwrap_or_else(|| panic!("这条线没有穿过接缝，测不到分层"))
    });
    view.simulate_mouse_down(crossing, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert!(
            app.wire_drag().is_none(),
            "接缝上压下去不能变成拖线端点：{}",
            app.status.message
        );
    });
    let moved = crossing + point(px(40.), px(0.));
    view.simulate_mouse_move(moved, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    assert!(
        view.debug_bounds("desk-split-guide").is_some(),
        "接缝 2px 内必须由分隔条接管拖拽"
    );
    view.simulate_mouse_up(moved, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
}

/// S3b ⑤：代码侧行号栏拖选 = 直接框代码（S1 的唯一入口），不用先选文字。
#[gpui::test]
fn gutter_drag_selects_whole_lines_and_offers_the_same_inline_confirm(cx: &mut TestAppContext) {
    let (_fixture, app, view) = open(cx);
    let start = app.read_with(&*view, |app, _| {
        let bounds = app.editor_scroll.bounds();
        point(
            bounds.left() + px(6.),
            bounds.top() + px(EDITOR_TOP_PADDING) + px(EDITOR_LINE_HEIGHT * 0.5),
        )
    });
    let end = start + point(px(0.), px(EDITOR_LINE_HEIGHT * 2.));
    view.simulate_mouse_move(start, None, Modifiers::none());
    view.run_until_parked();
    view.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    view.simulate_mouse_move(end, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    view.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        let range = app.editor.as_ref().unwrap().selection();
        assert_eq!((range.start.line, range.start.column), (0, 0));
        assert_eq!(
            (range.end.line, range.end.column),
            (3, 0),
            "行号栏拖三行应选到第 4 行行首（整行选区）"
        );
    });
    assert!(
        view.debug_bounds("desk-inline-save-code").is_some(),
        "行号栏拖选后应就地给出「建代码块」：不动顶栏，也不再要求先选文字"
    );
    click(view, "desk-inline-save-code");
    wait_saved(view, &app);
    app.read_with(&*view, |app, _| {
        let block = app
            .session
            .as_ref()
            .unwrap()
            .registry()
            .file
            .code_blocks
            .last()
            .expect("gutter drag should create a line box");
        assert_eq!(
            (block.code.start, block.code.end),
            (1, 3),
            "行框必须按 1 起的行号落库"
        );
    });
}
