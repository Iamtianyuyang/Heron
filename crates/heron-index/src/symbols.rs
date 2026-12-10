use std::fs;
use std::path::{Path, PathBuf};

use tree_sitter::{Node, Parser, Tree};

use crate::slug::{heading_slugs, slugify};

const EXCLUDED_DIRS: [&str; 3] = ["tests", "__pycache__", ".git"];
const REFERENCE_LIMIT: u64 = 2 * 1024 * 1024;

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

pub fn index_plugin(root: &Path) -> Result<Vec<Symbol>, String> {
    let root = root.canonicalize().map_err(|error| error.to_string())?;
    let mut files = Vec::new();
    collect_python_files(&root, &root, &mut files)?;
    files.sort();
    let mut symbols = Vec::new();
    for file in files {
        let relative = file
            .strip_prefix(&root)
            .map_err(|error| error.to_string())?
            .to_string_lossy()
            .replace('\\', "/");
        let source = fs::read_to_string(&file).map_err(|error| error.to_string())?;
        let tree = parse(&source)?;
        collect_from_node(
            tree.root_node(),
            source.as_bytes(),
            &relative,
            "",
            &root,
            &mut symbols,
        )?;
    }
    symbols.sort_by(|left, right| {
        left.relative_path
            .cmp(&right.relative_path)
            .then(left.start_line.cmp(&right.start_line))
    });
    Ok(symbols)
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

fn collect_python_files(
    root: &Path,
    directory: &Path,
    files: &mut Vec<PathBuf>,
) -> Result<(), String> {
    for entry in fs::read_dir(directory).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        let path = entry.path();
        let file_type = entry.file_type().map_err(|error| error.to_string())?;
        if file_type.is_dir() {
            let name = entry.file_name().to_string_lossy().to_string();
            if !EXCLUDED_DIRS.contains(&name.as_str()) {
                collect_python_files(root, &path, files)?;
            }
        } else if path.extension().and_then(|value| value.to_str()) == Some("py") {
            let canonical = path.canonicalize().map_err(|error| error.to_string())?;
            if canonical.starts_with(root) {
                files.push(canonical);
            }
        }
    }
    Ok(())
}

fn collect_from_node(
    node: Node,
    source: &[u8],
    relative_path: &str,
    prefix: &str,
    root: &Path,
    out: &mut Vec<Symbol>,
) -> Result<(), String> {
    for index in 0..node.named_child_count() {
        let Some(child) = node.named_child(index) else {
            continue;
        };
        match child.kind() {
            "function_definition" => {
                out.push(build_symbol(child, source, relative_path, prefix, root)?)
            }
            "class_definition" => {
                let name = child
                    .child_by_field_name("name")
                    .map(|node| node.utf8_text(source).unwrap_or_default().to_string())
                    .unwrap_or_default();
                collect_from_node(
                    child,
                    source,
                    relative_path,
                    &format!("{prefix}{name}."),
                    root,
                    out,
                )?;
            }
            "decorated_definition" => {
                for index in 0..child.named_child_count() {
                    let Some(inner) = child.named_child(index) else {
                        continue;
                    };
                    if inner.kind() == "function_definition" {
                        out.push(build_symbol(inner, source, relative_path, prefix, root)?);
                    } else if inner.kind() == "class_definition" {
                        let name = inner
                            .child_by_field_name("name")
                            .map(|node| node.utf8_text(source).unwrap_or_default().to_string())
                            .unwrap_or_default();
                        collect_from_node(
                            inner,
                            source,
                            relative_path,
                            &format!("{prefix}{name}."),
                            root,
                            out,
                        )?;
                    }
                }
            }
            _ => {}
        }
    }
    Ok(())
}

fn build_symbol(
    node: Node,
    source: &[u8],
    relative_path: &str,
    prefix: &str,
    root: &Path,
) -> Result<Symbol, String> {
    let name = node
        .child_by_field_name("name")
        .map(|node| node.utf8_text(source).unwrap_or_default().to_string())
        .unwrap_or_default();
    let docstring = docstring(node, source);
    let (theory_refs, validation_refs) = docstring
        .as_deref()
        .map(parse_references)
        .unwrap_or_default();
    Ok(Symbol {
        relative_path: relative_path.to_string(),
        qualified_name: format!("{prefix}{name}"),
        start_line: node.start_position().row as u32 + 1,
        end_line: node.end_position().row as u32 + 1,
        theory: theory_refs
            .into_iter()
            .map(|reference| resolve_theory(root, reference))
            .collect(),
        validation: validation_refs
            .into_iter()
            .map(|reference| resolve_validation(root, reference))
            .collect(),
        docstring,
    })
}

fn docstring(node: Node, source: &[u8]) -> Option<String> {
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

fn read_reference(root: &Path, path: &str, kind: &str) -> Result<String, String> {
    let canonical = root
        .join(path)
        .canonicalize()
        .map_err(|_| format!("{kind} `{path}` not found"))?;
    if !canonical.starts_with(root) {
        return Err(format!("{kind} `{path}` escapes the plugin directory"));
    }
    let length = fs::metadata(&canonical)
        .map_err(|_| format!("{kind} `{path}` not found"))?
        .len();
    if length > REFERENCE_LIMIT {
        return Err(format!("{kind} `{path}` exceeds the 2 MiB limit"));
    }
    fs::read_to_string(&canonical).map_err(|_| format!("{kind} `{path}` is not readable as text"))
}

fn resolve_theory(root: &Path, reference: String) -> TheoryLink {
    let (path, anchor) = match reference.split_once('#') {
        Some((path, anchor)) if !anchor.is_empty() => (path.to_string(), Some(anchor.to_string())),
        Some((path, _)) => (path.to_string(), None),
        None => (reference.clone(), None),
    };
    let status = if !heron_domain::is_safe_relative(&path) {
        LinkStatus::Unlinked("theory path must be safe and relative".to_string())
    } else {
        match read_reference(root, &path, "theory file") {
            Err(reason) => LinkStatus::Unlinked(reason),
            Ok(markdown) => match &anchor {
                Some(anchor) => {
                    let slugs = heading_slugs(&markdown);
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
    TheoryLink {
        reference,
        path,
        anchor,
        status,
    }
}

fn resolve_validation(root: &Path, reference: String) -> ValidationLink {
    let (path, function) = match reference.split_once("::") {
        Some((path, function)) if !function.is_empty() => {
            (path.to_string(), Some(function.to_string()))
        }
        Some((path, _)) => (path.to_string(), None),
        None => (reference.clone(), None),
    };
    let status = if !heron_domain::is_safe_relative(&path) {
        LinkStatus::Unlinked("test path must be safe and relative".to_string())
    } else {
        match read_reference(root, &path, "test file") {
            Err(reason) => LinkStatus::Unlinked(reason),
            Ok(source) => match &function {
                Some(function) if !collect_function_names(&source).contains(function) => {
                    LinkStatus::Unlinked(format!("test `{function}` not found"))
                }
                _ => LinkStatus::Linked,
            },
        }
    };
    ValidationLink {
        reference,
        path,
        function,
        status,
    }
}

fn collect_function_names(source: &str) -> std::collections::HashSet<String> {
    let mut names = std::collections::HashSet::new();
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
    use super::*;

    #[test]
    fn indexes_links_when_anchor_and_test_exist() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fs::create_dir_all(root.join("tests")).unwrap();
        fs::write(root.join("theory.md"), "# Demo\n\n## Training Objective\n").unwrap();
        fs::write(
            root.join("tests/test_x.py"),
            "def test_present():\n    pass\n",
        )
        .unwrap();
        fs::write(
            root.join("mod.py"),
            "def train():\n    \"\"\"Doc.\n\n    Theory: theory.md#training-objective\n    Validation: tests/test_x.py::test_present\n    \"\"\"\n    return 1\n",
        )
        .unwrap();
        let symbols = index_plugin(root).unwrap();
        assert_eq!(symbols.len(), 1);
        assert_eq!(symbols[0].qualified_name, "train");
        assert_eq!(symbols[0].relative_path, "mod.py");
        assert!(matches!(symbols[0].theory[0].status, LinkStatus::Linked));
        assert!(matches!(
            symbols[0].validation[0].status,
            LinkStatus::Linked
        ));
    }

    #[test]
    fn reports_missing_anchor_and_test() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fs::create_dir_all(root.join("tests")).unwrap();
        fs::write(root.join("theory.md"), "# Only Heading\n").unwrap();
        fs::write(
            root.join("tests/test_x.py"),
            "def test_present():\n    pass\n",
        )
        .unwrap();
        fs::write(
            root.join("mod.py"),
            "def f():\n    \"\"\"Doc.\n\n    Theory: theory.md#missing\n    Validation: tests/test_x.py::test_absent\n    \"\"\"\n",
        )
        .unwrap();
        let symbols = index_plugin(root).unwrap();
        assert_eq!(symbols.len(), 1);
        assert!(matches!(
            symbols[0].theory[0].status,
            LinkStatus::Unlinked(_)
        ));
        assert!(matches!(
            symbols[0].validation[0].status,
            LinkStatus::Unlinked(_)
        ));
    }

    #[test]
    fn ignores_tests_directory() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fs::create_dir_all(root.join("tests")).unwrap();
        fs::write(root.join("mod.py"), "def f():\n    pass\n").unwrap();
        fs::write(root.join("tests/test_mod.py"), "def test_f():\n    pass\n").unwrap();
        let symbols = index_plugin(root).unwrap();
        assert!(symbols.iter().any(|symbol| symbol.qualified_name == "f"));
        assert!(symbols
            .iter()
            .all(|symbol| !symbol.relative_path.starts_with("tests/")));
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
    fn rejects_a_reference_over_the_size_limit() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fs::write(
            root.join("big.md"),
            vec![b'a'; (REFERENCE_LIMIT + 1) as usize],
        )
        .unwrap();
        fs::write(
            root.join("mod.py"),
            "def f():\n    \"\"\"Doc.\n\n    Theory: big.md\n    \"\"\"\n",
        )
        .unwrap();
        let symbols = index_plugin(root).unwrap();
        match &symbols[0].theory[0].status {
            LinkStatus::Unlinked(reason) => {
                assert!(reason.contains("2 MiB"), "unexpected reason: {reason}")
            }
            LinkStatus::Linked => panic!("an oversized reference must not be linked"),
        }
    }

    #[test]
    fn rejects_a_reference_that_escapes_through_a_link() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("theory.md"), "# Outside\n").unwrap();
        if let Err(error) =
            create_file_link(&outside.path().join("theory.md"), &root.join("linked.md"))
        {
            assert!(
                link_is_not_permitted(&error),
                "failed to create the test link: {error}"
            );
            println!(
                "skipping rejects_a_reference_that_escapes_through_a_link: \
                 this process cannot create symbolic links ({error})"
            );
            return;
        }
        fs::write(root.join("inside.md"), "# Inside\n").unwrap();
        fs::write(
            root.join("mod.py"),
            "def f():\n    \"\"\"Doc.\n\n    Theory: linked.md, inside.md\n    \"\"\"\n",
        )
        .unwrap();
        let symbols = index_plugin(root).unwrap();
        match &symbols[0].theory[0].status {
            LinkStatus::Unlinked(reason) => assert!(
                reason.contains("escapes the plugin directory"),
                "unexpected reason: {reason}"
            ),
            LinkStatus::Linked => {
                panic!("a reference that escapes through a link must not be linked")
            }
        }
        assert!(matches!(symbols[0].theory[1].status, LinkStatus::Linked));
    }
}
