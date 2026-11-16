use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use heron_domain::manifest::ModuleManifest;

use heron_domain::{discover_modules, DiscoveryReport};

static SYMBOL_CACHE: OnceLock<Mutex<HashMap<String, Vec<SymbolSummary>>>> = OnceLock::new();

pub const MODULE_SOURCE_LIMIT: u64 = 2 * 1024 * 1024;
const TEXT_EXTENSIONS: [&str; 8] = ["py", "md", "txt", "toml", "yaml", "yml", "json", "cfg"];

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct ModuleSummary {
    pub id: String,
    pub name: String,
    pub version: String,
    pub root: String,
    pub revision: String,
    pub revision_kind: String,
    pub dirty: bool,
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct ModuleList {
    pub modules: Vec<ModuleSummary>,
    pub errors: Vec<ModuleLoadFailure>,
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct ModuleLoadFailure {
    pub path: String,
    pub message: String,
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct ModuleDetail {
    pub summary: ModuleSummary,
    pub theory: String,
    pub assumptions: Vec<String>,
    pub parameters: Vec<ParameterView>,
    pub missing_paths: Vec<String>,
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct ParameterView {
    pub name: String,
    pub kind: String,
    pub required: bool,
    pub unit: Option<String>,
    pub default: Option<String>,
    pub minimum: Option<f64>,
    pub maximum: Option<f64>,
    pub exclusive_minimum: Option<f64>,
    pub exclusive_maximum: Option<f64>,
    pub options: Vec<String>,
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct SourceFile {
    pub path: String,
    pub content: String,
    pub start_line: Option<u32>,
    pub end_line: Option<u32>,
}

pub fn discover(root: &Path) -> Result<DiscoveryReport, String> {
    discover_modules(root).map_err(|error| format!("cannot scan modules: {error}"))
}

pub fn list(root: &Path) -> Result<ModuleList, String> {
    let report = discover(root)?;
    let mut modules = Vec::new();
    let mut errors: Vec<ModuleLoadFailure> = report
        .errors
        .into_iter()
        .map(|error| ModuleLoadFailure {
            path: error.path.display().to_string(),
            message: error.message,
        })
        .collect();
    for module in &report.modules {
        match summary(module) {
            Ok(summary) => modules.push(summary),
            Err(message) => errors.push(ModuleLoadFailure {
                path: module.root.display().to_string(),
                message,
            }),
        }
    }
    Ok(ModuleList { modules, errors })
}

pub fn detail(root: &Path, module_id: &str) -> Result<ModuleDetail, String> {
    let report = discover(root)?;
    let module = find(&report, module_id)?;
    let theory = fs::read_to_string(module.root.join(&module.manifest.science.theory))
        .map_err(|error| format!("cannot read theory: {error}"))?;
    let missing_paths = module
        .manifest
        .validation
        .tests
        .iter()
        .filter(|path| !module.root.join(path).is_file())
        .cloned()
        .collect();
    Ok(ModuleDetail {
        summary: summary(module)?,
        theory,
        assumptions: module.manifest.science.assumptions.clone(),
        parameters: parameter_views(&module.manifest),
        missing_paths,
    })
}

fn parameter_views(manifest: &ModuleManifest) -> Vec<ParameterView> {
    use heron_domain::parameters::ParameterSpec;
    manifest
        .parameters
        .iter()
        .map(|(name, spec)| {
            let (
                kind,
                unit,
                default,
                minimum,
                maximum,
                exclusive_minimum,
                exclusive_maximum,
                options,
            ) = match spec {
                ParameterSpec::Integer(spec) => (
                    "integer",
                    spec.unit.clone(),
                    spec.default.map(|value| value.to_string()),
                    spec.minimum.map(|value| value as f64),
                    spec.maximum.map(|value| value as f64),
                    spec.exclusive_minimum.map(|value| value as f64),
                    spec.exclusive_maximum.map(|value| value as f64),
                    Vec::new(),
                ),
                ParameterSpec::Number(spec) => (
                    "number",
                    spec.unit.clone(),
                    spec.default.map(|value| value.to_string()),
                    spec.minimum,
                    spec.maximum,
                    spec.exclusive_minimum,
                    spec.exclusive_maximum,
                    Vec::new(),
                ),
                ParameterSpec::Boolean(spec) => (
                    "boolean",
                    None,
                    spec.default.map(|value| value.to_string()),
                    None,
                    None,
                    None,
                    None,
                    Vec::new(),
                ),
                ParameterSpec::String(spec) => (
                    "string",
                    None,
                    spec.default.clone(),
                    None,
                    None,
                    None,
                    None,
                    Vec::new(),
                ),
                ParameterSpec::Enum(spec) => (
                    "enum",
                    None,
                    spec.default.clone(),
                    None,
                    None,
                    None,
                    None,
                    spec.options.clone(),
                ),
                ParameterSpec::File(_) => ("file", None, None, None, None, None, None, Vec::new()),
            };
            ParameterView {
                name: name.clone(),
                kind: kind.to_string(),
                required: spec.is_required(),
                unit,
                default,
                minimum,
                maximum,
                exclusive_minimum,
                exclusive_maximum,
                options,
            }
        })
        .collect()
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct SymbolLink {
    pub reference: String,
    pub status: String,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct SymbolSummary {
    pub stable_id: String,
    pub relative_path: String,
    pub qualified_name: String,
    pub start_line: u32,
    pub end_line: u32,
    pub theory: Vec<SymbolLink>,
    pub validation: Vec<SymbolLink>,
}

pub fn symbols(root: &Path, module_id: &str) -> Result<Vec<SymbolSummary>, String> {
    let report = discover(root)?;
    let module = find(&report, module_id)?;
    let revision = heron_store::revision(&module.root)?;
    let key = format!("{}|{}", module.root.display(), revision.id);
    let cache = SYMBOL_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(cached) = cache
        .lock()
        .map_err(|_| "symbol cache is poisoned".to_string())?
        .get(&key)
    {
        return Ok(cached.clone());
    }
    let indexed = heron_index::index_module(&module.root)?;
    let summaries: Vec<SymbolSummary> = indexed
        .into_iter()
        .map(|symbol| SymbolSummary {
            stable_id: format!(
                "{}::{}::{}::{}",
                module.manifest.id, symbol.relative_path, symbol.qualified_name, revision.id
            ),
            relative_path: symbol.relative_path,
            qualified_name: symbol.qualified_name,
            start_line: symbol.start_line,
            end_line: symbol.end_line,
            theory: symbol.theory.into_iter().map(link).collect(),
            validation: symbol.validation.into_iter().map(link).collect(),
        })
        .collect();
    cache
        .lock()
        .map_err(|_| "symbol cache is poisoned".to_string())?
        .insert(key, summaries.clone());
    Ok(summaries)
}

fn link<T>(link: T) -> SymbolLink
where
    T: Into<LinkParts>,
{
    let parts: LinkParts = link.into();
    SymbolLink {
        reference: parts.reference,
        status: parts.status,
        reason: parts.reason,
    }
}

struct LinkParts {
    reference: String,
    status: String,
    reason: Option<String>,
}

impl From<heron_index::TheoryLink> for LinkParts {
    fn from(link: heron_index::TheoryLink) -> Self {
        let (status, reason) = status_parts(link.status);
        Self {
            reference: link.reference,
            status,
            reason,
        }
    }
}

impl From<heron_index::ValidationLink> for LinkParts {
    fn from(link: heron_index::ValidationLink) -> Self {
        let (status, reason) = status_parts(link.status);
        Self {
            reference: link.reference,
            status,
            reason,
        }
    }
}

fn status_parts(status: heron_index::LinkStatus) -> (String, Option<String>) {
    match status {
        heron_index::LinkStatus::Linked => ("linked".to_string(), None),
        heron_index::LinkStatus::Unlinked(reason) => ("unlinked".to_string(), Some(reason)),
    }
}

pub fn source(
    root: &Path,
    module_id: &str,
    relative_path: &str,
    start_line: Option<u32>,
    end_line: Option<u32>,
) -> Result<SourceFile, String> {
    let report = discover(root)?;
    let module = find(&report, module_id)?;
    let path = confined_path(&module.root, relative_path)?;
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default();
    if !TEXT_EXTENSIONS.contains(&extension) {
        return Err(format!("file type `{extension}` is not readable as text"));
    }
    if fs::metadata(&path)
        .map_err(|error| error.to_string())?
        .len()
        > MODULE_SOURCE_LIMIT
    {
        return Err("source file exceeds the 2 MiB limit".to_string());
    }
    let content =
        fs::read_to_string(&path).map_err(|error| format!("cannot read source: {error}"))?;
    let content = slice_lines(content, start_line, end_line)?;
    Ok(SourceFile {
        path: relative_path.to_string(),
        content,
        start_line,
        end_line,
    })
}

fn find<'a>(
    report: &'a DiscoveryReport,
    module_id: &str,
) -> Result<&'a heron_domain::DiscoveredModule, String> {
    report
        .modules
        .iter()
        .find(|module| module.manifest.id == module_id)
        .ok_or_else(|| format!("module `{module_id}` is not registered"))
}

fn summary(module: &heron_domain::DiscoveredModule) -> Result<ModuleSummary, String> {
    let ModuleManifest {
        id, name, version, ..
    } = &module.manifest;
    let revision = heron_store::revision(&module.root)?;
    let revision_kind = match revision.kind {
        heron_store::RevisionKind::Git => "git",
        heron_store::RevisionKind::ContentHash => "content_hash",
    };
    Ok(ModuleSummary {
        id: id.clone(),
        name: name.clone(),
        version: version.clone(),
        root: module.root.display().to_string(),
        revision: revision.id,
        revision_kind: revision_kind.to_string(),
        dirty: revision.dirty,
    })
}

fn confined_path(root: &Path, relative: &str) -> Result<PathBuf, String> {
    if !heron_domain::is_safe_relative(relative) {
        return Err("path must be safe and relative".to_string());
    }
    let canonical = root
        .join(relative)
        .canonicalize()
        .map_err(|_| format!("`{relative}` does not exist"))?;
    if !canonical.starts_with(root) {
        return Err("path escapes the module directory".to_string());
    }
    Ok(canonical)
}

fn slice_lines(
    content: String,
    start_line: Option<u32>,
    end_line: Option<u32>,
) -> Result<String, String> {
    match (start_line, end_line) {
        (None, None) => Ok(content),
        (Some(start), Some(end)) if start >= 1 && start <= end => {
            let lines: Vec<&str> = content.lines().collect();
            let end = (end as usize).min(lines.len());
            if start as usize > end {
                return Err("requested line range is outside the file".to_string());
            }
            Ok(lines[start as usize - 1..end].join("\n"))
        }
        _ => Err("provide both start_line and end_line as a positive ordered range".to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn workspace_modules() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../modules")
            .canonicalize()
            .unwrap()
    }

    #[test]
    fn lists_and_reads_the_example_module() {
        let root = workspace_modules();
        let list = list(&root).unwrap();
        assert!(list.errors.is_empty(), "{:?}", list.errors);
        let summary = list
            .modules
            .iter()
            .find(|module| module.id == "acoustics.wave2d.fd2")
            .unwrap();
        assert_eq!(summary.revision_kind, "git");
        assert_eq!(summary.revision.len(), 40);
        let indexed = symbols(&root, "acoustics.wave2d.fd2").unwrap();
        let laplacian = indexed
            .iter()
            .find(|symbol| symbol.qualified_name == "laplacian_2d")
            .unwrap();
        assert!(laplacian.stable_id.ends_with(&summary.revision));
        assert_eq!(
            symbols(&root, "acoustics.wave2d.fd2").unwrap().len(),
            indexed.len()
        );
        let detail = detail(&root, "acoustics.wave2d.fd2").unwrap();
        assert!(detail.theory.starts_with("# Two-dimensional"));
        let file = source(
            &root,
            "acoustics.wave2d.fd2",
            "src/runner.py",
            Some(1),
            Some(3),
        )
        .unwrap();
        assert_eq!(file.content.lines().count(), 3);
    }

    #[test]
    fn rejects_escaping_and_binary_sources() {
        let root = workspace_modules();
        assert!(source(&root, "acoustics.wave2d.fd2", "../Cargo.toml", None, None).is_err());
        assert!(source(&root, "acoustics.wave2d.fd2", "theory.md", Some(3), Some(1)).is_err());
        assert!(source(&root, "missing.module", "theory.md", None, None).is_err());
    }
}
