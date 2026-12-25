//! A snapshot is a manifest for a complete research copy, scoped to the
//! canonical project. Short Git revisions are metadata, never restore inputs.
//! The writer stores normal files once per content hash in a local transaction.
pub mod research_copy;
pub mod transfer;

use super::{component, err, publish, Plan, FILE_LIMIT, LIMIT};
use crate::sha256_hex;
use heron_domain::paths::{decode_relative_path, relative_path};
use rusqlite::{params, Connection, OpenFlags};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

pub struct Snapshot {
    pub id: String,
    pub files: BTreeMap<String, String>,
    pub total: u64,
}

fn database_error(e: rusqlite::Error) -> String {
    format!("本机快照库不可用，请检查空间和权限。{e}")
}

fn database_path(root: &Path, data: &Path) -> PathBuf {
    let project = sha256_hex(root.as_os_str().as_encoded_bytes());
    data.join("research-snapshots")
        .join(format!("{project}.sqlite3"))
}

fn open(root: &Path, data: &Path, write: bool) -> Result<Connection, String> {
    let root = root.canonicalize().map_err(err)?;
    let data = data.canonicalize().map_err(err)?;
    let dir = data.join("research-snapshots");
    if data.starts_with(&root) || root.starts_with(&dir) {
        return Err("项目与快照库不能互相嵌套。".into());
    }
    if write {
        if let Err(e) = fs::create_dir(&dir) {
            if e.kind() != std::io::ErrorKind::AlreadyExists {
                return Err(err(e));
            }
        }
    }
    if !dir.symlink_metadata().is_ok_and(|m| m.is_dir()) || dir.canonicalize().map_err(err)? != dir
    {
        return Err("本机快照目录不可用。".into());
    }
    let path = database_path(&root, &data);
    match path.symlink_metadata() {
        Ok(m) if m.is_file() && path.canonicalize().map_err(err)? == path => {}
        Err(e) if write && e.kind() == std::io::ErrorKind::NotFound => {}
        _ => return Err("没有找到此项目的本机快照库。".into()),
    }
    let flags = if write {
        OpenFlags::SQLITE_OPEN_CREATE | OpenFlags::SQLITE_OPEN_READ_WRITE
    } else {
        OpenFlags::SQLITE_OPEN_READ_ONLY
    };
    let db = Connection::open_with_flags(path, flags | OpenFlags::SQLITE_OPEN_NOFOLLOW)
        .map_err(database_error)?;
    db.execute_batch("PRAGMA trusted_schema=OFF;")
        .map_err(database_error)?;
    if write {
        db.execute_batch("CREATE TABLE IF NOT EXISTS contents (digest TEXT PRIMARY KEY, body BLOB NOT NULL);
        CREATE TABLE IF NOT EXISTS entries (snapshot TEXT NOT NULL, path TEXT NOT NULL, digest TEXT NOT NULL,
            PRIMARY KEY (snapshot,path));").map_err(database_error)?;
    }
    Ok(db)
}

type Tree = BTreeMap<String, String>;

fn describe(plan: &Plan) -> Result<Tree, String> {
    let mut tree = Tree::new();
    for dir in &plan.dirs {
        tree.insert(relative_path(Path::new(""), dir), String::new());
    }
    for (path, data) in &plan.files {
        tree.insert(relative_path(Path::new(""), path), sha256_hex(data));
    }
    if !tree.get("project.yaml").is_some_and(|v| !v.is_empty()) {
        return Err("缺少项目清单。".into());
    }
    Ok(tree)
}

// Both the relative name and the kind (empty digest = directory) participate.
// component() excludes all delimiters used by this format.
fn identity(tree: &Tree) -> String {
    let mut bytes = Vec::new();
    for (name, digest) in tree {
        bytes.extend_from_slice(name.as_bytes());
        bytes.push(0);
        bytes.extend_from_slice(digest.as_bytes());
        bytes.push(0);
    }
    sha256_hex(&bytes)
}
fn scan(root: &Path) -> Result<Plan, String> {
    let mut plan = Plan::default();
    plan.scan(root, Path::new(""))?;
    Ok(plan)
}
fn valid_hash(id: &str) -> bool {
    id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit())
}
fn checked_path(encoded: &str) -> Result<PathBuf, String> {
    let path = decode_relative_path(encoded).ok_or("快照中有无效路径。")?;
    if relative_path(Path::new(""), &path) != encoded
        || path.components().count() > 41
        || path.iter().any(|item| {
            !item.to_str().is_some_and(component) || heron_domain::exclusions::is_runtime_dir(item)
        })
    {
        return Err("快照中有不支持的路径。".into());
    }
    Ok(path)
}

fn load(db: &Connection, id: &str) -> Result<Tree, String> {
    if !valid_hash(id) {
        return Err("无效的快照编号。".into());
    }
    let mut q = db
        .prepare("SELECT path,digest FROM entries WHERE snapshot=?1 LIMIT 10001")
        .map_err(database_error)?;
    let mut tree = Tree::new();
    let rows = q
        .query_map([id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })
        .map_err(database_error)?;
    for row in rows {
        let (path, digest) = row.map_err(database_error)?;
        checked_path(&path)?;
        if tree.len() >= 10000
            || (!digest.is_empty() && !valid_hash(&digest))
            || tree.insert(path, digest).is_some()
        {
            return Err("快照清单格式无效。".into());
        }
    }
    if identity(&tree) != id || !tree.get("project.yaml").is_some_and(|v| !v.is_empty()) {
        return Err("快照缺失或清单已变化，未还原。".into());
    }
    Ok(tree)
}
fn body(db: &Connection, digest: &str, limit: u64) -> Result<Vec<u8>, String> {
    let data: Vec<u8> = db
        .query_row(
            "SELECT body FROM contents WHERE digest=?1 AND length(body)<=?2",
            params![digest, limit as i64],
            |r| r.get(0),
        )
        .map_err(|_| "快照文件缺失或过大。")?;
    if sha256_hex(&data) != digest {
        return Err("快照文件校验失败。".into());
    }
    Ok(data)
}

/// Obtain a read-only inventory before offering a rollback.
pub fn inventory(root: &Path) -> Result<Snapshot, String> {
    let plan = scan(&root.canonicalize().map_err(err)?)?;
    let mut files = describe(&plan)?;
    let id = identity(&files);
    files.retain(|_, hash| !hash.is_empty());
    Ok(Snapshot {
        id,
        files,
        total: plan.total,
    })
}

pub fn capture(root: &Path, data: &Path) -> Result<Snapshot, String> {
    capture_with(root, data, |_, _, _| Ok(()))
}

fn capture_with(
    root: &Path,
    data: &Path,
    before_commit: impl FnOnce(&Connection, &str, &Tree) -> Result<(), String>,
) -> Result<Snapshot, String> {
    let root = root.canonicalize().map_err(err)?;
    let mut db = open(&root, data, true)?;
    let plan = scan(&root)?;
    let total = plan.total;
    let mut tree = describe(&plan)?;
    let id = identity(&tree);
    let tx = db.transaction().map_err(database_error)?;
    store_plan(&tx, &plan, &tree, &id)?;
    drop(plan);
    // A second scan catches same-size edits, new files and removals during
    // capture. Never advertise a mixed tree as a successful checkpoint.
    if describe(&scan(&root)?)? != tree || load(&tx, &id)? != tree {
        return Err("保存快照时文件已变化，请重新核对。".into());
    }
    before_commit(&tx, &id, &tree)?;
    tx.commit().map_err(database_error)?;
    tree.retain(|_, v| !v.is_empty());
    Ok(Snapshot {
        id,
        files: tree,
        total,
    })
}

fn store_plan(tx: &Connection, plan: &Plan, tree: &Tree, id: &str) -> Result<(), String> {
    let mut write = tx
        .prepare("INSERT OR IGNORE INTO contents(digest,body) VALUES (?1,?2)")
        .map_err(database_error)?;
    for (path, bytes) in &plan.files {
        let digest = &tree[&relative_path(Path::new(""), path)];
        let added = write
            .execute(params![digest, bytes])
            .map_err(database_error)?;
        if added == 0 {
            body(tx, digest, FILE_LIMIT)?;
        }
    }
    let mut index = tx
        .prepare("INSERT OR IGNORE INTO entries(snapshot,path,digest) VALUES (?1,?2,?3)")
        .map_err(database_error)?;
    for (path, digest) in tree {
        index
            .execute(params![id, path, digest])
            .map_err(database_error)?;
    }
    Ok(())
}

pub fn read_text(root: &Path, data: &Path, id: &str, path: &str) -> Result<String, String> {
    let db = open(root, data, false)?;
    let tree = load(&db, id)?;
    let hash = tree
        .get(path)
        .filter(|d| !d.is_empty())
        .ok_or("快照中没有这个文件。")?;
    let bytes = body(&db, hash, 2 * 1024 * 1024)?;
    if bytes.contains(&0) {
        return Err("无法预览二进制内容。".into());
    }
    String::from_utf8(bytes).map_err(|_| "快照文件不是 UTF-8 文本。".to_string())
}

/// Reads one file from a verified snapshot without decoding it.
///
/// The caller supplies its own content policy and bound; this function still
/// enforces the snapshot store's hard file cap and verifies the content hash
/// before returning bytes.
pub fn read_file_bytes(
    root: &Path,
    data: &Path,
    id: &str,
    path: &str,
    max_bytes: u64,
) -> Result<Vec<u8>, String> {
    if max_bytes == 0 || max_bytes > FILE_LIMIT {
        return Err("快照读取上限无效。".into());
    }
    let db = open(root, data, false)?;
    let tree = load(&db, id)?;
    let hash = tree
        .get(path)
        .filter(|digest| !digest.is_empty())
        .ok_or("快照中没有这个文件。")?;
    body(&db, hash, max_bytes)
}

pub fn fork(
    root: &Path,
    data: &Path,
    id: &str,
    parent: &Path,
    name: &str,
) -> Result<PathBuf, String> {
    if !component(name) || name.chars().count() > 80 {
        return Err("请填写 1 到 80 字的有效目录名。".into());
    }
    let parent = parent.canonicalize().map_err(err)?;
    if parent.starts_with(root.canonicalize().map_err(err)?)
        || parent.starts_with(data.canonicalize().map_err(err)?.join("research-snapshots"))
    {
        return Err("请选择项目和快照库以外的目录。".into());
    }
    let db = open(root, data, false)?;
    let tree = load(&db, id)?;
    let mut plan = Plan::default();
    for (path, hash) in tree {
        let path = checked_path(&path)?;
        if hash.is_empty() {
            plan.dirs.push(path);
            continue;
        }
        let bytes = body(&db, &hash, FILE_LIMIT.min(LIMIT - plan.total))?;
        plan.total += bytes.len() as u64;
        plan.files.push((path, bytes));
    }
    plan.files
        .sort_by_key(|(p, _)| p == Path::new("project.yaml"));
    publish(parent.join(name), plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;
    fn sample() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let temp = tempdir().unwrap();
        let root = temp.path().join("source");
        let data = temp.path().join("data");
        for name in [
            "code",
            "code/sub",
            "code/empty",
            "papers",
            "theory",
            ".git",
            "node_modules",
        ] {
            fs::create_dir_all(root.join(name)).unwrap();
        }
        fs::create_dir(&data).unwrap();
        for file in [
            "project.yaml",
            "code/a.py",
            "code/sub/100%.py",
            "theory/links.yaml",
            "theory/note.md",
            ".git/index",
            "node_modules/package.js",
            ".env",
        ] {
            fs::write(root.join(file), file.as_bytes()).unwrap();
        }
        fs::write(root.join("papers/paper.pdf"), b"\x00%PDF-").unwrap();
        (temp, root, data)
    }

    #[test]
    fn transfer_preview_round_trip_and_detection() {
        let (_temp, root, data) = sample();
        fs::create_dir(root.join("theory/media")).unwrap();
        fs::write(root.join("theory/media/image.png"), b"\0\xFFpaper").unwrap();
        let id = inventory(&root).unwrap().id;
        assert!(transfer::read(&root).unwrap().is_none());
        let records = r#"{"version":1,"history":["文档"]}"#;
        let export = || transfer::export(&root, &data, "研究", &id, None, records.into());
        let copy = export().unwrap();
        assert!(export().is_err());
        for ignored in [".env", ".git", "node_modules"] {
            assert!(!copy.join(ignored).exists());
        }
        assert_eq!(inventory(&copy).unwrap().id, id);
        let receipt = transfer::read(&copy).unwrap().unwrap();
        assert!(!receipt.changed);
        assert_eq!(receipt.records, records);
        assert!(transfer::export(&copy, &data, "omit", &id, None, records.into()).is_err());
        let recopy = transfer::export(
            &copy,
            &data,
            "round-trip",
            &id,
            Some(&receipt.checksum),
            records.into(),
        )
        .unwrap();
        assert_eq!(inventory(&recopy).unwrap().id, id);
        fs::write(copy.join("code/a.py"), b"update").unwrap();
        assert!(transfer::read(&copy).unwrap().unwrap().changed);
        fs::write(copy.join(".heron-archive/records.json"), b"{}").unwrap();
        assert!(transfer::read(&copy).is_err());
        assert_eq!(inventory(&root).unwrap().id, id);
    }

    #[test]
    fn transfer_fails_closed_before_publication() {
        let (_temp, root, data) = sample();
        let id = inventory(&root).unwrap().id;
        for name in ["..", "../send", "folder/name", ".hidden", "nul.txt"] {
            assert!(transfer::export(&root, &data, name, &id, None, "{}".into()).is_err());
        }
        assert!(transfer::export(&root, &root, "inside", &id, None, "{}".into()).is_err());
        assert!(transfer::export(
            &root,
            &data,
            "big",
            &id,
            None,
            "a".repeat(transfer::RECORD_LIMIT + 1)
        )
        .is_err());
        fs::write(root.join("code/a.py"), b"new").unwrap();
        assert!(transfer::export(&root, &data, "old", &id, None, "{}".into()).is_err());
        assert_eq!(fs::read_dir(&data).unwrap().count(), 0);
    }

    #[test]
    fn frozen_copy_restores_whole_tree_and_reuses_unchanged_content() {
        let (temp, root, data) = sample();
        let first = capture(&root, &data).unwrap();
        assert_eq!(first.files.len(), 6);
        assert_eq!(first.id, inventory(&root).unwrap().id);
        assert!(first.files.contains_key("code/sub/100%25.py"));
        assert_eq!(first.id, capture(&root, &data).unwrap().id);
        fs::write(root.join("code/a.py"), "changed").unwrap();
        fs::write(root.join("theory/note.md"), "new").unwrap();
        fs::write(root.join("code/added.py"), "only latest").unwrap();
        let latest = capture(&root, &data).unwrap();
        assert_ne!(first.id, latest.id);
        assert_eq!(
            read_text(&root, &data, &first.id, "code/sub/100%25.py").unwrap(),
            "code/sub/100%.py"
        );
        assert_eq!(
            read_text(&root, &data, &first.id, "code/a.py").unwrap(),
            "code/a.py"
        );
        let dest = fork(&root, &data, &first.id, temp.path(), "复现 v1").unwrap();
        assert!(dest.join("code/empty").is_dir());
        for name in ["code/added.py", ".git", "node_modules", ".env"] {
            assert!(!dest.join(name).exists());
        }
        for name in [
            "code/a.py",
            "code/sub/100%.py",
            "theory/links.yaml",
            "theory/note.md",
        ] {
            assert_eq!(fs::read_to_string(dest.join(name)).unwrap(), name);
        }
        assert_eq!(
            fs::read(dest.join("papers/paper.pdf")).unwrap(),
            b"\x00%PDF-"
        );
        assert_eq!(
            fs::read_to_string(root.join("code/a.py")).unwrap(),
            "changed"
        );
        assert!(fork(&root, &data, &latest.id, temp.path(), "复现 v1").is_err());
        assert!(read_text(&dest, &data, &latest.id, "code/a.py").is_err());
        let db = open(&root, &data, false).unwrap();
        let n: i64 = db
            .query_row("SELECT COUNT(*) FROM contents", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 9);
    }
    #[test]
    fn refuses_unsafe_or_unverified_recovery_before_creating_a_folder() {
        let (temp, root, data) = sample();
        let first = capture(&root, &data).unwrap();
        assert!(fork(&root, &data, &first.id, &root, "nested").is_err());
        assert!(fork(&root, &data, &first.id, temp.path(), "..").is_err());
        assert!(fork(&root, &data, "../x", temp.path(), "bad").is_err());
        for file in [
            "../a.py",
            "code/%2E%2E/a.py",
            "papers/paper.pdf",
            "missing.py",
            ".env",
        ] {
            assert!(read_text(&root, &data, &first.id, file).is_err());
        }
        let db = open(&root, &data, true).unwrap();
        db.execute(
            "UPDATE contents SET body=zeroblob(length(body)) WHERE digest=?1",
            [&first.files["code/a.py"]],
        )
        .unwrap();
        assert!(read_text(&root, &data, &first.id, "code/a.py").is_err());
        assert!(fork(&root, &data, &first.id, temp.path(), "broken").is_err());
        assert!(!temp.path().join("broken").exists());
        assert!(capture(&root, &data).is_err());
    }
    #[test]
    fn snapshot_refuses_nested_store_and_missing_manifest() {
        let (temp, root, data) = sample();
        assert!(capture(&root, &root.join("code")).is_err());
        assert!(capture(&data, temp.path()).is_err());
    }
}
