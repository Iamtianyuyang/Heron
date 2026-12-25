use std::fs;

use heron_app::TextDocument;
use heron_editor::{
    EditorDocument, EditorError, Position, TextEncoding, TextRange, MAX_TEXT_BYTES,
};
use tempfile::tempdir;

mod project;

fn position(line: usize, column: usize) -> Position {
    Position { line, column }
}

#[test]
fn unicode_edits_preserve_crlf_and_undo_exactly() {
    let original = "fn 解析() {\r\n    // 注释\r\n}\r\n";
    let mut document = EditorDocument::from_bytes(original.as_bytes()).unwrap();
    document
        .replace(
            TextRange {
                start: position(1, 7),
                end: position(1, 9),
            },
            "变量🙂",
        )
        .unwrap();
    assert_eq!(document.line_text(1).unwrap(), "    // 变量🙂");
    assert_eq!(document.text().matches("\r\n").count(), 3);
    assert!(!document.text().replace("\r\n", "").contains('\n'));
    assert!(document.undo().unwrap());
    assert_eq!(document.text(), original);
    assert!(document.redo().unwrap());
    assert!(document.text().contains("变量🙂"));
}

#[test]
fn grouped_edits_track_saved_history_across_undo_and_redo() {
    let temp = tempdir().unwrap();
    let path = temp.path().join("main.rs");
    fs::write(&path, "abc\n").unwrap();
    let mut document = EditorDocument::open(&path).unwrap();
    document.begin_group().unwrap();
    document.insert_at(position(0, 0), "x").unwrap();
    document.insert_at(position(0, 1), "y").unwrap();
    assert!(document.end_group().unwrap());
    assert_eq!(document.text(), "xyabc\n");
    document.save().unwrap();
    assert!(!document.dirty());
    assert!(document.undo().unwrap());
    assert_eq!(document.text(), "abc\n");
    assert!(document.dirty());
    assert!(document.redo().unwrap());
    assert_eq!(document.text(), "xyabc\n");
    assert!(!document.dirty());
    assert!(!document.redo().unwrap());
}

#[test]
fn save_refuses_external_modification_and_deletion() {
    let temp = tempdir().unwrap();
    let path = temp.path().join("notes.md");
    fs::write(&path, "original\n").unwrap();
    let mut document = EditorDocument::open(&path).unwrap();
    document.insert_at(position(0, 0), "local ").unwrap();
    fs::write(&path, "external\n").unwrap();
    assert!(matches!(
        document.save(),
        Err(EditorError::FileChanged { .. })
    ));
    assert_eq!(fs::read_to_string(&path).unwrap(), "external\n");
    document.reload().unwrap();
    assert_eq!(document.text(), "external\n");
    document.insert_at(position(0, 0), "local ").unwrap();
    fs::remove_file(&path).unwrap();
    assert!(matches!(
        document.save(),
        Err(EditorError::FileRemoved { .. })
    ));
}

#[test]
fn atomic_save_preserves_utf16_and_gbk_encodings() {
    let temp = tempdir().unwrap();
    let utf16_path = temp.path().join("utf16.txt");
    fs::write(
        &utf16_path,
        TextEncoding::Utf16Le.encode("中文\r\n").unwrap(),
    )
    .unwrap();
    let mut utf16 = EditorDocument::open(&utf16_path).unwrap();
    utf16.insert_at(position(1, 0), "追加").unwrap();
    utf16.save().unwrap();
    assert!(fs::read(&utf16_path).unwrap().starts_with(&[0xFF, 0xFE]));
    assert_eq!(
        EditorDocument::open(&utf16_path).unwrap().text(),
        "中文\r\n追加"
    );

    let gbk_path = temp.path().join("gbk.txt");
    fs::write(&gbk_path, TextEncoding::Gbk.encode("中文\n").unwrap()).unwrap();
    let mut gbk = EditorDocument::open(&gbk_path).unwrap();
    gbk.insert_at(position(1, 0), "追加").unwrap();
    gbk.save().unwrap();
    let bytes = fs::read(&gbk_path).unwrap();
    let (decoded, _, had_errors) = encoding_rs::GBK.decode(&bytes);
    assert!(!had_errors);
    assert_eq!(decoded, "中文\n追加");
}

#[test]
fn gbk_unrepresentable_edit_does_not_touch_the_file() {
    let temp = tempdir().unwrap();
    let path = temp.path().join("gbk.txt");
    let original = TextEncoding::Gbk.encode("中文\n").unwrap();
    fs::write(&path, &original).unwrap();
    let mut document = EditorDocument::open(&path).unwrap();
    document.insert_at(position(1, 0), "🙂").unwrap();
    assert!(matches!(
        document.save(),
        Err(EditorError::Unrepresentable { .. })
    ));
    assert_eq!(fs::read(&path).unwrap(), original);
}

#[test]
fn rejects_binary_oversized_and_invalid_ranges() {
    assert!(matches!(
        EditorDocument::from_bytes(b"abc\0def"),
        Err(EditorError::Binary)
    ));
    let oversized = vec![b'a'; (MAX_TEXT_BYTES + 1) as usize];
    assert!(matches!(
        EditorDocument::from_bytes(&oversized),
        Err(EditorError::TooLarge { .. })
    ));
    let mut document = EditorDocument::from_bytes(b"abc\n").unwrap();
    assert!(matches!(
        document.set_selection(TextRange {
            start: position(0, 3),
            end: position(0, 1),
        }),
        Err(EditorError::InvalidRange)
    ));
    assert!(matches!(
        document.insert_at(position(0, 4), "x"),
        Err(EditorError::InvalidPosition { .. })
    ));
}

#[test]
fn text_document_adapter_retains_path_and_encoding() {
    let temp = tempdir().unwrap();
    let path = temp.path().join("legacy.txt");
    let bytes = TextEncoding::Gbk.encode("中文").unwrap();
    fs::write(&path, &bytes).unwrap();
    let source = TextDocument {
        path: "legacy.txt".to_string(),
        text: "中文".to_string(),
        encoding: "gbk".to_string(),
        bytes: bytes.len() as u64,
    };
    let mut document = EditorDocument::from_document(&path, &source).unwrap();
    document.insert_at(position(0, 2), "字").unwrap();
    document.save().unwrap();
    assert_eq!(EditorDocument::open(&path).unwrap().text(), "中文字");
}

#[test]
fn utf16_ranges_handle_surrogate_pairs_and_reject_split_code_units() {
    let mut document = EditorDocument::from_bytes("a中🙂b\n第二行".as_bytes()).unwrap();
    assert_eq!(document.len_utf16(), 9);
    assert_eq!(document.slice_utf16(1..4).unwrap(), "中🙂");
    assert_eq!(document.position_at_utf16(3), None);
    assert_eq!(
        document.position_at_utf16(4),
        Some(position(0, 3)),
        "column counts Unicode scalar values, while the input offset is UTF-16"
    );
    assert!(matches!(
        document.replace_utf16(3..4, "x"),
        Err(EditorError::InvalidRange)
    ));
    document.replace_utf16(2..4, "✨").unwrap();
    assert_eq!(document.text(), "a中✨b\n第二行");
    document.set_selection_utf16(2..4).unwrap();
    assert_eq!(document.selected_text().unwrap(), "✨b");
    assert_eq!(document.selection_utf16().unwrap(), 2..4);
    document.replace_utf16(2..4, "行").unwrap();
    assert_eq!(document.text(), "a中行\n第二行");
    assert_eq!(document.position_at_utf16(8), None);
}
