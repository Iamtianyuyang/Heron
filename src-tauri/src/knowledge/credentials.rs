//! Explicit local credential selection. The renderer sees only its own
//! per-project nonce and the success flag, never a filename or credential.
use super::read_fixed;
use crate::state::display_path;
use heron_store::sha256_hex;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const DENIED: &str = "请重新选择项目外的独立密钥文本文件。";
struct Selection {
    project: PathBuf,
    session: String,
    location: PathBuf,
    digest: String,
}
#[derive(Default)]
pub(crate) struct Access(Mutex<Option<Selection>>);
fn read(path: &Path, root: &Path) -> Result<String, String> {
    if path.starts_with(root)
        || path.ancestors().skip(1).any(|dir| {
            dir.join("project.yaml").exists()
                || dir.join("heron-library.json").exists()
                || dir.join(".git").exists()
        })
        || display_path(path).starts_with(r"\\")
    {
        return Err(DENIED.into());
    }
    let bytes = read_fixed(path, 1024).map_err(|_| DENIED)?;
    let key = std::str::from_utf8(&bytes).map_err(|_| DENIED)?.trim();
    if !(20..=512).contains(&key.len())
        || !key.starts_with("sk-")
        || !key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
    {
        return Err(DENIED.into());
    }
    Ok(key.to_owned())
}
impl Access {
    pub fn select(&self, project: &Path, session: String, file: &Path) -> Result<(), String> {
        if session.len() != 36
            || !session.bytes().all(|c| c.is_ascii_hexdigit() || c == b'-')
            || !file.symlink_metadata().is_ok_and(|m| m.is_file())
            || display_path(file).starts_with(r"\\")
        {
            return Err(DENIED.into());
        }
        let location = file.canonicalize().map_err(|_| DENIED)?;
        let digest = sha256_hex(read(&location, project)?.as_bytes());
        *self.0.lock().map_err(|_| DENIED)? = Some(Selection {
            project: project.to_path_buf(),
            session,
            location,
            digest,
        });
        Ok(())
    }

    pub fn credential(&self, project: &Path, session: &str) -> Result<String, String> {
        let guard = self.0.lock().map_err(|_| DENIED)?;
        let s = guard
            .as_ref()
            .filter(|s| s.session == session && s.project == project)
            .ok_or(DENIED)?;
        let key = read(&s.location, project)?;
        if sha256_hex(key.as_bytes()) != s.digest {
            return Err(DENIED.into());
        }
        Ok(key)
    }
    pub fn forget(&self, session: &str) {
        if let Ok(mut active) = self.0.lock() {
            if active.as_ref().is_some_and(|s| s.session == session) {
                *active = None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    #[test]
    fn session_is_local_and_rejects_project_data_replacement_and_aliases() {
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path().canonicalize().unwrap();
        let path = base.join("test-only.txt");
        let root = base.join("example");
        fs::create_dir(&root).unwrap();
        let id = "0".repeat(36);
        let a = Access::default();
        let fixture = format!("sk-{}", "a".repeat(20));
        fs::write(&path, "invalid").unwrap();
        assert!(a.select(&root, id.clone(), &path).is_err());
        fs::write(&path, &fixture).unwrap();
        fs::write(root.join("embedded"), &fixture).unwrap();
        assert!(a.select(&root, id.clone(), &root.join("embedded")).is_err());
        a.select(&root, id.clone(), &path).unwrap();
        assert!(a.credential(&base, &id).is_err());
        assert!(a.credential(&root, "new").is_err());
        assert!(a.credential(&root, &id).is_ok());
        fs::write(&path, format!("{fixture}B")).unwrap();
        assert!(a.credential(&root, &id).is_err());
        a.select(&root, id.clone(), &path).unwrap();
        a.forget(&id);
        assert!(a.credential(&root, &id).is_err());
        fs::hard_link(&path, base.join("copy")).unwrap();
        assert!(a.select(&root, id, &path).is_err());
    }
}
