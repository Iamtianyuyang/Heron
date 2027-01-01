mod associations;
mod frame_links;
mod history;
mod margin;
mod pdf_area;
mod preferences;
mod reading_position;
mod region_link;
mod research_copy;
mod source_drafts;
mod stickies;

use std::fs;

use heron_domain::links_yaml;
use heron_domain::Failure;
use heron_domain::{
    LinksFile, QuoteAnchor, Region, RegionKind, Review, Source, TheoryRange, LINKS_PATH,
};
use heron_store::{Database, MarginPosition, WorkspaceError};
use tempfile::tempdir;

use super::*;

pub(super) fn setup_project() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let temp = tempdir().unwrap();
    let project = temp.path().join("project");
    let data = temp.path().join("data");
    fs::create_dir_all(project.join("theory")).unwrap();
    fs::write(
        project.join(LINKS_PATH),
        links_yaml(&LinksFile::default()).unwrap(),
    )
    .unwrap();
    (temp, project, data)
}

#[test]
fn missing_links_yaml_is_optional_on_open_but_cannot_replace_sqlite() {
    let temp = tempdir().unwrap();
    let project = temp.path().join("project");
    let data = temp.path().join("data");
    fs::create_dir_all(&project).unwrap();
    let mut session = open_project(&project, &data).unwrap();
    let state = session.upsert_region(region("reg_local", None)).unwrap();
    let expected = session.registry().file.clone();
    session.close().unwrap();
    drop(session);
    assert!(!project.join(LINKS_PATH).exists());

    let mut reopened = open_project(&project, &data).unwrap();
    assert_eq!(reopened.registry().file, expected);
    let result = reopened.import_yaml();
    assert_eq!(
        reopened.registry().file,
        expected,
        "a missing file erased the SQLite registry"
    );
    assert!(result.is_err_and(|error| error.to_string().contains(LINKS_PATH)));
    assert_eq!(reopened.state().registry_revision, state.registry_revision);
    assert!(!project.join(LINKS_PATH).exists());
    reopened.undo().unwrap();
    assert!(reopened.registry().file.regions.is_empty());
    reopened.redo().unwrap();
    assert_eq!(reopened.registry().file, expected);
    reopened.export_yaml().unwrap();
    assert!(project.join(LINKS_PATH).is_file());
    reopened.import_yaml().unwrap();
    assert_eq!(reopened.registry().file, expected);
}

fn margin_position(
    document_path: &str,
    note_key: &str,
    page: u32,
    x: i32,
    y: i32,
    width: i32,
    inline: bool,
) -> MarginPosition {
    MarginPosition {
        document_path: document_path.to_string(),
        note_key: note_key.to_string(),
        page,
        x,
        y,
        width,
        height: Some(300_000),
        inline,
        updated_at: 0,
    }
}

fn region(id: &str, parent_id: Option<&str>) -> Region {
    let quote = |hash: &str| QuoteAnchor {
        text: "anchor".to_string(),
        prefix: String::new(),
        suffix: String::new(),
        ordinal: 1,
        hash: format!("sha256:{}", hash.repeat(64)),
    };
    Region {
        id: id.to_string(),
        parent_id: parent_id.map(str::to_string),
        theory: TheoryRange {
            path: "theory/ddpm.md".to_string(),
            heading: Vec::new(),
            start: quote("a"),
            end: quote("b"),
            area: None,
        },
        kind: RegionKind::Objective,
        label: id.to_string(),
        summary: String::new(),
        source: Source::User,
        review: Review::Confirmed,
        muted: false,
        color: Some(0),
        created_at: String::new(),
        updated_at: String::new(),
    }
}

#[test]
fn session_margin_positions_follow_mutations_history_reload_import_and_restart() {
    let (_temp, project, data) = setup_project();
    let mut session = open_project(&project, &data).unwrap();
    assert!(session.margin_positions().is_empty());
    assert!(session
        .margin_position("theory/ddpm.md", "reg_parent")
        .is_none());
    let initial_revision = session.state().registry_revision;
    let initial_file = session.registry().file.clone();
    let initial_yaml = fs::read_to_string(project.join(LINKS_PATH)).unwrap();

    let before_invalid = session.margin_positions().to_vec();
    let error = session
        .upsert_margin_position(margin_position(
            "../outside.md",
            "reg_parent",
            1,
            100_000,
            100_000,
            100_000,
            false,
        ))
        .unwrap_err();
    assert!(matches!(error, AppError::Workspace(Failure::Validation(_))));
    assert_eq!(session.margin_positions(), before_invalid.as_slice());
    assert_eq!(session.state().registry_revision, initial_revision);

    let state = session
        .upsert_margin_position(margin_position(
            "theory/ddpm.md",
            "reg_parent",
            0,
            700_000,
            -250_000,
            250_000,
            false,
        ))
        .unwrap();
    assert_eq!(state.registry_revision, initial_revision + 1);
    assert_eq!(session.state(), &state);
    assert_eq!(session.registry().state, state);
    assert_eq!(session.registry().file, initial_file);
    assert_eq!(
        fs::read_to_string(project.join(LINKS_PATH)).unwrap(),
        initial_yaml
    );
    let first_saved = session
        .margin_position("theory/ddpm.md", "reg_parent")
        .unwrap()
        .clone();
    assert_eq!(first_saved.page, 0);
    assert_eq!(first_saved.x, 700_000);
    assert_eq!(first_saved.y, -250_000);
    assert_eq!(first_saved.width, 250_000);
    assert!(!first_saved.inline);
    assert!(first_saved.updated_at > 0);

    let state = session
        .upsert_margin_position(margin_position(
            "papers/ddpm.pdf",
            "link-note:lnk_noise",
            2,
            500_000,
            400_000,
            400_000,
            true,
        ))
        .unwrap();
    assert_eq!(state.registry_revision, initial_revision + 2);
    assert_eq!(session.margin_positions().len(), 2);
    let second_saved = session
        .margin_position("papers/ddpm.pdf", "link-note:lnk_noise")
        .unwrap()
        .clone();
    assert!(second_saved.inline);
    assert_eq!(&session.margin_positions()[0], &second_saved);
    assert_eq!(&session.margin_positions()[1], &first_saved);

    let state = session
        .upsert_margin_position(margin_position(
            "theory/ddpm.md",
            "reg_parent",
            1,
            100_000,
            200_000,
            300_000,
            true,
        ))
        .unwrap();
    assert_eq!(state.registry_revision, initial_revision + 3);
    assert_eq!(session.margin_positions().len(), 2);
    let updated_saved = session
        .margin_position("theory/ddpm.md", "reg_parent")
        .unwrap()
        .clone();
    assert_eq!(updated_saved.page, 1);
    assert_eq!(updated_saved.x, 100_000);
    assert_eq!(updated_saved.y, 200_000);
    assert_eq!(updated_saved.width, 300_000);
    assert!(updated_saved.inline);
    assert!(updated_saved.updated_at >= first_saved.updated_at);

    let revision = session.state().registry_revision;
    let state = session.undo().unwrap();
    assert_eq!(state.registry_revision, revision + 1);
    assert_eq!(session.state(), &state);
    assert_eq!(session.registry().state, state);
    assert_eq!(
        session.margin_position("theory/ddpm.md", "reg_parent"),
        Some(&first_saved)
    );
    assert_eq!(&session.margin_positions()[0], &second_saved);
    assert_eq!(&session.margin_positions()[1], &first_saved);

    let revision = session.state().registry_revision;
    let state = session.redo().unwrap();
    assert_eq!(state.registry_revision, revision + 1);
    assert_eq!(
        session.margin_position("theory/ddpm.md", "reg_parent"),
        Some(&updated_saved)
    );

    let revision = session.state().registry_revision;
    let state = session
        .remove_margin_position("papers/ddpm.pdf", "link-note:lnk_noise")
        .unwrap();
    assert_eq!(state.registry_revision, revision + 1);
    assert_eq!(session.margin_positions().len(), 1);
    assert_eq!(&session.margin_positions()[0], &updated_saved);
    let missing = session
        .remove_margin_position("papers/ddpm.pdf", "link-note:lnk_noise")
        .unwrap_err();
    assert!(matches!(missing, AppError::Workspace(Failure::NotFound(_))));
    assert_eq!(session.margin_positions().len(), 1);

    let revision = session.state().registry_revision;
    let state = session.undo().unwrap();
    assert_eq!(state.registry_revision, revision + 1);
    assert_eq!(session.margin_positions().len(), 2);
    assert_eq!(&session.margin_positions()[0], &second_saved);
    assert_eq!(&session.margin_positions()[1], &updated_saved);
    let revision = session.state().registry_revision;
    let state = session.redo().unwrap();
    assert_eq!(state.registry_revision, revision + 1);
    assert_eq!(session.margin_positions().len(), 1);
    assert_eq!(&session.margin_positions()[0], &updated_saved);

    let revision_before_external = session.state().registry_revision;
    let external_saved = {
        let external_db = Database::open(data.join("heron.db")).unwrap();
        let state = external_db
            .upsert_margin_position(
                session.project_key(),
                revision_before_external,
                &margin_position(
                    "theory/ddpm.md",
                    "reg_parent",
                    0,
                    250_000,
                    -100_000,
                    350_000,
                    false,
                ),
            )
            .unwrap();
        assert_eq!(state.registry_revision, revision_before_external + 1);
        external_db
            .load_margin_positions(session.project_key())
            .unwrap()
            .into_iter()
            .find(|position| position.note_key == "reg_parent")
            .unwrap()
    };
    let stale = session
        .upsert_margin_position(margin_position(
            "theory/ddpm.md",
            "reg_parent",
            1,
            1,
            2,
            3,
            true,
        ))
        .unwrap_err();
    assert_eq!(
        stale,
        AppError::Workspace(Failure::StaleRevision {
            expected: revision_before_external,
            actual: revision_before_external + 1,
        })
    );
    assert_eq!(session.state().registry_revision, revision_before_external);
    assert_eq!(
        session.margin_position("theory/ddpm.md", "reg_parent"),
        Some(&updated_saved)
    );

    session.reload().unwrap();
    assert_eq!(
        session.state().registry_revision,
        revision_before_external + 1
    );
    assert_eq!(session.margin_positions().len(), 1);
    assert_eq!(&session.margin_positions()[0], &external_saved);
    assert_eq!(
        session.margin_position("theory/ddpm.md", "reg_parent"),
        Some(&external_saved)
    );

    let positions_before_import = session.margin_positions().to_vec();
    let revision_before_import = session.state().registry_revision;
    fs::write(project.join(LINKS_PATH), &initial_yaml).unwrap();
    let imported = session.import_yaml().unwrap();
    assert_eq!(imported.state.registry_revision, revision_before_import + 1);
    assert_eq!(
        session.state().registry_revision,
        imported.state.registry_revision
    );
    assert_eq!(
        session.margin_positions(),
        positions_before_import.as_slice()
    );
    assert!(matches!(
        session.undo(),
        Err(AppError::Workspace(Failure::NotFound(_)))
    ));

    let revision_before_export = session.state().registry_revision;
    let exported = session.export_yaml().unwrap();
    assert_eq!(exported.state.registry_revision, revision_before_export);
    assert_eq!(fs::read_to_string(&exported.path).unwrap(), initial_yaml);
    assert_eq!(
        session.margin_positions(),
        positions_before_import.as_slice()
    );

    let expected_positions = session.margin_positions().to_vec();
    let expected_state = session.state().clone();
    session.close().unwrap();
    drop(session);

    let mut reopened = open_project(&project, &data).unwrap();
    assert_eq!(reopened.state(), &expected_state);
    assert_eq!(reopened.margin_positions(), expected_positions.as_slice());
    assert_eq!(
        reopened.margin_position("theory/ddpm.md", "reg_parent"),
        expected_positions.first()
    );
    reopened.close().unwrap();
}

#[test]
fn legacy_region_kind_loads_but_cannot_be_assigned_to_new_regions() {
    let (_temp, project, data) = setup_project();
    let mut legacy = region("reg_legacy", None);
    legacy.kind = RegionKind::Experiment;
    let mut file = LinksFile::default();
    file.regions.push(legacy.clone());
    fs::write(project.join(LINKS_PATH), links_yaml(&file).unwrap()).unwrap();

    let mut session = open_project(&project, &data).unwrap();
    assert_eq!(session.registry().file.regions[0].kind, legacy.kind);
    let revision = session.state().registry_revision;
    legacy.id = "reg_new".into();
    assert!(matches!(
        session.upsert_region(legacy),
        Err(AppError::Validation(_))
    ));
    assert_eq!(session.state().registry_revision, revision);
}

#[test]
fn session_atomic_region_move_restores_region_and_position_with_one_undo() {
    let (_temp, project, data) = setup_project();
    let mut session = open_project(&project, &data).unwrap();
    session.upsert_region(region("reg_parent", None)).unwrap();
    let child = region("reg_child", Some("reg_parent"));
    session.upsert_region(child.clone()).unwrap();
    let yaml_before = fs::read_to_string(project.join(LINKS_PATH)).unwrap();

    session
        .upsert_margin_position(margin_position(
            "theory/ddpm.md",
            "reg_child",
            0,
            100_000,
            80_000,
            280_000,
            false,
        ))
        .unwrap();
    let initial_position = session
        .margin_position("theory/ddpm.md", "reg_child")
        .unwrap()
        .clone();
    let revision_before_atomic = session.state().registry_revision;

    let mut invalid_region = child.clone();
    invalid_region.parent_id = None;
    let error = session
        .upsert_region_with_margin_position(
            invalid_region,
            margin_position(
                "theory/ddpm.md",
                "reg_child",
                0,
                900_000,
                100_000,
                200_000,
                false,
            ),
        )
        .unwrap_err();
    assert!(matches!(error, AppError::Workspace(Failure::Validation(_))));
    assert_eq!(session.state().registry_revision, revision_before_atomic);
    assert_eq!(
        session
            .registry()
            .file
            .regions
            .iter()
            .find(|item| item.id == "reg_child")
            .unwrap()
            .parent_id
            .as_deref(),
        Some("reg_parent")
    );
    assert_eq!(
        session.margin_position("theory/ddpm.md", "reg_child"),
        Some(&initial_position)
    );

    let mut moved_child = child;
    moved_child.parent_id = None;
    let state = session
        .upsert_region_with_margin_position(
            moved_child,
            margin_position(
                "theory/ddpm.md",
                "reg_child",
                0,
                300_000,
                140_000,
                360_000,
                false,
            ),
        )
        .unwrap();
    assert_eq!(state.registry_revision, revision_before_atomic + 1);
    assert_eq!(session.state(), &state);
    assert_eq!(
        session
            .registry()
            .file
            .regions
            .iter()
            .find(|item| item.id == "reg_child")
            .unwrap()
            .parent_id,
        None
    );
    let saved_position = session
        .margin_position("theory/ddpm.md", "reg_child")
        .unwrap()
        .clone();
    assert_eq!(saved_position.x, 300_000);
    assert_eq!(saved_position.y, 140_000);
    assert_eq!(saved_position.width, 360_000);
    assert!(saved_position.updated_at >= initial_position.updated_at);
    assert_eq!(
        fs::read_to_string(project.join(LINKS_PATH)).unwrap(),
        yaml_before
    );

    let state = session.undo().unwrap();
    assert_eq!(state.registry_revision, revision_before_atomic + 2);
    assert_eq!(
        session
            .registry()
            .file
            .regions
            .iter()
            .find(|item| item.id == "reg_child")
            .unwrap()
            .parent_id
            .as_deref(),
        Some("reg_parent")
    );
    assert_eq!(
        session.margin_position("theory/ddpm.md", "reg_child"),
        Some(&initial_position)
    );

    let state = session.redo().unwrap();
    assert_eq!(state.registry_revision, revision_before_atomic + 3);
    assert_eq!(
        session
            .registry()
            .file
            .regions
            .iter()
            .find(|item| item.id == "reg_child")
            .unwrap()
            .parent_id,
        None
    );
    assert_eq!(
        session.margin_position("theory/ddpm.md", "reg_child"),
        Some(&saved_position)
    );
    assert_eq!(
        fs::read_to_string(project.join(LINKS_PATH)).unwrap(),
        yaml_before
    );

    let expected_state = session.state().clone();
    session.close().unwrap();
    drop(session);

    let mut reopened = open_project(&project, &data).unwrap();
    assert_eq!(reopened.state(), &expected_state);
    assert_eq!(
        reopened
            .registry()
            .file
            .regions
            .iter()
            .find(|item| item.id == "reg_child")
            .unwrap()
            .parent_id,
        None
    );
    assert_eq!(
        reopened.margin_position("theory/ddpm.md", "reg_child"),
        Some(&saved_position)
    );
    reopened.close().unwrap();
}
