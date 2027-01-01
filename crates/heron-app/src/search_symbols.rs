use std::cmp::Ordering;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use heron_domain::links::Region;
use heron_index::{
    index_c_family, index_plugin, plugin_signature, IndexDiagnostic, PluginSignature,
};

use heron_domain::AppError;

const MAX_QUERY_CHARS: usize = 200;
const DEFAULT_SYMBOL_LIMIT: usize = 60;
const DEFAULT_REGION_LIMIT: usize = 60;
const MAX_SYMBOL_LIMIT: usize = 200;
const MAX_REGION_LIMIT: usize = 200;
const MAX_CACHED_ROOTS: usize = 4;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SymbolHit {
    pub path: String,
    pub name: String,
    pub qualified_name: String,
    pub line: u32,
    pub end_line: u32,
    pub language: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SymbolSearchResult {
    pub symbols: Vec<SymbolHit>,
    pub diagnostics: Vec<IndexDiagnostic>,
    /// Index-level failures. Readable symbols from the other language family
    /// remain available in `symbols`.
    pub errors: Vec<String>,
    pub scanned: u32,
    pub truncated: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegionSearchHit {
    pub region_id: String,
    pub path: String,
    pub label: String,
    pub summary: String,
    pub quote: String,
}

#[derive(Clone, Debug)]
struct IndexedSymbol {
    path: String,
    name: String,
    qualified_name: String,
    line: u32,
    end_line: u32,
    language: &'static str,
}

#[derive(Debug)]
struct IndexedProject {
    symbols: Vec<IndexedSymbol>,
    diagnostics: Vec<IndexDiagnostic>,
    errors: Vec<String>,
}

struct CachedIndex {
    root: PathBuf,
    signature: PluginSignature,
    index: Arc<IndexedProject>,
}

static INDEX_CACHE: OnceLock<Mutex<Vec<CachedIndex>>> = OnceLock::new();

pub fn search_project_symbols(
    root: &Path,
    query: &str,
    limit: Option<usize>,
) -> Result<SymbolSearchResult, AppError> {
    let needle = query.trim().to_lowercase();
    if needle.chars().count() > MAX_QUERY_CHARS {
        return Err(AppError::Validation("搜索词过长".to_string()));
    }
    let root =
        fs::canonicalize(root).map_err(|_| AppError::Validation("项目目录不可用".to_string()))?;
    if !root.is_dir() {
        return Err(AppError::Validation("项目目录不可用".to_string()));
    }
    let limit = limit
        .unwrap_or(DEFAULT_SYMBOL_LIMIT)
        .clamp(1, MAX_SYMBOL_LIMIT);
    let index = cached_index(&root);
    let mut matches = index
        .symbols
        .iter()
        .filter_map(|symbol| {
            let rank = if needle.is_empty() {
                Some(0)
            } else {
                symbol_rank(&needle, symbol)
            }?;
            Some((rank, symbol))
        })
        .collect::<Vec<_>>();
    matches.sort_by(|left, right| {
        if needle.is_empty() {
            return left
                .1
                .path
                .cmp(&right.1.path)
                .then(left.1.line.cmp(&right.1.line))
                .then(left.1.qualified_name.cmp(&right.1.qualified_name));
        }
        left.0
            .cmp(&right.0)
            .then(left.1.path.cmp(&right.1.path))
            .then(left.1.line.cmp(&right.1.line))
            .then(left.1.qualified_name.cmp(&right.1.qualified_name))
    });
    let matched_count = matches.len();
    let symbols = matches
        .into_iter()
        .take(limit)
        .map(|(_, symbol)| SymbolHit {
            path: symbol.path.clone(),
            name: symbol.name.clone(),
            qualified_name: symbol.qualified_name.clone(),
            line: symbol.line,
            end_line: symbol.end_line,
            language: symbol.language.to_string(),
        })
        .collect();
    Ok(SymbolSearchResult {
        symbols,
        diagnostics: index.diagnostics.clone(),
        errors: index.errors.clone(),
        scanned: index.symbols.len().min(u32::MAX as usize) as u32,
        truncated: matched_count > limit,
    })
}

pub fn search_regions(
    regions: &[Region],
    query: &str,
    limit: Option<usize>,
) -> Result<Vec<RegionSearchHit>, AppError> {
    let needle = query.trim().to_lowercase();
    if needle.chars().count() > MAX_QUERY_CHARS {
        return Err(AppError::Validation("搜索词过长".to_string()));
    }
    if needle.is_empty() {
        return Ok(Vec::new());
    }
    let limit = limit
        .unwrap_or(DEFAULT_REGION_LIMIT)
        .clamp(1, MAX_REGION_LIMIT);
    let mut matches = regions
        .iter()
        .filter(|region| !region.muted && !region.theory.path.starts_with("experiments/"))
        .filter_map(|region| {
            let label = region.label.to_lowercase();
            let summary = region.summary.to_lowercase();
            let quote = region.theory.start.text.to_lowercase();
            let rank = if label.contains(&needle) {
                0_u8
            } else if summary.contains(&needle) {
                1_u8
            } else if quote.contains(&needle) {
                2_u8
            } else {
                return None;
            };
            Some((rank, region))
        })
        .collect::<Vec<_>>();
    matches.sort_by(|left, right| {
        left.0
            .cmp(&right.0)
            .then_with(|| compare_ci(&left.1.label, &right.1.label))
            .then_with(|| left.1.theory.path.cmp(&right.1.theory.path))
            .then_with(|| left.1.id.cmp(&right.1.id))
    });
    Ok(matches
        .into_iter()
        .take(limit)
        .map(|(_, region)| RegionSearchHit {
            region_id: region.id.clone(),
            path: region.theory.path.clone(),
            label: region.label.clone(),
            summary: region.summary.clone(),
            quote: region.theory.start.text.clone(),
        })
        .collect())
}

fn symbol_rank(needle: &str, symbol: &IndexedSymbol) -> Option<u32> {
    let name = symbol.name.to_lowercase();
    if name == needle {
        return Some(0);
    }
    if name.starts_with(needle) {
        return Some(8 + name.chars().count() as u32);
    }
    if let Some(index) = name.find(needle) {
        return Some(24 + index as u32);
    }
    let qualified = symbol.qualified_name.to_lowercase();
    if qualified == needle {
        return Some(40);
    }
    if qualified.starts_with(needle) {
        return Some(46 + qualified.chars().count() as u32);
    }
    if let Some(index) = qualified.find(needle) {
        return Some(64 + index as u32);
    }
    let path = symbol.path.to_lowercase();
    if let Some(index) = path.find(needle) {
        return Some(84 + index as u32);
    }
    fuzzy_rank(needle, &name).map(|(gaps, length)| 120 + gaps * 8 + length)
}

fn fuzzy_rank(needle: &str, candidate: &str) -> Option<(u32, u32)> {
    let chars = candidate.chars().collect::<Vec<_>>();
    let mut cursor = 0_usize;
    let mut gaps = 0_u32;
    let mut last = None;
    for wanted in needle.chars() {
        let offset = chars[cursor..]
            .iter()
            .position(|actual| *actual == wanted)?;
        let index = cursor + offset;
        if last
            .replace(index)
            .is_some_and(|previous| index > previous + 1)
        {
            gaps += 1;
        }
        cursor = index + 1;
    }
    Some((gaps, chars.len().min(u32::MAX as usize) as u32))
}

fn compare_ci(left: &str, right: &str) -> Ordering {
    left.chars()
        .flat_map(char::to_lowercase)
        .cmp(right.chars().flat_map(char::to_lowercase))
        .then_with(|| left.cmp(right))
}

fn cached_index(root: &Path) -> Arc<IndexedProject> {
    let signature = plugin_signature(root).ok();
    if let Some(signature) = &signature {
        let cache = INDEX_CACHE
            .get_or_init(|| Mutex::new(Vec::new()))
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(cached) = cache
            .iter()
            .find(|entry| entry.root == root && entry.signature == *signature)
        {
            return Arc::clone(&cached.index);
        }
    }
    let built = Arc::new(build_index(root));
    if built.errors.is_empty() {
        if let Ok(after) = plugin_signature(root) {
            if signature.as_ref() == Some(&after) {
                let mut cache = INDEX_CACHE
                    .get_or_init(|| Mutex::new(Vec::new()))
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                cache.retain(|entry| entry.root != root);
                cache.push(CachedIndex {
                    root: root.to_path_buf(),
                    signature: after,
                    index: Arc::clone(&built),
                });
                while cache.len() > MAX_CACHED_ROOTS {
                    cache.remove(0);
                }
            }
        }
    }
    built
}

fn build_index(root: &Path) -> IndexedProject {
    let (python, c_family) = std::thread::scope(|scope| {
        let python = scope.spawn(|| index_plugin(root));
        let c_family = scope.spawn(|| index_c_family(root));
        (python.join(), c_family.join())
    });
    let mut symbols = Vec::new();
    let mut diagnostics = Vec::new();
    let mut errors = Vec::new();
    match python {
        Ok(Ok(result)) => {
            for symbol in result.symbols {
                if !is_searchable_symbol_path(&symbol.relative_path) {
                    continue;
                }
                let name = simple_python_name(&symbol.qualified_name);
                symbols.push(IndexedSymbol {
                    path: symbol.relative_path,
                    name,
                    qualified_name: symbol.qualified_name,
                    line: symbol.start_line,
                    end_line: symbol.end_line,
                    language: "Python",
                });
            }
            diagnostics.extend(result.diagnostics);
        }
        Ok(Err(error)) => errors.push(format!("Python 符号索引失败：{error}")),
        Err(_) => errors.push("Python 符号索引线程异常退出".to_string()),
    }
    match c_family {
        Ok(Ok(result)) => {
            for symbol in result.symbols {
                if !is_searchable_symbol_path(&symbol.relative_path) {
                    continue;
                }
                let language = c_family_language(&symbol.relative_path);
                symbols.push(IndexedSymbol {
                    path: symbol.relative_path,
                    name: symbol.name.clone(),
                    qualified_name: symbol.name,
                    line: symbol.start_line,
                    end_line: symbol.end_line,
                    language,
                });
            }
            diagnostics.extend(result.diagnostics);
        }
        Ok(Err(error)) => errors.push(format!("C/C++/CUDA 符号索引失败：{error}")),
        Err(_) => errors.push("C/C++/CUDA 符号索引线程异常退出".to_string()),
    }
    diagnostics.sort_by(|left, right| {
        left.path
            .cmp(&right.path)
            .then_with(|| left.reason.cmp(&right.reason))
    });
    diagnostics.dedup();
    IndexedProject {
        symbols,
        diagnostics,
        errors,
    }
}

fn simple_python_name(qualified_name: &str) -> String {
    qualified_name
        .rsplit('.')
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or(qualified_name)
        .to_string()
}

fn is_searchable_symbol_path(path: &str) -> bool {
    !path.starts_with("experiments/")
}

fn c_family_language(path: &str) -> &'static str {
    let extension = Path::new(path)
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    match extension.as_str() {
        "c" => "C",
        "h" => "C/C++",
        "cpp" | "cc" | "cxx" | "hpp" => "C++",
        "cu" | "cuh" => "CUDA",
        _ => "C/C++",
    }
}
