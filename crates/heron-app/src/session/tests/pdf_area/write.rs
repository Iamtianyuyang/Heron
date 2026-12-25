use super::*;

#[test]
fn pdf_area_receipt_reorders_recaptured_children_around_untouched_text() {
    let (_temp, mut session) = setup();
    for (name, start) in [
        ("before", 550),
        ("first", 200),
        ("middle", 600),
        ("third", 300),
        ("upper", 650),
    ] {
        let (mut child, link) = region_link::pair(name, &format!("link_{name}"));
        child.theory.area = Some(area(start, start + 20));
        session.create_region_link(child, link).unwrap();
    }
    add(&mut session, "root", 100, 500);
    for name in ["first", "third"] {
        assert_eq!(get(&session, name).parent_id.as_deref(), Some("root"));
    }
    for name in ["before", "middle", "upper"] {
        assert!(get(&session, name).parent_id.is_none());
    }
    let before = session.registry().clone();
    let mut plan = session
        .begin_pdf_area_edit("root", &area(100, 500))
        .unwrap();
    let next = area(110, 510);
    assert!(session.prepare_pdf_area_write(&plan, &next).is_err());
    plan.verify_pdf().unwrap();
    let write = session.prepare_pdf_area_write(&plan, &next).unwrap();
    assert!(session.close().is_err());
    let receipt = write
        .run(|rect| match rect.left {
            210 => Some("zulu".into()),
            310 => Some("alpha".into()),
            _ => panic!("unexpected recapture"),
        })
        .unwrap();
    assert!(session.close().is_err());
    assert_eq!(session.registry(), &before);
    session.finish_pdf_area_write(receipt).unwrap();
    let saved = session
        .database
        .load_registry(session.project_key())
        .unwrap();
    assert_eq!(session.registry(), &saved);
    assert_eq!(get(&session, "first").theory.start.text, "zulu");
    assert_eq!(get(&session, "middle").theory.start.text, "anchor");
    assert_eq!(get(&session, "third").theory.start.text, "alpha");
    let order = saved
        .file
        .regions
        .iter()
        .filter(|region| region.theory.path == PAPER)
        .map(|region| region.id.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        order,
        ["root", "third", "before", "middle", "upper", "first"]
    );
    assert_eq!(session.undo_with_history().unwrap().entities.len(), 6);
    assert_eq!(session.registry().file, before.file);
    session.redo().unwrap();
    assert_eq!(session.registry().file, saved.file);
}

#[test]
fn pdf_area_write_requires_its_original_live_session() {
    let (_temp, mut session) = setup();
    let (_other_temp, mut other) = setup();
    for project in [&mut session, &mut other] {
        add(project, "root", 100, 500);
    }
    let mut plan = session
        .begin_pdf_area_edit("root", &area(100, 500))
        .unwrap();
    plan.verify_pdf().unwrap();
    let next = area(110, 510);
    assert!(other.prepare_pdf_area_write(&plan, &next).is_err());
    let write = session.prepare_pdf_area_write(&plan, &next).unwrap();
    let before = session.registry().clone();
    let database = session.database.clone();
    let key = session.project_key().to_owned();
    drop(session);
    assert!(write.run(|_| None).is_err());
    assert_eq!(database.load_registry(&key).unwrap(), before);
}

#[test]
fn pdf_area_unchanged_geometry_skips_verification_but_checks_revision() {
    let (_temp, mut session) = setup();
    add(&mut session, "root", 100, 500);
    let before = session.registry().clone();
    let rect = area(100, 500);
    let plan = session.begin_pdf_area_edit("root", &rect).unwrap();
    fs::write(session.root().join(PAPER), b"different").unwrap();
    session
        .commit_pdf_area_edit_with_text(&plan, &rect, |_| panic!("unexpected recapture"))
        .unwrap();
    assert_eq!(session.registry(), &before);
    add(&mut session, "other", 600, 700);
    assert!(session.commit_pdf_area_edit(&plan, &rect).is_err());
}
