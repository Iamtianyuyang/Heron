use std::collections::{HashMap, VecDeque};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use heron_domain::manifest::PluginManifest;

use heron_domain::{discover_plugins, DiscoveryReport};

/// How many plugin symbol indexes stay cached. Each entry holds one full
/// index, so the bound is deliberately small; the least recently used entry
/// is evicted on insert.
const SYMBOL_CACHE_CAPACITY: usize = 16;

static SYMBOL_CACHE: OnceLock<Mutex<SymbolCache>> = OnceLock::new();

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
    let theory_path = confined_raw_path(&plugin.root, &plugin.manifest.science.theory)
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
    symbols_with_cache(symbol_cache(), root, plugin_id)
}

fn symbols_with_cache(
    cache: &Mutex<SymbolCache>,
    root: &Path,
    plugin_id: &str,
) -> Result<SymbolIndex, String> {
    // The cache key is the plugins root plus the plugin id, so a hit needs no
    // discovery. Each entry is validated against a cheap signature of the
    // plugin tree, which covers the files the index walks, including files
    // Git ignores, and against the repository's HEAD commit. The signature
    // excludes `.git/`, so a commit of an already-edited tree changes no
    // walked file; only the head comparison can see the new revision.
    let root_key = root
        .canonicalize()
        .unwrap_or_else(|_| root.to_path_buf())
        .display()
        .to_string();
    let key = (root_key, plugin_id.to_string());
    let cached = lock_cache(cache).get(&key);
    if let Some(cached) = &cached {
        if heron_index::plugin_signature(&cached.plugin_root)
            .is_ok_and(|signature| signature == cached.signature)
            && git_head(&cached.plugin_root) == cached.git_head
        {
            // The command returns an owned index for serialization; the clone
            // is the response, not a re-index. A cache hit runs no plugin
            // discovery, no Git status query, and no content hash.
            return Ok((*cached.index).clone());
        }
    }

    let report = discover(root)?;
    let plugin = find(&report, plugin_id)?;
    // The signature walks every file outside the runtime directories so it
    // also covers theory and test references; a large `tests/` corpus can
    // therefore cross a walk bound the symbol index itself (which skips
    // `tests/`) would not. Such a plugin still gets its index, just without a
    // cache entry.
    let signature = heron_index::plugin_signature(&plugin.root).ok();
    let head = git_head(&plugin.root);
    let revision = heron_store::revision(&plugin.root)?;
    // For a dirty Git tree the commit id does not change with an edit, so the
    // content hash identifies the exact content. A non-Git revision id is
    // already its content hash. A clean Git tree needs no extra hash: its
    // content is the commit, and a change the commit does not cover (an
    // ignored file) changes the signature above, which re-indexes.
    let content_hash = if revision.dirty {
        Some(content_hash_for_cache(&plugin.root)?)
    } else if revision.kind == heron_store::RevisionKind::ContentHash {
        Some(revision.id.clone())
    } else {
        None
    };

    if let (Some(signature), Some(cached)) = (&signature, &cached) {
        // A changed signature may be only a touch of file metadata or an edit
        // that was undone. When the revision and the content hash still name
        // the same content, the previous index is valid; refresh the
        // signature so the next call is a hit again.
        let same_content = content_hash.is_some()
            && cached.revision_id == revision.id
            && cached.content_hash == content_hash
            && cached.git_head == head;
        if same_content {
            let index = Arc::clone(&cached.index);
            lock_cache(cache).insert(
                key,
                CachedSymbols {
                    plugin_root: plugin.root.clone(),
                    signature: signature.clone(),
                    git_head: head,
                    revision_id: revision.id,
                    content_hash,
                    index: Arc::clone(&index),
                },
            );
            return Ok((*index).clone());
        }
    }

    let indexed = build_plugin_index(&plugin.root)?;
    let index = Arc::new(SymbolIndex {
        symbols: indexed
            .symbols
            .into_iter()
            .map(|symbol| SymbolSummary {
                stable_id: format!(
                    "{}::{}::{}::{}::{}",
                    plugin.manifest.id,
                    symbol.relative_path,
                    symbol.qualified_name,
                    symbol.start_line,
                    revision.id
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
    });
    if let Some(signature) = signature {
        lock_cache(cache).insert(
            key,
            CachedSymbols {
                plugin_root: plugin.root.clone(),
                signature,
                git_head: head,
                revision_id: revision.id,
                content_hash,
                index: Arc::clone(&index),
            },
        );
    }
    Ok((*index).clone())
}

/// One plugin's cached symbol index and the tree state it was built from.
#[derive(Clone)]
struct CachedSymbols {
    plugin_root: PathBuf,
    signature: heron_index::PluginSignature,
    /// Commit at `HEAD` when the index was built, or `None` for a non-Git
    /// plugin or an unborn branch. A hit compares it because a commit changes
    /// no walked file, so the signature cannot see the new revision.
    git_head: Option<String>,
    revision_id: String,
    /// Content hash when the revision does not already identify the exact
    /// content (a dirty Git tree), or the revision id itself for a non-Git
    /// tree. `None` for a clean Git tree, whose tracked content is identified
    /// by the commit id.
    content_hash: Option<String>,
    index: Arc<SymbolIndex>,
}

/// A small LRU of symbol indexes, keyed by plugins root and plugin id.
#[derive(Default)]
struct SymbolCache {
    entries: HashMap<(String, String), CachedSymbols>,
    /// Keys from least to most recently used.
    order: VecDeque<(String, String)>,
}

impl SymbolCache {
    fn get(&mut self, key: &(String, String)) -> Option<CachedSymbols> {
        let entry = self.entries.get(key).cloned()?;
        self.touch(key);
        Some(entry)
    }

    fn insert(&mut self, key: (String, String), entry: CachedSymbols) {
        if self.entries.insert(key.clone(), entry).is_some() {
            self.touch(&key);
            return;
        }
        self.order.push_back(key);
        while self.entries.len() > SYMBOL_CACHE_CAPACITY {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            self.entries.remove(&oldest);
        }
    }

    fn touch(&mut self, key: &(String, String)) {
        if let Some(position) = self.order.iter().position(|existing| existing == key) {
            self.order.remove(position);
        }
        self.order.push_back(key.clone());
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.entries.len()
    }
}

fn symbol_cache() -> &'static Mutex<SymbolCache> {
    SYMBOL_CACHE.get_or_init(|| Mutex::new(SymbolCache::default()))
}

fn lock_cache(cache: &Mutex<SymbolCache>) -> MutexGuard<'_, SymbolCache> {
    cache
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Commit at the plugin repository's `HEAD`, or `None` when the plugin is not
/// in a Git repository or the branch is unborn. The lookup reads the reference
/// only; it runs no status walk. A cache hit compares it so committing an
/// already-edited tree refreshes the revision embedded in `stable_id`.
fn git_head(root: &Path) -> Option<String> {
    let repo = heron_store::discover_repo(root)?;
    let head = repo.head().ok()?;
    head.target().map(|oid| oid.to_string())
}

/// Builds the plugin index for the symbol command. The test hook counts builds
/// per plugin root so reuse after a metadata-only change can be proven.
fn build_plugin_index(
    root: &Path,
) -> Result<heron_index::IndexResult<heron_index::Symbol>, String> {
    #[cfg(test)]
    record_index_build(root);
    heron_index::index_plugin(root)
}

/// Content hash used to validate a cached index when the revision does not
/// identify the exact content. The test hook counts calls per plugin root so a
/// cache hit can be proven not to re-hash.
fn content_hash_for_cache(root: &Path) -> Result<String, String> {
    #[cfg(test)]
    record_content_hash_call(root);
    heron_store::content_hash(root)
}

#[cfg(test)]
static CONTENT_HASH_CALLS: OnceLock<Mutex<HashMap<PathBuf, usize>>> = OnceLock::new();

#[cfg(test)]
fn record_content_hash_call(root: &Path) {
    let key = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let mut calls = CONTENT_HASH_CALLS
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    *calls.entry(key).or_insert(0) += 1;
}

#[cfg(test)]
fn content_hash_calls(root: &Path) -> usize {
    let key = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    CONTENT_HASH_CALLS
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .get(&key)
        .copied()
        .unwrap_or(0)
}

#[cfg(test)]
static INDEX_BUILDS: OnceLock<Mutex<HashMap<PathBuf, usize>>> = OnceLock::new();

#[cfg(test)]
fn record_index_build(root: &Path) {
    let key = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let mut builds = INDEX_BUILDS
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    *builds.entry(key).or_insert(0) += 1;
}

#[cfg(test)]
fn index_builds(root: &Path) -> usize {
    let key = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    INDEX_BUILDS
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .get(&key)
        .copied()
        .unwrap_or(0)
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

/// Resolve a symbol's plugin-relative path, decoding the percent escapes the
/// indexer writes (`%` as `%25`, an invalid UTF-8 byte as `%XX`).
fn confined_path(root: &Path, relative: &str) -> Result<PathBuf, String> {
    let decoded = decode_percent_path(relative)?;
    if !heron_domain::is_safe_relative_path(&decoded) {
        return Err("path must be safe and relative".to_string());
    }
    confine_relative(root, &decoded)
}

/// Resolve a path written literally by a plugin manifest. Manifest paths are
/// not percent-encoded, so a literal `%25` in a file name must not be decoded.
fn confined_raw_path(root: &Path, relative: &str) -> Result<PathBuf, String> {
    confine_relative(root, Path::new(relative))
}

fn confine_relative(root: &Path, relative: &Path) -> Result<PathBuf, String> {
    if !heron_domain::is_safe_relative_path(relative) {
        return Err("path must be safe and relative".to_string());
    }
    let canonical = root
        .join(relative)
        .canonicalize()
        .map_err(|_| format!("`{}` does not exist", relative.display()))?;
    if !canonical.starts_with(root) {
        return Err("path escapes the plugin directory".to_string());
    }
    Ok(canonical)
}

/// Decode the percent escapes `heron_index` writes into symbol paths.
///
/// A `%` that is not followed by two hexadecimal digits is kept as written,
/// so a path that already contains a literal `%` still resolves.
fn decode_percent_path(encoded: &str) -> Result<PathBuf, String> {
    let bytes = encoded.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            if let (Some(high), Some(low)) =
                (hex_digit(bytes[index + 1]), hex_digit(bytes[index + 2]))
            {
                decoded.push(high << 4 | low);
                index += 3;
                continue;
            }
        }
        decoded.push(bytes[index]);
        index += 1;
    }
    path_from_bytes(decoded)
}

fn hex_digit(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

#[cfg(unix)]
fn path_from_bytes(bytes: Vec<u8>) -> Result<PathBuf, String> {
    use std::os::unix::ffi::OsStringExt;
    Ok(PathBuf::from(std::ffi::OsString::from_vec(bytes)))
}

#[cfg(not(unix))]
fn path_from_bytes(bytes: Vec<u8>) -> Result<PathBuf, String> {
    // Windows file names are UTF-16; the indexer only percent-encodes bytes
    // that encode back to the original name.
    String::from_utf8(bytes)
        .map(PathBuf::from)
        .map_err(|_| "path is not valid UTF-8".to_string())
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
        let cache = symbol_cache();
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
    fn refreshes_symbols_after_a_commit() {
        // Committing an edited tree changes no walked file and the signature
        // excludes `.git/`, so only the HEAD comparison can see the revision
        // that `stable_id` embeds.
        let temp = tempfile::tempdir().unwrap();
        write_plugin(temp.path());
        git2::Repository::init(temp.path()).unwrap();
        commit_all(temp.path(), "initial");
        let root = temp.path();
        let plugin_root = root.join("demo");

        std::fs::write(
            root.join("demo/src/demo.py"),
            "def solve():\n    return 2\n",
        )
        .unwrap();
        let before = symbols(root, "test.demo").unwrap();
        let before_id = before
            .symbols
            .iter()
            .find(|symbol| symbol.qualified_name == "solve")
            .unwrap()
            .stable_id
            .clone();
        let dirty_revision = heron_store::revision(&plugin_root).unwrap();
        assert!(dirty_revision.dirty, "the fixture must start dirty");
        assert!(
            before_id.ends_with(&dirty_revision.id),
            "the dirty index must embed the current commit: {before_id}"
        );

        commit_all(root, "edit");

        let revision = heron_store::revision(&plugin_root).unwrap();
        assert!(!revision.dirty);
        assert_ne!(revision.id, dirty_revision.id);
        let after = symbols(root, "test.demo").unwrap();
        let after_id = after
            .symbols
            .iter()
            .find(|symbol| symbol.qualified_name == "solve")
            .unwrap()
            .stable_id
            .clone();
        assert!(
            after_id.ends_with(&revision.id),
            "a commit must refresh the revision embedded in the stable id: \
             {after_id} does not end with {}",
            revision.id
        );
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

    #[test]
    fn refreshes_symbols_after_an_ignored_edit() {
        // The Git dirty flag ignores ignored files, but the index reads them:
        // `generated/` is not a runtime directory and its `.py` files become
        // symbols. The tree signature must catch that edit even though the
        // revision stays clean.
        let temp = tempfile::tempdir().unwrap();
        write_plugin(temp.path());
        std::fs::write(temp.path().join(".gitignore"), "demo/generated/\n").unwrap();
        git2::Repository::init(temp.path()).unwrap();
        commit_all(temp.path(), "initial");
        let root = temp.path();
        assert!(
            !heron_store::revision(&root.join("demo")).unwrap().dirty,
            "the fixture must keep the revision clean"
        );
        let before = symbols(root, "test.demo").unwrap();
        assert!(!before
            .symbols
            .iter()
            .any(|symbol| symbol.qualified_name == "generated"));

        std::fs::create_dir_all(root.join("demo/generated")).unwrap();
        std::fs::write(
            root.join("demo/generated/extra.py"),
            "def generated():\n    return 1\n",
        )
        .unwrap();
        // Prove the fixture is ignored rather than merely untracked. Git state
        // is read through libgit2 so the test never runs `core.fsmonitor`.
        let repo = git2::Repository::open(root).unwrap();
        let mut options = git2::StatusOptions::new();
        options
            .include_ignored(true)
            .include_untracked(true)
            .recurse_untracked_dirs(true);
        let statuses = repo.statuses(Some(&mut options)).unwrap();
        assert!(
            statuses.iter().any(|entry| {
                entry.status().contains(git2::Status::IGNORED)
                    && entry
                        .path()
                        .is_some_and(|path| path.starts_with("demo/generated"))
            }),
            "generated/ must be Git-ignored rather than merely untracked"
        );

        let after = symbols(root, "test.demo").unwrap();
        assert!(
            after
                .symbols
                .iter()
                .any(|symbol| symbol.qualified_name == "generated"),
            "an ignored-file edit must produce a fresh index: {:?}",
            after
                .symbols
                .iter()
                .map(|symbol| &symbol.qualified_name)
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn does_not_rehash_an_unchanged_dirty_plugin() {
        let temp = tempfile::tempdir().unwrap();
        write_plugin(temp.path());
        git2::Repository::init(temp.path()).unwrap();
        commit_all(temp.path(), "initial");
        let root = temp.path();
        let plugin_root = root.join("demo");
        std::fs::write(
            root.join("demo/src/demo.py"),
            "def solve():\n    return 2\n",
        )
        .unwrap();

        // A local cache keeps the count independent of other tests sharing
        // the global one.
        let cache = Mutex::new(SymbolCache::default());
        let first = symbols_with_cache(&cache, root, "test.demo").unwrap();
        assert!(first
            .symbols
            .iter()
            .any(|symbol| symbol.qualified_name == "solve"));
        let calls = content_hash_calls(&plugin_root);
        assert_eq!(calls, 1, "the first dirty index pays one content hash");

        let second = symbols_with_cache(&cache, root, "test.demo").unwrap();
        assert!(second
            .symbols
            .iter()
            .any(|symbol| symbol.qualified_name == "solve"));
        assert_eq!(
            content_hash_calls(&plugin_root),
            calls,
            "an unchanged tree must be served from the cache without re-hashing"
        );
    }

    #[test]
    fn reuses_the_index_when_only_file_metadata_changes() {
        // A touch changes the signature but not the content hash: the command
        // must recompute the hash and reuse the cached index, not rebuild it.
        let temp = tempfile::tempdir().unwrap();
        write_plugin(temp.path());
        git2::Repository::init(temp.path()).unwrap();
        commit_all(temp.path(), "initial");
        let root = temp.path();
        let plugin_root = root.join("demo");
        std::fs::write(
            root.join("demo/src/demo.py"),
            "def solve():\n    return 2\n",
        )
        .unwrap();

        let cache = Mutex::new(SymbolCache::default());
        let first = symbols_with_cache(&cache, root, "test.demo").unwrap();
        let builds = index_builds(&plugin_root);
        assert_eq!(builds, 1, "the first index must build once");
        let hashes = content_hash_calls(&plugin_root);
        assert_eq!(hashes, 1, "the first dirty index pays one content hash");

        let file = std::fs::OpenOptions::new()
            .write(true)
            .open(root.join("demo/src/demo.py"))
            .unwrap();
        file.set_times(
            std::fs::FileTimes::new()
                .set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(60)),
        )
        .unwrap();
        drop(file);

        let second = symbols_with_cache(&cache, root, "test.demo").unwrap();
        assert_eq!(
            index_builds(&plugin_root),
            builds,
            "a metadata-only touch must reuse the cached index"
        );
        assert_eq!(
            content_hash_calls(&plugin_root),
            hashes + 1,
            "the changed signature must recompute the content hash"
        );
        assert_eq!(second.symbols.len(), first.symbols.len());
    }

    #[test]
    fn bounds_the_symbol_cache() {
        let mut cache = SymbolCache::default();
        let key = |index: usize| ("root".to_string(), format!("plugin{index}"));
        let entry = |index: usize| CachedSymbols {
            plugin_root: PathBuf::from("root"),
            signature: heron_index::PluginSignature {
                root: "root".to_string(),
                files: index,
                max_modified_nanos: 0,
                max_file_bytes: 0,
                metadata_digest: 0,
            },
            git_head: None,
            revision_id: "revision".to_string(),
            content_hash: None,
            index: Arc::new(SymbolIndex {
                symbols: Vec::new(),
                diagnostics: Vec::new(),
            }),
        };
        for index in 0..SYMBOL_CACHE_CAPACITY + 4 {
            cache.insert(key(index), entry(index));
        }
        assert_eq!(cache.len(), SYMBOL_CACHE_CAPACITY);
        assert!(
            cache.get(&key(0)).is_none(),
            "the least recently used entry must be evicted"
        );
        assert!(
            cache.get(&key(SYMBOL_CACHE_CAPACITY + 3)).is_some(),
            "the newest entry must stay"
        );
    }

    #[test]
    fn opens_percent_encoded_source_paths() {
        let temp = tempfile::tempdir().unwrap();
        write_plugin(temp.path());
        let root = temp.path();
        std::fs::write(
            root.join("demo/src/100%.py"),
            "def percent():\n    return 1\n",
        )
        .unwrap();
        let index = symbols(root, "test.demo").unwrap();
        let symbol = index
            .symbols
            .iter()
            .find(|symbol| symbol.qualified_name == "percent")
            .expect("the percent-named source was not indexed");
        assert_eq!(symbol.relative_path, "src/100%25.py");
        let file = source(root, "test.demo", &symbol.relative_path, None, None).unwrap();
        assert!(
            file.content.contains("def percent"),
            "the encoded path must open the real file: {}",
            file.content
        );
    }

    #[cfg(unix)]
    #[test]
    fn opens_an_invalid_byte_source_path() {
        use std::ffi::OsString;
        use std::os::unix::ffi::OsStringExt;

        let temp = tempfile::tempdir().unwrap();
        write_plugin(temp.path());
        let root = temp.path();
        let name = OsString::from_vec(b"weird\xFF.py".to_vec());
        std::fs::write(
            root.join("demo/src").join(name),
            "def weird():\n    return 1\n",
        )
        .unwrap();
        let index = symbols(root, "test.demo").unwrap();
        let symbol = index
            .symbols
            .iter()
            .find(|symbol| symbol.qualified_name == "weird")
            .expect("the invalid-byte source was not indexed");
        assert_eq!(symbol.relative_path, "src/weird%FF.py");
        let file = source(root, "test.demo", &symbol.relative_path, None, None).unwrap();
        assert!(
            file.content.contains("def weird"),
            "the decoded invalid-byte path must open the real file: {}",
            file.content
        );
    }

    #[test]
    fn indexes_a_plugin_with_a_local_virtual_environment() {
        let temp = tempfile::tempdir().unwrap();
        write_plugin(temp.path());
        let root = temp.path();
        for index in 0..50 {
            let path = root.join(format!("demo/.venv/lib/site-packages/mod{index}.py"));
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, format!("def hidden_{index}():\n    return {index}\n")).unwrap();
        }
        std::fs::create_dir_all(root.join("demo/node_modules/pkg")).unwrap();
        std::fs::write(
            root.join("demo/node_modules/pkg/index.py"),
            "def installed():\n    return 1\n",
        )
        .unwrap();

        let index = symbols(root, "test.demo").unwrap();
        assert!(
            index
                .symbols
                .iter()
                .any(|symbol| symbol.qualified_name == "solve"),
            "the plugin source must still be indexed"
        );
        assert!(
            index
                .symbols
                .iter()
                .all(|symbol| !symbol.relative_path.starts_with(".venv/")
                    && !symbol.relative_path.starts_with("node_modules/")),
            "runtime directories must not be indexed: {:?}",
            index
                .symbols
                .iter()
                .map(|symbol| &symbol.relative_path)
                .collect::<Vec<_>>()
        );
        assert!(index.diagnostics.is_empty(), "{:?}", index.diagnostics);
    }

    #[test]
    fn gives_duplicate_definitions_distinct_stable_ids() {
        let temp = tempfile::tempdir().unwrap();
        write_plugin(temp.path());
        let root = temp.path();
        std::fs::write(
            root.join("demo/src/demo.py"),
            "def solve():\n    return 1\n\n\ndef solve():\n    return 2\n\n\nclass Solver:\n    def solve(self):\n        return 3\n",
        )
        .unwrap();
        let index = symbols(root, "test.demo").unwrap();
        let ids: Vec<&str> = index
            .symbols
            .iter()
            .filter(|symbol| symbol.qualified_name.ends_with("solve"))
            .map(|symbol| symbol.stable_id.as_str())
            .collect();
        assert_eq!(ids.len(), 3, "each definition is a symbol: {ids:?}");
        let mut unique = ids.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(
            unique.len(),
            ids.len(),
            "duplicate definitions must not share a stable id: {ids:?}"
        );
    }

    #[test]
    fn resolves_literal_and_encoded_percent_names() {
        let temp = tempfile::tempdir().unwrap();
        write_plugin(temp.path());
        // Discovery hands commands a canonical plugin root, so compare with
        // the same form here.
        let dir = temp.path().join("demo").canonicalize().unwrap();
        std::fs::write(dir.join("100%.md"), "# Percent\n").unwrap();
        std::fs::write(dir.join("100%25.md"), "# Encoded\n").unwrap();

        // A manifest writes the name literally; a symbol path is encoded.
        let raw = confined_raw_path(&dir, "100%25.md").unwrap();
        assert!(std::fs::read_to_string(raw).unwrap().contains("Encoded"));
        let encoded = confined_path(&dir, "100%25.md").unwrap();
        assert!(std::fs::read_to_string(encoded)
            .unwrap()
            .contains("Percent"));
    }
}
