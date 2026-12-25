use std::time::Duration;

use gpui::VisualTestContext;

mod rows;

pub(super) fn frame(view: &mut VisualTestContext, millis: u64) -> usize {
    view.executor().advance_clock(Duration::from_millis(millis));
    let callbacks = view.update(|window, cx| window.simulate_next_frame(cx));
    view.run_until_parked();
    callbacks
}

pub(super) fn assert_idle(view: &mut VisualTestContext) {
    assert_eq!(frame(view, 16), 0);
    assert_eq!(frame(view, 16), 0);
}
