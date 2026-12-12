use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use heron_domain::paths::relative_path;
use tree_sitter::{Node, Parser, Tree};

use crate::slug::{heading_slugs, slugify};
use crate::walk::{
    collect_files, limit_label, read_bounded_path, BoundedReadError, Limits, ReadBudget,
};
use crate::{IndexDiagnostic, IndexResult};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkStatus {
    Linked,
    Unlinked(String),
}

#[derive(Debug, Clone)]
pub struct TheoryLink {
    pub reference: String,
    pub path: String,
    pub anchor: Option<String>,
    pub status: LinkStatus,
}

#[derive(Debug, Clone)]
pub struct ValidationLink {
    pub reference: String,
    pub path: String,
    pub function: Option<String>,
    pub status: LinkStatus,
}

#[derive(Debug, Clone)]
pub struct Symbol {
    pub relative_path: String,
    pub qualified_name: String,
    pub start_line: u32,
    pub end_line: u32,
    pub docstring: Option<String>,
    pub theory: Vec<TheoryLink>,
    pub validation: Vec<ValidationLink>,
}

pub fn index_plugin(root: &Path) -> Result<IndexResult<Symbol>, String> {
    Ok(index_plugin_with(root, Limits::default())?.result)
}

#[derive(Debug)]
struct IndexRun {
    result: IndexResult<Symbol>,
    #[cfg(test)]
    reference_reads: usize,
}

fn index_plugin_with(root: &Path, limits: Limits) -> Result<IndexRun, String> {
    let root = root
        .canonicalize()
        .map_err(|error| format!("cannot resolve the plugin root: {error}"))?;
    let mut diagnostics = Vec::new();
    let files = collect_files(
        &root,
        &limits,
        &heron_domain::is_index_excluded_dir,
        &is_python_source,
        &mut diagnostics,
    )?;
    let mut state = IndexState::new(&root, limits, diagnostics);
    let mut symbols = Vec::new();
    for file in files {
        let relative = relative_path(&root, &file);
        let read = read_bounded_path(&file, limits.source_file_bytes);
        let bytes_read = match &read {
            Ok(bytes) => bytes.len() as u64,
            Err(error) => error.bytes_read(),
        };
        state.read_budget.charge(bytes_read, &relative)?;
        let bytes = match read {
            Ok(bytes) => bytes,
            Err(BoundedReadError::TooLarge { .. }) => {
                state.diagnostic(
                    relative,
                    format!(
                        "exceeds the {} source file limit",
                        limit_label(limits.source_file_bytes)
                    ),
                );
                continue;
            }
            Err(BoundedReadError::NotRegularFile) => {
                state.diagnostic(relative, "not a regular file");
                continue;
            }
            Err(BoundedReadError::Io { error, .. }) => {
                state.diagnostic(relative, format!("cannot read: {error}"));
                continue;
            }
        };
        let source = match String::from_utf8(bytes) {
            Ok(source) => source,
            Err(_) => {
                state.diagnostic(relative, "not valid UTF-8".to_string());
                continue;
            }
        };
        let tree = match parse(&source) {
            Ok(tree) => tree,
            Err(error) => {
                state.diagnostic(relative, format!("parse failed: {error}"));
                continue;
            }
        };
        check_ast_bounds(tree.root_node(), &relative, &mut state)?;
        collect_symbols(
            tree.root_node(),
            source.as_bytes(),
            &relative,
            &mut state,
            &mut symbols,
        )?;
    }
    symbols.sort_by(|left, right| {
        left.relative_path
            .cmp(&right.relative_path)
            .then(left.start_line.cmp(&right.start_line))
    });
    #[cfg(test)]
    let reference_reads = state.reference_reads;
    let diagnostics = state.diagnostics;
    Ok(IndexRun {
        result: IndexResult {
            symbols,
            diagnostics,
        },
        #[cfg(test)]
        reference_reads,
    })
}

fn is_python_source(path: &Path) -> bool {
    path.extension()
        .and_then(|value| value.to_str())
        .is_some_and(|value| value.eq_ignore_ascii_case("py"))
}

fn parse(source: &str) -> Result<Tree, String> {
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_python::LANGUAGE.into())
        .map_err(|error| error.to_string())?;
    parser
        .parse(source, None)
        .ok_or_else(|| "parse returned no tree".to_string())
}

#[derive(Clone)]
enum ReferenceError {
    Unlinked(String),
    Aggregate(String),
}

struct IndexState<'a> {
    root: &'a Path,
    limits: Limits,
    diagnostics: Vec<IndexDiagnostic>,
    theory_cache: HashMap<PathBuf, Result<Arc<HashSet<String>>, ReferenceError>>,
    validation_cache: HashMap<PathBuf, Result<Arc<HashSet<String>>, ReferenceError>>,
    read_budget: ReadBudget,
    ast_nodes: usize,
    #[cfg(test)]
    reference_reads: usize,
}

impl<'a> IndexState<'a> {
    fn new(root: &'a Path, limits: Limits, diagnostics: Vec<IndexDiagnostic>) -> Self {
        Self {
            root,
            limits,
            diagnostics,
            theory_cache: HashMap::new(),
            validation_cache: HashMap::new(),
            read_budget: ReadBudget::new(&limits),
            ast_nodes: 0,
            #[cfg(test)]
            reference_reads: 0,
        }
    }

    fn diagnostic(&mut self, path: impl Into<String>, reason: impl Into<String>) {
        self.diagnostics.push(IndexDiagnostic {
            path: path.into(),
            reason: reason.into(),
        });
    }

    fn note_ast_node(&mut self, relative_path: &str) -> Result<(), String> {
        self.ast_nodes += 1;
        if self.ast_nodes > self.limits.max_ast_nodes {
            return Err(format!(
                "`{relative_path}` exceeds the {} AST node limit",
                self.limits.max_ast_nodes
            ));
        }
        Ok(())
    }

    fn confine(&self, path: &str, kind: &str) -> Result<PathBuf, String> {
        let canonical = self
            .root
            .join(path)
            .canonicalize()
            .map_err(|_| format!("{kind} `{path}` not found"))?;
        if !canonical.starts_with(self.root) {
            return Err(format!("{kind} `{path}` escapes the plugin directory"));
        }
        Ok(canonical)
    }

    fn theory_slugs(&mut self, path: &str) -> Result<Arc<HashSet<String>>, ReferenceError> {
        let canonical = self
            .confine(path, "theory file")
            .map_err(ReferenceError::Unlinked)?;
        if let Some(cached) = self.theory_cache.get(&canonical) {
            return cached.clone();
        }
        let result = self
            .read_reference(&canonical, path, "theory file")
            .map(|text| Arc::new(heading_slugs(&text)));
        self.theory_cache.insert(canonical, result.clone());
        result
    }

    /// A PDF theory document is linked by existence only: it is never decoded
    /// as text and its anchor, if any, is not checked.
    fn theory_pdf(&mut self, path: &str) -> Result<(), String> {
        let canonical = self.confine(path, "theory file")?;
        let metadata =
            fs::metadata(&canonical).map_err(|_| format!("theory file `{path}` not found"))?;
        if !metadata.is_file() {
            return Err(format!("theory file `{path}` is not a regular file"));
        }
        Ok(())
    }

    fn validation_functions(&mut self, path: &str) -> Result<Arc<HashSet<String>>, ReferenceError> {
        let canonical = self
            .confine(path, "test file")
            .map_err(ReferenceError::Unlinked)?;
        if let Some(cached) = self.validation_cache.get(&canonical) {
            return cached.clone();
        }
        let result = self
            .read_reference(&canonical, path, "test file")
            .map(|text| Arc::new(collect_function_names(&text)));
        self.validation_cache.insert(canonical, result.clone());
        result
    }

    fn read_reference(
        &mut self,
        canonical: &Path,
        reference: &str,
        kind: &str,
    ) -> Result<String, ReferenceError> {
        #[cfg(test)]
        {
            self.reference_reads += 1;
        }
        let read = read_bounded_path(canonical, self.limits.reference_file_bytes);
        let bytes_read = match &read {
            Ok(bytes) => bytes.len() as u64,
            Err(error) => error.bytes_read(),
        };
        self.read_budget
            .charge(bytes_read, reference)
            .map_err(ReferenceError::Aggregate)?;
        let bytes = read.map_err(|error| {
            let reason = match error {
                BoundedReadError::TooLarge { .. } => format!(
                    "{kind} `{reference}` exceeds the {} limit",
                    limit_label(self.limits.reference_file_bytes)
                ),
                BoundedReadError::NotRegularFile => {
                    format!("{kind} `{reference}` is not a regular file")
                }
                BoundedReadError::Io { .. } => {
                    format!("{kind} `{reference}` is not readable as text")
                }
            };
            ReferenceError::Unlinked(reason)
        })?;
        String::from_utf8(bytes).map_err(|_| {
            ReferenceError::Unlinked(format!("{kind} `{reference}` is not readable as text"))
        })
    }
}

/// Count every tree-sitter node, named and anonymous, including the root, and
/// check the depth of the complete syntax tree. The node budget is shared by
/// all files in one index call; declaration collection does not add to it.
fn check_ast_bounds(
    root: Node<'_>,
    relative_path: &str,
    state: &mut IndexState<'_>,
) -> Result<(), String> {
    let mut cursor = root.walk();
    let mut depth = 0_usize;
    loop {
        if depth > state.limits.max_ast_depth {
            return Err(format!(
                "`{relative_path}` exceeds the {} AST nesting limit",
                state.limits.max_ast_depth
            ));
        }
        state.note_ast_node(relative_path)?;
        if cursor.goto_first_child() {
            depth += 1;
            continue;
        }
        loop {
            if cursor.goto_next_sibling() {
                break;
            }
            if !cursor.goto_parent() {
                return Ok(());
            }
            depth -= 1;
        }
    }
}

fn collect_symbols(
    root: Node<'_>,
    source: &[u8],
    relative_path: &str,
    state: &mut IndexState<'_>,
    out: &mut Vec<Symbol>,
) -> Result<(), String> {
    let mut stack = vec![(root, String::new(), 0_usize)];
    while let Some((node, prefix, depth)) = stack.pop() {
        if depth > state.limits.max_ast_depth {
            return Err(format!(
                "`{relative_path}` exceeds the {} AST nesting limit",
                state.limits.max_ast_depth
            ));
        }
        for index in 0..node.named_child_count() {
            let Some(child) = node.named_child(index as u32) else {
                continue;
            };
            match child.kind() {
                "function_definition" => {
                    out.push(build_symbol(child, source, relative_path, &prefix, state)?);
                }
                "class_definition" => {
                    let name = node_name(child, source);
                    if let Some(body) = child.child_by_field_name("body") {
                        stack.push((body, format!("{prefix}{name}."), depth + 1));
                    }
                }
                "decorated_definition" => {
                    for inner_index in 0..child.named_child_count() {
                        let Some(inner) = child.named_child(inner_index as u32) else {
                            continue;
                        };
                        match inner.kind() {
                            "function_definition" => {
                                out.push(build_symbol(
                                    inner,
                                    source,
                                    relative_path,
                                    &prefix,
                                    state,
                                )?);
                            }
                            "class_definition" => {
                                let name = node_name(inner, source);
                                if let Some(body) = inner.child_by_field_name("body") {
                                    stack.push((body, format!("{prefix}{name}."), depth + 1));
                                }
                            }
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }
    }
    Ok(())
}

fn node_name(node: Node<'_>, source: &[u8]) -> String {
    node.child_by_field_name("name")
        .map(|name| name.utf8_text(source).unwrap_or_default().to_string())
        .unwrap_or_default()
}

fn build_symbol(
    node: Node<'_>,
    source: &[u8],
    relative_path: &str,
    prefix: &str,
    state: &mut IndexState<'_>,
) -> Result<Symbol, String> {
    let name = node_name(node, source);
    let docstring = docstring(node, source);
    let (mut theory_refs, mut validation_refs) = docstring
        .as_deref()
        .map(parse_references)
        .unwrap_or_default();
    let cap = state.limits.max_references_per_symbol;
    let total = theory_refs.len() + validation_refs.len();
    if total > cap {
        theory_refs.truncate(cap);
        validation_refs.truncate(cap - theory_refs.len());
        state.diagnostic(
            relative_path,
            format!(
                "symbol `{prefix}{name}` has {total} references; only the first {cap} were indexed"
            ),
        );
    }
    Ok(Symbol {
        relative_path: relative_path.to_string(),
        qualified_name: format!("{prefix}{name}"),
        start_line: node.start_position().row as u32 + 1,
        end_line: node.end_position().row as u32 + 1,
        theory: theory_refs
            .into_iter()
            .map(|reference| resolve_theory(state, reference))
            .collect::<Result<Vec<_>, _>>()?,
        validation: validation_refs
            .into_iter()
            .map(|reference| resolve_validation(state, reference))
            .collect::<Result<Vec<_>, _>>()?,
        docstring,
    })
}

fn docstring(node: Node<'_>, source: &[u8]) -> Option<String> {
    let body = node.child_by_field_name("body")?;
    let first = body.named_child(0)?;
    if first.kind() != "expression_statement" {
        return None;
    }
    let string = first.named_child(0)?;
    let raw = string.utf8_text(source).ok()?;
    Some(
        raw.trim()
            .trim_start_matches(['r', 'b', 'f', 'u'])
            .trim_matches(|character| character == '"' || character == '\'')
            .to_string(),
    )
}

fn parse_references(docstring: &str) -> (Vec<String>, Vec<String>) {
    let mut theory = Vec::new();
    let mut validation = Vec::new();
    for line in docstring.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("Theory:") {
            theory.extend(split_references(rest));
        } else if let Some(rest) = line.strip_prefix("Validation:") {
            validation.extend(split_references(rest));
        }
    }
    (theory, validation)
}

fn split_references(value: &str) -> Vec<String> {
    value
        .split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(str::to_string)
        .collect()
}

/// Docstring references use `/` separators only. `Path` on Windows treats a
/// backslash as a separator, so the explicit check keeps both platforms equal.
fn is_safe_reference_path(path: &str) -> bool {
    !path.contains('\\') && heron_domain::is_safe_relative(path)
}

fn is_pdf_reference(path: &str) -> bool {
    path.to_ascii_lowercase().ends_with(".pdf")
}

fn resolve_theory(state: &mut IndexState<'_>, reference: String) -> Result<TheoryLink, String> {
    let (path, anchor) = match reference.split_once('#') {
        Some((path, anchor)) if !anchor.is_empty() => (path.to_string(), Some(anchor.to_string())),
        Some((path, _)) => (path.to_string(), None),
        None => (reference.clone(), None),
    };
    let status = if !is_safe_reference_path(&path) {
        LinkStatus::Unlinked("theory path must be safe and relative".to_string())
    } else if is_pdf_reference(&path) {
        match state.theory_pdf(&path) {
            Ok(()) => LinkStatus::Linked,
            Err(reason) => LinkStatus::Unlinked(reason),
        }
    } else {
        match state.theory_slugs(&path) {
            Err(ReferenceError::Unlinked(reason)) => LinkStatus::Unlinked(reason),
            Err(ReferenceError::Aggregate(error)) => return Err(error),
            Ok(slugs) => match &anchor {
                Some(anchor) => {
                    if !slugs.contains(&slugify(anchor)) && !slugs.contains(anchor) {
                        LinkStatus::Unlinked(format!("anchor `#{anchor}` not found"))
                    } else {
                        LinkStatus::Linked
                    }
                }
                None => LinkStatus::Linked,
            },
        }
    };
    Ok(TheoryLink {
        reference,
        path,
        anchor,
        status,
    })
}

fn resolve_validation(
    state: &mut IndexState<'_>,
    reference: String,
) -> Result<ValidationLink, String> {
    let (path, function) = match reference.split_once("::") {
        Some((path, function)) if !function.is_empty() => {
            (path.to_string(), Some(function.to_string()))
        }
        Some((path, _)) => (path.to_string(), None),
        None => (reference.clone(), None),
    };
    let status = if !is_safe_reference_path(&path) {
        LinkStatus::Unlinked("test path must be safe and relative".to_string())
    } else {
        match state.validation_functions(&path) {
            Err(ReferenceError::Unlinked(reason)) => LinkStatus::Unlinked(reason),
            Err(ReferenceError::Aggregate(error)) => return Err(error),
            Ok(names) => match &function {
                Some(function) if !names.contains(function) => {
                    LinkStatus::Unlinked(format!("test `{function}` not found"))
                }
                _ => LinkStatus::Linked,
            },
        }
    };
    Ok(ValidationLink {
        reference,
        path,
        function,
        status,
    })
}

fn collect_function_names(source: &str) -> HashSet<String> {
    let mut names = HashSet::new();
    let Ok(tree) = parse(source) else {
        return names;
    };
    let mut cursor = tree.walk();
    loop {
        if cursor.node().kind() == "function_definition" {
            if let Some(name) = cursor.node().child_by_field_name("name") {
                if let Ok(text) = name.utf8_text(source.as_bytes()) {
                    names.insert(text.to_string());
                }
            }
        }
        if cursor.goto_first_child() {
            continue;
        }
        loop {
            if cursor.goto_next_sibling() {
                break;
            }
            if !cursor.goto_parent() {
                return names;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    #[cfg(unix)]
    use std::time::Duration;

    use super::*;

    fn write(root: &Path, relative: &str, source: &str) {
        let path = root.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, source).unwrap();
    }

    #[cfg(unix)]
    fn index_with_timeout(root: PathBuf) -> Result<IndexResult<Symbol>, String> {
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(index_plugin(&root));
        });
        receiver
            .recv_timeout(Duration::from_secs(10))
            .unwrap_or_else(|_| {
                panic!("indexing did not finish; a special file must never be opened")
            })
    }

    #[cfg(unix)]
    fn create_file_link(target: &Path, link: &Path) -> std::io::Result<()> {
        std::os::unix::fs::symlink(target, link)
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

    #[cfg(unix)]
    fn create_fifo(path: &Path) -> std::io::Result<()> {
        use std::os::unix::ffi::OsStrExt;
        let path = std::ffi::CString::new(path.as_os_str().as_bytes()).unwrap();
        let result = unsafe { libc::mkfifo(path.as_ptr(), 0o600) };
        if result == 0 {
            Ok(())
        } else {
            Err(std::io::Error::last_os_error())
        }
    }

    #[test]
    fn indexes_links_when_anchor_and_test_exist() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        write(root, "theory.md", "# Demo\n\n## Training Objective\n");
        write(root, "tests/test_x.py", "def test_present():\n    pass\n");
        write(
            root,
            "mod.py",
            "def train():\n    \"\"\"Doc.\n\n    Theory: theory.md#training-objective\n    Validation: tests/test_x.py::test_present\n    \"\"\"\n    return 1\n",
        );
        let result = index_plugin(root).unwrap();
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        assert_eq!(result.symbols.len(), 1);
        assert_eq!(result.symbols[0].qualified_name, "train");
        assert_eq!(result.symbols[0].relative_path, "mod.py");
        assert!(matches!(
            result.symbols[0].theory[0].status,
            LinkStatus::Linked
        ));
        assert!(matches!(
            result.symbols[0].validation[0].status,
            LinkStatus::Linked
        ));
    }

    #[test]
    fn reports_missing_anchor_and_test() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        write(root, "theory.md", "# Only Heading\n");
        write(root, "tests/test_x.py", "def test_present():\n    pass\n");
        write(
            root,
            "mod.py",
            "def f():\n    \"\"\"Doc.\n\n    Theory: theory.md#missing\n    Validation: tests/test_x.py::test_absent\n    \"\"\"\n",
        );
        let result = index_plugin(root).unwrap();
        assert_eq!(result.symbols.len(), 1);
        assert!(matches!(
            result.symbols[0].theory[0].status,
            LinkStatus::Unlinked(_)
        ));
        assert!(matches!(
            result.symbols[0].validation[0].status,
            LinkStatus::Unlinked(_)
        ));
    }

    #[test]
    fn ignores_tests_directory() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        write(root, "mod.py", "def f():\n    pass\n");
        write(root, "tests/test_mod.py", "def test_f():\n    pass\n");
        let result = index_plugin(root).unwrap();
        assert!(result
            .symbols
            .iter()
            .any(|symbol| symbol.qualified_name == "f"));
        assert!(result
            .symbols
            .iter()
            .all(|symbol| !symbol.relative_path.starts_with("tests/")));
    }

    #[cfg(unix)]
    #[test]
    fn excludes_a_file_link_into_tests() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        write(root, "tests/real.py", "def test_hidden():\n    pass\n");
        write(root, "code/visible.py", "def visible():\n    pass\n");
        create_file_link(&root.join("tests/real.py"), &root.join("code/helper.py"))
            .expect("failed to create the test file link");

        let result = index_plugin(root).unwrap();
        let names: Vec<&str> = result
            .symbols
            .iter()
            .map(|symbol| symbol.qualified_name.as_str())
            .collect();
        assert_eq!(names, vec!["visible"]);
    }

    #[test]
    fn excludes_a_tests_directory_in_any_case() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        write(root, "mod.py", "def f():\n    pass\n");
        write(root, "Tests/test_mod.py", "def test_f():\n    pass\n");
        write(root, "TESTS/other.py", "def test_other():\n    pass\n");
        let result = index_plugin(root).unwrap();
        assert_eq!(result.symbols.len(), 1);
        assert_eq!(result.symbols[0].qualified_name, "f");
    }

    #[test]
    fn excludes_runtime_directories_the_revision_hash_ignores() {
        // A plugin developed in place holds a virtual environment and maybe
        // installed JS packages. Walking them would exceed the discovered-file
        // bound and index files the revision hash never sees.
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        write(root, "mod.py", "def f():\n    pass\n");
        for index in 0..4 {
            write(
                root,
                &format!(".venv/lib/site-packages/mod{index}.py"),
                "def hidden():\n    pass\n",
            );
            write(
                root,
                &format!("node_modules/pkg/mod{index}.py"),
                "def hidden():\n    pass\n",
            );
        }
        let limits = Limits {
            max_discovered_files: 2,
            ..Limits::default()
        };
        let run = index_plugin_with(root, limits).expect("runtime directories must not be walked");
        assert_eq!(run.result.symbols.len(), 1);
        assert_eq!(run.result.symbols[0].qualified_name, "f");
        assert!(
            run.result.diagnostics.is_empty(),
            "{:?}",
            run.result.diagnostics
        );
    }

    #[test]
    fn errors_do_not_include_absolute_plugin_paths() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        write(root, "one.py", "def one():\n    pass\n");
        write(root, "two.py", "def two():\n    pass\n");
        let limits = Limits {
            max_total_source_bytes: 20,
            ..Limits::default()
        };
        let error = index_plugin_with(root, limits).unwrap_err();
        assert!(
            error.contains("20 bytes total source limit"),
            "unexpected error: {error}"
        );
        let canonical = root.canonicalize().unwrap();
        assert!(
            !error.contains(&canonical.display().to_string()),
            "the error must not name the absolute plugin root: {error}"
        );
        assert!(
            !error.contains(&root.display().to_string()),
            "the error must not name the absolute plugin root: {error}"
        );

        // A per-file problem becomes a diagnostic whose path is relative.
        let limits = Limits {
            source_file_bytes: 4,
            ..Limits::default()
        };
        let run = index_plugin_with(root, limits).unwrap();
        assert!(
            run.result
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.path == "one.py"),
            "{:?}",
            run.result.diagnostics
        );
    }

    #[test]
    fn indexes_class_methods_and_nested_classes() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        write(
            root,
            "mod.py",
            "class Outer:\n    def method(self):\n        pass\n\n    class Inner:\n        def nested(self):\n            pass\n",
        );
        let result = index_plugin(root).unwrap();
        let names: Vec<&str> = result
            .symbols
            .iter()
            .map(|symbol| symbol.qualified_name.as_str())
            .collect();
        assert_eq!(names, vec!["Outer.method", "Outer.Inner.nested"]);
    }

    #[test]
    fn matches_uppercase_python_extension() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        write(root, "MOD.PY", "def upper():\n    pass\n");
        let result = index_plugin(root).unwrap();
        assert_eq!(result.symbols.len(), 1);
        assert_eq!(result.symbols[0].qualified_name, "upper");
    }

    #[test]
    fn rejects_an_oversized_reference() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        write(
            root,
            "big.md",
            &"a".repeat((Limits::default().reference_file_bytes + 1) as usize),
        );
        write(
            root,
            "mod.py",
            "def f():\n    \"\"\"Doc.\n\n    Theory: big.md\n    \"\"\"\n",
        );
        let result = index_plugin(root).unwrap();
        match &result.symbols[0].theory[0].status {
            LinkStatus::Unlinked(reason) => {
                assert!(reason.contains("2 MiB"), "unexpected reason: {reason}")
            }
            LinkStatus::Linked => panic!("an oversized reference must not be linked"),
        }
    }

    #[test]
    fn distinct_reference_reads_count_toward_the_total_budget() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        for path in ["a.md", "b.md", "c.md", "d.md"] {
            write(root, path, &"a".repeat(16));
        }
        let source = "def f():\n    \"\"\"Theory: a.md, b.md, c.md, d.md\"\"\"\n";
        write(root, "mod.py", source);
        let aggregate_limit = source.len() as u64 + 2 * 16;
        let limits = Limits {
            max_total_source_bytes: aggregate_limit,
            ..Limits::default()
        };

        let error = index_plugin_with(root, limits).unwrap_err();
        assert!(
            error.contains(&format!("{aggregate_limit} bytes total source limit")),
            "unexpected error: {error}"
        );
        assert!(
            error.contains("c.md"),
            "the third reference must cross the budget: {error}"
        );
    }

    #[test]
    fn skips_an_undecodable_source_file() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fs::write(root.join("bad.py"), [0xFF_u8, 0xFE, 0x00]).unwrap();
        write(root, "good.py", "def good():\n    pass\n");
        let result = index_plugin(root).unwrap();
        assert_eq!(result.symbols.len(), 1);
        assert_eq!(result.symbols[0].qualified_name, "good");
        assert_eq!(result.diagnostics.len(), 1);
        assert_eq!(result.diagnostics[0].path, "bad.py");
        assert!(
            result.diagnostics[0].reason.contains("not valid UTF-8"),
            "unexpected reason: {}",
            result.diagnostics[0].reason
        );
    }

    #[test]
    fn skips_an_oversized_source_file() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        write(root, "big.py", &"a".repeat(64));
        write(root, "good.py", "def good():\n    pass\n");
        let limits = Limits {
            source_file_bytes: 32,
            ..Limits::default()
        };
        let run = index_plugin_with(root, limits).unwrap();
        assert_eq!(run.result.symbols.len(), 1);
        assert_eq!(run.result.symbols[0].qualified_name, "good");
        assert_eq!(run.result.diagnostics.len(), 1);
        assert_eq!(run.result.diagnostics[0].path, "big.py");
        assert!(
            run.result.diagnostics[0]
                .reason
                .contains("exceeds the 32 bytes source file limit"),
            "unexpected reason: {}",
            run.result.diagnostics[0].reason
        );
    }

    #[test]
    fn over_cap_source_probes_count_toward_the_total_budget() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let source_file_bytes = 32_u64;
        for index in 0..4 {
            write(
                root,
                &format!("file{index}.py"),
                &"x".repeat((source_file_bytes + 1) as usize),
            );
        }
        // Two probes fit; the third crosses this small test budget. The fourth
        // file must never be reached.
        let aggregate_limit = 3 * (source_file_bytes + 1) - 1;
        let limits = Limits {
            source_file_bytes,
            max_total_source_bytes: aggregate_limit,
            ..Limits::default()
        };

        let error = index_plugin_with(root, limits).unwrap_err();
        assert!(
            error.contains(&format!("{aggregate_limit} bytes total source limit")),
            "unexpected error: {error}"
        );
        assert!(
            error.contains("file2.py"),
            "the third over-cap probe must fail the index: {error}"
        );
    }

    #[test]
    fn errors_when_discovered_files_exceed_the_limit() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        for index in 0..3 {
            write(root, &format!("file{index}.py"), "def f():\n    pass\n");
        }
        let limits = Limits {
            max_discovered_files: 2,
            ..Limits::default()
        };
        let error = index_plugin_with(root, limits).unwrap_err();
        assert!(
            error.contains("discovered-file limit"),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn errors_when_discovered_directories_exceed_the_limit() {
        let temp = tempfile::tempdir().unwrap();
        for index in 0..3 {
            fs::create_dir(temp.path().join(format!("empty{index}"))).unwrap();
        }
        let directory_limit = 2;
        let limits = Limits {
            max_discovered_directories: directory_limit,
            ..Limits::default()
        };

        let error = index_plugin_with(temp.path(), limits).unwrap_err();
        assert!(
            error.contains(&format!(
                "{directory_limit} discovered-directory limit at `"
            )),
            "unexpected error: {error}"
        );
        assert!(
            !error.contains(&temp.path().canonicalize().unwrap().display().to_string()),
            "the error must not name the absolute plugin root: {error}"
        );
    }

    #[test]
    fn errors_when_total_source_bytes_exceed_the_limit() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        write(root, "one.py", "def one():\n    pass\n");
        write(root, "two.py", "def two():\n    pass\n");
        let limits = Limits {
            max_total_source_bytes: 20,
            ..Limits::default()
        };
        let error = index_plugin_with(root, limits).unwrap_err();
        assert!(
            error.contains("20 bytes total source limit"),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn errors_when_directory_depth_exceeds_the_limit() {
        let temp = tempfile::tempdir().unwrap();
        let mut directory = temp.path().to_path_buf();
        for level in 0..10 {
            directory = directory.join(format!("d{level}"));
            fs::create_dir(&directory).unwrap();
        }
        write(&directory, "mod.py", "def f():\n    pass\n");
        let limits = Limits {
            max_directory_depth: 3,
            ..Limits::default()
        };
        let error = index_plugin_with(temp.path(), limits).unwrap_err();
        assert!(
            error.contains("directory depth limit"),
            "unexpected error: {error}"
        );
        assert!(
            error.contains("d0/d1/d2/d3"),
            "the error must name the plugin-relative directory: {error}"
        );
        assert!(
            !error.contains(&temp.path().canonicalize().unwrap().display().to_string()),
            "the error must not name the absolute plugin root: {error}"
        );
    }

    #[test]
    fn errors_when_python_nesting_exceeds_the_limit() {
        let temp = tempfile::tempdir().unwrap();
        let mut source = String::new();
        for level in 0..40 {
            source.push_str(&"    ".repeat(level));
            source.push_str(&format!("class C{level}:\n"));
        }
        source.push_str(&"    ".repeat(40));
        source.push_str("pass\n");
        write(temp.path(), "deep.py", &source);
        let limits = Limits {
            max_ast_depth: 8,
            ..Limits::default()
        };
        let error = index_plugin_with(temp.path(), limits).unwrap_err();
        assert!(
            error.contains("AST nesting limit"),
            "unexpected error: {error}"
        );
        assert!(
            error.contains("deep.py"),
            "error must name the path: {error}"
        );
    }

    #[test]
    fn errors_when_ast_nodes_exceed_the_limit() {
        let temp = tempfile::tempdir().unwrap();
        let mut source = String::new();
        for index in 0..10 {
            source.push_str(&format!("def f{index}():\n    pass\n"));
        }
        write(temp.path(), "wide.py", &source);
        let limits = Limits {
            max_ast_nodes: 5,
            ..Limits::default()
        };
        let error = index_plugin_with(temp.path(), limits).unwrap_err();
        assert!(
            error.contains("AST node limit"),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn errors_when_an_enormous_function_body_exceeds_the_ast_limit() {
        let temp = tempfile::tempdir().unwrap();
        let statement = "   pass\n";
        let header = "def enormous():\n";
        let statement_count =
            (crate::walk::SOURCE_FILE_LIMIT as usize - header.len()) / statement.len();
        let source = format!("{header}{}", statement.repeat(statement_count));
        assert_eq!(source.len() as u64, crate::walk::SOURCE_FILE_LIMIT);
        write(temp.path(), "body.py", &source);
        let node_limit = 1_024;
        let limits = Limits {
            max_ast_nodes: node_limit,
            ..Limits::default()
        };

        let error = index_plugin_with(temp.path(), limits).unwrap_err();
        assert!(
            error.contains(&format!("{node_limit} AST node limit")),
            "unexpected error: {error}"
        );
        assert!(error.contains("body.py"), "unexpected error: {error}");
    }

    #[test]
    fn caps_references_per_symbol_and_reads_each_file_once() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        write(root, "theory.md", "# Heading\n");
        let mut source = String::from("def f():\n    \"\"\"Doc.\n\n    Theory: ");
        for _ in 0..40 {
            source.push_str("theory.md, ");
        }
        source.push_str("\"\"\"\n");
        write(root, "mod.py", &source);
        let run = index_plugin_with(root, Limits::default()).unwrap();
        assert_eq!(run.result.symbols.len(), 1);
        assert_eq!(run.result.symbols[0].theory.len(), 32);
        assert_eq!(run.result.diagnostics.len(), 1);
        assert!(
            run.result.diagnostics[0].reason.contains("40 references")
                && run.result.diagnostics[0].reason.contains("first 32"),
            "unexpected reason: {}",
            run.result.diagnostics[0].reason
        );
        assert_eq!(
            run.reference_reads, 1,
            "a memoized reference must be read once per index"
        );
    }

    #[test]
    fn reads_each_referenced_validation_file_once() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        write(root, "tests/test_x.py", "def test_present():\n    pass\n");
        write(
            root,
            "mod.py",
            "def g():\n    \"\"\"Validation: tests/test_x.py::test_present\"\"\"\n\ndef h():\n    \"\"\"Validation: tests/test_x.py::test_present\"\"\"\n",
        );
        let run = index_plugin_with(root, Limits::default()).unwrap();
        assert_eq!(run.result.symbols.len(), 2);
        assert_eq!(
            run.reference_reads, 1,
            "one referenced file must be read once per index"
        );
    }

    #[test]
    fn rejects_a_reference_that_escapes_through_a_directory_link() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("theory.md"), "# Outside\n").unwrap();
        create_directory_link(outside.path(), &root.join("escape"))
            .expect("failed to create the test directory link");
        write(root, "inside.md", "# Inside\n");
        write(
            root,
            "mod.py",
            "def f():\n    \"\"\"Doc.\n\n    Theory: escape/theory.md, inside.md\n    \"\"\"\n",
        );
        let result = index_plugin(root).unwrap();
        match &result.symbols[0].theory[0].status {
            LinkStatus::Unlinked(reason) => assert!(
                reason.contains("escapes the plugin directory"),
                "unexpected reason: {reason}"
            ),
            LinkStatus::Linked => {
                panic!("a reference that escapes through a link must not be linked")
            }
        }
        assert!(matches!(
            result.symbols[0].theory[1].status,
            LinkStatus::Linked
        ));
    }

    #[cfg(unix)]
    #[test]
    fn rejects_a_reference_that_escapes_through_a_file_link() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("theory.md"), "# Outside\n").unwrap();
        create_file_link(&outside.path().join("theory.md"), &root.join("linked.md"))
            .expect("failed to create the test file link");
        write(root, "inside.md", "# Inside\n");
        write(
            root,
            "mod.py",
            "def f():\n    \"\"\"Doc.\n\n    Theory: linked.md, inside.md\n    \"\"\"\n",
        );
        let result = index_plugin(root).unwrap();
        match &result.symbols[0].theory[0].status {
            LinkStatus::Unlinked(reason) => assert!(
                reason.contains("escapes the plugin directory"),
                "unexpected reason: {reason}"
            ),
            LinkStatus::Linked => {
                panic!("a reference that escapes through a link must not be linked")
            }
        }
        assert!(matches!(
            result.symbols[0].theory[1].status,
            LinkStatus::Linked
        ));
    }

    #[test]
    fn skips_a_directory_link_named_like_a_source() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fs::create_dir(root.join("target.py")).unwrap();
        create_directory_link(&root.join("target.py"), &root.join("linked.py"))
            .expect("failed to create the test directory link");
        write(root, "good.py", "def good():\n    pass\n");
        let result = index_plugin(root).unwrap();
        assert_eq!(result.symbols.len(), 1);
        assert_eq!(result.symbols[0].qualified_name, "good");
        assert_eq!(result.diagnostics.len(), 1);
        assert_eq!(result.diagnostics[0].path, "linked.py");
        assert!(
            result.diagnostics[0].reason.contains("not a regular file"),
            "unexpected reason: {}",
            result.diagnostics[0].reason
        );
    }

    #[test]
    fn does_not_walk_a_directory_link_inside_the_root() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        write(root, "real/source.py", "def f():\n    pass\n");
        create_directory_link(&root.join("real"), &root.join("alias"))
            .expect("failed to create the test directory link");
        let result = index_plugin(root).unwrap();
        assert_eq!(result.symbols.len(), 1);
        assert_eq!(result.symbols[0].relative_path, "real/source.py");
    }

    #[cfg(unix)]
    #[test]
    fn skips_a_fifo_named_like_a_source() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        create_fifo(&root.join("x.py")).expect("failed to create the test FIFO");
        write(root, "good.py", "def good():\n    pass\n");
        let result = index_with_timeout(root.to_path_buf()).expect("indexing a FIFO must not fail");
        assert_eq!(result.symbols.len(), 1);
        assert_eq!(result.symbols[0].qualified_name, "good");
        assert_eq!(result.diagnostics.len(), 1);
        assert_eq!(result.diagnostics[0].path, "x.py");
        assert!(
            result.diagnostics[0].reason.contains("not a regular file"),
            "unexpected reason: {}",
            result.diagnostics[0].reason
        );
    }

    #[cfg(unix)]
    #[test]
    fn rejects_a_theory_reference_to_a_fifo() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        create_fifo(&root.join("pipe.md")).expect("failed to create the test FIFO");
        write(
            root,
            "mod.py",
            "def f():\n    \"\"\"Doc.\n\n    Theory: pipe.md\n    \"\"\"\n",
        );
        let result = index_with_timeout(root.to_path_buf())
            .expect("indexing a FIFO reference must not fail");
        assert_eq!(result.symbols.len(), 1);
        match &result.symbols[0].theory[0].status {
            LinkStatus::Unlinked(reason) => assert!(
                reason.contains("not a regular file"),
                "unexpected reason: {reason}"
            ),
            LinkStatus::Linked => panic!("a FIFO reference must not be linked"),
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_fifo_swapped_in_after_the_reference_check_does_not_block() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        write(root, "pipe.md", "# Before the swap\n");
        write(
            root,
            "mod.py",
            "def f():\n    \"\"\"Theory: pipe.md\"\"\"\n",
        );
        let target = root.canonicalize().unwrap().join("pipe.md");
        let hook_target = target.clone();
        crate::walk::set_before_open_for_test(Some(Arc::new(move |path| {
            if path == hook_target.as_path() {
                fs::remove_file(path).unwrap();
                create_fifo(path).unwrap();
            }
        })));

        let result = index_with_timeout(root.to_path_buf());
        crate::walk::set_before_open_for_test(None);
        let result = result.expect("a FIFO swapped in before open must not block indexing");
        match &result.symbols[0].theory[0].status {
            LinkStatus::Unlinked(reason) => assert!(
                reason.contains("not a regular file"),
                "unexpected reason: {reason}"
            ),
            LinkStatus::Linked => panic!("a swapped-in FIFO must not be linked"),
        }
    }

    #[cfg(unix)]
    #[test]
    fn does_not_index_a_source_that_escapes_through_a_file_link() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("evil.py"), "def evil():\n    pass\n").unwrap();
        create_file_link(&outside.path().join("evil.py"), &root.join("alias.py"))
            .expect("failed to create the test file link");
        let result = index_plugin(root).unwrap();
        assert!(
            result.symbols.is_empty(),
            "escaped source was indexed: {:?}",
            result
                .symbols
                .iter()
                .map(|symbol| (&symbol.relative_path, &symbol.qualified_name))
                .collect::<Vec<_>>()
        );
    }

    #[cfg(unix)]
    #[test]
    fn deduplicates_a_file_reached_through_two_names() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        write(root, "source.py", "def once():\n    pass\n");
        create_file_link(&root.join("source.py"), &root.join("alias.py"))
            .expect("failed to create the test file link");
        let result = index_plugin(root).unwrap();
        assert_eq!(result.symbols.len(), 1);
        assert_eq!(result.symbols[0].qualified_name, "once");
    }

    #[cfg(unix)]
    #[test]
    fn keeps_distinct_non_utf8_names_distinct() {
        use std::ffi::OsString;
        use std::os::unix::ffi::OsStringExt;

        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fs::write(
            root.join(OsString::from_vec(b"name\xFF.py".to_vec())),
            "def first():\n    pass\n",
        )
        .unwrap();
        fs::write(
            root.join(OsString::from_vec(b"name\xFE.py".to_vec())),
            "def second():\n    pass\n",
        )
        .unwrap();
        // A literal `%FE` name must stay distinct from byte 0xFE, so `%` is
        // encoded as `%25` in reported paths.
        fs::write(root.join("name%FE.py"), "def third():\n    pass\n").unwrap();
        let result = index_plugin(root).unwrap();
        let mut paths: Vec<&str> = result
            .symbols
            .iter()
            .map(|symbol| symbol.relative_path.as_str())
            .collect();
        paths.sort_unstable();
        assert_eq!(paths, vec!["name%25FE.py", "name%FE.py", "name%FF.py"]);
    }

    fn contract_fixture() -> serde_json::Value {
        serde_json::from_str(crate::slug::CONTRACT_FIXTURE).unwrap()
    }

    fn contents_of<'a>(case: &'a serde_json::Value, path: &str) -> Option<&'a str> {
        case["contents"].get(path).and_then(|value| value.as_str())
    }

    fn write_contract_file(root: &Path, path: &str, contents: Option<&str>) {
        if let Some(contents) = contents {
            write(root, path, contents);
            return;
        }
        if path.to_ascii_lowercase().ends_with(".pdf") {
            // Invalid UTF-8 proves a PDF is never decoded as text: a reader
            // that opened it would report it as unreadable.
            let full = root.join(path);
            fs::create_dir_all(full.parent().unwrap()).unwrap();
            fs::write(full, b"%PDF-1.4\n\xFF\xFE\x00").unwrap();
            return;
        }
        write(root, path, "# Heading\n");
    }

    fn assert_contract_case_links(case: &serde_json::Value, reference: &str, theory: bool) {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        for file in case["project_files"].as_array().unwrap() {
            let file = file.as_str().unwrap();
            write_contract_file(root, file, contents_of(case, file));
        }
        let label = if theory { "Theory" } else { "Validation" };
        write(
            root,
            "mod.py",
            &format!("def f():\n    \"\"\"Doc.\n\n    {label}: {reference}\n    \"\"\"\n"),
        );
        let run = index_plugin_with(root, Limits::default()).unwrap();
        assert_eq!(
            run.result.symbols.len(),
            1,
            "fixture `{}`",
            case["name"].as_str().unwrap()
        );
        let linked = if theory {
            matches!(run.result.symbols[0].theory[0].status, LinkStatus::Linked)
        } else {
            matches!(
                run.result.symbols[0].validation[0].status,
                LinkStatus::Linked
            )
        };
        assert_eq!(
            linked,
            case["linked"].as_bool().unwrap(),
            "fixture `{}`",
            case["name"].as_str().unwrap()
        );
        if let Some(reads) = case["reads"].as_array() {
            assert_eq!(
                run.reference_reads,
                reads.len(),
                "fixture `{}` reference reads",
                case["name"].as_str().unwrap()
            );
        }
    }

    #[test]
    fn theory_references_match_the_shared_contract_fixtures() {
        let fixture = contract_fixture();
        let cases = fixture["theory_references"].as_array().unwrap();
        assert!(!cases.is_empty());
        for case in cases {
            assert_contract_case_links(case, case["reference"].as_str().unwrap(), true);
        }
    }

    #[test]
    fn validation_references_match_the_shared_contract_fixtures() {
        let fixture = contract_fixture();
        let cases = fixture["validation_references"].as_array().unwrap();
        assert!(!cases.is_empty());
        for case in cases {
            assert_contract_case_links(case, case["reference"].as_str().unwrap(), false);
        }
    }
}
