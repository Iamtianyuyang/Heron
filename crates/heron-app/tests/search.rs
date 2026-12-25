use std::fs;
use std::path::{Path, PathBuf};

use encoding_rs::GBK;
use heron_app::{search_project, search_project_paths, AppError, MAX_TEXT_BYTES};
use tempfile::{tempdir, TempDir};

struct Project {
    _temp: TempDir,
    root: PathBuf,
}

fn project() -> Project {
    let temp = tempdir().unwrap();
    let root = temp.path().join("project");
    for directory in ["src", "theory", ".heron", ".git", "node_modules"] {
        fs::create_dir_all(root.join(directory)).unwrap();
    }
    Project { _temp: temp, root }
}

fn write_utf16le(path: &Path, text: &str) {
    let mut bytes = vec![0xFF, 0xFE];
    for unit in text.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    fs::write(path, bytes).unwrap();
}

#[test]
fn content_search_decodes_text_and_skips_non_project_content() {
    let project = project();
    fs::write(project.root.join("src/中文.md"), "标题\n注意力机制\n").unwrap();
    let (gbk, _, had_errors) = GBK.encode("旧版编码\n");
    assert!(!had_errors);
    fs::write(project.root.join("src/legacy.txt"), gbk.as_ref()).unwrap();
    write_utf16le(&project.root.join("src/utf16.txt"), "前缀\n雪花样本\n");
    fs::write(project.root.join(".env"), "TOKEN=ordinaryhidden\n").unwrap();
    fs::write(
        project.root.join("Makefile"),
        "all:\n\t@echo makefileattention\n",
    )
    .unwrap();
    fs::write(
        project.root.join(".heron/secret.txt"),
        "internalattention\n",
    )
    .unwrap();
    fs::write(project.root.join(".git/config"), "gitattention\n").unwrap();
    fs::write(
        project.root.join("node_modules/package.js"),
        "runtimeattention\n",
    )
    .unwrap();
    fs::write(
        project.root.join("theory/links.yaml"),
        "registryattention\n",
    )
    .unwrap();
    fs::write(
        project.root.join("src/binary.dat"),
        b"binaryattention\0hidden",
    )
    .unwrap();
    let mut oversized = b"oversizeattention\n".to_vec();
    oversized.resize(MAX_TEXT_BYTES as usize + 1, b'x');
    fs::write(project.root.join("src/oversized.txt"), oversized).unwrap();

    let chinese = search_project(&project.root, "注意力", None).unwrap();
    assert_eq!(chinese.len(), 1);
    assert_eq!(chinese[0].path, "src/中文.md");
    assert_eq!(chinese[0].line, 2);
    assert_eq!(
        search_project(&project.root, "旧版", None).unwrap()[0].path,
        "src/legacy.txt"
    );
    assert_eq!(
        search_project(&project.root, "雪花", None).unwrap()[0].path,
        "src/utf16.txt"
    );
    assert_eq!(
        search_project(&project.root, "ordinaryhidden", None).unwrap()[0].path,
        ".env"
    );
    assert_eq!(
        search_project(&project.root, "makefileattention", None).unwrap()[0].path,
        "Makefile"
    );
    for query in [
        "internalattention",
        "gitattention",
        "runtimeattention",
        "registryattention",
        "binaryattention",
        "oversizeattention",
    ] {
        assert!(
            search_project(&project.root, query, None)
                .unwrap()
                .is_empty(),
            "{query} should not produce a hit"
        );
    }
}

#[test]
fn content_search_enforces_query_limits_hit_caps_and_preview_bounds() {
    let project = project();
    fs::write(
        project.root.join("src/repeated.txt"),
        "attention one\nattention two\nattention three\n",
    )
    .unwrap();
    let hits = search_project(&project.root, "attention", Some(1)).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].line, 1);
    assert!(matches!(
        search_project(&project.root, "a", None),
        Err(AppError::Validation(_))
    ));
    assert!(matches!(
        search_project(&project.root, &"ab".repeat(101), None),
        Err(AppError::Validation(_))
    ));
    assert!(
        search_project(&project.root.join("missing"), "attention", None)
            .unwrap()
            .is_empty()
    );

    let long_line = format!("  attention{}\n", "中".repeat(400));
    fs::write(project.root.join("src/long.txt"), long_line).unwrap();
    let long_hit = search_project(&project.root, "attention", Some(20))
        .unwrap()
        .into_iter()
        .find(|hit| hit.path == "src/long.txt")
        .unwrap();
    assert_eq!(long_hit.text.chars().count(), 300);
    assert!(long_hit.text.starts_with("attention"));
}

#[test]
fn quick_open_preserves_legacy_ranking_scope_and_empty_query() {
    let project = project();
    for path in [
        "attn",
        "attn.rs",
        "xattn.py",
        "nested-attn/readme.md",
        "attention.py",
    ] {
        let path = project.root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "fixture\n").unwrap();
    }
    let result = search_project_paths(&project.root, "ATTN", None, Some(10)).unwrap();
    let paths = result
        .entries
        .iter()
        .map(|entry| entry.path.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        paths,
        [
            "attn",
            "attn.rs",
            "xattn.py",
            "nested-attn/readme.md",
            "attention.py",
        ]
    );
    assert_eq!(result.scanned, 5);
    assert!(!result.truncated);
    assert_eq!(result.entries[0].name, "attn");
    assert_eq!(result.entries[0].size, Some(8));

    fs::write(project.root.join("src/attn.rs"), "fn attn() {}\n").unwrap();
    fs::write(project.root.join("src/other.txt"), "attn\n").unwrap();
    let scoped = search_project_paths(&project.root, "attn", Some("src"), Some(10)).unwrap();
    assert!(scoped
        .entries
        .iter()
        .all(|entry| entry.path.starts_with("src/")));
    assert_eq!(scoped.entries[0].path, "src/attn.rs");

    let empty = search_project_paths(&project.root, "  ", None, None).unwrap();
    assert!(empty.entries.is_empty());
    assert_eq!(empty.scanned, 0);
    assert!(!empty.truncated);
    assert!(matches!(
        search_project_paths(&project.root, &"ab".repeat(101), None, None),
        Err(AppError::Validation(_))
    ));
}

#[test]
fn path_scope_rejects_escape_and_file_symlinks_are_not_followed() {
    let project = project();
    fs::write(project.root.join("src/attn.rs"), "fn attn() {}\n").unwrap();
    for directory in ["../", "/absolute", "missing"] {
        assert!(matches!(
            search_project_paths(&project.root, "attn", Some(directory), None),
            Err(AppError::Validation(_))
        ));
    }

    let outside = project.root.parent().unwrap().join("outside.txt");
    fs::write(&outside, "outsideattention\n").unwrap();
    let link = project.root.join("linked.txt");
    if create_file_symlink(&outside, &link).is_err() {
        return;
    }
    assert!(search_project(&project.root, "outsideattention", None)
        .unwrap()
        .is_empty());
    let paths = search_project_paths(&project.root, "linked", None, None).unwrap();
    assert!(paths.entries.is_empty());
}

#[cfg(windows)]
fn create_file_symlink(source: &Path, destination: &Path) -> std::io::Result<()> {
    std::os::windows::fs::symlink_file(source, destination)
}

#[cfg(unix)]
fn create_file_symlink(source: &Path, destination: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(source, destination)
}
