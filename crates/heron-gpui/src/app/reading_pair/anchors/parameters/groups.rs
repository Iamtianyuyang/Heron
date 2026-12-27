use super::*;
use heron_domain::links::LinksFile;

/// The visible number is local to an outer region. Only a representative
/// link index may identify a pair across frames (including aliases).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app::reading_pair::anchors) struct Label {
    pub key: usize,
    pub number: usize,
    pub tone: u8,
    pub root: Option<usize>,
}

// Superscripts, fractions and radicals on the same baseline often start
// at different heights. Complete a band from left to right before moving down.
pub(in crate::app) fn sort_band(children: &mut [(&PageArea, usize)]) {
    children.sort_unstable_by_key(|(area, index)| (area.top, area.left, *index));
    let mut rest = children;
    while let Some(&(first, _)) = rest.first() {
        let middle = first.top.midpoint(first.bottom);
        let length = rest.partition_point(|(area, _)| area.top <= middle);
        let (row, tail) = rest.split_at_mut(length);
        row.sort_unstable_by_key(|(area, index)| (area.left, area.top, *index));
        rest = tail;
    }
}

#[derive(Default)]
pub(super) struct Groups {
    pub labels: HashMap<usize, Label>,
    pub regions: HashMap<String, Vec<usize>>,
    // (first line, longest end so far, link) for queries on a clipped range.
    spans: Vec<(usize, usize, usize)>,
}

impl Groups {
    pub fn visible(&self, first: usize, last: usize) -> impl Iterator<Item = usize> + '_ {
        let start = self.spans.partition_point(|&(_, end, _)| end < first);
        self.spans[start..]
            .iter()
            .take_while(move |&&(line, _, _)| line <= last)
            .map(|&(_, _, index)| index)
    }

    pub fn build(
        file: &LinksFile,
        regions: &HashMap<&str, usize>,
        candidates: impl Iterator<Item = usize>,
        pairs: &ParameterPairs,
        path: &str,
    ) -> Self {
        let mut result = Self::default();
        let mut groups: BTreeMap<_, Vec<_>> = BTreeMap::new();
        let mut inline = Vec::new();
        for index in candidates {
            let link = &file.links[index];
            let Some(&region) = link.region_id.as_deref().and_then(|id| regions.get(id)) else {
                continue;
            };
            let mut root = region;
            // Follow explicit relationships only. A partial overlap is
            // never proof that a paper rectangle belongs inside another.
            while let Some(parent) = file.regions[root]
                .parent_id
                .as_deref()
                .and_then(|id| regions.get(id))
            {
                let Some(outer) = &file.regions[*parent].theory.area else {
                    break;
                };
                let Some(inner) = &file.regions[root].theory.area else {
                    break;
                };
                if !outer.strictly_contains(inner) {
                    break;
                }
                root = *parent;
            }
            if root != region {
                let outer = file.regions[root].theory.area.as_ref().unwrap();
                let area = file.regions[region].theory.area.as_ref().unwrap();
                groups
                    .entry((outer.page, outer.top, outer.left, root))
                    .or_default()
                    .push((area, index));
            } else if let Some(mark) = pairs.get(index) {
                inline.push((mark.number, index));
            }
        }
        // Preserve creation order for ungrouped parameter references.
        inline.sort_unstable();
        let mut names = HashMap::new();
        for (ordinal, index) in inline {
            let next = names.len() + 1;
            let label = *names.entry(ordinal).or_insert(Label {
                key: index,
                number: next,
                tone: (next - 1) as u8,
                root: None,
            });
            result.add(file, index, label);
        }
        let mut last_page = None;
        let mut offset = 0;
        for ((page, _, _, root), mut children) in groups {
            if last_page != Some(page) {
                last_page = Some(page);
                offset = 0;
            }
            sort_band(&mut children);
            let mut unique = HashMap::new();
            for (_, index) in children {
                let code = &file.links[index].code;
                let next = unique.len() + 1;
                // Preserve inline aliases. Two ordinary child steps may refer
                // to the same block while still being independently editable.
                let distinct = pairs.get(index).is_none().then_some(index);
                let label = *unique
                    .entry((blocks::CodeKey::from(code), distinct))
                    .or_insert(Label {
                        key: index,
                        number: next,
                        tone: (offset + next - 1) as u8,
                        root: Some(root),
                    });
                result.add(file, index, label);
            }
            offset += 1;
        }
        result
            .spans
            .retain(|(_, _, index)| file.links[*index].code.path == path);
        result.spans.sort_unstable();
        let mut longest = 0;
        for (_, end, _) in &mut result.spans {
            longest = longest.max(*end);
            *end = longest;
        }
        result
    }

    fn add(&mut self, file: &LinksFile, index: usize, label: Label) {
        let link = &file.links[index];
        self.labels.insert(index, label);
        if let Some(region) = &link.region_id {
            self.regions.entry(region.clone()).or_default().push(index);
        }
        self.spans.push((
            link.code.start.saturating_sub(1) as usize,
            link.code.end.saturating_sub(1) as usize,
            index,
        ));
    }
}
