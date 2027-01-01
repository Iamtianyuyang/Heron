use super::*;
use heron_domain::links::{CodeAnchor, PageArea, Role, TheoryAnchor, DRAWING_SCHEMA};
use heron_domain::Failure;

pub(super) fn pair(region_id: &str, link_id: &str) -> (Region, Link) {
    let mut paper = region(region_id, None);
    paper.theory.path = "papers/flash-attention.pdf".into();
    paper.theory.area = Some(PageArea {
        page: 4,
        left: 20_000,
        top: 45_000,
        right: 232_000,
        bottom: 96_000,
        digest: "a".repeat(64),
    });
    let link = Link {
        id: link_id.into(),
        region_id: Some(paper.id.clone()),
        role: Role::Implements,
        theory: TheoryAnchor {
            path: paper.theory.path.clone(),
            heading: paper.theory.heading.clone(),
            quote: paper.theory.start.clone(),
        },
        code: CodeAnchor {
            path: "code/flash_attn/modules/mha.py".into(),
            symbol: None,
            language: Some("python".into()),
            start: 276,
            end: 276,
            start_column: Some(21),
            end_column: Some(34),
            snippet: "torch.softmax".into(),
            hash: format!("sha256:{}", "c".repeat(64)),
        },
        note: "归一化概率".into(),
        source: Source::User,
        review: Review::Confirmed,
        muted: false,
        created_at: String::new(),
        updated_at: String::new(),
    };
    (paper, link)
}

#[test]
fn pdf_region_link_survives_restart_as_one_undo_group() {
    let (_temp, project, data) = setup_project();
    let mut session = open_project(&project, &data).unwrap();
    let original = fs::read(project.join(LINKS_PATH)).unwrap();
    let (paper, link) = pair("reg_z", "link_z");
    session.create_region_link(paper, link).unwrap();
    let previous = session.registry().clone();
    let (paper, link) = pair("reg_a", "link_a");
    let state = session.create_region_link(paper, link).unwrap();
    assert_eq!(
        state.registry_revision,
        previous.state.registry_revision + 1
    );
    assert_eq!(state.registry_schema, DRAWING_SCHEMA);
    let saved = session.registry().clone();
    assert_eq!(saved.file.regions[0].id, "reg_a");
    assert_eq!(saved.file.links[0].id, "link_a");
    saved.file.validate().unwrap();
    session.close().unwrap();
    drop(session);

    let mut reopened = open_project(&project, &data).unwrap();
    assert_eq!(reopened.registry(), &saved);
    let undone = reopened.undo_with_history().unwrap();
    assert_eq!(undone.label, "create_region_link");
    assert_eq!(undone.entities.len(), 2);
    assert_eq!(reopened.registry().file, previous.file);
    let redone = reopened.redo_with_history().unwrap();
    assert_eq!(redone.state.registry_revision, state.registry_revision + 2);
    assert_eq!(reopened.registry().file, saved.file);
    assert_eq!(fs::read(project.join(LINKS_PATH)).unwrap(), original);
}

#[test]
fn failed_region_link_leaves_no_partial_record_or_history() {
    let (_temp, project, data) = setup_project();
    let mut session = open_project(&project, &data).unwrap();
    let (paper, link) = pair("reg_first", "link_first");
    session.create_region_link(paper, link).unwrap();
    let saved = session.registry().clone();
    let (paper, link) = pair("reg_next", "link_next");
    let mut wrong_target = link.clone();
    wrong_target.region_id = Some("reg_first".into());
    let mut wrong_path = link.clone();
    wrong_path.theory.path = "papers/other.pdf".into();
    let mut bad_code = link;
    bad_code.code.start = 0;
    for (region, link) in [
        pair("reg_next", "link_first"),
        pair("reg_first", "link_next"),
        (paper.clone(), wrong_target),
        (paper.clone(), wrong_path),
        (paper, bad_code),
    ] {
        assert!(matches!(
            session.create_region_link(region, link),
            Err(AppError::Workspace(Failure::Validation(_)))
        ));
        assert_eq!(session.registry(), &saved);
        assert_eq!(session.state(), &saved.state);
    }
    session.reload().unwrap();
    assert_eq!(session.registry(), &saved);
    session.undo().unwrap();
    assert!(session.registry().file.regions.is_empty());
    assert!(session.registry().file.links.is_empty());
}

#[test]
fn stale_region_link_preserves_the_other_writers_changes() {
    let (_temp, project, data) = setup_project();
    let mut session = open_project(&project, &data).unwrap();
    let saved = session.registry().clone();
    let database = Database::open(data.join("heron.db")).unwrap();
    let other = region("reg_other", None);
    database
        .upsert_region(session.project_key(), saved.state.registry_revision, &other)
        .unwrap();
    let (paper, link) = pair("reg_local", "link_local");
    assert!(matches!(
        session.create_region_link(paper, link),
        Err(AppError::Workspace(Failure::StaleRevision { .. }))
    ));
    assert_eq!(session.registry(), &saved);
    session.reload().unwrap();
    assert_eq!(session.registry().file.regions, [other]);
    assert!(session.registry().file.links.is_empty());
}
