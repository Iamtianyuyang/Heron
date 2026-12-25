use super::*;
use crate::app::tests::Fixture;

fn open_pure_pdf<'a>(
    cx: &'a mut TestAppContext,
    fixture: &Fixture,
) -> (Entity<HeronApp>, &'a mut VisualTestContext) {
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    app.update_in(view, |app, window, cx| {
        app.root_focus().focus(window, cx);
        app.open_document("papers/fixture.pdf", cx);
    });
    pump_visual_until(view, &app, |app| {
        crate::app::reading_pair::page_loaded(app, 0)
    });
    (app, view)
}

fn diff(a: Point<Pixels>, b: Point<Pixels>) -> (f32, f32) {
    (f32::from((a.x - b.x).abs()), f32::from((a.y - b.y).abs()))
}

#[gpui::test]
fn sticky_drop_and_move_never_bounce_between_preview_and_saved_positions(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view) = open_pure_pdf(cx, &fixture);
    let page = view.debug_bounds("pdf-page").unwrap();
    let start = page.origin + point(px(140.), px(150.));
    let drop = start + point(px(36.), px(28.));

    click(view, "desk-place-note");
    view.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    view.simulate_mouse_move(drop, Some(MouseButton::Left), Modifiers::none());
    view.run_until_parked();
    view.simulate_mouse_up(drop, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert!(!app.sticky_hit_needed());
        let draft = app
            .stickies
            .edit
            .as_ref()
            .expect("drop opens sticky editor");
        assert!(matches!(draft.anchor, StickyAnchor::Paper { .. }));
    });
    let editor_origin = view.debug_bounds("desk-note-editor").unwrap().origin;
    view.simulate_input("稳定落点便签");
    click(view, "desk-note-save");
    pump_visual_until(view, &app, |app| {
        !app.sticky_pending()
            && app
                .session
                .as_ref()
                .is_some_and(|session| session.stickies().len() == 1)
    });
    let saved_pin = view.debug_bounds("desk-paper-note-pin").unwrap();
    let (dx, dy) = diff(saved_pin.origin, editor_origin);
    assert!(dx <= 1.5 && dy <= 1.5, "editor jumped on save: {dx}, {dy}");

    click(view, "desk-paper-note-pin");
    let reopened_origin = view.debug_bounds("desk-note-editor").unwrap().origin;
    let (dx, dy) = diff(reopened_origin, saved_pin.origin);
    assert!(
        dx <= 1.5 && dy <= 1.5,
        "editor origin differs from card: {dx}, {dy}"
    );
    click(view, "desk-note-cancel");
    assert!(view.debug_bounds("desk-paper-note-pin").is_some());

    let (id, original_anchor) = app.read_with(&*view, |app, _| {
        let note = &app.session.as_ref().unwrap().stickies()[0];
        (note.id.clone(), note.anchor.clone())
    });
    let grip = view.debug_bounds("desk-note-grip").unwrap().center();
    let dest = page.origin + point(px(330.), px(390.));
    view.simulate_mouse_down(grip, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    view.simulate_mouse_move(dest, Some(MouseButton::Left), Modifiers::none());
    view.run_until_parked();
    let ghost_origin = view
        .debug_bounds("desk-note-ghost")
        .expect("drag shows ghost preview")
        .origin;
    view.simulate_mouse_up(dest, MouseButton::Left, Modifiers::none());
    pump_visual_until(view, &app, |app| {
        !app.sticky_pending()
            && app
                .session
                .as_ref()
                .and_then(|session| session.sticky(&id))
                .is_some_and(|note| note.anchor != original_anchor)
    });
    let moved_pin = view.debug_bounds("desk-paper-note-pin").unwrap().origin;
    let (dx, dy) = diff(moved_pin, ghost_origin);
    assert!(
        dx <= 1.5 && dy <= 1.5,
        "released card moved away from preview: {dx}, {dy}"
    );

    app.update_in(view, |app, _, cx| {
        let note = app.session.as_ref().unwrap().sticky(&id).unwrap().clone();
        let mut anchor = note.anchor.clone();
        if let StickyAnchor::Paper { x_ppm, y_ppm, .. } = &mut anchor {
            *x_ppm = (*x_ppm).saturating_sub(40_000);
            *y_ppm = (*y_ppm).saturating_sub(30_000);
        }
        app.stickies.optimistic = Some((id.clone(), anchor));
        cx.notify();
    });
    view.run_until_parked();
    let optimistic_pin = view.debug_bounds("desk-paper-note-pin").unwrap().origin;
    assert!(f32::from((optimistic_pin.x - moved_pin.x).abs()) > 4.);
    app.update_in(view, |app, _, cx| {
        app.stickies.optimistic = None;
        cx.notify();
    });
    view.run_until_parked();
    let restored_pin = view.debug_bounds("desk-paper-note-pin").unwrap().origin;
    assert_eq!(restored_pin, moved_pin);

    app.update_in(view, |app, _, _| {
        app.session.take().unwrap().close().unwrap();
    });
}
