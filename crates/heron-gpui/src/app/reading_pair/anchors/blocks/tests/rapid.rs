use super::*;
use gpui::{InputEvent, MouseDownEvent, MouseUpEvent};

mod queue;

fn release(position: Point<Pixels>) -> gpui::PlatformInput {
    MouseUpEvent {
        position,
        button: MouseButton::Left,
        modifiers: Modifiers::none(),
        click_count: 1,
    }
    .to_platform_input()
}

fn click_before_frame(position: Point<Pixels>, window: &mut Window, cx: &mut gpui::App) {
    window.dispatch_event(press(position).to_platform_input(), cx);
    window.dispatch_event(release(position), cx);
}

fn press(position: Point<Pixels>) -> MouseDownEvent {
    MouseDownEvent {
        position,
        button: MouseButton::Left,
        modifiers: Modifiers::none(),
        click_count: 1,
        first_mouse: false,
    }
}

fn draw_and_retain(
    app: &mut HeronApp,
    window: &mut Window,
    cx: &mut Context<HeronApp>,
    start: Point<Pixels>,
    end: Point<Pixels>,
) {
    app.start_paper_box(&press(start), window, cx);
    app.finish_paper_box(
        &MouseUpEvent {
            position: end,
            button: MouseButton::Left,
            modifiers: Modifiers::none(),
            click_count: 1,
        },
        window,
        cx,
    );
    app.retain_paper_draft(window, cx);
    app.retain_paper_draft(window, cx);
}

#[gpui::test]
fn burst_retains_five_boxes_in_order_before_first_verification_returns(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    app.update_in(view, |app, _, cx| {
        app.open_document("papers/fixture.pdf", cx)
    });
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    click(view, "desk-edit-source");
    let page = view.debug_bounds("pdf-page").unwrap();
    let starts = [110., 170., 230., 290., 350.].map(|top| page.origin + at(110., top));
    app.update_in(view, |app, window, cx| {
        for start in starts {
            draw_and_retain(app, window, cx, start, start + at(140., 35.));
        }
        assert_eq!(revision(app), 1);
    });
    pump_visual_until(view, &app, |app| !app.paper_box_active());
    app.update_in(view, |app, _, cx| {
        assert_eq!(revision(app), 6, "{}", app.status.message);
        let layout = app
            .reading_pair
            .as_ref()
            .unwrap()
            .anchors
            .layout
            .get()
            .unwrap();
        for remaining in (0..=starts.len()).rev() {
            let file = &app.session.as_ref().unwrap().registry().file;
            let mut areas: Vec<_> = file
                .regions
                .iter()
                .filter_map(|region| region.theory.area.as_ref())
                .collect();
            areas.sort_by_key(|area| area.top);
            assert_eq!(areas.len(), remaining);
            for (area, start) in areas.into_iter().zip(starts) {
                assert_eq!(point(area.left, area.top), layout.normalized(start));
                assert_eq!(
                    point(area.right, area.bottom),
                    layout.normalized(start + at(140., 35.))
                );
            }
            if remaining > 0 {
                app.undo_action(cx);
            }
        }
        assert_eq!(revision(app), 11);
    });
}

#[gpui::test]
fn rapid_release_hits_current_actions_before_the_next_frame(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    app.update_in(view, |app, _, cx| {
        app.open_document("papers/fixture.pdf", cx)
    });
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    click(view, "desk-edit-source");
    let page = view.debug_bounds("pdf-page").unwrap();
    let (regions, links) = app.read_with(&*view, |app, _| {
        let file = &app.session.as_ref().unwrap().registry().file;
        (file.regions.len(), file.links.len())
    });
    for (index, selector) in ["desk-paper-block", "desk-cancel", "desk-connect"]
        .into_iter()
        .enumerate()
    {
        let start = page.origin + at(110., 110. + index as f32 * 80.);
        let end = start + at(140., 35.);
        view.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
        view.simulate_mouse_move(end, MouseButton::Left, Modifiers::none());
        view.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
        view.run_until_parked();
        let action = view.debug_bounds(selector).unwrap().center();
        let parameter = view.debug_bounds("desk-parameter").unwrap().center();
        assert!(view
            .debug_bounds("desk-inline-actions")
            .unwrap()
            .contains(&action));
        view.simulate_keystrokes("escape");
        view.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
        view.simulate_mouse_move(end, MouseButton::Left, Modifiers::none());
        assert!(view.debug_bounds("desk-paper-block").is_none());
        let current = app.clone();
        view.update(|window, cx| {
            window.dispatch_event(release(end), cx);
            window.defer(cx, move |window, cx| {
                click_before_frame(action, window, cx);
                if selector == "desk-paper-block" {
                    click_before_frame(action, window, cx);
                    click_before_frame(parameter, window, cx);
                    assert!(!current.read(cx).picking_parameter());
                }
            });
        });
        wait_saved(view, &app);
        app.read_with(&*view, |app, _| {
            assert!(!app.paper_box_active(), "lost inline action {index}");
            assert!(!app.editing_paper_note());
            let file = &app.session.as_ref().unwrap().registry().file;
            let linked = usize::from(index == 2);
            assert_eq!(file.regions.len(), regions + 1 + linked);
            assert_eq!(file.links.len(), links + linked);
            assert_eq!(app.page_frames().count(), 1 + linked);
            assert_eq!(app.page_links().count(), linked);
            assert_eq!(revision(app), if index == 2 { 3 } else { 2 });
        });
    }
}

#[gpui::test]
fn enter_retains_only_a_finished_unmodified_paper_draft(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    app.update_in(view, |app, _, cx| {
        app.open_document("papers/fixture.pdf", cx)
    });
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    click(view, "desk-edit-source");
    drag_box(view);
    view.simulate_keystrokes("shift-enter ctrl-enter");
    app.update_in(view, |app, _, _| app.editor_marked_range = Some(0..1));
    view.simulate_keystrokes("enter");
    app.update_in(view, |app, _, _| app.editor_marked_range = None);
    wait_saved(view, &app);
    app.read_with(&*view, |app, _| assert_eq!(revision(app), 1));
    click(view, "desk-parameter");
    view.simulate_keystrokes("enter");
    app.read_with(&*view, |app, _| assert!(app.picking_parameter()));
    view.simulate_keystrokes("escape");
    drag_box(view);
    app.update_in(view, |app, window, cx| {
        app.focus_source(window, cx);
        assert!(!app.retain_paper_draft(window, cx));
        window.focus(&app.root_focus, cx);
    });
    view.simulate_keystrokes("enter enter");
    wait_saved(view, &app);
    app.read_with(&*view, |app, _| {
        assert_eq!(revision(app), 2, "{}", app.status.message);
        assert!(!app.paper_box_active());
        assert_eq!(app.page_frames().count(), 1);
        assert_eq!(app.page_links().count(), 0);
    });
}
