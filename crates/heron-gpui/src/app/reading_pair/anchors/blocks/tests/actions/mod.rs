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

mod inline;
mod wire;
