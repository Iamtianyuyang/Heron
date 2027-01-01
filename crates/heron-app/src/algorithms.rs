use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

use heron_domain::parse_project_manifest;
use heron_domain::{encode_component, relative_path};
use heron_index::{heading_slugs, slugify};

use crate::code_memory::CodeLocation;
use crate::files::read_text_file;
use heron_domain::AppError;

pub const DEFAULT_FILE_LIMIT: usize = 150;
pub const MAX_REFERENCES_PER_SYMBOL: usize = 32;
pub const MAX_REFERENCES_PER_MODULE: usize = 32;
pub const MAX_UNREGISTERED_PREVIEW: usize = 20;

const MAX_TREE_ENTRIES: usize = 4_000;
const MAX_TREE_DEPTH: usize = 8;
const MAX_PROJECT_MANIFEST_BYTES: u64 = 64 * 1024;

const SKIP_DIRS: &[&str] = &[
    ".git",
    ".heron",
    ".heron-ref",
    "node_modules",
    "__pycache__",
    ".venv",
    ".uv",
    "target",
    "dist",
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkState {
    Resolved,
    MissingFile,
    MissingAnchor,
    MissingTest,
    Unsafe,
}

impl LinkState {
    pub fn label(self) -> &'static str {
        match self {
            Self::Resolved => "已解析",
            Self::MissingFile => "文件缺失",
            Self::MissingAnchor => "标题缺失",
            Self::MissingTest => "测试缺失",
            Self::Unsafe => "路径不安全",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TheoryReference {
    pub reference: String,
    pub path: String,
    pub anchor: Option<String>,
    pub state: LinkState,
    pub detail: Option<String>,
    pub title: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ValidationReference {
    pub reference: String,
    pub path: String,
    pub test: Option<String>,
    pub state: LinkState,
    pub detail: Option<String>,
    pub line: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParameterKind {
    Positional,
    KeywordOnly,
    Variadic,
    KeywordVariadic,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InterfaceParameter {
    pub name: String,
    pub annotation: Option<String>,
    pub default_value: Option<String>,
    pub required: bool,
    pub kind: ParameterKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AlgorithmInterface {
    pub name: String,
    pub line: u32,
    pub end_line: u32,
    pub signature: String,
    pub parameters: Vec<InterfaceParameter>,
    pub returns: Option<String>,
    pub summary: String,
    pub doc: String,
    pub theory: Vec<TheoryReference>,
    pub validation: Vec<ValidationReference>,
    pub is_public: bool,
    pub is_method: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModuleStatus {
    Linked,
    Partial,
    Pending,
    Unreadable,
}

impl ModuleStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Linked => "已关联",
            Self::Partial => "部分关联",
            Self::Pending => "待补充",
            Self::Unreadable => "读取失败",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AlgorithmModule {
    pub id: String,
    pub name: String,
    pub path: String,
    pub doc: String,
    pub summary: String,
    pub interfaces: Vec<AlgorithmInterface>,
    pub theory: Vec<TheoryReference>,
    pub validation: Vec<ValidationReference>,
    pub theory_title: Option<String>,
    pub status: ModuleStatus,
    pub missing: Vec<String>,
    pub size: Option<u64>,
    pub line_count: usize,
    pub error: Option<String>,
}

impl AlgorithmModule {
    pub fn resolved_theory(&self) -> usize {
        self.theory
            .iter()
            .filter(|item| item.state == LinkState::Resolved)
            .count()
    }

    pub fn resolved_validation(&self) -> usize {
        self.validation
            .iter()
            .filter(|item| item.state == LinkState::Resolved)
            .count()
    }

    pub fn public_interface_count(&self) -> usize {
        self.interfaces.iter().filter(|item| item.is_public).count()
    }

    pub fn private_interface_count(&self) -> usize {
        self.interfaces
            .iter()
            .filter(|item| !item.is_public)
            .count()
    }

    pub fn showing_private_only(&self) -> bool {
        self.public_interface_count() == 0 && self.private_interface_count() > 0
    }

    pub fn displayed_interfaces(&self) -> Vec<&AlgorithmInterface> {
        let pool: Vec<&AlgorithmInterface> = if self.public_interface_count() > 0 {
            self.interfaces
                .iter()
                .filter(|item| item.is_public)
                .collect()
        } else {
            self.interfaces.iter().collect()
        };
        let mut sorted = pool;
        sorted.sort_by(|left, right| {
            let left_evidence = left.theory.len() + left.validation.len();
            let right_evidence = right.theory.len() + right.validation.len();
            right_evidence
                .cmp(&left_evidence)
                .then_with(|| {
                    if left.is_method == right.is_method {
                        Ordering::Equal
                    } else if left.is_method {
                        Ordering::Greater
                    } else {
                        Ordering::Less
                    }
                })
                .then_with(|| left.line.cmp(&right.line))
        });
        sorted
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnregisteredFile {
    pub path: String,
    pub reason: String,
    pub size: Option<u64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AlgorithmCounts {
    pub modules: usize,
    pub linked: usize,
    pub partial: usize,
    pub pending: usize,
    pub unreadable: usize,
    pub unregistered: usize,
}

impl AlgorithmCounts {
    pub fn attention(self) -> usize {
        self.partial + self.pending + self.unreadable
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AlgorithmIndex {
    pub modules: Vec<AlgorithmModule>,
    pub unregistered: Vec<UnregisteredFile>,
    pub unregistered_total: usize,
    pub truncated_files: usize,
    pub counts: AlgorithmCounts,
    pub notices: Vec<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AlgorithmStatusFilter {
    #[default]
    All,
    Linked,
    Attention,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AlgorithmTreeEntry {
    pub path: String,
    pub is_file: bool,
    pub size: Option<u64>,
}

impl AlgorithmTreeEntry {
    pub fn file(path: impl Into<String>, size: Option<u64>) -> Self {
        Self {
            path: path.into(),
            is_file: true,
            size,
        }
    }

    pub fn directory(path: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            is_file: false,
            size: None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AlgorithmIndexOptions {
    pub max_files: Option<usize>,
    pub code_roots: Option<Vec<String>>,
}

mod index;
mod python;
mod reference;
pub(crate) use index::*;
pub use index::{
    build_algorithm_index_from_entries, build_project_algorithm_index,
    build_project_algorithm_index_with_options, candidate_terms, filter_modules, load_code_roots,
    memory_candidates, merge_code_candidates, module_matches, suggest_code_candidates,
    suggest_index_candidates, CodeCandidate,
};
pub(crate) use python::*;
pub(crate) use reference::*;

#[cfg(test)]
mod tests;
