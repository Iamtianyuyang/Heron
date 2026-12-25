use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

use heron_domain::parse_project_manifest;
use heron_domain::paths::{encode_component, relative_path};
use heron_index::{heading_slugs, slugify};

use crate::code_memory::CodeLocation;
use crate::error::AppError;
use crate::files::read_text_file;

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

pub fn build_project_algorithm_index(root: &Path) -> Result<AlgorithmIndex, AppError> {
    let options = AlgorithmIndexOptions {
        max_files: None,
        code_roots: Some(load_code_roots(root)?),
    };
    build_project_algorithm_index_with_options(root, &options)
}

pub fn build_project_algorithm_index_with_options(
    root: &Path,
    options: &AlgorithmIndexOptions,
) -> Result<AlgorithmIndex, AppError> {
    let canonical = fs::canonicalize(root)
        .map_err(|error| AppError::Io(format!("无法打开项目目录 {}：{error}", root.display())))?;
    if !canonical.is_dir() {
        return Err(AppError::Validation(format!(
            "项目路径不是目录：{}",
            root.display()
        )));
    }
    let mut resolved_options = options.clone();
    if resolved_options.code_roots.is_none() {
        resolved_options.code_roots = Some(load_code_roots(&canonical)?);
    }
    let entries = collect_project_entries(&canonical);
    Ok(build_algorithm_index_from_entries(
        &entries,
        &resolved_options,
        |path| {
            read_text_file(&canonical, path)
                .map(|document| document.text)
                .map_err(|error| error.to_string())
        },
    ))
}

pub fn build_algorithm_index_from_entries<F>(
    entries: &[AlgorithmTreeEntry],
    options: &AlgorithmIndexOptions,
    read_file: F,
) -> AlgorithmIndex
where
    F: FnMut(&str) -> Result<String, String>,
{
    let limit = options.max_files.unwrap_or(DEFAULT_FILE_LIMIT);
    let roots = normalized_code_roots(options.code_roots.as_deref());
    let mut code_files = entries
        .iter()
        .filter(|entry| {
            entry.is_file
                && is_code_path(&entry.path, &roots)
                && is_text_path(&entry.path)
                && !is_test_path(&entry.path)
        })
        .collect::<Vec<_>>();
    code_files.sort_by(|left, right| {
        path_depth(&left.path)
            .cmp(&path_depth(&right.path))
            .then_with(|| compare_paths(&left.path, &right.path))
    });
    let module_files = code_files
        .iter()
        .copied()
        .filter(|entry| is_python(&entry.path) && !entry.path.ends_with("/__init__.py"))
        .collect::<Vec<_>>();
    let indexed = module_files.iter().copied().take(limit).collect::<Vec<_>>();
    let unregistered_files = code_files
        .into_iter()
        .filter(|entry| !is_python(&entry.path) || entry.path.ends_with("/__init__.py"))
        .collect::<Vec<_>>();
    let unregistered = unregistered_files
        .iter()
        .map(|entry| UnregisteredFile {
            path: entry.path.clone(),
            reason: if entry.path.ends_with("/__init__.py") {
                "包初始化文件，未登记为算法模块".to_string()
            } else {
                "非 Python 实现文件，尚未登记为算法模块".to_string()
            },
            size: entry.size,
        })
        .collect::<Vec<_>>();
    let unregistered_total = unregistered.len();
    let mut reader = CachedProjectReader::new(entries, read_file);
    let mut surplus_references = 0usize;
    let mut modules = Vec::with_capacity(indexed.len());

    for entry in &indexed {
        let result = reader.read(&entry.path);
        let name = module_name(&entry.path);
        let text = match result {
            Ok(text) => text,
            Err(error) => {
                modules.push(AlgorithmModule {
                    id: entry.path.clone(),
                    name,
                    path: entry.path.clone(),
                    doc: String::new(),
                    summary: String::new(),
                    interfaces: Vec::new(),
                    theory: Vec::new(),
                    validation: Vec::new(),
                    theory_title: None,
                    status: ModuleStatus::Unreadable,
                    missing: Vec::new(),
                    size: entry.size,
                    line_count: 0,
                    error: Some(error),
                });
                continue;
            }
        };
        let parsed = parse_python_module(&text);
        let capped = cap_module_references(parsed.interfaces);
        surplus_references += capped.surplus;
        let mut interfaces = Vec::with_capacity(capped.interfaces.len());
        for parsed_interface in capped.interfaces {
            let theory = parsed_interface
                .theory
                .iter()
                .map(|reference| resolve_theory_reference(reference, &mut reader))
                .collect::<Vec<_>>();
            let validation = parsed_interface
                .validation
                .iter()
                .map(|reference| resolve_validation_reference(reference, &mut reader))
                .collect::<Vec<_>>();
            interfaces.push(AlgorithmInterface {
                name: parsed_interface.name,
                line: parsed_interface.line,
                end_line: parsed_interface.end_line,
                signature: parsed_interface.signature,
                parameters: parsed_interface.parameters,
                returns: parsed_interface.returns,
                summary: parsed_interface.summary,
                doc: parsed_interface.doc,
                theory,
                validation,
                is_public: parsed_interface.is_public,
                is_method: parsed_interface.is_method,
            });
        }
        let theory = dedupe_theory(
            interfaces
                .iter()
                .flat_map(|item| item.theory.iter().cloned())
                .collect(),
        );
        let validation = dedupe_validation(
            interfaces
                .iter()
                .flat_map(|item| item.validation.iter().cloned())
                .collect(),
        );
        let (status, missing) = module_status(&theory, &validation);
        let summary = if !parsed.summary.is_empty() {
            parsed.summary
        } else if let Some(item) = interfaces
            .iter()
            .find(|item| item.is_public && !item.summary.is_empty())
        {
            item.summary.clone()
        } else if let Some(item) = interfaces.iter().find(|item| !item.summary.is_empty()) {
            item.summary.clone()
        } else {
            String::new()
        };
        let theory_title = theory
            .iter()
            .find(|item| item.state == LinkState::Resolved && item.title.is_some())
            .and_then(|item| item.title.clone());
        let line_count = text.split('\n').count();
        modules.push(AlgorithmModule {
            id: entry.path.clone(),
            name,
            path: entry.path.clone(),
            doc: parsed.doc,
            summary,
            interfaces,
            theory,
            validation,
            theory_title,
            status,
            missing,
            size: entry.size,
            line_count,
            error: None,
        });
    }

    let truncated_files = module_files.len().saturating_sub(indexed.len());
    let counts = AlgorithmCounts {
        modules: modules.len(),
        linked: modules
            .iter()
            .filter(|module| module.status == ModuleStatus::Linked)
            .count(),
        partial: modules
            .iter()
            .filter(|module| module.status == ModuleStatus::Partial)
            .count(),
        pending: modules
            .iter()
            .filter(|module| module.status == ModuleStatus::Pending)
            .count(),
        unreadable: modules
            .iter()
            .filter(|module| module.status == ModuleStatus::Unreadable)
            .count(),
        unregistered: unregistered_total,
    };
    AlgorithmIndex {
        modules,
        unregistered: unregistered
            .into_iter()
            .take(MAX_UNREGISTERED_PREVIEW)
            .collect(),
        unregistered_total,
        truncated_files,
        counts,
        notices: if surplus_references > 0 {
            vec![format!(
                "共 {surplus_references} 条引用超出索引上限，已忽略（每个接口最多 {MAX_REFERENCES_PER_SYMBOL} 条，每个模块最多 {MAX_REFERENCES_PER_MODULE} 条）。"
            )]
        } else {
            Vec::new()
        },
    }
}

pub fn module_matches(module: &AlgorithmModule, query: &str) -> bool {
    let normalized = query.trim().to_lowercase();
    if normalized.is_empty() {
        return true;
    }
    let mut haystack = vec![
        module.name.clone(),
        module.path.clone(),
        module.summary.clone(),
        module.theory_title.clone().unwrap_or_default(),
    ];
    for item in &module.interfaces {
        haystack.push(item.name.clone());
        haystack.push(item.summary.clone());
    }
    for item in &module.theory {
        haystack.push(item.reference.clone());
    }
    for item in &module.validation {
        haystack.push(item.reference.clone());
    }
    haystack.join("\n").to_lowercase().contains(&normalized)
}

pub fn filter_modules<'a>(
    modules: &'a [AlgorithmModule],
    query: &str,
    filter: AlgorithmStatusFilter,
) -> Vec<&'a AlgorithmModule> {
    modules
        .iter()
        .filter(|module| {
            if filter == AlgorithmStatusFilter::Linked && module.status != ModuleStatus::Linked {
                return false;
            }
            if filter == AlgorithmStatusFilter::Attention && module.status == ModuleStatus::Linked {
                return false;
            }
            module_matches(module, query)
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq)]
pub struct CodeCandidate {
    pub path: String,
    pub start: u32,
    pub end: u32,
    pub symbol: String,
    pub score: i32,
    pub is_method: bool,
    pub reason: String,
}

const CANDIDATE_STOPWORDS: &[&str] = &[
    "the", "and", "for", "with", "that", "this", "from", "into", "are", "was", "were", "has",
    "have", "had", "not", "can", "will", "use", "used", "using", "its", "our", "their", "they",
    "them", "then", "than", "when", "where", "which", "while", "also", "such", "each", "any",
    "all", "one", "two", "over", "under", "between", "through", "after", "before", "def", "return",
    "class", "self", "import", "none", "true", "false", "model", "models", "data", "result",
    "results", "value", "values",
];

/// Split text into lowercase matching terms using the same rules as the
/// retained TypeScript candidate ranker.
pub fn candidate_terms(text: &str) -> Vec<String> {
    let characters = text.chars().collect::<Vec<_>>();
    let mut spaced = String::with_capacity(text.len() + 8);
    for (index, character) in characters.iter().copied().enumerate() {
        if index > 0
            && character.is_ascii_uppercase()
            && (characters[index - 1].is_ascii_lowercase()
                || characters[index - 1].is_ascii_digit())
        {
            spaced.push(' ');
        }
        spaced.push(character);
    }
    let spaced = spaced.to_ascii_lowercase();
    let mut terms = Vec::new();
    for raw in spaced.split(|character: char| !character.is_ascii_alphanumeric()) {
        if raw.len() < 3 || CANDIDATE_STOPWORDS.contains(&raw) {
            continue;
        }
        let term = if raw.len() > 3 && raw.ends_with('s') && !raw.ends_with("ss") {
            &raw[..raw.len() - 1]
        } else {
            raw
        };
        if !terms.iter().any(|existing| existing == term) {
            terms.push(term.to_string());
        }
    }
    terms
}

fn candidate_term_hits(terms: &HashSet<String>, text: &str, weight: i32) -> (i32, Vec<String>) {
    let mut hits = Vec::new();
    for term in candidate_terms(text) {
        if terms.contains(&term) && !hits.contains(&term) {
            hits.push(term);
        }
    }
    (hits.len() as i32 * weight, hits)
}

fn candidate_is_test_path(path: &str) -> bool {
    let lower = path.replace('\\', "/").to_ascii_lowercase();
    let segments = lower.split('/').collect::<Vec<_>>();
    if segments
        .iter()
        .take(segments.len().saturating_sub(1))
        .any(|segment| matches!(*segment, "test" | "tests" | "__tests__"))
    {
        return true;
    }
    let name = segments.last().copied().unwrap_or("");
    (name.starts_with("test_") && name.ends_with(".py"))
        || name.ends_with("_test.py")
        || name.contains(".test.")
        || name.contains(".spec.")
}

fn candidate_path_order(left: &str, right: &str) -> Ordering {
    left.to_ascii_lowercase()
        .cmp(&right.to_ascii_lowercase())
        .then_with(|| left.cmp(right))
}

struct CandidateInterfaceRef<'a> {
    name: &'a str,
    line: u32,
    end_line: u32,
    signature: &'a str,
    doc: &'a str,
    is_public: bool,
    is_method: bool,
}

fn collect_code_candidates<'a, I>(
    terms: &HashSet<String>,
    path: &str,
    module_doc: &str,
    interfaces: I,
    candidates: &mut Vec<CodeCandidate>,
) where
    I: IntoIterator<Item = CandidateInterfaceRef<'a>>,
{
    let path_hit = candidate_term_hits(terms, path, 2);
    let module_hit = candidate_term_hits(terms, module_doc, 1);
    for interface in interfaces {
        if !interface.is_public {
            continue;
        }
        let name_hit = candidate_term_hits(terms, interface.name, 2);
        let doc_text = format!("{} {}", interface.signature, interface.doc);
        let doc_hit = candidate_term_hits(terms, &doc_text, 1);
        let mut doc_terms = Vec::new();
        for term in doc_hit.1.iter().chain(module_hit.1.iter()) {
            if !doc_terms.contains(term) {
                doc_terms.push(term.clone());
            }
        }
        let coverage = if doc_terms.len() >= 3 { 2 } else { 0 };
        let score = name_hit.0 + doc_hit.0 + path_hit.0 + module_hit.0 + coverage;
        if score == 0 {
            continue;
        }
        let mut parts = Vec::new();
        if !name_hit.1.is_empty() {
            parts.push(format!(
                "名称: {}",
                name_hit
                    .1
                    .iter()
                    .take(3)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        if !doc_terms.is_empty() {
            parts.push(format!(
                "文档: {}",
                doc_terms
                    .iter()
                    .take(3)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        if !path_hit.1.is_empty() {
            parts.push(format!(
                "路径: {}",
                path_hit
                    .1
                    .iter()
                    .take(2)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        candidates.push(CodeCandidate {
            path: path.to_string(),
            start: interface.line,
            end: interface.end_line,
            symbol: interface.name.to_string(),
            score,
            is_method: interface.is_method,
            reason: parts.join("；"),
        });
    }
}

fn finish_code_candidates(mut candidates: Vec<CodeCandidate>, limit: usize) -> Vec<CodeCandidate> {
    candidates.sort_by(|left, right| {
        right
            .score
            .cmp(&left.score)
            .then_with(|| left.is_method.cmp(&right.is_method))
            .then_with(|| candidate_path_order(&left.path, &right.path))
            .then_with(|| left.start.cmp(&right.start))
    });
    candidates.truncate(limit);
    candidates
}

/// Rank public Python interfaces for a paper passage or theory selection.
/// The scoring and explanation rules match `suggestCodeCandidates` in the
/// retained TypeScript baseline.
pub fn suggest_code_candidates(
    selection: &str,
    files: &[(&str, &str)],
    limit: usize,
) -> Vec<CodeCandidate> {
    let terms = candidate_terms(selection)
        .into_iter()
        .collect::<HashSet<_>>();
    if terms.is_empty() || limit == 0 {
        return Vec::new();
    }
    let mut candidates = Vec::new();
    for (path, source) in files {
        if candidate_is_test_path(path) {
            continue;
        }
        let module = parse_python_module(source);
        collect_code_candidates(
            &terms,
            path,
            &module.doc,
            module
                .interfaces
                .iter()
                .map(|interface| CandidateInterfaceRef {
                    name: &interface.name,
                    line: interface.line,
                    end_line: interface.end_line,
                    signature: &interface.signature,
                    doc: &interface.doc,
                    is_public: interface.is_public,
                    is_method: interface.is_method,
                }),
            &mut candidates,
        );
    }
    finish_code_candidates(candidates, limit)
}

/// Rank interfaces from an already parsed algorithm index for local fallback.
/// This uses the same scoring rules as the raw-source ranker without reading
/// project files again.
pub fn suggest_index_candidates(
    selection: &str,
    modules: &[AlgorithmModule],
    limit: usize,
) -> Vec<CodeCandidate> {
    let terms = candidate_terms(selection)
        .into_iter()
        .collect::<HashSet<_>>();
    if terms.is_empty() || limit == 0 {
        return Vec::new();
    }
    let mut candidates = Vec::new();
    for module in modules {
        if candidate_is_test_path(&module.path) {
            continue;
        }
        collect_code_candidates(
            &terms,
            &module.path,
            &module.doc,
            module
                .interfaces
                .iter()
                .map(|interface| CandidateInterfaceRef {
                    name: &interface.name,
                    line: interface.line,
                    end_line: interface.end_line,
                    signature: &interface.signature,
                    doc: &interface.doc,
                    is_public: interface.is_public,
                    is_method: interface.is_method,
                }),
            &mut candidates,
        );
    }
    finish_code_candidates(candidates, limit)
}

/// Convert codebase-memory-mcp locations into the same candidate shape as the
/// local Python ranker. External locations keep their provider order.
pub fn memory_candidates(locations: &[CodeLocation]) -> Vec<CodeCandidate> {
    let mut candidates = Vec::with_capacity(locations.len());
    for location in locations {
        let path = location.path.trim();
        if path.is_empty() || location.start_line == 0 {
            continue;
        }
        let start = location.start_line;
        let end = location.end_line.max(start);
        let symbol = {
            let trimmed = location.symbol.trim();
            if !trimmed.is_empty() {
                trimmed.to_string()
            } else {
                path.rsplit('/').next().unwrap_or(path).to_string()
            }
        };
        let score = if location.score.is_finite() {
            location
                .score
                .round()
                .clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32
        } else {
            0
        };
        let reason = {
            let trimmed = location.reason.trim();
            if trimmed.is_empty() {
                "codebase-memory-mcp".to_string()
            } else {
                trimmed.to_string()
            }
        };
        candidates.push(CodeCandidate {
            path: path.to_string(),
            start,
            end,
            symbol,
            score,
            is_method: location.kind.trim().eq_ignore_ascii_case("method"),
            reason,
        });
    }
    candidates
}

/// Keep codebase-memory-mcp candidates first and fill gaps with local ones.
pub fn merge_code_candidates(
    primary: &[CodeCandidate],
    fallback: &[CodeCandidate],
    limit: usize,
) -> Vec<CodeCandidate> {
    let cap = if limit == 0 { 5 } else { limit.clamp(1, 8) };
    let mut merged: Vec<CodeCandidate> = Vec::new();
    for candidate in primary.iter().chain(fallback) {
        if merged.iter().any(|existing| {
            existing.path == candidate.path
                && (existing.symbol.eq_ignore_ascii_case(&candidate.symbol)
                    || (existing.start <= candidate.end && candidate.start <= existing.end))
        }) {
            continue;
        }
        merged.push(candidate.clone());
        if merged.len() >= cap {
            break;
        }
    }
    merged
}

pub fn load_code_roots(root: &Path) -> Result<Vec<String>, AppError> {
    let manifest_path = root.join("project.yaml");
    let metadata = match fs::symlink_metadata(&manifest_path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(vec!["code".to_string()]);
        }
        Err(error) => {
            return Err(AppError::Io(format!("无法读取 project.yaml：{error}")));
        }
    };
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(AppError::Validation(
            "project.yaml 不是普通文件。".to_string(),
        ));
    }
    if metadata.len() > MAX_PROJECT_MANIFEST_BYTES {
        return Err(AppError::Validation(
            "project.yaml 超过 64 KiB。".to_string(),
        ));
    }
    let file = File::open(&manifest_path)
        .map_err(|error| AppError::Io(format!("无法打开 project.yaml：{error}")))?;
    let mut bytes = Vec::new();
    file.take(MAX_PROJECT_MANIFEST_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| AppError::Io(format!("无法读取 project.yaml：{error}")))?;
    if bytes.len() as u64 > MAX_PROJECT_MANIFEST_BYTES {
        return Err(AppError::Validation(
            "project.yaml 超过 64 KiB。".to_string(),
        ));
    }
    let text = String::from_utf8(bytes)
        .map_err(|_| AppError::Validation("project.yaml 不是 UTF-8 文本。".to_string()))?;
    let manifest = parse_project_manifest(&text).map_err(AppError::Validation)?;
    Ok(normalized_code_roots(Some(&manifest.code_roots)))
}

fn normalized_code_roots(roots: Option<&[String]>) -> Vec<String> {
    let mut cleaned = roots
        .unwrap_or(&[])
        .iter()
        .map(|root| normalize_code_root(root))
        .filter(|root| !root.is_empty())
        .collect::<Vec<_>>();
    if cleaned.is_empty() {
        cleaned.push("code".to_string());
    }
    cleaned
}

fn normalize_code_root(root: &str) -> String {
    let mut value = root;
    if let Some(rest) = value.strip_prefix("./") {
        value = rest.trim_start_matches('/');
    }
    value.trim_end_matches('/').to_string()
}

fn is_code_path(path: &str, roots: &[String]) -> bool {
    roots
        .iter()
        .any(|root| path == root || path.starts_with(&format!("{root}/")))
}

fn path_depth(path: &str) -> usize {
    path.split('/').count()
}

fn compare_paths(left: &str, right: &str) -> Ordering {
    compare_names(left, right)
}

fn compare_names(left: &str, right: &str) -> Ordering {
    left.chars()
        .flat_map(char::to_lowercase)
        .cmp(right.chars().flat_map(char::to_lowercase))
        .then_with(|| left.cmp(right))
}

fn extension_of(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    match name.rsplit_once('.') {
        Some((_, extension)) => extension.to_lowercase(),
        None => String::new(),
    }
}

fn is_text_path(path: &str) -> bool {
    !BINARY_EXTENSIONS.contains(&extension_of(path).as_str())
}

fn is_python(path: &str) -> bool {
    path.to_ascii_lowercase().ends_with(".py")
}

fn is_test_path(path: &str) -> bool {
    let segments = path.split('/').collect::<Vec<_>>();
    if segments
        .iter()
        .any(|segment| *segment == "tests" || *segment == "__pycache__")
    {
        return true;
    }
    let name = segments.last().copied().unwrap_or("");
    let lower = name.to_ascii_lowercase();
    (lower.starts_with("test_") && lower.ends_with(".py"))
        || (lower.ends_with("_test.py") && lower.len() >= "_test.py".len())
}

fn module_name(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    if name.to_ascii_lowercase().ends_with(".py") {
        name[..name.len() - 3].to_string()
    } else {
        name.to_string()
    }
}

fn dedupe_theory(references: Vec<TheoryReference>) -> Vec<TheoryReference> {
    let mut seen = HashSet::new();
    references
        .into_iter()
        .filter(|reference| seen.insert(reference.reference.clone()))
        .collect()
}

fn dedupe_validation(references: Vec<ValidationReference>) -> Vec<ValidationReference> {
    let mut seen = HashSet::new();
    references
        .into_iter()
        .filter(|reference| seen.insert(reference.reference.clone()))
        .collect()
}

fn module_status(
    theory: &[TheoryReference],
    validation: &[ValidationReference],
) -> (ModuleStatus, Vec<String>) {
    let mut missing = Vec::new();
    let resolved_theory = theory.iter().any(|item| item.state == LinkState::Resolved);
    let resolved_validation = validation
        .iter()
        .any(|item| item.state == LinkState::Resolved);
    let broken = theory.iter().any(|item| item.state != LinkState::Resolved)
        || validation
            .iter()
            .any(|item| item.state != LinkState::Resolved);
    if theory.is_empty() {
        missing.push("缺少理论引用".to_string());
    }
    if validation.is_empty() {
        missing.push("缺少验证入口".to_string());
    }
    if !theory.is_empty() && !resolved_theory {
        missing.push("理论引用均未解析".to_string());
    }
    if !validation.is_empty() && !resolved_validation {
        missing.push("验证入口均未解析".to_string());
    }
    if broken {
        missing.push("存在失效引用".to_string());
    }
    if theory.is_empty() && validation.is_empty() {
        return (ModuleStatus::Pending, missing);
    }
    if resolved_theory && resolved_validation && !broken {
        return (ModuleStatus::Linked, missing);
    }
    (ModuleStatus::Partial, missing)
}

fn cap_module_references(interfaces: Vec<ParsedPythonInterface>) -> CappedInterfaces {
    let mut remaining = MAX_REFERENCES_PER_MODULE;
    let mut surplus = 0usize;
    let mut capped = Vec::with_capacity(interfaces.len());
    for mut item in interfaces {
        let theory_keep = item.theory.len().min(remaining);
        let theory_dropped = item.theory.len() - theory_keep;
        item.theory.truncate(theory_keep);
        remaining -= theory_keep;
        let validation_keep = item.validation.len().min(remaining);
        let validation_dropped = item.validation.len() - validation_keep;
        item.validation.truncate(validation_keep);
        remaining -= validation_keep;
        surplus += item.reference_surplus + theory_dropped + validation_dropped;
        capped.push(item);
    }
    CappedInterfaces {
        interfaces: capped,
        surplus,
    }
}

fn collect_project_entries(root: &Path) -> Vec<AlgorithmTreeEntry> {
    let mut entries = Vec::new();
    let mut truncated = false;
    walk_project_tree(root, root, 0, &mut entries, &mut truncated);
    entries
}

fn walk_project_tree(
    root: &Path,
    directory: &Path,
    depth: usize,
    entries: &mut Vec<AlgorithmTreeEntry>,
    truncated: &mut bool,
) {
    if entries.len() >= MAX_TREE_ENTRIES {
        *truncated = true;
        return;
    }
    let Ok(read) = fs::read_dir(directory) else {
        *truncated = true;
        return;
    };
    let mut children = Vec::new();
    for entry in read {
        let Ok(entry) = entry else {
            *truncated = true;
            continue;
        };
        let name = encode_component(&entry.file_name());
        if is_internal_hidden(&name) {
            continue;
        }
        let Ok(kind) = entry.file_type() else {
            *truncated = true;
            continue;
        };
        if kind.is_symlink() {
            continue;
        }
        let is_dir = kind.is_dir();
        if !is_dir && !kind.is_file() {
            continue;
        }
        if is_dir && is_skipped_dir(&name) {
            continue;
        }
        let Ok(path) = entry.path().canonicalize() else {
            *truncated = true;
            continue;
        };
        if !path.starts_with(root) {
            continue;
        }
        children.push((is_dir, name, path));
    }
    children.sort_by(|left, right| {
        right
            .0
            .cmp(&left.0)
            .then_with(|| compare_names(&left.1, &right.1))
    });
    for (is_dir, _, path) in children {
        if entries.len() >= MAX_TREE_ENTRIES {
            *truncated = true;
            return;
        }
        let relative = relative_path(root, &path);
        if is_dir {
            entries.push(AlgorithmTreeEntry::directory(relative));
            if depth + 1 < MAX_TREE_DEPTH {
                walk_project_tree(root, &path, depth + 1, entries, truncated);
            }
        } else {
            let size = fs::symlink_metadata(&path).ok().map(|meta| meta.len());
            entries.push(AlgorithmTreeEntry::file(relative, size));
        }
    }
}

fn is_internal_hidden(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower == ".heron"
        || lower == ".heron-ref"
        || lower == ".heron.lock"
        || lower.starts_with(".heron-apply-")
}

fn is_skipped_dir(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    SKIP_DIRS.iter().any(|dir| *dir == lower)
}

trait FileSource {
    fn exists(&self, path: &str) -> bool;
    fn read(&mut self, path: &str) -> Result<String, String>;
}

struct CachedProjectReader<F> {
    tree_files: HashSet<String>,
    read_file: F,
    cache: HashMap<String, Result<String, String>>,
}

impl<F> CachedProjectReader<F> {
    fn new(entries: &[AlgorithmTreeEntry], read_file: F) -> Self {
        let tree_files = entries
            .iter()
            .filter(|entry| entry.is_file)
            .map(|entry| entry.path.clone())
            .collect();
        Self {
            tree_files,
            read_file,
            cache: HashMap::new(),
        }
    }
}

impl<F> FileSource for CachedProjectReader<F>
where
    F: FnMut(&str) -> Result<String, String>,
{
    fn exists(&self, path: &str) -> bool {
        self.tree_files.contains(path)
    }

    fn read(&mut self, path: &str) -> Result<String, String> {
        if let Some(cached) = self.cache.get(path) {
            return cached.clone();
        }
        let result = if self.tree_files.contains(path) {
            (self.read_file)(path)
        } else {
            Err(format!("文件不存在: {path}"))
        };
        self.cache.insert(path.to_string(), result.clone());
        result
    }
}

fn normalize_project_path(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.contains('\\')
        || trimmed.is_empty()
        || trimmed.starts_with('/')
        || has_windows_drive_prefix(trimmed)
        || trimmed.contains('\0')
    {
        return None;
    }
    let segments = trimmed
        .split('/')
        .filter(|segment| !segment.is_empty() && *segment != ".")
        .collect::<Vec<_>>();
    if segments.iter().any(|segment| *segment == "..") {
        return None;
    }
    if segments.is_empty() {
        None
    } else {
        Some(segments.join("/"))
    }
}

fn has_windows_drive_prefix(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

fn is_pdf_path(path: &str) -> bool {
    extension_of(path) == "pdf"
}

fn split_once<'a>(value: &'a str, separator: &str) -> (&'a str, Option<&'a str>) {
    match value.find(separator) {
        Some(index) => (&value[..index], Some(&value[index + separator.len()..])),
        None => (value, None),
    }
}

fn resolve_theory_reference(reference: &str, reader: &mut impl FileSource) -> TheoryReference {
    let trimmed = reference.trim();
    let (raw_path, raw_anchor) = split_once(trimmed, "#");
    let path = normalize_project_path(raw_path);
    let anchor = raw_anchor
        .filter(|anchor| !anchor.trim().is_empty())
        .map(str::to_string);
    let Some(path) = path else {
        return TheoryReference {
            reference: trimmed.to_string(),
            path: raw_path.to_string(),
            anchor,
            state: LinkState::Unsafe,
            detail: Some("理论路径必须是项目内的相对路径".to_string()),
            title: None,
        };
    };
    if is_pdf_path(&path) {
        if !reader.exists(&path) {
            return TheoryReference {
                reference: trimmed.to_string(),
                path: path.clone(),
                anchor,
                state: LinkState::MissingFile,
                detail: Some(format!("未找到理论文档 {path}")),
                title: None,
            };
        }
        return TheoryReference {
            reference: trimmed.to_string(),
            path,
            anchor,
            state: LinkState::Resolved,
            detail: None,
            title: None,
        };
    }
    let result = reader.read(&path);
    let text = match result {
        Ok(text) => text,
        Err(error) => {
            return TheoryReference {
                reference: trimmed.to_string(),
                path: path.clone(),
                anchor,
                state: LinkState::MissingFile,
                detail: Some(if error.is_empty() {
                    format!("未找到理论文档 {path}")
                } else {
                    error
                }),
                title: None,
            };
        }
    };
    if let Some(anchor_value) = anchor.as_deref() {
        let slugs = heading_slugs(&text);
        if !slugs.contains(&slugify(anchor_value)) && !slugs.contains(anchor_value) {
            let detail = format!("未找到标题 #{anchor_value}");
            return TheoryReference {
                reference: trimmed.to_string(),
                path,
                anchor,
                state: LinkState::MissingAnchor,
                detail: Some(detail),
                title: markdown_title(&text),
            };
        }
    }
    TheoryReference {
        reference: trimmed.to_string(),
        path,
        anchor,
        state: LinkState::Resolved,
        detail: None,
        title: markdown_title(&text),
    }
}

fn resolve_validation_reference(
    reference: &str,
    reader: &mut impl FileSource,
) -> ValidationReference {
    let trimmed = reference.trim();
    let (raw_path, raw_test) = split_once(trimmed, "::");
    let path = normalize_project_path(raw_path);
    let test = raw_test
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    let Some(path) = path else {
        return ValidationReference {
            reference: trimmed.to_string(),
            path: raw_path.to_string(),
            test,
            state: LinkState::Unsafe,
            detail: Some("测试路径必须是项目内的相对路径".to_string()),
            line: None,
        };
    };
    let result = reader.read(&path);
    let text = match result {
        Ok(text) => text,
        Err(error) => {
            return ValidationReference {
                reference: trimmed.to_string(),
                path: path.clone(),
                test,
                state: LinkState::MissingFile,
                detail: Some(if error.is_empty() {
                    format!("未找到测试文件 {path}")
                } else {
                    error
                }),
                line: None,
            };
        }
    };
    if let Some(test_name) = test.as_deref() {
        match function_definition_line(&text, test_name) {
            Some(line) => ValidationReference {
                reference: trimmed.to_string(),
                path,
                test,
                state: LinkState::Resolved,
                detail: None,
                line: Some(line),
            },
            None => ValidationReference {
                detail: Some(format!("测试文件中未找到 {test_name}()")),
                reference: trimmed.to_string(),
                path,
                test,
                state: LinkState::MissingTest,
                line: None,
            },
        }
    } else {
        ValidationReference {
            reference: trimmed.to_string(),
            path,
            test,
            state: LinkState::Resolved,
            detail: None,
            line: None,
        }
    }
}

fn markdown_title(markdown: &str) -> Option<String> {
    let mut fallback: Option<String> = None;
    for line in markdown.split('\n') {
        let Some((hashes, content)) = parse_title_heading(line) else {
            continue;
        };
        let mut text = replace_markdown_links(content);
        text.retain(|character| !matches!(character, '*' | '_' | '`' | '~'));
        let text = text.trim().to_string();
        if text.is_empty() {
            continue;
        }
        if hashes == 1 {
            return Some(text);
        }
        if fallback.is_none() {
            fallback = Some(text);
        }
    }
    fallback
}

fn parse_title_heading(line: &str) -> Option<(usize, &str)> {
    let bytes = line.as_bytes();
    let mut index = 0usize;
    let mut whitespace_count = 0usize;
    while index < bytes.len() && whitespace_count < 4 {
        let character = line[index..].chars().next()?;
        if !character.is_whitespace() {
            break;
        }
        whitespace_count += 1;
        index += character.len_utf8();
    }
    if whitespace_count > 3 {
        return None;
    }
    let mut hashes = 0usize;
    while index < bytes.len() && bytes[index] == b'#' {
        hashes += 1;
        index += 1;
    }
    if hashes == 0 || hashes > 6 {
        return None;
    }
    let rest = &line[index..];
    if rest.is_empty() || !rest.chars().next()?.is_whitespace() {
        return None;
    }
    let mut content = rest.trim_start().trim_end();
    while content.ends_with('#') {
        content = content[..content.len() - 1].trim_end();
    }
    Some((hashes, content))
}

fn replace_markdown_links(value: &str) -> String {
    let mut output = String::with_capacity(value.len());
    let bytes = value.as_bytes();
    let mut index = 0usize;
    while index < bytes.len() {
        if bytes[index] == b'[' {
            if let Some(close_bracket) = value[index + 1..]
                .find(']')
                .map(|offset| index + 1 + offset)
            {
                let label = &value[index + 1..close_bracket];
                if !label.is_empty()
                    && value[close_bracket + 1..].starts_with('(')
                    && value[close_bracket + 1..].find(')').is_some()
                {
                    let open_paren = close_bracket + 1;
                    let close_paren = value[open_paren..]
                        .find(')')
                        .map(|offset| open_paren + offset)
                        .unwrap();
                    output.push_str(label);
                    index = close_paren + 1;
                    continue;
                }
            }
        }
        let character = value[index..].chars().next().unwrap();
        output.push(character);
        index += character.len_utf8();
    }
    output
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ParsedPythonInterface {
    name: String,
    line: u32,
    end_line: u32,
    signature: String,
    parameters: Vec<InterfaceParameter>,
    returns: Option<String>,
    doc: String,
    summary: String,
    theory: Vec<String>,
    validation: Vec<String>,
    reference_surplus: usize,
    is_public: bool,
    is_method: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ParsedPythonModule {
    doc: String,
    summary: String,
    interfaces: Vec<ParsedPythonInterface>,
}

struct CappedInterfaces {
    interfaces: Vec<ParsedPythonInterface>,
    surplus: usize,
}

#[derive(Clone, Debug)]
struct StringSpan {
    start: usize,
    content_start: usize,
    content_end: usize,
}

struct MaskedSource {
    masked: String,
    spans: Vec<StringSpan>,
    line_starts: Vec<usize>,
}

fn blank_non_newlines(text: &str) -> String {
    let bytes = text
        .as_bytes()
        .iter()
        .map(|byte| if *byte == b'\n' { b'\n' } else { b' ' })
        .collect::<Vec<_>>();
    String::from_utf8(bytes).expect("blanked source remains valid UTF-8")
}

fn line_starts_of(source: &str) -> Vec<usize> {
    let mut starts = vec![0usize];
    for (index, byte) in source.bytes().enumerate() {
        if byte == b'\n' {
            starts.push(index + 1);
        }
    }
    starts
}

fn offset_to_line(starts: &[usize], offset: usize) -> u32 {
    starts.partition_point(|start| *start <= offset) as u32
}

fn string_prefix_start(source: &[u8], quote_index: usize) -> usize {
    let mut start = quote_index;
    let mut count = 0usize;
    while start > 0 && count < 2 {
        let character = source[start - 1];
        if !matches!(
            character,
            b'r' | b'R' | b'b' | b'B' | b'f' | b'F' | b'u' | b'U'
        ) {
            break;
        }
        start -= 1;
        count += 1;
    }
    if start > 0 && (source[start - 1].is_ascii_alphanumeric() || source[start - 1] == b'_') {
        return quote_index;
    }
    start
}

struct ParsedString {
    end: usize,
    content_start: usize,
    content_end: usize,
}

fn read_string(source: &[u8], quote_index: usize) -> ParsedString {
    let quote = source[quote_index];
    let triple = source
        .get(quote_index..quote_index + 3)
        .is_some_and(|slice| slice == [quote, quote, quote]);
    let delimiter_len = if triple { 3 } else { 1 };
    let content_start = quote_index + delimiter_len;
    let mut index = content_start;
    while index < source.len() {
        let character = source[index];
        if character == b'\\' {
            index = (index + 2).min(source.len());
            continue;
        }
        if triple {
            if source
                .get(index..index + 3)
                .is_some_and(|slice| slice == [quote, quote, quote])
            {
                return ParsedString {
                    end: index + 3,
                    content_start,
                    content_end: index,
                };
            }
            index += 1;
            continue;
        }
        if character == quote {
            return ParsedString {
                end: index + 1,
                content_start,
                content_end: index,
            };
        }
        if character == b'\n' {
            return ParsedString {
                end: index,
                content_start,
                content_end: index,
            };
        }
        index += 1;
    }
    ParsedString {
        end: source.len(),
        content_start,
        content_end: source.len(),
    }
}

fn mask_source(source: &str) -> MaskedSource {
    let bytes = source.as_bytes();
    let mut spans = Vec::new();
    let mut parts = String::with_capacity(source.len());
    let mut index = 0usize;
    let mut code_start = 0usize;
    while index < bytes.len() {
        let character = bytes[index];
        if character == b'#' {
            parts.push_str(&source[code_start..index]);
            let end = bytes[index..]
                .iter()
                .position(|byte| *byte == b'\n')
                .map(|offset| index + offset)
                .unwrap_or(bytes.len());
            parts.push_str(&blank_non_newlines(&source[index..end]));
            index = end;
            code_start = end;
            continue;
        }
        if character == b'\'' || character == b'"' {
            let start = string_prefix_start(bytes, index);
            let parsed = read_string(bytes, index);
            parts.push_str(&source[code_start..start]);
            parts.push_str(&blank_non_newlines(&source[start..parsed.end]));
            spans.push(StringSpan {
                start,
                content_start: parsed.content_start,
                content_end: parsed.content_end,
            });
            index = parsed.end;
            code_start = parsed.end;
            continue;
        }
        index += 1;
    }
    parts.push_str(&source[code_start..]);
    MaskedSource {
        masked: parts,
        spans,
        line_starts: line_starts_of(source),
    }
}

fn line_bounds(starts: &[usize], length: usize, line: usize) -> (usize, usize) {
    let start = starts
        .get(line.saturating_sub(1))
        .copied()
        .unwrap_or(length);
    let end = starts.get(line).copied().unwrap_or(length);
    (start.min(length), end.min(length))
}

fn indent_width(line: &str) -> usize {
    let mut width = 0usize;
    for byte in line.bytes() {
        match byte {
            b' ' => width += 1,
            b'\t' => width += 4,
            _ => break,
        }
    }
    width
}

fn first_body_line(masked: &str, starts: &[usize], from_line: usize) -> Option<(usize, usize)> {
    for line in from_line..=starts.len() {
        let (start, end) = line_bounds(starts, masked.len(), line);
        if start >= masked.len() {
            break;
        }
        let text = &masked[start..end];
        if !text.trim().is_empty() {
            return Some((line, indent_width(text)));
        }
    }
    None
}

fn matching_paren(masked: &str, open: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (offset, character) in masked[open..].char_indices() {
        match character {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(open + offset);
                }
            }
            _ => {}
        }
    }
    None
}

fn skip_whitespace(text: &str, from: usize) -> usize {
    let base = from.min(text.len());
    for (offset, character) in text[base..].char_indices() {
        if !character.is_whitespace() {
            return base + offset;
        }
    }
    text.len()
}

fn top_level_colon(text: &str, from: usize) -> Option<usize> {
    let mut depth = 0isize;
    for (offset, character) in text[from.min(text.len())..].char_indices() {
        match character {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            ':' if depth == 0 => return Some(from.min(text.len()) + offset),
            _ => {}
        }
    }
    None
}

fn top_level_separator_index(text: &str, separator: char) -> Option<usize> {
    let characters = text.char_indices().collect::<Vec<_>>();
    let mut depth = 0isize;
    let mut index = 0usize;
    let mut quote: Option<char> = None;
    let mut triple = false;
    let mut escaped = false;
    while index < characters.len() {
        let (byte_index, character) = characters[index];
        if escaped {
            escaped = false;
            index += 1;
            continue;
        }
        if let Some(active_quote) = quote {
            if character == '\\' {
                escaped = true;
                index += 1;
                continue;
            }
            if triple {
                if characters.get(index..index + 3).is_some_and(|slice| {
                    slice
                        .iter()
                        .all(|(_, candidate)| *candidate == active_quote)
                }) {
                    index += 3;
                    quote = None;
                    triple = false;
                    continue;
                }
            } else if character == active_quote {
                quote = None;
            }
            index += 1;
            continue;
        }
        if character == '\'' || character == '"' {
            quote = Some(character);
            triple = characters
                .get(index..index + 3)
                .is_some_and(|slice| slice.iter().all(|(_, candidate)| *candidate == character));
            index += if triple { 3 } else { 1 };
            continue;
        }
        match character {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            value if value == separator && depth == 0 => return Some(byte_index),
            _ => {}
        }
        index += 1;
    }
    None
}

fn split_top_level(text: &str, separator: char) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut rest = text;
    while let Some(index) = top_level_separator_index(rest, separator) {
        parts.push(&rest[..index]);
        rest = &rest[index + separator.len_utf8()..];
    }
    parts.push(rest);
    parts
}

fn split_first_top_level(text: &str, separator: char) -> (&str, Option<&str>) {
    match top_level_separator_index(text, separator) {
        Some(index) => (&text[..index], Some(&text[index + separator.len_utf8()..])),
        None => (text, None),
    }
}

fn compact_whitespace(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn parse_parameters(raw: &str) -> Vec<InterfaceParameter> {
    let mut parameters = Vec::new();
    let mut keyword_only = false;
    for part in split_top_level(raw, ',') {
        let mut text = part.trim();
        if text.is_empty() || text == "/" {
            continue;
        }
        if text == "*" {
            keyword_only = true;
            continue;
        }
        let mut kind = if keyword_only {
            ParameterKind::KeywordOnly
        } else {
            ParameterKind::Positional
        };
        if let Some(rest) = text.strip_prefix("**") {
            kind = ParameterKind::KeywordVariadic;
            text = rest.trim();
        } else if let Some(rest) = text.strip_prefix('*') {
            kind = ParameterKind::Variadic;
            text = rest.trim();
            keyword_only = true;
        }
        let (before_default, default_after) = split_first_top_level(text, '=');
        let (name_part, annotation_after) = split_first_top_level(before_default, ':');
        let name = name_part.trim();
        if name.is_empty() {
            continue;
        }
        let annotation = annotation_after.map(str::trim).unwrap_or("");
        let default_value = default_after.map(|value| value.trim().to_string());
        parameters.push(InterfaceParameter {
            name: name.to_string(),
            annotation: (!annotation.is_empty()).then(|| annotation.to_string()),
            required: default_value.is_none()
                && !matches!(
                    kind,
                    ParameterKind::Variadic | ParameterKind::KeywordVariadic
                ),
            default_value,
            kind,
        });
    }
    parameters
}

fn clean_docstring(value: &str) -> String {
    let normalized = value.replace("\r\n", "\n").replace('\r', "\n");
    let mut lines = normalized
        .split('\n')
        .map(str::to_string)
        .collect::<Vec<_>>();
    while lines.first().is_some_and(|line| line.trim().is_empty()) {
        lines.remove(0);
    }
    if lines.is_empty() {
        return String::new();
    }
    lines[0] = lines[0].trim_end().to_string();
    let rest = lines
        .iter()
        .skip(1)
        .filter(|line| !line.trim().is_empty())
        .map(|line| line.replace('\t', "    "))
        .collect::<Vec<_>>();
    let indent = rest
        .iter()
        .map(|line| line.bytes().take_while(|byte| *byte == b' ').count())
        .min()
        .unwrap_or(0);
    let cleaned = lines
        .iter()
        .enumerate()
        .map(|(index, line)| {
            if index == 0 {
                return line.clone();
            }
            let expanded = line.replace('\t', "    ");
            let mut remove = 0usize;
            while remove < indent && expanded.as_bytes().get(remove) == Some(&b' ') {
                remove += 1;
            }
            expanded[remove..].to_string()
        })
        .collect::<Vec<_>>();
    cleaned.join("\n").trim().to_string()
}

fn doc_summary(doc: &str) -> String {
    let mut paragraph = String::new();
    for (index, line) in doc.split('\n').enumerate() {
        if index > 0 && line.trim().is_empty() {
            break;
        }
        if index > 0 {
            paragraph.push('\n');
        }
        paragraph.push_str(line);
    }
    compact_whitespace(&paragraph)
}

struct ParsedReferences {
    theory: Vec<String>,
    validation: Vec<String>,
    surplus: usize,
}

fn parse_references(doc: &str) -> ParsedReferences {
    let mut theory = Vec::new();
    let mut validation = Vec::new();
    for line in doc.split('\n') {
        let text = line.trim();
        if let Some(rest) = text.strip_prefix("Theory:") {
            theory.extend(split_references(rest));
        } else if let Some(rest) = text.strip_prefix("Validation:") {
            validation.extend(split_references(rest));
        }
    }
    let total = theory.len() + validation.len();
    if total <= MAX_REFERENCES_PER_SYMBOL {
        return ParsedReferences {
            theory,
            validation,
            surplus: 0,
        };
    }
    let kept_theory = theory
        .into_iter()
        .take(MAX_REFERENCES_PER_SYMBOL)
        .collect::<Vec<_>>();
    let remaining = MAX_REFERENCES_PER_SYMBOL.saturating_sub(kept_theory.len());
    let kept_validation = validation.into_iter().take(remaining).collect::<Vec<_>>();
    ParsedReferences {
        theory: kept_theory,
        validation: kept_validation,
        surplus: total - MAX_REFERENCES_PER_SYMBOL,
    }
}

fn split_references(value: &str) -> Vec<String> {
    value
        .split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(str::to_string)
        .collect()
}

fn first_docstring_span<'a>(
    spans: &'a [StringSpan],
    masked: &str,
    from: usize,
) -> Option<&'a StringSpan> {
    for span in spans {
        if span.start < from {
            continue;
        }
        let between = masked.get(from..span.start).unwrap_or("");
        if between.trim().is_empty() {
            return Some(span);
        }
        return None;
    }
    None
}

struct PythonParser<'a> {
    source: &'a str,
    masked: &'a str,
    spans: &'a [StringSpan],
    line_starts: &'a [usize],
}

impl<'a> PythonParser<'a> {
    fn parse_definition(
        &self,
        line: usize,
        name: &str,
        prefix: &str,
        is_method: bool,
    ) -> Option<ParsedPythonInterface> {
        let (line_start, _) = line_bounds(self.line_starts, self.masked.len(), line);
        let open = self.masked[line_start..]
            .find('(')
            .map(|offset| line_start + offset)?;
        let close = matching_paren(self.masked, open)?;
        let params_raw = &self.source[open + 1..close];
        let mut cursor = skip_whitespace(self.masked, close + 1);
        let mut returns: Option<String> = None;
        if self.masked[cursor..].starts_with("->") {
            let arrow = cursor + 2;
            if let Some(colon) = top_level_colon(self.masked, arrow) {
                let value = compact_whitespace(&self.source[arrow..colon]);
                returns = (!value.is_empty()).then_some(value);
                cursor = colon;
            }
        }
        let colon = if self.masked.as_bytes().get(cursor) == Some(&b':') {
            Some(cursor)
        } else {
            top_level_colon(self.masked, cursor)
        };
        let doc_span =
            colon.and_then(|value| first_docstring_span(self.spans, self.masked, value + 1));
        let doc = doc_span
            .map(|span| clean_docstring(&self.source[span.content_start..span.content_end]))
            .unwrap_or_default();
        let references = parse_references(&doc);
        let (line_start_bound, line_end_bound) =
            line_bounds(self.line_starts, self.masked.len(), line);
        let def_indent = indent_width(&self.masked[line_start_bound..line_end_bound]);
        let body_line = colon
            .map(|value| offset_to_line(self.line_starts, value) as usize)
            .unwrap_or(line);
        let mut end_line = offset_to_line(self.line_starts, colon.unwrap_or(0));
        for next in (body_line + 1)..=self.line_starts.len() {
            let (start, end) = line_bounds(self.line_starts, self.masked.len(), next);
            if start >= self.masked.len() {
                end_line = offset_to_line(self.line_starts, self.masked.len().saturating_sub(1));
                break;
            }
            let text = &self.masked[start..end];
            if text.trim().is_empty() {
                end_line = next as u32;
                continue;
            }
            if indent_width(text) <= def_indent {
                end_line = (next - 1) as u32;
                break;
            }
            end_line = next as u32;
        }
        let all_parameters = parse_parameters(params_raw);
        let receiver_removed = is_method
            && all_parameters
                .first()
                .is_some_and(|parameter| parameter.name == "self" || parameter.name == "cls");
        let parameters = if receiver_removed {
            all_parameters[1..].to_vec()
        } else {
            all_parameters
        };
        let signature_params = if receiver_removed {
            split_top_level(params_raw, ',')
                .into_iter()
                .skip(1)
                .collect::<Vec<_>>()
                .join(",")
        } else {
            params_raw.to_string()
        };
        let compact_params = compact_whitespace(&signature_params);
        let signature = match returns.as_ref() {
            Some(value) => format!("({compact_params}) -> {value}"),
            None => format!("({compact_params})"),
        };
        Some(ParsedPythonInterface {
            name: format!("{prefix}{name}"),
            line: line as u32,
            end_line,
            signature,
            parameters,
            returns,
            summary: doc_summary(&doc),
            doc,
            theory: references.theory,
            validation: references.validation,
            reference_surplus: references.surplus,
            is_public: !name.starts_with('_'),
            is_method,
        })
    }
}

fn parse_ascii_def(line: &str) -> Option<&str> {
    let rest = line.trim_start();
    let after_async = if let Some(rest) = rest.strip_prefix("async") {
        if !rest.chars().next().is_some_and(char::is_whitespace) {
            return None;
        }
        rest.trim_start()
    } else {
        rest
    };
    let after_def = after_async.strip_prefix("def")?;
    if !after_def.chars().next().is_some_and(char::is_whitespace) {
        return None;
    }
    let after_def = after_def.trim_start();
    let bytes = after_def.as_bytes();
    if bytes.is_empty() || !(bytes[0].is_ascii_alphabetic() || bytes[0] == b'_') {
        return None;
    }
    let mut end = 1usize;
    while end < bytes.len() && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_') {
        end += 1;
    }
    let name = &after_def[..end];
    let after_name = after_def[end..].trim_start();
    after_name.starts_with('(').then_some(name)
}

fn parse_ascii_class(line: &str) -> Option<&str> {
    let rest = line.trim_start().strip_prefix("class")?;
    if !rest.chars().next().is_some_and(char::is_whitespace) {
        return None;
    }
    let rest = rest.trim_start();
    let bytes = rest.as_bytes();
    if bytes.is_empty() || !(bytes[0].is_ascii_alphabetic() || bytes[0] == b'_') {
        return None;
    }
    let mut end = 1usize;
    while end < bytes.len() && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_') {
        end += 1;
    }
    Some(&rest[..end])
}

fn parse_unicode_def(line: &str) -> Option<&str> {
    let rest = line.trim_start();
    let after_async = if let Some(rest) = rest.strip_prefix("async") {
        if !rest.chars().next().is_some_and(char::is_whitespace) {
            return None;
        }
        rest.trim_start()
    } else {
        rest
    };
    let after_def = after_async.strip_prefix("def")?;
    if !after_def.chars().next().is_some_and(char::is_whitespace) {
        return None;
    }
    let after_def = after_def.trim_start();
    let mut iter = after_def.char_indices();
    let (_, first) = iter.next()?;
    if first != '_' && !first.is_alphabetic() {
        return None;
    }
    let mut end = first.len_utf8();
    for (offset, character) in iter {
        if character == '_' || character.is_alphabetic() || character.is_numeric() {
            end = offset + character.len_utf8();
        } else {
            break;
        }
    }
    let name = &after_def[..end];
    let after_name = after_def[end..].trim_start();
    after_name.starts_with('(').then_some(name)
}

fn function_definition_line(source: &str, name: &str) -> Option<u32> {
    let masked = mask_source(source);
    for line in 1..=masked.line_starts.len() {
        let (start, end) = line_bounds(&masked.line_starts, masked.masked.len(), line);
        if start >= masked.masked.len() {
            break;
        }
        let text = &masked.masked[start..end];
        if parse_unicode_def(text) == Some(name) {
            return Some(line as u32);
        }
    }
    None
}

fn parse_python_module(source: &str) -> ParsedPythonModule {
    let masked = mask_source(source);
    let module_span = first_docstring_span(&masked.spans, &masked.masked, 0);
    let module_doc = module_span
        .map(|span| clean_docstring(&source[span.content_start..span.content_end]))
        .unwrap_or_default();
    let parser = PythonParser {
        source,
        masked: &masked.masked,
        spans: &masked.spans,
        line_starts: &masked.line_starts,
    };
    let mut interfaces = Vec::new();
    let total_lines = masked.line_starts.len();
    for line in 1..=total_lines {
        let (start, end) = line_bounds(&masked.line_starts, masked.masked.len(), line);
        if start >= masked.masked.len() {
            break;
        }
        let text = &masked.masked[start..end];
        if text.trim().is_empty() || indent_width(text) != 0 {
            continue;
        }
        if let Some(name) = parse_ascii_def(text) {
            if let Some(parsed) = parser.parse_definition(line, name, "", false) {
                interfaces.push(parsed);
            }
            continue;
        }
        let Some(class_name) = parse_ascii_class(text) else {
            continue;
        };
        let Some((body_line, body_indent)) =
            first_body_line(&masked.masked, &masked.line_starts, line + 1)
        else {
            continue;
        };
        if body_indent == 0 {
            continue;
        }
        let prefix = format!("{class_name}.");
        for method_line in body_line..=total_lines {
            let (method_start, method_end) =
                line_bounds(&masked.line_starts, masked.masked.len(), method_line);
            if method_start >= masked.masked.len() {
                break;
            }
            let method_text = &masked.masked[method_start..method_end];
            if method_text.trim().is_empty() {
                continue;
            }
            let method_indent = indent_width(method_text);
            if method_indent < body_indent {
                break;
            }
            if method_indent != body_indent {
                continue;
            }
            if let Some(name) = parse_ascii_def(method_text) {
                if let Some(parsed) = parser.parse_definition(method_line, name, &prefix, true) {
                    interfaces.push(parsed);
                }
            }
        }
    }
    interfaces.sort_by_key(|item| item.line);
    ParsedPythonModule {
        summary: doc_summary(&module_doc),
        doc: module_doc,
        interfaces,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    const CONTRACT_FIXTURE: &str = include_str!(
        "../../../frontend/src/features/algorithms/__tests__/fixtures/reference-contract.json"
    );

    struct TestReader {
        files: HashSet<String>,
        contents: HashMap<String, String>,
        reads: Rc<RefCell<Vec<String>>>,
    }

    impl FileSource for TestReader {
        fn exists(&self, path: &str) -> bool {
            self.files.contains(path)
        }

        fn read(&mut self, path: &str) -> Result<String, String> {
            self.reads.borrow_mut().push(path.to_string());
            self.contents
                .get(path)
                .cloned()
                .ok_or_else(|| format!("文件不存在: {path}"))
        }
    }

    fn reader_for_case(case: &serde_json::Value) -> (TestReader, Rc<RefCell<Vec<String>>>) {
        let files = case["project_files"]
            .as_array()
            .unwrap()
            .iter()
            .map(|value| value.as_str().unwrap().to_string())
            .collect();
        let contents = case
            .get("contents")
            .and_then(serde_json::Value::as_object)
            .map(|object| {
                object
                    .iter()
                    .map(|(key, value)| {
                        (key.clone(), value.as_str().unwrap_or_default().to_string())
                    })
                    .collect()
            })
            .unwrap_or_default();
        let reads = Rc::new(RefCell::new(Vec::new()));
        (
            TestReader {
                files,
                contents,
                reads: Rc::clone(&reads),
            },
            reads,
        )
    }

    fn state_name(state: LinkState) -> &'static str {
        match state {
            LinkState::Resolved => "resolved",
            LinkState::MissingFile => "missing-file",
            LinkState::MissingAnchor => "missing-anchor",
            LinkState::MissingTest => "missing-test",
            LinkState::Unsafe => "unsafe",
        }
    }

    #[test]
    fn theory_reference_contract_matches_shared_fixture() {
        let fixture: serde_json::Value = serde_json::from_str(CONTRACT_FIXTURE).unwrap();
        let cases = fixture["theory_references"].as_array().unwrap();
        assert!(!cases.is_empty());
        for case in cases {
            let name = case["name"].as_str().unwrap();
            let reference = case["reference"].as_str().unwrap();
            let (mut reader, reads) = reader_for_case(case);
            let resolved = resolve_theory_reference(reference, &mut reader);
            assert_eq!(
                state_name(resolved.state),
                case["state"].as_str().unwrap(),
                "fixture `{name}`"
            );
            assert_eq!(
                resolved.state == LinkState::Resolved,
                case["linked"].as_bool().unwrap(),
                "fixture `{name}`"
            );
            if let Some(expected) = case.get("reads").and_then(serde_json::Value::as_array) {
                let expected = expected
                    .iter()
                    .map(|value| value.as_str().unwrap().to_string())
                    .collect::<Vec<_>>();
                assert_eq!(&*reads.borrow(), &expected, "fixture `{name}`");
            }
            if reference.contains(".pdf") {
                assert_eq!(resolved.title, None, "fixture `{name}`");
                assert!(reads.borrow().is_empty(), "fixture `{name}`");
            }
        }
    }

    #[test]
    fn validation_reference_contract_matches_shared_fixture() {
        let fixture: serde_json::Value = serde_json::from_str(CONTRACT_FIXTURE).unwrap();
        let cases = fixture["validation_references"].as_array().unwrap();
        assert!(!cases.is_empty());
        for case in cases {
            let name = case["name"].as_str().unwrap();
            let reference = case["reference"].as_str().unwrap();
            let (mut reader, reads) = reader_for_case(case);
            let resolved = resolve_validation_reference(reference, &mut reader);
            assert_eq!(
                state_name(resolved.state),
                case["state"].as_str().unwrap(),
                "fixture `{name}`"
            );
            assert_eq!(
                resolved.state == LinkState::Resolved,
                case["linked"].as_bool().unwrap(),
                "fixture `{name}`"
            );
            if let Some(expected) = case.get("reads").and_then(serde_json::Value::as_array) {
                let expected = expected
                    .iter()
                    .map(|value| value.as_str().unwrap().to_string())
                    .collect::<Vec<_>>();
                assert_eq!(&*reads.borrow(), &expected, "fixture `{name}`");
            }
            assert_eq!(
                resolved.line,
                case.get("line")
                    .and_then(serde_json::Value::as_u64)
                    .map(|value| value as u32),
                "fixture `{name}`"
            );
        }
    }

    #[test]
    fn normalizes_and_rejects_project_paths() {
        assert_eq!(normalize_project_path("theory\\notes.md"), None);
        assert_eq!(normalize_project_path("../outside.md"), None);
        assert_eq!(normalize_project_path("/theory/notes.md"), None);
        assert_eq!(normalize_project_path("C:/theory/notes.md"), None);
        assert_eq!(normalize_project_path("a\0b.md"), None);
        assert_eq!(
            normalize_project_path("./theory//notes.md"),
            Some("theory/notes.md".to_string())
        );
    }

    #[test]
    fn parses_python_interfaces_and_docstrings() {
        let source = r#""""Module summary."""

def solve(
    x: int,
    y: float = 1.0,
    *,
    flag: bool = False,
    **options: str,
) -> dict[str, int]:
    """Solve the model.

    More detail here.

    Theory: theory/a.md#method, papers/paper.pdf
    Validation: code/tests/test_model.py::test_solve
    """
    def nested():
        pass
    return {}

class Model:
    """Model docs."""

    def __init__(self, n: int):
        self.n = n

    async def forward(self, x, *, scale=1):
        """Forward pass.

        Validation: code/tests/test_model.py::test_forward
        """
        return x

def _hidden():
    """Hidden."""
"#;
        let parsed = parse_python_module(source);
        assert_eq!(parsed.summary, "Module summary.");
        let names = parsed
            .interfaces
            .iter()
            .map(|item| item.name.as_str())
            .collect::<Vec<_>>();
        assert_eq!(
            names,
            vec!["solve", "Model.__init__", "Model.forward", "_hidden"]
        );
        let solve = &parsed.interfaces[0];
        assert_eq!(solve.line, 3);
        assert_eq!(
            solve.signature,
            "(x: int, y: float = 1.0, *, flag: bool = False, **options: str,) -> dict[str, int]"
        );
        assert_eq!(
            solve
                .parameters
                .iter()
                .map(|item| item.kind)
                .collect::<Vec<_>>(),
            vec![
                ParameterKind::Positional,
                ParameterKind::Positional,
                ParameterKind::KeywordOnly,
                ParameterKind::KeywordVariadic
            ]
        );
        assert_eq!(solve.theory, vec!["theory/a.md#method", "papers/paper.pdf"]);
        assert_eq!(
            solve.validation,
            vec!["code/tests/test_model.py::test_solve"]
        );
        assert_eq!(solve.summary, "Solve the model.");
        let init = &parsed.interfaces[1];
        assert_eq!(init.signature, "(n: int)");
        assert_eq!(init.parameters.len(), 1);
        assert_eq!(init.parameters[0].name, "n");
        assert!(init.is_method);
        let forward = &parsed.interfaces[2];
        assert_eq!(forward.signature, "(x, *, scale=1)");
        assert!(forward.is_public);
        assert!(!parsed.interfaces[3].is_public);
    }

    #[test]
    fn cleans_docstrings_and_parses_parameter_edges() {
        assert_eq!(
            clean_docstring("\r\n\tFirst  \r\n\r\n\t\tSecond\tline\r\n"),
            "First\n\nSecond    line"
        );
        assert_eq!(
            doc_summary("One   line\ncontinued\n\nSecond"),
            "One line continued"
        );
        let params = parse_parameters("a, /, b: int = 2, *args: str, c=fn(1, 2), **kwargs");
        assert_eq!(params.len(), 5);
        assert_eq!(params[0].name, "a");
        assert!(params[0].required);
        assert_eq!(params[1].default_value.as_deref(), Some("2"));
        assert!(!params[1].required);
        assert_eq!(params[2].kind, ParameterKind::Variadic);
        assert!(!params[2].required);
        assert_eq!(params[3].kind, ParameterKind::KeywordOnly);
        assert_eq!(params[3].default_value.as_deref(), Some("fn(1, 2)"));
        assert_eq!(params[4].kind, ParameterKind::KeywordVariadic);
    }

    #[test]
    fn function_definition_line_ignores_strings_comments_and_aliases() {
        let source = "TEXT = \"\"\"\ndef test_fake():\n    pass\n\"\"\"\n# def test_comment():\n@decorator\ndef test_real():\n    def test_nested():\n        pass\n    return test_nested\ntest_alias = test_real\n";
        assert_eq!(function_definition_line(source, "test_real"), Some(7));
        assert_eq!(function_definition_line(source, "test_nested"), Some(8));
        assert_eq!(function_definition_line(source, "test_fake"), None);
        assert_eq!(function_definition_line(source, "test_comment"), None);
        assert_eq!(function_definition_line(source, "test_alias"), None);
        assert_eq!(function_definition_line(source, " test_real"), None);
        assert_eq!(
            function_definition_line("def 模型验证():\n    pass\n", "模型验证"),
            Some(1)
        );
    }

    #[test]
    fn caps_symbol_and_module_references_and_reports_surplus_once() {
        let total = 10_000usize;
        let mut source =
            String::from("\"\"\"Capped module.\"\"\"\n\ndef solve():\n    \"\"\"Solve.\n");
        for index in 0..total {
            source.push_str(&format!("    Theory: theory/t{index}.md\n"));
        }
        source.push_str("    \"\"\"\n    return 1\n");
        let mut entries = vec![AlgorithmTreeEntry::file("code/solve.py", Some(10))];
        for index in 0..total {
            entries.push(AlgorithmTreeEntry::file(
                format!("theory/t{index}.md"),
                Some(10),
            ));
        }
        let mut reads = Vec::new();
        let index = build_algorithm_index_from_entries(
            &entries,
            &AlgorithmIndexOptions::default(),
            |path| {
                reads.push(path.to_string());
                if path == "code/solve.py" {
                    Ok(source.clone())
                } else {
                    Ok("# Heading\n".to_string())
                }
            },
        );
        assert_eq!(index.modules.len(), 1);
        assert_eq!(index.modules[0].theory.len(), MAX_REFERENCES_PER_SYMBOL);
        assert_eq!(
            reads
                .iter()
                .filter(|path| path.starts_with("theory/"))
                .count(),
            MAX_REFERENCES_PER_SYMBOL
        );
        assert_eq!(index.notices.len(), 1);
        assert!(index.notices[0].contains(&(total - MAX_REFERENCES_PER_SYMBOL).to_string()));

        let per_function = vec![2usize; 100];
        let mut source = String::from("\"\"\"Capped module.\"\"\"\n");
        let mut entries = vec![AlgorithmTreeEntry::file("code/solve.py", Some(10))];
        for (function, count) in per_function.iter().enumerate() {
            source.push_str(&format!("\ndef solve_{function}():\n    \"\"\"Solve.\n"));
            for reference in 0..*count {
                source.push_str(&format!("    Theory: theory/t{function}_{reference}.md\n"));
                entries.push(AlgorithmTreeEntry::file(
                    format!("theory/t{function}_{reference}.md"),
                    Some(10),
                ));
            }
            source.push_str("    \"\"\"\n    return 1\n");
        }
        let mut reads = Vec::new();
        let index = build_algorithm_index_from_entries(
            &entries,
            &AlgorithmIndexOptions::default(),
            |path| {
                reads.push(path.to_string());
                if path == "code/solve.py" {
                    Ok(source.clone())
                } else {
                    Ok("# Heading\n".to_string())
                }
            },
        );
        assert_eq!(index.modules[0].theory.len(), MAX_REFERENCES_PER_MODULE);
        assert_eq!(
            reads
                .iter()
                .filter(|path| path.starts_with("theory/"))
                .count(),
            MAX_REFERENCES_PER_MODULE
        );
        assert!(index.notices[0].contains("168"));
    }

    #[test]
    fn indexes_roots_modules_unregistered_files_and_statuses() {
        let module = [
            "\"\"\"Module.\"\"\"",
            "def solve():",
            "    \"\"\"Solve.",
            "    Theory: theory/present.md",
            "    Theory: theory/absent.md",
            "    Validation: code/tests/test_ok.py::test_ok",
            "    \"\"\"",
            "    return 1",
        ]
        .join("\n");
        let entries = vec![
            AlgorithmTreeEntry::file("src/model.py", Some(100)),
            AlgorithmTreeEntry::file("code/legacy.py", Some(50)),
            AlgorithmTreeEntry::file("src/tests/test_model.py", Some(50)),
            AlgorithmTreeEntry::file("src/__init__.py", Some(2)),
            AlgorithmTreeEntry::file("src/notes.txt", Some(5)),
            AlgorithmTreeEntry::file("src/image.png", Some(5)),
            AlgorithmTreeEntry::file("theory/present.md", Some(10)),
            AlgorithmTreeEntry::file("code/tests/test_ok.py", Some(10)),
        ];
        let mut reads = Vec::new();
        let index = build_algorithm_index_from_entries(
            &entries,
            &AlgorithmIndexOptions {
                max_files: None,
                code_roots: Some(vec!["./src/".to_string()]),
            },
            |path| {
                reads.push(path.to_string());
                match path {
                    "src/model.py" => Ok(module.clone()),
                    "theory/present.md" => Ok("# Present\n".to_string()),
                    "code/tests/test_ok.py" => Ok("def test_ok():\n    pass\n".to_string()),
                    _ => Err(format!("unexpected read: {path}")),
                }
            },
        );
        assert_eq!(
            index
                .modules
                .iter()
                .map(|item| item.path.as_str())
                .collect::<Vec<_>>(),
            vec!["src/model.py"]
        );
        assert_eq!(index.modules[0].status, ModuleStatus::Partial);
        assert_eq!(index.modules[0].theory[0].state, LinkState::Resolved);
        assert_eq!(index.modules[0].theory[1].state, LinkState::MissingFile);
        assert_eq!(index.modules[0].validation[0].state, LinkState::Resolved);
        assert_eq!(index.modules[0].theory_title.as_deref(), Some("Present"));
        assert_eq!(index.modules[0].summary, "Module.");
        assert_eq!(index.modules[0].line_count, 8);
        assert_eq!(index.unregistered_total, 2);
        assert_eq!(index.unregistered[0].path, "src/__init__.py");
        assert_eq!(index.unregistered[1].path, "src/notes.txt");
        assert_eq!(
            reads,
            vec!["src/model.py", "theory/present.md", "code/tests/test_ok.py"]
        );
        assert_eq!(index.counts.partial, 1);
        assert_eq!(index.counts.unregistered, 2);
    }

    #[test]
    fn applies_module_limit_and_unreadable_modules() {
        let entries = (0..3)
            .map(|index| AlgorithmTreeEntry::file(format!("code/m{index}.py"), Some(10)))
            .collect::<Vec<_>>();
        let index = build_algorithm_index_from_entries(
            &entries,
            &AlgorithmIndexOptions {
                max_files: Some(2),
                code_roots: None,
            },
            |path| {
                if path == "code/m0.py" {
                    Err("无法解码".to_string())
                } else {
                    Ok("def solve():\n    return 1\n".to_string())
                }
            },
        );
        assert_eq!(index.modules.len(), 2);
        assert_eq!(index.truncated_files, 1);
        assert_eq!(index.modules[0].status, ModuleStatus::Unreadable);
        assert_eq!(index.modules[0].error.as_deref(), Some("无法解码"));
        assert_eq!(index.modules[1].status, ModuleStatus::Pending);
        assert_eq!(index.counts.unreadable, 1);
        assert_eq!(index.counts.pending, 1);
    }

    #[test]
    fn filters_and_searches_modules_like_the_surface() {
        let entries = vec![
            AlgorithmTreeEntry::file("code/alpha.py", Some(10)),
            AlgorithmTreeEntry::file("code/beta.py", Some(10)),
            AlgorithmTreeEntry::file("code/gamma.py", Some(10)),
            AlgorithmTreeEntry::file("theory/a.md", Some(10)),
            AlgorithmTreeEntry::file("code/tests/test_a.py", Some(10)),
        ];
        let index = build_algorithm_index_from_entries(
            &entries,
            &AlgorithmIndexOptions::default(),
            |path| {
                match path {
                "code/alpha.py" => Ok(
                    "def solve():\n    \"\"\"Alpha solver.\n    Theory: theory/a.md\n    Validation: code/tests/test_a.py::test_a\n    \"\"\"\n    return 1\n"
                        .to_string(),
                ),
                "code/beta.py" => Ok(
                    "def prepare():\n    \"\"\"Beta prep.\n    Theory: theory/a.md\n    \"\"\"\n    return 1\n"
                        .to_string(),
                ),
                "code/gamma.py" => Ok("def helper():\n    return 1\n".to_string()),
                "theory/a.md" => Ok("# Alpha theory\n".to_string()),
                "code/tests/test_a.py" => Ok("def test_a():\n    pass\n".to_string()),
                _ => Err(format!("unexpected read: {path}")),
            }
            },
        );
        assert_eq!(index.counts.linked, 1);
        assert_eq!(index.counts.partial, 1);
        assert_eq!(index.counts.pending, 1);
        assert_eq!(
            filter_modules(&index.modules, "", AlgorithmStatusFilter::Linked).len(),
            1
        );
        assert_eq!(
            filter_modules(&index.modules, "", AlgorithmStatusFilter::Attention).len(),
            2
        );
        assert_eq!(
            filter_modules(&index.modules, "prepare", AlgorithmStatusFilter::All)
                .first()
                .map(|module| module.path.as_str()),
            Some("code/beta.py")
        );
        assert_eq!(
            filter_modules(&index.modules, "alpha theory", AlgorithmStatusFilter::All)
                .first()
                .map(|module| module.path.as_str()),
            Some("code/alpha.py")
        );
    }

    #[test]
    fn markdown_title_matches_legacy_heading_rules() {
        assert_eq!(
            markdown_title("## Fallback\n# **Real** [Title](https://example.com)\n"),
            Some("Real Title".to_string())
        );
        assert_eq!(
            markdown_title("## `foo_bar()` setup ##\n"),
            Some("foobar() setup".to_string())
        );
        assert_eq!(markdown_title("No headings"), None);
    }

    #[test]
    fn candidate_terms_fold_plurals_camel_case_and_stopwords() {
        assert_eq!(
            candidate_terms("Data: trainDDPM inputs, models and results"),
            vec!["train", "ddpm", "input"]
        );
    }

    #[test]
    fn suggest_code_candidates_filters_tests_private_methods_and_explains_hits() {
        let files = [
            (
                "code/solver.py",
                r#""""Noise scheduler helpers."""

def _private_noise_scheduler():
    """Noise scheduler should stay hidden."""
    return 1

def noise_scheduler():
    """Reverse the noise scheduler with cosine updates."""
    return 2

class Trainer:
    def train_noise(self):
        """Train the noise model with scheduler updates."""
        return 3
"#,
            ),
            (
                "code/tests/test_solver.py",
                "def noise_scheduler():\n    \"\"\"Test noise scheduler.\"\"\"\n    return 0\n",
            ),
        ];
        let candidates = suggest_code_candidates("reverse noise scheduler cosine", &files, 5);
        assert_eq!(
            candidates
                .iter()
                .map(|candidate| candidate.symbol.as_str())
                .collect::<Vec<_>>(),
            vec!["noise_scheduler", "Trainer.train_noise"]
        );
        assert_eq!(candidates[0].path, "code/solver.py");
        assert_eq!(candidates[0].start, 7);
        assert_eq!(candidates[0].end, 10);
        assert!(candidates[0].reason.contains("名称: noise, scheduler"));
        assert!(candidates[0]
            .reason
            .contains("文档: reverse, noise, scheduler"));
        assert!(candidates[1].is_method);
        assert!(suggest_code_candidates("noise", &files, 0).is_empty());
        assert!(suggest_code_candidates("the and with", &files, 5).is_empty());
    }

    #[test]
    fn suggest_index_candidates_matches_raw_source_ranking() {
        let files = [(
            "code/solver.py",
            r#""""Noise scheduler helpers."""

def noise_scheduler():
    """Reverse the noise scheduler with cosine updates."""
    return 2

class Trainer:
    def train_noise(self):
        """Train the noise model with scheduler updates."""
        return 3
"#,
        )];
        let entries = [AlgorithmTreeEntry::file("code/solver.py", Some(156))];
        let index = build_algorithm_index_from_entries(
            &entries,
            &AlgorithmIndexOptions {
                max_files: Some(10),
                code_roots: Some(vec!["code".to_string()]),
            },
            |_| Ok(files[0].1.to_string()),
        );
        let query = "reverse noise scheduler cosine";
        let from_index = suggest_index_candidates(query, &index.modules, 5);
        let from_source = suggest_code_candidates(query, &files, 5);
        assert_eq!(from_index, from_source);
        assert_eq!(
            from_index
                .iter()
                .map(|candidate| candidate.symbol.as_str())
                .collect::<Vec<_>>(),
            vec!["noise_scheduler", "Trainer.train_noise"]
        );
    }

    #[test]
    fn native_alignment_candidates_match_legacy_ddpm_baseline() {
        let repository = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let config: Vec<serde_json::Value> = serde_json::from_str(
            &fs::read_to_string(repository.join("scripts/align-baselines.json"))
                .expect("alignment baseline config is readable"),
        )
        .expect("alignment baseline config is valid JSON");
        let pair = config
            .iter()
            .find(|pair| pair["name"] == "DDPM x ddpm-2d")
            .expect("DDPM alignment pair exists");
        let project = repository.join(pair["project"].as_str().unwrap());
        let sources = pair["files"]
            .as_array()
            .unwrap()
            .iter()
            .map(|value| {
                let relative = value.as_str().unwrap();
                let source = fs::read_to_string(project.join(relative)).unwrap();
                (relative.to_string(), source)
            })
            .collect::<Vec<_>>();
        let files = sources
            .iter()
            .map(|(path, source)| (path.as_str(), source.as_str()))
            .collect::<Vec<_>>();
        let mut recall1 = 0usize;
        let mut recall3 = 0usize;
        let mut first_candidates = Vec::new();
        let annotations = pair["annotations"].as_array().unwrap();
        for annotation in annotations {
            let quote = annotation[0].as_str().unwrap();
            let expected = annotation[1]
                .as_array()
                .unwrap()
                .iter()
                .map(|value| {
                    value
                        .as_str()
                        .unwrap()
                        .split('.')
                        .next()
                        .unwrap()
                        .to_string()
                })
                .collect::<HashSet<_>>();
            let picks = suggest_code_candidates(quote, &files, 3);
            if picks
                .first()
                .is_some_and(|candidate| expected.contains(&candidate.symbol))
            {
                recall1 += 1;
            }
            if picks
                .iter()
                .any(|candidate| expected.contains(&candidate.symbol))
            {
                recall3 += 1;
            }
            if first_candidates.is_empty() {
                first_candidates = picks
                    .iter()
                    .map(|candidate| candidate.symbol.clone())
                    .collect();
            }
        }
        assert_eq!(
            first_candidates,
            vec!["sample_ddpm", "train_ddpm", "eight_gaussians"]
        );
        assert_eq!((recall1, recall3, annotations.len()), (10, 10, 12));
        assert_eq!(
            pair["baseline"]["recall1"].as_u64().unwrap() as usize,
            recall1
        );
        assert_eq!(
            pair["baseline"]["recall3"].as_u64().unwrap() as usize,
            recall3
        );
    }

    #[test]
    fn memory_candidates_normalize_external_locations_before_local_fallbacks() {
        let locations = vec![
            CodeLocation {
                path: "  code/mha.py  ".to_string(),
                start_line: 83,
                end_line: 130,
                symbol: "forward".to_string(),
                kind: "method".to_string(),
                reason: "codebase-memory-mcp · 图检索 · Method".to_string(),
                score: 99.0,
            },
            CodeLocation {
                path: "code/fallback.py".to_string(),
                start_line: 9,
                end_line: 2,
                symbol: "   ".to_string(),
                kind: "function".to_string(),
                reason: " ".to_string(),
                score: 2.6,
            },
            CodeLocation {
                path: "      ".to_string(),
                start_line: 1,
                end_line: 1,
                symbol: "bad".to_string(),
                kind: "function".to_string(),
                reason: String::new(),
                score: 1.0,
            },
        ];
        let remote = memory_candidates(&locations);
        assert_eq!(remote.len(), 2);
        assert_eq!(remote[0].path, "code/mha.py");
        assert_eq!(remote[0].start, 83);
        assert_eq!(remote[0].end, 130);
        assert_eq!(remote[0].symbol, "forward");
        assert_eq!(remote[0].score, 99);
        assert!(remote[0].is_method);
        assert_eq!(remote[1].end, 9);
        assert_eq!(remote[1].symbol, "fallback.py");
        assert_eq!(remote[1].reason, "codebase-memory-mcp");
        assert_eq!(remote[1].score, 3);

        let local = suggest_code_candidates(
            "noise schedule",
            &[(
                "code/diffusion.py",
                "def noise_schedule():\n    \"\"\"Noise schedule helper.\"\"\"\n    return 1\n",
            )],
            5,
        );
        let merged = merge_code_candidates(&remote, &local, 5);
        assert_eq!(merged[0].path, "code/mha.py");
        assert!(merged.len() <= 5);
        assert!(merged[1..].iter().all(|item| item.path != "code/mha.py"));
        assert!(merged.iter().any(|item| item.path == "code/diffusion.py"));
    }

    #[test]
    fn merge_code_candidates_deduplicates_overlaps_and_clamps_limit() {
        let primary = memory_candidates(&[CodeLocation {
            path: "code/diffusion.py".to_string(),
            start_line: 3,
            end_line: 6,
            symbol: "noise_schedule".to_string(),
            kind: "function".to_string(),
            reason: "codebase-memory-mcp".to_string(),
            score: 10.0,
        }]);
        let fallback = suggest_code_candidates(
            "noise schedule",
            &[(
                "code/diffusion.py",
                "def noise_schedule():\n    \"\"\"Noise schedule helper.\"\"\"\n    return 1\n",
            )],
            5,
        );
        let merged = merge_code_candidates(&primary, &fallback, 5);
        assert_eq!(
            merged
                .iter()
                .filter(|candidate| {
                    candidate.path == "code/diffusion.py" && candidate.symbol == "noise_schedule"
                })
                .count(),
            1
        );
        assert_eq!(merge_code_candidates(&primary, &fallback, 0).len(), 1);
        assert_eq!(merge_code_candidates(&primary, &fallback, 1).len(), 1);

        let many = (0..12)
            .map(|index| CodeCandidate {
                path: format!("code/module_{index}.py"),
                start: 1,
                end: 2,
                symbol: format!("symbol_{index}"),
                score: 1,
                is_method: false,
                reason: String::new(),
            })
            .collect::<Vec<_>>();
        assert_eq!(merge_code_candidates(&many, &[], 99).len(), 8);
        assert_eq!(merge_code_candidates(&many, &[], 3).len(), 3);
    }
}
