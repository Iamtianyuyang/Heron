use super::*;

fn card() -> MarginPosition {
    margin_position(
        "papers/example.pdf",
        "pdf-link-note:example",
        1,
        250_000,
        300_000,
        450_000,
        true,
    )
}

#[test]
fn margin_receipt_keeps_the_lock_and_applies_the_exact_database_row() {
    let (_temp, project, data) = setup_project();
    let mut session = open_project(&project, &data).unwrap();
    let before = session.registry().clone();
    let write = session.prepare_margin_position_write(card()).unwrap();
    assert!(session.close().is_err());
    let receipt = write.run().unwrap();
    assert!(session.close().is_err());
    assert_eq!(session.registry(), &before);
    assert!(session.margin_positions().is_empty());
    let saved = session
        .database
        .load_margin_positions(session.project_key())
        .unwrap();
    assert_eq!(saved.len(), 1);
    assert!(saved[0].updated_at > 0);
    session.finish_margin_position_write(receipt).unwrap();
    assert_eq!(session.margin_positions(), saved);
    assert_eq!(
        session.state().registry_revision,
        before.state.registry_revision + 1
    );
    session.undo().unwrap();
    assert!(session.margin_positions().is_empty());
    session.redo().unwrap();
    assert_eq!(session.margin_positions(), saved);
    session.close().unwrap();
    assert_eq!(
        open_project(&project, &data).unwrap().margin_positions(),
        saved
    );
}

#[test]
fn abandoned_margin_write_cannot_change_a_closed_project() {
    let (_temp, project, data) = setup_project();
    let session = open_project(&project, &data).unwrap();
    let before = session.registry().clone();
    let write = session.prepare_margin_position_write(card()).unwrap();
    drop(session);
    assert!(project.join(".heron.lock").exists());
    assert!(write.run().is_err());
    let reopened = open_project(&project, &data).unwrap();
    assert_eq!(reopened.registry(), &before);
    assert!(reopened.margin_positions().is_empty());
}

#[test]
fn reset_removes_only_the_requested_position_and_survives_restart() {
    let (_temp, project, data) = setup_project();
    let mut session = open_project(&project, &data).unwrap();
    let reset = || MarginChange::Reset(card());
    assert!(session.prepare_margin_change(reset()).is_err());
    session.upsert_margin_position(card()).unwrap();
    let stale = session.prepare_margin_change(reset()).unwrap();
    let mut other = card();
    other.note_key = "pdf-region-note:other".into();
    session.upsert_margin_position(other).unwrap();
    assert!(stale.run().is_err());
    let both = session.margin_positions().to_vec();
    let receipt = session
        .prepare_margin_change(reset())
        .unwrap()
        .run()
        .unwrap();
    assert!(session.close().is_err());
    assert_eq!(session.margin_positions(), both);
    session.finish_margin_position_write(receipt).unwrap();
    assert_eq!(session.margin_positions(), &both[1..]);
    assert_eq!(
        session.undo_with_history().unwrap().label,
        "remove_margin_position"
    );
    assert_eq!(session.margin_positions(), both);
    session.redo().unwrap();
    session.close().unwrap();
    let reopened = open_project(&project, &data).unwrap();
    assert_eq!(reopened.margin_positions(), &both[1..]);
}
