use super::*;

fn parameter() -> (Region, Link) {
    let (region, mut link) = drawing("formula", area(50, 300));
    link.code = block("parameter", 2, 2, "α").code;
    link.code.start_column = Some(3);
    link.code.end_column = Some(4);
    link.code.symbol = Some("α".into());
    (region, link)
}

#[test]
fn verified_quick_write_adopts_the_child_and_links_the_parameter_in_one_undo_group() {
    let (_temp, mut session) = desk();
    let child = session
        .plan_pdf_block(drawing("child", area(100, 150)).0)
        .unwrap();
    commit(&mut session, child);
    let before = session.registry().clone();
    let (region, link) = parameter();
    let mut edit = session
        .plan_region_link(region, link.clone(), &hash(SOURCE))
        .unwrap();
    edit.verify().unwrap();
    let write = session.prepare_pdf_block_write(edit).unwrap();
    assert!(session.close().is_err());
    let receipt = write.run().unwrap();
    assert!(session.close().is_err());
    assert_eq!(session.registry(), &before);
    let state = session.finish_pdf_block_write(receipt).unwrap();
    assert_eq!(state.registry_revision, before.state.registry_revision + 1);
    let saved = session
        .database
        .load_registry(session.project_key())
        .unwrap();
    assert_eq!(session.registry(), &saved);
    assert_eq!(get(&session, "child").parent_id.as_deref(), Some("formula"));
    assert_eq!(saved.file.links, [link]);
    let undo = session.undo_with_history().unwrap();
    assert_eq!(undo.label, "create_region_link");
    assert_eq!(undo.entities.len(), 3);
    assert_eq!(session.registry().file, before.file);
    session.redo().unwrap();
    assert_eq!(session.registry().file, saved.file);
}

#[test]
fn external_parameter_rewrite_reports_stale_before_checking_the_identifier() {
    let (_temp, mut session) = desk();
    let before = session.registry().clone();
    let source = session.root().join(CODE);
    let yaml = session.root().join(LINKS_PATH);
    let original_yaml = fs::read(&yaml).unwrap();
    let (paper, mut link) = parameter();
    link.code = block("name", 2, 2, "model").code;
    link.code.start_column = Some(7);
    link.code.end_column = Some(12);
    link.code.symbol = Some("model".into());
    let mut edit = session
        .plan_region_link(paper, link, &hash(SOURCE))
        .unwrap();
    let changed = SOURCE.replace("model", "other");
    fs::write(&source, &changed).unwrap();
    assert!(matches!(
        edit.verify(),
        Err(AppError::Validation(message)) if message == "项目、文件或块已变化，请重新选择。"
    ));
    assert!(session.commit_block_edit(edit).is_err());
    assert_eq!(session.registry(), &before);
    session.reload().unwrap();
    assert_eq!(session.registry(), &before);
    assert!(session.undo().is_err());
    assert_eq!(fs::read(yaml).unwrap(), original_yaml);
    assert_eq!(fs::read_to_string(source).unwrap(), changed);
}

#[test]
fn quick_pair_checks_original_bytes_and_does_not_adopt_children_on_failure() {
    let (_temp, mut session) = desk();
    let inner = session
        .plan_pdf_block(drawing("child", area(100, 150)).0)
        .unwrap();
    commit(&mut session, inner);
    let before = session.registry().clone();
    let source = session.root().join(CODE);
    let paper = session.root().join(PAPER);
    let plan = |session: &ProjectSession| {
        let (region, link) = parameter();
        session
            .plan_region_link(region, link, &hash(SOURCE))
            .unwrap()
    };
    let unchecked = plan(&session);
    assert!(session.commit_block_edit(unchecked).is_err());
    let mut edit = plan(&session);
    fs::write(&source, SOURCE.replace("header", "change")).unwrap();
    assert!(edit.verify().is_err());
    fs::write(&source, SOURCE).unwrap();
    edit.verify().unwrap();
    fs::write(&source, format!("{SOURCE}# external")).unwrap();
    assert!(session.commit_block_edit(edit).is_err());
    fs::write(&source, SOURCE).unwrap();
    let mut edit = plan(&session);
    edit.verify().unwrap();
    fs::write(&paper, b"%PDF-replaced").unwrap();
    assert!(session.commit_block_edit(edit).is_err());
    assert!(plan(&session).verify().is_err());
    assert_eq!(session.registry(), &before);
    assert_eq!(session.state(), &before.state);
    session.reload().unwrap();
    assert_eq!(session.registry(), &before);
    assert_eq!(
        session.undo_with_history().unwrap().label,
        "create_pdf_block"
    );
    assert!(session.registry().file.regions.is_empty());
}

#[test]
fn quick_pair_rejects_wrong_identity_partial_symbols_and_split_surrogates() {
    let (_temp, mut session) = desk();
    let before = session.registry().clone();
    let (region, link) = parameter();
    let mut wrong_target = link.clone();
    wrong_target.region_id = Some("other".into());
    let mut wrong_path = link.clone();
    wrong_path.theory.path = "papers/other.pdf".into();
    let mut wrong_quote = link.clone();
    wrong_quote.theory.quote.hash = hash("other");
    for invalid in [wrong_target, wrong_path, wrong_quote] {
        assert!(session
            .plan_region_link(region.clone(), invalid, &hash(SOURCE))
            .is_err());
    }
    let mut wrong_hash = link.clone();
    wrong_hash.code.hash = hash("other");
    assert!(session
        .plan_region_link(region.clone(), wrong_hash, &hash(SOURCE))
        .unwrap()
        .verify()
        .is_err());
    for (left, right, text, symbol) in [
        (2, 4, "α", "α"),
        (3, 4, "α", "other"),
        (7, 11, "mode", "mode"),
        (8, 12, "odel", "odel"),
        (7, 15, "model(x)", "model(x)"),
        (7, 12, "other", "other"),
    ] {
        let mut invalid = link.clone();
        invalid.code = block("invalid", 2, 2, text).code;
        invalid.code.start_column = Some(left);
        invalid.code.end_column = Some(right);
        invalid.code.symbol = Some(symbol.into());
        assert!(session
            .plan_region_link(region.clone(), invalid, &hash(SOURCE))
            .and_then(|mut edit| edit.verify())
            .is_err());
    }
    assert_eq!(session.registry(), &before);
    session.reload().unwrap();
    assert_eq!(session.registry(), &before);
    assert!(session.undo().is_err());
}

#[test]
fn quick_parameter_requires_a_whole_unicode_name_but_ordinary_columns_do_not() {
    let (_temp, session) = desk();
    let text = "# header\r\n🚀参数\u{301}\r\nx² = $a\u{200c}b\u{200d}c\r\n";
    fs::write(session.root().join(CODE), text).unwrap();
    let (region, mut link) = parameter();
    link.code = block("partial", 2, 2, "参数").code;
    link.code.start_column = Some(3);
    link.code.end_column = Some(5);
    let verify = |link| {
        session
            .plan_region_link(region.clone(), link, &hash(text))
            .unwrap()
            .verify()
    };
    verify(link.clone()).unwrap();
    link.code.symbol = Some(link.code.snippet.clone());
    assert!(verify(link.clone()).is_err());
    for (line, left, right, name) in [
        (2, 3, 6, "参数\u{301}"),
        (3, 1, 2, "x"),
        (3, 6, 12, "$a\u{200c}b\u{200d}c"),
    ] {
        link.code = block("full", line, line, name).code;
        link.code.symbol = Some(name.into());
        link.code.start_column = Some(left);
        link.code.end_column = Some(right);
        verify(link.clone()).unwrap();
    }
    link.code.end_column = Some(1);
    assert!(verify(link).is_err());
}

#[test]
fn quick_link_rejects_ambiguous_line_numbers_even_when_another_line_matches() {
    let (_temp, session) = desk();
    let (region, mut link) = parameter();
    for separator in ['\u{b}', '\u{c}', '\u{85}', '\u{2028}', '\u{2029}'] {
        let text = format!("first{separator}x\nx\n");
        fs::write(session.root().join(CODE), &text).unwrap();
        let verify = |link| {
            session
                .plan_region_link(region.clone(), link, &hash(&text))
                .unwrap()
                .verify()
        };
        link.code = block("duplicate", 2, 2, "x").code;
        assert!(
            matches!(verify(link.clone()), Err(AppError::Validation(message)) if message.contains("特殊换行符"))
        );
        link.code.start_column = Some(1);
        link.code.end_column = Some(2);
        link.code.symbol = Some("x".into());
        assert!(verify(link.clone()).is_err());
        link.code = block("before", 1, 1, "first").code;
        link.code.start_column = Some(1);
        link.code.end_column = Some(6);
        verify(link.clone()).unwrap();
    }
}

#[test]
fn quick_parameter_and_multiline_link_each_commit_as_one_undo_group() {
    let (_temp, mut session) = desk();
    let (region, link) = parameter();
    let edit = session
        .plan_region_link(region, link, &hash(SOURCE))
        .unwrap();
    commit(&mut session, edit);
    let first = session.registry().file.clone();
    let (child, mut selection) = drawing("child", area(100, 150));
    selection.code = block("lines", 2, 3, "α = model(x)\nreturn α").code;
    selection.code.start_column = Some(3);
    selection.code.end_column = Some(1);
    let edit = session
        .plan_region_link(child, selection, &hash(SOURCE))
        .unwrap();
    commit(&mut session, edit);
    assert_eq!(get(&session, "child").parent_id.as_deref(), Some("formula"));
    let both = session.registry().file.clone();
    assert_eq!(
        session.undo_with_history().unwrap().label,
        "create_region_link"
    );
    assert_eq!(session.registry().file, first);
    session.undo().unwrap();
    assert!(session.registry().file.links.is_empty());
    session.redo().unwrap();
    session.redo().unwrap();
    assert_eq!(session.registry().file, both);
    assert_eq!(
        fs::read_to_string(session.root().join(CODE)).unwrap(),
        SOURCE
    );
}

fn reviewed_fixture() -> (Region, Link, Vec<(Region, Link)>) {
    let (parent, mut main) = drawing("step", area(10, 800));
    main.code = block("source", 2, 2, "🚀α = model(x)").code;
    let (mut child, pair) = parameter();
    child.parent_id = Some(parent.id.clone());
    let (mut other, mut second) = drawing("model", area(320, 430));
    other.parent_id = Some(parent.id.clone());
    second.code = block("id", 2, 2, "model").code;
    second.code.start_column = Some(7);
    second.code.end_column = Some(12);
    second.code.symbol = Some("model".into());
    (parent, main, vec![(child, pair), (other, second)])
}

#[test]
fn numbered_review_is_one_checked_write_and_can_fill_an_existing_link() {
    for existing in [false, true] {
        let (_temp, mut session) = desk();
        add(&mut session, "untouched", 900, 1200);
        let (parent, main, pairs) = reviewed_fixture();
        if existing {
            let mut saved = main.clone();
            saved.note = "original note".into();
            session.create_region_link(parent.clone(), saved).unwrap();
        }
        let original = session.registry().clone();
        let mut edit = session
            .plan_reviewed_links((!existing).then_some(parent), main, &hash(SOURCE), pairs)
            .unwrap();
        edit.verify().unwrap();
        let receipt = session
            .prepare_pdf_block_write(edit)
            .unwrap()
            .run()
            .unwrap();
        session.finish_pdf_block_write(receipt).unwrap();
        let saved = session.registry().clone();
        assert_eq!(saved.file.links.len(), 4);
        assert_eq!(saved.file.regions.len(), 4);
        saved.file.validate().unwrap();
        assert_eq!(
            saved.state.registry_revision,
            original.state.registry_revision + 1
        );
        session.reload().unwrap();
        assert_eq!(&saved, session.registry());
        session.undo().unwrap();
        assert_eq!(session.registry().file, original.file);
        session.redo().unwrap();
        assert_eq!(session.registry().file, saved.file);
    }
}

#[test]
fn numbered_review_rolls_back_bad_child_and_rechecks_source_inside_writer() {
    let (_temp, session) = desk();
    let before = session.registry().clone();
    for fail in 0..3 {
        let (parent, main, mut pairs) = reviewed_fixture();
        if fail == 0 {
            pairs[1].1.id = pairs[0].1.id.clone();
        }
        if fail == 1 {
            pairs[1].1.code.end_column = Some(10);
        }
        let mut edit = session
            .plan_reviewed_links(Some(parent), main, &hash(SOURCE), pairs)
            .unwrap();
        if fail == 1 {
            assert!(edit.verify().is_err());
            continue;
        }
        edit.verify().unwrap();
        let write = session.prepare_pdf_block_write(edit).unwrap();
        if fail == 2 {
            fs::write(session.root().join(CODE), format!("{SOURCE}# change")).unwrap();
        }
        assert!(write.run().is_err());
        assert_eq!(
            session
                .database
                .load_registry(session.project_key())
                .unwrap(),
            before
        );
    }
}
