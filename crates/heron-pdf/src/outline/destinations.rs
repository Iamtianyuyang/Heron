use std::collections::{HashMap, HashSet};

use hayro::hayro_syntax::object::{Array, Dict, MaybeRef, Name, Object, ObjectIdentifier};
use hayro::hayro_syntax::Pdf;

use super::{PdfOutline, MAX_DEPTH, MAX_NODES};

const MAX_NAME_BYTES: usize = 512;
const MAX_PAIRS: usize = 16_384;

pub(super) enum Target {
    Named(Vec<u8>),
    Direct(Page),
}

#[derive(Clone, Copy)]
pub(super) enum Page {
    Index(usize),
    Reference(ObjectIdentifier),
    Missing,
}

impl Target {
    pub(super) fn local(item: &Dict<'_>, truncated: &mut bool) -> Option<Self> {
        let destination = if item.contains_key(b"A") {
            let action = item.get::<Dict<'_>>(b"A")?;
            if action.get::<Name<'_>>(b"S")?.as_ref() != b"GoTo" || !action.contains_key(b"D") {
                return None;
            }
            action.get::<Object<'_>>(b"D")
        } else if item.contains_key(b"Dest") {
            item.get::<Object<'_>>(b"Dest")
        } else {
            return None;
        };
        let key = match &destination {
            Some(Object::String(key)) => key.as_bytes(),
            Some(Object::Name(key)) => key.as_ref(),
            _ => return Some(Self::Direct(page(destination))),
        };
        if key.is_empty() {
            return None;
        }
        if key.len() > MAX_NAME_BYTES {
            *truncated = true;
            return Some(Self::Direct(Page::Missing));
        }
        Some(Self::Named(key.to_vec()))
    }
}

fn page(destination: Option<Object<'_>>) -> Page {
    let array = match destination {
        Some(Object::Array(array)) => Some(array),
        Some(Object::Dict(dict)) => dict.get::<Array<'_>>(b"D"),
        _ => None,
    };
    match array.and_then(|array| array.raw_iter().next()) {
        Some(MaybeRef::Ref(reference)) => Page::Reference(reference.into()),
        Some(MaybeRef::NotRef(Object::Number(number))) => {
            let value = number.as_f64();
            if value >= 0.0 && value.fract() == 0.0 {
                return Page::Index(value as usize);
            }
            Page::Missing
        }
        _ => Page::Missing,
    }
}

pub(super) fn resolve<'pdf>(
    pdf: &'pdf Pdf,
    catalog: &Dict<'pdf>,
    targets: &[Target],
    outline: &mut PdfOutline,
) {
    let mut names = HashMap::new();
    for target in targets {
        if let Target::Named(key) = target {
            names.insert(key.as_slice(), None);
        }
    }
    if !names.is_empty() {
        if let Some(tree) = catalog
            .get::<Dict<'_>>(b"Names")
            .and_then(|dict| dict.get::<Dict<'_>>(b"Dests"))
        {
            if read_names(pdf, tree, &mut names) {
                outline.truncated = true;
                for slot in names.values_mut() {
                    *slot = Some(Page::Missing);
                }
            }
        }
        if let Some(legacy) = catalog.get::<Dict<'_>>(b"Dests") {
            for (key, target) in &mut names {
                target.get_or_insert_with(|| page(legacy.get(*key)));
            }
        }
    }
    let mut references: HashMap<ObjectIdentifier, PageMatch> = HashMap::new();
    for (row, target) in targets.iter().enumerate() {
        let destination = match target {
            Target::Named(key) => names[key.as_slice()].unwrap_or(Page::Missing),
            Target::Direct(page) => *page,
        };
        match destination {
            Page::Index(index) if index < pdf.pages().len() => {
                outline.entries[row].page_index = Some(index);
            }
            Page::Reference(id) => references.entry(id).or_default().rows.push(row),
            _ => {}
        }
    }
    if !references.is_empty() {
        for (index, page) in pdf.pages().iter().enumerate() {
            if let Some(found) = page.raw().obj_id().and_then(|id| references.get_mut(&id)) {
                found.record(index);
            }
        }
        for found in references.into_values() {
            if let Some(index) = found.unique {
                for row in found.rows {
                    outline.entries[row].page_index = Some(index);
                }
            }
        }
    }
}

#[derive(Default)]
struct PageMatch {
    rows: Vec<usize>,
    seen: bool,
    unique: Option<usize>,
}

impl PageMatch {
    fn record(&mut self, index: usize) {
        self.unique = (!self.seen).then_some(index);
        self.seen = true;
    }
}

#[cfg(test)]
#[test]
fn third_occurrence_cannot_restore_an_ambiguous_page() {
    let mut found = PageMatch::default();
    found.record(0);
    assert_eq!(found.unique, Some(0));
    found.record(2);
    found.record(4);
    assert_eq!(found.unique, None);
}

fn read_names<'pdf>(
    pdf: &'pdf Pdf,
    tree: Dict<'pdf>,
    names: &mut HashMap<&[u8], Option<Page>>,
) -> bool {
    let mut pending = vec![(tree, 0)];
    let mut seen = HashSet::new();
    let mut remaining_nodes = MAX_NODES - 1;
    let mut remaining_pairs = MAX_PAIRS;
    let mut truncated = false;
    let resolve = |object| match object {
        MaybeRef::NotRef(value) => Some(value),
        MaybeRef::Ref(reference) => pdf.xref().get::<Object<'_>>(reference.into()),
    };
    while let Some((node, level)) = pending.pop() {
        if !seen.insert(node.data().as_ptr()) {
            truncated = true;
            continue;
        }
        if let Some(kids) = node.get::<Array<'_>>(b"Kids") {
            for child in kids.raw_iter() {
                if level + 1 >= MAX_DEPTH || remaining_nodes == 0 {
                    truncated = true;
                    break;
                }
                remaining_nodes -= 1;
                if let Some(Object::Dict(child)) = resolve(child) {
                    pending.push((child, level + 1));
                }
            }
        }
        if let Some(pairs) = node.get::<Array<'_>>(b"Names") {
            let mut pairs = pairs.raw_iter();
            while let Some(key) = pairs.next() {
                if remaining_pairs == 0 {
                    return true;
                }
                remaining_pairs -= 1;
                let Some(value) = pairs.next() else {
                    return true;
                };
                let Some(Object::String(key)) = resolve(key) else {
                    continue;
                };
                if key.len() > MAX_NAME_BYTES {
                    continue;
                }
                if let Some(target) = names.get_mut(key.as_bytes()) {
                    *target = Some(if target.is_some() {
                        Page::Missing
                    } else {
                        page(resolve(value))
                    });
                }
            }
        }
    }
    truncated
}
