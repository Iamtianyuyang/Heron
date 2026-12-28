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

#[gpui::test]
fn canvas_toggle_is_a_keyboard_stop_and_activates_with_space_and_enter(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let (app, view) = open_project_window(cx, &fixture);
    view.simulate_accessibility_activation();
    view.run_until_parked();
    for key in ["space", "enter"] {
        click(view, "region-reg_noise");
        click(view, "btn-canvas-mode");
        for _ in 0..36 {
            view.simulate_keystrokes("tab");
            view.run_until_parked();
            if focused_element_id(view).is_some_and(|id| id.contains("btn-canvas-mode")) {
                break;
            }
        }
        assert!(focused_element_id(view).is_some_and(|id| id.contains("btn-canvas-mode")));
        let back = focused_handle(view).unwrap();
        view.simulate_keystrokes("shift-tab");
        view.run_until_parked();
        assert_ne!(focused_handle(view).as_ref(), Some(&back));
        view.simulate_keystrokes("tab");
        view.run_until_parked();
        assert!(
            view.update(|window, _| back.is_focused(window) && window.last_input_was_keyboard())
        );
        press_control(view, key);
        app.read_with(&*view, |app, _| {
            assert!(
                !app.canvas.active,
                "{key} did not return: {}",
                app.status.message
            );
            assert!(app.canvas.note_edit.is_none());
        });
        assert!(view.debug_bounds("canvas-return").is_none());
    }
}

pub(in crate::app) fn press_control(view: &mut VisualTestContext, key: &str) {
    let keystroke = Keystroke {
        key: key.into(),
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

pub(in crate::app) fn tab_to_list(view: &mut VisualTestContext, app: &Entity<HeronApp>) {
    let tab = app.read_with(&*view, |app, _| app.workspace_list_focus.clone());
    for _ in 0..40 {
        view.simulate_keystrokes("tab");
        view.run_until_parked();
        if view.update(|window, _| tab.is_focused(window)) {
            return;
        }
    }
    panic!("Tab never reached the workspace list");
}

#[gpui::test]
fn writing_titles_do_not_trap_tab_or_receive_each_others_text(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let (app, view) = open_project_window(cx, &fixture);
    enter_writing_view(view, &app);
    open_writing_draft_row(view, &app, 0, "theory/ddpm.md");
    click(view, "writing-new-title");
    view.simulate_input("纸面");
    view.simulate_keystrokes("tab");
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert!(app.writing_ui.active_field.is_none())
    });
    view.simulate_keystrokes("shift-tab");
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert_eq!(
            app.writing_ui.active_field,
            Some(writing::WritingField::NewTitle)
        )
    });
    let mut reached = false;
    for _ in 0..30 {
        view.simulate_keystrokes("tab");
        view.run_until_parked();
        if app.read_with(&*view, |app, _| {
            app.writing_ui.active_field == Some(writing::WritingField::ExportTitle)
        }) {
            reached = true;
            break;
        }
    }
    assert!(reached);
    view.simulate_keystrokes("ctrl-a");
    view.simulate_input("导出");
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert_eq!(app.writing_ui.new_title, "纸面");
        assert_eq!(app.writing_ui.export_title, "导出");
    });
    close_project_session(view, &app);
}

#[gpui::test]
fn writing_rail_browses_without_opening_then_opens_only_the_requested_draft(
    cx: &mut TestAppContext,
) {
    let fixture = setup_project();
    for i in 0..24 {
        fs::write(
            fixture.project.join(format!("theory/note-{i:02}.md")),
            "# Draft\n",
        )
        .unwrap();
    }
    let (app, view) = open_project_window(cx, &fixture);
    view.simulate_resize(size(px(960.), px(640.)));
    enter_writing_view(view, &app);
    tab_to_list(view, &app);
    view.simulate_keystrokes("end");
    view.run_until_parked();
    let path = app.read_with(&*view, |app, _| {
        assert!(app.writing_ui.opening_path.is_none() && app.writing_ui.document.is_none());
        assert_eq!(app.writing_ui.drafts.len(), 25);
        app.writing_ui.drafts.last().unwrap().path.clone()
    });
    let list = view.debug_bounds("writing-drafts-list").unwrap();
    let row = view.debug_bounds("writing-draft-24").unwrap();
    assert_eq!(list.intersect(&row), row);
    press_control(view, "enter");
    pump_writing_until(view, &app, |app| {
        app.writing_ui
            .document
            .as_ref()
            .is_some_and(|doc| doc.path == path)
    });
    close_project_session(view, &app);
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

    press_control(view, "space");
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
