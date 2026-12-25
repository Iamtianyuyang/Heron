use super::*;

fn set_anchor(session: &mut ProjectSession, code: CodeAnchor) {
    let mut link = session.registry().file.links[0].clone();
    link.code = code;
    session.upsert_link(link).unwrap();
}

fn columns(line: u32, start: u32, end: u32, snippet: &str) -> CodeAnchor {
    let mut code = block("selection", line, line, snippet).code;
    code.start_column = Some(start);
    code.end_column = Some(end);
    code
}

fn unpair(session: &ProjectSession, keep: bool) -> Result<BlockEdit, AppError> {
    session.plan_unpair("link_paper", "detached".into(), keep, &hash(SOURCE))
}

#[test]
fn last_parameter_keeps_exact_block_and_transfers_in_one_step() {
    let (_temp, mut session) = linked("变量说明", "原文");
    let root = session.root().to_owned();
    let data = session.data_dir().to_owned();
    let mut code = columns(2, 3, 4, "α");
    code.symbol = Some("α".into());
    set_anchor(&mut session, code.clone());
    let child = session
        .plan_pdf_block(drawing("child", area(100, 150)).0)
        .unwrap();
    commit(&mut session, child);
    evidence(&mut session, None);
    position(&mut session, "pdf-link-note:link_paper", 4);
    let before = session.registry().file.clone();
    let positions = session.margin_positions().to_vec();
    assert!(unpair(&session, false).is_err());
    assert!(disconnect(&session, true).unwrap().verify().is_err());
    let edit = unpair(&session, true).unwrap();
    commit(&mut session, edit);
    let after = session.registry().file.clone();
    assert!(after.links.is_empty());
    assert_eq!(after.code_blocks.len(), 1);
    assert_eq!(after.code_blocks[0].code, code);
    assert_eq!(after.code_blocks[0].color, 3);
    assert_eq!(get(&session, "child").parent_id.as_deref(), Some("paper"));
    assert_eq!(get(&session, "paper").summary, "原文\n\n变量说明");
    assert_eq!(after.evidence[0].link_id, None);
    assert_eq!(after.evidence[0].region_id.as_deref(), Some("paper"));
    let mut moved = positions.clone();
    moved[0].note_key = "pdf-region-note:paper".into();
    assert_eq!(session.margin_positions(), moved);
    session.close().unwrap();
    let mut session = open_project(&root, &data).unwrap();
    assert_eq!(session.registry().file, after);
    assert_eq!(
        session.undo_with_history().unwrap().label,
        "disconnect_blocks"
    );
    assert_eq!(session.registry().file, before);
    assert_eq!(session.margin_positions(), positions);
    session.redo().unwrap();
    assert_eq!(session.registry().file, after);
    assert_eq!(session.margin_positions(), moved);
    assert_eq!(fs::read_to_string(root.join(CODE)).unwrap(), SOURCE);
    assert_eq!(fs::read(root.join(PAPER)).unwrap(), BYTES);
}

#[test]
fn shared_parameters_detach_only_once() {
    let (_temp, mut session) = linked("", "");
    let code = columns(2, 7, 12, "model");
    set_anchor(&mut session, code.clone());
    let (region, mut link) = drawing("second", area(500, 550));
    link.code = code.clone();
    link.note.clear();
    session.create_region_link(region, link).unwrap();
    let edit = unpair(&session, false).unwrap();
    commit(&mut session, edit);
    assert!(session.registry().file.code_blocks.is_empty());
    let edit = session
        .plan_unpair("link_second", "last".into(), false, &hash(SOURCE))
        .unwrap();
    commit(&mut session, edit);
    let file = &session.registry().file;
    assert!(file.links.is_empty());
    assert_eq!(file.code_blocks.len(), 1);
    assert_eq!(file.code_blocks[0].code, code);
    assert_eq!(file.code_blocks[0].id, "last");
}

#[test]
fn legacy_columns_require_exact_utf16_ranges() {
    let (_temp, mut session) = linked("", "");
    let mut partial = columns(2, 7, 10, "mod");
    partial.symbol = Some("mod".into());
    for invalid in [columns(2, 2, 4, "α"), columns(2, 3, 4, "β"), partial] {
        set_anchor(&mut session, invalid);
        assert!(unpair(&session, false).unwrap().verify().is_err());
    }
    let legacy = columns(2, 7, 1, "model(x)");
    set_anchor(&mut session, legacy.clone());
    assert!(disconnect(&session, false).unwrap().verify().is_err());
    let edit = unpair(&session, false).unwrap();
    commit(&mut session, edit);
    assert_eq!(session.registry().file.code_blocks[0].code, legacy);
}

#[test]
fn rejects_non_parameters_and_changed_source() {
    let (_temp, mut session) = linked("", "");
    assert!(unpair(&session, false)
        .and_then(|mut edit| edit.verify())
        .is_err());
    set_anchor(&mut session, columns(3, 1, 1, "return α"));
    assert!(unpair(&session, false).unwrap().verify().is_err());
    let code = columns(2, 7, 12, "model");
    set_anchor(&mut session, code.clone());
    let mut edit = unpair(&session, false).unwrap();
    edit.verify().unwrap();
    let before = session.registry().clone();
    fs::write(session.root().join(CODE), format!("{SOURCE}# extra\n")).unwrap();
    assert!(session.commit_block_edit(edit).is_err());
    assert!(unpair(&session, false).unwrap().verify().is_err());
    assert_eq!(session.registry(), &before);
    fs::write(session.root().join(CODE), SOURCE).unwrap();
    let mut existing = block("independent", 2, 2, "model");
    existing.code = code;
    session.upsert_code_block(existing).unwrap();
    assert!(unpair(&session, false)
        .and_then(|mut edit| edit.verify())
        .is_err());
    let edit = disconnect(&session, false).unwrap();
    commit(&mut session, edit);
    assert_eq!(session.registry().file.code_blocks.len(), 1);
}
