use super::*;
pub(super) use crate::app::reading_pair::tests::locked::{paired, with_busy_writer, PAPER};

pub(super) fn paused(app: &HeronApp) -> bool {
    app.paper_queue()
        .is_some_and(|queue| queue.failed_head().is_some())
}

pub(super) fn advance_to_write_dispatch(view: &VisualTestContext, app: &Entity<HeronApp>) {
    crate::app::reading_pair::tests::locked::advance_verified_write(view, || {
        app.read_with(view, |app, _| {
            assert!(!paused(app), "{}", app.status.message)
        });
    });
}
