use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use heron_domain::links::DRAWING_SCHEMA;
use heron_domain::{links_yaml, parse_links, parse_links_lenient, LinksFile, LINKS_PATH};
use serde::Serialize;
use sha2::{Digest, Sha256};

const MAX_LINKS_BYTES: u64 = 1024 * 1024;

#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct LinksView {
    pub path: String,
    pub exists: bool,
    pub hash: String,
    pub file: LinksFile,
    /// Chinese warnings for records skipped by the tolerant registry loader.
    pub warnings: Vec<String>,
    pub skipped_records: u32,
}

#[cfg(test)]
pub fn links_path(root: &Path) -> PathBuf {
    root.join(LINKS_PATH)
}

pub fn load(root: &Path) -> Result<LinksView, String> {
    let root = root
        .canonicalize()
        .map_err(|error| format!("cannot resolve project root: {error}"))?;
    let path = registry_path(&root)?;
    let relative = LINKS_PATH.to_string();
    if !path.exists() {
        return Ok(LinksView {
            path: relative,
            exists: false,
            hash: String::new(),
            file: LinksFile::default(),
            warnings: Vec::new(),
            skipped_records: 0,
        });
    }
    let metadata = fs::metadata(&path).map_err(|error| error.to_string())?;
    if !metadata.is_file() {
        return Err("theory/links.yaml is not a regular file".to_string());
    }
    if metadata.len() > MAX_LINKS_BYTES {
        return Err("theory/links.yaml is larger than 1 MiB".to_string());
    }
    let registry = fs::File::open(&path).map_err(|error| error.to_string())?;
    let mut bytes = Vec::new();
    registry
        .take(MAX_LINKS_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    if bytes.len() as u64 > MAX_LINKS_BYTES {
        return Err("theory/links.yaml is larger than 1 MiB".to_string());
    }
    let text = String::from_utf8(bytes.clone())
        .map_err(|_| "theory/links.yaml is not valid UTF-8".to_string())?;
    let (file, warnings, skipped) = parse_links_lenient(&text)?;
    Ok(LinksView {
        path: relative,
        exists: true,
        hash: hash_bytes(&bytes),
        file,
        warnings,
        // Each record occupies at least one byte within the 1 MiB file limit.
        skipped_records: skipped as u32,
    })
}

pub fn save(
    root: &Path,
    file: LinksFile,
    expected_hash: Option<String>,
) -> Result<LinksView, String> {
    let root = root
        .canonicalize()
        .map_err(|error| format!("cannot resolve project root: {error}"))?;
    let theory = root.join("theory");
    if !theory.exists() {
        fs::create_dir_all(&theory).map_err(|error| write_error(error, &theory))?;
    }
    let theory = theory
        .canonicalize()
        .map_err(|error| format!("cannot resolve theory directory: {error}"))?;
    if !theory.starts_with(&root) {
        return Err("theory/ does not stay inside the project".to_string());
    }
    let path = theory.join("links.yaml");
    if path.exists() {
        let resolved = path
            .canonicalize()
            .map_err(|error| format!("cannot resolve theory/links.yaml: {error}"))?;
        if !resolved.starts_with(&root) {
            return Err("theory/links.yaml does not stay inside the project".to_string());
        }
    }
    let exists = path.exists();
    let current = exists
        .then(|| fs::read(&path).map_err(|error| error.to_string()))
        .transpose()?;
    let current_hash = current.as_deref().map(hash_bytes);
    match (exists, expected_hash.as_deref()) {
        (true, Some(expected)) if current_hash.as_deref() != Some(expected) => {
            return Err(
                "theory/links.yaml changed outside Heron; reload before saving".to_string(),
            );
        }
        (true, None) => {
            return Err("theory/links.yaml already exists; load it before saving".to_string());
        }
        (false, Some(_)) => {
            return Err("theory/links.yaml was removed outside Heron".to_string());
        }
        _ => {}
    }
    let mut preserve = false;
    if let Some(bytes) = current.as_deref() {
        let text = std::str::from_utf8(bytes)
            .map_err(|_| "请修复 theory/links.yaml 的 UTF-8 编码后再保存。".to_string())?;
        match parse_links(text) {
            Ok(previous) => {
                preserve =
                    previous.schema < DRAWING_SCHEMA && file.canonical_schema() == DRAWING_SCHEMA;
            }
            Err(error) => {
                let detail = match parse_links_lenient(text) {
                    Ok((_, warnings, _)) => warnings.into_iter().next().unwrap_or(error),
                    Err(detail) => detail,
                };
                return Err(format!("无法保存。请修复无效记录并重新读取。{detail}"));
            }
        }
    }
    let text = links_yaml(&file)?;
    if text.len() as u64 > MAX_LINKS_BYTES {
        return Err(format!(
            "关联文件超过 1 MiB 上限（当前 {} 字节），未保存；请减少笔记或代码片段后重试。",
            text.len()
        ));
    }
    let parent = path
        .parent()
        .ok_or_else(|| "theory/links.yaml has no parent directory".to_string())?;
    fs::create_dir_all(parent).map_err(|error| write_error(error, parent))?;
    let mut temp =
        tempfile::NamedTempFile::new_in(parent).map_err(|error| write_error(error, parent))?;
    temp.write_all(text.as_bytes())
        .map_err(|error| write_error(error, parent))?;
    temp.as_file()
        .sync_all()
        .map_err(|error| write_error(error, parent))?;
    if preserve {
        if let Some(bytes) = &current {
            preserve_before_drawing(parent, bytes)?;
            if fs::read(&path).map_err(|error| error.to_string())? != *bytes {
                return Err(
                    "theory/links.yaml changed outside Heron; reload before saving".to_string(),
                );
            }
        }
    }
    temp.persist(&path)
        .map_err(|error| write_error(error.error, &path))?;
    load(&root)
}

// Keep the original bytes (including comments and line endings) before a first
// drawing edit. An unrelated file at the backup path must never be overwritten.
fn preserve_before_drawing(parent: &Path, bytes: &[u8]) -> Result<(), String> {
    let fingerprint = hash_bytes(bytes);
    let backup = parent.join(format!(".links.pre-v4-{}.bak", &fingerprint[7..23]));
    let mut copy = tempfile::NamedTempFile::new_in(parent).map_err(|e| write_error(e, parent))?;
    copy.write_all(bytes).map_err(|e| write_error(e, parent))?;
    copy.as_file()
        .sync_all()
        .map_err(|e| write_error(e, parent))?;
    match copy.persist_noclobber(&backup) {
        Ok(_) => Ok(()),
        Err(error) => {
            if let Ok(meta) = fs::symlink_metadata(&backup) {
                if meta.file_type().is_file()
                    && meta.len() == bytes.len() as u64
                    && fs::read(&backup).is_ok_and(|saved| saved == bytes)
                {
                    return Ok(());
                }
            }
            Err(write_error(error.error, &backup))
        }
    }
}

fn registry_path(root: &Path) -> Result<PathBuf, String> {
    let path = root.join(LINKS_PATH);
    if !path.exists() {
        return Ok(path);
    }
    let resolved = path
        .canonicalize()
        .map_err(|error| format!("cannot resolve theory/links.yaml: {error}"))?;
    if !resolved.starts_with(root) {
        return Err("theory/links.yaml does not stay inside the project".to_string());
    }
    Ok(resolved)
}

fn hash_bytes(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    format!("sha256:{:x}", hasher.finalize())
}

fn write_error(error: std::io::Error, path: &Path) -> String {
    let detail = format!("cannot write {}: {error}", path.display());
    if error.kind() == std::io::ErrorKind::PermissionDenied {
        format!("项目为只读，无法保存关联；请检查目录权限。{detail}")
    } else {
        detail
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use heron_domain::{CodeAnchor, Link, QuoteAnchor, TheoryAnchor};
    use tempfile::tempdir;

    fn file() -> LinksFile {
        LinksFile {
            schema: 1,
            regions: Vec::new(),
            code_blocks: Vec::new(),
            evidence: Vec::new(),
            links: vec![Link {
                id: "lnk_one".to_string(),
                region_id: None,
                role: Default::default(),
                theory: TheoryAnchor {
                    path: "theory/ddpm.md".to_string(),
                    heading: vec!["Training".to_string()],
                    quote: QuoteAnchor {
                        text: "noise prediction".to_string(),
                        prefix: String::new(),
                        suffix: String::new(),
                        ordinal: 1,
                        hash: "sha256:cccc".to_string(),
                    },
                },
                code: CodeAnchor {
                    path: "code/ddpm.py".to_string(),
                    symbol: None,
                    language: Some("python".to_string()),
                    start: 10,
                    end: 12,
                    start_column: None,
                    end_column: None,
                    snippet: String::new(),
                    hash: "sha256:dddd".to_string(),
                },
                note: String::new(),
                source: Default::default(),
                review: Default::default(),
                muted: false,
                created_at: String::new(),
                updated_at: String::new(),
            }],
            frame_ports: Vec::new(),
            port_bindings: Vec::new(),
        }
    }

    fn oversized_file() -> LinksFile {
        let mut file = file();
        let base = file.links[0].clone();
        file.links = (0..200)
            .map(|index| {
                let mut link = base.clone();
                link.id = format!("lnk_{index}");
                link.code.hash = format!("sha256:{index:04x}");
                link.theory.quote.text = "x".repeat(8192);
                link
            })
            .collect();
        file
    }

    #[test]
    fn loads_an_absent_file_as_empty() {
        let root = tempdir().unwrap();
        let view = load(root.path()).unwrap();
        assert!(!view.exists);
        assert!(view.file.links.is_empty());
    }

    #[test]
    fn loads_legacy_schemas_without_rewriting_and_saves_schema_three() {
        for schema in [1, 2] {
            let root = tempdir().unwrap();
            let path = links_path(root.path());
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            let legacy = format!("schema: {schema}\nlinks: []\n");
            fs::write(&path, &legacy).unwrap();
            let loaded = load(root.path()).unwrap();
            assert_eq!(loaded.file.schema, 3);
            assert_eq!(fs::read_to_string(&path).unwrap(), legacy);
            let saved = save(root.path(), loaded.file, Some(loaded.hash)).unwrap();
            assert_eq!(saved.file.schema, 3);
            assert!(fs::read_to_string(&path)
                .unwrap()
                .starts_with("schema: 3\n"));
        }
    }

    #[test]
    fn backs_up_exact_legacy_bytes_once_on_the_first_drawing_write() {
        let root = tempdir().unwrap();
        let path = links_path(root.path());
        let parent = path.parent().unwrap();
        fs::create_dir_all(parent).unwrap();
        let original = b"# custom comment\r\nschema: 3\r\nlinks: []\r\n";
        fs::write(&path, original).unwrap();
        let view = load(root.path()).unwrap();
        assert_eq!(fs::read_dir(parent).unwrap().count(), 1);
        let mut next = view.file;
        next.code_blocks.push(heron_domain::links::CodeBlock {
            id: "new".into(),
            color: 1,
            code: file().links[0].code.clone(),
        });
        let backup = parent.join(format!(".links.pre-v4-{}.bak", &view.hash[7..23]));
        let saved = save(root.path(), next, Some(view.hash)).unwrap();
        assert_eq!(saved.file.schema, 4);
        assert_eq!(fs::read(&backup).unwrap(), original);
        save(root.path(), saved.file, Some(saved.hash)).unwrap();
        assert_eq!(fs::read_dir(parent).unwrap().count(), 2);
        preserve_before_drawing(parent, original).unwrap();
        fs::write(&backup, "external file").unwrap();
        assert!(preserve_before_drawing(parent, original).is_err());
        assert_eq!(fs::read_to_string(backup).unwrap(), "external file");
    }

    #[test]
    fn saves_and_reloads_with_conflict_detection() {
        let root = tempdir().unwrap();
        let first = save(root.path(), file(), None).unwrap();
        assert!(first.exists);
        let second = save(root.path(), first.file.clone(), Some(first.hash.clone())).unwrap();
        assert_eq!(second.file, first.file);
        assert!(save(
            root.path(),
            first.file.clone(),
            Some("sha256:stale".to_string())
        )
        .is_err());
        assert!(save(root.path(), first.file.clone(), None).is_err());
    }

    #[test]
    fn reports_a_removed_file_as_conflict() {
        let root = tempdir().unwrap();
        let first = save(root.path(), file(), None).unwrap();
        fs::remove_file(links_path(root.path())).unwrap();
        assert!(save(root.path(), first.file, Some(first.hash)).is_err());
    }

    #[test]
    fn rejects_invalid_yaml_without_writing() {
        let root = tempdir().unwrap();
        fs::create_dir_all(root.path().join("theory")).unwrap();
        fs::write(links_path(root.path()), "schema: 99\n").unwrap();
        assert!(load(root.path()).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn rejects_a_symlinked_registry_outside_the_project() {
        use std::os::unix::fs::symlink;
        let root = tempdir().unwrap();
        let theory = root.path().join("theory");
        fs::create_dir_all(&theory).unwrap();
        let outside = tempdir().unwrap();
        let target = outside.path().join("links.yaml");
        fs::write(&target, "schema: 1\n").unwrap();
        symlink(&target, theory.join("links.yaml")).unwrap();
        assert!(load(root.path())
            .unwrap_err()
            .contains("inside the project"));
    }

    #[test]
    fn loads_readable_regions_when_one_label_is_invalid() {
        let root = tempdir().unwrap();
        fs::create_dir_all(root.path().join("theory")).unwrap();
        let bad_label = "长".repeat(70);
        let yaml = format!(
            "schema: 3\nregions:\n  - id: reg_ok\n    theory:\n      path: theory/ddpm.md\n      start: {{ text: a, hash: sha256:aaaa }}\n      end: {{ text: b, hash: sha256:bbbb }}\n    kind: definition\n    label: ok\n    summary: ''\n    source: user\n    review: confirmed\n  - id: reg_bad\n    theory:\n      path: theory/ddpm.md\n      start: {{ text: a, hash: sha256:aaaa }}\n      end: {{ text: b, hash: sha256:bbbb }}\n    kind: definition\n    label: '{bad_label}'\n    summary: ''\n    source: user\n    review: confirmed\nlinks: []\n"
        );
        fs::write(links_path(root.path()), yaml).unwrap();

        let view = load(root.path()).unwrap();
        assert_eq!(view.file.regions.len(), 1);
        assert_eq!(view.file.regions[0].id, "reg_ok");
        assert_eq!(view.warnings.len(), 1);
        assert!(view.warnings[0].contains("theory/links.yaml"));
        assert!(view.warnings[0].contains("label"));
        assert!(view.warnings[0].contains("reg_bad"));
        let original = fs::read(links_path(root.path())).unwrap();
        let error = save(root.path(), view.file, Some(view.hash)).unwrap_err();
        assert!(error.contains("无效记录"));
        assert_eq!(fs::read(links_path(root.path())).unwrap(), original);
    }

    #[test]
    fn rejects_a_stale_hash_before_reporting_a_repair() {
        let root = tempdir().unwrap();
        fs::create_dir_all(root.path().join("theory")).unwrap();
        let yaml = "schema: 3\nregions:\n  - id: reg_bad\n    theory:\n      path: theory/ddpm.md\n      start: { text: a, hash: sha256:aaaa }\n      end: { text: b, hash: sha256:bbbb }\n    kind: definition\n    label: bad\n    summary: ''\n    source: user\n    review: confirmed\nlinks: []\n";
        fs::write(links_path(root.path()), yaml).unwrap();
        let view = load(root.path()).unwrap();
        let original = fs::read(links_path(root.path())).unwrap();
        let error = save(root.path(), view.file, Some("sha256:stale".to_string())).unwrap_err();
        assert!(error.contains("changed outside Heron"), "{error}");
        assert_eq!(fs::read(links_path(root.path())).unwrap(), original);
    }

    #[test]
    fn save_error_names_a_malformed_record_and_keeps_the_file() {
        let root = tempdir().unwrap();
        fs::create_dir_all(root.path().join("theory")).unwrap();
        let yaml = "schema: 3\nregions:\n  - id: reg_ok\n    theory:\n      path: theory/ddpm.md\n      start: { text: a, hash: sha256:aaaa }\n      end: { text: b, hash: sha256:bbbb }\n    kind: definition\n    label: ok\n    summary: ''\n    source: user\n    review: confirmed\nlinks:\n  - id: broken\n    code: 123\n";
        fs::write(links_path(root.path()), yaml).unwrap();
        let view = load(root.path()).unwrap();
        assert_eq!(view.file.regions.len(), 1);
        assert!(view.warnings[0].contains("links[0]"));
        let original = fs::read(links_path(root.path())).unwrap();
        let error = save(root.path(), view.file, Some(view.hash)).unwrap_err();
        assert!(error.contains("links[0]"), "{error}");
        assert_eq!(fs::read(links_path(root.path())).unwrap(), original);
    }

    #[test]
    fn save_error_names_a_parent_cycle_and_keeps_the_file() {
        let root = tempdir().unwrap();
        fs::create_dir_all(root.path().join("theory")).unwrap();
        let yaml = "schema: 3\nregions:\n  - id: reg_a\n    parent_id: reg_b\n    theory:\n      path: theory/ddpm.md\n      start: { text: a, hash: sha256:aaaa }\n      end: { text: b, hash: sha256:bbbb }\n    kind: definition\n    label: a\n    summary: ''\n    source: user\n    review: confirmed\n  - id: reg_b\n    parent_id: reg_a\n    theory:\n      path: theory/ddpm.md\n      start: { text: a, hash: sha256:aaaa }\n      end: { text: b, hash: sha256:bbbb }\n    kind: definition\n    label: b\n    summary: ''\n    source: user\n    review: confirmed\nlinks: []\n";
        fs::write(links_path(root.path()), yaml).unwrap();
        let view = load(root.path()).unwrap();
        assert!(view.file.regions.is_empty());
        let original = fs::read(links_path(root.path())).unwrap();
        let error = save(root.path(), view.file, Some(view.hash)).unwrap_err();
        assert!(
            error.contains("parent_id") && error.contains("循环"),
            "{error}"
        );
        assert_eq!(fs::read(links_path(root.path())).unwrap(), original);
    }

    #[test]
    fn refuses_to_save_a_registry_over_the_limit() {
        let root = tempdir().unwrap();
        let path = links_path(root.path());
        let error = save(root.path(), oversized_file(), None).unwrap_err();
        assert!(error.contains("1 MiB"), "{error}");
        assert!(
            !path.exists(),
            "the oversized registry was written to disk after: {error}"
        );
    }

    #[test]
    fn rejects_a_registry_that_grows_past_the_limit_before_reading() {
        let root = tempdir().unwrap();
        let theory = root.path().join("theory");
        fs::create_dir_all(&theory).unwrap();
        let path = links_path(root.path());
        fs::write(&path, "schema: 3\nlinks: []\n").unwrap();
        fs::write(&path, vec![b'x'; (MAX_LINKS_BYTES + 1) as usize]).unwrap();
        let error = load(root.path()).unwrap_err();
        assert!(error.contains("larger than 1 MiB"), "{error}");
    }

    #[cfg(unix)]
    #[test]
    fn rejects_a_non_regular_registry_file() {
        use std::ffi::CString;
        use std::os::unix::ffi::OsStrExt;

        let root = tempdir().unwrap();
        let theory = root.path().join("theory");
        fs::create_dir_all(&theory).unwrap();
        let path = links_path(root.path());
        let c_path = CString::new(path.as_os_str().as_bytes()).unwrap();
        let created = unsafe { libc::mkfifo(c_path.as_ptr(), 0o600) };
        assert_eq!(
            created,
            0,
            "mkfifo failed: {}",
            std::io::Error::last_os_error()
        );
        let error = load(root.path()).unwrap_err();
        assert!(error.contains("not a regular file"), "{error}");
    }

    #[cfg(unix)]
    #[test]
    fn reports_read_only_projects() {
        use std::os::unix::fs::PermissionsExt;
        let root = tempdir().unwrap();
        let theory = root.path().join("theory");
        fs::create_dir_all(&theory).unwrap();
        let original = fs::metadata(&theory).unwrap().permissions();
        fs::set_permissions(&theory, fs::Permissions::from_mode(0o555)).unwrap();
        let result = save(root.path(), file(), None);
        fs::set_permissions(&theory, original).unwrap();
        assert!(result.unwrap_err().contains("只读"));
    }
}
