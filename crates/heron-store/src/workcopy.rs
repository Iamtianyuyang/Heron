//! Local research copies. Walk before creating the destination. Never execute
//! repository hooks or follow links. Publish the manifest last so incomplete
//! project copies are not mistaken for complete Heron projects.
pub mod checkout;
pub mod snapshot;

use heron_domain::exclusions::is_runtime_dir;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

const LIMIT: u64 = 256 * 1024 * 1024;
const FILE_LIMIT: u64 = 64 * 1024 * 1024;

fn component(name: &str) -> bool {
    let base = name
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_uppercase();
    !name.is_empty()
        && !name.starts_with('.')
        && !name.ends_with([' ', '.'])
        && !name
            .chars()
            .any(|c| c.is_control() || r#"\/<>:"|?*"#.contains(c))
        && !matches!(
            base.as_str(),
            "NUL" | "CON" | "PRN" | "AUX" | "CONIN$" | "CONOUT$"
        )
        && !["COM", "LPT"].iter().any(|s| {
            base.strip_prefix(s)
                .is_some_and(|x| x.len() == 1 && x.as_bytes()[0].is_ascii_digit())
        })
}

fn err(e: std::io::Error) -> String {
    e.to_string()
}

#[derive(Default)]
struct Plan {
    files: Vec<(PathBuf, Vec<u8>)>,
    dirs: Vec<PathBuf>,
    total: u64,
}

impl Plan {
    fn scan(&mut self, root: &Path, rel: &Path, snapshot: bool) -> Result<(), String> {
        if rel.components().count() > 40 {
            return Err("子目录超过 40 层。".into());
        }
        for entry in fs::read_dir(root.join(rel)).map_err(err)? {
            let entry = entry.map_err(err)?;
            let name = entry.file_name();
            let part = name.to_str().ok_or("存在无法显示的文件名。")?;
            if (snapshot
                && part.eq_ignore_ascii_case("links.yaml")
                && rel.as_os_str().eq_ignore_ascii_case("theory"))
                || part.starts_with('.')
                || is_runtime_dir(&name)
                || matches!(part, "dist" | "build" | "__MACOSX")
            {
                continue;
            }
            if !component(part) || self.files.len() + self.dirs.len() >= 10000 {
                return Err("存在不兼容的文件名或项目超过 10000 项。".into());
            }
            let next = rel.join(&name);
            let path = root.join(&next);
            let meta = path.symlink_metadata().map_err(err)?;
            if meta.is_symlink() || path.canonicalize().map_err(err)? != path {
                return Err(format!("无法复制链接或重定向路径：{}", next.display()));
            }
            if meta.is_dir() {
                self.dirs.push(next.clone());
                self.scan(root, &next, snapshot)?;
            } else {
                if !meta.is_file() || meta.len() > FILE_LIMIT || self.total + meta.len() > LIMIT {
                    return Err(
                        "仅支持普通文件，每个文件不超过 64 MiB，整个副本不超过 256 MiB。".into(),
                    );
                }
                let mut bytes = Vec::new();
                fs::File::open(path)
                    .map_err(err)?
                    .take(meta.len() + 1)
                    .read_to_end(&mut bytes)
                    .map_err(err)?;
                if bytes.len() as u64 != meta.len() {
                    return Err("复制时文件长度改变，请重试。".into());
                }
                self.total += meta.len();
                self.files.push((next, bytes));
            }
        }
        Ok(())
    }
}

pub fn create(
    source: &Path,
    parent: &Path,
    name: &str,
    project: bool,
    replacement: Option<(&str, &str)>,
) -> Result<PathBuf, String> {
    if !component(name) || name.chars().count() > 80 {
        return Err("请填写 1 到 80 字的有效副本名称。".into());
    }
    let source = source.canonicalize().map_err(err)?;
    let parent = parent.canonicalize().map_err(err)?;
    let dest = parent.join(name);
    if parent.starts_with(&source) || dest.try_exists().map_err(err)? {
        return Err("请使用源文件夹外的新目录，不能覆盖或嵌套。".into());
    }
    let mut plan = Plan::default();
    plan.scan(&source, Path::new(""), false)?;
    if plan.files.is_empty() {
        return Err("没有可复制的文件。".into());
    }
    if project {
        if !plan
            .files
            .iter()
            .any(|(p, _)| p == Path::new("project.yaml"))
        {
            return Err("缺少项目清单。".into());
        }
        plan.files
            .sort_by_key(|(p, _)| p == Path::new("project.yaml"));
    }
    if let Some((path, body)) = replacement {
        if !project
            || !heron_domain::is_safe_relative(path)
            || body.len() > 2 * 1024 * 1024
            || path.eq_ignore_ascii_case("project.yaml")
            || path.eq_ignore_ascii_case("theory/links.yaml")
            || path.split('/').any(|s| !component(s))
        {
            return Err("无法在副本中还原这个文件。".into());
        }
        let (_, bytes) = plan
            .files
            .iter_mut()
            .find(|(p, _)| p == Path::new(path))
            .ok_or("快照源码不在当前文件树中。")?;
        if std::str::from_utf8(bytes).is_err()
            || bytes.contains(&0)
            || body.contains('\0')
            || plan.total - bytes.len() as u64 + body.len() as u64 > LIMIT
        {
            return Err("只支持还原 UTF-8 源码。".into());
        }
        *bytes = body.as_bytes().to_vec();
    }
    publish(dest, plan)
}

/// Materialize only validated, bounded text under a fresh, non-overwriting
/// directory. The caller provides bytes from the trusted sidecar, never a
/// renderer-controlled destination or filesystem path.
pub fn create_source(
    root: &Path,
    name: &str,
    files: Vec<(String, String)>,
) -> Result<PathBuf, String> {
    use std::collections::BTreeMap;
    if !component(name) || name.len() > 160 || files.is_empty() || files.len() > 10000 {
        return Err("请检查仓库名称或文件数量。".into());
    }
    let mut paths: BTreeMap<String, (PathBuf, bool)> = BTreeMap::new();
    let mut plan = Plan::default();
    for (rel, text) in files {
        plan.total += text.len() as u64;
        if rel.len() > 1024
            || rel.split('/').count() > 40
            || text.len() > 2 * 1024 * 1024
            || text.contains('\0')
            || plan.total > 16 * 1024 * 1024
        {
            return Err("请检查源码大小或目录深度。".into());
        }
        let mut path = PathBuf::new();
        let mut parts = rel.split('/').peekable();
        while let Some(part) = parts.next() {
            if !component(part)
                || is_runtime_dir(std::ffi::OsStr::new(part))
                || part.contains('~')
                || ["com", "lpt"].iter().any(|prefix| {
                    part.to_ascii_lowercase()
                        .strip_prefix(prefix)
                        .is_some_and(|v| v.starts_with(['¹', '²', '³']))
                })
            {
                return Err(format!("不兼容的源码文件名：{rel}"));
            }
            path.push(part);
            let dir = parts.peek().is_some();
            let key = path.to_string_lossy().to_uppercase();
            if let Some((existing, is_dir)) = paths.get(&key) {
                if !dir || !*is_dir || existing != &path {
                    return Err(format!("源码路径冲突：{rel}"));
                }
            } else {
                if paths.len() >= 10000 {
                    return Err("仓库超过 10000 项。".into());
                }
                paths.insert(key, (path.clone(), dir));
                if dir {
                    plan.dirs.push(path.clone());
                }
            }
        }
        plan.files.push((path, text.into_bytes()));
    }
    let code = source_parent(root)?;
    publish(code.join(name), plan)
}

pub fn source_parent(root: &Path) -> Result<PathBuf, String> {
    let code = root.canonicalize().map_err(err)?.join("code");
    if let Err(e) = fs::create_dir(&code) {
        if e.kind() != std::io::ErrorKind::AlreadyExists {
            return Err(err(e));
        }
    }
    if !code.symlink_metadata().is_ok_and(|m| m.is_dir())
        || code.canonicalize().map_err(err)? != code
    {
        return Err("请使用项目内的真实 code 目录。".into());
    }
    Ok(code)
}

fn publish(dest: PathBuf, plan: Plan) -> Result<PathBuf, String> {
    publish_files(&dest, &plan.dirs, &plan.files)?;
    Ok(dest)
}

fn publish_file(dest: &Path, path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let path = dest.join(path);
    if path.parent().unwrap().canonicalize()? != path.parent().unwrap() {
        return Err(std::io::Error::other("目标目录已变化"));
    }
    let mut file = fs::File::create_new(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

fn publish_files(
    dest: &Path,
    dirs: &[PathBuf],
    files: &[(PathBuf, Vec<u8>)],
) -> Result<(), String> {
    fs::create_dir(dest).map_err(|error| {
        if error.kind() == std::io::ErrorKind::AlreadyExists {
            "同名目录已存在，未覆盖原有文件。".to_string()
        } else {
            err(error)
        }
    })?;
    let create = || -> std::io::Result<()> {
        for dir in dirs {
            let path = dest.join(dir);
            if path.parent().unwrap().canonicalize()? != path.parent().unwrap() {
                return Err(std::io::Error::other("目标目录已变化"));
            }
            fs::create_dir(path)?;
        }
        for (path, bytes) in files {
            publish_file(dest, path, bytes)?;
        }
        Ok(())
    };
    create().map_err(|e| format!("副本未完成，已保留 {} 供核对：{e}", dest.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn source_copy_validates_every_entry_before_publication() {
        let base = tempfile::tempdir().unwrap();
        let files = |name: &str| {
            vec![
                ("src/app.py".into(), "original".into()),
                (name.into(), "next".into()),
            ]
        };
        for path in [
            "../outside.py",
            "a//b.py",
            "NUL.txt",
            "src/app.py",
            "SRC/app.py",
            "src/app.py/more.py",
            "lib/.git/hooks",
            "C:/demo.py",
            "nested/LPT¹.txt",
            "test\\evil.py",
            "src",
        ] {
            assert!(
                create_source(base.path(), "trial", files(path)).is_err(),
                "{path}"
            );
            assert!(!base.path().join("code/trial").exists());
        }
        let dest = create_source(base.path(), "trial", files("docs/readme.md")).unwrap();
        assert!(create_source(base.path(), "trial", files("z.py")).is_err());
        assert_eq!(
            fs::read_to_string(dest.join("src/app.py")).unwrap(),
            "original"
        );
        assert!(!dest.join("z.py").exists());
    }

    #[test]
    fn independent_copy_only_restores_the_chosen_text() {
        let base = tempfile::tempdir().unwrap();
        let src = base.path().join("base");
        for name in ["code", "theory", ".git", "node_modules"] {
            fs::create_dir_all(src.join(name)).unwrap();
        }
        fs::write(src.join("project.yaml"), "name: test").unwrap();
        fs::write(src.join("theory/links.yaml"), "new note").unwrap();
        fs::write(src.join(".env"), "local").unwrap();
        fs::write(src.join("code/a.py"), "latest").unwrap();
        let copy = create(
            &src,
            base.path(),
            "旧版",
            true,
            Some(("code/a.py", "original")),
        )
        .unwrap();
        assert_eq!(
            fs::read_to_string(copy.join("code/a.py")).unwrap(),
            "original"
        );
        assert_eq!(fs::read_to_string(src.join("code/a.py")).unwrap(), "latest");
        assert_eq!(
            fs::read_to_string(copy.join("theory/links.yaml")).unwrap(),
            "new note"
        );
        for p in [".env", ".git", "node_modules"] {
            assert!(!copy.join(p).exists());
        }
        assert!(create(&src, base.path(), "旧版", true, None).is_err());
        assert!(create(&src, &src, "recursive", false, None).is_err());
        assert!(create(&src, base.path(), "../escape", false, None).is_err());
        assert!(create(&src, base.path(), "con", false, None).is_err());
        assert!(create(
            &src,
            base.path(),
            "unsafe",
            true,
            Some(("project.yaml", "x"))
        )
        .is_err());
        assert!(!base.path().join("unsafe").exists());
        let imported = create(&src.join("code"), base.path(), "reference", false, None).unwrap();
        assert_eq!(fs::read_to_string(imported.join("a.py")).unwrap(), "latest");
    }
    #[test]
    fn oversize_files_abort_before_publication() {
        let base = tempfile::tempdir().unwrap();
        let src = base.path().join("source");
        fs::create_dir(&src).unwrap();
        fs::File::create(src.join("large"))
            .unwrap()
            .set_len(FILE_LIMIT + 1)
            .unwrap();
        assert!(create(&src, base.path(), "copy", false, None).is_err());
        assert!(!base.path().join("copy").exists());
    }
}
