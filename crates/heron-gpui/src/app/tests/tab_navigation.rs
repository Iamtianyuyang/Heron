use gpui::{FocusHandle, KeyDownEvent, KeyUpEvent, Keystroke};

use super::*;

fn open_pair(cx: &mut TestAppContext) -> (Fixture, Entity<HeronApp>, &mut VisualTestContext) {
    let fixture = setup_project();
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    view.run_until_parked();
    click(view, "link-lnk_noise");
    click(view, "desk-edit-source");
    pump_visual_until(view, &app, |app| app.reading_pair.is_some());
    (fixture, app, view)
}

fn focused_handle(view: &mut VisualTestContext) -> Option<FocusHandle> {
    view.update(|window, cx| window.focused(cx))
}

fn focused_element_id(view: &mut VisualTestContext) -> Option<String> {
    let json = view.update(|window, _| window.debug_a11y_tree_json())?;
    let value: serde_json::Value = serde_json::from_str(&json).unwrap();
    let focus = value.get("gpui_focus")?.as_str()?;
    let node = value.get("nodes")?.get(focus)?;
    node.get("element_id")
        .and_then(|id| id.as_str())
        .map(|id| id.trim_matches('"').to_string())
}

fn press_space(view: &mut VisualTestContext) {
    let keystroke = Keystroke {
        key: "space".into(),
        ..Default::default()
    };
    view.simulate_event(KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    view.simulate_event(KeyUpEvent { keystroke });
    view.run_until_parked();
}

#[gpui::test]
fn root_tab_continues_across_buttons_reverses_and_activates_inspector(cx: &mut TestAppContext) {
    let (_fixture, app, view) = open_pair(cx);
    view.simulate_accessibility_activation();
    view.run_until_parked();
    let visible_before_key = app.read_with(&*view, |app, _| {
        app.reading_pair.as_ref().unwrap().inspector_visible()
    });

    let root_focus = app.read_with(&*view, |app, _| app.root_focus.clone());
    view.update(|window, cx| window.focus(&root_focus, cx));
    view.run_until_parked();
    assert_eq!(focused_handle(view), Some(root_focus.clone()));

    let mut sequence = vec![root_focus.clone()];
    let mut reached = false;
    for _ in 0..120 {
        view.simulate_keystrokes("tab");
        view.run_until_parked();
        let next = focused_handle(view).expect("Tab should focus a handle");
        let prior = sequence.last().unwrap();
        assert_ne!(&next, prior, "Tab focus stuck after {prior:?}");
        let label = focused_element_id(view);
        let is_inspector = label
            .as_deref()
            .is_some_and(|name| name.contains("desk-associations"));
        reached = is_inspector;
        let cycled = sequence[..sequence.len() - 1].contains(&next);
        sequence.push(next);
        if reached || cycled {
            break;
        }
    }
    assert!(
        reached,
        "Tab did not reach the association list button; visited {sequence:?}"
    );
    let mut distinct_non_root: Vec<&FocusHandle> = Vec::new();
    for handle in sequence
        .iter()
        .skip(1)
        .filter(|handle| **handle != root_focus)
    {
        if !distinct_non_root.contains(&handle) {
            distinct_non_root.push(handle);
        }
    }
    assert!(
        distinct_non_root.len() >= 3,
        "expected at least 3 distinct non-root tab stops, got {}",
        distinct_non_root.len()
    );
    assert!(view.update(|window, _| window.last_input_was_keyboard()));

    let inspector_handle = focused_handle(view).unwrap();
    let previous = sequence[sequence.len() - 2].clone();
    view.simulate_keystrokes("shift-tab");
    view.run_until_parked();
    assert_eq!(focused_handle(view), Some(previous));
    view.simulate_keystrokes("tab");
    view.run_until_parked();
    assert_eq!(focused_handle(view), Some(inspector_handle));
    assert!(view.update(|window, _| window.last_input_was_keyboard()));

    press_space(view);
    let visible_after_key = app.read_with(&*view, |app, _| {
        app.reading_pair.as_ref().unwrap().inspector_visible()
    });
    assert_eq!(visible_after_key, !visible_before_key);
    assert_eq!(
        view.debug_bounds("desk-pair-inspector").is_some(),
        visible_after_key
    );
}

#[gpui::test]
fn editor_tab_inserts_spaces_without_global_focus_escape(cx: &mut TestAppContext) {
    let (_fixture, app, view) = open_pair(cx);
    app.update_in(view, |app, window, cx| {
        app.editor
            .as_mut()
            .unwrap()
            .set_selection(TextRange::cursor(Position { line: 0, column: 0 }))
            .unwrap();
        let focus = app.editor_focus.clone();
        window.focus(&focus, cx);
        cx.notify();
    });
    view.run_until_parked();
    assert!(view.update(|window, cx| { app.read(cx).editor_focus.is_focused(window) }));

    view.simulate_keystrokes("tab");
    view.run_until_parked();
    let after = app.read_with(&*view, |app, _| app.editor_cursor_position().unwrap());

    assert!(view.update(|window, cx| { app.read(cx).editor_focus.is_focused(window) }));
    let root_focus = app.read_with(&*view, |app, _| app.root_focus.clone());
    assert_ne!(focused_handle(view), Some(root_focus));
    assert_eq!(after, Position { line: 0, column: 4 });
}
