use std::time::Duration;

use super::*;
use crate::app::design::tokens;

fn advance(view: &mut VisualTestContext, millis: u64) {
    view.executor().advance_clock(Duration::from_millis(millis));
    view.update(|window, cx| window.simulate_next_frame(cx));
    view.run_until_parked();
}

fn slider_left(view: &mut VisualTestContext) -> f32 {
    let wire = view.debug_bounds("pdf-mode-wire").unwrap();
    let selection = view.debug_bounds("pdf-mode-box").unwrap();
    assert_eq!(wire.size, size(px(44.), px(24.)));
    assert_eq!(wire.right(), selection.left());
    view.update(|window, _| {
        let scale = window.scale_factor();
        let start = wire.scale(scale);
        let end = selection.scale(scale);
        let mut left = None;
        for quad in window.painted_quads() {
            let bounds = quad.bounds;
            if quad.background == gpui::Background::from(rgb(tokens::ACCENT_SOFT))
                && bounds.size == start.size
                && bounds.top() == start.top()
                && bounds.left() >= start.left()
                && bounds.left() <= end.left()
                && !bounds.intersect(&quad.content_mask.bounds).is_empty()
            {
                if let Some(previous) = left {
                    assert_eq!(previous, bounds.left());
                }
                left = Some(bounds.left());
            }
        }
        left.expect("missing mode slider").as_f32() / scale
    })
}

#[gpui::test]
fn summary_lift_and_mode_reversal_leave_actions_and_list_in_place(cx: &mut TestAppContext) {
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
                quad.background == gpui::Background::from(rgb(0xFCFDFE))
                    && quad.bounds == surface
                    && quad.content_mask.bounds.contains(&surface.center())
            }));
        });
        check_layout(view);
    }
    let wire = view.debug_bounds("pdf-mode-wire").unwrap();
    let selection = view.debug_bounds("pdf-mode-box").unwrap();
    let resting = selection.left().as_f32();
    assert_eq!(slider_left(view), resting);
    click(view, "pdf-mode-wire");
    advance(view, 30);
    let entering = slider_left(view);
    advance(view, 38);
    let before = slider_left(view);
    assert!(before < entering && entering < resting);
    click(view, "pdf-mode-box");
    assert_eq!(slider_left(view), before);
    advance(view, 10);
    let turning = slider_left(view);
    assert!(wire.left().as_f32() < turning && turning < before);
    check_layout(view);
    advance(view, 80);
    let returning = slider_left(view);
    assert!(before < returning && returning < resting);
    advance(view, 1000);
    assert_eq!(slider_left(view), resting);
    assert_eq!(view.debug_bounds("pdf-mode-box"), Some(selection));
    check_layout(view);
}
