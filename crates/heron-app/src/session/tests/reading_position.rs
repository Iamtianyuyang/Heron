use super::*;
use std::time::{Duration, Instant};

const PAPER: &str = "papers/论文.pdf";

fn start(session: &mut ProjectSession, page: u32) -> ReadingPositionWrite {
    session
        .request_reading_position(PAPER, 1, Some(page))
        .unwrap()
        .unwrap()
}

#[test]
fn last_request_per_document_keeps_the_latest_visit_order() {
    let (_temp, root, data) = setup_project();
    let mut session = open_project(&root, &data).unwrap();
    let original = session.registry().clone();
    let first = start(&mut session, 4);
    for (path, line, page) in [
        ("code/model.py", 5, None),
        (PAPER, 1, Some(5)),
        ("theory/note.md", 3, None),
        ("code/model.py", 194, None),
        (PAPER, 1, Some(7)),
    ] {
        assert!(session
            .request_reading_position(path, line, page)
            .unwrap()
            .is_none());
    }
    assert_eq!(
        session.reading_position_pending_for("PAPERS\\论文.pdf"),
        cfg!(windows)
    );
    assert!(session.save_reading_position(PAPER, 1, Some(2)).is_err());
    assert!(session
        .save_reading_selection(Some(PAPER), None, None)
        .is_err());
    assert!(session.close().is_err());
    let mut next = Some(first);
    for (path, line, page) in [
        (PAPER, 1, Some(4)),
        ("theory/note.md", 3, None),
        ("code/model.py", 194, None),
        (PAPER, 1, Some(7)),
    ] {
        let write = next.take().unwrap();
        assert_eq!(write.document_path(), path);
        let (following, completed) = session.finish_reading_position(write.run());
        let saved = completed.unwrap().unwrap();
        assert_eq!(saved.document_path, path);
        assert_eq!((saved.line, saved.pdf_page), (line, page));
        next = following;
    }
    assert!(next.is_none());
    assert!(!session.reading_position_pending());
    assert!(!session.reading_position_pending_for(PAPER));
    assert_eq!(session.registry(), &original);
    session.close().unwrap();
    assert!(session.request_reading_position(PAPER, 1, Some(2)).is_err());
    let state = open_project(&root, &data).unwrap().reading_state().unwrap();
    assert_eq!(state.positions.len(), 3);
    assert!(state
        .positions
        .iter()
        .any(|saved| saved.document_path == PAPER && saved.pdf_page == Some(7)));
}

#[test]
fn invalid_requests_do_not_replace_a_queued_location_and_failure_allows_retry() {
    let (_temp, root, data) = setup_project();
    let mut session = open_project(&root, &data).unwrap();
    let writable = session.database.clone();
    session.database = Database::open_read_only(writable.path()).unwrap();
    let first = start(&mut session, 5);
    session.database = writable;
    assert!(session
        .request_reading_position(PAPER, 1, Some(5))
        .unwrap()
        .is_none());
    for (path, line, page) in [("../bad", 1, None), (PAPER, 0, None), (PAPER, 1, Some(0))] {
        assert!(session.request_reading_position(path, line, page).is_err());
    }
    let (retry, failed) = session.finish_reading_position(first.run());
    assert!(failed.unwrap().is_err());
    assert!(session.reading_position_pending_for(PAPER));
    let (next, saved) = session.finish_reading_position(retry.unwrap().run());
    assert!(next.is_none());
    assert_eq!(saved.unwrap().unwrap().pdf_page, Some(5));
}

#[test]
fn abandoned_jobs_and_foreign_results_leave_reopened_state_alone() {
    let (temp, root, data) = setup_project();
    let mut old = open_project(&root, &data).unwrap();
    let selection = old
        .prepare_reading_selection(Some(PAPER), None, None)
        .unwrap();
    let abandoned = start(&mut old, 5);
    drop(old);
    let mut session = open_project(&root, &data).unwrap();
    let write = start(&mut session, 4);
    assert!(selection.run().is_err());
    assert!(matches!(
        session.finish_reading_position(abandoned.run()),
        (None, None)
    ));
    assert!(session.reading_state().unwrap().positions.is_empty());
    assert!(session.reading_position_pending_for(PAPER));
    let other_root = temp.path().join("other");
    fs::create_dir(&other_root).unwrap();
    let mut other = open_project(&other_root, &data).unwrap();
    let foreign = start(&mut other, 7);
    assert!(matches!(
        session.finish_reading_position(foreign.run()),
        (None, None)
    ));
    assert!(session.reading_position_pending_for(PAPER));
    assert!(matches!(
        session.finish_reading_position(write.run()),
        (None, Some(Ok(_)))
    ));
    let saved = session.reading_state().unwrap();
    assert_eq!(saved.positions[0].pdf_page, Some(4));
    assert_eq!(
        other.reading_state().unwrap().positions[0].pdf_page,
        Some(7)
    );
}

#[test]
fn independent_sqlite_writer_keeps_the_session_locked_until_completion() {
    let (temp, root, data) = setup_project();
    let mut session = open_project(&root, &data).unwrap();
    let blocker = Database::open(session.database.path()).unwrap();
    let copy = temp.path().join("isolated-copy");
    fs::create_dir(&copy).unwrap();
    let copy = copy.canonicalize().unwrap();
    let state = session.state.clone();
    let reading = session.reading_state().unwrap();
    let mut worker = None;
    blocker
        .seed_research_copy(&state, &reading, &copy, || {
            let write = start(&mut session, 4);
            worker = Some(std::thread::spawn(move || write.run()));
            let deadline = Instant::now() + Duration::from_secs(3);
            while Arc::strong_count(&session.lock.as_ref().unwrap().0) == 1 {
                assert!(Instant::now() < deadline);
                std::thread::yield_now();
            }
            assert!(session
                .request_reading_position(PAPER, 1, Some(5))
                .unwrap()
                .is_none());
            assert!(session.close().is_err());
            assert!(matches!(
                ProjectLock::acquire(&root),
                Err(AppError::Locked(_))
            ));
            assert!(!worker.as_ref().unwrap().is_finished());
            Ok(())
        })
        .unwrap();
    let result = worker.unwrap().join().unwrap();
    assert!(session.close().is_err());
    let (next, saved) = session.finish_reading_position(result);
    assert_eq!(saved.unwrap().unwrap().pdf_page, Some(4));
    let (_, saved) = session.finish_reading_position(next.unwrap().run());
    assert_eq!(saved.unwrap().unwrap().pdf_page, Some(5));
    let selection = session
        .prepare_reading_selection(Some(PAPER), None, None)
        .unwrap();
    assert!(session.prepare_reading_selection(None, None, None).is_err());
    assert!(session.close().is_err());
    let saved = selection.run().unwrap();
    assert_eq!(saved.document_path.as_deref(), Some(PAPER));
    session.close().unwrap();
    let state = open_project(&root, &data).unwrap().reading_state().unwrap();
    assert_eq!(state.positions[0].pdf_page, Some(5));
    let selected = state.selection.unwrap();
    assert_eq!(selected.document_path.as_deref(), Some(PAPER));
}
