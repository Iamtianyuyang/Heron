use super::*;
use std::fs;

#[test]
fn recovery_never_treats_an_external_change_as_the_draft_save_baseline() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("模型.py");
    fs::write(&path, "external").unwrap();
    let mut editor = EditorDocument::open(&path).unwrap();
    let disk_hash = editor.file_hash().to_owned();
    let base = EditorDocument::from_bytes(b"old")
        .unwrap()
        .file_hash()
        .to_owned();
    editor.replace_utf16(0..8, "本地草稿").unwrap();
    editor.guard_recovered_source(base.clone(), "gbk".into());
    assert!(editor.undo().unwrap());
    assert!(editor.dirty());
    assert!(!editor.dirty_before_conflict());
    assert!(matches!(
        editor.save(),
        Err(EditorError::FileChanged { .. })
    ));
    assert!(editor.redo().unwrap());
    assert!(editor.dirty_before_conflict());
    assert_eq!(editor.file_hash(), disk_hash);
    assert_eq!(
        editor.recovered_source_conflict(),
        Some((base.as_str(), "gbk"))
    );
    assert!(
        matches!(editor.save(), Err(EditorError::FileChanged { expected, actual, .. }) if expected == base && actual == disk_hash)
    );
    assert_eq!(fs::read(&path).unwrap(), b"external");
    fs::write(&path, [0; 8]).unwrap();
    assert!(editor.reload().is_err());
    assert!(editor.recovered_source_conflict().is_some());
    assert_eq!(editor.text(), "本地草稿");
    fs::write(&path, "updated").unwrap();
    editor.reload().unwrap();
    assert!(!editor.dirty());
    assert!(editor.recovered_source_conflict().is_none());
    assert_eq!(editor.text(), "updated");
    editor.replace_utf16(0..7, "reviewed").unwrap();
    editor.save().unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"reviewed");
}
