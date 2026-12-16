//! Local, explicitly selected Git checkouts. Do not shell out to Git, stage,
//! reset, run a hook, fetch, or update an existing branch or working file.
use super::{component, err, FILE_LIMIT, LIMIT};
use git2::{ObjectType, Oid, Repository, RepositoryOpenFlags, StatusOptions};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Origin {
    pub root: PathBuf,
    pub head: String,
    pub branch: Option<String>,
    pub changed: bool,
    pub untracked: bool,
}
pub struct Preview {
    pub origin: Origin,
    pub recent: Vec<(String, String)>,
}
#[derive(Debug, PartialEq, Eq)]
pub struct Checkout {
    origin: Origin,
    parent: PathBuf,
    name: String,
    pub folder: PathBuf,
    pub branch: String,
    pub commit: String,
    pub files: usize,
    pub bytes: u64,
}

fn git_error(e: git2::Error) -> String {
    format!("无法读取本地 Git 仓库（{:?}）。", e.code())
}

fn plain(s: &str) -> bool {
    !s.chars().any(|c| c.is_control() || matches!(c, '\u{061c}'|'\u{200e}'|'\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
}

fn check_no_redirect(p: &Path) -> Result<Option<fs::Metadata>, String> {
    let meta = match p.symlink_metadata() {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(err(e)),
    };
    #[cfg(windows)]
    let redirected = {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes() & 0x400 != 0
    };
    #[cfg(not(windows))]
    let redirected = false;
    if meta.is_symlink() || redirected {
        return Err("所选路径或 Git 元数据含重定向，已停止。".into());
    }
    Ok(Some(meta))
}

fn folder(p: &Path) -> Result<PathBuf, String> {
    if !p.is_absolute() || !check_no_redirect(p)?.is_some_and(|m| m.is_dir()) {
        return Err("请选择现有的本机目录。".into());
    }
    let root = p.canonicalize().map_err(err)?;
    if !root.to_str().is_some_and(plain)
        || root
            .components()
            .any(|c| c.as_os_str().eq_ignore_ascii_case(".git"))
    {
        return Err("目录路径不兼容，或位于 Git 的内部目录。".into());
    }
    #[cfg(windows)]
    {
        let raw = root.to_str().unwrap_or("");
        if !raw
            .strip_prefix(r"\\?\")
            .unwrap_or(raw)
            .as_bytes()
            .get(1)
            .is_some_and(|b| *b == b':')
        {
            return Err("请使用本机驱动器路径。".into());
        }
    }
    Ok(root)
}

fn at_root(root: &Path) -> Result<Repository, String> {
    let repo = Repository::open_ext(
        root,
        RepositoryOpenFlags::NO_SEARCH,
        std::iter::empty::<&Path>(),
    )
    .map_err(git_error)?;
    if repo.is_bare()
        || repo
            .workdir()
            .and_then(|p| p.canonicalize().ok())
            .as_deref()
            != Some(root)
    {
        return Err("请直接选择 Git 工作目录的根目录。".into());
    }
    Ok(repo)
}

fn primary(root: &Path) -> Result<Repository, String> {
    let meta = root.join(".git");
    if !check_no_redirect(&meta)?.is_some_and(|m| m.is_dir()) {
        return Err("请选择包含 .git 文件夹的主仓库。已有工作树可用普通目录导入。".into());
    }
    for path in [
        "config",
        "HEAD",
        "refs",
        "refs/heads",
        "logs",
        "logs/refs",
        "logs/refs/heads",
        "packed-refs",
        "worktrees",
        "objects",
        "objects/info",
        "objects/pack",
    ] {
        check_no_redirect(&meta.join(path))?;
    }
    for path in ["commondir", "objects/info/alternates"] {
        if check_no_redirect(&meta.join(path))?.is_some() {
            return Err("该仓库依赖其他 Git 目录，请使用独立副本。".into());
        }
    }
    let repo = at_root(root)?;
    if repo.is_worktree()
        || repo.path().canonicalize().map_err(err)? != meta
        || repo.commondir().canonicalize().map_err(err)? != meta
    {
        return Err("请选择独立的本机主仓库。".into());
    }
    Ok(repo)
}

fn origin(repo: &Repository, root: PathBuf) -> Result<Origin, String> {
    let reference = repo.head().map_err(|_| "当前仓库还没有可读取的提交。")?;
    let branch = reference
        .is_branch()
        .then(|| reference.shorthand())
        .flatten()
        .filter(|s| plain(s))
        .map(str::to_owned);
    let head = reference
        .peel_to_commit()
        .map_err(git_error)?
        .id()
        .to_string();
    let mut opts = StatusOptions::new();
    opts.include_untracked(true)
        .recurse_untracked_dirs(false)
        .include_ignored(false);
    let status = repo.statuses(Some(&mut opts)).map_err(git_error)?;
    let mut changed = false;
    let mut untracked = false;
    for entry in status.iter() {
        let flag = entry.status();
        untracked |= flag.contains(git2::Status::WT_NEW);
        changed |= !(flag - git2::Status::WT_NEW).is_empty();
    }
    Ok(Origin {
        root,
        head,
        branch,
        changed,
        untracked,
    })
}

/// Importing a directory may also point at an existing linked worktree.
pub fn import_origin(path: &Path) -> Result<Option<Origin>, String> {
    let root = folder(path)?;
    if check_no_redirect(&root.join(".git"))?.is_none() {
        return Ok(None);
    }
    let repo = at_root(&root)?;
    origin(&repo, root).map(Some)
}

pub fn inspect(path: &Path) -> Result<Preview, String> {
    let root = folder(path)?;
    let repo = primary(&root)?;
    let origin = origin(&repo, root)?;
    let mut walk = repo.revwalk().map_err(git_error)?;
    walk.push_head().map_err(git_error)?;
    let mut recent = Vec::new();
    for next in walk.take(40) {
        let oid = next.map_err(git_error)?;
        let commit = repo.find_commit(oid).map_err(git_error)?;
        let subject = commit
            .summary()
            .filter(|s| plain(s))
            .unwrap_or("未提供标题")
            .chars()
            .take(120)
            .collect();
        recent.push((oid.to_string(), subject));
    }
    if recent.first().map(|(oid, _)| oid) != Some(&origin.head) {
        return Err("当前版本已变化，请重新选择仓库。".into());
    }
    Ok(Preview { origin, recent })
}

fn check_tree(
    repo: &Repository,
    db: &git2::Odb<'_>,
    tree: &git2::Tree<'_>,
    to: &Path,
    depth: usize,
    items: &mut usize,
    plan: &mut Checkout,
) -> Result<(), String> {
    if depth > 48 {
        return Err("目录层数超过 48。".into());
    }
    let mut seen = HashSet::new();
    for entry in tree.iter() {
        *items += 1;
        if *items > 10_000 {
            return Err("该提交超过 10000 个文件和目录。".into());
        }
        let name = entry.name().ok_or("该提交包含非 UTF-8 名称。")?;
        let leaf = name.trim_start_matches('.');
        let folded = name.to_lowercase();
        if !plain(name)
            || !component(leaf)
            || folded == ".git"
            || folded.starts_with("git~")
            || !seen.insert(folded)
            || name.encode_utf16().count() > 200
        {
            return Err("仓库含保留名、不可移植名称或大小写冲突。".into());
        }
        let dest = to.join(name);
        #[cfg(windows)]
        if dest.as_os_str().to_string_lossy().encode_utf16().count() > 245 {
            return Err("检出后路径过长，请选择较短的上级目录。".into());
        }
        match entry.filemode_raw() {
            0o040000 => {
                let subtree = repo.find_tree(entry.id()).map_err(git_error)?;
                check_tree(repo, db, &subtree, &dest, depth + 1, items, plan)?;
            }
            0o100644 | 0o100755 => {
                let (size, kind) = db.read_header(entry.id()).map_err(git_error)?;
                if kind != ObjectType::Blob
                    || size as u64 > FILE_LIMIT
                    || size as u64 > LIMIT - plan.bytes
                {
                    return Err("检出限单文件 64 MiB、合计 256 MiB 的普通文件。".into());
                }
                plan.files += 1;
                plan.bytes += size as u64;
            }
            _ => return Err("该提交含链接、子模块或特殊文件，无法直接创建工作树。".into()),
        }
    }
    Ok(())
}

pub fn prepare(
    selected: &Origin,
    parent: &Path,
    name: &str,
    commit: &str,
) -> Result<Checkout, String> {
    if !component(name)
        || name.len() > 60
        || !name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_'))
    {
        return Err("目录名请用字母、数字、汉字、短横线或下划线，最多 60 字节。".into());
    }
    if commit.len() != 40 || !commit.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("请选择提交或输入完整的 40 位 SHA。".into());
    }
    let root = folder(&selected.root)?;
    let parent = folder(parent)?;
    let dest = parent.join(name);
    if parent.starts_with(&root) || check_no_redirect(&dest)?.is_some() {
        return Err("请选择主仓库以外的位置和未占用的目录名。".into());
    }
    let repo = primary(&root)?;
    if &origin(&repo, root.clone())? != selected {
        return Err("源仓库或本地修改状态已变化，请重新选择。".into());
    }
    let branch = format!("heron-{name}");
    for path in ["worktrees", "refs/heads", "logs/refs/heads"] {
        if check_no_redirect(&repo.path().join(path).join(&branch))?.is_some() {
            return Err("该工作树或分支名已使用，请另取名称。".into());
        }
    }
    match repo.find_reference(&format!("refs/heads/{branch}")) {
        Err(e) if e.code() == git2::ErrorCode::NotFound => {}
        _ => return Err("该分支可能已存在，请另取名称。".into()),
    }
    let oid = Oid::from_str(commit).map_err(git_error)?;
    let tree = repo
        .find_commit(oid)
        .and_then(|c| c.tree())
        .map_err(|_| "本地找不到该提交。请核对完整 SHA。")?;
    let mut plan = Checkout {
        origin: selected.clone(),
        parent,
        name: name.into(),
        folder: dest.clone(),
        branch,
        commit: oid.to_string(),
        files: 0,
        bytes: 0,
    };
    check_tree(
        &repo,
        &repo.odb().map_err(git_error)?,
        &tree,
        &dest,
        0,
        &mut 0,
        &mut plan,
    )?;
    Ok(plan)
}

impl Checkout {
    /// Recheck the actual inputs after the native confirmation. If a filesystem
    /// error occurs while libgit2 is writing, never delete a possibly live ref.
    pub fn create(&self) -> Result<PathBuf, String> {
        if prepare(&self.origin, &self.parent, &self.name, &self.commit)? != *self {
            return Err("目录或提交内容已变化，请重新确认。".into());
        }
        let repo = primary(&self.origin.root)?;
        let oid = Oid::from_str(&self.commit).map_err(git_error)?;
        let reference = repo
            .reference(
                &format!("refs/heads/{}", self.branch),
                oid,
                false,
                "Heron: create research worktree",
            )
            .map_err(|_| "创建新分支失败，请检查目录权限和分支名。")?;
        let mut opts = git2::WorktreeAddOptions::new();
        opts.reference(Some(&reference));
        let partial = || {
            format!("已新建分支 {}，工作树未通过检查。请在 Git 中检查该分支和目录，未自动删除任何内容。",self.branch)
        };
        let worktree = repo
            .worktree(&self.branch, &self.folder, Some(&opts))
            .map_err(|_| partial())?;
        worktree.validate().map_err(|_| partial())?;
        let current = import_origin(&self.folder)
            .map_err(|_| partial())?
            .ok_or_else(partial)?;
        if current.branch.as_ref() != Some(&self.branch)
            || current.head != self.commit
            || current.changed
            || current.untracked
        {
            return Err(partial());
        }
        Ok(self.folder.clone())
    }
}

#[cfg(test)]
mod tests;
