use super::*;

#[test]
fn component_byte_positions_are_scalar_aligned_and_exclude_physical_line_endings() {
    let mut editor = EditorDocument::from_bytes("甲😀\r\n中文\n".as_bytes()).unwrap();
    let range = editor.range_from_utf8((0, 3), (1, 3)).unwrap();
    editor.set_selection(range).unwrap();
    assert_eq!(editor.selection_utf16().unwrap(), 1..6);
    assert_eq!(editor.selected_text().unwrap(), "😀\r\n中");
    assert_eq!(
        editor.range_from_utf8((0, 7), (2, 0)).unwrap().start.column,
        2
    );
    for invalid in [(0, 1), (0, 5), (0, 8), (0, 9), (1, 7), (2, 1), (3, 0)] {
        assert!(editor.range_from_utf8((0, 0), invalid).is_err());
    }
    assert!(editor.range_from_utf8((1, 0), (0, 0)).is_err());
    assert_eq!(editor.revision(), 0);
    assert!(!editor.dirty());
}

#[test]
fn full_ime_snapshot_trims_to_one_edit_and_restores_mixed_endings_on_undo() {
    let original = "头😀\r\n左\n右\r\n末尾\n";
    let mut editor = EditorDocument::from_bytes(original.as_bytes()).unwrap();
    let before = editor.snapshot();
    let whole = editor.range_from_utf8((0, 0), (4, 0)).unwrap();
    assert_eq!(editor.lf_text(), "头😀\n左\n右\n末尾\n");
    editor.replace_lf(whole, "头😀\n左你\n右\n末尾\n").unwrap();
    assert_eq!(editor.replaced_lines_since(0), Some(1..2));
    assert_eq!(editor.text(), "头😀\r\n左你\n右\r\n末尾\n");
    assert_eq!(before.to_string(), original);
    assert!(editor.undo().unwrap());
    assert!(!editor.undo().unwrap());
    assert_eq!(editor.text(), original);
    assert!(!editor.dirty());
    editor.replace_lf(whole, &editor.lf_text()).unwrap();
    assert!(editor.redo().unwrap());
    assert_eq!(editor.text(), "头😀\r\n左你\n右\r\n末尾\n");
}

#[test]
fn replacement_breaks_follow_local_style_and_preserve_unrelated_endings() {
    let mut editor = EditorDocument::from_bytes(b"one\r\ntwo\nthree\r\n").unwrap();
    let range = editor.range_from_utf8((0, 0), (2, 5)).unwrap();
    editor.replace_lf(range, "a\nb\nc").unwrap();
    assert_eq!(editor.text(), "a\r\nb\nc\r\n");
    let range = editor.range_from_utf8((1, 1), (1, 1)).unwrap();
    editor.replace_lf(range, "\r\n新").unwrap();
    let range = editor.range_from_utf8((0, 1), (0, 1)).unwrap();
    editor.replace_lf(range, "\n插入").unwrap();
    assert_eq!(editor.text(), "a\r\n插入\r\nb\n新\nc\r\n");
    let range = editor.range_from_utf8((0, 1), (1, 0)).unwrap();
    editor.replace_lf(range, "").unwrap();
    assert_eq!(editor.text(), "a插入\r\nb\n新\nc\r\n");
}
