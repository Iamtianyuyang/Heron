//! `algorithms` 的这一部分：从 `algorithms.rs` 原样切出，只是换了位置。

use super::*;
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

pub(crate) const CANDIDATE_STOPWORDS: &[&str] = &[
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

pub(crate) fn candidate_term_hits(
    terms: &HashSet<String>,
    text: &str,
    weight: i32,
) -> (i32, Vec<String>) {
    let mut hits = Vec::new();
    for term in candidate_terms(text) {
        if terms.contains(&term) && !hits.contains(&term) {
            hits.push(term);
        }
    }
    (hits.len() as i32 * weight, hits)
}

pub(crate) fn candidate_is_test_path(path: &str) -> bool {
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

pub(crate) fn candidate_path_order(left: &str, right: &str) -> Ordering {
    left.to_ascii_lowercase()
        .cmp(&right.to_ascii_lowercase())
        .then_with(|| left.cmp(right))
}

pub(crate) struct CandidateInterfaceRef<'a> {
    pub(crate) name: &'a str,
    pub(crate) line: u32,
    pub(crate) end_line: u32,
    pub(crate) signature: &'a str,
    pub(crate) doc: &'a str,
    pub(crate) is_public: bool,
    pub(crate) is_method: bool,
}

pub(crate) fn collect_code_candidates<'a, I>(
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

pub(crate) fn finish_code_candidates(
    mut candidates: Vec<CodeCandidate>,
    limit: usize,
) -> Vec<CodeCandidate> {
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

pub(crate) fn normalized_code_roots(roots: Option<&[String]>) -> Vec<String> {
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

pub(crate) fn normalize_code_root(root: &str) -> String {
    let mut value = root;
    if let Some(rest) = value.strip_prefix("./") {
        value = rest.trim_start_matches('/');
    }
    value.trim_end_matches('/').to_string()
}

pub(crate) fn is_code_path(path: &str, roots: &[String]) -> bool {
    roots
        .iter()
        .any(|root| path == root || path.starts_with(&format!("{root}/")))
}

pub(crate) fn path_depth(path: &str) -> usize {
    path.split('/').count()
}

pub(crate) fn compare_paths(left: &str, right: &str) -> Ordering {
    compare_names(left, right)
}

pub(crate) fn compare_names(left: &str, right: &str) -> Ordering {
    left.chars()
        .flat_map(char::to_lowercase)
        .cmp(right.chars().flat_map(char::to_lowercase))
        .then_with(|| left.cmp(right))
}

pub(crate) fn extension_of(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    match name.rsplit_once('.') {
        Some((_, extension)) => extension.to_lowercase(),
        None => String::new(),
    }
}

pub(crate) fn is_text_path(path: &str) -> bool {
    !BINARY_EXTENSIONS.contains(&extension_of(path).as_str())
}

pub(crate) fn is_python(path: &str) -> bool {
    path.to_ascii_lowercase().ends_with(".py")
}

pub(crate) fn is_test_path(path: &str) -> bool {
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
