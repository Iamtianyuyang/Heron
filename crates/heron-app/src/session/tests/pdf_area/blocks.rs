use super::*;
use crate::CodeAnchor;
use heron_domain::Failure;

mod paper;
mod ports;
mod quick_link;
mod resize;
mod wire;

const CODE: &str = "code/main.py";
const SOURCE: &str = "# header\r\n🚀α = model(x)\r\nreturn α\r\n";

fn hash(text: &str) -> String {
    format!("sha256:{}", sha256_hex(text.as_bytes()))
}

fn desk() -> (tempfile::TempDir, ProjectSession) {
    let (temp, session) = setup();
    fs::create_dir(session.root().join("code")).unwrap();
    fs::write(session.root().join(CODE), SOURCE).unwrap();
    (temp, session)
}

fn block(id: &str, start: u32, end: u32, snippet: &str) -> CodeBlock {
    CodeBlock {
        id: id.into(),
        color: 5,
        code: CodeAnchor {
            path: CODE.into(),
            symbol: None,
            language: Some("python".into()),
            start,
            end,
            start_column: None,
            end_column: None,
            snippet: snippet.into(),
            hash: hash(snippet.trim()),
        },
    }
}

fn commit(session: &mut ProjectSession, mut edit: BlockEdit) {
    let before = session.state().registry_revision;
    edit.verify().unwrap();
    let state = session.commit_block_edit(edit).unwrap();
    assert_eq!(state.registry_revision, before + 1);
    session.registry().file.validate().unwrap();
}

#[test]
fn independent_blocks_and_many_to_many_wires_survive_restart_and_each_undo() {
    let (_temp, mut session) = desk();
    let root = session.root().to_owned();
    let data = session.data_dir().to_owned();
    let yaml = fs::read(root.join(LINKS_PATH)).unwrap();
    let mut history = vec![];
    for (id, rect) in [("inner", area(100, 150)), ("outer", area(50, 250))] {
        let edit = session.plan_pdf_block(drawing(id, rect).0).unwrap();
        history.push(("create_pdf_block", session.registry().file.clone()));
        commit(&mut session, edit);
    }
    assert_eq!(get(&session, "inner").parent_id.as_deref(), Some("outer"));
    assert_ne!(get(&session, "inner").color, get(&session, "outer").color);
    let mut first = block("model", 2, 2, "model");
    first.code.start_column = Some(7);
    first.code.end_column = Some(12);
    let last = block("return", 3, 3, "return α");
    for code in [first.clone(), last.clone()] {
        let edit = session.plan_code_block(code, &hash(SOURCE)).unwrap();
        history.push(("create_code_block", session.registry().file.clone()));
        commit(&mut session, edit);
    }
    assert!(session.registry().file.links.is_empty());
    let endpoints = session.registry().file.clone();
    for (paper, code, wire) in [
        ("inner", "model", "one"),
        ("outer", "model", "two"),
        ("outer", "return", "three"),
    ] {
        let edit = session
            .plan_block_link(paper, code, wire.into(), &hash(SOURCE))
            .unwrap();
        history.push(("connect_blocks", session.registry().file.clone()));
        commit(&mut session, edit);
    }
    let saved = session.registry().clone();
    assert_eq!(saved.file.regions, endpoints.regions);
    assert_eq!(saved.file.code_blocks, endpoints.code_blocks);
    assert_eq!(
        saved
            .file
            .links
            .iter()
            .filter(|link| link.code == first.code)
            .count(),
        2
    );
    let mut duplicate = first.clone();
    duplicate.id = "different".into();
    duplicate.code.language = None;
    assert!(session.plan_code_block(duplicate, &hash(SOURCE)).is_err());
    assert!(session
        .plan_block_link("inner", "one", "again".into(), &hash(SOURCE))
        .is_err());
    assert!(session
        .plan_pdf_block(drawing("repeat", area(50, 250)).0)
        .is_err());
    assert_eq!(session.registry(), &saved);
    drop(session);

    let mut session = open_project(&root, &data).unwrap();
    assert_eq!(session.registry(), &saved);
    for (label, previous) in history.iter().rev() {
        let undo = session.undo_with_history().unwrap();
        assert_eq!(undo.label, *label);
        let mut expected = previous.clone();
        expected.schema = saved.file.schema;
        assert_eq!(session.registry().file, expected);
    }
    for (label, _) in history {
        assert_eq!(session.redo_with_history().unwrap().label, label);
    }
    assert_eq!(session.registry().file, saved.file);
    session.remove_link("one").unwrap();
    session.remove_link("two").unwrap();
    assert_eq!(session.registry().file.code_blocks, endpoints.code_blocks);
    assert_eq!(fs::read(root.join(LINKS_PATH)).unwrap(), yaml);
    assert_eq!(fs::read_to_string(root.join(CODE)).unwrap(), SOURCE);
}

#[test]
fn removing_one_code_block_preserves_nested_ranges_links_and_source() {
    let (_temp, mut session) = desk();
    let edit = session
        .plan_pdf_block(drawing("paper", area(100, 150)).0)
        .unwrap();
    commit(&mut session, edit);
    let outer = block("outer", 2, 2, "🚀α = model(x)");
    let mut inner = block("inner", 2, 2, "model");
    inner.code.start_column = Some(7);
    inner.code.end_column = Some(12);
    for code in [outer, inner.clone()] {
        let edit = session.plan_code_block(code, &hash(SOURCE)).unwrap();
        commit(&mut session, edit);
    }
    let edit = session
        .plan_block_link("paper", "inner", "wire".into(), &hash(SOURCE))
        .unwrap();
    commit(&mut session, edit);
    let before = session.registry().file.clone();
    let revision = session.state().registry_revision;
    assert!(matches!(
        session.remove_code_block("inner"),
        Err(AppError::Workspace(Failure::Validation(_)))
    ));
    assert_eq!(session.state().registry_revision, revision);
    assert_eq!(session.registry().file, before);
    session.remove_code_block("outer").unwrap();
    assert_eq!(session.state().registry_revision, revision + 1);
    session.reload().unwrap();
    let mut after = before.clone();
    after.code_blocks = vec![inner];
    assert_eq!(session.registry().file, after);
    assert_eq!(
        session.undo_with_history().unwrap().label,
        "remove_code_block"
    );
    assert_eq!(session.registry().file, before);
    assert_eq!(
        session.redo_with_history().unwrap().label,
        "remove_code_block"
    );
    assert_eq!(session.registry().file, after);
    assert_eq!(
        fs::read_to_string(session.root().join(CODE)).unwrap(),
        SOURCE
    );
}

#[test]
fn exact_columns_require_the_real_text_even_across_newlines_and_truncated_previews() {
    let (_temp, session) = desk();
    let mut selection = block("selected", 2, 3, "α = model(x)\nreturn α");
    selection.code.start_column = Some(3);
    selection.code.end_column = Some(1);
    let verify = |block| {
        session
            .plan_code_block(block, &hash(SOURCE))
            .unwrap()
            .verify()
    };
    verify(selection.clone()).unwrap();
    for (start, end) in [(2, 1), (3, 8), (3, 10), (20, 1)] {
        let mut invalid = selection.clone();
        invalid.code.start_column = Some(start);
        invalid.code.end_column = Some(end);
        assert!(verify(invalid).is_err());
    }
    selection.code.hash = hash("wrong");
    assert!(verify(selection).is_err());
    let text = "汉".repeat(1500);
    fs::write(session.root().join(CODE), &text).unwrap();
    let mut large = block("large", 1, 1, &text[..3999]);
    large.code.hash = hash(&text);
    let check = |block| {
        session
            .plan_code_block(block, &hash(&text))
            .unwrap()
            .verify()
    };
    check(large.clone()).unwrap();
    large.code.hash = hash(&large.code.snippet);
    assert!(check(large).is_err());
}

#[test]
fn block_verification_removes_exactly_one_utf8_or_utf16_bom() {
    let (_temp, session) = desk();
    for bytes in [
        b"\xef\xbb\xbf\xef\xbb\xbfx".as_slice(),
        b"\xff\xfe\xff\xfex\0".as_slice(),
        b"\xfe\xff\xfe\xff\0x".as_slice(),
    ] {
        fs::write(session.root().join(CODE), bytes).unwrap();
        let original = format!("sha256:{}", sha256_hex(bytes));
        let verify = |text| {
            session
                .plan_code_block(block("first", 1, 1, text), &original)
                .unwrap()
                .verify()
        };
        verify("\u{feff}x").unwrap();
        assert!(verify("x").is_err());
    }
}

#[test]
fn first_line_blocks_and_rewiring_share_the_quick_parameters_bom_view_and_raw_hash() {
    let (_temp, mut session) = desk();
    let visible = "变量 = 1\r\nreturn 变量\r\n";
    let file = format!("\u{feff}{visible}");
    fs::write(session.root().join(CODE), &file).unwrap();
    let original = hash(&file);
    let (paper, mut parameter) = drawing("symbol", area(100, 150));
    parameter.code = block("parameter", 1, 1, "变量").code;
    parameter.code.start_column = Some(1);
    parameter.code.end_column = Some(3);
    parameter.code.symbol = Some("变量".into());
    assert!(session
        .plan_region_link(paper.clone(), parameter.clone(), &hash(visible))
        .unwrap()
        .verify()
        .is_err());
    let edit = session
        .plan_region_link(paper, parameter, &original)
        .unwrap();
    commit(&mut session, edit);
    let first = block("first", 1, 1, "变量 = 1");
    let edit = session.plan_code_block(first.clone(), &original).unwrap();
    commit(&mut session, edit);
    let (paper, mut plain) = drawing("other", area(200, 250));
    plain.code = block("second", 2, 2, "return 变量").code;
    plain.note.clear();
    let edit = session.plan_region_link(paper, plain, &original).unwrap();
    commit(&mut session, edit);
    let edit = session
        .plan_rewire(
            "link_other",
            BlockTarget::Code("first"),
            "old".into(),
            &original,
        )
        .unwrap();
    commit(&mut session, edit);
    assert!(session
        .registry()
        .file
        .links
        .iter()
        .any(|link| link.id == "link_other" && link.code == first.code));
    assert_eq!(fs::read_to_string(session.root().join(CODE)).unwrap(), file);
}

#[test]
fn no_unverified_stale_or_conflicting_plan_is_published() {
    let (_temp, mut session) = desk();
    let paper = drawing("paper", area(100, 150)).0;
    let code = block("code", 3, 3, "return α");
    let edit = session
        .plan_code_block(code.clone(), &hash(SOURCE))
        .unwrap();
    assert!(session.commit_block_edit(edit).is_err());
    let mut obsolete = session.plan_pdf_block(paper.clone()).unwrap();
    obsolete.verify().unwrap();
    let edit = session
        .plan_code_block(code.clone(), &hash(SOURCE))
        .unwrap();
    commit(&mut session, edit);
    assert!(session.commit_block_edit(obsolete).is_err());
    let edit = session.plan_pdf_block(paper).unwrap();
    commit(&mut session, edit);
    let saved = session.registry().clone();
    let plan = |session: &ProjectSession| {
        session
            .plan_block_link("paper", "code", "wire".into(), &hash(SOURCE))
            .unwrap()
    };
    let mut late = plan(&session);
    late.verify().unwrap();
    fs::write(session.root().join(CODE), format!("{SOURCE}# changed")).unwrap();
    assert!(session.commit_block_edit(late).is_err());
    assert!(plan(&session).verify().is_err());
    fs::write(session.root().join(CODE), SOURCE).unwrap();
    let mut late = plan(&session);
    late.verify().unwrap();
    fs::write(session.root().join(PAPER), b"another PDF").unwrap();
    assert!(late.verify().is_err());
    assert!(session.commit_block_edit(late).is_err());
    fs::write(session.root().join(PAPER), BYTES).unwrap();
    let mut conflict = plan(&session);
    conflict.verify().unwrap();
    session
        .database
        .remove_code_block(
            session.project_key(),
            session.state().registry_revision,
            "code",
        )
        .unwrap();
    assert!(matches!(
        session.commit_block_edit(conflict),
        Err(AppError::Workspace(Failure::StaleRevision { .. }))
    ));
    assert_eq!(session.registry(), &saved);
    session.reload().unwrap();
    assert!(session.registry().file.code_blocks.is_empty());
    assert!(session.registry().file.links.is_empty());
}
