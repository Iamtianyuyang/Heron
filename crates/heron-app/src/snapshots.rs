//! Project checkpoints, guarded source rollback and independent research copies.
//!
//! The snapshot store owns immutable file contents. This service adds the
//! project-use-case boundary: stale-generation checks, safe source classification,
//! pre-write comparison, compensation on partial failure and local-copy placement.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use heron_domain::{decode_relative_path, parse_project_manifest, ProjectManifest};
use heron_exec::{file_link_count, is_link_or_reparse, read_at_most};
use heron_store::{
    project_git_state, sha256_hex,
    workcopy::snapshot::{self, Snapshot},
    ProjectGitState,
};

use crate::files::{read_regular_bytes, resolve_regular_file};
use crate::session::ProjectSession;
use heron_domain::AppError;

pub const MAX_SNAPSHOT_RESTORE_BYTES: u64 = 16 * 1024 * 1024;
pub const MAX_PROJECT_MANIFEST_BYTES: u64 = 64 * 1024;
pub use heron_store::snapshot::research_copy::LOCAL_COPY_DIR;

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

mod context;
mod restore;

pub(crate) use restore::{load_project_manifest, local_copy_parent, project_snapshot};

#[cfg(test)]
mod tests;
