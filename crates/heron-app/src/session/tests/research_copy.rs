use super::*;
use crate::{SnapshotContext, LOCAL_COPY_DIR};

mod checkpoint;

const PAPER: &str = "papers/flash-attention.pdf";
const CODE: &str = "code/flash_attn/modules/mha.py";

fn fixture() -> (tempfile::TempDir, ProjectSession) {
    let (temp, root, data) = setup_project();
    fs::write(
        root.join("project.yaml"),
        "schema_version: '0.1'\nname: Attention\n",
    )
    .unwrap();
    fs::create_dir_all(root.join("code/flash_attn/modules")).unwrap();
    fs::create_dir(root.join("papers")).unwrap();
    fs::write(root.join(PAPER), b"%PDF-1.4\n").unwrap();
    fs::write(root.join(CODE), "torch.softmax").unwrap();
    fs::create_dir(root.join(".git")).unwrap();
    fs::write(root.join(".git/config"), "private").unwrap();
    fs::write(root.join(".env"), "private").unwrap();
    let mut session = open_project(&root, &data).unwrap();
    let (paper, link) = region_link::pair("reg_a", "link_a");
    session.create_region_link(paper, link).unwrap();
    session
        .upsert_margin_position(margin_position(
            PAPER,
            "link:link_a",
            4,
            100,
            200,
            90_000,
            false,
        ))
        .unwrap();
    session.save_reading_position(PAPER, 1, Some(4)).unwrap();
    session
        .save_reading_selection(Some(PAPER), Some("reg_a"), Some("link_a"))
        .unwrap();
    (temp, session)
}

#[test]
fn research_copy_retains_unexported_links_notes_selection_and_independent_baseline() {
    let (_temp, source) = fixture();
    let yaml = fs::read(source.root().join(LINKS_PATH)).unwrap();
    let context = source.research_copy_context().unwrap();
    let plan = std::thread::spawn(move || context.preview())
        .join()
        .unwrap()
        .unwrap();
    assert!(!source.data_dir().join(LOCAL_COPY_DIR).exists());
    assert!(!source.data_dir().join("research-snapshots").exists());
    assert_eq!(source.research_copy_baseline().unwrap(), None);
    assert_eq!(plan.file_count(), 3);
    assert!(plan.bytes() > 0);
    let confirmed = source.research_copy_context().unwrap();
    let receipt = confirmed.create(&plan).unwrap();
    assert_eq!(receipt.root, plan.destination());
    assert!(!receipt.root.join(".git").exists());
    assert!(!receipt.root.join(".env").exists());
    assert!(!receipt.root.join(LINKS_PATH).exists());
    let mut copy = open_project(&receipt.root, source.data_dir()).unwrap();
    assert_ne!(copy.project_key(), source.project_key());
    assert_eq!(copy.registry().file, source.registry().file);
    assert_eq!(copy.margin_positions(), source.margin_positions());
    assert_eq!(
        copy.reading_state().unwrap(),
        source.reading_state().unwrap()
    );
    assert!(copy.undo().is_err());
    copy.remove_link("link_a").unwrap();
    fs::write(copy.root().join(CODE), "changed").unwrap();
    copy.close().unwrap();
    let reopened = open_project(&receipt.root, source.data_dir()).unwrap();
    let baseline = reopened
        .research_copy_context()
        .unwrap()
        .baseline()
        .unwrap()
        .unwrap();
    assert_eq!(baseline.id, receipt.baseline_id);
    let snapshots = SnapshotContext::from_session(&reopened).unwrap();
    let generation = reopened.generation();
    let diff = snapshots.compare(generation, &baseline).unwrap();
    assert_eq!(diff.changes.len(), 1);
    let pair = snapshots
        .read_pair(generation, &baseline, &diff.current, CODE)
        .unwrap();
    assert_eq!(pair.snapshot, "torch.softmax");
    assert_eq!(pair.current, "changed");
    snapshots.capture(generation, false).unwrap();
    assert_eq!(
        reopened.research_copy_baseline().unwrap(),
        Some(baseline.id)
    );
    assert!(reopened.registry().file.links.is_empty());
    assert_eq!(source.registry().file.links.len(), 1);
    assert_eq!(fs::read(source.root().join(LINKS_PATH)).unwrap(), yaml);
    assert_eq!(
        fs::read(source.root().join(CODE)).unwrap(),
        b"torch.softmax"
    );
    assert!(confirmed.create(&plan).is_err());
    assert_eq!(fs::read(reopened.root().join(CODE)).unwrap(), b"changed");
}

#[test]
fn research_copy_rejects_stale_preview_destination_and_closed_session() {
    let (_temp, mut source) = fixture();
    let context = source.research_copy_context().unwrap();
    let plan = context.preview().unwrap();
    fs::write(source.root().join(CODE), "torch.logsoft").unwrap();
    assert!(context.create(&plan).is_err());
    assert!(!plan.destination().exists());
    let plan = context.preview().unwrap();
    source.save_reading_position(PAPER, 1, Some(2)).unwrap();
    assert!(context.create(&plan).is_err());
    assert!(!plan.destination().exists());
    let plan = context.preview().unwrap();
    source.remove_link("link_a").unwrap();
    assert!(context.create(&plan).is_err());
    assert!(!plan.destination().exists());
    let context = source.research_copy_context().unwrap();
    let plan = context.preview().unwrap();
    source.close().unwrap();
    assert!(context.create(&plan).is_err());
    let reopened = open_project(source.root(), source.data_dir()).unwrap();
    assert!(reopened
        .research_copy_context()
        .unwrap()
        .create(&plan)
        .is_err());
    assert!(!plan.destination().exists());
}

#[test]
fn research_copy_manifest_failure_rolls_back_recent_project_and_registry() {
    let (_temp, source) = fixture();
    let target = source.data_dir().canonicalize().unwrap().join("reserved");
    fs::create_dir(&target).unwrap();
    let manifest = target.join("project.yaml");
    fs::write(&manifest, "occupied").unwrap();
    let previous = source.database.recent_projects(10).unwrap();
    let result = source.database.seed_research_copy(
        source.state(),
        &source.reading_state().unwrap(),
        &target,
        || fs::File::create_new(&manifest).map(drop),
    );
    assert!(matches!(result, Err(WorkspaceError::Io(_))));
    assert_eq!(fs::read(manifest).unwrap(), b"occupied");
    assert_eq!(source.database.recent_projects(10).unwrap(), previous);
    assert!(source
        .database
        .project_state_by_root(&target)
        .unwrap()
        .is_none());
}

#[test]
fn research_copy_rejects_nested_profile_and_occupied_parent() {
    let (_temp, mut source) = fixture();
    fs::write(source.data_dir().join(LOCAL_COPY_DIR), "occupied").unwrap();
    assert!(source.research_copy_context().unwrap().preview().is_err());
    source.close().unwrap();
    let nested = open_project(source.root(), &source.root().join("profile")).unwrap();
    assert!(nested.research_copy_context().unwrap().preview().is_err());
    assert!(!nested.data_dir().join(LOCAL_COPY_DIR).exists());
}

#[test]
fn project_snapshot_freezes_sqlite_even_when_exchange_file_is_stale() {
    let (_temp, mut source) = fixture();
    let context = SnapshotContext::from_session(&source).unwrap();
    let generation = source.generation();
    let yaml = source.root().join(LINKS_PATH);
    fs::write(&yaml, "broken: [").unwrap();
    let original = source.registry().file.clone();
    let base = context.capture(generation, false).unwrap();
    assert!(!base.files.contains_key(LINKS_PATH));
    assert_eq!(fs::read_to_string(&yaml).unwrap(), "broken: [");
    fs::remove_file(&yaml).unwrap();
    assert_eq!(context.preview(generation).unwrap().id, base.id);
    source.remove_link("link_a").unwrap();
    let newer = context.capture(generation, false).unwrap();
    assert_ne!(newer.id, base.id);
    assert_eq!(newer.files, base.files);
    assert!(context.compare(generation, &base).unwrap().records_changed);
    assert_eq!(base.records.as_ref().unwrap().links, 1);
    assert_eq!(newer.records.as_ref().unwrap().links, 0);
    assert!(!yaml.exists());
    let fork = context.fork(generation, &base.id, "frozen", None).unwrap();
    assert!(!fork.join(LINKS_PATH).exists());
    let mut copy = open_project(&fork, source.data_dir()).unwrap();
    assert_eq!(copy.registry().file, original);
    assert_eq!(copy.margin_positions(), source.margin_positions());
    assert!(copy.undo().is_err());
    copy.export_yaml().unwrap();
    assert!(fork.join(LINKS_PATH).exists());
    assert!(source.registry().file.links.is_empty());
    source.undo().unwrap();
    assert_eq!(source.registry().file, original);
    assert!(!yaml.exists());
}

#[test]
fn snapshot_and_research_copy_preserve_independent_pdf_marks_and_source_notes() {
    let (_temp, mut source) = fixture();
    let key = source.project_key();
    let context = SnapshotContext::from_session(&source).unwrap();
    let generation = source.generation();
    let before = context.capture(generation, false).unwrap();
    let (state, _, _) =
        source
            .database
            .write_annotation(
                key,
                source.state().registry_revision,
                None,
                AnnotationChange::Create {
                    draft: PdfAnnotationDraft {
                        path: PAPER.into(),
                        digest: heron_store::sha256_hex(
                            &fs::read(source.root().join(PAPER)).unwrap(),
                        ),
                        page: 1,
                        page_count: 1,
                        color: AnnotationColor::Yellow,
                        shape: AnnotationShape::Highlight {
                            rects: vec![
                                AnnotationRect::from_normalized(0.12, 0.24, 0.4, 0.03).unwrap()
                            ],
                        },
                        thickness_ppm: 0,
                        excerpt: "保留标注".into(),
                    },
                },
                || Ok(()),
            )
            .unwrap();
    let annotated = context.capture(generation, false).unwrap();
    assert_ne!(before.id, annotated.id);
    source
        .database
        .write_sticky(
            key,
            state.registry_revision,
            None,
            StickyChange::Create {
                body: "保留便签".into(),
                anchor: StickyAnchor::Source {
                    path: CODE.into(),
                    file_hash: format!("sha256:{}", heron_store::sha256_hex(b"torch.softmax")),
                    line: 1,
                    column_utf16: 1,
                    dx_milli: 0,
                    dy_milli: 0,
                },
            },
            || Ok(()),
        )
        .unwrap();
    source.reload().unwrap();
    let saved = context.capture(generation, false).unwrap();
    assert_ne!(saved.id, annotated.id);
    let summary = saved.records.as_ref().unwrap();
    assert_eq!((summary.annotations, summary.stickies), (1, 1));
    let research = source.research_copy_context().unwrap();
    let local = research.create(&research.preview().unwrap()).unwrap();
    let fork = context
        .fork(generation, &saved.id, "annotated", None)
        .unwrap();
    for path in [&local.root, &fork] {
        let copy = open_project(path, source.data_dir()).unwrap();
        assert_eq!(copy.annotations(), source.annotations());
        assert_eq!(copy.stickies(), source.stickies());
        assert_eq!(copy.registry().file, source.registry().file);
        assert!(!path.join(LINKS_PATH).exists());
    }
    let old = context.fork(generation, &before.id, "prior", None).unwrap();
    let copy = open_project(&old, source.data_dir()).unwrap();
    assert!(copy.annotations().is_empty());
    assert!(copy.stickies().is_empty());
    assert_eq!(source.annotations().len(), 1);
    assert_eq!(source.stickies().len(), 1);
}
