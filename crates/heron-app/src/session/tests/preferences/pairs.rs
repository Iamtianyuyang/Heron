use super::*;
use crate::ReadingPairPreference;

fn reading_choice(path: &str) -> ReadingPairPreference {
    ReadingPairPreference {
        document_path: path.into(),
        pdf_digest: "ab".repeat(32),
        source: Some(("src/model.py".into(), format!("sha256:{}", "cd".repeat(32)))),
    }
}

#[test]
fn a_failed_document_is_reported_even_when_another_paper_saves_and_retry_works() {
    let (_temp, root, data) = setup_project();
    let mut session = open_project(&root, &data).unwrap();
    let first = reading_choice("first.pdf");
    let second = reading_choice("second.pdf");
    let reading = ReadingPairPreference {
        source: None,
        ..first.clone()
    };
    let saved = session
        .request_reading_pair(first.clone())
        .unwrap()
        .unwrap();
    assert!(session.finish_preferences(saved.run()).unwrap().is_none());
    let writable = session.database.clone();
    session.database = Database::open_read_only(writable.path()).unwrap();
    let failing = session
        .request_reading_pair(reading.clone())
        .unwrap()
        .unwrap();
    session.database = writable;
    assert!(session
        .request_reading_pair(second.clone())
        .unwrap()
        .is_none());
    let queued = session.finish_preferences(failing.run()).unwrap().unwrap();
    assert!(session.close().is_err());
    assert_eq!(session.reading_pair("first.pdf"), Some(&first));
    let error = session.finish_preferences(queued.run()).err().unwrap();
    assert!(error.to_string().contains("first.pdf"));
    assert!(!session.preferences_pending());
    session.close().unwrap();
    let mut session = open_project(&root, &data).unwrap();
    assert_eq!(session.reading_pair("first.pdf"), Some(&first));
    assert_eq!(session.reading_pair("second.pdf"), Some(&second));
    let retry = session
        .request_reading_pair(reading.clone())
        .unwrap()
        .unwrap();
    assert!(session.finish_preferences(retry.run()).unwrap().is_none());
    session.close().unwrap();
    let session = open_project(&root, &data).unwrap();
    assert_eq!(session.reading_pair("first.pdf"), Some(&reading));
    assert_eq!(session.reading_pair("second.pdf"), Some(&second));
}

#[test]
fn the_latest_choice_for_the_same_document_supersedes_a_failed_write() {
    let (_temp, root, data) = setup_project();
    let mut session = open_project(&root, &data).unwrap();
    let paired = reading_choice("paper.pdf");
    let reading = ReadingPairPreference {
        source: None,
        ..paired.clone()
    };
    let writable = session.database.clone();
    session.database = Database::open_read_only(writable.path()).unwrap();
    let failing = session.request_reading_pair(paired).unwrap().unwrap();
    session.database = writable;
    assert!(session
        .request_reading_pair(reading.clone())
        .unwrap()
        .is_none());
    let queued = session.finish_preferences(failing.run()).unwrap().unwrap();
    assert!(session.finish_preferences(queued.run()).unwrap().is_none());
    session.close().unwrap();
    let session = open_project(&root, &data).unwrap();
    assert_eq!(session.reading_pair("paper.pdf"), Some(&reading));
}

#[test]
fn queued_reading_choices_survive_restart_per_project_and_document() {
    let (temp, root, data) = setup_project();
    let mut session = open_project(&root, &data).unwrap();
    let registry = session.registry().clone();
    let first = reading_choice("a/paper.pdf");
    let second = reading_choice("b/paper.pdf");
    let reading = ReadingPairPreference {
        source: None,
        ..first.clone()
    };
    let write = session
        .request_reading_pair(first.clone())
        .unwrap()
        .unwrap();
    assert!(session
        .request_reading_pair(second.clone())
        .unwrap()
        .is_none());
    assert!(session
        .request_reading_pair(reading.clone())
        .unwrap()
        .is_none());
    assert!(session
        .request_stroke_mode(StrokeMode::Focus)
        .unwrap()
        .is_none());
    assert!(session.close().is_err());
    let next = session.finish_preferences(write.run()).unwrap().unwrap();
    assert!(session.finish_preferences(next.run()).unwrap().is_none());
    session.close().unwrap();
    let mut session = open_project(&root, &data).unwrap();
    assert_eq!(session.reading_pair(&first.document_path), Some(&reading));
    assert_eq!(session.reading_pair(&second.document_path), Some(&second));
    assert!(session.request_reading_pair(reading).unwrap().is_none());
    assert_eq!(session.registry(), &registry);
    assert_eq!(session.stroke_mode(), StrokeMode::Focus);
    let other = temp.path().join("other");
    fs::create_dir(&other).unwrap();
    let isolated = open_project(&other, &data).unwrap();
    assert!(!isolated.has_reading_choice(&first.document_path));
    assert!(!isolated.has_reading_choice(&second.document_path));
}

#[test]
fn dropped_session_and_failed_overwrite_leave_the_previous_pair_durable() {
    let (_temp, root, data) = setup_project();
    let mut session = open_project(&root, &data).unwrap();
    let paired = reading_choice("paper.pdf");
    let reading = ReadingPairPreference {
        source: None,
        ..paired.clone()
    };
    let write = session
        .request_reading_pair(paired.clone())
        .unwrap()
        .unwrap();
    assert!(session.finish_preferences(write.run()).unwrap().is_none());
    let abandoned = session
        .request_reading_pair(reading.clone())
        .unwrap()
        .unwrap();
    drop(session);
    let mut session = open_project(&root, &data).unwrap();
    session.database = Database::open_read_only(session.database.path()).unwrap();
    let write = session.request_reading_pair(reading).unwrap().unwrap();
    assert!(session
        .finish_preferences(abandoned.run())
        .unwrap()
        .is_none());
    assert!(session.preferences_pending());
    assert!(session.finish_preferences(write.run()).is_err());
    assert_eq!(session.reading_pair("paper.pdf"), Some(&paired));
    session.close().unwrap();
    let reopened = open_project(&root, &data).unwrap();
    assert_eq!(reopened.reading_pair("paper.pdf"), Some(&paired));
}
