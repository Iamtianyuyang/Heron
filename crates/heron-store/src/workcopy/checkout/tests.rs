use super::*;

fn history(root: &Path) -> (Repository, String, String) {
    let repo = Repository::init(root).unwrap();
    let first = make_commit(&repo, "main.py", b"step = 1\n", 0o100644);
    let second = make_commit(&repo, "main.py", b"step = 2\n", 0o100644);
    repo.checkout_head(Some(git2::build::CheckoutBuilder::new().force()))
        .unwrap();
    (repo, first, second)
}
fn make_commit(repo: &Repository, name: &str, body: &[u8], mode: i32) -> String {
    let oid = repo.blob(body).unwrap();
    let mut tree = repo.treebuilder(None).unwrap();
    tree.insert(name, oid, mode).unwrap();
    let t = repo.find_tree(tree.write().unwrap()).unwrap();
    let signature = git2::Signature::now("Fixture", "test@invalid.example").unwrap();
    let prior = repo.head().ok().and_then(|h| h.peel_to_commit().ok());
    let parents = prior.iter().collect::<Vec<_>>();
    repo.commit(
        Some("HEAD"),
        &signature,
        &signature,
        "Local example",
        &t,
        &parents,
    )
    .unwrap()
    .to_string()
}
#[test]
fn checks_out_old_tree_without_touching_dirty_main() {
    let area = tempfile::tempdir().unwrap();
    let root = area.path().join("paper-repo");
    let (repo, first, last) = history(&root);
    fs::write(root.join("main.py"), "in progress").unwrap();
    fs::write(root.join("notes.txt"), "private").unwrap();
    let index = fs::read(repo.path().join("index")).unwrap();
    let config = fs::read(repo.path().join("config")).unwrap();
    let p = inspect(&root).unwrap();
    assert!(p.origin.changed && p.origin.untracked);
    assert_eq!(p.origin.head, last);
    assert_eq!(p.recent[1].0, first);
    let plan = prepare(&p.origin, area.path(), "旧版-A", &first).unwrap();
    assert_eq!(plan.files, 1);
    let result = plan.create().unwrap();
    assert_eq!(
        fs::read_to_string(result.join("main.py")).unwrap().trim(),
        "step = 1"
    );
    assert!(!result.join("notes.txt").exists());
    let other = Repository::open(&result).unwrap();
    assert!(other.is_worktree());
    assert_eq!(other.head().unwrap().target().unwrap().to_string(), first);
    assert_eq!(other.head().unwrap().shorthand().unwrap(), "heron-旧版-A");
    assert_eq!(repo.head().unwrap().target().unwrap().to_string(), last);
    assert_eq!(fs::read(root.join("main.py")).unwrap(), b"in progress");
    assert_eq!(fs::read(repo.path().join("index")).unwrap(), index);
    assert_eq!(fs::read(repo.path().join("config")).unwrap(), config);
    assert!(plan.create().is_err());
    assert!(inspect(&result).is_err());
}
#[test]
fn rejects_hidden_paths_nested_roots_short_ids_and_late_conflicts() {
    let area = tempfile::tempdir().unwrap();
    let root = area.path().join("repo");
    let (repo, first, _) = history(&root);
    let p = inspect(&root).unwrap();
    let sub = root.join("src");
    fs::create_dir(&sub).unwrap();
    assert!(inspect(&sub).is_err());
    assert!(import_origin(&sub).unwrap().is_none());
    assert!(prepare(&p.origin, &sub, "bad", &first).is_err());
    for name in ["repo", "../escape", "NUL", "x/y", ".git", "wait\n"] {
        assert!(prepare(&p.origin, area.path(), name, &first).is_err());
    }
    assert!(prepare(&p.origin, area.path(), "old", &first[..8]).is_err());
    let plan = prepare(&p.origin, area.path(), "old", &first).unwrap();
    fs::create_dir(&plan.folder).unwrap();
    assert!(plan.create().is_err());
    let plan = prepare(&p.origin, area.path(), "next", &first).unwrap();
    fs::write(root.join("main.py"), "changed").unwrap();
    assert!(plan.create().is_err());
    assert!(!plan.folder.exists());
    assert_eq!(repo.worktrees().unwrap().len(), 0);
    assert!(repo.find_reference("refs/heads/heron-old").is_err());
    assert!(repo.find_reference("refs/heads/heron-next").is_err());
}
#[test]
fn rejects_linked_files_before_worktree_or_ref_exists() {
    let area = tempfile::tempdir().unwrap();
    let root = area.path().join("repo");
    let (repo, _, _) = history(&root);
    let link = make_commit(&repo, "pointer", b"../../elsewhere", 0o120000);
    let p = inspect(&root).unwrap();
    assert!(prepare(&p.origin, area.path(), "sample", &link)
        .unwrap_err()
        .contains("链接"));
    assert!(repo.find_reference("refs/heads/heron-sample").is_err());
    assert!(!area.path().join("sample").exists());
}
