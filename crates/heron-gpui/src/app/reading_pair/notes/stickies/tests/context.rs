use super::*;

fn right_click(view: &mut VisualTestContext, position: Point<Pixels>) {
    view.simulate_mouse_down(position, MouseButton::Right, Modifiers::none());
    view.simulate_mouse_up(position, MouseButton::Right, Modifiers::none());
    view.run_until_parked();
}

#[gpui::test]
fn source_context_opens_an_editable_card_at_the_clicked_line(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    let source = source_point(view);
    right_click(view, source);
    click(view, "desk-inline-sticky");
    let card = view.debug_bounds("desk-note-editor").unwrap();
    assert!(view
        .debug_bounds("editor-scroll")
        .unwrap()
        .contains(&card.center()));
    view.simulate_input("行内推导");
    click(view, "desk-note-save");
    let note = saved(&app, view);
    assert!(matches!(note.anchor, StickyAnchor::Source { line: 3, .. }));
    assert_eq!(note.body, "行内推导");
    let pin = view.debug_bounds("desk-source-note-pin").unwrap();
    assert!((pin.origin.x - source.x).abs() < px(1.));
    assert!((pin.origin.y - source.y).abs() < px(1.));
    click(view, "desk-source-note-pin");
    view.simulate_keystrokes("ctrl-a");
    view.simulate_input("修改推导");
    click(view, "desk-note-save");
    let edited = saved(&app, view);
    assert_eq!(edited.id, note.id);
    assert_eq!(edited.body, "修改推导");
}

#[gpui::test]
fn right_click_respects_drag_selection_but_retargets_a_different_row(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    let start = source_point(view) - point(px(170.), px(0.));
    let end = start + point(px(50.), px(0.));
    view.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    view.simulate_mouse_move(end, Some(MouseButton::Left), Modifiers::none());
    view.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    let range = app.read_with(&*view, |app, _| selection(app).0);
    assert_ne!(range.start, range.end);
    assert!(view.debug_bounds("desk-inline-save-code").is_some());
    right_click(view, start + point(px(20.), px(0.)));
    assert_eq!(app.read_with(&*view, |app, _| selection(app).0), range);
    view.simulate_keystrokes("escape");
    right_click(view, start + point(px(0.), px(EDITOR_LINE_HEIGHT)));
    let range = app.read_with(&*view, |app, _| selection(app).0);
    assert_eq!(range.start, range.end);
    assert_eq!(range.start.line, 3);
}

#[gpui::test]
fn source_pin_context_edits_and_deletes_through_the_sticky_actions(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    let source = source_point(view);
    place(view, source);
    view.simulate_input("原始便签");
    click(view, "desk-note-save");
    pump_visual_until(view, &app, |app| !app.sticky_pending());
    let original = saved(&app, view);
    let revision = app.read_with(&*view, |app, _| {
        app.session.as_ref().unwrap().state().registry_revision
    });

    let pin = view.debug_bounds("desk-source-note-pin").unwrap();
    right_click(view, pin.center());
    assert!(view.debug_bounds("desk-inline-sticky-edit").is_some());
    assert!(view.debug_bounds("desk-inline-sticky-delete").is_some());
    assert!(view.debug_bounds("desk-inline-sticky").is_none());
    let edit = view.debug_bounds("desk-inline-sticky-edit").unwrap();
    let separator = view.debug_bounds("desk-inline-actions-separator").unwrap();
    let delete = view.debug_bounds("desk-inline-sticky-delete").unwrap();
    assert!(edit.bottom() <= separator.top(), "{edit:?} {separator:?}");
    assert!(
        separator.bottom() <= delete.top(),
        "{separator:?} {delete:?}"
    );
    view.simulate_keystrokes("escape");
    view.run_until_parked();
    assert!(view.debug_bounds("desk-inline-actions").is_none());
    assert_eq!(saved(&app, view), original);
    app.read_with(&*view, |app, _| {
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision
        );
        assert!(app.canvas.note_edit.is_none());
    });

    right_click(view, pin.center());
    click(view, "desk-inline-sticky-edit");
    assert!(view.debug_bounds("desk-note-editor").is_some());
    assert_eq!(saved(&app, view), original);
    view.simulate_keystrokes("ctrl-a");
    view.simulate_input("菜单改签");
    click(view, "desk-note-save");
    pump_visual_until(view, &app, |app| !app.sticky_pending());
    let edited = saved(&app, view);
    assert_eq!(edited.id, original.id);
    assert_eq!(edited.body, "菜单改签");
    app.read_with(&*view, |app, _| {
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision + 1
        );
    });

    let pin = view.debug_bounds("desk-source-note-pin").unwrap();
    right_click(view, pin.center());
    click(view, "desk-inline-sticky-delete");
    pump_visual_until(view, &app, |app| !app.sticky_pending());
    app.read_with(&*view, |app, _| {
        assert!(app.session.as_ref().unwrap().stickies().is_empty());
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision + 2
        );
    });
    click(view, "btn-undo");
    assert_eq!(saved(&app, view), edited);
}

#[gpui::test]
fn paper_pin_context_does_not_fall_back_to_blank_sticky_creation(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, paper) = paired(cx, &fixture);
    place(view, paper);
    view.simulate_input("纸面便签");
    click(view, "desk-note-save");
    pump_visual_until(view, &app, |app| !app.sticky_pending());
    let original = saved(&app, view);
    let revision = app.read_with(&*view, |app, _| {
        app.session.as_ref().unwrap().state().registry_revision
    });
    let pin = view.debug_bounds("desk-paper-note-pin").unwrap();
    right_click(view, pin.center());
    assert!(view.debug_bounds("desk-inline-sticky-edit").is_some());
    assert!(view.debug_bounds("desk-inline-sticky-delete").is_some());
    assert!(view.debug_bounds("desk-inline-sticky").is_none());
    app.read_with(&*view, |app, _| {
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision
        );
        assert!(app.canvas.note_edit.is_none());
    });
    view.simulate_keystrokes("escape");
    view.run_until_parked();
    assert!(view.debug_bounds("desk-inline-actions").is_none());
    assert_eq!(saved(&app, view), original);
}
