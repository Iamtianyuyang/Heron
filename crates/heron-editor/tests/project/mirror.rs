use super::*;
use heron_editor::ComponentEdit;

fn edit(start: (usize, usize), end: (usize, usize), replacement: &str) -> ComponentEdit {
    ComponentEdit {
        start,
        end,
        replacement: replacement.to_owned(),
    }
}

#[test]
fn only_fresh_buffers_with_uniform_component_line_boundaries_can_enter() {
    for text in ["", "中文😀", "a\n\nb", "a\r\n\r\nb"] {
        let mut editor = EditorDocument::from_bytes(text.as_bytes()).unwrap();
        assert!(editor.enable_component_mirror());
    }
    for separator in [
        "\r", "\u{b}", "\u{c}", "\u{85}", "\u{2028}", "\u{2029}", "\r\n\n", "\n\r\n",
    ] {
        let text = format!("前{separator}后");
        let mut editor = EditorDocument::from_bytes(text.as_bytes()).unwrap();
        assert!(!editor.enable_component_mirror());
        assert!(editor
            .apply_component_edits([edit((0, 0), (0, 0), "x")])
            .is_err());
        assert_eq!(editor.text(), text);
    }
    let mut editor = EditorDocument::from_bytes(b"a").unwrap();
    editor.insert_at(position(0, 0), "x").unwrap();
    assert!(!editor.enable_component_mirror());
    editor.undo().unwrap();
    assert!(!editor.enable_component_mirror());
    assert!(editor.redo().unwrap());
}

#[test]
fn multiple_edits_resolve_sequentially_and_a_bad_later_edit_rolls_everything_back() {
    let mut editor = EditorDocument::from_bytes("中😀\n第二行".as_bytes()).unwrap();
    assert!(editor.enable_component_mirror());
    let original = editor.snapshot();
    for invalid in [
        edit((1, 1), (1, 1), "x"),
        edit((0, 0), (0, 0), "\u{2028}"),
        edit((0, 0), (0, 0), "\r\n"),
        edit((0, 1), (0, 0), "x"),
    ] {
        let first = edit((0, 3), (0, 3), "\n");
        assert!(editor.apply_component_edits([first, invalid]).is_err());
        assert_eq!(editor.revision(), 0);
        assert_eq!(editor.selection(), TextRange::default());
        assert!(!editor.dirty());
        assert_eq!(editor.snapshot(), original);
    }
    editor
        .apply_component_edits([edit((0, 3), (0, 3), "\n"), edit((1, 0), (1, 4), "替代")])
        .unwrap();
    assert_eq!(editor.text(), "中\n替代\n第二行");
    assert!(editor.dirty());
    assert!(!editor.undo().unwrap());
    assert!(!editor.redo().unwrap());
    editor
        .apply_component_edits([edit((0, 3), (1, 6), "😀")])
        .unwrap();
    assert_eq!(editor.snapshot(), original);
    assert!(!editor.dirty());
}

#[test]
fn saved_marker_follows_component_undo_and_redo_not_just_length_or_revision() {
    let (_temp, session) = setup();
    let path = session.root().join("test.py");
    let encoding = TextEncoding::Utf8 { bom: true };
    fs::write(&path, encoding.encode("甲\r\n乙").unwrap()).unwrap();
    let mut editor = EditorDocument::open_project(&session, "test.py").unwrap();
    assert!(editor.enable_component_mirror());
    let before = editor.file_hash().to_owned();
    let replace = |editor: &mut EditorDocument, text| {
        editor
            .apply_component_edits([edit((0, 0), (0, 3), text)])
            .unwrap();
    };
    replace(&mut editor, "丙");
    assert!(editor.dirty());
    replace(&mut editor, "甲");
    assert!(!editor.dirty());
    replace(&mut editor, "丙");
    let saved = editor.save().unwrap();
    assert_ne!(saved, before);
    assert_eq!(
        fs::read(&path).unwrap(),
        encoding.encode("丙\r\n乙").unwrap()
    );
    replace(&mut editor, "甲");
    assert!(editor.dirty());
    replace(&mut editor, "丙");
    assert!(!editor.dirty());
    replace(&mut editor, "丁");
    fs::write(&path, "冲突").unwrap();
    assert!(matches!(
        editor.save(),
        Err(EditorError::FileChanged { .. })
    ));
    assert_eq!(editor.file_hash(), saved);
    assert!(editor.dirty());
    assert_eq!(editor.text(), "丁\r\n乙");
    replace(&mut editor, "丙");
    assert!(!editor.dirty());
    editor.reload().unwrap();
    assert_eq!(editor.text(), "冲突");
    assert!(editor
        .apply_component_edits([edit((0, 0), (0, 0), "x")])
        .is_err());
    assert!(editor.enable_component_mirror());
}

#[test]
fn deleting_the_last_line_break_and_saving_does_not_forget_the_original_style() {
    let (_temp, session) = setup();
    let path = session.root().join("test.py");
    let original = TextEncoding::Utf16Le.encode("😀\r\n").unwrap();
    fs::write(&path, &original).unwrap();
    let mut editor = EditorDocument::open_project(&session, "test.py").unwrap();
    assert!(editor.enable_component_mirror());
    editor
        .apply_component_edits([edit((0, 0), (1, 0), "")])
        .unwrap();
    editor.save().unwrap();
    assert!(!editor.contains_crlf());
    editor
        .apply_component_edits([edit((0, 0), (0, 0), "😀\n")])
        .unwrap();
    assert_eq!(editor.text(), "😀\r\n");
    assert!(editor.dirty());
    editor.save().unwrap();
    assert_eq!(fs::read(&path).unwrap(), original);
}
