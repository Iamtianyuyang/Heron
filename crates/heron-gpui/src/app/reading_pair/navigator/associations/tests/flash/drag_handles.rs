use super::*;

#[gpui::test]
fn flash_drag_handles_leave_the_abstract_readable(cx: &mut TestAppContext) {
    let fixture = flash_project();
    let project = fixture.project.clone();
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(project), fixture.data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    for (w, h) in [(1920., 1080.), (1440., 900.), (960., 640.), (2560., 1440.)] {
        view.simulate_resize(size(px(w), px(h)));
        view.run_until_parked();
        let grip = app.read_with(&*view, |app, _| app.check_flash_controls());
        view.simulate_mouse_move(grip, None, Modifiers::none());
        view.run_until_parked();
        app.read_with(&*view, |app, _| {
            assert_eq!(grip, app.check_flash_controls())
        });
    }
}
