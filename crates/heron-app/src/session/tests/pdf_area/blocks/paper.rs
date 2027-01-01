use super::*;
use heron_domain::Failure;

fn verified(session: &ProjectSession) -> BlockEdit {
    let mut edit = session
        .plan_pdf_block(drawing("parent", area(50, 250)).0)
        .unwrap();
    edit.verify().unwrap();
    edit
}

#[test]
fn paper_write_keeps_the_lock_until_its_nested_receipt_is_applied() {
    let (_temp, mut session) = desk();
    add(&mut session, "child", 100, 150);
    let before = session.registry().clone();
    let write = session.prepare_pdf_block_write(verified(&session)).unwrap();
    assert!(session.close().is_err());
    let receipt = write.run().unwrap();
    assert!(session.close().is_err());
    assert_eq!(session.registry(), &before);
    session.finish_pdf_block_write(receipt).unwrap();
    let saved = session
        .database
        .load_registry(session.project_key())
        .unwrap();
    assert_eq!(session.registry(), &saved);
    assert_eq!(get(&session, "child").parent_id.as_deref(), Some("parent"));
    assert_eq!(session.undo_with_history().unwrap().entities.len(), 2);
    assert_eq!(session.registry().file, before.file);
    session.close().unwrap();
    assert!(!session.root().join(".heron.lock").exists());
}

#[test]
fn paper_write_rejects_an_unverified_plan_or_stale_project_and_revision() {
    let (_temp, mut session) = desk();
    let (_other, other) = desk();
    let raw = session
        .plan_pdf_block(drawing("raw", area(50, 250)).0)
        .unwrap();
    assert!(session.prepare_pdf_block_write(raw).is_err());
    assert!(other.prepare_pdf_block_write(verified(&session)).is_err());
    let write = session.prepare_pdf_block_write(verified(&session)).unwrap();
    add(&mut session, "other", 260, 400);
    assert!(matches!(
        write.run(),
        Err(AppError::Workspace(Failure::StaleRevision { .. }))
    ));
    let saved = session
        .database
        .load_registry(session.project_key())
        .unwrap();
    assert_eq!(session.registry(), &saved);
    assert_eq!(
        session.undo_with_history().unwrap().label,
        "create_region_link"
    );
    session.close().unwrap();
}

#[test]
fn abandoned_paper_write_cannot_publish_after_session_drop() {
    let (_temp, session) = desk();
    let lock = session.root().join(".heron.lock");
    let db = session.database.clone();
    let before = session.registry().clone();
    let write = session.prepare_pdf_block_write(verified(&session)).unwrap();
    drop(session);
    assert!(lock.exists());
    assert!(write.run().is_err());
    assert!(!lock.exists());
    assert_eq!(db.load_registry(&before.state.project_key).unwrap(), before);
}

#[test]
fn reviewed_source_reuses_the_original_box_checks_both_files_and_undoes_only_the_link() {
    let (_temp, mut session) = desk();
    let (mut parent, mut link) = drawing("paper", area(50, 250));
    parent.summary = "Original note".into();
    link.note = "Accepted suggestion".into();
    link.code = block("new", 2, 2, "🚀α = model(x)").code;
    let paper = session.plan_pdf_block(parent).unwrap();
    commit(&mut session, paper);
    let before = session.registry().clone();
    let plan = |session: &ProjectSession, link: Link| session.plan_source_link(link, &hash(SOURCE));
    let mut unverified = link.clone();
    unverified.code.snippet = "invented".into();
    unverified.code.hash = hash("invented");
    assert!(plan(&session, unverified).unwrap().verify().is_err());
    let mut invalid = link.clone();
    invalid.muted = true;
    assert!(plan(&session, invalid).is_err());
    let mut wrong = link.clone();
    wrong.theory.path = "papers/other.pdf".into();
    assert!(plan(&session, wrong).is_err());
    let prepare = |session: &ProjectSession| {
        let mut edit = plan(session, link.clone()).unwrap();
        edit.verify().unwrap();
        session.prepare_pdf_block_write(edit).unwrap()
    };
    for path in [
        session.root().join(CODE),
        session.root().join(&link.theory.path),
    ] {
        let original = fs::read(&path).unwrap();
        let write = prepare(&session);
        fs::write(&path, b"changed").unwrap();
        assert!(write.run().is_err());
        assert_eq!(session.registry(), &before);
        fs::write(path, original).unwrap();
    }
    let receipt = prepare(&session).run().unwrap();
    session.finish_pdf_block_write(receipt).unwrap();
    let saved = session.registry().file.clone();
    assert_eq!(saved.regions, before.file.regions);
    assert_eq!(saved.code_blocks, before.file.code_blocks);
    assert_eq!(saved.links.as_slice(), std::slice::from_ref(&link));
    let mut duplicate = link;
    duplicate.id = "repeat".into();
    assert!(plan(&session, duplicate.clone()).is_err());
    duplicate.code.start_column = Some(1);
    duplicate.code.end_column = Some(duplicate.code.snippet.encode_utf16().count() as u32 + 1);
    assert!(plan(&session, duplicate).is_err());
    assert_eq!(session.undo_with_history().unwrap().entities.len(), 1);
    assert_eq!(session.registry().file, before.file);
    session.redo().unwrap();
    assert_eq!(session.registry().file, saved);
}

#[test]
fn connecting_existing_blocks_rechecks_the_source_before_inserting_a_link() {
    let (_temp, mut session) = desk();
    let paper = session
        .plan_pdf_block(drawing("paper", area(50, 250)).0)
        .unwrap();
    commit(&mut session, paper);
    let code = session
        .plan_code_block(block("model", 3, 3, "return α"), &hash(SOURCE))
        .unwrap();
    commit(&mut session, code);
    let before = session.registry().clone();
    let prepare = |session: &ProjectSession| {
        let mut edit = session
            .plan_block_link("paper", "model", "wire".into(), &hash(SOURCE))
            .unwrap();
        edit.verify().unwrap();
        session.prepare_pdf_block_write(edit).unwrap()
    };
    let write = prepare(&session);
    let path = session.root().join(CODE);
    fs::write(&path, "external change").unwrap();
    assert!(write.run().is_err());
    assert_eq!(session.registry(), &before);
    assert_eq!(
        session
            .database
            .load_registry(session.project_key())
            .unwrap(),
        before
    );
    fs::write(path, SOURCE).unwrap();
    let receipt = prepare(&session).run().unwrap();
    assert!(session.close().is_err());
    session.finish_pdf_block_write(receipt).unwrap();
    let connected = session.registry().file.clone();
    assert_eq!(connected.links.len(), 1);
    assert_eq!(connected.regions, before.file.regions);
    assert_eq!(connected.code_blocks, before.file.code_blocks);
    assert_eq!(session.undo_with_history().unwrap().label, "connect_blocks");
    assert_eq!(session.registry().file, before.file);
    session.redo().unwrap();
    assert_eq!(session.registry().file, connected);
}
