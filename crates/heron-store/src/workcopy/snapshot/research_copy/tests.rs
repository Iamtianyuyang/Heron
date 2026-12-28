use super::*;
use crate::workcopy::snapshot::{project_inventory, tests::register};

#[test]
fn rejected_checkpoint_does_not_publish_the_snapshot_or_replace_the_previous_pin() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let data = root.join("data");
    let source = root.join("source");
    fs::create_dir(&source).unwrap();
    fs::write(source.join("project.yaml"), "name: test").unwrap();
    fs::write(source.join("code.py"), "original").unwrap();
    fs::write(source.join("paper.pdf"), b"%PDF").unwrap();
    fs::create_dir_all(data.join(LOCAL_COPY_DIR)).unwrap();
    register(&source, &data);
    let target = data.join(LOCAL_COPY_DIR).join("test-copy");
    let baseline = project_inventory(&source, &data).unwrap().id;
    create(&source, &data, &target, &baseline, |publish| {
        publish().map_err(err)
    })
    .unwrap();
    register(&target, &data);
    let record = checkpoint::ResearchCheckpoint {
        id: 0,
        snapshot_id: String::new(),
        paper: "paper.pdf".into(),
        page: 4,
        digest: sha256_hex(b"%PDF"),
        region_id: "reg_one".into(),
        link_id: "link_one".into(),
        path: "code.py".into(),
        start: 1,
        end: 1,
        reason: "原因".into(),
        next: "继续".into(),
        anchor_hash: "a".repeat(64),
    };
    let first = checkpoint::save(
        &target,
        &data,
        record.clone(),
        &sha256_hex(b"original"),
        || Ok(()),
    )
    .unwrap();
    fs::write(target.join("code.py"), "changed").unwrap();
    let failed = checkpoint::save(&target, &data, record, &sha256_hex(b"changed"), || {
        Err("closed".into())
    });
    assert_eq!(failed.unwrap_err(), "closed");
    let (latest, bytes) = checkpoint::latest(&target, &data, 1024).unwrap().unwrap();
    assert_eq!(latest, first);
    assert_eq!(bytes, b"original");
    let database = open(&target, &data, false).unwrap();
    let count: i64 = database
        .query_row(
            "SELECT COUNT(*) FROM contents WHERE digest=?1",
            [sha256_hex(b"changed")],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(count, 0);
}

#[test]
fn research_copy_rejects_damaged_entries_and_foreign_marker() {
    let temp = tempfile::tempdir().unwrap();
    let data = temp.path().canonicalize().unwrap().join("data");
    let source = temp.path().canonicalize().unwrap().join("source");
    fs::create_dir(&source).unwrap();
    fs::write(source.join("project.yaml"), "name: test").unwrap();
    fs::write(source.join("code.py"), "original").unwrap();
    fs::create_dir_all(data.join(LOCAL_COPY_DIR)).unwrap();
    register(&source, &data);
    let target = data.join(LOCAL_COPY_DIR).join("test-copy");
    let id = project_inventory(&source, &data).unwrap().id;
    create(&source, &data, &target, &id, |publish| {
        publish().map_err(err)
    })
    .unwrap();
    let database = open(&target, &data, true).unwrap();
    database
        .execute(
            "UPDATE entries SET digest = ?1 WHERE path = 'code.py'",
            ["0".repeat(64)],
        )
        .unwrap();
    assert!(baseline(&target, &data).is_err());
    database
        .execute("UPDATE research_copy_baseline SET project = 'other'", [])
        .unwrap();
    assert!(baseline_id(&target, &data).is_err());
}
