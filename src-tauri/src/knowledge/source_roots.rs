//! Read-only attachments for the file explorer. The catalogue is private to
//! this machine and this particular project directory. A project link alone
//! does not enroll a folder. The renderer never supplies an absolute source.
use super::{err, folder, read_fixed, sha256_hex, subfolder, valid_id, write_fixed};
use crate::state::display_path;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs::{self, File},
    path::{Path, PathBuf},
};

const STORE: &str = "source-folders";
const RECORD_LIMIT: usize = 256 * 1024;
const FILE_LIMIT: usize = 2 * 1024 * 1024;
const MAX_ROOTS: usize = 16;
const MAX_ENTRIES: usize = 2048;
const MAX_DEPTH: usize = 16;
const INVALID: &str = "外部目录不可用或已被替换。请重新选择并核对。";
const UNSUPPORTED: &str = "只支持引用目录内的普通源码与 Markdown 文件。";
const NO_GRANT: &str = "当前项目尚未关联此目录。请在「全部文件」中重新选择。";

#[derive(Serialize, specta::Type)]
pub struct SourceFolder {
    pub id: String,
    pub name: String,
    pub path: String,
    pub available: bool,
}

#[derive(Serialize, specta::Type)]
pub struct SourceEntry {
    pub name: String,
    pub directory: bool,
}

#[derive(Serialize, specta::Type)]
pub struct SourceListing {
    pub entries: Vec<SourceEntry>,
    pub truncated: bool,
}

#[derive(Serialize, specta::Type)]
pub struct SourceText {
    pub version: String,
    // An unchanged file returns only its digest.
    pub content: Option<String>,
}

#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Identity {
    path: PathBuf,
    device: u64,
    index: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    id: String,
    directory: Identity,
}

#[cfg(windows)]
fn special(meta: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    // Reparse point, offline and recall-on-open/data-access placeholders.
    meta.file_attributes() & (0x400 | 0x1000 | 0x40000 | 0x400000) != 0
}

#[cfg(not(windows))]
fn special(meta: &fs::Metadata) -> bool {
    meta.file_type().is_symlink()
}

fn exposed(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x06 != 0 {
            return false;
        }
    }
    !special(meta) && (meta.is_dir() || meta.is_file())
}

fn directory_handle(path: &Path) -> Result<File, String> {
    let mut opts = fs::OpenOptions::new();
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Query directory identity without following a reparse point. Do
        // not permit renaming this component during enumeration or a read.
        opts.access_mode(0)
            .share_mode(3)
            .custom_flags(0x0200_0000 | 0x0020_0000);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY | libc::O_NONBLOCK);
    }
    #[cfg(not(any(windows, unix)))]
    opts.read(true);
    let handle = opts.open(path).map_err(|_| INVALID)?;
    let meta = handle.metadata().map_err(|_| INVALID)?;
    if !meta.is_dir() || special(&meta) || path.canonicalize().map_err(|_| INVALID)? != path {
        return Err(INVALID.into());
    }
    Ok(handle)
}

fn identity(path: &Path) -> Result<Identity, String> {
    let file = directory_handle(path)?;
    let (device, index) = heron_exec::file_identity(&file).ok_or(INVALID)?;
    Ok(Identity {
        path: path.to_owned(),
        device,
        index,
    })
}

fn name_ok(name: &str) -> bool {
    if name.is_empty()
        || name.starts_with('.')
        || name.ends_with([' ', '.'])
        || name.len() > 255
        || name.chars().any(|c| {
            c.is_control()
                || "\\/:<>|\"?*".contains(c)
                || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
    {
        return false;
    }
    let lower = name.to_ascii_lowercase();
    let stem = lower.split('.').next().unwrap_or("").trim_end();
    !matches!(stem, "con" | "aux" | "nul" | "prn" | "conin$" | "conout$")
        && !((stem.starts_with("com") || stem.starts_with("lpt"))
            && stem.chars().count() == 4
            && stem.ends_with(|c: char| c.is_ascii_digit() || matches!(c, '¹' | '²' | '³')))
        && !matches!(
            lower.as_str(),
            "node_modules" | "target" | "dist" | "build" | "venv" | "__pycache__"
        )
}

fn source_name(name: &str) -> bool {
    let Some((_, ext)) = name.rsplit_once('.') else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "py" | "pyi"
            | "rs"
            | "c"
            | "h"
            | "cc"
            | "cpp"
            | "cxx"
            | "hpp"
            | "cu"
            | "cuh"
            | "go"
            | "java"
            | "js"
            | "mjs"
            | "ts"
            | "tsx"
            | "jsx"
            | "vue"
            | "jl"
            | "r"
            | "m"
            | "swift"
            | "kt"
            | "scala"
            | "cs"
            | "rb"
            | "sh"
            | "lua"
            | "md"
            | "markdown"
            | "tex"
            | "sql"
            | "css"
            | "html"
    )
}

// Only a local, explicitly chosen, non-overlapping directory may be enrolled.
fn checked_root(data: &Path, project: &Path, chosen: &Path) -> Result<Identity, String> {
    if !chosen.is_absolute()
        || chosen.parent().is_none()
        || !chosen
            .file_name()
            .and_then(|s| s.to_str())
            .is_some_and(name_ok)
        || chosen
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(INVALID.into());
    }
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        if !matches!(chosen.components().next(),Some(Component::Prefix(p)) if matches!(p.kind(),Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
        {
            return Err("只支持本机磁盘上的目录。".into());
        }
    }
    // Check ancestors before resolving, so a link to a readable folder
    // cannot be silently enrolled under its destination's name.
    let parents: Vec<_> = chosen
        .ancestors()
        .take_while(|p| p.parent().is_some())
        .collect();
    for path in parents.into_iter().rev() {
        if path.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
            matches!(
                n.to_ascii_lowercase().as_str(),
                ".git" | ".svn" | ".hg" | ".ssh" | ".gnupg" | ".aws"
            )
        }) {
            return Err(INVALID.into());
        }
        let meta = path.symlink_metadata().map_err(|_| INVALID)?;
        if !meta.is_dir() || special(&meta) || (chosen == path && !exposed(&meta)) {
            return Err(INVALID.into());
        }
    }
    let path = chosen.canonicalize().map_err(|_| INVALID)?;
    if path.to_str().is_none() || path.as_os_str().len() > 4096 {
        return Err(INVALID.into());
    }
    for reserved in [data, project] {
        if reserved.starts_with(&path) || path.starts_with(reserved) {
            return Err("外部目录不得与当前项目或应用数据目录重叠。".into());
        }
    }
    identity(&path)
}

fn digest(value: &impl Serialize) -> Result<String, String> {
    Ok(sha256_hex(&serde_json::to_vec(value).map_err(err)?))
}

pub struct Catalogue {
    data: PathBuf,
    project: Identity,
    slot: PathBuf,
    entries: Vec<Record>,
    version: String,
}

impl Catalogue {
    pub fn load(data: &Path, project: &Path) -> Result<Self, String> {
        let data = data.canonicalize().map_err(err)?;
        let project = identity(&project.canonicalize().map_err(err)?)?;
        let parent = data.join(STORE);
        let slot = parent.join(digest(&project)?);
        let entries: Vec<Record> = if parent.try_exists().map_err(err)? {
            folder(&parent)?;
            match slot.symlink_metadata() {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
                Err(e) => return Err(err(e)),
                Ok(_) => serde_json::from_slice(&read_fixed(&slot, RECORD_LIMIT)?)
                    .map_err(|_| "本机外部目录清单无法解析，未修改记录。")?,
            }
        } else {
            Vec::new()
        };
        let mut ids = BTreeSet::new();
        if entries.len() > MAX_ROOTS {
            return Err(INVALID.into());
        }
        for entry in &entries {
            if !ids.insert(&entry.id) || entry.id != digest(&(&project, &entry.directory))? {
                return Err(INVALID.into());
            }
        }
        Ok(Self {
            data,
            project,
            slot,
            version: digest(&entries)?,
            entries,
        })
    }

    fn save(&self) -> Result<(), String> {
        if identity(&self.project.path)? != self.project {
            return Err(INVALID.into());
        }
        let body = serde_json::to_vec(&self.entries).map_err(err)?;
        if body.len() > RECORD_LIMIT {
            return Err("目录清单过长。".into());
        }
        // project_transition serializes commands in this process. A second
        // Heron instance must not bring back a grant that was just removed.
        let store = subfolder(&self.data, STORE)?;
        let lock_path = store.join(".write.lock");
        let (lock, _) = super::open_lock_file(&lock_path).map_err(err)?;
        super::validate_handle(&lock, &lock_path, 0)?;
        lock.try_lock()
            .map_err(|_| "正在更新外部目录，请稍后重试。")?;
        super::validate_handle(&lock, &lock_path, 0)?;
        let latest = Self::load(&self.data, &self.project.path)?;
        if latest.project != self.project || latest.version != self.version {
            return Err("外部目录清单已变化，请刷新后再试。".into());
        }
        write_fixed(&self.slot, &body, true)
    }

    fn live(&self, record: &Record) -> bool {
        checked_root(&self.data, &self.project.path, &record.directory.path)
            .is_ok_and(|now| now == record.directory)
    }

    fn describe(&self, entry: &Record) -> SourceFolder {
        SourceFolder {
            id: entry.id.clone(),
            name: entry
                .directory
                .path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            path: display_path(&entry.directory.path),
            available: self.live(entry),
        }
    }

    pub fn list(&self) -> Vec<SourceFolder> {
        self.entries
            .iter()
            .map(|entry| self.describe(entry))
            .collect()
    }

    pub fn preview(&self, chosen: &Path) -> Result<SourceFolder, String> {
        let directory = checked_root(&self.data, &self.project.path, chosen)?;
        let id = digest(&(&self.project, &directory))?;
        Ok(self.describe(&Record { id, directory }))
    }

    pub fn enroll(mut self, chosen: &Path, expected: &str) -> Result<SourceFolder, String> {
        let directory = checked_root(&self.data, &self.project.path, chosen)?;
        let id = digest(&(&self.project, &directory))?;
        if id != expected {
            return Err(INVALID.into());
        }
        let record = Record { id, directory };
        let view = self.describe(&record);
        if !view.available {
            return Err(INVALID.into());
        }
        if !self.entries.iter().any(|e| e.id == record.id) {
            if self.entries.len() >= MAX_ROOTS {
                return Err("单个项目最多关联 16 个外部目录。".into());
            }
            self.entries.push(record);
            self.save()?;
        }
        Ok(view)
    }

    pub fn forget(mut self, id: &str) -> Result<(), String> {
        let before = self.entries.len();
        self.entries.retain(|entry| entry.id != id);
        if self.entries.len() != before {
            self.save()?;
        }
        Ok(())
    }

    // Keep every traversed directory open. Verify their identities again
    // before releasing any listing or file data to the renderer.
    fn within<T>(
        &self,
        id: &str,
        relative: &str,
        access: impl FnOnce(&Path) -> Result<T, String>,
    ) -> Result<T, String> {
        let entry = self
            .entries
            .iter()
            .find(|e| valid_id(id) && e.id == id)
            .ok_or(NO_GRANT)?;
        if !self.live(entry) || relative.len() > 2048 {
            return Err(INVALID.into());
        }
        let mut path = entry.directory.path.clone();
        let mut handles = vec![(path.clone(), directory_handle(&path)?)];
        if !relative.is_empty() {
            for part in relative.split('/') {
                if handles.len() > MAX_DEPTH || !name_ok(part) {
                    return Err(UNSUPPORTED.into());
                }
                path.push(part);
                let meta = path.symlink_metadata().map_err(|_| INVALID)?;
                if !meta.is_dir() || !exposed(&meta) {
                    return Err(INVALID.into());
                }
                handles.push((path.clone(), directory_handle(&path)?));
            }
        }
        let result = access(&path)?;
        for (check, handle) in &handles {
            let current = identity(check)?;
            if current.device != entry.directory.device
                || heron_exec::file_identity(handle) != Some((current.device, current.index))
            {
                return Err(INVALID.into());
            }
        }
        if !self.live(entry) {
            return Err(INVALID.into());
        }
        // Recheck authorization after potentially slow IO, before exposing bytes.
        let latest = Self::load(&self.data, &self.project.path)?;
        if latest.project != self.project || !latest.entries.iter().any(|record| record.id == id) {
            return Err(NO_GRANT.into());
        }
        Ok(result)
    }

    pub fn browse(&self, id: &str, relative: &str) -> Result<SourceListing, String> {
        self.within(id, relative, |path| {
            let mut entries = Vec::new();
            let mut truncated = false;
            let can_descend = relative.is_empty() || relative.split('/').count() < MAX_DEPTH;
            for (index, item) in fs::read_dir(path).map_err(|_| INVALID)?.enumerate() {
                if index >= MAX_ENTRIES {
                    truncated = true;
                    break;
                }
                let item = item.map_err(|_| INVALID)?;
                let Ok(name) = item.file_name().into_string() else {
                    continue;
                };
                if !name_ok(&name) {
                    continue;
                }
                if relative.len() + 1 + name.len() > 2048 {
                    truncated = true;
                    continue;
                }
                let Ok(meta) = item.path().symlink_metadata() else {
                    continue;
                };
                if !exposed(&meta) {
                    continue;
                }
                if meta.is_dir() {
                    if !can_descend {
                        truncated = true;
                        continue;
                    }
                } else if !source_name(&name) || meta.len() > FILE_LIMIT as u64 {
                    continue;
                }
                entries.push(SourceEntry {
                    name,
                    directory: meta.is_dir(),
                });
            }
            entries.sort_by_cached_key(|entry| (!entry.directory, entry.name.to_lowercase()));
            Ok(SourceListing { entries, truncated })
        })
    }

    pub fn read(
        &self,
        id: &str,
        relative: &str,
        known: Option<&str>,
    ) -> Result<SourceText, String> {
        if relative.starts_with('/') || relative.len() > 2048 {
            return Err(UNSUPPORTED.into());
        }
        let (directory, name) = relative.rsplit_once('/').unwrap_or(("", relative));
        if !name_ok(name) || !source_name(name) {
            return Err(UNSUPPORTED.into());
        }
        self.within(id, directory, |parent| {
            let path = parent.join(name);
            let meta = path
                .symlink_metadata()
                .map_err(|_| "找不到引用文件，请检查目录或重新选择。")?;
            if !meta.is_file() || !exposed(&meta) {
                return Err(UNSUPPORTED.into());
            }
            let bytes = read_fixed(&path, FILE_LIMIT)
                .map_err(|_| "仅可读取不超过 2 MiB 的独立普通文件，请检查文件大小和链接。")?;
            let version = sha256_hex(&bytes);
            if bytes.contains(&0) {
                return Err(UNSUPPORTED.into());
            }
            let text = String::from_utf8(bytes).map_err(|_| "外部源码应为 UTF-8 文本。")?;
            let content = (known != Some(&version)).then_some(text);
            Ok(SourceText { version, content })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Fixture {
        _tmp: tempfile::TempDir,
        project: PathBuf,
        data: PathBuf,
        external: PathBuf,
    }

    impl Fixture {
        fn new() -> Self {
            let tmp = tempfile::tempdir().unwrap();
            let root = tmp.path().canonicalize().unwrap();
            let project = root.join("my-project");
            let data = root.join("app-data");
            let external = root.join("作者的仓库");
            for path in [&project, &data, &external] {
                fs::create_dir(path).unwrap();
            }
            fs::create_dir(external.join("src")).unwrap();
            fs::write(external.join("src/model.py"), "noise = epsilon\n").unwrap();
            Self {
                _tmp: tmp,
                project,
                data,
                external,
            }
        }
        fn load(&self) -> Catalogue {
            Catalogue::load(&self.data, &self.project).unwrap()
        }
        fn add(&self) -> String {
            let preview = self.load().preview(&self.external).unwrap();
            self.load().enroll(&self.external, &preview.id).unwrap().id
        }
    }

    #[test]
    fn grants_are_scoped_and_reusable_after_explicit_reattachment() {
        let f = Fixture::new();
        assert!(f.load().list().is_empty());
        let preview = f.load().preview(&f.external).unwrap();
        assert!(f.load().read(&preview.id, "src/model.py", None).is_err());
        let id = f.add();
        assert_eq!(f.add(), id);
        let view = f.load().list();
        assert_eq!(view.len(), 1);
        assert!(view[0].available);
        assert_eq!(view[0].name, "作者的仓库");
        let other = f.project.with_file_name("other");
        fs::create_dir(&other).unwrap();
        let second = Catalogue::load(&f.data, &other).unwrap();
        assert!(second.list().is_empty());
        assert_ne!(second.preview(&f.external).unwrap().id, id);
        assert!(second.browse(&id, "src").is_err());
        assert!(second.enroll(&f.external, &id).is_err());
        f.load().forget(&id).unwrap();
        assert!(f.load().read(&id, "src/model.py", None).is_err());
        assert_eq!(fs::read_dir(&f.project).unwrap().count(), 0);
        assert_eq!(
            fs::read_to_string(f.external.join("src/model.py")).unwrap(),
            "noise = epsilon\n"
        );
        assert_eq!(f.add(), id);
    }

    #[test]
    fn a_stale_catalogue_cannot_read_or_restore_removed_grants() {
        let f = Fixture::new();
        let id = f.add();
        let stale = f.load();
        let next = f.external.with_file_name("another");
        fs::create_dir(&next).unwrap();
        let next_id = stale.preview(&next).unwrap().id;
        let delayed: Result<u8, _> = stale.within(&id, "", |_| {
            f.load().forget(&id)?;
            Ok(1)
        });
        assert_eq!(delayed.unwrap_err(), NO_GRANT);
        assert!(stale.browse(&id, "src").is_err());
        assert!(stale.read(&id, "src/model.py", None).is_err());
        assert!(stale.enroll(&next, &next_id).is_err());
        assert!(f.load().list().is_empty());
        f.load().enroll(&next, &next_id).unwrap();
        assert_eq!(f.load().list()[0].id, next_id);
    }

    #[test]
    fn changed_content_is_returned_only_when_needed() {
        let f = Fixture::new();
        let id = f.add();
        let view = f.load();
        assert_eq!(view.browse(&id, "").unwrap().entries[0].name, "src");
        assert_eq!(view.browse(&id, "src").unwrap().entries[0].name, "model.py");
        let before = view.read(&id, "src/model.py", None).unwrap();
        assert_eq!(before.content.as_deref(), Some("noise = epsilon\n"));
        assert!(view
            .read(&id, "src/model.py", Some(&before.version))
            .unwrap()
            .content
            .is_none());
        fs::write(f.external.join("src/model.py"), "noise = epsilon * 2\n").unwrap();
        let after = view
            .read(&id, "src/model.py", Some(&before.version))
            .unwrap();
        assert_ne!(before.version, after.version);
        assert_eq!(after.content.as_deref(), Some("noise = epsilon * 2\n"));
    }

    #[test]
    fn rejects_folder_replacement_and_recreated_project() {
        let f = Fixture::new();
        let id = f.add();
        let before = f.load();
        fs::rename(&f.external, f.external.with_file_name("old")).unwrap();
        fs::create_dir(&f.external).unwrap();
        fs::write(f.external.join("index.py"), "private\n").unwrap();
        assert!(before.read(&id, "index.py", None).is_err());
        assert!(!f.load().list()[0].available);
        assert!(f.load().enroll(&f.external, &id).is_err());
        let new_id = f.add();
        assert_ne!(id, new_id);
        let view = f.load();
        fs::rename(&f.project, f.project.with_file_name("prior-project")).unwrap();
        fs::create_dir(&f.project).unwrap();
        assert!(view.read(&new_id, "index.py", None).is_err());
        assert!(f.load().list().is_empty());
    }

    #[test]
    fn rejects_hidden_unbounded_or_unrelated_content() {
        let f = Fixture::new();
        let view = f.load();
        let nested = f.project.join("src");
        fs::create_dir(&nested).unwrap();
        for path in [&f.data, &f.project, &nested, f.external.parent().unwrap()] {
            assert!(view.preview(path).is_err());
        }
        for hidden in ["node_modules", ".git", "venv"] {
            fs::create_dir(f.external.join(hidden)).unwrap();
            fs::write(f.external.join(hidden).join("x.py"), "bad").unwrap();
        }
        let nested_git = f.external.join(".git").join("hooks");
        fs::create_dir(&nested_git).unwrap();
        assert!(view.preview(&nested_git).is_err());
        for ignored in [".ignore.py", "id_rsa", "entry.exe", "config.json"] {
            fs::write(f.external.join(ignored), "bad").unwrap();
        }
        fs::write(f.external.join("big.py"), vec![1u8; FILE_LIMIT + 1]).unwrap();
        let id = f.add();
        let view = f.load();
        assert_eq!(view.browse(&id, "").unwrap().entries.len(), 1);
        fs::write(f.external.join("binary.py"), [1, 0, 1]).unwrap();
        fs::write(f.external.join("bad.py"), [0xf0]).unwrap();
        fs::hard_link(f.external.join("src/model.py"), f.external.join("hard.py")).unwrap();
        for name in [
            "../other.py",
            "src/../../a.py",
            "/src/model.py",
            "src//model.py",
            "src/./model.py",
            "config.json",
            "a.py:more",
            "C:\\x.py",
            "con.py",
            ".ignore.py",
            "bad.py",
            "big.py",
            "binary.py",
            "node_modules/x.py",
            ".git/x.py",
            "venv/x.py",
            "src/model.py",
            "hard.py",
        ] {
            assert!(view.read(&id, name, None).is_err(), "{name}");
        }
        assert!(!name_ok("build"));
        assert!(!name_ok("NUL.txt"));
        assert!(!name_ok("COM¹.py"));
        assert!(view.browse(&id, "..").is_err());
        assert!(view.browse("?", "src").is_err());
        assert!(view.browse(&id, &"sub/".repeat(550)).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlink_components() {
        use std::os::unix::fs::symlink;
        let f = Fixture::new();
        let id = f.add();
        symlink(&f.project, f.external.join("sibling")).unwrap();
        symlink(f.external.join("src/model.py"), f.external.join("proxy.py")).unwrap();
        let view = f.load();
        assert!(view.browse(&id, "sibling").is_err());
        assert!(view.read(&id, "proxy.py", None).is_err());
        assert!(view.preview(&f.external.join("sibling")).is_err());
        assert_eq!(view.browse(&id, "").unwrap().entries.len(), 1);
    }
}
