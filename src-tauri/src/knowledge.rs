//! Storage for an explicitly chosen paper library. A renderer can reuse an
//! enrolled location by id. It cannot present an arbitrary path to read/write.
use crate::state::{display_path, lock_handle_matches_path, open_lock_file, open_lock_for_read};
use heron_store::{paper::PDF_LIMIT, sha256_hex};
use serde_json::{json, Value};
use std::{
    collections::BTreeSet,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

pub(crate) mod channel;
pub(crate) mod credentials;
pub(crate) mod references;
pub(crate) mod source_roots;
const INDEX: &str = "heron-library.json";
const INDEX_LIMIT: usize = 16 * 1024 * 1024;
const STORE: &str = "knowledge-locations";

#[derive(serde::Serialize, specta::Type)]
pub struct LibraryIndex {
    pub id: String,
    pub path: String,
    pub version: String,
    pub content: String,
}

fn err(error: impl std::fmt::Display) -> String {
    error.to_string()
}
fn valid_id(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}

fn folder(dir: &Path) -> Result<(), String> {
    if !dir.symlink_metadata().is_ok_and(|m| m.is_dir()) || dir.canonicalize().map_err(err)? != dir
    {
        return Err("知识库目录不可用或被重定向。".into());
    }
    Ok(())
}

fn subfolder(parent: &Path, name: &str) -> Result<PathBuf, String> {
    let dir = parent.join(name);
    match fs::create_dir(&dir) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(err(e)),
    }
    folder(&dir)?;
    Ok(dir)
}

fn validate_handle(file: &fs::File, path: &Path, limit: usize) -> Result<usize, String> {
    let meta = file.metadata().map_err(err)?;
    if !meta.is_file()
        || meta.len() > limit as u64
        || heron_exec::file_link_count(file) != Some(1)
        || !lock_handle_matches_path(file, path)
        || path.canonicalize().map_err(err)? != path
    {
        return Err("知识库只支持大小合规的普通文件，请检查链接或路径。".into());
    }
    Ok(meta.len() as usize)
}

fn read_fixed(path: &Path, limit: usize) -> Result<Vec<u8>, String> {
    let input = open_lock_for_read(path).map_err(err)?;
    let len = validate_handle(&input, path, limit)?;
    let mut buf = Vec::new();
    (&input)
        .take(limit as u64 + 1)
        .read_to_end(&mut buf)
        .map_err(err)?;
    if buf.len() != len || validate_handle(&input, path, limit)? != len {
        return Err("读取时文件有变化，请重新核对。".into());
    }
    Ok(buf)
}

fn write_fixed(path: &Path, content: &[u8], replace: bool) -> Result<(), String> {
    let parent = path.parent().ok_or("无法识别知识库目录。")?;
    folder(parent)?;
    let mut temp = tempfile::NamedTempFile::new_in(parent).map_err(err)?;
    temp.write_all(content).map_err(err)?;
    temp.as_file().sync_all().map_err(err)?;
    folder(parent)?;
    if replace {
        temp.persist(path).map_err(err)?;
    } else {
        temp.persist_noclobber(path).map_err(err)?;
    }
    Ok(())
}

fn register(data: &Path, store: &str, body: Vec<u8>) -> Result<String, String> {
    let id = sha256_hex(&body);
    let record = subfolder(&data.canonicalize().map_err(err)?, store)?.join(&id);
    if !record.try_exists().map_err(err)? {
        write_fixed(&record, &body, false)?;
    }
    if read_fixed(&record, 131072)? != body {
        return Err("本机存储位置记录不一致。".into());
    }
    Ok(id)
}

fn resolve(data: &Path, store: &str, id: &str) -> Result<Vec<u8>, String> {
    if !valid_id(id) {
        return Err("存储位置标识无效。".into());
    }
    let dir = data.canonicalize().map_err(err)?.join(store);
    folder(&dir)?;
    let bytes = read_fixed(&dir.join(id), 131072)?;
    if sha256_hex(&bytes) != id {
        return Err("本机存储位置已被更改。".into());
    }
    Ok(bytes)
}

fn separate(path: &Path, project: Option<&Path>) -> Result<(), String> {
    if let Some(p) = project {
        let root = p.canonicalize().map_err(err)?;
        if path.starts_with(&root) || root.starts_with(path) {
            return Err("请让个人知识库和当前研究项目使用互不嵌套的目录。".into());
        }
    }
    if path.ancestors().any(|p| p.join("project.yaml").exists()) {
        return Err("知识库不能放在 Heron 项目内。".into());
    }
    Ok(())
}

fn paper_path(root: &Path, digest: &str) -> Result<PathBuf, String> {
    if !valid_id(digest) {
        return Err("原文标识无效。".into());
    }
    let papers = root.join("papers");
    folder(&papers)?;
    Ok(papers.join(format!("{digest}.pdf")))
}

fn verify_pdf(bytes: &[u8], digest: &str) -> Result<(), String> {
    if bytes.len() > PDF_LIMIT || !bytes.starts_with(b"%PDF-") || sha256_hex(bytes) != digest {
        return Err("原文版本不符、格式无效或大于 64 MiB。".into());
    }
    Ok(())
}
#[derive(serde::Deserialize, serde::Serialize)]
struct Enrollment {
    root: PathBuf,
    identity: String,
}

pub struct Library {
    id: String,
    root: PathBuf,
    identity: String,
}
fn check_index(content: &str) -> Result<(String, BTreeSet<String>), String> {
    if content.len() > INDEX_LIMIT {
        return Err("知识库索引超过 16 MiB。".into());
    }
    let value: Value = serde_json::from_str(content).map_err(err)?;
    let invalid = "知识库索引格式不正确。";
    let identity = value["identity"]
        .as_str()
        .filter(|s| valid_id(s))
        .ok_or(invalid)?;
    let papers = value["papers"].as_array().ok_or(invalid)?;
    let notes = value["notes"].as_object().ok_or(invalid)?;
    if value["version"] != 1 || !value["changes"].is_array() || papers.len() > 10000 {
        return Err(invalid.into());
    }
    let mut ids = BTreeSet::new();
    for item in papers {
        let id = item["id"].as_str().filter(|s| valid_id(s)).ok_or(invalid)?;
        if !ids.insert(id.to_owned()) || !item["title"].is_string() || !item["cards"].is_array() {
            return Err(invalid.into());
        }
    }
    if notes.keys().any(|k| !ids.contains(k)) {
        return Err(invalid.into());
    }
    Ok((identity.to_owned(), ids))
}

impl Library {
    pub fn enroll(
        data: &Path,
        project: Option<&Path>,
        chosen: &Path,
        create: Option<&str>,
    ) -> Result<LibraryIndex, String> {
        let parent = chosen.canonicalize().map_err(err)?;
        folder(&parent)?;
        let path = if let Some(name) = create {
            let name = name.trim();
            if name.is_empty()
                || name.chars().count() > 60
                || name
                    .chars()
                    .any(|c| !c.is_alphanumeric() && !matches!(c, '-' | '_' | ' '))
            {
                return Err(
                    "请填写 1 到 60 字的名称，仅使用文字、数字、空格、横线或下划线。".into(),
                );
            }
            let root = parent.join(format!("Heron-{name}"));
            separate(&root, project)?;
            fs::create_dir(&root).map_err(|e| {
                if e.kind() == std::io::ErrorKind::AlreadyExists {
                    "同名目录已存在，请另取名称或打开已有知识库。".to_string()
                } else {
                    err(e)
                }
            })?;
            folder(&root)?;
            fs::create_dir(root.join("papers")).map_err(err)?;
            let seed = format!("{:?}:{:?}", root, std::time::SystemTime::now());
            let content=json!({"version":1,"identity":sha256_hex(seed.as_bytes()),"papers":[],"notes":{},"changes":[]}).to_string();
            write_fixed(&root.join(INDEX), content.as_bytes(), false)?;
            root
        } else {
            parent
        };
        separate(&path, project)?;
        folder(&path.join("papers"))?;
        let content =
            String::from_utf8(read_fixed(&path.join(INDEX), INDEX_LIMIT)?).map_err(err)?;
        let (identity, _) = check_index(&content)?;
        let location = Enrollment {
            root: path,
            identity,
        };
        let id = register(data, STORE, serde_json::to_vec(&location).map_err(err)?)?;
        Self::connect(data, project, id)?.index()
    }

    pub fn connect(data: &Path, project: Option<&Path>, id: String) -> Result<Self, String> {
        let location: Enrollment =
            serde_json::from_slice(&resolve(data, STORE, &id)?).map_err(err)?;
        let Enrollment { root, identity } = location;
        separate(&root, project)?;
        folder(&root)?;
        Ok(Self { id, root, identity })
    }

    fn current(&self) -> Result<(LibraryIndex, BTreeSet<String>), String> {
        let bytes = read_fixed(&self.root.join(INDEX), INDEX_LIMIT)?;
        let content = String::from_utf8(bytes).map_err(err)?;
        let (token, ids) = check_index(&content)?;
        if token != self.identity {
            return Err("选定目录已更换知识库。请重新选择位置。".into());
        }
        Ok((
            LibraryIndex {
                id: self.id.clone(),
                path: display_path(&self.root),
                version: sha256_hex(content.as_bytes()),
                content,
            },
            ids,
        ))
    }
    pub fn index(&self) -> Result<LibraryIndex, String> {
        self.current().map(|p| p.0)
    }

    pub fn read_paper(&self, digest: &str) -> Result<Vec<u8>, String> {
        let (_, ids) = self.current()?;
        if !ids.contains(digest) {
            return Err("论文未加入此库。".into());
        }
        self.bytes(digest)
    }
    fn bytes(&self, digest: &str) -> Result<Vec<u8>, String> {
        let path = paper_path(&self.root, digest)?;
        let bytes = read_fixed(&path, PDF_LIMIT)?;
        verify_pdf(&bytes, digest)?;
        Ok(bytes)
    }
    pub fn stage(&self, digest: &str, bytes: &[u8]) -> Result<(), String> {
        self.index()?;
        let path = paper_path(&self.root, digest)?;
        verify_pdf(bytes, digest)?;
        if !path.try_exists().map_err(err)? {
            write_fixed(&path, bytes, false)?;
        }
        self.bytes(digest)?;
        Ok(())
    }
    pub fn publish(&self, data: &Path, expected: &str, next: &str) -> Result<bool, String> {
        let (identity, ids) = check_index(next)?;
        if identity != self.identity {
            return Err("保存的位置已改变。".into());
        }
        let lock_path = self.root.join(".heron-library.lock");
        let (lock, _) = open_lock_file(&lock_path).map_err(err)?;
        validate_handle(&lock, &lock_path, 0)?;
        lock.try_lock()
            .map_err(|_| "知识库正在写入，请稍后重试。")?;
        validate_handle(&lock, &lock_path, 0)?;
        let (current, before) = self.current()?;
        if current.version != expected {
            return Ok(false);
        }
        if !before.is_subset(&ids) {
            return Err("不能移除已有论文。".into());
        }
        let originals = |text: &str| -> Result<std::collections::BTreeMap<String, String>, String> {
            let body: Value = serde_json::from_str(text).map_err(err)?;
            let mut values = std::collections::BTreeMap::new();
            for p in body["papers"].as_array().ok_or("论文清单无效。")? {
                if let Some(key) = p.get("original") {
                    let token = key
                        .as_str()
                        .filter(|s| valid_id(s))
                        .ok_or("原文引用标识无效。")?;
                    values.insert(
                        p["id"].as_str().ok_or("论文标识无效。")?.to_string(),
                        token.to_string(),
                    );
                }
            }
            Ok(values)
        };
        let old = originals(&current.content)?;
        let new = originals(next)?;
        for id in &ids {
            if before.contains(id) && old.get(id) == new.get(id) {
                continue;
            }
            match new.get(id) {
                Some(key) => {
                    references::read(data, key, id)?;
                }
                None => {
                    self.bytes(id)?;
                }
            }
        }
        if self.index()?.version != expected {
            return Ok(false);
        }
        write_fixed(&self.root.join(INDEX), next.as_bytes(), true)?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const PDF: &[u8] = b"%PDF-1.7\nexample";
    fn add(index: &LibraryIndex, id: &str) -> Value {
        let mut v: Value = serde_json::from_str(&index.content).unwrap();
        v["papers"] = json!([{"id":id,"title":"Example","cards":[]}]);
        v
    }
    #[test]
    fn only_enrolled_roots_and_verified_immutable_pdfs_are_usable() {
        let base = tempfile::tempdir().unwrap();
        let root = base.path();
        let v = Library::enroll(root, None, root, Some("论文")).unwrap();
        let h = sha256_hex(PDF);
        let l = Library::connect(root, None, v.id.clone()).unwrap();
        assert!(Library::connect(root, None, "../".into()).is_err());
        assert!(l.read_paper(&h).is_err());
        let next = add(&v, &h).to_string();
        assert!(l.publish(root, &v.version, &next).is_err());
        assert!(l.stage(&h, b"%PDF-other").is_err());
        l.stage(&h, PDF).unwrap();
        assert!(l.read_paper(&h).is_err());
        assert!(l.publish(root, &v.version, &next).unwrap());
        assert!(!l.publish(root, &v.version, &next).unwrap());
        assert_eq!(l.read_paper(&h).unwrap(), PDF);
        let reopened = Library::enroll(root, None, &l.root, None).unwrap();
        assert_eq!(reopened.id, v.id);
        assert_ne!(reopened.version, v.version);
        assert!(l.publish(root, &reopened.version, &v.content).is_err());
        let p = paper_path(&l.root, &h).unwrap();
        fs::write(&p, b"%PDF-other").unwrap();
        assert!(l.read_paper(&h).is_err());
        assert!(l.stage(&h, PDF).is_err());
        assert_eq!(fs::read(p).unwrap(), b"%PDF-other");
    }
    #[test]
    fn copied_or_replaced_marks_and_overlapping_projects_do_not_rebind() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path();
        for name in ["", "..", "../out", "s/p", "out*"] {
            assert!(Library::enroll(root, None, root, Some(name)).is_err());
        }
        let a = Library::enroll(root, None, root, Some("A")).unwrap();
        let b = Library::enroll(root, None, root, Some("B")).unwrap();
        assert!(Library::enroll(root, None, root, Some("A")).is_err());
        assert!(Library::connect(root, Some(root), a.id.clone()).is_err());
        let l = Library::connect(root, None, a.id).unwrap();
        let lock = fs::File::create(l.root.join(".heron-library.lock")).unwrap();
        lock.try_lock().unwrap();
        assert!(l.publish(root, &a.version, &a.content).is_err());
        drop(lock);
        fs::write(l.root.join(INDEX), b.content).unwrap();
        assert!(l.index().is_err());
        assert!(l.stage(&sha256_hex(PDF), PDF).is_err());
        fs::write(root.join("project.yaml"), "").unwrap();
        assert!(Library::connect(root, None, b.id).is_err());
    }
    #[test]
    fn an_original_can_be_linked_without_copying_file_or_revealing_path() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path();
        let path = root.join("private-name.pdf");
        fs::write(&path, PDF).unwrap();
        let selected = references::enroll(root, &path, None).unwrap();
        let a = Library::enroll(root, None, root, Some("Linked")).unwrap();
        let l = Library::connect(root, None, a.id.clone()).unwrap();
        let mut next = add(&a, &selected.digest);
        next["papers"][0]["original"] = json!(selected.id);
        assert!(l.publish(root, &a.version, &next.to_string()).unwrap());
        assert!(!l.index().unwrap().content.contains("private-name.pdf"));
        assert_eq!(fs::read_dir(l.root.join("papers")).unwrap().count(), 0);
        let link = root.join("hard.pdf");
        fs::hard_link(&path, &link).unwrap();
        assert!(references::enroll(root, &link, None).is_err());
        assert!(references::read(root, &selected.id, &selected.digest).is_err());
    }
}
