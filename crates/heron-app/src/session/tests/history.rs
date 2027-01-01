use super::*;
use heron_domain::Failure;

fn assert_matches_reload(session: &ProjectSession) {
    let loaded = session
        .database
        .load_registry(&session.project_key)
        .unwrap();
    let positions = session
        .database
        .load_margin_positions(&session.project_key)
        .unwrap();
    assert_eq!(session.state(), &loaded.state);
    assert_eq!(session.registry(), &loaded);
    assert_eq!(session.margin_positions(), positions);
}

#[test]
fn replay_retains_unrelated_registry_and_margin_allocations() {
    let (_temp, project, data) = setup_project();
    let mut session = open_project(&project, &data).unwrap();
    session.upsert_region(region("reg_other", None)).unwrap();
    session
        .upsert_margin_position(margin_position(
            "theory/ddpm.md",
            "reg_other",
            0,
            100_000,
            100_000,
            200_000,
            false,
        ))
        .unwrap();
    session.upsert_region(region("reg_target", None)).unwrap();
    let untouched = |session: &ProjectSession| {
        (
            session.registry().file.regions[0].id.as_ptr(),
            session.margin_positions()[0].note_key.as_ptr(),
        )
    };
    let original = untouched(&session);
    session.undo().unwrap();
    assert_eq!(untouched(&session), original);
    assert_matches_reload(&session);
    session.redo().unwrap();
    assert_eq!(untouched(&session), original);
    assert_matches_reload(&session);
}

#[test]
fn replay_matches_reload_after_sort_key_changes_composite_notes_and_group_deletes() {
    let (_temp, project, data) = setup_project();
    let mut file = LinksFile::default();
    file.regions.push(region("reg_parent", None));
    for index in 0..128 {
        file.regions
            .push(region(&format!("reg_child_{index:03}"), Some("reg_parent")));
    }
    fs::write(project.join(LINKS_PATH), links_yaml(&file).unwrap()).unwrap();
    let mut session = open_project(&project, &data).unwrap();
    let note = |path, key, left| margin_position(path, key, 0, left, 0, 100_000, false);
    session
        .upsert_margin_position(note("theory/ddpm.md", "same", 50_000))
        .unwrap();
    let mut updated = region("reg_parent", None);
    updated.theory.path = "theory/aaa.md".into();
    session
        .upsert_canvas_layout(
            Some(updated),
            vec![
                note("theory/ddpm.md", "same", 100_000),
                note("theory/aaa.md", "same", 200_000),
                note("theory/aaa.md", "another", 300_000),
            ],
        )
        .unwrap();
    assert_eq!(session.registry().file.regions[0].id, "reg_parent");
    session.remove_region("reg_parent").unwrap();
    let saved = session.registry().file.clone();
    let positions = session.margin_positions().to_vec();
    let removed = session.undo_with_history().unwrap();
    assert_eq!(removed.entities.len(), 129);
    assert_eq!(removed.entities[0].id, "reg_parent");
    assert_matches_reload(&session);
    session.undo().unwrap();
    assert_eq!(session.registry().file.regions[128].id, "reg_parent");
    assert_eq!(session.margin_positions().len(), 1);
    assert_eq!(session.margin_positions()[0].x, 50_000);
    assert_matches_reload(&session);
    session.redo().unwrap();
    assert_matches_reload(&session);
    let repeated = session.redo_with_history().unwrap();
    assert_eq!(
        repeated.entities,
        removed.entities.into_iter().rev().collect::<Vec<_>>()
    );
    assert_eq!(session.registry().file, saved);
    assert_eq!(session.margin_positions(), positions);
    assert_matches_reload(&session);
}

#[test]
fn stale_replay_never_changes_the_session_snapshot() {
    let (_temp, project, data) = setup_project();
    let mut session = open_project(&project, &data).unwrap();
    session.upsert_region(region("reg_original", None)).unwrap();
    let snapshot = session.registry().clone();
    let other = Database::open(data.join("heron.db")).unwrap();
    let outside = other
        .upsert_margin_position(
            session.project_key(),
            snapshot.state.registry_revision,
            &margin_position("theory/ddpm.md", "reg_original", 0, 0, 0, 50_000, false),
        )
        .unwrap();
    for result in [session.undo(), session.redo()] {
        assert!(matches!(
            result,
            Err(AppError::Workspace(Failure::StaleRevision { .. }))
        ));
        assert_eq!(session.registry(), &snapshot);
        assert_eq!(session.state(), &snapshot.state);
        assert!(session.margin_positions().is_empty());
    }
    assert_eq!(
        other.project_state(session.project_key()).unwrap(),
        Some(outside)
    );
}
