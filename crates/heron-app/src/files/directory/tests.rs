use std::fs;
use std::io;

use super::*;
use crate::{open_project, read_text_file, ProjectSession};

fn setup() -> (tempfile::TempDir, ProjectSession) {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    fs::create_dir(&root).unwrap();
    let session = open_project(&root, &temp.path().join("data")).unwrap();
    (temp, session)
}

#[test]
fn pages_cross_the_legacy_limits_without_duplicates_or_a_terminal_empty_page() {
    let (_temp, session) = setup();
    let directory = session.root();
    let context = session.directory_context();
    let cancelled = AtomicBool::new(false);
    for index in (0..WINDOW_SIZE).rev() {
        fs::write(directory.join(format!("m{index:05}.rs")), []).unwrap();
    }
    fs::write(directory.join("readme.MD"), []).unwrap();
    let target = context.child("readme.MD", &cancelled).unwrap();
    let mut next = None;
    let mut count = 0;
    let mut pages = 0;
    loop {
        let page = context.page("", next.as_ref(), &cancelled).unwrap();
        if pages == 0 {
            assert_eq!(page.preferred_file.as_deref(), Some("readme.MD"));
        }
        assert_eq!(page.skipped, 0);
        assert_eq!(page.entries.len(), if pages < 20 { PAGE_SIZE } else { 1 });
        for entry in page.entries {
            if count == WINDOW_SIZE {
                assert_eq!(entry, target);
            } else {
                assert_eq!(entry.path, format!("m{count:05}.rs"));
            }
            count += 1;
        }
        pages += 1;
        next = page.next;
        let Some(cursor) = &next else {
            break;
        };
        assert!(cursor.buffered_len() <= WINDOW_SIZE);
    }
    assert_eq!((count, pages), (20_001, 21));
    assert!(session.list_directory("").unwrap().truncated);
}

#[test]
fn exact_pages_cached_navigation_cancellation_and_session_identity() {
    let (temp, mut session) = setup();
    let root = session.root().to_path_buf();
    let directory = root.join("code");
    fs::create_dir(&directory).unwrap();
    let context = session.directory_context();
    assert_eq!(context.generation(), session.generation());
    let cancelled = AtomicBool::new(false);
    for index in 0..PAGE_SIZE {
        fs::write(directory.join(format!("file{index:04}")), []).unwrap();
    }
    let exact = context.page("code", None, &cancelled).unwrap();
    assert_eq!(exact.entries.len(), PAGE_SIZE);
    assert!(exact.next.is_none());
    fs::write(directory.join("train.py"), []).unwrap();
    let page = context.page("code", None, &cancelled).unwrap();
    let cursor = page.next.unwrap();
    let listing = session.list_directory("code").unwrap();
    assert_eq!(listing.entries.len(), PAGE_SIZE + 1);
    assert!(!listing.truncated);
    fs::write(directory.join("zz.py"), []).unwrap();
    let last = context.page("code", Some(&cursor), &cancelled).unwrap();
    assert!(last.next.is_none());
    assert_eq!(last.entries.len(), 1);
    assert_eq!(last.entries[0].name, "train.py");
    assert!(context.page("", Some(&cursor), &cancelled).is_err());
    let other_root = temp.path().join("other");
    fs::create_dir_all(other_root.join("code")).unwrap();
    let other = open_project(&other_root, &temp.path().join("data")).unwrap();
    assert!(matches!(
        other
            .directory_context()
            .page("code", Some(&cursor), &cancelled),
        Err(AppError::StaleGeneration { .. })
    ));
    cancelled.store(true, Ordering::Relaxed);
    assert!(context.page("code", Some(&cursor), &cancelled).is_err());
    assert!(context.page("code", None, &cancelled).is_err());
    assert!(context.child("code/train.py", &cancelled).is_err());
    cancelled.store(false, Ordering::Relaxed);
    session.close().unwrap();
    assert!(context.page("code", Some(&cursor), &cancelled).is_err());
    let reopened = open_project(&root, &temp.path().join("data")).unwrap();
    let context = reopened.directory_context();
    assert!(matches!(
        context.page("code", Some(&cursor), &cancelled),
        Err(AppError::StaleGeneration { .. })
    ));
    let first = context.page("code", None, &cancelled).unwrap();
    let last = context
        .page("code", first.next.as_ref(), &cancelled)
        .unwrap();
    assert_eq!(last.entries.len(), 2);
}

#[test]
fn deep_paths_preserve_encoded_identity_and_exclusions_are_not_errors() {
    let (_temp, session) = setup();
    let context = session.directory_context();
    let cancelled = AtomicBool::new(false);
    let relative = (0..18)
        .map(|level| format!("d{level}"))
        .collect::<Vec<_>>()
        .join("/");
    let directory = session.root().join(&relative);
    fs::create_dir_all(directory.join("模型")).unwrap();
    for hidden in [".git", "node_modules", "target", ".heron", ".heron-ref"] {
        fs::create_dir(directory.join(hidden)).unwrap();
        assert!(context
            .page(&format!("{relative}/{hidden}"), None, &cancelled)
            .is_err());
    }
    for file in [".heron.lock", ".gitignore", "A.rs", "b.rs", "中文100%.py"] {
        fs::write(directory.join(file), "文件").unwrap();
    }
    let page = context.page(&relative, None, &cancelled).unwrap();
    assert_eq!(page.skipped, 0);
    assert!(page.next.is_none());
    assert_eq!(
        page.entries
            .iter()
            .map(|entry| entry.name.as_str())
            .collect::<Vec<_>>(),
        ["模型", ".gitignore", "A.rs", "b.rs", "中文100%.py"]
    );
    let target = format!("{relative}/中文100%25.py");
    assert_eq!(context.child(&target, &cancelled).unwrap(), page.entries[4]);
    assert_eq!(session.read_text_file(&target).unwrap().text, "文件");
    assert!(context.page(&target, None, &cancelled).is_err());
    for invalid in [
        "",
        "no-file",
        "../",
        "%2e%2e/project",
        "d0%2fd1",
        ".heron.lock",
    ] {
        assert!(context.child(invalid, &cancelled).is_err());
    }
}

#[test]
fn unreadable_children_are_counted_and_a_cancelled_scan_returns_no_partial_page() {
    let (_temp, session) = setup();
    let context = session.directory_context();
    let cancelled = AtomicBool::new(false);
    let results = ["a", "A", "z", "error", "B"].into_iter().map(|name| {
        if name == "error" {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        Ok(Some(TreeEntry {
            name: name.into(),
            path: name.into(),
            is_dir: name == "z",
        }))
    });
    let window = select_children(results.clone(), None, 3, true, || Ok(())).unwrap();
    assert_eq!(window.preferred_file.as_deref(), Some("A"));
    assert_eq!(window.skipped, 1);
    assert!(window.has_more);
    assert_eq!(
        window
            .entries
            .iter()
            .map(|entry| entry.name.as_str())
            .collect::<Vec<_>>(),
        ["z", "A", "a"]
    );
    let interrupted = results.inspect(|entry| {
        if entry.is_err() {
            cancelled.store(true, Ordering::Relaxed);
        }
    });
    assert!(select_children(interrupted, None, 5, false, || context.check(&cancelled)).is_err());
}

#[test]
fn partial_errors_do_not_use_the_automatic_pairing_budget() {
    let results = (0..MAX_DIRECTORY_ENTRIES).map(|index| {
        let name = format!("f{index:04}.py");
        Ok(Some(TreeEntry {
            path: name.clone(),
            name,
            is_dir: false,
        }))
    });
    let complete = entries::listing(results.clone(), "code");
    assert!(!complete.truncated);
    let errors = [Err(io::Error::other("unreadable")), Ok(None)].into_iter();
    let partial = entries::listing(errors.chain(results), "code");
    assert!(partial.truncated);
    assert_eq!(partial.entries.len(), 5000);
    assert_eq!(partial.entries, complete.entries);
}

#[cfg(any(windows, unix))]
#[test]
fn redirected_directories_are_not_listed_or_reachable() {
    let (temp, session) = setup();
    let directory = temp.path().join("outside");
    fs::create_dir(&directory).unwrap();
    fs::write(directory.join("test.txt"), "outside").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&directory, session.root().join("redirect")).unwrap();
    #[cfg(windows)]
    {
        let result = std::process::Command::new("cmd")
            .current_dir(session.root())
            .args(["/D", "/C", "mklink", "/J", "redirect", r"..\outside"])
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
    }
    let linked_file = session.root().join("redirect/test.txt");
    assert_eq!(fs::read_to_string(linked_file).unwrap(), "outside");
    let context = session.directory_context();
    let cancelled = AtomicBool::new(false);
    let page = context.page("", None, &cancelled).unwrap();
    assert_eq!(page.skipped, 0);
    assert!(page.entries.iter().all(|entry| entry.path != "redirect"));
    assert!(context.page("redirect", None, &cancelled).is_err());
    assert!(context.child("redirect/test.txt", &cancelled).is_err());
    assert!(read_text_file(session.root(), "redirect/test.txt").is_err());
}

#[test]
fn exchange_file_is_not_a_document_in_either_tree_listing() {
    let (_temp, mut session) = setup();
    session.export_yaml().unwrap();
    let path = session.root().join(heron_domain::LINKS_PATH);
    assert!(path.exists());
    fs::write(session.root().join("theory/notes.md"), "keep").unwrap();
    let entries = session.list_directory("theory").unwrap().entries;
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].name, "notes.md");
    let page = session
        .directory_context()
        .page("theory", None, &AtomicBool::new(false))
        .unwrap();
    assert_eq!(page.entries, entries);
    session.import_yaml().unwrap();
}
