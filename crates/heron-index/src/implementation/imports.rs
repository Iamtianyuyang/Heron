//! Extract narrow, explicit import references. The caller can resolve them
//! against its own allowlisted project file list. This module has no I/O.
use super::{is_binding, raw, walk, BTreeMap, BTreeSet, Node};

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Reference {
    pub module: String,
    pub member: String,
    pub local: String,
}

#[derive(Default)]
pub(super) struct Imports {
    bindings: BTreeMap<String, (String, Option<String>)>,
    headers: BTreeSet<String>,
    blocked: BTreeSet<String>,
}

fn identifier(value: &str) -> bool {
    value.len() <= 128
        && value
            .as_bytes()
            .first()
            .is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_')
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn inside_import(mut node: Node<'_>) -> bool {
    while let Some(p) = node.parent() {
        match p.kind() {
            "import_from_statement" | "import_statement" => {
                return p.parent().is_some_and(|n| n.kind() == "module")
            }
            "aliased_import" | "dotted_name" | "relative_import" => node = p,
            _ => break,
        }
    }
    false
}

impl Imports {
    pub(super) fn collect(
        root: Node<'_>,
        source: &str,
        python: bool,
        budget: &mut usize,
    ) -> Result<Self, String> {
        let mut found = Self::default();
        let mut wildcard = false;
        walk(root, (0, usize::MAX), budget, |node, enter| {
            if !enter {
                return Ok(());
            }
            if node.kind() == "identifier" {
                let name = raw(node, source);
                let declaration = node.parent().is_some_and(|p| {
                    matches!(p.kind(), "class_definition" | "function_definition")
                        && p.child_by_field_name("name") == Some(node)
                });
                if identifier(name) && (declaration || is_binding(node) && !inside_import(node)) {
                    found.blocked.insert(name.to_owned());
                }
            }
            if !python && node.kind() == "preproc_include" && node.parent() == Some(root) {
                if let Some(include) = node.child_by_field_name("path") {
                    let text = raw(include, source);
                    if text.starts_with('"')
                        && text.ends_with('"')
                        && text.len() > 2
                        && text.len() <= 256
                    {
                        found.headers.insert(text[1..text.len() - 1].into());
                    }
                }
            }
            if !python || node.parent() != Some(root) {
                return Ok(());
            }
            let base = match node.kind() {
                "import_statement" => None,
                "import_from_statement" => node
                    .child_by_field_name("module_name")
                    .map(|n| raw(n, source)),
                _ => return Ok(()),
            };
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                if child.kind() == "wildcard_import" {
                    wildcard = true;
                }
            }
            let mut cursor = node.walk();
            for part in node.children_by_field_name("name", &mut cursor) {
                let name = part.child_by_field_name("name").unwrap_or(part);
                let original = raw(name, source);
                let local = part
                    .child_by_field_name("alias")
                    .map(|n| raw(n, source))
                    .unwrap_or(original);
                let module = base.unwrap_or(original);
                let bare = module.trim_start_matches('.');
                if !identifier(local)
                    || module.len() > 256
                    || !bare.split('.').all(identifier)
                    || base.is_some() && !identifier(original)
                {
                    continue;
                }
                if found
                    .bindings
                    .insert(local.into(), (module.into(), base.map(|_| original.into())))
                    .is_some()
                {
                    found.blocked.insert(local.to_owned());
                }
            }
            Ok(())
        })?;
        if wildcard {
            found.bindings.clear();
        }
        Ok(found)
    }

    pub(super) fn called(&self, node: Node<'_>, source: &str) -> Vec<Reference> {
        let Some(callee) = node.child_by_field_name("function") else {
            return vec![];
        };
        let (key, property) = match callee.kind() {
            "identifier" => (raw(callee, source), None),
            "attribute" => {
                let (Some(value), Some(property)) = (
                    callee.child_by_field_name("object"),
                    callee.child_by_field_name("attribute"),
                ) else {
                    return vec![];
                };
                if value.kind() != "identifier" {
                    return vec![];
                }
                (raw(value, source), Some(raw(property, source)))
            }
            _ => return vec![],
        };
        if !identifier(key) || self.blocked.contains(key) {
            return vec![];
        }
        if let Some((module, member)) = self.bindings.get(key) {
            let Some(name) = property.xor(member.as_deref()) else {
                return vec![];
            };
            if identifier(name) {
                return vec![Reference {
                    module: module.clone(),
                    member: name.into(),
                    local: raw(callee, source).into(),
                }];
            }
        } else if property.is_none() && self.headers.len() <= 8 {
            return self
                .headers
                .iter()
                .map(|header| Reference {
                    module: header.clone(),
                    member: key.into(),
                    local: key.into(),
                })
                .collect();
        }
        vec![]
    }
}
