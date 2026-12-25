use std::fs;
use std::path::{Path, PathBuf};

use heron_app::{
    clean_markdown, draft_path, open_project, validate_draft_title, AppError, WritingContext,
    DRAFT_CONFLICT_MESSAGE, DRAFT_EXISTS_MESSAGE, INVALID_DRAFT_TITLE_MESSAGE, MAX_DRAFTS,
    MAX_DRAFT_TITLE_BYTES, MAX_WRITING_BYTES, WRITING_DIR, WRITING_TOO_LARGE_MESSAGE,
};
use tempfile::tempdir;

const BLOCK_A: &str = "123e4567-e89b-12d3-a456-426614174000";
const BLOCK_B: &str = "123e4567-e89b-12d3-a456-426614174001";
const BLOCK_C: &str = "123e4567-e89b-12d3-a456-426614174002";
const BLOCK_D: &str = "123e4567-e89b-12d3-a456-426614174003";
const BLOCK_EXAMPLE: &str = "123e4567-e89b-12d3-a456-426614174004";

fn repeated(character: char, count: usize) -> String {
    character.to_string().repeat(count)
}

fn project() -> (tempfile::TempDir, PathBuf, WritingContext) {
    let temp = tempdir().unwrap();
    let root = temp.path().join("project");
    fs::create_dir_all(root.join(WRITING_DIR)).unwrap();
    let context = WritingContext::new(&root, 7).unwrap();
    (temp, root, context)
}

fn validation_message(error: AppError) -> String {
    match error {
        AppError::Validation(message) => message,
        other => panic!("expected validation error, got {other:?}"),
    }
}

fn no_temp_files(directory: &Path) -> bool {
    fs::read_dir(directory).unwrap().all(|entry| {
        !entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".heron-writing-")
    })
}

#[test]
fn title_and_path_validation_match_legacy_boundaries() {
    assert_eq!(validate_draft_title("  论文  ").unwrap(), "论文");
    assert_eq!(validate_draft_title("Note.MD").unwrap(), "Note");
    assert_eq!(
        validate_draft_title("  research.md \n").unwrap(),
        "research"
    );
    assert_eq!(
        validate_draft_title("  chapter.md.md \n").unwrap(),
        "chapter.md"
    );
    assert_eq!(
        draft_path("  chapter.md.md \n").unwrap(),
        "theory/chapter.md.md"
    );
    assert_eq!(draft_path("My Draft").unwrap(), "theory/My Draft.md");
    assert_eq!(
        validate_draft_title(" \u{feff}BOM 标题\u{feff} ").unwrap(),
        "BOM 标题"
    );

    let max_title = repeated('a', MAX_DRAFT_TITLE_BYTES);
    assert_eq!(
        validate_draft_title(&format!(" {max_title}.md ")).unwrap(),
        max_title
    );
    assert_eq!(
        draft_path(&format!(" {max_title}.md ")).unwrap(),
        format!("theory/{max_title}.md")
    );
    let multibyte_max = format!("{}ab", "汉".repeat(42));
    assert_eq!(multibyte_max.len(), 128);
    assert_eq!(validate_draft_title(&multibyte_max).unwrap(), multibyte_max);

    let mut invalid_titles: Vec<String> = vec![
        String::new(),
        "   ".to_string(),
        ".".to_string(),
        ".md".to_string(),
        " ..md ".to_string(),
        "draft.".to_string(),
        ".hidden".to_string(),
        "a/b".to_string(),
        "a\\b".to_string(),
        "chapter..md".to_string(),
        "汉".repeat(43),
        repeated('a', MAX_DRAFT_TITLE_BYTES + 1),
        format!("{}.md", repeated('a', MAX_DRAFT_TITLE_BYTES + 1)),
    ];
    for character in [
        '\\', '/', ':', '*', '?', '"', '<', '>', '|', '\0', '\n', '\r', '\t', '\u{001f}',
    ] {
        invalid_titles.push(format!("bad{character}name"));
    }
    for title in invalid_titles {
        let error = validate_draft_title(&title).unwrap_err();
        assert_eq!(
            validation_message(error),
            INVALID_DRAFT_TITLE_MESSAGE,
            "title {title:?}"
        );
    }
}

#[test]
fn create_draft_is_exclusive_and_creates_theory_on_demand() {
    let (_temp, root, context) = project();
    let refs = repeated('b', 64);
    let content = format!(
        "<!-- heron:refs {refs} -->\n<!-- heron:block {BLOCK_A} -->\n# 标题\r\n\r\n第一段\n"
    );
    let created = context.create_draft(7, "  初稿.MD  ", &content).unwrap();
    assert_eq!(created.path, "theory/初稿.md");
    assert_eq!(created.title, "初稿");
    assert_eq!(created.text, content);
    assert_eq!(created.bytes, content.as_bytes());
    assert!(!created.has_bom);
    assert_eq!(created.sha256, heron_store::sha256_hex(content.as_bytes()));
    assert_eq!(
        fs::read(root.join("theory/初稿.md")).unwrap(),
        content.as_bytes()
    );

    let error = context
        .create_draft(7, "初稿.Md", "replacement")
        .unwrap_err();
    assert_eq!(validation_message(error), DRAFT_EXISTS_MESSAGE);
    assert_eq!(
        fs::read(root.join("theory/初稿.md")).unwrap(),
        content.as_bytes()
    );

    fs::create_dir(root.join("theory/目录.md")).unwrap();
    let error = context.create_draft(7, "目录", "replacement").unwrap_err();
    assert_eq!(validation_message(error), DRAFT_EXISTS_MESSAGE);
    assert!(root.join("theory/目录.md").is_dir());
    assert!(no_temp_files(&root.join("theory")));

    let temp = tempdir().unwrap();
    let empty_root = temp.path().join("empty-project");
    fs::create_dir(&empty_root).unwrap();
    let empty_context = WritingContext::new(&empty_root, 9).unwrap();
    assert!(empty_context.list_drafts(9).unwrap().entries.is_empty());
    let first = empty_context.create_draft(9, "自动目录", "body\n").unwrap();
    assert_eq!(first.path, "theory/自动目录.md");
    assert!(empty_root.join("theory/自动目录.md").is_file());
}

#[test]
fn lists_direct_markdown_drafts_and_preserves_raw_bytes() {
    let (_temp, root, context) = project();
    fs::write(root.join("theory/b.md"), "b\n").unwrap();
    let refs = repeated('c', 64);
    let body = format!("<!-- heron:refs {refs} -->\r\n<!-- heron:block {BLOCK_A} -->\r\n正文\r\n");
    let mut raw = Vec::from([0xEF, 0xBB, 0xBF]);
    raw.extend_from_slice(body.as_bytes());
    fs::write(root.join("theory/A.MD"), &raw).unwrap();
    fs::write(root.join("theory/笔记.md"), "笔记\n").unwrap();
    fs::write(root.join("theory/.hidden.md"), "hidden\n").unwrap();
    fs::write(root.join("theory/ignore.pdf"), b"%PDF-1.4\n").unwrap();
    fs::write(root.join("theory/links.yaml"), "schema: 4\n").unwrap();
    fs::write(
        root.join(format!("theory/b.md.{}.refs.json", &refs[..20])),
        "{}\n",
    )
    .unwrap();
    fs::create_dir_all(root.join("theory/nested")).unwrap();
    fs::write(root.join("theory/nested/deep.md"), "nested\n").unwrap();

    let listing = context.list_drafts(7).unwrap();
    assert!(!listing.truncated);
    assert_eq!(
        listing
            .entries
            .iter()
            .map(|entry| entry.path.as_str())
            .collect::<Vec<_>>(),
        vec!["theory/A.MD", "theory/b.md", "theory/笔记.md"]
    );
    assert_eq!(listing.entries[0].title, "A");
    assert_eq!(listing.entries[0].bytes, raw.len() as u64);

    let document = context.read_draft(7, "theory/A.MD").unwrap();
    assert_eq!(document.path, "theory/A.MD");
    assert_eq!(document.title, "A");
    assert!(document.has_bom);
    assert_eq!(document.text, body);
    assert_eq!(document.bytes, raw);
    assert_eq!(document.sha256, heron_store::sha256_hex(&raw));
    assert_eq!(document.encode_text(&document.text), raw);

    assert!(matches!(
        context.read_draft(7, "theory/nested/deep.md"),
        Err(AppError::Validation(_))
    ));
    assert!(matches!(
        context.read_draft(7, "theory/missing.md"),
        Err(AppError::Io(_))
    ));
}

#[test]
fn save_checks_expected_hash_and_preserves_bom_crlf_and_markers() {
    let (_temp, root, context) = project();
    let path = "theory/note.md";
    let refs = repeated('d', 64);
    let original_text =
        format!("<!-- heron:refs {refs} -->\r\n<!-- heron:block {BLOCK_A} -->\r\n原始正文\r\n");
    let mut raw = Vec::from([0xEF, 0xBB, 0xBF]);
    raw.extend_from_slice(original_text.as_bytes());
    fs::write(root.join(path), &raw).unwrap();
    let document = context.read_draft(7, path).unwrap();
    assert!(document.has_bom);
    assert_eq!(document.bytes, raw);

    let next_text =
        format!("<!-- heron:refs {refs} -->\r\n<!-- heron:block {BLOCK_A} -->\r\n修改后的正文\r\n");
    let saved = context
        .save_draft(7, path, &document.sha256, &next_text)
        .unwrap();
    let mut expected = Vec::from([0xEF, 0xBB, 0xBF]);
    expected.extend_from_slice(next_text.as_bytes());
    assert!(saved.has_bom);
    assert_eq!(saved.text, next_text);
    assert_eq!(saved.bytes, expected);
    assert_eq!(saved.sha256, heron_store::sha256_hex(&expected));
    assert_eq!(fs::read(root.join(path)).unwrap(), expected);

    let unchanged = context
        .save_draft(7, path, &saved.sha256, &saved.text)
        .unwrap();
    assert_eq!(unchanged, saved);
    let exact = context
        .save_draft_bytes(7, path, &saved.sha256, &saved.bytes)
        .unwrap();
    assert_eq!(exact, saved);

    let without_bom = next_text.as_bytes().to_vec();
    let raw_saved = context
        .save_draft_bytes(7, path, &saved.sha256, &without_bom)
        .unwrap();
    assert!(!raw_saved.has_bom);
    assert_eq!(raw_saved.bytes, without_bom);
    assert_eq!(raw_saved.sha256, heron_store::sha256_hex(&without_bom));
    assert_eq!(fs::read(root.join(path)).unwrap(), without_bom);

    let conflict = context
        .save_draft(7, path, &saved.sha256, "should not write")
        .unwrap_err();
    assert_eq!(validation_message(conflict), DRAFT_CONFLICT_MESSAGE);
    assert_eq!(fs::read(root.join(path)).unwrap(), without_bom);

    fs::write(root.join(path), b"external edit\r\n").unwrap();
    let conflict = context
        .save_draft(7, path, &raw_saved.sha256, "should not write")
        .unwrap_err();
    assert_eq!(validation_message(conflict), DRAFT_CONFLICT_MESSAGE);
    assert_eq!(fs::read(root.join(path)).unwrap(), b"external edit\r\n");
    assert!(no_temp_files(&root.join("theory")));
}

#[test]
fn export_plain_markdown_keeps_fenced_markers_and_source_untouched() {
    let (_temp, root, context) = project();
    let refs_hash = repeated('a', 64);
    let other_hash = repeated('b', 64);
    let source = format!(
        "<!-- heron:refs {refs_hash} -->\n\
<!-- heron:block {BLOCK_A} -->\n\
# 标题\n\
\n\
正文第一段\n\
\n\
<!-- heron:block {BLOCK_B} -->\n\
```md\n\
<!-- heron:refs {other_hash} -->\n\
<!-- heron:block {BLOCK_EXAMPLE} -->\n\
```\n\
\n\
~~~~\n\
<!-- heron:block {BLOCK_C} -->\n\
~~~~\n\
```\n\
<!-- heron:block {BLOCK_D} -->\n"
    );
    let expected = format!(
        "# 标题\n\
\n\
正文第一段\n\
\n\
```md\n\
<!-- heron:refs {other_hash} -->\n\
<!-- heron:block {BLOCK_EXAMPLE} -->\n\
```\n\
\n\
~~~~\n\
<!-- heron:block {BLOCK_C} -->\n\
~~~~\n\
```\n\
<!-- heron:block {BLOCK_D} -->\n"
    );
    assert_eq!(clean_markdown(&source), expected);
    assert_eq!(
        clean_markdown(&format!("<!-- heron:block {BLOCK_A} -->\r\n第一行\r\n")),
        "第一行\r\n"
    );
    assert_eq!(
        clean_markdown("<!-- heron:block not-a-uuid -->\nvisible\n"),
        "<!-- heron:block not-a-uuid -->\nvisible\n"
    );
    assert_eq!(
        clean_markdown(&format!(
            "<!-- heron:refs {refs_hash} -->\r\n<!-- heron:block {BLOCK_A} -->\r\nline\r\n"
        )),
        "line\r\n"
    );

    fs::write(root.join("theory/note.md"), source.as_bytes()).unwrap();
    let sidecar_relative = format!("theory/note.md.{}.refs.json", &refs_hash[..20]);
    let sidecar = b"{\"version\":1,\"blocks\":[]}\n";
    fs::write(root.join(&sidecar_relative), sidecar).unwrap();

    let exported = context
        .export_draft(7, "theory/note.md", "note-clean")
        .unwrap();
    assert_eq!(exported.path, "theory/note-clean.md");
    assert_eq!(exported.title, "note-clean");
    assert_eq!(exported.text, expected);
    assert_eq!(exported.bytes, expected.as_bytes());
    assert!(!exported.has_bom);
    assert_eq!(
        exported.sha256,
        heron_store::sha256_hex(expected.as_bytes())
    );
    assert_eq!(
        fs::read(root.join("theory/note-clean.md")).unwrap(),
        expected.as_bytes()
    );
    assert_eq!(
        fs::read(root.join("theory/note.md")).unwrap(),
        source.as_bytes()
    );
    assert_eq!(fs::read(root.join(&sidecar_relative)).unwrap(), sidecar);
    assert!(!root
        .join(format!(
            "theory/note-clean.md.{}.refs.json",
            &exported.sha256[..20]
        ))
        .exists());
    assert!(no_temp_files(&root.join("theory")));

    let collision = context
        .export_draft(7, "theory/note.md", "note-clean")
        .unwrap_err();
    assert_eq!(validation_message(collision), DRAFT_EXISTS_MESSAGE);
    assert_eq!(
        fs::read(root.join("theory/note-clean.md")).unwrap(),
        expected.as_bytes()
    );
    assert_eq!(
        fs::read(root.join("theory/note.md")).unwrap(),
        source.as_bytes()
    );
    assert_eq!(fs::read(root.join(&sidecar_relative)).unwrap(), sidecar);
}

#[test]
fn rejects_unsafe_paths_invalid_utf8_and_oversized_files() {
    let (_temp, root, context) = project();
    fs::write(root.join("outside.md"), "outside").unwrap();
    let valid_hash = repeated('e', 64);
    let unsafe_paths = [
        "",
        "theory",
        "/theory/note.md",
        "theory/",
        "theory/.hidden.md",
        "theory/../escape.md",
        "../outside.md",
        "theory/..\\escape.md",
        "theory\\note.md",
        "theory/nested/note.md",
        "theory/note.txt",
        "theory/note.md/",
        "theory/.md",
        "theory/draft..md",
        "theory/bad:name.md",
        "theory/bad?name.md",
        "papers/note.md",
    ];
    for path in unsafe_paths {
        let read_error = context.read_draft(7, path).unwrap_err();
        assert!(
            matches!(read_error, AppError::Validation(_)),
            "read {path:?}: {read_error:?}"
        );
        let save_error = context.save_draft(7, path, &valid_hash, "x").unwrap_err();
        assert!(
            matches!(save_error, AppError::Validation(_)),
            "save {path:?}: {save_error:?}"
        );
    }
    assert_eq!(fs::read(root.join("outside.md")).unwrap(), b"outside");

    let invalid = [0xFF, 0xFE, 0x00];
    fs::write(root.join("theory/invalid.md"), invalid).unwrap();
    let error = context.read_draft(7, "theory/invalid.md").unwrap_err();
    assert!(validation_message(error).contains("UTF-8"));
    let invalid_hash = heron_store::sha256_hex(&invalid);
    let error = context
        .save_draft_bytes(7, "theory/invalid.md", &invalid_hash, b"replacement")
        .unwrap_err();
    assert!(validation_message(error).contains("UTF-8"));
    assert_eq!(fs::read(root.join("theory/invalid.md")).unwrap(), invalid);

    let oversized = vec![b'a'; MAX_WRITING_BYTES + 1];
    fs::write(root.join("theory/large.md"), &oversized).unwrap();
    let error = context.read_draft(7, "theory/large.md").unwrap_err();
    assert_eq!(validation_message(error), WRITING_TOO_LARGE_MESSAGE);
    let error = context
        .save_draft(
            7,
            "theory/large.md",
            &heron_store::sha256_hex(&oversized),
            "x",
        )
        .unwrap_err();
    assert_eq!(validation_message(error), WRITING_TOO_LARGE_MESSAGE);
    assert_eq!(fs::read(root.join("theory/large.md")).unwrap(), oversized);

    let error = context
        .create_draft(7, "over", &repeated('x', MAX_WRITING_BYTES + 1))
        .unwrap_err();
    assert_eq!(validation_message(error), WRITING_TOO_LARGE_MESSAGE);
    assert!(!root.join("theory/over.md").exists());

    let error = context
        .save_draft(7, "theory/missing.md", &valid_hash, "x")
        .unwrap_err();
    assert!(matches!(error, AppError::Io(_)));
    assert!(!root.join("theory/missing.md").exists());

    fs::write(root.join("theory/edit.md"), "small\n").unwrap();
    let document = context.read_draft(7, "theory/edit.md").unwrap();
    let error = context
        .save_draft(
            7,
            "theory/edit.md",
            &document.sha256,
            &repeated('z', MAX_WRITING_BYTES + 1),
        )
        .unwrap_err();
    assert_eq!(validation_message(error), WRITING_TOO_LARGE_MESSAGE);
    assert_eq!(fs::read(root.join("theory/edit.md")).unwrap(), b"small\n");

    fs::create_dir(root.join("theory/directory.md")).unwrap();
    let error = context.read_draft(7, "theory/directory.md").unwrap_err();
    assert!(matches!(error, AppError::Validation(_)));

    let exact = context
        .create_draft(7, "cap", &repeated('a', MAX_WRITING_BYTES))
        .unwrap();
    assert_eq!(exact.bytes.len(), MAX_WRITING_BYTES);
    assert_eq!(
        context.read_draft(7, "theory/cap.md").unwrap().bytes.len(),
        MAX_WRITING_BYTES
    );
}

#[cfg(unix)]
fn link_file(target: &Path, link: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

#[cfg(windows)]
fn link_file(target: &Path, link: &Path) -> std::io::Result<()> {
    std::os::windows::fs::symlink_file(target, link)
}

#[cfg(not(any(unix, windows)))]
fn link_file(_target: &Path, _link: &Path) -> std::io::Result<()> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "symlinks are unsupported",
    ))
}

#[cfg(unix)]
fn link_dir(target: &Path, link: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

#[cfg(windows)]
fn link_dir(target: &Path, link: &Path) -> std::io::Result<()> {
    match std::os::windows::fs::symlink_dir(target, link) {
        Ok(()) => Ok(()),
        Err(error) if symlink_requires_privilege(&error) => {
            let output = std::process::Command::new("cmd")
                .args(["/C", "mklink", "/J"])
                .arg(link)
                .arg(target)
                .output()?;
            if output.status.success() {
                Ok(())
            } else {
                Err(error)
            }
        }
        Err(error) => Err(error),
    }
}

#[cfg(not(any(unix, windows)))]
fn link_dir(_target: &Path, _link: &Path) -> std::io::Result<()> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "symlinks are unsupported",
    ))
}

fn symlink_requires_privilege(error: &std::io::Error) -> bool {
    cfg!(windows)
        && (error.kind() == std::io::ErrorKind::PermissionDenied
            || error.raw_os_error() == Some(1314))
}

#[test]
fn rejects_symlinked_drafts_and_theory_directory() {
    let (_temp, root, context) = project();
    let outside = tempdir().unwrap();
    let outside_file = outside.path().join("secret.md");
    fs::write(&outside_file, "outside secret\n").unwrap();
    match link_file(&outside_file, &root.join("theory/link.md")) {
        Ok(()) => {
            assert!(matches!(
                context.read_draft(7, "theory/link.md"),
                Err(AppError::Validation(_))
            ));
            assert!(matches!(
                context.save_draft(7, "theory/link.md", &repeated('f', 64), "overwrite"),
                Err(AppError::Validation(_))
            ));
            assert!(matches!(
                context.save_draft_bytes(7, "theory/link.md", &repeated('f', 64), b"overwrite"),
                Err(AppError::Validation(_))
            ));
            assert_eq!(fs::read(&outside_file).unwrap(), b"outside secret\n");
            let error = context.create_draft(7, "link", "new").unwrap_err();
            assert_eq!(validation_message(error), DRAFT_EXISTS_MESSAGE);
            assert_eq!(fs::read(&outside_file).unwrap(), b"outside secret\n");
            assert!(context.list_drafts(7).unwrap().entries.is_empty());
        }
        Err(error) if symlink_requires_privilege(&error) => {
            eprintln!("skipping file symlink fixture: {error}");
        }
        Err(error) => panic!("failed to create file symlink: {error}"),
    }

    let temp = tempdir().unwrap();
    let project = temp.path().join("project");
    fs::create_dir(&project).unwrap();
    let outside_theory = temp.path().join("outside-theory");
    fs::create_dir(&outside_theory).unwrap();
    fs::write(outside_theory.join("escape.md"), "outside\n").unwrap();
    match link_dir(&outside_theory, &project.join("theory")) {
        Ok(()) => {
            let context = WritingContext::new(&project, 9).unwrap();
            assert!(matches!(
                context.list_drafts(9),
                Err(AppError::Validation(_))
            ));
            assert!(matches!(
                context.read_draft(9, "theory/escape.md"),
                Err(AppError::Validation(_))
            ));
            assert!(matches!(
                context.save_draft(9, "theory/escape.md", &repeated('f', 64), "overwrite"),
                Err(AppError::Validation(_))
            ));
            assert!(matches!(
                context.create_draft(9, "new", "x"),
                Err(AppError::Validation(_))
            ));
            assert_eq!(
                fs::read(outside_theory.join("escape.md")).unwrap(),
                b"outside\n"
            );
            assert!(!outside_theory.join("new.md").exists());
        }
        Err(error) if symlink_requires_privilege(&error) => {
            eprintln!("skipping directory symlink fixture: {error}");
        }
        Err(error) => panic!("failed to create directory symlink: {error}"),
    }
}

#[test]
fn stale_writing_context_is_rejected_by_generation() {
    let temp = tempdir().unwrap();
    let root = temp.path().join("project");
    let data = temp.path().join("data");
    fs::create_dir_all(root.join(WRITING_DIR)).unwrap();
    fs::create_dir_all(&data).unwrap();

    let mut first_session = open_project(&root, &data).unwrap();
    let first_generation = first_session.generation();
    let stale = WritingContext::from_session(&first_session).unwrap();
    assert_eq!(stale.root(), fs::canonicalize(&root).unwrap());
    assert_eq!(stale.generation(), first_generation);
    let created = stale
        .create_draft(first_generation, "first", "# one\n")
        .unwrap();
    first_session.close().unwrap();

    let mut second_session = open_project(&root, &data).unwrap();
    let second_generation = second_session.generation();
    assert!(second_generation > first_generation);
    let current = WritingContext::from_session(&second_session).unwrap();
    assert!(matches!(
        stale.accept_generation(second_generation),
        Err(AppError::StaleGeneration { expected, current })
            if expected == first_generation && current == second_generation
    ));
    let stale_errors = [
        stale.list_drafts(second_generation).unwrap_err(),
        stale
            .read_draft(second_generation, &created.path)
            .unwrap_err(),
        stale
            .save_draft(second_generation, &created.path, &created.sha256, "changed")
            .unwrap_err(),
        stale
            .save_draft_bytes(
                second_generation,
                &created.path,
                &created.sha256,
                b"changed",
            )
            .unwrap_err(),
        stale
            .create_draft(second_generation, "stale", "changed")
            .unwrap_err(),
        stale
            .export_draft(second_generation, &created.path, "stale-export")
            .unwrap_err(),
    ];
    for error in stale_errors {
        assert!(
            matches!(
                error,
                AppError::StaleGeneration { expected, current }
                    if expected == first_generation && current == second_generation
            ),
            "{error:?}"
        );
    }
    assert!(!root.join("theory/stale.md").exists());
    assert!(!root.join("theory/stale-export.md").exists());
    assert_eq!(fs::read(root.join("theory/first.md")).unwrap(), b"# one\n");

    let listing = current.list_drafts(second_generation).unwrap();
    assert_eq!(listing.entries.len(), 1);
    assert_eq!(listing.entries[0].path, "theory/first.md");
    let changed = current
        .save_draft(second_generation, &created.path, &created.sha256, "# two\n")
        .unwrap();
    assert_eq!(changed.text, "# two\n");
    second_session.close().unwrap();
}

#[test]
fn listing_reports_the_entry_cap_without_reading_contents() {
    let (_temp, root, context) = project();
    for index in 0..=MAX_DRAFTS {
        fs::write(root.join(format!("theory/draft-{index:05}.md")), "").unwrap();
    }
    let listing = context.list_drafts(7).unwrap();
    assert!(listing.truncated);
    assert_eq!(listing.entries.len(), MAX_DRAFTS);
}
