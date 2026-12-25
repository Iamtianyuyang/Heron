use super::*;
use heron_app::{open_project, ProjectSession};
use sha2::{Digest, Sha256};

mod mirror;

fn setup() -> (tempfile::TempDir, ProjectSession) {
    let temp = tempdir().unwrap();
    let root = temp.path().join("project");
    fs::create_dir_all(root.join("代码")).unwrap();
    let session = open_project(&root, &temp.path().join("data")).unwrap();
    (temp, session)
}

#[test]
fn scoped_editor_uses_original_bytes_and_refreshes_metadata_only_after_success() {
    let (_temp, session) = setup();
    let path = session.root().join("代码/模型100%.py");
    for encoding in [
        TextEncoding::Utf8 { bom: true },
        TextEncoding::Utf8 { bom: false },
        TextEncoding::Utf16Le,
        TextEncoding::Utf16Be,
        TextEncoding::Gbk,
    ] {
        let bytes = encoding.encode("中文\r\n下行\n").unwrap();
        fs::write(&path, &bytes).unwrap();
        let mut editor = EditorDocument::open_project(&session, "代码/模型100%25.py").unwrap();
        assert_eq!(editor.path(), Some(path.as_path()));
        assert_eq!(editor.encoding(), encoding);
        assert_eq!(editor.byte_len(), bytes.len() as u64);
        assert_eq!(
            editor.file_hash(),
            format!("sha256:{:x}", Sha256::digest(&bytes))
        );
        assert_eq!(editor.text(), "中文\r\n下行\n");
        assert!(editor.contains_crlf());
        editor.insert_at(position(1, 0), "新").unwrap();
        assert_eq!(editor.byte_len(), bytes.len() as u64);
        editor.save().unwrap();
        let saved = encoding.encode("中文\r\n新下行\n").unwrap();
        assert_eq!(fs::read(&path).unwrap(), saved);
        assert_eq!(
            editor.file_hash(),
            format!("sha256:{:x}", Sha256::digest(&saved))
        );
        assert_eq!(editor.byte_len(), saved.len() as u64);
        assert!(!editor.dirty());
        editor.undo().unwrap();
        fs::write(&path, "外部😀").unwrap();
        assert!(matches!(
            editor.save(),
            Err(EditorError::FileChanged { .. })
        ));
        assert!(editor.dirty());
        assert_eq!(editor.byte_len(), saved.len() as u64);
        editor.reload().unwrap();
        assert_eq!(editor.text(), "外部😀");
        assert_eq!(editor.byte_len(), "外部😀".len() as u64);
        assert!(!editor.contains_crlf());
        assert!(!editor.undo().unwrap());
    }
}

#[test]
fn scoped_editor_rejects_hidden_paths_and_unchanged_files_in_a_closed_session() {
    let (_temp, mut session) = setup();
    let path = session.root().join("代码/file.py");
    fs::write(&path, "original").unwrap();
    for invalid in [
        "",
        "代码",
        "../project/代码/file.py",
        ".heron.lock",
        "%2e%2e/file.py",
    ] {
        assert!(EditorDocument::open_project(&session, invalid).is_err());
    }
    let mut editor = EditorDocument::open_project(&session, "代码/file.py").unwrap();
    editor.insert_at(position(0, 0), "x").unwrap();
    session.close().unwrap();
    assert!(editor.save().is_err());
    assert!(editor.reload().is_err());
    assert!(editor.dirty());
    assert_eq!(fs::read_to_string(path).unwrap(), "original");
}

#[cfg(any(windows, unix))]
#[test]
fn scoped_editor_rechecks_hard_links_before_overwriting_or_reloading() {
    let (temp, session) = setup();
    let path = session.root().join("代码/file.py");
    fs::write(&path, "original").unwrap();
    let mut editor = EditorDocument::open_project(&session, "代码/file.py").unwrap();
    editor.insert_at(position(0, 0), "x").unwrap();
    fs::hard_link(&path, temp.path().join("other.py")).unwrap();
    assert!(EditorDocument::open_project(&session, "代码/file.py").is_err());
    assert!(editor.save().is_err());
    assert!(editor.reload().is_err());
    assert_eq!(fs::read_to_string(path).unwrap(), "original");
}

#[cfg(any(windows, unix))]
#[test]
fn same_content_under_a_replaced_parent_does_not_authorize_access() {
    let (temp, session) = setup();
    let source = session.root().join("src");
    let outside = temp.path().join("outside");
    fs::create_dir(&source).unwrap();
    fs::write(source.join("file.py"), "original").unwrap();
    let mut editor = EditorDocument::open_project(&session, "src/file.py").unwrap();
    editor.insert_at(position(0, 0), "x").unwrap();
    fs::rename(&source, &outside).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, &source).unwrap();
    #[cfg(windows)]
    {
        let result = std::process::Command::new("cmd")
            .current_dir(session.root())
            .args(["/D", "/C", "mklink", "/J", "src", r"..\outside"])
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
    }
    assert!(EditorDocument::open_project(&session, "src/file.py").is_err());
    assert!(editor.save().is_err());
    assert!(editor.reload().is_err());
    assert!(editor.dirty());
    assert_eq!(editor.text(), "xoriginal");
    assert_eq!(
        fs::read_to_string(outside.join("file.py")).unwrap(),
        "original"
    );
}

#[test]
fn single_read_keeps_the_project_binary_gate_beyond_the_initial_sample() {
    let mut bytes = vec![b'a'; 8 * 1024];
    bytes.push(0);
    for prefix in [b"".as_slice(), &[0xEF, 0xBB, 0xBF]] {
        assert!(matches!(
            EditorDocument::from_bytes(&[prefix, &bytes].concat()),
            Err(EditorError::Binary)
        ));
    }
}

#[test]
fn replacing_with_identical_text_keeps_the_saved_marker_and_redo() {
    let mut document = EditorDocument::from_bytes("中文\r\n".as_bytes()).unwrap();
    document.insert_at(position(0, 0), "abc").unwrap();
    assert!(document.undo().unwrap());
    document
        .replace(
            TextRange {
                start: position(0, 0),
                end: position(0, 2),
            },
            "中文",
        )
        .unwrap();
    assert!(!document.dirty());
    assert!(document.redo().unwrap());
    assert_eq!(document.text(), "abc中文\r\n");
}
