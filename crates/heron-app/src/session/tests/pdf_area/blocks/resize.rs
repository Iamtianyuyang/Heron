use super::*;
use heron_domain::links::{FrameEndpoint, FrameOwner, FrameSide, DRAWING_SCHEMA};

fn commit_block(session: &mut ProjectSession, mut edit: BlockEdit) -> ProjectState {
    let revision = session.state().registry_revision;
    edit.verify().unwrap();
    let state = session.commit_block_edit(edit).unwrap();
    assert_eq!(state.registry_revision, revision + 1);
    session.registry().file.validate().unwrap();
    state
}

fn code_link(session: &ProjectSession, id: &str) -> Link {
    session
        .registry()
        .file
        .links
        .iter()
        .find(|link| link.id == id)
        .unwrap()
        .clone()
}

fn draft(text: &str) -> SourceDraft {
    SourceDraft {
        base_hash: hash(SOURCE),
        encoding: "utf-8".into(),
        text: text.into(),
    }
}

#[test]
fn shared_code_frame_preview_plan_commit_preserves_links_and_ports() {
    let (_temp, mut session) = desk();
    let root = session.root().to_owned();
    let data = session.data_dir().to_owned();
    for (name, rect) in [("paper_a", area(100, 150)), ("paper_b", area(300, 350))] {
        let (region, mut link) = drawing(name, rect);
        link.id = format!("legacy_{name}");
        session.create_region_link(region, link).unwrap();
    }
    let edit = session
        .plan_code_block(
            block("shared", 2, 3, "🚀α = model(x)\nreturn α"),
            &hash(SOURCE),
        )
        .unwrap();
    commit(&mut session, edit);
    let code_port = session
        .add_frame_port(FrameEndpoint::Code("shared".into()), FrameSide::Right, 500)
        .unwrap()
        .port;
    let paper_a_port = session
        .add_frame_port(FrameEndpoint::Region("paper_a".into()), FrameSide::Top, 250)
        .unwrap()
        .port;
    let paper_b_port = session
        .add_frame_port(
            FrameEndpoint::Region("paper_b".into()),
            FrameSide::Bottom,
            750,
        )
        .unwrap()
        .port;
    let edit = session
        .plan_block_link_with_ports(
            "paper_a",
            "shared",
            "lnk_a".into(),
            Some(paper_a_port.id.clone()),
            Some(code_port.id.clone()),
            &hash(SOURCE),
        )
        .unwrap();
    commit_block(&mut session, edit);
    let edit = session
        .plan_block_link_with_ports(
            "paper_b",
            "shared",
            "lnk_b".into(),
            Some(paper_b_port.id.clone()),
            None,
            &hash(SOURCE),
        )
        .unwrap();
    commit_block(&mut session, edit);
    let before = session.registry().clone();
    let before_bindings = before.file.port_bindings.clone();
    let old_code = before
        .file
        .code_blocks
        .iter()
        .find(|block| block.id == "shared")
        .unwrap()
        .code
        .clone();
    let old_owner = FrameOwner::code(&old_code);
    let old_ports = before.file.frame_ports_for_owner(&old_owner).to_vec();
    let revision = session.state().registry_revision;
    let range = CodeFrameRange::columns(2, 2, 3, 12);
    let preview = session
        .preview_code_frame_resize("shared", range, &hash(SOURCE))
        .unwrap();
    assert_eq!(preview.code.snippet, "α = model");
    assert_eq!(preview.code.start, 2);
    assert_eq!(preview.code.end, 2);
    assert_eq!(preview.code.start_column, Some(3));
    assert_eq!(preview.code.end_column, Some(12));
    assert_eq!(preview.code_blocks, vec!["shared".to_string()]);
    assert_eq!(
        preview.links,
        vec!["lnk_a".to_string(), "lnk_b".to_string()]
    );
    assert_eq!(session.registry(), &before);
    assert_eq!(session.state().registry_revision, revision);

    let mut edit = session
        .plan_code_frame_resize("shared", range, &hash(SOURCE))
        .unwrap();
    edit.verify().unwrap();
    let state = session.commit_code_frame_resize(edit).unwrap();
    assert_eq!(state.registry_revision, revision + 1);
    let saved = session.registry().clone();
    saved.file.validate().unwrap();
    let shared = saved
        .file
        .code_blocks
        .iter()
        .find(|block| block.id == "shared")
        .unwrap();
    assert_eq!(shared.code, preview.code);
    for (id, region, paper_port, code_port) in [
        (
            "lnk_a",
            "paper_a",
            paper_a_port.id.as_str(),
            code_port.id.as_str(),
        ),
        ("lnk_b", "paper_b", paper_b_port.id.as_str(), ""),
    ] {
        let link = code_link(&session, id);
        assert_eq!(link.code, preview.code);
        assert_eq!(link.region_id.as_deref(), Some(region));
        let binding = saved.file.port_binding(id).unwrap();
        assert_eq!(binding.paper_port.as_deref(), Some(paper_port));
        assert_eq!(
            binding.code_port.as_deref(),
            (!code_port.is_empty()).then_some(code_port)
        );
    }
    assert_eq!(
        saved
            .file
            .frame_ports_for_owner(&FrameOwner::code(&preview.code))[0]
            .id,
        code_port.id
    );
    assert!(saved.file.frame_ports_for_owner(&old_owner).is_empty());
    assert_eq!(
        saved
            .file
            .frame_ports_for_owner(&FrameOwner::code(&preview.code)),
        old_ports.as_slice()
    );
    assert_eq!(saved.file.port_bindings, before_bindings);
    let link_preview = session
        .preview_code_frame_resize("lnk_a", range, &hash(SOURCE))
        .unwrap();
    assert_eq!(link_preview, preview);

    let undo = session.undo_with_history().unwrap();
    assert_eq!(undo.label, "resize_code_frame");
    assert_eq!(undo.entities.len(), 3);
    assert_eq!(session.registry().file, before.file);
    let redo = session.redo_with_history().unwrap();
    assert_eq!(redo.label, "resize_code_frame");
    assert_eq!(session.registry().file, saved.file);
    let after = session.registry().clone();

    session.close().unwrap();
    drop(session);
    let mut reopened = open_project(&root, &data).unwrap();
    assert_eq!(reopened.registry(), &after);
    assert_eq!(
        reopened.undo_with_history().unwrap().label,
        "resize_code_frame"
    );
    assert_eq!(reopened.registry().file, before.file);
    reopened.redo().unwrap();
    assert_eq!(reopened.registry().file, after.file);
    reopened.close().unwrap();
}

#[test]
fn resize_rejects_invalid_ranges_stale_sources_and_keeps_session_unchanged() {
    let (_temp, mut session) = desk();
    let source_path = session.root().join(CODE);
    let edit = session
        .plan_code_block(
            block("shared", 2, 3, "🚀α = model(x)\nreturn α"),
            &hash(SOURCE),
        )
        .unwrap();
    commit(&mut session, edit);
    let before = session.registry().clone();
    let revision = session.state().registry_revision;

    let invalid_ranges = [
        CodeFrameRange::lines(0, 2),
        CodeFrameRange::lines(3, 2),
        CodeFrameRange::lines(2, 9),
        CodeFrameRange::columns(2, 2, 0, 5),
        CodeFrameRange::columns(2, 2, 4, 5),
        CodeFrameRange::columns(2, 2, 3, 100),
        CodeFrameRange {
            start: 2,
            end: 2,
            start_column: Some(3),
            end_column: None,
        },
    ];
    for range in invalid_ranges {
        assert!(session
            .preview_code_frame_resize("shared", range, &hash(SOURCE))
            .is_err());
        assert!(session
            .plan_code_frame_resize("shared", range, &hash(SOURCE))
            .is_err());
    }
    assert!(session
        .preview_code_frame_resize(
            "shared",
            CodeFrameRange::columns(2, 2, 3, 12),
            &hash("not the source"),
        )
        .is_err());
    assert!(session
        .preview_code_frame_resize(
            "missing",
            CodeFrameRange::columns(2, 2, 3, 12),
            &hash(SOURCE),
        )
        .is_err());
    assert_eq!(session.registry(), &before);
    assert_eq!(session.state().registry_revision, revision);

    let mut edit = session
        .plan_code_frame_resize(
            "shared",
            CodeFrameRange::columns(2, 2, 3, 12),
            &hash(SOURCE),
        )
        .unwrap();
    edit.verify().unwrap();
    fs::write(&source_path, SOURCE.replace("model", "changed")).unwrap();
    assert!(edit.verify().is_err());
    assert!(session.commit_code_frame_resize(edit).is_err());
    assert_eq!(session.registry(), &before);
    assert_eq!(session.state().registry_revision, revision);

    fs::write(&source_path, SOURCE).unwrap();
    let mut edit = session
        .plan_code_frame_resize(
            "shared",
            CodeFrameRange::columns(2, 2, 3, 12),
            &hash(SOURCE),
        )
        .unwrap();
    edit.verify().unwrap();
    fs::write(&source_path, SOURCE.replace("return", "yield")).unwrap();
    assert!(session.commit_code_frame_resize(edit).is_err());
    assert_eq!(session.registry(), &before);
    assert_eq!(session.state().registry_revision, revision);
    fs::write(&source_path, SOURCE).unwrap();
}

#[test]
fn resize_rejects_dirty_drafts_overlapping_frames_and_parameter_frames() {
    let (_temp, mut session) = desk();
    for code in [
        block("shared", 2, 3, "🚀α = model(x)\nreturn α"),
        block("header", 1, 1, "# header"),
    ] {
        let edit = session.plan_code_block(code, &hash(SOURCE)).unwrap();
        commit(&mut session, edit);
    }
    let before = session.registry().clone();
    let revision = session.state().registry_revision;

    session
        .prepare_source_draft(CODE)
        .unwrap()
        .run(Some(draft("unsaved")))
        .unwrap();
    assert!(session
        .preview_code_frame_resize(
            "shared",
            CodeFrameRange::columns(2, 2, 3, 12),
            &hash(SOURCE)
        )
        .is_err());
    session
        .prepare_source_draft(CODE)
        .unwrap()
        .run(None)
        .unwrap();

    let error = session
        .preview_code_frame_resize("shared", CodeFrameRange::lines(1, 1), &hash(SOURCE))
        .unwrap_err();
    assert!(error.to_string().contains("重叠"));

    let mut parameter = block("parameter", 2, 2, "α");
    parameter.code.start_column = Some(3);
    parameter.code.end_column = Some(4);
    parameter.code.symbol = Some("α".into());
    parameter.code.hash = hash("α");
    let edit = session.plan_code_block(parameter, &hash(SOURCE)).unwrap();
    commit(&mut session, edit);
    let error = session
        .preview_code_frame_resize(
            "parameter",
            CodeFrameRange::columns(2, 2, 3, 6),
            &hash(SOURCE),
        )
        .unwrap_err();
    assert!(error.to_string().contains("参数"));
    assert_eq!(session.state().registry_revision, revision + 1);
    assert_eq!(
        session
            .registry()
            .file
            .code_blocks
            .iter()
            .find(|block| block.id == "header")
            .unwrap()
            .code,
        before
            .file
            .code_blocks
            .iter()
            .find(|block| block.id == "header")
            .unwrap()
            .code
    );
}

#[test]
fn resize_rejects_legacy_parameter_without_symbol_or_code_block() {
    let (_temp, mut session) = desk();
    let (region, mut link) = drawing("paper", area(100, 150));
    let mut code = block("parameter", 2, 2, "α").code;
    code.start_column = Some(3);
    code.end_column = Some(4);
    link.id = "legacy_parameter".into();
    link.code = code;
    session.create_region_link(region, link).unwrap();
    let before = session.registry().clone();
    let error = session
        .preview_code_frame_resize(
            "legacy_parameter",
            CodeFrameRange::lines(2, 2),
            &hash(SOURCE),
        )
        .unwrap_err();
    assert!(error.to_string().contains("参数"));
    assert!(session
        .plan_code_frame_resize(
            "legacy_parameter",
            CodeFrameRange::lines(2, 2),
            &hash(SOURCE)
        )
        .is_err());
    assert_eq!(session.registry(), &before);
}

#[test]
fn resize_without_custom_ports_keeps_legacy_schema_and_automatic_bindings() {
    let (_temp, mut session) = desk();
    let (paper, mut legacy) = drawing("paper", area(100, 150));
    legacy.id = "legacy".into();
    session.create_region_link(paper, legacy).unwrap();
    let edit = session
        .plan_code_block(
            block("shared", 2, 3, "🚀α = model(x)\nreturn α"),
            &hash(SOURCE),
        )
        .unwrap();
    commit(&mut session, edit);
    let edit = session
        .plan_block_link("paper", "shared", "auto".into(), &hash(SOURCE))
        .unwrap();
    commit_block(&mut session, edit);
    let before = session.registry().clone();

    let range = CodeFrameRange::columns(2, 2, 3, 12);
    let mut edit = session
        .plan_code_frame_resize("shared", range, &hash(SOURCE))
        .unwrap();
    edit.verify().unwrap();
    session.commit_code_frame_resize(edit).unwrap();
    let after = session.registry().clone();
    assert_eq!(after.file.schema, DRAWING_SCHEMA);
    assert!(after.file.frame_ports.is_empty());
    assert!(after.file.port_bindings.is_empty());
    let auto = after
        .file
        .links
        .iter()
        .find(|link| link.id == "auto")
        .unwrap();
    assert_eq!(auto.code, after.file.code_blocks[0].code);
    assert_eq!(
        session.undo_with_history().unwrap().label,
        "resize_code_frame"
    );
    assert_eq!(session.registry().file, before.file);
    session.redo().unwrap();
    assert_eq!(session.registry().file, after.file);
}
