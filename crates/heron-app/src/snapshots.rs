//! Project checkpoints, guarded source rollback and independent research copies.
//!
//! The snapshot store owns immutable file contents. This service adds the
//! project-use-case boundary: stale-generation checks, safe source classification,
//! pre-write comparison, compensation on partial failure and local-copy placement.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use heron_domain::{decode_relative_path, parse_project_manifest, relative_path, ProjectManifest};
use heron_exec::{file_link_count, read_at_most};
use heron_store::{
    project_git_state, sha256_hex,
    workcopy::snapshot::{self, Snapshot},
    ProjectGitState,
};

use crate::session::ProjectSession;
use heron_domain::AppError;

pub const MAX_SNAPSHOT_RESTORE_BYTES: u64 = 16 * 1024 * 1024;
pub const MAX_PROJECT_MANIFEST_BYTES: u64 = 64 * 1024;
pub use heron_store::workcopy::snapshot::research_copy::LOCAL_COPY_DIR;

const ALLOWED_SOURCE_EXTENSIONS: &[&str] = &[
    "py", "pyi", "c", "cc", "cpp", "cxx", "h", "hpp", "cu", "cuh", "go", "rs", "ts", "tsx", "js",
    "jsx", "css", "html", "sql", "sh", "ps1", "bat",
];

const BINARY_EXTENSIONS: &[&str] = &[
    "png",
    "jpg",
    "jpeg",
    "gif",
    "webp",
    "bmp",
    "ico",
    "tif",
    "tiff",
    "avif",
    "pdf",
    "psd",
    "ai",
    "eps",
    "zip",
    "gz",
    "tgz",
    "bz2",
    "xz",
    "7z",
    "rar",
    "tar",
    "zst",
    "lz4",
    "exe",
    "dll",
    "so",
    "dylib",
    "bin",
    "o",
    "a",
    "lib",
    "obj",
    "pdb",
    "wasm",
    "class",
    "jar",
    "pyc",
    "pyo",
    "pyd",
    "whl",
    "egg",
    "mp3",
    "mp4",
    "m4a",
    "wav",
    "flac",
    "ogg",
    "avi",
    "mov",
    "mkv",
    "webm",
    "woff",
    "woff2",
    "ttf",
    "otf",
    "eot",
    "pt",
    "pth",
    "ckpt",
    "safetensors",
    "onnx",
    "pkl",
    "pickle",
    "npy",
    "npz",
    "h5",
    "hdf5",
    "parquet",
    "feather",
    "arrow",
    "db",
    "sqlite",
    "sqlite3",
    "doc",
    "docx",
    "xls",
    "xlsx",
    "ppt",
    "pptx",
];

static NEXT_TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectSnapshot {
    pub records: Option<snapshot::RecordSummary>,
    pub id: String,
    pub files: BTreeMap<String, String>,
    pub bytes: u64,
    pub branch: Option<String>,
    pub revision: Option<String>,
    pub dirty: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnapshotChangeKind {
    OnlyInSnapshot,
    AddedLater,
    Changed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotChange {
    pub path: String,
    pub kind: SnapshotChangeKind,
    pub eligible: bool,
    pub preview_available: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotDiff {
    pub records_changed: bool,
    pub current: ProjectSnapshot,
    pub changes: Vec<SnapshotChange>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotPair {
    pub path: String,
    pub current: String,
    pub snapshot: String,
}

/// 单侧最多比较的行数；超出时界面提示「后续内容未比较」。
pub const DIFF_LINE_LIMIT: usize = 2_000;
/// LCS 表格的格子上限；超过后退回逐行并排比较。
const DIFF_LCS_CELL_LIMIT: usize = 1_000_000;

/// 一行并排差异：左侧当前内容，右侧快照内容。
pub struct SnapshotDiffRow {
    pub current: Option<(usize, String)>,
    pub snapshot: Option<(usize, String)>,
    pub changed: bool,
}

pub fn diff_rows(pair: &SnapshotPair) -> (Vec<SnapshotDiffRow>, bool) {
    let current_all = split_diff_lines(&pair.current);
    let snapshot_all = split_diff_lines(&pair.snapshot);
    let truncated = current_all.len() > DIFF_LINE_LIMIT || snapshot_all.len() > DIFF_LINE_LIMIT;
    let current = &current_all[..current_all.len().min(DIFF_LINE_LIMIT)];
    let snapshot = &snapshot_all[..snapshot_all.len().min(DIFF_LINE_LIMIT)];
    if current.len().saturating_mul(snapshot.len()) > DIFF_LCS_CELL_LIMIT {
        let mut rows = Vec::new();
        let count = current.len().max(snapshot.len());
        for index in 0..count {
            let left = current.get(index).cloned();
            let right = snapshot.get(index).cloned();
            let changed = left != right;
            rows.push(SnapshotDiffRow {
                current: left.map(|line| (index + 1, line)),
                snapshot: right.map(|line| (index + 1, line)),
                changed,
            });
        }
        return (rows, truncated);
    }
    let old_count = snapshot.len();
    let new_count = current.len();
    let stride = new_count + 1;
    let mut table = vec![0u32; (old_count + 1) * stride];
    for old_index in 1..=old_count {
        for new_index in 1..=new_count {
            table[old_index * stride + new_index] =
                if snapshot[old_index - 1] == current[new_index - 1] {
                    table[(old_index - 1) * stride + new_index - 1] + 1
                } else {
                    table[(old_index - 1) * stride + new_index]
                        .max(table[old_index * stride + new_index - 1])
                };
        }
    }
    enum Op {
        Keep(usize, usize),
        Delete(usize),
        Insert(usize),
    }
    let mut reversed = Vec::new();
    let mut old_index = old_count;
    let mut new_index = new_count;
    while old_index > 0 || new_index > 0 {
        if old_index > 0 && new_index > 0 && snapshot[old_index - 1] == current[new_index - 1] {
            reversed.push(Op::Keep(old_index - 1, new_index - 1));
            old_index -= 1;
            new_index -= 1;
        } else if new_index > 0
            && (old_index == 0
                || table[old_index * stride + new_index - 1]
                    >= table[(old_index - 1) * stride + new_index])
        {
            reversed.push(Op::Insert(new_index - 1));
            new_index -= 1;
        } else {
            reversed.push(Op::Delete(old_index - 1));
            old_index -= 1;
        }
    }
    reversed.reverse();
    let mut rows = Vec::new();
    let mut pending_current: Vec<(usize, String)> = Vec::new();
    let mut pending_snapshot: Vec<(usize, String)> = Vec::new();
    let flush = |rows: &mut Vec<SnapshotDiffRow>,
                 pending_current: &mut Vec<(usize, String)>,
                 pending_snapshot: &mut Vec<(usize, String)>| {
        let count = pending_current.len().max(pending_snapshot.len());
        for index in 0..count {
            rows.push(SnapshotDiffRow {
                current: pending_current.get(index).cloned(),
                snapshot: pending_snapshot.get(index).cloned(),
                changed: true,
            });
        }
        pending_current.clear();
        pending_snapshot.clear();
    };
    for op in reversed {
        match op {
            Op::Delete(index) => pending_snapshot.push((index + 1, snapshot[index].clone())),
            Op::Insert(index) => pending_current.push((index + 1, current[index].clone())),
            Op::Keep(old_index, new_index) => {
                flush(&mut rows, &mut pending_current, &mut pending_snapshot);
                rows.push(SnapshotDiffRow {
                    current: Some((new_index + 1, current[new_index].clone())),
                    snapshot: Some((old_index + 1, snapshot[old_index].clone())),
                    changed: false,
                });
            }
        }
    }
    flush(&mut rows, &mut pending_current, &mut pending_snapshot);
    (rows, truncated)
}

fn split_diff_lines(text: &str) -> Vec<String> {
    if text.is_empty() {
        return Vec::new();
    }
    let mut lines = text
        .split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line).to_string())
        .collect::<Vec<_>>();
    if text.ends_with('\n') && lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    lines
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotRestore {
    pub safety_snapshot_id: String,
    pub restored: Vec<String>,
}

/// A project-scoped snapshot boundary tied to one opened session generation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotContext {
    root: PathBuf,
    data_dir: PathBuf,
    generation: u64,
}

impl SnapshotContext {
    pub fn new(root: &Path, data_dir: &Path, generation: u64) -> Result<Self, AppError> {
        let root = fs::canonicalize(root)
            .map_err(|error| AppError::Io(format!("cannot resolve project root: {error}")))?;
        if !root.is_dir() {
            return Err(AppError::Validation(format!(
                "项目路径不是目录：{}",
                root.display()
            )));
        }
        let data_dir = fs::canonicalize(data_dir)
            .map_err(|error| AppError::Io(format!("cannot resolve data directory: {error}")))?;
        if !data_dir.is_dir() {
            return Err(AppError::Validation(format!(
                "数据目录不是目录：{}",
                data_dir.display()
            )));
        }
        Ok(Self {
            root,
            data_dir,
            generation,
        })
    }

    pub fn from_session(session: &ProjectSession) -> Result<Self, AppError> {
        Self::new(session.root(), session.data_dir(), session.generation())
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn accept_generation(&self, current_generation: u64) -> Result<(), AppError> {
        heron_domain::accept_generation(self.generation, current_generation)
    }

    /// Computes the immutable snapshot identity and file map without storing it.
    pub fn preview(&self, current_generation: u64) -> Result<ProjectSnapshot, AppError> {
        self.capture(current_generation, true)
    }

    /// Stores a complete checkpoint in the project's local snapshot database.
    pub fn capture(
        &self,
        current_generation: u64,
        preview_only: bool,
    ) -> Result<ProjectSnapshot, AppError> {
        self.accept_generation(current_generation)?;
        let root = self.current_root()?;
        let before = project_git_state(&root);
        let stored = if preview_only {
            snapshot::project_inventory(&root, &self.data_dir)
        } else {
            snapshot::capture(&root, &self.data_dir)
        }
        .map_err(AppError::Validation)?;
        let after = project_git_state(&root);
        if before != after {
            return Err(AppError::Validation(
                "保存过程中 Git 状态已变化，请重新核对。".to_string(),
            ));
        }
        Ok(project_snapshot(stored, before))
    }

    pub fn read_snapshot_text(
        &self,
        current_generation: u64,
        id: &str,
        path: &str,
    ) -> Result<String, AppError> {
        self.accept_generation(current_generation)?;
        let root = self.current_root()?;
        snapshot::read_text(&root, &self.data_dir, id, path).map_err(AppError::Validation)
    }

    /// Compares the current project against an earlier immutable snapshot.
    pub fn compare(
        &self,
        current_generation: u64,
        base: &ProjectSnapshot,
    ) -> Result<SnapshotDiff, AppError> {
        self.accept_generation(current_generation)?;
        let root = self.current_root()?;
        let manifest = load_project_manifest(&root)?;
        let current = self.preview(current_generation)?;
        let paths = base
            .files
            .keys()
            .chain(current.files.keys())
            .cloned()
            .collect::<BTreeSet<_>>();
        let mut changes = Vec::new();
        for path in paths {
            let before = base.files.get(&path);
            let after = current.files.get(&path);
            if before == after || path.eq_ignore_ascii_case(heron_domain::LINKS_PATH) {
                continue;
            }
            let kind = match (before, after) {
                (Some(_), Some(_)) => SnapshotChangeKind::Changed,
                (Some(_), None) => SnapshotChangeKind::OnlyInSnapshot,
                (None, Some(_)) => SnapshotChangeKind::AddedLater,
                (None, None) => continue,
            };
            let eligible =
                before.is_some() && after.is_some() && is_rollback_source(&manifest, &path);
            changes.push(SnapshotChange {
                preview_available: is_editable_text(&path),
                path,
                kind,
                eligible,
            });
        }
        changes.sort_by(|left, right| {
            right
                .eligible
                .cmp(&left.eligible)
                .then_with(|| left.path.cmp(&right.path))
        });
        Ok(SnapshotDiff {
            records_changed: base.records.is_some() && base.records != current.records,
            current,
            changes,
        })
    }

    /// Returns the current disk text and the snapshot text for one changed file.
    pub fn read_pair(
        &self,
        current_generation: u64,
        base: &ProjectSnapshot,
        current: &ProjectSnapshot,
        path: &str,
    ) -> Result<SnapshotPair, AppError> {
        self.accept_generation(current_generation)?;
        if !is_editable_text(path) {
            return Err(AppError::Validation("当前文件不支持差异预览。".to_string()));
        }
        let current_hash = current
            .files
            .get(path)
            .ok_or_else(|| AppError::Validation("当前文件不支持差异预览。".to_string()))?;
        let base_hash = base
            .files
            .get(path)
            .ok_or_else(|| AppError::Validation("当前文件不支持差异预览。".to_string()))?;
        let root = self.current_root()?;
        let current_bytes = read_regular_bytes(&root, path, MAX_SNAPSHOT_RESTORE_BYTES)?;
        if sha256_hex(&current_bytes) != *current_hash {
            return Err(AppError::Validation(format!(
                "{path} 已变化，请重新核对磁盘。"
            )));
        }
        let base_bytes = snapshot::read_file_bytes(
            &root,
            &self.data_dir,
            &base.id,
            path,
            MAX_SNAPSHOT_RESTORE_BYTES,
        )
        .map_err(AppError::Validation)?;
        if sha256_hex(&base_bytes) != *base_hash {
            return Err(AppError::Validation(format!(
                "{path} 已变化，请重新核对磁盘。"
            )));
        }
        let current = decode_restorable_text(&current_bytes, path)?;
        let snapshot = decode_restorable_text(&base_bytes, path)?;
        Ok(SnapshotPair {
            path: path.to_string(),
            current,
            snapshot,
        })
    }

    /// Restores selected changed source files from the base snapshot.
    ///
    /// All selected files are preflighted and their current state is captured
    /// as a safety snapshot before the first replacement. A later failure
    /// compensates files already written when they still contain our bytes.
    pub fn restore_selected(
        &self,
        current_generation: u64,
        base: &ProjectSnapshot,
        current: &ProjectSnapshot,
        selected: &[String],
        blocked_drafts: &[String],
    ) -> Result<SnapshotRestore, AppError> {
        self.accept_generation(current_generation)?;
        let root = self.current_root()?;
        let manifest = load_project_manifest(&root)?;
        validate_selection(selected, blocked_drafts)?;
        let latest = self.preview(current_generation)?;
        for path in selected {
            let Some(base_hash) = base.files.get(path) else {
                return Err(AppError::Validation(
                    "只能选择已保存且仍在项目中的源码。".to_string(),
                ));
            };
            let Some(current_hash) = current.files.get(path) else {
                return Err(AppError::Validation(
                    "只能选择已保存且仍在项目中的源码。".to_string(),
                ));
            };
            if latest.files.get(path) != Some(current_hash)
                || current_hash == base_hash
                || !is_rollback_source(&manifest, path)
            {
                return Err(AppError::Validation(format!(
                    "{path} 已变化或不是可回退源码，请重新核对整组。"
                )));
            }
        }

        let safety = self.capture(current_generation, false)?;
        let mut plans = Vec::with_capacity(selected.len());
        for path in selected {
            let (target, metadata) = resolve_regular_file(&root, path)?;
            let before = read_regular_bytes(&root, path, MAX_SNAPSHOT_RESTORE_BYTES)?;
            let Some(current_hash) = current.files.get(path) else {
                return Err(AppError::Validation(
                    "只能选择已保存且仍在项目中的源码。".to_string(),
                ));
            };
            if sha256_hex(&before) != *current_hash {
                return Err(AppError::Validation(format!(
                    "{path} 已变化，请重新核对磁盘。"
                )));
            }
            let after = snapshot::read_file_bytes(
                &root,
                &self.data_dir,
                &base.id,
                path,
                MAX_SNAPSHOT_RESTORE_BYTES,
            )
            .map_err(AppError::Validation)?;
            let Some(base_hash) = base.files.get(path) else {
                return Err(AppError::Validation(
                    "只能选择已保存且仍在项目中的源码。".to_string(),
                ));
            };
            if sha256_hex(&after) != *base_hash {
                return Err(AppError::Validation(format!(
                    "{path} 已变化，请重新核对磁盘。"
                )));
            }
            decode_restorable_text(&before, path)?;
            decode_restorable_text(&after, path)?;
            plans.push(RestorePlan {
                path: path.clone(),
                target,
                before,
                after,
                permissions: metadata.permissions(),
                temp: None,
            });
        }

        for index in 0..plans.len() {
            let parent = plans[index]
                .target
                .parent()
                .ok_or_else(|| AppError::Io("目标文件没有父目录".to_string()))?;
            match write_temp_file(parent, &plans[index].after, Some(&plans[index].permissions)) {
                Ok(temp) => plans[index].temp = Some(temp),
                Err(error) => {
                    cleanup_temps(&plans);
                    return Err(error);
                }
            }
        }

        if let Err(error) = revalidate_plans(&root, &plans, false) {
            cleanup_temps(&plans);
            return Err(error);
        }

        let mut done = Vec::new();
        for index in 0..plans.len() {
            let plan = &plans[index];
            if let Err(error) = revalidate_single(&root, plan, false) {
                cleanup_remaining_temps(&plans, index);
                compensate(&root, &plans, &done, &safety.id)?;
                return Err(error);
            }
            let temp = plan.temp.as_ref().expect("restore temp was created");
            if let Err(error) = rename_with_retry(temp, &plan.target) {
                cleanup_remaining_temps(&plans, index);
                compensate(&root, &plans, &done, &safety.id)?;
                return Err(AppError::Io(format!(
                    "无法替换目标文件 {}：{error}",
                    plan.path
                )));
            }
            done.push(index);
        }

        Ok(SnapshotRestore {
            safety_snapshot_id: safety.id,
            restored: selected.to_vec(),
        })
    }

    /// Creates an independent project copy from a stored snapshot.
    ///
    /// With no explicit parent, the copy goes under `<data_dir>/research-copies`.
    pub fn fork(
        &self,
        current_generation: u64,
        id: &str,
        name: &str,
        parent: Option<&Path>,
    ) -> Result<PathBuf, AppError> {
        self.accept_generation(current_generation)?;
        let root = self.current_root()?;
        let name = name.trim();
        if name.is_empty() {
            return Err(AppError::Validation(
                "请填写 1 到 80 字的有效目录名。".to_string(),
            ));
        }
        let parent = match parent {
            Some(parent) => fs::canonicalize(parent)
                .map_err(|error| AppError::Io(format!("无法解析副本父目录：{error}")))?,
            None => local_copy_parent(&self.data_dir)?,
        };
        let path = snapshot::fork(&root, &self.data_dir, id, &parent, name)
            .map_err(AppError::Validation)?;
        Ok(path)
    }

    pub(crate) fn current_root(&self) -> Result<PathBuf, AppError> {
        let root = fs::canonicalize(&self.root)
            .map_err(|error| AppError::Io(format!("无法解析项目目录：{error}")))?;
        if root != self.root || !root.is_dir() {
            return Err(AppError::Validation(
                "项目目录已发生变化，请重新打开项目。".to_string(),
            ));
        }
        Ok(root)
    }
}

struct RestorePlan {
    path: String,
    target: PathBuf,
    before: Vec<u8>,
    after: Vec<u8>,
    permissions: fs::Permissions,
    temp: Option<PathBuf>,
}

pub(crate) fn project_snapshot(stored: Snapshot, git: Option<ProjectGitState>) -> ProjectSnapshot {
    let git = git.unwrap_or(ProjectGitState {
        branch: None,
        revision: None,
        dirty: false,
    });
    ProjectSnapshot {
        id: stored.id,
        records: stored.records,
        files: stored.files,
        bytes: stored.total,
        branch: git.branch,
        revision: git.revision,
        dirty: git.dirty,
    }
}

fn validate_selection(selected: &[String], blocked_drafts: &[String]) -> Result<(), AppError> {
    if selected.is_empty() {
        return Err(AppError::Validation(
            "只能选择已保存且仍在项目中的源码。".to_string(),
        ));
    }
    let mut seen = BTreeSet::new();
    let drafts = blocked_drafts
        .iter()
        .map(|path| path.to_lowercase())
        .collect::<BTreeSet<_>>();
    for path in selected {
        if !seen.insert(path.to_lowercase()) {
            return Err(AppError::Validation(
                "每个文件只能在一组中写入一次。".to_string(),
            ));
        }
        if drafts.contains(&path.to_lowercase()) {
            return Err(AppError::Validation(format!(
                "{path} 有未保存的草稿，请先处理后再回退。"
            )));
        }
    }
    Ok(())
}

pub(crate) fn load_project_manifest(root: &Path) -> Result<ProjectManifest, AppError> {
    let path = root.join("project.yaml");
    let metadata = fs::symlink_metadata(&path)
        .map_err(|error| AppError::Io(format!("cannot read project.yaml: {error}")))?;
    if is_link_or_reparse(&metadata) || !metadata.is_file() {
        return Err(AppError::Validation(
            "project.yaml 不是普通文件。".to_string(),
        ));
    }
    if metadata.len() > MAX_PROJECT_MANIFEST_BYTES {
        return Err(AppError::Validation(
            "project.yaml 超过 64 KiB。".to_string(),
        ));
    }
    let file = File::open(&path)
        .map_err(|error| AppError::Io(format!("cannot open project.yaml: {error}")))?;
    if file_link_count(&file) != Some(1) {
        return Err(AppError::Validation(
            "project.yaml 不能是硬链接。".to_string(),
        ));
    }
    let bytes = read_at_most(file, MAX_PROJECT_MANIFEST_BYTES as usize)
        .map_err(|error| AppError::Io(format!("cannot read project.yaml: {error}")))?;
    if bytes.len() as u64 > MAX_PROJECT_MANIFEST_BYTES {
        return Err(AppError::Validation(
            "project.yaml 超过 64 KiB。".to_string(),
        ));
    }
    let text = String::from_utf8(bytes)
        .map_err(|_| AppError::Validation("project.yaml 不是 UTF-8 文本。".to_string()))?;
    parse_project_manifest(&text).map_err(AppError::Validation)
}

fn normalized_code_roots(manifest: &ProjectManifest) -> Vec<String> {
    let mut roots = manifest
        .code_roots
        .iter()
        .map(|root| {
            root.trim_start_matches("./")
                .trim_end_matches('/')
                .to_string()
        })
        .filter(|root| !root.is_empty())
        .collect::<Vec<_>>();
    if roots.is_empty() {
        roots.push("code".to_string());
    }
    roots
}

fn is_code_path(manifest: &ProjectManifest, path: &str) -> bool {
    normalized_code_roots(manifest)
        .iter()
        .any(|root| path == root || path.starts_with(&format!("{root}/")))
}

fn extension(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase())
        .unwrap_or_default()
}

fn is_editable_text(path: &str) -> bool {
    if BINARY_EXTENSIONS.contains(&extension(path).as_str()) {
        return false;
    }
    if path.to_ascii_lowercase().starts_with("experiments/")
        || path.eq_ignore_ascii_case("project.yaml")
        || path.eq_ignore_ascii_case("theory/links.yaml")
        || path.eq_ignore_ascii_case("theory/links.yml")
    {
        return false;
    }
    !path.split('/').any(|part| {
        let lower = part.to_ascii_lowercase();
        lower == "project.yaml"
            || lower == ".git"
            || lower == ".heron"
            || lower == ".heron-ref"
            || lower == ".heron.lock"
            || lower.starts_with(".heron-")
    })
}

fn is_rollback_source(manifest: &ProjectManifest, path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    is_code_path(manifest, path)
        && is_editable_text(path)
        && extension(path) != "md"
        && extension(path) != "markdown"
        && extension(path) != "pdf"
        && !["theory/", "papers/", "docs/", "notes/"]
            .iter()
            .any(|prefix| lower.starts_with(prefix))
        && ALLOWED_SOURCE_EXTENSIONS.contains(&extension(path).as_str())
        && decode_relative_path(path).is_some()
}

pub(crate) fn is_link_or_reparse(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return true;
        }
    }
    metadata.file_type().is_symlink()
}

pub(crate) fn resolve_regular_file(
    root: &Path,
    path: &str,
) -> Result<(PathBuf, fs::Metadata), AppError> {
    let decoded = decode_relative_path(path)
        .ok_or_else(|| AppError::Validation("不安全的项目路径。".to_string()))?;
    if !decoded
        .components()
        .all(|component| matches!(component, Component::Normal(_)))
    {
        return Err(AppError::Validation("不安全的项目路径。".to_string()));
    }
    let mut current = root.to_path_buf();
    let components = decoded.components().collect::<Vec<_>>();
    let (file_name, parents) = components
        .split_last()
        .ok_or_else(|| AppError::Validation("不安全的项目路径。".to_string()))?;
    for component in parents {
        let Component::Normal(part) = component else {
            return Err(AppError::Validation("不安全的项目路径。".to_string()));
        };
        current.push(part);
        let metadata = fs::symlink_metadata(&current)
            .map_err(|error| AppError::Io(format!("无法检查目标父目录：{error}")))?;
        if is_link_or_reparse(&metadata) || !metadata.is_dir() {
            return Err(AppError::Validation(
                "拒绝写入符号链接或重解析点目录。".to_string(),
            ));
        }
        let canonical = fs::canonicalize(&current)
            .map_err(|error| AppError::Io(format!("无法解析目标父目录：{error}")))?;
        if canonical != current || !canonical.starts_with(root) {
            return Err(AppError::Validation(
                "目标父目录在写入前发生变化。".to_string(),
            ));
        }
    }
    let Component::Normal(part) = file_name else {
        return Err(AppError::Validation("不安全的项目路径。".to_string()));
    };
    current.push(part);
    let metadata = fs::symlink_metadata(&current)
        .map_err(|error| AppError::Io(format!("无法检查目标文件：{error}")))?;
    if is_link_or_reparse(&metadata) || !metadata.is_file() {
        return Err(AppError::Validation(
            "目标文件不是普通文件或已被重定向。".to_string(),
        ));
    }
    let canonical = fs::canonicalize(&current)
        .map_err(|error| AppError::Io(format!("无法解析目标文件：{error}")))?;
    if canonical != current
        || !canonical.starts_with(root)
        || relative_path(root, &canonical) != path
    {
        return Err(AppError::Validation(
            "目标文件在写入前发生变化。".to_string(),
        ));
    }
    Ok((canonical, metadata))
}

pub(crate) fn read_regular_bytes(root: &Path, path: &str, limit: u64) -> Result<Vec<u8>, AppError> {
    resolve_regular_file(root, path)?;
    let file_path = root.join(
        decode_relative_path(path)
            .ok_or_else(|| AppError::Validation("不安全的项目路径。".to_string()))?,
    );
    let file = File::open(&file_path)
        .map_err(|error| AppError::Io(format!("无法读取 {path}：{error}")))?;
    let metadata = file
        .metadata()
        .map_err(|error| AppError::Io(format!("无法读取 {path}：{error}")))?;
    if !metadata.is_file() || file_link_count(&file) != Some(1) {
        return Err(AppError::Validation(format!("{path} 不是独立的普通文件。")));
    }
    let bytes = read_at_most(file, limit as usize)
        .map_err(|error| AppError::Io(format!("无法读取 {path}：{error}")))?;
    if bytes.len() as u64 > limit {
        return Err(AppError::Validation(format!(
            "{path} 超过 {} MiB 上限。",
            limit / (1024 * 1024)
        )));
    }
    Ok(bytes)
}

fn decode_restorable_text(bytes: &[u8], path: &str) -> Result<String, AppError> {
    if bytes.contains(&0) {
        return Err(AppError::Validation(format!(
            "只能回退 UTF-8 文本源码：{path}"
        )));
    }
    String::from_utf8(bytes.to_vec())
        .map_err(|_| AppError::Validation(format!("只能回退 UTF-8 文本源码：{path}")))
}

fn write_temp_file(
    parent: &Path,
    bytes: &[u8],
    permissions: Option<&fs::Permissions>,
) -> Result<PathBuf, AppError> {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or_default();
    for _ in 0..64 {
        let sequence = NEXT_TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let path = parent.join(format!(
            ".heron-snapshot-{}-{millis}-{sequence}.tmp",
            std::process::id()
        ));
        let mut file = match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => {
                return Err(AppError::Io(format!("无法创建快照临时文件：{error}")));
            }
        };
        let result = file.write_all(bytes).and_then(|_| file.sync_all());
        drop(file);
        if let Err(error) = result {
            let _ = fs::remove_file(&path);
            return Err(AppError::Io(format!("无法写入快照临时文件：{error}")));
        }
        #[cfg(unix)]
        if let Some(permissions) = permissions {
            if let Err(error) = fs::set_permissions(&path, permissions.clone()) {
                let _ = fs::remove_file(&path);
                return Err(AppError::Io(format!("无法保留目标文件权限：{error}")));
            }
        }
        #[cfg(not(unix))]
        let _ = permissions;
        return Ok(path);
    }
    Err(AppError::Io("无法创建唯一的快照临时文件。".to_string()))
}

fn revalidate_plans(root: &Path, plans: &[RestorePlan], after: bool) -> Result<(), AppError> {
    for plan in plans {
        revalidate_single(root, plan, after)?;
    }
    Ok(())
}

fn revalidate_single(root: &Path, plan: &RestorePlan, after: bool) -> Result<(), AppError> {
    let expected = if after { &plan.after } else { &plan.before };
    let current = read_regular_bytes(root, &plan.path, MAX_SNAPSHOT_RESTORE_BYTES)?;
    if current != *expected {
        return Err(AppError::Validation(format!(
            "{} 已变化，请重新核对整组。",
            plan.path
        )));
    }
    Ok(())
}

fn cleanup_temps(plans: &[RestorePlan]) {
    for plan in plans {
        if let Some(temp) = &plan.temp {
            let _ = fs::remove_file(temp);
        }
    }
}

fn cleanup_remaining_temps(plans: &[RestorePlan], completed_before: usize) {
    for plan in plans.iter().skip(completed_before) {
        if let Some(temp) = &plan.temp {
            let _ = fs::remove_file(temp);
        }
    }
}

fn compensate(
    root: &Path,
    plans: &[RestorePlan],
    done: &[usize],
    safety_snapshot_id: &str,
) -> Result<(), AppError> {
    let mut uncertain = Vec::new();
    for &index in done.iter().rev() {
        let plan = &plans[index];
        let restored = (|| -> Result<(), AppError> {
            let current = read_regular_bytes(root, &plan.path, MAX_SNAPSHOT_RESTORE_BYTES)?;
            if current != plan.after {
                return Err(AppError::Validation("外部修改已改变文件".to_string()));
            }
            let parent = plan
                .target
                .parent()
                .ok_or_else(|| AppError::Io("目标文件没有父目录".to_string()))?;
            let temp = write_temp_file(parent, &plan.before, Some(&plan.permissions))?;
            let result = rename_with_retry(&temp, &plan.target);
            if result.is_err() {
                let _ = fs::remove_file(&temp);
            }
            result.map_err(|error| AppError::Io(format!("无法补偿 {}：{error}", plan.path)))
        })();
        if restored.is_err() {
            uncertain.push(plan.path.clone());
        }
    }
    if uncertain.is_empty() {
        Ok(())
    } else {
        Err(AppError::Validation(format!(
            "整组写入中断。以下文件已变化，无法自动回退：{}。请用安全快照 {safety_snapshot_id} 逐一核对。",
            uncertain.join("、")
        )))
    }
}

fn rename_with_retry(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut last = None;
    for attempt in 0..3 {
        match fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(error) => {
                last = Some(error);
                if attempt < 2 {
                    std::thread::sleep(Duration::from_millis(40));
                }
            }
        }
    }
    Err(last.expect("rename attempted at least once"))
}

pub(crate) fn local_copy_parent(data: &Path) -> Result<PathBuf, AppError> {
    let data = fs::canonicalize(data)
        .map_err(|error| AppError::Io(format!("无法解析数据目录：{error}")))?;
    let parent = data.join(LOCAL_COPY_DIR);
    match fs::create_dir(&parent) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(AppError::Io(format!("无法创建本机副本目录：{error}"))),
    }
    let metadata = fs::symlink_metadata(&parent)
        .map_err(|error| AppError::Io(format!("无法检查本机副本目录：{error}")))?;
    if is_link_or_reparse(&metadata) || !metadata.is_dir() {
        return Err(AppError::Validation(
            "本机副本目录不可用，请手动选择位置。".to_string(),
        ));
    }
    let canonical = fs::canonicalize(&parent)
        .map_err(|error| AppError::Io(format!("无法解析本机副本目录：{error}")))?;
    if canonical != parent {
        return Err(AppError::Validation(
            "本机副本目录不可用，请手动选择位置。".to_string(),
        ));
    }
    Ok(canonical)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn setup() -> (tempfile::TempDir, PathBuf, PathBuf, SnapshotContext) {
        let temp = tempdir().unwrap();
        let root = temp.path().join("project");
        let data = temp.path().join("data");
        fs::create_dir_all(root.join("code/sub")).unwrap();
        fs::create_dir_all(root.join("theory")).unwrap();
        fs::create_dir_all(root.join("papers")).unwrap();
        fs::create_dir_all(root.join("node_modules")).unwrap();
        fs::create_dir_all(&data).unwrap();
        fs::write(
            root.join("project.yaml"),
            "schema_version: \"0.1\"\nname: Snapshot fixture\n",
        )
        .unwrap();
        fs::write(root.join("code/a.py"), "print('alpha')\n").unwrap();
        fs::write(root.join("code/sub/b.py"), "def beta():\n    return 1\n").unwrap();
        fs::write(root.join("theory/note.md"), "# Note\n").unwrap();
        fs::write(root.join("papers/paper.pdf"), b"%PDF-1.4\n").unwrap();
        fs::write(root.join("node_modules/runtime.js"), "runtime").unwrap();
        crate::open_project(&root, &data).unwrap().close().unwrap();
        let context = SnapshotContext::new(&root, &data, 11).unwrap();
        (temp, root, data, context)
    }

    #[test]
    fn preview_compare_restore_and_fork_preserve_immutability_boundaries() {
        let (_temp, root, data, context) = setup();
        let base = context.preview(11).unwrap();
        assert!(!data.join("research-snapshots").exists());
        assert_eq!(base.id.len(), 64);
        assert_eq!(base.files.len(), 5);
        let captured = context.capture(11, false).unwrap();
        assert_eq!(captured.id, base.id);
        assert!(data.join("research-snapshots").is_dir());

        fs::write(root.join("code/a.py"), "print('local alpha')\n").unwrap();
        fs::write(root.join("code/sub/b.py"), "def beta():\n    return 2\n").unwrap();
        fs::write(root.join("code/added.py"), "print('later')\n").unwrap();
        fs::write(root.join("theory/note.md"), "# Local note\n").unwrap();
        let diff = context.compare(11, &base).unwrap();
        assert_eq!(diff.changes.len(), 4);
        let row = |path: &str| diff.changes.iter().find(|row| row.path == path).unwrap();
        assert_eq!(row("code/a.py").kind, SnapshotChangeKind::Changed);
        assert!(row("code/a.py").eligible);
        assert!(row("code/a.py").preview_available);
        assert!(row("code/sub/b.py").eligible);
        assert_eq!(row("code/added.py").kind, SnapshotChangeKind::AddedLater);
        assert!(!row("code/added.py").eligible);
        assert!(row("code/added.py").preview_available);
        assert_eq!(row("theory/note.md").kind, SnapshotChangeKind::Changed);
        assert!(!row("theory/note.md").eligible);
        assert!(row("theory/note.md").preview_available);

        let pair = context
            .read_pair(11, &base, &diff.current, "code/a.py")
            .unwrap();
        assert_eq!(pair.current, "print('local alpha')\n");
        assert_eq!(pair.snapshot, "print('alpha')\n");

        let blocked = context
            .restore_selected(
                11,
                &base,
                &diff.current,
                &["code/a.py".to_string(), "code/sub/b.py".to_string()],
                &["code/sub/b.py".to_string()],
            )
            .unwrap_err();
        assert!(blocked.to_string().contains("草稿"));
        assert_eq!(
            fs::read_to_string(root.join("code/a.py")).unwrap(),
            "print('local alpha')\n"
        );

        let restored = context
            .restore_selected(
                11,
                &base,
                &diff.current,
                &["code/a.py".to_string(), "code/sub/b.py".to_string()],
                &[],
            )
            .unwrap();
        assert_eq!(
            restored.restored,
            vec!["code/a.py".to_string(), "code/sub/b.py".to_string()]
        );
        assert_eq!(
            fs::read_to_string(root.join("code/a.py")).unwrap(),
            "print('alpha')\n"
        );
        assert_eq!(
            fs::read_to_string(root.join("code/sub/b.py")).unwrap(),
            "def beta():\n    return 1\n"
        );
        for directory in ["code", "code/sub", "theory", "papers"] {
            assert!(fs::read_dir(root.join(directory))
                .unwrap()
                .all(|entry| !entry
                    .unwrap()
                    .file_name()
                    .to_string_lossy()
                    .starts_with(".heron-snapshot-")));
        }
        assert_eq!(
            fs::read_to_string(root.join("theory/note.md")).unwrap(),
            "# Local note\n"
        );
        assert_eq!(
            fs::read_to_string(root.join("code/added.py")).unwrap(),
            "print('later')\n"
        );
        assert_eq!(
            snapshot::read_text(&root, &data, &restored.safety_snapshot_id, "code/a.py").unwrap(),
            "print('local alpha')\n"
        );

        let fork = context.fork(11, &base.id, "复现 v1", None).unwrap();
        assert_eq!(
            fork,
            fs::canonicalize(data.join("research-copies").join("复现 v1")).unwrap()
        );
        assert_eq!(
            fs::read_to_string(fork.join("code/a.py")).unwrap(),
            "print('alpha')\n"
        );
        assert!(!fork.join("code/added.py").exists());
        assert!(!fork.join("node_modules").exists());
        assert_eq!(
            fs::read(root.join("papers/paper.pdf")).unwrap(),
            fs::read(fork.join("papers/paper.pdf")).unwrap()
        );
        assert_eq!(
            fs::read_to_string(root.join("theory/note.md")).unwrap(),
            "# Local note\n"
        );
    }

    #[test]
    fn restore_rejects_stale_or_unsafe_selections_without_writing() {
        let (_temp, root, _data, context) = setup();
        let base = context.preview(11).unwrap();
        context.capture(11, false).unwrap();
        fs::write(root.join("code/a.py"), "print('a')\n").unwrap();
        fs::write(root.join("code/sub/b.py"), "print('b')\n").unwrap();
        let diff = context.compare(11, &base).unwrap();
        fs::write(root.join("code/sub/b.py"), "print('race')\n").unwrap();
        let error = context
            .restore_selected(
                11,
                &base,
                &diff.current,
                &["code/a.py".to_string(), "code/sub/b.py".to_string()],
                &[],
            )
            .unwrap_err();
        assert!(error.to_string().contains("已变化"));
        assert_eq!(
            fs::read_to_string(root.join("code/a.py")).unwrap(),
            "print('a')\n"
        );
        assert_eq!(
            fs::read_to_string(root.join("code/sub/b.py")).unwrap(),
            "print('race')\n"
        );

        for path in [
            "project.yaml",
            "theory/note.md",
            "../outside.py",
            "code/../escape.py",
        ] {
            assert!(context
                .restore_selected(11, &base, &diff.current, &[path.to_string()], &[])
                .is_err());
        }
        assert!(context
            .restore_selected(12, &base, &diff.current, &["code/a.py".to_string()], &[])
            .is_err());
    }

    #[test]
    fn restore_rejects_hard_linked_source_files() {
        let (temp, root, _data, context) = setup();
        let base = context.preview(11).unwrap();
        context.capture(11, false).unwrap();
        fs::write(root.join("code/a.py"), "print('local')\n").unwrap();
        let diff = context.compare(11, &base).unwrap();
        let elsewhere = temp.path().join("outside.py");
        if fs::hard_link(root.join("code/a.py"), &elsewhere).is_err() {
            return;
        }
        let error = context
            .restore_selected(11, &base, &diff.current, &["code/a.py".to_string()], &[])
            .unwrap_err();
        assert!(error.to_string().contains("普通文件"));
        assert_eq!(
            fs::read_to_string(root.join("code/a.py")).unwrap(),
            "print('local')\n"
        );
    }
}

#[cfg(test)]
mod diff_rows_tests {
    use super::*;

    fn pair(current: &str, snapshot: &str) -> SnapshotPair {
        SnapshotPair {
            path: "src/main.rs".to_string(),
            current: current.to_string(),
            snapshot: snapshot.to_string(),
        }
    }

    #[test]
    fn unchanged_lines_are_not_marked_changed() {
        let (rows, truncated) = diff_rows(&pair(
            "a
b
c
", "a
b
c
",
        ));
        assert!(!truncated);
        assert_eq!(rows.len(), 3);
        assert!(rows.iter().all(|row| !row.changed));
        assert_eq!(rows[1].current.as_ref().unwrap().1, "b");
        assert_eq!(rows[1].snapshot.as_ref().unwrap().0, 2);
    }

    #[test]
    fn changed_line_pairs_current_with_snapshot() {
        let (rows, _) = diff_rows(&pair(
            "a
b
c", "a
x
c",
        ));
        assert_eq!(rows.len(), 3);
        assert_eq!(
            rows.iter().map(|row| row.changed).collect::<Vec<_>>(),
            vec![false, true, false]
        );
        assert_eq!(rows[1].current.as_ref().unwrap().1, "b");
        assert_eq!(rows[1].snapshot.as_ref().unwrap().1, "x");
    }

    #[test]
    fn extra_lines_take_one_side_only() {
        let (rows, _) = diff_rows(&pair(
            "a
b
c", "a",
        ));
        assert_eq!(rows.len(), 3);
        assert!(!rows[0].changed);
        assert_eq!(rows[1].snapshot, None);
        assert_eq!(rows[2].current.as_ref().unwrap().1, "c");
    }

    #[test]
    fn oversized_diff_falls_back_to_linewise_compare() {
        let current = (0..DIFF_LINE_LIMIT + 10)
            .map(|index| format!("line {index}"))
            .collect::<Vec<_>>()
            .join(
                "
",
            );
        let snapshot = current.replace("line 3", "changed");
        let (rows, truncated) = diff_rows(&pair(&current, &snapshot));
        assert!(truncated);
        assert_eq!(rows.len(), DIFF_LINE_LIMIT);
        assert!(rows[3].changed);
        assert!(!rows[4].changed);
    }
}
