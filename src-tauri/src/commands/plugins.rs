use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use heron_domain::manifest::PluginManifest;

use heron_domain::{discover_plugins, DiscoveryReport};

static SYMBOL_CACHE: OnceLock<Mutex<HashMap<String, Vec<SymbolSummary>>>> = OnceLock::new();

pub const PLUGIN_SOURCE_LIMIT: u64 = 2 * 1024 * 1024;
const TEXT_EXTENSIONS: [&str; 8] = ["py", "md", "txt", "toml", "yaml", "yml", "json", "cfg"];

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct PluginSummary {
    pub id: String,
    pub name: String,
    pub version: String,
    pub root: String,
    pub revision: String,
    pub revision_kind: String,
    pub dirty: bool,
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct PluginList {
    pub plugins: Vec<PluginSummary>,
    pub errors: Vec<PluginLoadFailure>,
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct PluginLoadFailure {
    pub path: String,
    pub message: String,
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct PluginDetail {
    pub summary: PluginSummary,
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
    discover_plugins(root).map_err(|error| format!("cannot scan plugins: {error}"))
}

pub fn list(root: &Path) -> Result<PluginList, String> {
    let report = discover(root)?;
    let mut plugins = Vec::new();
    let mut errors: Vec<PluginLoadFailure> = report
        .errors
        .into_iter()
        .map(|error| PluginLoadFailure {
            path: error.path.display().to_string(),
            message: error.message,
        })
        .collect();
    for plugin in &report.plugins {
        match summary(plugin) {
            Ok(summary) => plugins.push(summary),
            Err(message) => errors.push(PluginLoadFailure {
                path: plugin.root.display().to_string(),
                message,
            }),
        }
    }
    Ok(PluginList { plugins, errors })
}

pub fn detail(root: &Path, plugin_id: &str) -> Result<PluginDetail, String> {
    let report = discover(root)?;
    let plugin = find(&report, plugin_id)?;
    let theory_path = confined_path(&plugin.root, &plugin.manifest.science.theory)
        .map_err(|error| format!("cannot read theory: {error}"))?;
    if fs::metadata(&theory_path)
        .map_err(|error| format!("cannot read theory: {error}"))?
        .len()
        > PLUGIN_SOURCE_LIMIT
    {
        return Err("theory file exceeds the 2 MiB limit".to_string());
    }
    let theory =
        fs::read_to_string(&theory_path).map_err(|error| format!("cannot read theory: {error}"))?;
    let missing_paths = plugin
        .manifest
        .validation
        .tests
        .iter()
        .filter(|path| !plugin.root.join(path).is_file())
        .cloned()
        .collect();
    Ok(PluginDetail {
        summary: summary(plugin)?,
        theory,
        assumptions: plugin.manifest.science.assumptions.clone(),
        parameters: parameter_views(&plugin.manifest),
        missing_paths,
    })
}

pub(crate) fn parameter_views(manifest: &PluginManifest) -> Vec<ParameterView> {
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

pub fn symbols(root: &Path, plugin_id: &str) -> Result<Vec<SymbolSummary>, String> {
    let report = discover(root)?;
    let plugin = find(&report, plugin_id)?;
    let revision = heron_store::revision(&plugin.root)?;
    let key = format!("{}|{}", plugin.root.display(), revision.id);
    let cache = SYMBOL_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(cached) = cache
        .lock()
        .map_err(|_| "symbol cache is poisoned".to_string())?
        .get(&key)
    {
        return Ok(cached.clone());
    }
    let indexed = heron_index::index_plugin(&plugin.root)?;
    let summaries: Vec<SymbolSummary> = indexed
        .into_iter()
        .map(|symbol| SymbolSummary {
            stable_id: format!(
                "{}::{}::{}::{}",
                plugin.manifest.id, symbol.relative_path, symbol.qualified_name, revision.id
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
    plugin_id: &str,
    relative_path: &str,
    start_line: Option<u32>,
    end_line: Option<u32>,
) -> Result<SourceFile, String> {
    let report = discover(root)?;
    let plugin = find(&report, plugin_id)?;
    let path = confined_path(&plugin.root, relative_path)?;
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
        > PLUGIN_SOURCE_LIMIT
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
    plugin_id: &str,
) -> Result<&'a heron_domain::DiscoveredPlugin, String> {
    report
        .plugins
        .iter()
        .find(|plugin| plugin.manifest.id == plugin_id)
        .ok_or_else(|| format!("plugin `{plugin_id}` is not registered"))
}

fn summary(plugin: &heron_domain::DiscoveredPlugin) -> Result<PluginSummary, String> {
    let PluginManifest {
        id, name, version, ..
    } = &plugin.manifest;
    let revision = heron_store::revision(&plugin.root)?;
    let revision_kind = match revision.kind {
        heron_store::RevisionKind::Git => "git",
        heron_store::RevisionKind::ContentHash => "content_hash",
    };
    Ok(PluginSummary {
        id: id.clone(),
        name: name.clone(),
        version: version.clone(),
        root: plugin.root.display().to_string(),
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
        return Err("path escapes the plugin directory".to_string());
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

    fn write_plugin(root: &Path) {
        let dir = root.join("demo");
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::create_dir_all(dir.join("tests")).unwrap();
        std::fs::write(
            dir.join("plugin.yaml"),
            r#"
schema_version: "0.1"
id: test.demo
name: Demo Plugin
version: "0.0.1"
science:
  theory: theory.md
runner:
  kind: python
  entry: src/runner.py
"#,
        )
        .unwrap();
        std::fs::write(dir.join("theory.md"), "# Demo\n").unwrap();
        std::fs::write(
            dir.join("src/demo.py"),
            "def solve():\n    \"\"\"Doc.\n\n    Theory: theory.md#demo\n    Validation: tests/test_demo.py::test_solve\n    \"\"\"\n    return 1\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("tests/test_demo.py"),
            "def test_solve():\n    pass\n",
        )
        .unwrap();
        std::fs::write(dir.join("src/runner.py"), "print('demo')\n").unwrap();
    }

    #[test]
    fn lists_and_reads_a_plugin() {
        let temp = tempfile::tempdir().unwrap();
        write_plugin(temp.path());
        let root = temp.path();
        let list = list(root).unwrap();
        assert!(list.errors.is_empty(), "{:?}", list.errors);
        let summary = list
            .plugins
            .iter()
            .find(|plugin| plugin.id == "test.demo")
            .unwrap();
        assert!(!summary.revision.is_empty());
        let indexed = symbols(root, "test.demo").unwrap();
        let symbol = indexed
            .iter()
            .find(|symbol| symbol.qualified_name == "solve")
            .unwrap();
        assert!(symbol.stable_id.ends_with(&summary.revision));
        let detail = detail(root, "test.demo").unwrap();
        assert!(detail.theory.starts_with("# Demo"));
        let file = source(root, "test.demo", "src/runner.py", Some(1), Some(1)).unwrap();
        assert_eq!(file.content.lines().count(), 1);
    }

    #[test]
    fn rejects_escaping_and_binary_sources() {
        let temp = tempfile::tempdir().unwrap();
        write_plugin(temp.path());
        let root = temp.path();
        assert!(source(root, "test.demo", "../Cargo.toml", None, None).is_err());
        assert!(source(root, "test.demo", "theory.md", Some(3), Some(1)).is_err());
        assert!(source(root, "missing.plugin", "theory.md", None, None).is_err());
    }

    fn create_file_link(target: &Path, link: &Path) -> std::io::Result<()> {
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(target, link)
        }
        #[cfg(windows)]
        {
            std::os::windows::fs::symlink_file(target, link)
        }
    }

    fn link_is_not_permitted(error: &std::io::Error) -> bool {
        if error.kind() == std::io::ErrorKind::PermissionDenied {
            return true;
        }
        #[cfg(windows)]
        {
            // ERROR_PRIVILEGE_NOT_HELD: the process may not create symbolic links.
            error.raw_os_error() == Some(1314)
        }
        #[cfg(not(windows))]
        {
            false
        }
    }

    #[test]
    fn rejects_a_theory_that_escapes_through_a_link() {
        // Discovery already canonicalizes `science.theory` and rejects a target
        // outside the plugin directory, so this pins that `get_plugin` never
        // serves outside content; the confined read keeps that boundary even if
        // discovery changes or the file is replaced between discovery and read.
        let temp = tempfile::tempdir().unwrap();
        write_plugin(temp.path());
        let root = temp.path();
        let dir = root.join("demo");
        let outside = root.join("outside.md");
        std::fs::write(&outside, "# Outside\n").unwrap();
        std::fs::remove_file(dir.join("theory.md")).unwrap();
        if let Err(error) = create_file_link(&outside, &dir.join("theory.md")) {
            assert!(
                link_is_not_permitted(&error),
                "failed to create the test link: {error}"
            );
            println!(
                "skipping rejects_a_theory_that_escapes_through_a_link: \
                 this process cannot create symbolic links ({error})"
            );
            std::fs::write(dir.join("theory.md"), "# Demo\n").unwrap();
            let detail = detail(root, "test.demo").unwrap();
            assert!(detail.theory.starts_with("# Demo"));
            return;
        }
        assert!(detail(root, "test.demo").is_err());
    }

    #[test]
    fn rejects_an_oversized_theory() {
        let temp = tempfile::tempdir().unwrap();
        write_plugin(temp.path());
        let root = temp.path();
        std::fs::write(
            root.join("demo/theory.md"),
            vec![b'a'; (PLUGIN_SOURCE_LIMIT + 1) as usize],
        )
        .unwrap();
        let error = detail(root, "test.demo").unwrap_err();
        assert!(error.contains("2 MiB"), "unexpected error: {error}");
    }

    #[test]
    fn accepts_a_theory_at_the_size_limit() {
        let temp = tempfile::tempdir().unwrap();
        write_plugin(temp.path());
        let root = temp.path();
        std::fs::write(
            root.join("demo/theory.md"),
            vec![b'a'; PLUGIN_SOURCE_LIMIT as usize],
        )
        .unwrap();
        let detail = detail(root, "test.demo").unwrap();
        assert_eq!(detail.theory.len(), PLUGIN_SOURCE_LIMIT as usize);
    }
}
