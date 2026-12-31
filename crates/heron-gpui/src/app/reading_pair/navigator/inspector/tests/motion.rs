use std::time::Duration;

use super::*;

fn advance(view: &mut VisualTestContext, millis: u64) {
    view.executor().advance_clock(Duration::from_millis(millis));
    view.update(|window, cx| window.simulate_next_frame(cx));
    view.run_until_parked();
}

#[gpui::test]
fn summary_lift_leaves_actions_and_list_in_place(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    connect(view, &app);
    view.update(|window, _| window.activate_window());
    view.run_until_parked();
    let card = view.debug_bounds("inspector-summary-surface").unwrap();
    let edit = view.debug_bounds("pair-inspector-edit").unwrap();
    let list = view.debug_bounds("pair-inspector-list").unwrap();
    let check_layout = |view: &mut VisualTestContext| {
        assert_eq!(view.debug_bounds("pair-inspector-edit"), Some(edit));
        assert_eq!(view.debug_bounds("pair-inspector-list"), Some(list));
    };
    let header = point(card.center().x, card.top() + px(16.));
    view.simulate_mouse_move(header, None, Modifiers::none());
    for (millis, lift) in [(75, 1.), (1000, 2.)] {
        advance(view, millis);
        view.update(|window, _| {
            let surface = (card - point(px(0.), px(lift))).scale(window.scale_factor());
            assert!(window.painted_quads().into_iter().any(|quad| {
                quad.background == gpui::Background::from(rgb(crate::app::design::tokens::SHEET))
                    && quad.bounds == surface
                    && quad.content_mask.bounds.contains(&surface.center())
            }));
        });
        check_layout(view);
    }
}
