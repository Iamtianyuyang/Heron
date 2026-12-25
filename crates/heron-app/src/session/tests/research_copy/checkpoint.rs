use super::*;
use crate::{CheckpointInput, CheckpointLocation, CodeFrameRange, ResearchCopyContext};
use heron_store::sha256_hex;

mod bom;

const PAPER_PATH: &str = "papers/ddpm.pdf";
const SOURCE: &str = "code/diffusion_utils.py";
const ORIGINAL: &str = "    i_0 = tf.constant(self.num_timesteps - 1, dtype=tf.int32)";
const EDITED: &str = "    i_0 = tf.constant(self.num_timesteps - 2, dtype=tf.int32)";

fn source_text(line: &str) -> String {
    format!(
        "{}{line}\n{}{}\n    return i_0\n",
        "# author\n".repeat(193),
        "# other\n".repeat(23),
        ORIGINAL
    )
}

fn setup() -> (tempfile::TempDir, ProjectSession, ProjectSession) {
    let (temp, source, copy) = setup_anchor(&source_text(ORIGINAL), 194, ORIGINAL, None);
    fs::write(copy.root().join(SOURCE), source_text(EDITED)).unwrap();
    (temp, source, copy)
}

fn setup_anchor(
    baseline: &str,
    line: u32,
    snippet: &str,
    columns: Option<(u32, u32)>,
) -> (tempfile::TempDir, ProjectSession, ProjectSession) {
    let (temp, root, data) = setup_project();
    fs::write(
        root.join("project.yaml"),
        "schema_version: '0.1'\nname: DDPM\n",
    )
    .unwrap();
    fs::create_dir(root.join("code")).unwrap();
    fs::create_dir(root.join("papers")).unwrap();
    fs::write(root.join(PAPER_PATH), b"%PDF-1.4\n").unwrap();
    fs::write(root.join(SOURCE), baseline).unwrap();
    let mut source = open_project(&root, &data).unwrap();
    let (mut region, mut link) = region_link::pair("reg_alg2", "link_sample");
    region.theory.path = PAPER_PATH.into();
    region.theory.area.as_mut().unwrap().digest = sha256_hex(b"%PDF-1.4\n");
    link.theory.path = PAPER_PATH.into();
    link.code.path = SOURCE.into();
    link.code.snippet = snippet.into();
    link.code.start = line;
    link.code.end = line;
    (link.code.start_column, link.code.end_column) = columns.unzip();
    link.code.hash = format!("sha256:{}", sha256_hex(snippet.trim().as_bytes()));
    source.create_region_link(region, link).unwrap();
    let context = source.research_copy_context().unwrap();
    let copy = context.create(&context.preview().unwrap()).unwrap();
    let session = open_project(&copy.root, &data).unwrap();
    (temp, source, session)
}

fn input(project: &ProjectSession) -> CheckpointInput {
    CheckpointInput {
        paper: PAPER_PATH.into(),
        page: 4,
        link_id: "link_sample".into(),
        path: SOURCE.into(),
        file_hash: format!(
            "sha256:{}",
            sha256_hex(&fs::read(project.root().join(SOURCE)).unwrap())
        ),
        reason: "比较采样起点".into(),
        next: "检查边界步".into(),
    }
}

fn location(context: &ResearchCopyContext) -> CheckpointLocation {
    let resume = context.resume_checkpoint().unwrap().unwrap();
    assert_eq!(
        resume.file_hash.is_some(),
        matches!(resume.location, CheckpointLocation::Located { .. })
    );
    resume.location
}

fn preview(context: &ResearchCopyContext, input: &CheckpointInput) -> Result<(u32, u32), AppError> {
    context.preview_checkpoint_range(
        &input.paper,
        input.page,
        &input.link_id,
        &input.path,
        &input.file_hash,
    )
}

#[test]
fn checkpoint_rejects_verified_unpair() {
    let (_temp, _source, mut copy) = setup();
    let mut link = copy.registry().file.links[0].clone();
    link.code.start_column = Some(5);
    link.code.end_column = Some(8);
    link.code.snippet = "i_0".into();
    link.code.symbol = None;
    link.code.hash = format!("sha256:{}", sha256_hex(b"i_0"));
    link.note.clear();
    copy.upsert_link(link).unwrap();
    let plan = |copy: &ProjectSession| {
        copy.plan_unpair(
            "link_sample",
            "detached".into(),
            false,
            &input(copy).file_hash,
        )
        .unwrap()
    };
    let saved = copy.registry().clone();
    let mut pending = plan(&copy);
    pending.verify().unwrap();
    let context = copy.research_copy_context().unwrap();
    context.save_checkpoint(input(&copy)).unwrap();
    assert!(copy.commit_block_edit(pending).is_err());
    assert!(plan(&copy).verify().is_err());
    assert_eq!(copy.registry(), &saved);
}

#[test]
fn a_checkpoint_also_protects_a_previously_verified_disconnect() {
    let (_temp, _source, mut copy) = setup();
    fs::write(copy.root().join(SOURCE), source_text(ORIGINAL)).unwrap();
    let plan = |copy: &ProjectSession| {
        copy.plan_disconnect(
            "link_sample",
            "detached".into(),
            true,
            &input(copy).file_hash,
        )
        .unwrap()
    };
    let saved = copy.registry().clone();
    let mut pending = plan(&copy);
    pending.verify().unwrap();
    let context = copy.research_copy_context().unwrap();
    context.save_checkpoint(input(&copy)).unwrap();
    assert!(copy.commit_block_edit(pending).is_err());
    assert!(plan(&copy).verify().is_err());
    assert_eq!(copy.registry(), &saved);
    let mut other = saved.file.links[0].clone();
    other.id = "link_next".into();
    other.code.start = 218;
    other.code.end = 218;
    copy.upsert_link(other).unwrap();
    let mut next = input(&copy);
    next.link_id = "link_next".into();
    copy.research_copy_context()
        .unwrap()
        .save_checkpoint(next)
        .unwrap();
    let saved = copy.registry().clone();
    let root = copy.root().to_owned();
    let data = copy.data_dir().to_owned();
    drop(copy);
    let copy = open_project(&root, &data).unwrap();
    assert!(plan(&copy).verify().is_err());
    assert_eq!(copy.registry(), &saved);
}

#[test]
fn preview_checkpoint_range_checks_the_copy_without_recording_a_checkpoint() {
    let (_temp, source, mut copy) = setup();
    let context = copy.research_copy_context().unwrap();
    let saved = copy.registry().clone();
    let original = input(&copy);
    assert_eq!(preview(&context, &original).unwrap(), (194, 194));
    assert!(preview(&source.research_copy_context().unwrap(), &input(&source)).is_err());
    let mut other = input(&copy);
    other.page = 2;
    assert!(preview(&context, &other).is_err());
    fs::write(
        copy.root().join(SOURCE),
        format!("# insert\n{}", source_text(EDITED)),
    )
    .unwrap();
    assert!(preview(&context, &original).is_err());
    assert!(preview(&context, &input(&copy)).is_err());
    fs::write(copy.root().join(SOURCE), source_text(EDITED)).unwrap();
    fs::write(copy.root().join(PAPER_PATH), "replaced").unwrap();
    assert!(preview(&context, &original).is_err());
    assert!(!copy.has_research_checkpoint().unwrap());
    copy.reload().unwrap();
    assert_eq!(copy.registry(), &saved);
    copy.close().unwrap();
    assert!(preview(&context, &original).is_err());
}

#[test]
fn checkpoint_persists_changed_range_independently_of_reading_history_and_baseline() {
    let (_temp, source, mut copy) = setup();
    let baseline = copy.research_copy_baseline().unwrap().unwrap();
    let yaml = fs::read(source.root().join(LINKS_PATH)).unwrap();
    assert!(!copy.has_research_checkpoint().unwrap());
    assert!(source
        .research_copy_context()
        .unwrap()
        .save_checkpoint(input(&source))
        .is_err());
    let context = copy.research_copy_context().unwrap();
    let record = context.save_checkpoint(input(&copy)).unwrap();
    assert_eq!((record.start, record.end), (194, 194));
    assert_ne!(record.snapshot_id, baseline);
    assert!(copy.has_research_checkpoint().unwrap());
    assert!(!source.has_research_checkpoint().unwrap());
    copy.save_reading_position(PAPER_PATH, 1, Some(2)).unwrap();
    copy.save_reading_selection(Some(PAPER_PATH), None, None)
        .unwrap();
    copy.close().unwrap();
    assert!(context.resume_checkpoint().is_err());
    let reopened = open_project(copy.root(), source.data_dir()).unwrap();
    let context = reopened.research_copy_context().unwrap();
    let restored = context.resume_checkpoint().unwrap().unwrap();
    assert_eq!(restored.checkpoint, record);
    assert_eq!(restored.file_hash.unwrap(), input(&reopened).file_hash);
    assert_eq!(
        restored.location,
        CheckpointLocation::Located {
            start: 194,
            end: 194
        }
    );
    assert_eq!(
        reopened.reading_state().unwrap().positions[0].pdf_page,
        Some(2)
    );
    assert_eq!(reopened.registry().file, source.registry().file);
    assert_eq!(fs::read(reopened.root().join(LINKS_PATH)).unwrap(), yaml);
    assert_eq!(fs::read(source.root().join(LINKS_PATH)).unwrap(), yaml);
    let snapshots = SnapshotContext::from_session(&reopened).unwrap();
    let read = |id| {
        snapshots
            .read_snapshot_text(reopened.generation(), id, SOURCE)
            .unwrap()
    };
    assert_eq!(read(&record.snapshot_id), source_text(EDITED));
    assert_eq!(read(&baseline), source_text(ORIGINAL));
    assert_eq!(reopened.research_copy_baseline().unwrap(), Some(baseline));
}

#[test]
fn checkpoint_follows_only_unique_post_edit_lines_and_never_rewrites_links() {
    let (_temp, _source, mut copy) = setup();
    let path = copy.root().join(SOURCE);
    let context = copy.research_copy_context().unwrap();
    let first = context.save_checkpoint(input(&copy)).unwrap();
    fs::write(&path, format!("{}\n{EDITED}\n", source_text(EDITED))).unwrap();
    assert_eq!(location(&context), CheckpointLocation::Ambiguous);
    assert!(context.save_checkpoint(input(&copy)).is_err());
    fs::write(&path, source_text(ORIGINAL)).unwrap();
    assert_eq!(location(&context), CheckpointLocation::Changed);
    fs::write(&path, format!("# inserted\n{}", source_text(EDITED))).unwrap();
    assert_eq!(
        location(&context),
        CheckpointLocation::Located {
            start: 195,
            end: 195
        }
    );
    let second = context.save_checkpoint(input(&copy)).unwrap();
    assert!(second.id > first.id);
    assert_eq!(second.start, 195);
    assert_eq!(copy.registry().file.links[0].code.start, 194);
    fs::rename(&path, copy.root().join("code/renamed.py")).unwrap();
    assert_eq!(location(&context), CheckpointLocation::Unavailable);
    copy.remove_link("link_sample").unwrap();
    assert!(context.resume_checkpoint().is_err());
    assert_eq!(
        location(&copy.research_copy_context().unwrap()),
        CheckpointLocation::Stale
    );
}

#[test]
fn checkpoint_follows_only_valid_pdf_area_edits_and_rejects_rewired_code() {
    for legacy in [false, true] {
        let (_temp, _source, mut copy) = setup();
        let context = copy.research_copy_context().unwrap();
        let mut record = context.save_checkpoint(input(&copy)).unwrap();
        let mut area = copy.registry().file.regions[0].theory.area.clone().unwrap();
        if legacy {
            let link = &copy.registry().file.links[0];
            record.anchor_hash = sha256_hex(
                &serde_json::to_vec(&(
                    &record.region_id,
                    &area,
                    &link.code,
                    record.start,
                    record.end,
                ))
                .unwrap(),
            );
            heron_store::workcopy::snapshot::research_copy::checkpoint::save(
                copy.root(),
                SnapshotContext::from_session(&copy).unwrap().data_dir(),
                record.clone(),
                &sha256_hex(&fs::read(copy.root().join(SOURCE)).unwrap()),
                || Ok(()),
            )
            .unwrap();
        }
        for _ in 0..2 {
            let plan = copy.begin_pdf_area_edit(&record.region_id, &area).unwrap();
            area.left += 5;
            area.right += 5;
            copy.commit_pdf_area_edit_with_text(&plan, &area, |_| Some("采样".into()))
                .unwrap();
        }
        let located = CheckpointLocation::Located {
            start: 194,
            end: 194,
        };
        assert_eq!(location(&copy.research_copy_context().unwrap()), located);
        copy.undo().unwrap();
        assert_eq!(location(&copy.research_copy_context().unwrap()), located);
        copy.redo().unwrap();
        let mut link = copy.registry().file.links[0].clone();
        link.code.start = 218;
        link.code.end = 218;
        copy.upsert_link(link).unwrap();
        assert_eq!(
            location(&copy.research_copy_context().unwrap()),
            CheckpointLocation::Stale
        );
        copy.undo().unwrap();
        let mut region = copy.registry().file.regions[0].clone();
        region.theory.area.as_mut().unwrap().page = 5;
        copy.upsert_region(region).unwrap();
        assert_eq!(
            location(&copy.research_copy_context().unwrap()),
            CheckpointLocation::Stale
        );
    }
}

#[test]
fn checkpoint_rejects_stale_input_and_pdf_without_replacing_the_last_pin() {
    let (_temp, _source, copy) = setup();
    let context = copy.research_copy_context().unwrap();
    let valid = input(&copy);
    for bad in [
        CheckpointInput {
            page: 2,
            ..valid.clone()
        },
        CheckpointInput {
            path: "../source.py".into(),
            ..valid.clone()
        },
        CheckpointInput {
            link_id: "absent".into(),
            ..valid.clone()
        },
        CheckpointInput {
            reason: "  ".into(),
            ..valid.clone()
        },
        CheckpointInput {
            next: "长".repeat(2000),
            ..valid.clone()
        },
        CheckpointInput {
            file_hash: "outdated".into(),
            ..valid.clone()
        },
    ] {
        assert!(context.save_checkpoint(bad).is_err());
    }
    assert!(!copy.has_research_checkpoint().unwrap());
    let record = context.save_checkpoint(valid.clone()).unwrap();
    fs::write(copy.root().join(PAPER_PATH), b"%PDF-1.7\n").unwrap();
    assert!(context.save_checkpoint(valid).is_err());
    let restored = context.resume_checkpoint().unwrap().unwrap();
    assert_eq!(restored.checkpoint, record);
    assert_eq!(restored.location, CheckpointLocation::Stale);
    assert!(restored.file_hash.is_none());
}

#[test]
fn checkpoint_rejects_code_frame_resize_before_commit() {
    let (_temp, _source, mut copy) = setup();
    let mut link = copy.registry().file.links[0].clone();
    link.code.start_column = None;
    link.code.end_column = None;
    link.code.snippet = EDITED.into();
    link.code.symbol = None;
    link.code.hash = format!("sha256:{}", sha256_hex(EDITED.trim().as_bytes()));
    link.note.clear();
    copy.upsert_link(link).unwrap();
    let range = CodeFrameRange::lines(194, 195);
    let mut pending = copy
        .plan_code_frame_resize("link_sample", range, &input(&copy).file_hash)
        .unwrap();
    pending.verify().unwrap();
    let saved = copy.registry().clone();
    let context = copy.research_copy_context().unwrap();
    context.save_checkpoint(input(&copy)).unwrap();
    assert!(copy.commit_code_frame_resize(pending).is_err());
    let error = copy
        .plan_code_frame_resize("link_sample", range, &input(&copy).file_hash)
        .unwrap_err();
    assert!(error.to_string().contains("研究断点"), "{error}");
    assert_eq!(copy.registry(), &saved);
}
