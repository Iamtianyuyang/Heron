use super::*;

mod unpair;

fn linked(note: &str, summary: &str) -> (tempfile::TempDir, ProjectSession) {
    let (temp, mut session) = desk();
    let (mut region, mut link) = drawing("paper", area(50, 250));
    region.summary = summary.into();
    region.color = Some(3);
    link.code = block("old", 3, 3, "return α").code;
    link.note = note.into();
    session.create_region_link(region, link).unwrap();
    (temp, session)
}

fn disconnect(session: &ProjectSession, keep: bool) -> Result<BlockEdit, AppError> {
    session.plan_disconnect("link_paper", "old".into(), keep, &hash(SOURCE))
}

fn rewire(session: &ProjectSession, target: BlockTarget<'_>) -> Result<BlockEdit, AppError> {
    session.plan_rewire("link_paper", target, "old".into(), &hash(SOURCE))
}

fn position(session: &mut ProjectSession, key: &str, page: u32) {
    session
        .upsert_margin_position(margin_position(
            PAPER, key, page, 20_000, 60_000, 40_000, true,
        ))
        .unwrap();
}

fn evidence(session: &mut ProjectSession, owner: Option<&str>) {
    session
        .upsert_evidence(Evidence {
            id: "result".into(),
            link_id: Some("link_paper".into()),
            region_id: owner.map(str::to_owned),
            path: "experiments/result.json".into(),
            note: "loss".into(),
            created_at: String::new(),
        })
        .unwrap();
}

#[test]
fn both_ends_rewire_in_place_and_the_last_detach_keeps_the_blocks() {
    let (_temp, mut session) = linked("", "");
    let edit = session
        .plan_pdf_block(drawing("detail", area(100, 150)).0)
        .unwrap();
    commit(&mut session, edit);
    let mut model = block("model", 2, 2, "model");
    model.code.start_column = Some(7);
    model.code.end_column = Some(12);
    let edit = session
        .plan_code_block(model.clone(), &hash(SOURCE))
        .unwrap();
    commit(&mut session, edit);
    let original = session.registry().file.clone();
    assert!(rewire(&session, BlockTarget::Paper("paper")).is_err());
    assert!(rewire(&session, BlockTarget::Code("link_paper")).is_err());
    let edit = rewire(&session, BlockTarget::Paper("detail")).unwrap();
    commit(&mut session, edit);
    let paper = session.registry().file.clone();
    assert_eq!(paper.links[0].region_id.as_deref(), Some("detail"));
    assert_eq!(
        paper.links[0].theory.quote,
        get(&session, "detail").theory.start
    );
    assert_eq!(paper.links[0].id, "link_paper");
    assert_eq!(paper.code_blocks, original.code_blocks);
    let edit = rewire(&session, BlockTarget::Code("model")).unwrap();
    commit(&mut session, edit);
    let code = session.registry().file.clone();
    assert_eq!(code.links[0].id, "link_paper");
    assert_eq!(code.links[0].code, model.code);
    assert_eq!(code.code_blocks.len(), 2);
    assert_eq!(
        code.code_blocks
            .iter()
            .find(|block| block.id == "old")
            .unwrap()
            .code,
        original.links[0].code
    );
    let edit = disconnect(&session, false).unwrap();
    commit(&mut session, edit);
    let after = session.registry().file.clone();
    assert!(after.links.is_empty());
    assert_eq!(after.code_blocks, code.code_blocks);
    assert_eq!(after.regions, original.regions);
    for (label, before) in [
        ("disconnect_blocks", code),
        ("rewire_link", paper),
        ("rewire_link", original),
    ] {
        assert_eq!(session.undo_with_history().unwrap().label, label);
        assert_eq!(session.registry().file, before);
    }
    for _ in 0..3 {
        session.redo().unwrap();
    }
    assert_eq!(session.registry().file, after);
}

#[test]
fn a_shared_link_only_anchor_is_materialized_once() {
    let (_temp, mut session) = linked("", "");
    let edit = session
        .plan_pdf_block(drawing("next", area(500, 550)).0)
        .unwrap();
    commit(&mut session, edit);
    let edit = session
        .plan_block_link("next", "link_paper", "another".into(), &hash(SOURCE))
        .unwrap();
    commit(&mut session, edit);
    assert!(rewire(&session, BlockTarget::Paper("next")).is_err());
    let edit = session
        .plan_disconnect("another", "old".into(), false, &hash(SOURCE))
        .unwrap();
    commit(&mut session, edit);
    assert!(session.registry().file.code_blocks.is_empty());
    assert!(session
        .plan_disconnect("link_paper", "next".into(), false, &hash(SOURCE))
        .is_err());
    let edit = disconnect(&session, false).unwrap();
    commit(&mut session, edit);
    let blocks = &session.registry().file.code_blocks;
    assert_eq!(blocks.len(), 1);
    assert_eq!(blocks[0].color, 3);
    assert_eq!(blocks[0].id, "old");
}

#[test]
fn explicit_transfer_round_trips_summary_evidence_and_both_position_keys() {
    let (_temp, mut session) = linked("  关联备注  ", "原文注解");
    let root = session.root().to_owned();
    let data = session.data_dir().to_owned();
    let yaml = fs::read(root.join(LINKS_PATH)).unwrap();
    evidence(&mut session, None);
    position(&mut session, "pdf-link-note:link_paper", 4);
    position(&mut session, "link-note:link_paper", 0);
    let before = session.registry().file.clone();
    let positions = session.margin_positions().to_vec();
    assert!(disconnect(&session, false).is_err());
    assert!(rewire(&session, BlockTarget::Code("missing")).is_err());
    let edit = disconnect(&session, true).unwrap();
    commit(&mut session, edit);
    let saved = session.registry().clone();
    assert_eq!(saved.file.regions[0].summary, "原文注解\n\n  关联备注  ");
    assert_eq!(saved.file.evidence[0].link_id, None);
    assert_eq!(saved.file.evidence[0].region_id.as_deref(), Some("paper"));
    let mut moved = positions.clone();
    moved[0].note_key = "paper".into();
    moved[1].note_key = "pdf-region-note:paper".into();
    assert_eq!(session.margin_positions(), moved);
    drop(session);
    let mut session = open_project(&root, &data).unwrap();
    assert_eq!(session.registry(), &saved);
    assert_eq!(session.margin_positions(), moved);
    let undo = session.undo_with_history().unwrap();
    assert_eq!(undo.label, "disconnect_blocks");
    assert_eq!(undo.entities.len(), 8);
    assert_eq!(session.registry().file, before);
    assert_eq!(session.margin_positions(), positions);
    session.redo().unwrap();
    assert_eq!(session.registry().file, saved.file);
    assert_eq!(session.margin_positions(), moved);
    assert_eq!(fs::read(root.join(LINKS_PATH)).unwrap(), yaml);
    assert_eq!(fs::read_to_string(root.join(CODE)).unwrap(), SOURCE);
}

#[test]
fn transfer_conflicts_roll_back_every_row_even_after_the_first_move() {
    for case in [
        "occupied",
        "wrong page",
        "missing note",
        "overflow",
        "owner",
    ] {
        let note = if case == "missing note" { "" } else { "note" };
        let summary = if case == "overflow" {
            "汉".repeat(666)
        } else {
            "original".into()
        };
        let (_temp, mut session) = linked(note, &summary);
        position(
            &mut session,
            "pdf-link-note:link_paper",
            if case == "wrong page" { 2 } else { 4 },
        );
        position(&mut session, "link-note:link_paper", 0);
        if case == "occupied" {
            position(&mut session, "paper", 0);
        }
        if case == "owner" {
            let edit = session
                .plan_pdf_block(drawing("unrelated", area(400, 500)).0)
                .unwrap();
            commit(&mut session, edit);
            evidence(&mut session, Some("unrelated"));
        }
        let before = session.registry().clone();
        let positions = session.margin_positions().to_vec();
        let mut edit = disconnect(&session, true).unwrap();
        edit.verify().unwrap();
        assert!(session.commit_block_edit(edit).is_err(), "{case}");
        assert_eq!(session.registry(), &before);
        session.reload().unwrap();
        assert_eq!(session.registry(), &before);
        assert_eq!(session.margin_positions(), positions);
    }
}

#[test]
fn evidence_only_requires_transfer_and_identical_notes_do_not_duplicate() {
    for note in ["", "existing"] {
        let (_temp, mut session) = linked(note, "existing");
        evidence(&mut session, Some("paper"));
        assert!(disconnect(&session, false).is_err());
        let edit = disconnect(&session, true).unwrap();
        commit(&mut session, edit);
        assert_eq!(get(&session, "paper").summary, "existing");
        assert_eq!(session.registry().file.evidence[0].link_id, None);
    }
}

#[test]
fn unconfirmed_muted_and_cross_document_positions_block_edits() {
    let (_temp, mut session) = linked("", "");
    let original = session.registry().file.links[0].clone();
    for case in ["muted", "draft", "reference", "heading"] {
        let mut link = original.clone();
        match case {
            "muted" => link.muted = true,
            "draft" => link.review = Review::Draft,
            "reference" => link.role = heron_domain::links::Role::Reference,
            _ => link.theory.heading.push("different".into()),
        }
        session.upsert_link(link).unwrap();
        assert!(disconnect(&session, true).is_err(), "{case}");
    }
    session.upsert_link(original).unwrap();
    session
        .upsert_margin_position(margin_position(
            "papers/other.pdf",
            "pdf-link-note:link_paper",
            4,
            50_000,
            60_000,
            70_000,
            true,
        ))
        .unwrap();
    assert!(disconnect(&session, true).is_err());
}

#[test]
fn stale_parameters_and_out_of_scope_targets_cannot_change_a_wire() {
    let (_temp, mut session) = linked("", "");
    for name in ["page", "digest", "paper_path"] {
        let mut other = drawing(name, area(100, 150)).0;
        match name {
            "page" => other.theory.area.as_mut().unwrap().page += 1,
            "digest" => other.theory.area.as_mut().unwrap().digest = "a".repeat(64),
            _ => other.theory.path = "papers/elsewhere.pdf".into(),
        }
        session.upsert_region(other).unwrap();
        assert!(rewire(&session, BlockTarget::Paper(name)).is_err());
    }
    let mut other = block("target", 2, 2, "wrong");
    session.upsert_code_block(other.clone()).unwrap();
    assert!(rewire(&session, BlockTarget::Code("target"))
        .unwrap()
        .verify()
        .is_err());
    other.code.path = "code/other.py".into();
    session.upsert_code_block(other).unwrap();
    assert!(rewire(&session, BlockTarget::Code("target")).is_err());
    let mut edit = disconnect(&session, false).unwrap();
    edit.verify().unwrap();
    let mut link = session.registry().file.links[0].clone();
    link.code = block("model", 2, 2, "model").code;
    link.code.start_column = Some(7);
    link.code.end_column = Some(12);
    session.upsert_link(link).unwrap();
    let saved = session.registry().clone();
    assert!(session.commit_block_edit(edit).is_err());
    assert!(disconnect(&session, true).unwrap().verify().is_err());
    assert_eq!(session.registry(), &saved);
}
