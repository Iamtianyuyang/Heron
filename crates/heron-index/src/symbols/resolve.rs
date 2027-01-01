use super::collect::*;
use super::state::*;
use super::*;

pub(super) fn resolve_theory(
    state: &mut IndexState<'_>,
    reference: String,
) -> Result<TheoryLink, String> {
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

pub(super) fn resolve_validation(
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

pub(super) fn collect_function_names(source: &str) -> HashSet<String> {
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
