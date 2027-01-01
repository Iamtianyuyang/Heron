use super::resolve::*;
use super::state::*;
use super::*;

pub(super) fn collect_symbols(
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

pub(super) fn node_name(node: Node<'_>, source: &[u8]) -> String {
    node.child_by_field_name("name")
        .map(|name| name.utf8_text(source).unwrap_or_default().to_string())
        .unwrap_or_default()
}

pub(super) fn build_symbol(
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

pub(super) fn docstring(node: Node<'_>, source: &[u8]) -> Option<String> {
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

pub(super) fn parse_references(docstring: &str) -> (Vec<String>, Vec<String>) {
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

pub(super) fn split_references(value: &str) -> Vec<String> {
    value
        .split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(str::to_string)
        .collect()
}

/// Docstring references use `/` separators only. `Path` on Windows treats a
/// backslash as a separator, so the explicit check keeps both platforms equal.
pub(super) fn is_safe_reference_path(path: &str) -> bool {
    !path.contains('\\') && heron_domain::is_safe_relative(path)
}

pub(super) fn is_pdf_reference(path: &str) -> bool {
    path.to_ascii_lowercase().ends_with(".pdf")
}
