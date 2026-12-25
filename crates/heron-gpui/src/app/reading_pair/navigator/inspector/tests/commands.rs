use super::*;

fn assert_actions(app: &Entity<HeronApp>, view: &mut VisualTestContext, docked: bool) {
    let bar = view.debug_bounds("desk-top-bar").unwrap();
    let panel = view.debug_bounds("desk-pair-inspector");
    for selector in ["desk-note-edit", "desk-rewire", "desk-disconnect"] {
        assert!(view.debug_bounds(selector).is_none(), "{selector}");
    }
    if docked {
        let container = panel.expect("docked inspector");
        for selector in [
            "pair-inspector-edit",
            "pair-inspector-replace",
            "pair-inspector-disconnect",
        ] {
            let button = view.debug_bounds(selector).unwrap();
            assert_eq!(
                container.intersect(&button),
                button,
                "{selector} {container:?}"
            );
            assert_eq!(button.size.height, px(28.));
        }
        assert!(view.debug_bounds("desk-actions").is_none());
        return;
    }
    for selector in [
        "pair-inspector-edit",
        "pair-inspector-replace",
        "pair-inspector-disconnect",
    ] {
        assert!(view.debug_bounds(selector).is_none(), "{selector}");
    }
    let actions = view
        .debug_bounds("desk-actions")
        .expect("bar fallback entry");
    let tools = view.debug_bounds("desk-paper-tools").unwrap();
    let wire = view.debug_bounds("pdf-mode-wire").unwrap();
    let text = view.debug_bounds("pdf-mode-text").unwrap();
    let mode = view.debug_bounds("pdf-mode-box").unwrap();
    assert!(bar.contains(&actions.center()), "{actions:?} in {bar:?}");
    assert_eq!(actions.size.height, px(28.));
    assert!(tools.intersect(&wire) == wire, "{wire:?} in {tools:?}");
    assert_eq!(text.right() - wire.left(), px(132.));
    assert!(
        mode.right() <= actions.left(),
        "mode={mode:?} actions={actions:?}"
    );
    click(view, "desk-actions");
    view.run_until_parked();
    let menu = view.debug_bounds("desk-inline-actions").unwrap();
    for selector in ["desk-inline-note", "desk-inline-disconnect"] {
        let item = view.debug_bounds(selector).unwrap();
        assert_eq!(menu.intersect(&item), item, "{selector} {menu:?}");
    }
    let replaceable = !app.read_with(&*view, |app, _| app.selected_wire_has_content());
    assert_eq!(
        view.debug_bounds("desk-inline-replace").is_some(),
        replaceable,
        "改接 must follow the wire's content rule"
    );
    if let Some(item) = view.debug_bounds("desk-inline-replace") {
        assert_eq!(menu.intersect(&item), item, "desk-inline-replace {menu:?}");
    }
    view.simulate_keystrokes("escape");
    view.run_until_parked();
    assert!(view.debug_bounds("desk-inline-actions").is_none());
    assert!(view.debug_bounds("desk-actions").is_some());
}

fn inline_actions_reachable(view: &mut VisualTestContext) -> bool {
    if view.debug_bounds("desk-actions").is_none() {
        return false;
    }
    click(view, "desk-actions");
    view.run_until_parked();
    let reachable = view.debug_bounds("desk-inline-actions").is_some();
    if reachable {
        view.simulate_keystrokes("escape");
        view.run_until_parked();
    }
    reachable
}

#[gpui::test]
fn actions_follow_the_visible_dock_and_leave_the_mode_track_in_place(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    connect(view, &app);
    assert_actions(&app, view, true);
    let track = view.debug_bounds("pdf-mode-box").unwrap();
    let card = view.debug_bounds("inspector-summary-surface").unwrap();
    let edit = view.debug_bounds("pair-inspector-edit").unwrap();
    let rows = app.read_with(&*view, |app, _| app.inspector_visible_keys(0..5).len());
    assert!(rows > 0);
    assert_eq!(edit.top() - card.bottom(), px(16.));
    assert_eq!(edit.left(), card.left());
    for height in [720., 900., 1080.] {
        view.simulate_resize(size(px(1920.), px(height)));
        view.run_until_parked();
        let panel = view.debug_bounds("desk-pair-inspector").unwrap();
        let list = view.debug_bounds("pair-inspector-list").unwrap();
        assert_eq!(list.bottom(), panel.bottom());
        assert_eq!(list.size.height, px(37. + 40. * rows as f32));
        assert!(list.top() > edit.bottom());
        assert_eq!(view.debug_bounds("pair-inspector-edit"), Some(edit));
        assert_eq!(view.debug_bounds("inspector-summary-surface"), Some(card));
        assert_eq!(view.debug_bounds("pdf-mode-box"), Some(track));
    }
    let list = view.debug_bounds("pair-inspector-list").unwrap();
    click(view, "desk-toggle-sidebar");
    assert_actions(&app, view, true);
    click(view, "desk-toggle-inspector");
    assert_actions(&app, view, false);
    assert_eq!(view.debug_bounds("pdf-mode-box"), Some(track));
    click(view, "desk-rewire");
    assert!(view.debug_bounds("desk-wire-cancel").is_some());
    click(view, "desk-wire-cancel");
    click(view, "desk-toggle-sidebar");
    assert_actions(&app, view, false);
    click(view, "desk-toggle-inspector");
    for (width, height) in [(1920., 480.), (960., 640.)] {
        view.simulate_resize(size(px(width), px(height)));
        view.run_until_parked();
        assert!(view.debug_bounds("desk-pair-inspector").is_some());
        assert_actions(&app, view, false);
        click(view, "desk-note-edit");
        assert!(view.debug_bounds("desk-note-editor").is_some());
        click(view, "desk-note-cancel");
    }
    view.simulate_resize(size(px(1920.), px(1080.)));
    view.run_until_parked();
    assert_actions(&app, view, true);
    click(view, "pair-inspector-edit");
    let note = "复核推导".repeat(330);
    view.simulate_input(&note);
    click(view, "desk-note-save");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.inspector_details().unwrap().note, note);
    });
    assert_actions(&app, view, true);
    assert!(view.debug_bounds("pair-inspector-copy").is_some());
    let disconnect = view.debug_bounds("pair-inspector-disconnect").unwrap();
    let body = view.debug_bounds("pair-inspector-body").unwrap();
    assert_eq!(disconnect.top() - body.bottom(), px(4.));
    assert_eq!(list.top() - disconnect.bottom(), px(4.));
    let before = view.debug_bounds("pair-inspector-note").unwrap();
    assert!(before.bottom() > body.bottom(), "{before:?} in {body:?}");
    view.simulate_event(gpui::ScrollEvent {
        position: body.center(),
        delta: gpui::ScrollDelta::Pixels(point(px(0.), px(-80.))),
        modifiers: Modifiers::none(),
        touch_phase: gpui::TouchPhase::Moved,
        source: gpui::ScrollSource::Pointer,
    });
    view.run_until_parked();
    assert!(view.debug_bounds("pair-inspector-note").unwrap().top() < before.top());
    assert_eq!(view.debug_bounds("pair-inspector-list"), Some(list));
    assert_eq!(
        view.debug_bounds("pair-inspector-disconnect"),
        Some(disconnect)
    );
    click(view, "pair-inspector-disconnect");
    assert!(view.debug_bounds("desk-wire-transfer").is_some());
    click(view, "desk-wire-cancel");
    view.simulate_resize(size(px(960.), px(640.)));
    view.run_until_parked();
    assert_actions(&app, view, false);
    click(view, "desk-note-edit");
    assert!(view.debug_bounds("desk-note-editor").is_some());
    click(view, "desk-note-cancel");
}

#[gpui::test]
fn changing_action_host_or_target_cancels_a_held_disconnect(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    connect(view, &app);
    let initial = app.read_with(&*view, |app, _| app.selected_link.clone().unwrap());
    let before = view.debug_bounds("pair-inspector-disconnect").unwrap();
    view.simulate_mouse_down(before.center(), MouseButton::Left, Modifiers::none());
    view.simulate_resize(size(px(1920.), px(1000.)));
    view.run_until_parked();
    assert_eq!(view.debug_bounds("pair-inspector-disconnect"), Some(before));
    view.simulate_mouse_up(before.center(), MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    assert_actions(&app, view, true);
    view.simulate_mouse_down(before.center(), MouseButton::Left, Modifiers::none());
    view.simulate_resize(size(px(1840.), px(1000.)));
    view.run_until_parked();
    let down = view.debug_bounds("pair-inspector-disconnect").unwrap();
    assert!(!down.contains(&before.center()));
    view.simulate_mouse_up(down.center(), MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    assert_actions(&app, view, true);
    view.simulate_mouse_down(down.center(), MouseButton::Left, Modifiers::none());
    app.update_in(view, |app, window, cx| {
        app.toggle_pair_inspector(window, cx)
    });
    view.run_until_parked();
    assert_actions(&app, view, false);
    let up = view.debug_bounds("desk-actions").unwrap();
    view.simulate_mouse_up(up.center(), MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    assert!(view.debug_bounds("desk-inline-actions").is_none());
    app.read_with(&*view, |app, _| {
        assert_eq!(app.selected_link.as_ref(), Some(&initial));
        assert!(!app.paper_box_active());
    });
    let (next, revision) = app.update_in(view, |app, _, cx| {
        assert_eq!(app.selected_link.as_ref(), Some(&initial));
        assert!(!app.paper_box_active());
        let mut other = app.page_links().next().unwrap().1.clone();
        other.id = "lnk_second_action_target".into();
        let id = other.id.clone();
        let session = app.session.as_mut().unwrap();
        let mut region = session
            .registry()
            .file
            .regions
            .iter()
            .find(|region| Some(&region.id) == other.region_id.as_ref())
            .unwrap()
            .clone();
        region.id = "reg_second_action_target".into();
        let area = region.theory.area.as_mut().unwrap();
        area.top += 200_000;
        area.bottom += 200_000;
        other.region_id = Some(region.id.clone());
        session.upsert_region(region).unwrap();
        session.upsert_link(other).unwrap();
        cx.notify();
        (id, session.state().registry_revision)
    });
    view.run_until_parked();
    for inline in [true, false] {
        let selector = if inline {
            "desk-inline-disconnect"
        } else {
            "pair-inspector-disconnect"
        };
        let id = if inline { &next } else { &initial };
        if inline {
            click(view, "desk-actions");
        } else {
            click(view, "desk-toggle-inspector");
            assert_actions(&app, view, true);
        }
        view.run_until_parked();
        let button = view.debug_bounds(selector).unwrap();
        view.simulate_mouse_down(button.center(), MouseButton::Left, Modifiers::none());
        app.update_in(view, |app, _, cx| {
            app.select_link(id, cx);
            cx.notify();
        });
        pump_visual_until(view, &app, |app| {
            !app.inspector_loading() && app.located_wire(id)
        });
        view.run_until_parked();
        let release = view.debug_bounds(selector).unwrap_or(button);
        view.simulate_mouse_up(release.center(), MouseButton::Left, Modifiers::none());
        view.run_until_parked();
        app.read_with(&*view, |app, _| {
            assert_eq!(app.selected_link.as_ref(), Some(id));
            assert_eq!(
                app.session.as_ref().unwrap().state().registry_revision,
                revision
            );
            assert!(!app.paper_box_active());
        });
        if view.debug_bounds("desk-inline-actions").is_some() {
            view.simulate_keystrokes("escape");
            view.run_until_parked();
        }
        if !inline {
            click(view, "desk-toggle-inspector");
            view.run_until_parked();
        }
    }
}

#[gpui::test]
fn disabled_or_obscured_actions_cannot_fall_back_to_an_unguarded_click(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    connect(view, &app);
    for docked in [true, false] {
        assert_actions(&app, view, docked);
        let event = app.read_with(&*view, |app, _| app.inspector_event().unwrap());
        click(view, "desk-more");
        assert!(view.debug_bounds("desk-more-menu").is_some());
        for selector in [
            "desk-note-edit",
            "desk-disconnect",
            "desk-rewire",
            "pair-inspector-edit",
            "pair-inspector-disconnect",
            "pair-inspector-replace",
        ] {
            assert!(view.debug_bounds(selector).is_none());
        }
        app.update_in(view, |app, window, cx| {
            for action in [Action::Note, Action::Replace, Action::Disconnect] {
                app.run_toolbar_action(&event, action, window, cx);
                app.run_inspector_action(&event, action, window, cx);
            }
            assert!(!app.paper_box_active() && !app.editing_paper_note());
        });
        view.simulate_keystrokes("escape");
        view.run_until_parked();
        assert_actions(&app, view, docked);
        app.update_in(view, |app, _, cx| {
            app.editor_marked_range = Some(0..1);
            cx.notify();
        });
        view.run_until_parked();
        assert!(view.debug_bounds("desk-note-edit").is_none());
        assert!(view.debug_bounds("pair-inspector-edit").is_none());
        assert!(!inline_actions_reachable(view));
        app.update_in(view, |app, window, cx| {
            for action in [Action::Note, Action::Replace, Action::Disconnect] {
                app.run_toolbar_action(&event, action, window, cx);
                app.run_inspector_action(&event, action, window, cx);
            }
            assert_eq!(app.editor_marked_range, Some(0..1));
            assert!(!app.paper_box_active() && !app.editing_paper_note());
            app.editor_marked_range = None;
            app.document
                .as_mut()
                .unwrap()
                .pdf
                .as_mut()
                .unwrap()
                .highlight_error = Some("选区读取失败".into());
            cx.notify();
        });
        view.run_until_parked();
        assert!(view.debug_bounds("desk-disconnect").is_none());
        assert!(view.debug_bounds("pair-inspector-disconnect").is_none());
        if view.debug_bounds("desk-actions").is_some() {
            click(view, "desk-actions");
            view.run_until_parked();
            assert!(view.debug_bounds("desk-inline-replace").is_none());
            assert!(view.debug_bounds("desk-inline-disconnect").is_none());
            view.simulate_keystrokes("escape");
            view.run_until_parked();
        }
        assert_eq!(view.debug_bounds("pair-inspector-retry").is_some(), docked);
        app.update_in(view, |app, window, cx| {
            let failure = app.inspector_event().unwrap();
            app.run_toolbar_action(&failure, Action::Disconnect, window, cx);
            app.run_inspector_action(&failure, Action::Disconnect, window, cx);
            assert!(!app.paper_box_active());
            app.document
                .as_mut()
                .unwrap()
                .pdf
                .as_mut()
                .unwrap()
                .highlight_error = None;
            cx.notify();
        });
        view.run_until_parked();
        assert_actions(&app, view, docked);
        click(view, "desk-toggle-inspector");
    }
}

#[gpui::test]
fn toolbar_keyboard_rechecks_focus_before_activating(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    connect(view, &app);
    click(view, "desk-toggle-inspector");
    assert_actions(&app, view, false);
    app.update_in(view, |app, window, cx| {
        window.focus(&app.actions_focus, cx);
        cx.notify();
    });
    view.run_until_parked();
    let keystroke = gpui::Keystroke::parse("enter").unwrap();
    view.simulate_event(gpui::KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    view.simulate_keystrokes("tab");
    view.simulate_event(gpui::KeyUpEvent { keystroke });
    view.run_until_parked();
    assert!(view.debug_bounds("desk-inline-actions").is_none());
    app.read_with(&*view, |app, _| {
        assert!(!app.editing_paper_note() && !app.paper_box_active());
    });
    app.update_in(view, |app, window, cx| {
        window.focus(&app.actions_focus, cx);
        cx.notify();
    });
    view.run_until_parked();
    let keystroke = gpui::Keystroke::parse("space").unwrap();
    view.simulate_event(gpui::KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    view.simulate_event(gpui::KeyUpEvent { keystroke });
    view.run_until_parked();
    assert!(view.debug_bounds("desk-inline-actions").is_some());
    app.read_with(&*view, |app, _| {
        assert!(!app.editing_paper_note() && !app.paper_box_active());
    });
    let menu = view.debug_bounds("desk-inline-actions").unwrap();
    let note = view.debug_bounds("desk-inline-note").unwrap();
    assert_eq!(menu.intersect(&note), note);
    view.simulate_keystrokes("escape");
    view.run_until_parked();
    assert!(view.debug_bounds("desk-actions").is_some());
}
