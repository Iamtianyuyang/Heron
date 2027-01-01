use super::*;
use crate::app::tests::Fixture;
use gpui::{Point, VisualTestContext};
use heron_store::Database;

pub(in crate::app::reading_pair) const PAPER: &str = "papers/fixture.pdf";

pub(in crate::app::reading_pair) fn advance_verified_write(
    view: &VisualTestContext,
    check: impl Fn(),
) {
    let scheduler = view.cx.dispatcher.scheduler();
    assert!(scheduler.tick_background_only(), "missing PDF verification");
    while scheduler.tick_background_only() {}
    let started = Instant::now();
    while scheduler.pending_task_counts().1 == 0 {
        assert!(scheduler.tick(), "verified paper write was not dispatched");
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "SQLite writer contention blocked the GPUI foreground after PDF verification: {:?}",
            started.elapsed()
        );
        check();
    }
}

pub(in crate::app::reading_pair) fn paired<'a>(
    cx: &'a mut TestAppContext,
    fixture: &Fixture,
) -> (Entity<HeronApp>, &'a mut VisualTestContext, Point<Pixels>) {
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    app.update_in(view, |app, _, cx| app.open_document(PAPER, cx));
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    click(view, "desk-edit-source");
    let start = view.debug_bounds("pdf-page").unwrap().origin + point(px(110.), px(110.));
    (app, view, start)
}

pub(in crate::app::reading_pair) fn with_busy_writer(
    fixture: &Fixture,
    view: &mut VisualTestContext,
    app: &Entity<HeronApp>,
    probe: impl FnOnce(&mut VisualTestContext, u64),
) -> (Database, u64) {
    let copy = fixture.project.parent().unwrap().join("lock-probe");
    fs::create_dir(&copy).unwrap();
    let copy = copy.canonicalize().unwrap();
    let blocker = Database::open(fixture.data.join("heron.db")).unwrap();
    view.run_until_parked();
    let (state, reading) = app.read_with(&*view, |app, _| {
        let session = app.session.as_ref().unwrap();
        (session.state().clone(), session.reading_state().unwrap())
    });
    let result = blocker.seed_research_copy(&state, &reading, &copy, || {
        probe(view, state.registry_revision);
        Err(std::io::Error::other("roll back the lock probe"))
    });
    assert!(result
        .unwrap_err()
        .to_string()
        .contains("roll back the lock probe"));
    (blocker, state.registry_revision)
}
