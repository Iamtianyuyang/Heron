//! Static review of one selected range. No source is executed or opened by this module.
use std::collections::{BTreeMap, BTreeSet, VecDeque};

use tree_sitter::{Node, Parser};

mod imports;
pub use imports::Reference;

const MAX_BYTES: usize = 1 << 20;
const MAX_VISITS: usize = 750_000;
const MAX_DEPTH: usize = 256;
const MAX_HELPERS: usize = 32;
const MAX_SIGNATURE: usize = 12 << 20;

#[derive(Debug)]
pub struct Part {
    pub name: String,
    pub start: u32,
    pub end: u32,
    pub level: u32,
    /// Caller hashes this structural representation before returning it to the UI.
    pub syntax: Vec<u8>,
    pub references: BTreeSet<Reference>,
}

fn language(extension: &str) -> Result<tree_sitter::Language, String> {
    Ok(match extension {
        "py" | "pyi" => tree_sitter_python::LANGUAGE.into(),
        "c" | "h" => tree_sitter_c::LANGUAGE.into(),
        "cc" | "cpp" | "cxx" | "hpp" | "cu" | "cuh" => tree_sitter_cpp::LANGUAGE.into(),
        _ => return Err("不支持此文件的语法复核".into()),
    })
}

fn raw<'a>(node: Node<'_>, source: &'a str) -> &'a str {
    &source[node.byte_range()]
}

/// Visit both punctuation and named nodes. Limit the total cost across all
/// selected spans, even if their definitions overlap.
fn walk<'tree>(
    node: Node<'tree>,
    lines: (usize, usize),
    budget: &mut usize,
    mut visit: impl FnMut(Node<'tree>, bool) -> Result<(), String>,
) -> Result<(), String> {
    let mut cursor = node.walk();
    let mut depth = 0;
    let visible = |n: Node<'_>| {
        n.start_position().row <= lines.1
            && n.end_position().row >= lines.0
            && !matches!(n.kind(), "comment" | "line_comment" | "block_comment")
    };
    loop {
        if *budget == 0 || depth > MAX_DEPTH {
            return Err("源码结构过于复杂，请缩小复核范围".into());
        }
        *budget -= 1;
        let current = cursor.node();
        if visible(current) {
            visit(current, true)?;
            if cursor.goto_first_child() {
                depth += 1;
                continue;
            }
            visit(current, false)?;
        }
        loop {
            if cursor.goto_next_sibling() {
                break;
            }
            if !cursor.goto_parent() {
                return Ok(());
            }
            depth -= 1;
            visit(cursor.node(), false)?;
        }
    }
}

fn class_name<'a>(mut node: Node<'_>, source: &'a str) -> Option<&'a str> {
    while let Some(parent) = node.parent() {
        if parent.kind() == "class_definition" {
            let name = raw(parent.child_by_field_name("name")?, source);
            return (name.len() <= 256).then_some(name);
        }
        node = parent;
    }
    None
}

fn function_name(node: Node<'_>, source: &str, python: bool) -> Option<String> {
    if !python {
        if node.parent()?.kind() != "translation_unit" {
            return None;
        }
        return crate::c_family::function_name(node, source.as_bytes());
    }
    let name = raw(node.child_by_field_name("name")?, source);
    let mut scope = node.parent()?;
    if scope.kind() == "decorated_definition" {
        scope = scope.parent()?;
    }
    match scope.kind() {
        "module" => Some(name.to_owned()),
        "block" if scope.parent()?.kind() == "class_definition" => {
            Some(format!("{}.{}", class_name(node, source)?, name))
        }
        _ => None,
    }
}

fn local_call(node: Node<'_>, source: &str) -> Option<String> {
    let callee = node.child_by_field_name("function")?;
    match callee.kind() {
        "identifier" => Some(raw(callee, source).to_owned()),
        "attribute"
            if matches!(
                raw(callee.child_by_field_name("object")?, source),
                "self" | "cls"
            ) =>
        {
            let method = raw(callee.child_by_field_name("attribute")?, source);
            Some(format!("{}.{}", class_name(callee, source)?, method))
        }
        _ => None,
    }
}

fn is_binding(node: Node<'_>) -> bool {
    let Some(parent) = node.parent() else {
        return false;
    };
    match parent.kind() {
        "parameters"
        | "parameter_declaration"
        | "lambda_parameters"
        | "list_splat_pattern"
        | "dictionary_splat_pattern" => true,
        "typed_parameter" => parent.named_child(0) == Some(node),
        "default_parameter" | "typed_default_parameter" => {
            parent.child_by_field_name("name") == Some(node)
        }
        "for_statement" | "assignment" | "augmented_assignment" | "for_in_clause" => {
            parent.child_by_field_name("left") == Some(node)
        }
        "declaration" | "init_declarator" => parent.child_by_field_name("declarator") == Some(node),
        "dotted_name" | "aliased_import" | "import_statement" | "import_from_statement" => true,
        _ => false,
    }
}

fn definitions<'a>(
    root: Node<'a>,
    source: &str,
    python: bool,
    budget: &mut usize,
) -> Result<BTreeMap<String, Node<'a>>, String> {
    let mut found = BTreeMap::new();
    let mut uncertain = BTreeSet::new();
    walk(root, (0, usize::MAX), budget, |node, enter| {
        if !enter {
            return Ok(());
        }
        if node.kind() == "identifier" && is_binding(node) {
            uncertain.insert(raw(node, source).to_owned());
        }
        if node.kind() == "function_definition" {
            let Some(name) = function_name(node, source, python) else {
                if let Some(name) = node.child_by_field_name("name") {
                    uncertain.insert(raw(name, source).to_owned());
                }
                return Ok(());
            };
            let span = node
                .parent()
                .filter(|n| n.kind() == "decorated_definition")
                .unwrap_or(node);
            if name.len() > 512 || found.insert(name.clone(), span).is_some() {
                uncertain.insert(name);
            }
        }
        Ok(())
    })?;
    found.retain(|name, _| !uncertain.contains(name));
    Ok(found)
}

pub fn inspect(
    extension: &str,
    source: &str,
    start: u32,
    end: u32,
    max_depth: u32,
) -> Result<Vec<Part>, String> {
    inspect_named(extension, source, start, end, max_depth, None)
}

pub fn inspect_named(
    extension: &str,
    source: &str,
    start: u32,
    end: u32,
    max_depth: u32,
    member: Option<&str>,
) -> Result<Vec<Part>, String> {
    if source.len() > MAX_BYTES
        || start == 0
        || end < start
        || max_depth > 3
        || end as usize > source.lines().count()
    {
        return Err("复核范围超出限制，请检查文件大小和行号".into());
    }
    let mut parser = Parser::new();
    parser
        .set_language(&language(extension)?)
        .map_err(|_| "无法载入源码语法")?;
    let tree = parser
        .parse(source.as_bytes(), None)
        .ok_or("未能读取源码结构")?;
    let root = tree.root_node();
    if root.has_error() {
        return Err("源码含有未识别的语法，无法确认结构".into());
    }
    let mut budget = MAX_VISITS;
    let functions = definitions(root, source, matches!(extension, "py" | "pyi"), &mut budget)?;
    let imports = if max_depth > 0 {
        imports::Imports::collect(root, source, matches!(extension, "py" | "pyi"), &mut budget)?
    } else {
        imports::Imports::default()
    };
    let (node, start, end) = if let Some(name) = member {
        let Some(&target) = functions.get(name) else {
            return Ok(vec![]);
        };
        (
            target,
            target.start_position().row as u32 + 1,
            target.end_position().row as u32 + 1,
        )
    } else {
        (root, start, end)
    };
    let mut queue = VecDeque::from([(String::new(), node, start, end, 0)]);
    let mut queued = BTreeSet::new();
    let mut parts = Vec::new();
    let mut remaining = MAX_SIGNATURE;
    while let Some((name, node, from, to, level)) = queue.pop_front() {
        let mut part = Part {
            name,
            start: from,
            end: to,
            level,
            syntax: Vec::new(),
            references: BTreeSet::new(),
        };
        let mut has_leaf = false;
        walk(
            node,
            ((from - 1) as usize, (to - 1) as usize),
            &mut budget,
            |n, enter| {
                if !enter {
                    part.syntax.push(0);
                    return Ok(());
                }
                let leaf = n.child_count() == 0;
                let size = if leaf {
                    n.end_byte() - n.start_byte()
                } else {
                    0
                };
                remaining = remaining
                    .checked_sub(size + n.kind().len() + 8)
                    .ok_or("复核内容过大")?;
                part.syntax.extend_from_slice(n.kind().as_bytes());
                part.syntax.push(0);
                part.syntax.push(u8::from(leaf));
                if leaf {
                    has_leaf |= size > 0;
                    part.syntax.extend_from_slice(&(size as u32).to_le_bytes());
                    part.syntax.extend_from_slice(raw(n, source).as_bytes());
                }
                if level < max_depth && matches!(n.kind(), "call" | "call_expression") {
                    part.references.extend(imports.called(n, source));
                    if part.references.len() > 128 {
                        return Err("外部调用过多，请缩小范围".into());
                    }
                    if let Some(key) = local_call(n, source) {
                        if let Some(&target) = functions.get(&key) {
                            let first = target.start_position().row as u32 + 1;
                            let last = target.end_position().row as u32 + 1;
                            if !(start <= first && last <= end) && queued.insert(key.clone()) {
                                if queued.len() > MAX_HELPERS {
                                    return Err("调用数量过多，请缩小范围".into());
                                }
                                queue.push_back((key, target, first, last, level + 1));
                            }
                        }
                    }
                }
                Ok(())
            },
        )?;
        if !has_leaf {
            return Err("范围中没有可复核的语句".into());
        }
        parts.push(part);
    }
    Ok(parts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn static_imports_require_a_unique_binding_and_literal_include() {
        let root = "from .ops import step as update\nimport kernels as k\nvalue=update(k.scale(x))";
        let parts = inspect("py", root, 3, 3, 1).unwrap();
        let refs = &parts[0].references;
        assert_eq!(refs.len(), 2);
        assert!(refs
            .iter()
            .any(|r| r.module == ".ops" && r.member == "step" && r.local == "update"));
        assert!(refs
            .iter()
            .any(|r| r.module == "kernels" && r.member == "scale"));
        assert!(inspect("py", root, 3, 3, 0).unwrap()[0]
            .references
            .is_empty());
        for shadow in [
            "update=other",
            "def f(update): pass",
            "from other import update",
            "from other import *",
        ] {
            let changed = format!("{root}\n{shadow}");
            assert!(!inspect("py", &changed, 3, 3, 1).unwrap()[0]
                .references
                .iter()
                .any(|r| r.local == "update"));
        }
        let c = "#include \"math.h\"\nint f(){return step(2);}";
        assert_eq!(
            inspect("c", c, 2, 2, 1).unwrap()[0]
                .references
                .iter()
                .next()
                .unwrap()
                .module,
            "math.h"
        );
        let py = "# file\ndef step(x):\n    return x+1";
        let result = inspect_named("py", py, 1, 1, 0, Some("step")).unwrap();
        assert_eq!((result[0].start, result[0].end), (2, 3));
        assert!(inspect_named("py", py, 1, 1, 0, Some("no"))
            .unwrap()
            .is_empty());
    }

    #[test]
    fn ignores_movement_and_layout_but_keeps_body_structure_and_literals() {
        let read = |source: &str, start: u32| {
            inspect("py", source, start, start + 2, 1)
                .unwrap()
                .remove(0)
                .syntax
        };
        let original = read("def f(n):\n  if n: x = 'a b'\n  return x", 1);
        assert_eq!(
            original,
            read(
                "# header\ndef f( n ):\n    if n: x='a b'\n    return  x # note",
                2
            )
        );
        assert_ne!(original, read("def f(n):\n  if n: x = 'ab'\n  return x", 1));
        assert_ne!(
            original,
            read("def f(n):\n  if n: x = 'a b'\n  else: return x", 1)
        );
    }

    #[test]
    fn visits_unique_helpers_within_the_requested_depth_and_stops_cycles() {
        let src = "def f(): return g() + g()\ndef g(): return h()\ndef h(): return f()";
        let direct = inspect("py", src, 1, 1, 1).unwrap();
        assert_eq!(
            direct.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(),
            ["", "g"]
        );
        let deep = inspect("py", src, 1, 1, 3).unwrap();
        assert_eq!(
            deep.iter().map(|s| (&*s.name, s.level)).collect::<Vec<_>>(),
            [("", 0), ("g", 1), ("h", 2)]
        );
        assert_eq!((deep[1].start, deep[1].end), (2, 2));
        let changed = inspect("py", &src.replace("return h()", "return 0"), 1, 1, 1).unwrap();
        assert_eq!(changed[0].syntax, direct[0].syntax);
        assert_ne!(changed[1].syntax, direct[1].syntax);
    }

    #[test]
    fn limits_self_resolution_to_its_class_and_includes_decorators() {
        let src = "class X:\n  def f(self): return self.g() + ext.g()\n  @wrapper\n  def g(self): return 2\nclass Y:\n  def g(self): return 3";
        let parts = inspect("py", src, 2, 2, 1).unwrap();
        assert_eq!(parts.len(), 2);
        assert_eq!(
            (&*parts[1].name, parts[1].start, parts[1].end),
            ("X.g", 3, 4)
        );
    }

    #[test]
    fn skips_ambiguous_external_shadowed_and_commented_calls() {
        let src = "def go(foo):\n  # skip()\n  return foo() + a() + lib.g() + 'g()'\ndef skip(): pass\ndef foo(): pass\ndef a(): pass\ndef a(): pass\ndef g(): pass";
        assert_eq!(inspect("py", src, 1, 3, 2).unwrap().len(), 1);
    }

    #[test]
    fn supports_direct_free_functions_in_c_and_cpp() {
        for lang in ["c", "cpp", "cu"] {
            let parts = inspect(lang, "int g(){return 1;}\nint f(){return g();}", 2, 2, 1).unwrap();
            assert_eq!(parts.len(), 2);
            assert_eq!(parts[1].name, "g");
        }
    }

    #[test]
    fn checks_range_language_syntax_and_budgets() {
        for (lang, src, from, to, depth) in [
            ("js", "foo()", 1, 1, 1),
            ("py", "def broken(", 1, 1, 1),
            ("py", "x=1", 0, 1, 1),
            ("py", "x=1", 1, 2, 1),
            ("py", "x=1", 1, 1, 4),
            ("py", "# no body", 1, 1, 0),
        ] {
            assert!(
                inspect(lang, src, from, to, depth).is_err(),
                "{src} {from} {to} {depth}"
            );
        }
        assert!(inspect("py", &" ".repeat(MAX_BYTES + 1), 1, 1, 1).is_err());
    }
}
