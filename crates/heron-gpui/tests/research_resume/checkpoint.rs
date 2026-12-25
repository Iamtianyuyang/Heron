use std::fs;

use heron_app::{
    CheckpointInput, CheckpointLocation, ProjectSession, ResearchCheckpoint, SnapshotChangeKind,
    SnapshotContext,
};
use heron_editor::{EditorDocument, Position, TextRange};
use heron_store::sha256_hex;

use crate::association::{LINK, NOTE, REGION};
use crate::fixture::{DIGEST, PAPER, SOURCE};

pub fn edit_and_pin(copy: &ProjectSession) -> ResearchCheckpoint {
    let mut editor = EditorDocument::open_project(copy, SOURCE).unwrap();
    let line = editor.line_text(193).unwrap();
    let column = line.find(" - 1,").unwrap() + 3;
    let position = |column| Position { line: 193, column };
    editor
        .replace(
            TextRange {
                start: position(column),
                end: position(column + 1),
            },
            "2",
        )
        .unwrap();
    assert!(editor.dirty());
    let file_hash = editor.save().unwrap();
    assert!(!editor.dirty());
    assert_eq!(editor.line_text(217).unwrap(), line);
    let context = copy.research_copy_context().unwrap();
    assert!(!copy.has_research_checkpoint().unwrap());
    let saved = context
        .save_checkpoint(CheckpointInput {
            paper: PAPER.into(),
            page: 4,
            link_id: LINK.into(),
            path: SOURCE.into(),
            file_hash,
            reason: "从倒数第二步开始采样。".into(),
            next: "对比少一步去噪的结果。".into(),
        })
        .unwrap();
    assert_eq!((saved.start, saved.end), (194, 194));
    saved
}

fn located(line: u32) -> CheckpointLocation {
    CheckpointLocation::Located {
        start: line,
        end: line,
    }
}

pub fn resume(copy: &ProjectSession, saved: &ResearchCheckpoint) {
    let state = copy.reading_state().unwrap();
    assert_eq!(state.positions[0].pdf_page, Some(2));
    let restored = copy
        .research_copy_context()
        .unwrap()
        .resume_checkpoint()
        .unwrap()
        .unwrap();
    assert_eq!(&restored.checkpoint, saved);
    assert_eq!(restored.location, located(194));
    let record = restored.checkpoint;
    assert_eq!(record.paper, PAPER);
    assert_eq!(record.digest, DIGEST);
    assert_eq!(record.page, 4);
    assert_eq!(record.region_id, REGION);
    assert_eq!(record.link_id, LINK);
    assert_eq!(record.path, SOURCE);
    assert_eq!(record.reason, "从倒数第二步开始采样。");
    assert_eq!(record.next, "对比少一步去噪的结果。");
    let editor = EditorDocument::open_project(copy, &record.path).unwrap();
    assert_eq!(restored.file_hash.as_deref(), Some(editor.file_hash()));
    assert_eq!(copy.reading_state().unwrap(), state);
    copy.save_reading_position(&record.paper, 1, Some(record.page))
        .unwrap();
    copy.save_reading_selection(
        Some(&record.paper),
        Some(&record.region_id),
        Some(&record.link_id),
    )
    .unwrap();
    assert_eq!(copy.reading_state().unwrap().positions[0].pdf_page, Some(4));
    assert_eq!(copy.registry().file.links[0].note, NOTE);
}

pub fn check_diff(copy: &ProjectSession, saved: &ResearchCheckpoint, original: &str) -> String {
    let context = copy.research_copy_context().unwrap();
    let baseline = context.baseline().unwrap().unwrap();
    assert_ne!(saved.snapshot_id, baseline.id);
    let snapshots = SnapshotContext::from_session(copy).unwrap();
    let generation = copy.generation();
    let diff = snapshots.compare(generation, &baseline).unwrap();
    assert_eq!(diff.changes.len(), 1);
    assert_eq!(diff.changes[0].path, SOURCE);
    assert_eq!(diff.changes[0].kind, SnapshotChangeKind::Changed);
    let pair = snapshots
        .read_pair(generation, &baseline, &diff.current, SOURCE)
        .unwrap();
    assert_eq!(pair.snapshot, original);
    let previous = original.lines().nth(193).unwrap();
    let edited = previous.replace(" - 1,", " - 2,");
    assert_eq!(pair.current, original.replacen(previous, &edited, 1));
    assert_eq!(pair.current.lines().nth(193), Some(edited.as_str()));
    assert_eq!(pair.current.lines().nth(217), Some(previous));
    assert_eq!(
        snapshots
            .read_snapshot_text(generation, &saved.snapshot_id, SOURCE)
            .unwrap(),
        pair.current
    );
    pair.current
}

pub fn external_edits(copy: &ProjectSession, saved: &ResearchCheckpoint, edited: &str) {
    let context = copy.research_copy_context().unwrap();
    let verify = |body: &str, expected| {
        fs::write(copy.root().join(SOURCE), body).unwrap();
        let result = context.resume_checkpoint().unwrap().unwrap();
        assert_eq!(&result.checkpoint, saved);
        assert_eq!(result.location, expected);
        let hash = matches!(expected, CheckpointLocation::Located { .. })
            .then(|| format!("sha256:{}", sha256_hex(body.as_bytes())));
        assert_eq!(result.file_hash, hash);
    };
    verify(&format!("# shifted\n{edited}"), located(195));
    verify(
        &format!("{edited}\n{edited}"),
        CheckpointLocation::Ambiguous,
    );
    verify(
        &edited.replacen("self.num_timesteps - 2,", "self.num_timesteps - 3,", 1),
        CheckpointLocation::Changed,
    );
    verify(edited, located(194));
}
