use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};

use heron_domain::manifest::PluginManifest;

use heron_domain::{discover_plugins, DiscoveryReport};

static SYMBOL_CACHE: OnceLock<Mutex<HashMap<String, SymbolIndex>>> = OnceLock::new();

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
    let theory = read_text_bounded(&theory_path, "theory file")?;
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

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct SymbolDiagnostic {
    pub path: String,
    pub reason: String,
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct SymbolIndex {
    pub symbols: Vec<SymbolSummary>,
    pub diagnostics: Vec<SymbolDiagnostic>,
}

pub fn symbols(root: &Path, plugin_id: &str) -> Result<SymbolIndex, String> {
    let report = discover(root)?;
    let plugin = find(&report, plugin_id)?;
    let revision = heron_store::revision(&plugin.root)?;
    // A dirty tree keeps the same commit id while its files change, so the
    // cache key must use the content hash until the edit is committed. The
    // hash is paid only for dirty trees; a clean tree reuses the commit id.
    // `plugin_is_dirty` currently treats ignored files as dirty (store audit
    // S-1), so an ignored-only change still pays for one hash here until that
    // separate fix lands.
    let key = if revision.dirty {
        format!(
            "{}|dirty|{}",
            plugin.root.display(),
            heron_store::content_hash(&plugin.root)?
        )
    } else {
        format!("{}|clean|{}", plugin.root.display(), revision.id)
    };
    if let Some(cached) = symbol_cache().get(&key) {
        return Ok(cached.clone());
    }
    let indexed = heron_index::index_plugin(&plugin.root)?;
    let index = SymbolIndex {
        symbols: indexed
            .symbols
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
            .collect(),
        diagnostics: indexed
            .diagnostics
            .into_iter()
            .map(|diagnostic| SymbolDiagnostic {
                path: diagnostic.path,
                reason: diagnostic.reason,
            })
            .collect(),
    };
    symbol_cache().insert(key, index.clone());
    Ok(index)
}

fn symbol_cache() -> MutexGuard<'static, HashMap<String, SymbolIndex>> {
    let cache = SYMBOL_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    cache
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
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
    let content = read_text_bounded(&path, "source file")?;
    let content = slice_lines(content, start_line, end_line)?;
    Ok(SourceFile {
        path: relative_path.to_string(),
        content,
        start_line,
        end_line,
    })
}

/// Read a plugin text file through one handle, rejecting by bytes read rather
/// than by a prior metadata check, so a file that grows after discovery cannot
/// exceed the limit.
fn read_text_bounded(path: &Path, what: &str) -> Result<String, String> {
    let metadata = fs::metadata(path).map_err(|error| format!("cannot read {what}: {error}"))?;
    if !metadata.is_file() {
        return Err(format!("{what} is not a regular file"));
    }
    let file = fs::File::open(path).map_err(|error| format!("cannot read {what}: {error}"))?;
    read_text_bounded_from(file, what, PLUGIN_SOURCE_LIMIT)
}

fn read_text_bounded_from(file: fs::File, what: &str, cap: u64) -> Result<String, String> {
    let mut bytes = Vec::new();
    file.take(cap + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("cannot read {what}: {error}"))?;
    if bytes.len() as u64 > cap {
        return Err(format!(
            "{what} exceeds the {} limit",
            bytes_limit_label(cap)
        ));
    }
    String::from_utf8(bytes).map_err(|_| format!("{what} is not readable as text"))
}

fn bytes_limit_label(limit: u64) -> String {
    if limit.is_multiple_of(1024 * 1024) {
        format!("{} MiB", limit / (1024 * 1024))
    } else if limit.is_multiple_of(1024) {
        format!("{} KiB", limit / 1024)
    } else {
        format!("{limit} bytes")
    }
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
        assert!(indexed.diagnostics.is_empty(), "{:?}", indexed.diagnostics);
        let symbol = indexed
            .symbols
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

    fn create_directory_link(target: &Path, link: &Path) -> std::io::Result<()> {
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(target, link)
        }
        #[cfg(windows)]
        {
            // A directory junction needs no privilege, unlike a file symlink.
            let status = std::process::Command::new("cmd")
                .arg("/C")
                .arg("mklink")
                .arg("/J")
                .arg(link)
                .arg(target)
                .status()?;
            if status.success() {
                Ok(())
            } else {
                Err(std::io::Error::other(format!(
                    "mklink /J exited with {status}"
                )))
            }
        }
    }

    #[test]
    fn rejects_a_theory_that_escapes_through_a_directory_link() {
        // Discovery already canonicalizes `science.theory` and rejects a target
        // outside the plugin directory; the confined read keeps that boundary
        // even if discovery changes or a link is created after discovery.
        let temp = tempfile::tempdir().unwrap();
        write_plugin(temp.path());
        let root = temp.path();
        let dir = root.join("demo");
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("theory.md"), "# Outside\n").unwrap();
        create_directory_link(outside.path(), &dir.join("escape"))
            .expect("failed to create the test directory link");
        let error = confined_path(&dir, "escape/theory.md").unwrap_err();
        assert!(
            error.contains("escapes the plugin directory"),
            "unexpected error: {error}"
        );
        assert!(source(root, "test.demo", "escape/theory.md", None, None).is_err());
    }

    #[test]
    fn rejects_a_source_that_grows_past_the_cap_after_open() {
        use std::io::Write;

        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("grow.md");
        std::fs::write(&path, vec![b'a'; 16]).unwrap();
        let opened = std::fs::File::open(&path).unwrap();
        let mut append = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap();
        append.write_all(&[b'b'; 16]).unwrap();
        drop(append);
        match read_text_bounded_from(opened, "theory file", 16) {
            Err(error) => {
                assert!(error.contains("16 bytes"), "unexpected error: {error}")
            }
            Ok(_) => panic!("a file that grew past the cap must be rejected"),
        }
    }

    #[test]
    fn recovers_a_poisoned_symbol_cache() {
        let temp = tempfile::tempdir().unwrap();
        write_plugin(temp.path());
        let cache = SYMBOL_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
        let _ = std::thread::spawn(move || {
            let _guard = cache.lock().unwrap();
            panic!("poison the symbol cache on purpose");
        })
        .join();
        let index = symbols(temp.path(), "test.demo").unwrap();
        assert!(index
            .symbols
            .iter()
            .any(|symbol| symbol.qualified_name == "solve"));
    }

    fn commit_all(root: &Path, message: &str) {
        let repo = git2::Repository::open(root).unwrap();
        let mut index = repo.index().unwrap();
        index
            .add_all(["*"].iter(), git2::IndexAddOption::DEFAULT, None)
            .unwrap();
        index.write().unwrap();
        let tree_id = index.write_tree().unwrap();
        let tree = repo.find_tree(tree_id).unwrap();
        let signature = git2::Signature::now("Heron Test", "test@example.com").unwrap();
        let parent = repo.head().ok().and_then(|head| head.peel_to_commit().ok());
        let parents: Vec<&git2::Commit> = parent.iter().collect();
        repo.commit(
            Some("HEAD"),
            &signature,
            &signature,
            message,
            &tree,
            &parents,
        )
        .unwrap();
    }

    #[test]
    fn refreshes_symbols_after_an_uncommitted_edit() {
        let temp = tempfile::tempdir().unwrap();
        write_plugin(temp.path());
        git2::Repository::init(temp.path()).unwrap();
        commit_all(temp.path(), "initial");
        let root = temp.path();
        let before = symbols(root, "test.demo").unwrap();
        assert!(before
            .symbols
            .iter()
            .any(|symbol| symbol.qualified_name == "solve"));
        assert!(!before
            .symbols
            .iter()
            .any(|symbol| symbol.qualified_name == "added"));
        std::fs::write(
            root.join("demo/src/demo.py"),
            "def solve():\n    return 1\n\ndef added():\n    return 2\n",
        )
        .unwrap();
        let after = symbols(root, "test.demo").unwrap();
        assert!(after
            .symbols
            .iter()
            .any(|symbol| symbol.qualified_name == "added"));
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

    #[test]
    fn rejects_a_plugin_tree_deeper_than_the_directory_limit() {
        let temp = tempfile::tempdir().unwrap();
        write_plugin(temp.path());
        let root = temp.path();
        let mut directory = root.join("demo/src");
        let mut created = Vec::new();
        for _ in 0..1_500 {
            directory = directory.join("d");
            std::fs::create_dir(&directory).unwrap();
            created.push(directory.clone());
        }

        // The content hash runs before the indexer and must not recurse into
        // the deep tree. A small thread stack makes the pre-fix recursion
        // abort instead of passing on the indexer's depth bound.
        let project = root.to_path_buf();
        let result = std::thread::Builder::new()
            .stack_size(128 * 1024)
            .spawn(move || symbols(&project, "test.demo"))
            .unwrap()
            .join();
        for path in created.iter().rev() {
            std::fs::remove_dir(path).unwrap();
        }

        let error = result
            .expect("the content-hash walk must not overflow its thread stack")
            .unwrap_err();
        assert!(error.contains("directory depth limit"), "{error}");
    }

    #[test]
    fn returns_the_readable_symbols_when_one_source_cannot_be_read() {
        let temp = tempfile::tempdir().unwrap();
        write_plugin(temp.path());
        let root = temp.path();
        let unreadable = root.join("demo/src/runner.py");

        #[cfg(windows)]
        let lock = {
            use std::os::windows::fs::OpenOptionsExt;
            let lock = std::fs::OpenOptions::new()
                .read(true)
                .share_mode(0)
                .open(&unreadable)
                .unwrap();
            assert!(
                std::fs::File::open(&unreadable).is_err(),
                "the exclusive handle must block reads of the fixture"
            );
            lock
        };
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&unreadable, std::fs::Permissions::from_mode(0o000)).unwrap();
            assert!(
                std::fs::File::open(&unreadable).is_err(),
                "the fixture must make the file unreadable"
            );
        }

        let index = symbols(root, "test.demo").unwrap();

        #[cfg(windows)]
        drop(lock);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&unreadable, std::fs::Permissions::from_mode(0o600)).unwrap();
        }

        assert!(
            index
                .symbols
                .iter()
                .any(|symbol| symbol.qualified_name == "solve"),
            "readable symbols must survive an unreadable file: {:?}",
            index.symbols
        );
        assert!(
            index
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.path == "src/runner.py"),
            "the unreadable file must be reported: {:?}",
            index.diagnostics
        );
    }
}
