use super::*;

const FIRST: &str = "# 🔍采样";
const BASELINE: &str = "\u{feff}# 🔍采样\r\npass\r\n";
const SAVED: &str = "\u{feff}# 🔍边界\r\npass\r\n";

#[test]
fn first_line_and_utf16_columns_ignore_the_signature_but_keep_raw_snapshot_bytes() {
    for (snippet, columns) in [(FIRST, None), ("采样", Some((5, 7)))] {
        let (_temp, source, copy) = setup_anchor(BASELINE, 1, snippet, columns);
        let context = copy.research_copy_context().unwrap();
        let path = copy.root().join(SOURCE);
        fs::write(&path, SAVED).unwrap();
        let original = input(&copy);
        assert_eq!(preview(&context, &original).unwrap(), (1, 1));
        assert!(!copy.has_research_checkpoint().unwrap());
        let record = context.save_checkpoint(original.clone()).unwrap();
        assert_eq!((record.start, record.end), (1, 1));
        let baseline = copy.research_copy_baseline().unwrap().unwrap();
        let snapshots = SnapshotContext::from_session(&copy).unwrap();
        for (id, expected) in [(&baseline, BASELINE), (&record.snapshot_id, SAVED)] {
            let bytes = heron_store::workcopy::snapshot::read_file_bytes(
                copy.root(),
                snapshots.data_dir(),
                id,
                SOURCE,
                1024,
            )
            .unwrap();
            assert_eq!(bytes, expected.as_bytes());
        }
        let restored = context.resume_checkpoint().unwrap().unwrap();
        assert_eq!(restored.file_hash, Some(original.file_hash));
        let first = CheckpointLocation::Located { start: 1, end: 1 };
        assert_eq!(restored.location, first);
        fs::write(&path, "\u{feff}# header\r\n# 🔍边界\r\npass\r\n").unwrap();
        let shifted = input(&copy);
        let restored = context.resume_checkpoint().unwrap().unwrap();
        assert_eq!(restored.checkpoint, record);
        assert_eq!(
            restored.location,
            CheckpointLocation::Located { start: 2, end: 2 }
        );
        assert_eq!(restored.file_hash.as_ref(), Some(&shifted.file_hash));
        assert_eq!(preview(&context, &shifted).unwrap(), (2, 2));
        let moved = context.save_checkpoint(shifted).unwrap();
        assert_eq!((moved.start, moved.end), (2, 2));
        fs::write(&path, SAVED).unwrap();
        assert_eq!(location(&context), first);
        assert_eq!(preview(&context, &input(&copy)).unwrap(), (1, 1));
        assert_eq!(copy.registry().file, source.registry().file);
        assert_eq!(
            fs::read(source.root().join(SOURCE)).unwrap(),
            BASELINE.as_bytes()
        );
    }
}

#[test]
fn first_line_rejects_wrong_raw_hash_and_unsafe_relocation() {
    let (_temp, _source, copy) = setup_anchor(BASELINE, 1, FIRST, None);
    let context = copy.research_copy_context().unwrap();
    let path = copy.root().join(SOURCE);
    fs::write(&path, SAVED).unwrap();
    let record = context.save_checkpoint(input(&copy)).unwrap();
    let mut wrong = input(&copy);
    wrong.file_hash = format!("sha256:{}", sha256_hex(&SAVED.as_bytes()[3..]));
    assert!(preview(&context, &wrong).is_err());
    assert!(context.save_checkpoint(wrong).is_err());
    fs::write(&path, "\u{feff}# 🔍边界\r\n# 🔍边界\r\npass\r\n").unwrap();
    assert_eq!(location(&context), CheckpointLocation::Ambiguous);
    assert!(preview(&context, &input(&copy)).is_err());
    assert!(context.save_checkpoint(input(&copy)).is_err());
    for changed in [BASELINE, "\u{feff}\u{feff}# 🔍边界\r\npass\r\n"] {
        fs::write(&path, changed).unwrap();
        assert_eq!(location(&context), CheckpointLocation::Changed);
    }
    assert_eq!(
        context.resume_checkpoint().unwrap().unwrap().checkpoint,
        record
    );
}
