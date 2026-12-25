use super::*;
use heron_store::{sha256_hex, HistoryEntityKind};
use std::fmt::Write;

const SOURCE: &str = "源码.py";
const TEXT: &str = "中文😀\r\n\r\n尾行\n";
const PAPER: &str = "theory/论文.pdf";

fn paper_bytes() -> Vec<u8> {
    let mut pdf = String::from("%PDF-1.7\n");
    let mut offsets = Vec::new();
    for object in [
        "<< /Type /Catalog /Pages 2 0 R >>",
        "<< /Type /Pages /Count 1 /Kids [3 0 R] /MediaBox [0 0 100 100] >>",
        "<< /Type /Page /Parent 2 0 R >>",
    ] {
        offsets.push(pdf.len());
        writeln!(pdf, "{} 0 obj\n{object}\nendobj", offsets.len()).unwrap();
    }
    let start = pdf.len();
    writeln!(pdf, "xref\n0 4\n0000000000 65535 f ").unwrap();
    for offset in offsets {
        writeln!(pdf, "{offset:010} 00000 n ").unwrap();
    }
    writeln!(
        pdf,
        "trailer\n<< /Root 1 0 R /Size 4 >>\nstartxref\n{start}\n%%EOF"
    )
    .unwrap();
    pdf.into_bytes()
}

fn setup() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let (temp, root, data) = setup_project();
    fs::write(root.join(SOURCE), TEXT).unwrap();
    fs::write(root.join(PAPER), paper_bytes()).unwrap();
    (temp, root, data)
}

fn source(line: u32, column_utf16: u32) -> StickyAnchor {
    StickyAnchor::Source {
        path: SOURCE.into(),
        file_hash: format!("sha256:{}", sha256_hex(TEXT.as_bytes())),
        line,
        column_utf16,
        dx_milli: -125,
        dy_milli: 625,
    }
}

fn paper() -> StickyAnchor {
    StickyAnchor::Paper {
        path: PAPER.into(),
        digest: sha256_hex(&paper_bytes()),
        page: 1,
        page_count: 1,
        x_ppm: 500_000,
        y_ppm: 1_000_000,
    }
}

fn create(anchor: StickyAnchor) -> StickyChange {
    StickyChange::Create {
        body: "中文😀".into(),
        anchor,
    }
}

fn commit(session: &mut ProjectSession, change: StickyChange) -> Result<String, AppError> {
    let write = session.prepare_sticky_change(&session.sticky_stamp(), change)?;
    session.finish_sticky_write(write.run()?)
}

#[test]
fn moving_across_surfaces_is_one_undoable_edit_after_reopen() {
    let (_temp, root, data) = setup();
    let original_yaml = fs::read(root.join(LINKS_PATH)).unwrap();
    let mut session = open_project(&root, &data).unwrap();
    let id = commit(&mut session, create(paper())).unwrap();
    let edit = StickyChange::Edit {
        id: id.clone(),
        body: "调整😀\n第二行".into(),
    };
    assert_eq!(commit(&mut session, edit).unwrap(), id);
    let before = session.sticky(&id).unwrap().clone();
    let change = StickyChange::Move {
        id: id.clone(),
        anchor: source(1, 5),
    };
    assert_eq!(commit(&mut session, change).unwrap(), id);
    let moved = session.sticky(&id).unwrap().clone();
    assert_eq!(moved.body, before.body);
    assert_eq!(moved.anchor, source(1, 5));
    assert_eq!(session.stickies().len(), 1);
    session.close().unwrap();
    let mut reopened = open_project(&root, &data).unwrap();
    assert_eq!(reopened.sticky(&id), Some(&moved));
    let entry = reopened.undo_with_history().unwrap();
    assert_eq!(entry.entities.len(), 1);
    assert_eq!(entry.entities[0].kind, HistoryEntityKind::Sticky);
    assert_eq!(entry.entities[0].id, id);
    assert_eq!(reopened.sticky(&id), Some(&before));
    reopened.redo().unwrap();
    assert_eq!(reopened.sticky(&id), Some(&moved));
    let back = StickyChange::Move {
        id: id.clone(),
        anchor: paper(),
    };
    commit(&mut reopened, back).unwrap();
    assert_eq!(reopened.sticky(&id), Some(&before));
    let delete = StickyChange::Delete { id: id.clone() };
    assert_eq!(commit(&mut reopened, delete).unwrap(), id);
    assert!(reopened.stickies().is_empty());
    reopened.undo().unwrap();
    reopened.reload().unwrap();
    assert_eq!(reopened.sticky(&id), Some(&before));
    reopened.redo().unwrap();
    assert!(reopened.stickies().is_empty());
    assert!(reopened.registry().file.links.is_empty());
    assert!(reopened.registry().file.regions.is_empty());
    assert!(reopened.registry().file.code_blocks.is_empty());
    assert!(reopened.margin_positions().is_empty());
    assert_eq!(fs::read(root.join(LINKS_PATH)).unwrap(), original_yaml);
    assert_eq!(fs::read(root.join(PAPER)).unwrap(), paper_bytes());
    assert_eq!(fs::read_to_string(root.join(SOURCE)).unwrap(), TEXT);
}

#[test]
fn cursor_boundaries_and_projection_require_the_verified_file() {
    let (_temp, root, data) = setup();
    let mut session = open_project(&root, &data).unwrap();
    let stamp = session.sticky_stamp();
    for (line, column) in [(1, 4), (1, 6), (2, 2), (5, 1)] {
        assert!(commit(&mut session, create(source(line, column))).is_err());
    }
    assert_eq!(session.sticky_stamp(), stamp);
    for (line, column) in [(1, 3), (1, 5), (2, 1), (4, 1)] {
        commit(&mut session, create(source(line, column))).unwrap();
    }
    let hash = format!("sha256:{}", sha256_hex(TEXT.as_bytes()));
    assert!(source(1, 3).matches_source(SOURCE, Some(&hash)));
    assert!(!source(1, 3).matches_source(SOURCE, None));
    assert!(!source(1, 3).matches_source("另一个.py", Some(&hash)));
    assert!(!source(1, 3).matches_source(SOURCE, Some("stale")));
    let digest = sha256_hex(&paper_bytes());
    assert!(paper().matches_paper(PAPER, Some((&digest, 1)), 1));
    assert!(!paper().matches_paper(PAPER, None, 1));
    assert!(!paper().matches_paper(PAPER, Some((&digest, 2)), 1));
    assert!(!paper().matches_paper(PAPER, Some((&digest, 1)), 2));
}

#[test]
fn either_changed_endpoint_or_a_new_alias_aborts_the_transfer() {
    let (_temp, root, data) = setup();
    let mut session = open_project(&root, &data).unwrap();
    let id = commit(&mut session, create(source(1, 1))).unwrap();
    let same_file = StickyChange::Move {
        id: id.clone(),
        anchor: source(1, 4),
    };
    assert!(commit(&mut session, same_file).is_err());
    let stamp = session.sticky_stamp();
    let change = StickyChange::Move {
        id: id.clone(),
        anchor: paper(),
    };
    let write = session
        .prepare_sticky_change(&stamp, change.clone())
        .unwrap();
    fs::write(root.join(PAPER), b"%PDF-1.7\nchanged").unwrap();
    assert!(write.run().is_err());
    fs::write(root.join(PAPER), paper_bytes()).unwrap();
    fs::write(root.join(SOURCE), "外改😀\r\n\r\n尾行\n").unwrap();
    assert!(commit(&mut session, change.clone()).is_err());
    fs::write(root.join(SOURCE), TEXT).unwrap();
    fs::hard_link(root.join(SOURCE), root.join("别名.py")).unwrap();
    assert!(commit(&mut session, change).is_err());
    session.reload().unwrap();
    assert_eq!(session.sticky_stamp(), stamp);
    assert_eq!(session.sticky(&id).unwrap().anchor, source(1, 1));
}

#[test]
fn stamps_receipts_and_queued_writes_cannot_cross_sessions() {
    let (_temp, root, data) = setup();
    let (_other_temp, other_root, other_data) = setup();
    let mut session = open_project(&root, &data).unwrap();
    let mut other = open_project(&other_root, &other_data).unwrap();
    let stamp = session.sticky_stamp();
    assert!(other
        .prepare_sticky_change(&stamp, create(paper()))
        .is_err());
    let queued = session
        .prepare_sticky_change(&stamp, create(paper()))
        .unwrap();
    let receipt = session
        .prepare_sticky_change(&stamp, create(source(1, 1)))
        .unwrap()
        .run()
        .unwrap();
    assert!(other.finish_sticky_write(receipt).is_err());
    assert!(other.stickies().is_empty());
    assert!(queued.run().is_err());
    session.reload().unwrap();
    assert!(session
        .prepare_sticky_change(&stamp, create(paper()))
        .is_err());
    let fresh = session.sticky_stamp();
    let abandoned = session
        .prepare_sticky_change(&fresh, create(paper()))
        .unwrap();
    drop(session);
    assert!(abandoned.run().is_err());
    let reopened = open_project(&root, &data).unwrap();
    assert!(reopened
        .prepare_sticky_change(&fresh, create(paper()))
        .is_err());
    assert_eq!(reopened.stickies().len(), 1);
}

#[test]
fn stale_receipt_cannot_replace_newer_memory_or_a_different_note() {
    let (_temp, root, data) = setup();
    let mut session = open_project(&root, &data).unwrap();
    let first = commit(&mut session, create(paper())).unwrap();
    let second = commit(&mut session, create(source(1, 3))).unwrap();
    let stamp = session.sticky_stamp();
    let edit = StickyChange::Edit {
        id: first.clone(),
        body: "第一处".into(),
    };
    let write = session.prepare_sticky_change(&stamp, edit).unwrap();
    let receipt = write.run().unwrap();
    session.reload().unwrap();
    session.undo().unwrap();
    let snapshot = session.stickies().to_vec();
    assert!(session.finish_sticky_write(receipt).is_err());
    assert_eq!(session.stickies(), snapshot.as_slice());
    assert_eq!(session.sticky(&first).unwrap().body, "中文😀");
    assert_eq!(session.sticky(&second).unwrap().anchor, source(1, 3));
    let same = StickyChange::Move {
        id: second,
        anchor: source(1, 3),
    };
    assert!(commit(&mut session, same).is_err());
    session.redo().unwrap();
    assert_eq!(session.sticky(&first).unwrap().body, "第一处");
}
