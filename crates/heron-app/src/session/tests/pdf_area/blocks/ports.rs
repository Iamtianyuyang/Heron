use super::*;
use heron_domain::links::{FrameEndpoint, FrameOwner, FrameSide};
use heron_domain::Failure;

fn commit_block(session: &mut ProjectSession, mut edit: BlockEdit) -> ProjectState {
    let revision = session.state().registry_revision;
    edit.verify().unwrap();
    let state = session.commit_block_edit(edit).unwrap();
    assert_eq!(state.registry_revision, revision + 1);
    session.registry().file.validate().unwrap();
    state
}

#[test]
fn custom_ports_bind_rewire_move_delete_and_survive_restart() {
    let (_temp, mut session) = desk();
    let root = session.root().to_owned();
    let data = session.data_dir().to_owned();
    let (paper, mut legacy) = drawing("paper", area(50, 250));
    legacy.id = "legacy".into();
    session.create_region_link(paper, legacy).unwrap();
    let edit = session
        .plan_code_block(
            block("shared", 2, 3, "🚀α = model(x)\nreturn α"),
            &hash(SOURCE),
        )
        .unwrap();
    commit(&mut session, edit);

    let paper_endpoint = FrameEndpoint::Region("paper".into());
    let revision = session.state().registry_revision;
    let receipt = session
        .add_frame_port(paper_endpoint.clone(), FrameSide::Top, 250)
        .unwrap();
    assert_eq!(receipt.state.registry_revision, revision + 1);
    assert_eq!(
        session
            .registry()
            .file
            .frame_ports_for_endpoint(&paper_endpoint)
            .unwrap()[0],
        receipt.port
    );
    let paper_port = receipt.port;
    let code_endpoint = FrameEndpoint::Code("shared".into());
    let receipt = session
        .add_frame_port(code_endpoint, FrameSide::Left, 500)
        .unwrap();
    let code_port = receipt.port;
    let edit = session
        .plan_block_link_with_ports(
            "paper",
            "shared",
            "wire_custom_ports".into(),
            Some(paper_port.id.clone()),
            Some(code_port.id.clone()),
            &hash(SOURCE),
        )
        .unwrap();
    commit_block(&mut session, edit);
    let binding = session
        .registry()
        .file
        .port_binding("wire_custom_ports")
        .unwrap();
    assert_eq!(binding.paper_port.as_deref(), Some(paper_port.id.as_str()));
    assert_eq!(binding.code_port.as_deref(), Some(code_port.id.as_str()));

    let revision = session.state().registry_revision;
    let moved = session
        .move_frame_port(
            paper_endpoint.clone(),
            &paper_port.id,
            FrameSide::Right,
            800,
        )
        .unwrap();
    assert_eq!(moved.registry_revision, revision + 1);
    assert_eq!(
        session
            .registry()
            .file
            .frame_port(&FrameOwner::region("paper"), &paper_port.id)
            .unwrap()
            .offset_milli,
        800
    );
    assert_eq!(
        session
            .registry()
            .file
            .port_binding("wire_custom_ports")
            .unwrap()
            .paper_port
            .as_deref(),
        Some(paper_port.id.as_str())
    );

    let saved = session.registry().clone();
    let error = session
        .remove_frame_port(paper_endpoint.clone(), &paper_port.id)
        .unwrap_err();
    assert!(matches!(
        error,
        AppError::Workspace(Failure::Validation(ref message))
            if message.contains("wire_custom_ports")
    ));
    assert_eq!(session.registry(), &saved);
    let revision = session.state().registry_revision;
    assert!(session
        .set_port_binding("wire_custom_ports", Some(code_port.id.clone()), None)
        .is_err());
    assert_eq!(session.state().registry_revision, revision);
    assert_eq!(session.registry(), &saved);

    let (paper2, mut legacy2) = drawing("paper2", area(300, 400));
    legacy2.id = "legacy2".into();
    session.create_region_link(paper2, legacy2).unwrap();
    let paper2_endpoint = FrameEndpoint::Region("paper2".into());
    let receipt = session
        .add_frame_port(paper2_endpoint, FrameSide::Bottom, 100)
        .unwrap();
    let paper2_port = receipt.port;
    let edit = session
        .plan_rewire_with_ports(
            "wire_custom_ports",
            BlockTarget::Paper("paper2"),
            "detached".into(),
            Some(paper2_port.id.clone()),
            Some(code_port.id.clone()),
            &hash(SOURCE),
        )
        .unwrap();
    commit_block(&mut session, edit);
    assert_eq!(
        session
            .registry()
            .file
            .links
            .iter()
            .filter(|link| link.id == "wire_custom_ports")
            .count(),
        1
    );
    let rewired = session
        .registry()
        .file
        .links
        .iter()
        .find(|link| link.id == "wire_custom_ports")
        .unwrap()
        .clone();
    assert_eq!(rewired.region_id.as_deref(), Some("paper2"));
    let binding = session
        .registry()
        .file
        .port_binding("wire_custom_ports")
        .unwrap();
    assert_eq!(binding.paper_port.as_deref(), Some(paper2_port.id.as_str()));
    assert_eq!(binding.code_port.as_deref(), Some(code_port.id.as_str()));
    let undo = session.undo_with_history().unwrap();
    assert_eq!(undo.label, "rewire_link");
    assert_eq!(
        session
            .registry()
            .file
            .links
            .iter()
            .find(|link| link.id == "wire_custom_ports")
            .unwrap()
            .region_id
            .as_deref(),
        Some("paper")
    );
    assert_eq!(
        session
            .registry()
            .file
            .port_binding("wire_custom_ports")
            .unwrap()
            .paper_port
            .as_deref(),
        Some(paper_port.id.as_str())
    );
    session.redo().unwrap();
    assert_eq!(
        session
            .registry()
            .file
            .links
            .iter()
            .find(|link| link.id == "wire_custom_ports")
            .unwrap()
            .region_id
            .as_deref(),
        Some("paper2")
    );

    let revision = session.state().registry_revision;
    let state = session
        .set_port_binding("wire_custom_ports", Some(paper2_port.id.clone()), None)
        .unwrap();
    assert_eq!(state.registry_revision, revision + 1);
    let revision = session.state().registry_revision;
    let state = session
        .remove_frame_port(FrameEndpoint::Code("shared".into()), &code_port.id)
        .unwrap();
    assert_eq!(state.registry_revision, revision + 1);
    assert!(session
        .registry()
        .file
        .frame_port(
            &FrameOwner::code(&session.registry().file.code_blocks[0].code),
            &code_port.id
        )
        .is_none());
    assert_eq!(
        session
            .registry()
            .file
            .port_binding("wire_custom_ports")
            .unwrap()
            .paper_port
            .as_deref(),
        Some(paper2_port.id.as_str())
    );

    let expected = session.registry().clone();
    session.close().unwrap();
    drop(session);
    let mut reopened = open_project(&root, &data).unwrap();
    assert_eq!(reopened.registry(), &expected);
    assert!(reopened.registry().file.validate().is_ok());
    reopened.close().unwrap();
}

#[test]
fn promote_auto_port_places_binds_and_undoes_in_one_change() {
    let (_temp, mut session) = desk();
    let root = session.root().to_owned();
    let data = session.data_dir().to_owned();
    let (paper, mut legacy) = drawing("paper", area(50, 250));
    legacy.id = "legacy_auto".into();
    session.create_region_link(paper, legacy).unwrap();
    let first = session
        .plan_code_block(
            block("shared_a", 2, 3, "🚀α = model(x)\nreturn α"),
            &hash(SOURCE),
        )
        .unwrap();
    commit(&mut session, first);
    let second_block = block("shared_b", 3, 3, "return α");
    let second = session
        .plan_code_block(second_block.clone(), &hash(SOURCE))
        .unwrap();
    commit(&mut session, second);
    for (id, code_id) in [("wire_auto_a", "shared_a"), ("wire_auto_b", "shared_b")] {
        let edit = session
            .plan_block_link_with_ports("paper", code_id, id.into(), None, None, &hash(SOURCE))
            .unwrap();
        commit_block(&mut session, edit);
    }
    let paper_endpoint = FrameEndpoint::Region("paper".into());
    let before = session.registry().file.clone();
    let revision = session.state().registry_revision;
    let (state, promoted) = session
        .place_frame_port_and_bind(
            paper_endpoint.clone(),
            FrameSide::Top,
            320,
            &["wire_auto_a".into(), "wire_auto_b".into()],
        )
        .unwrap();
    assert_eq!(state.registry_revision, revision + 1);
    assert_eq!(promoted.side, FrameSide::Top);
    assert_eq!(promoted.offset_milli, 320);
    for id in ["wire_auto_a", "wire_auto_b"] {
        assert_eq!(
            session
                .registry()
                .file
                .port_binding(id)
                .and_then(|binding| binding.paper_port.as_deref()),
            Some(promoted.id.as_str())
        );
    }
    session.registry().file.validate().unwrap();

    let undone = session.undo().unwrap();
    assert_eq!(undone.registry_revision, revision + 2);
    let mut expected_after_undo = before.clone();
    expected_after_undo.schema = session.registry().file.schema;
    assert_eq!(session.registry().file, expected_after_undo);
    let redone = session.redo().unwrap();
    assert_eq!(redone.registry_revision, revision + 3);
    assert!(session
        .registry()
        .file
        .frame_port(&FrameOwner::region("paper"), &promoted.id)
        .is_some());
    for id in ["wire_auto_a", "wire_auto_b"] {
        assert_eq!(
            session
                .registry()
                .file
                .port_binding(id)
                .and_then(|binding| binding.paper_port.as_deref()),
            Some(promoted.id.as_str())
        );
    }

    let revision = session.state().registry_revision;
    let (state, reused) = session
        .place_frame_port_and_bind(paper_endpoint, FrameSide::Top, 320, &["wire_auto_a".into()])
        .unwrap();
    assert_eq!(reused.id, promoted.id);
    assert_eq!(state.registry_revision, revision);
    assert_eq!(
        session
            .registry()
            .file
            .frame_ports_for_owner(&FrameOwner::region("paper"))
            .len(),
        1
    );

    let expected = session.registry().clone();
    session.close().unwrap();
    drop(session);
    let reopened = open_project(&root, &data).unwrap();
    assert_eq!(reopened.registry(), &expected);
    assert_eq!(
        reopened
            .registry()
            .file
            .port_binding("wire_auto_b")
            .and_then(|binding| binding.paper_port.as_deref()),
        Some(promoted.id.as_str())
    );
    assert!(reopened.registry().file.validate().is_ok());
}
