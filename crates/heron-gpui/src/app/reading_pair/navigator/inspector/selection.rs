use super::*;
use crate::app::design::motion::Entrance;

type CommandPress = (&'static str, gpui::Bounds<Pixels>, gpui::Size<Pixels>);

#[derive(Default)]
pub(in crate::app::reading_pair::navigator) struct Cache {
    selected: RefCell<Option<(Selection, Option<Record>)>>,
    pub(super) entrance: RefCell<Entrance>,
    pub(super) links: RefCell<view::Links>,
    pub(super) scroll: UniformListScrollHandle,
    pub(super) notes_only: bool,
    pub(super) scope: Arc<()>,
    pub(super) rendered: RefCell<Option<Arc<actions::Event>>>,
    pub(super) pinned: RefCell<Option<Arc<actions::Event>>>,
    pub(super) pressed: std::cell::Cell<Option<CommandPress>>,
}

#[derive(PartialEq)]
pub(super) struct Selection {
    generation: u64,
    revision: u64,
    code: Option<String>,
    link: Option<String>,
    region: Option<String>,
}

#[derive(Clone, Copy)]
enum Record {
    Code {
        index: usize,
        count: usize,
    },
    Paper {
        index: usize,
        link: Option<usize>,
        count: usize,
    },
}

impl Selection {
    fn resolve(&self, file: &LinksFile) -> Option<Record> {
        if let Some(id) = &self.code {
            let index = file.code_blocks.iter().position(|block| &block.id == id)?;
            let anchor = &file.code_blocks[index].code;
            let regions: HashSet<_> = file
                .regions
                .iter()
                .filter(|region| !region.muted)
                .map(|region| region.id.as_str())
                .collect();
            let count = file
                .links
                .iter()
                .filter(|link| {
                    !link.muted
                        && link
                            .region_id
                            .as_deref()
                            .is_some_and(|id| regions.contains(id))
                        && HeronApp::same_code_endpoint(&link.code, anchor)
                })
                .count();
            return Some(Record::Code { index, count });
        }
        let id = self.region.as_ref()?;
        let index = file
            .regions
            .iter()
            .position(|region| !region.muted && &region.id == id)?;
        let mut count = 0;
        let mut link = None;
        for (slot, candidate) in file.links.iter().enumerate() {
            if !candidate.muted && candidate.region_id.as_ref() == Some(id) {
                count += 1;
                if self.link.as_ref() == Some(&candidate.id) {
                    link = Some(slot);
                }
            }
        }
        if self.link.is_some() && link.is_none() {
            return None;
        }
        Some(Record::Paper { index, link, count })
    }
}

impl Cache {
    fn lookup(&self, file: &LinksFile, selection: Selection) -> Option<Record> {
        let mut cache = self.selected.borrow_mut();
        if let Some((key, value)) = cache.as_ref() {
            if key == &selection {
                return *value;
            }
        }
        let value = selection.resolve(file);
        *cache = Some((selection, value));
        value
    }
}

pub(super) struct Details<'item> {
    pub(super) id: &'item str,
    pub(super) region: Option<&'item Region>,
    pub(super) link: Option<&'item Link>,
    pub(super) code: Option<&'item CodeAnchor>,
    pub(super) count: usize,
    pub(super) note: &'item str,
}

impl HeronApp {
    pub(super) fn inspector_selection(&self) -> Option<Selection> {
        let session = self.session.as_ref()?;
        Some(Selection {
            generation: session.generation(),
            revision: session.state().registry_revision,
            code: self.selected_code_id().map(str::to_owned),
            link: self.selected_link.clone(),
            region: self.selected_region.clone(),
        })
    }

    pub(super) fn inspector_route(&self) -> Option<&Route> {
        if self.selected_code_id().is_some() || self.selected_link.is_none() {
            return None;
        }
        Some(
            &self
                .reading_pair
                .as_ref()?
                .navigator
                .current
                .as_ref()?
                .route,
        )
    }

    pub(super) fn inspector_details(&self) -> Option<Details<'_>> {
        let pair = self.reading_pair.as_ref()?;
        let file = &self.session.as_ref()?.registry().file;
        let selection = self.inspector_selection()?;
        match pair.navigator.inspector.lookup(file, selection)? {
            Record::Code { index, count } => {
                let block = file.code_blocks.get(index)?;
                if Some(block.id.as_str()) != self.selected_code_id()
                    || block.code.path != pair.path
                {
                    return None;
                }
                Some(Details {
                    id: &block.id,
                    region: None,
                    link: None,
                    code: Some(&block.code),
                    count,
                    note: "",
                })
            }
            Record::Paper { index, link, count } => {
                let region = file.regions.get(index)?;
                let paper = self.document.as_ref()?;
                let link = link.and_then(|index| file.links.get(index));
                if region.muted
                    || Some(&region.id) != self.selected_region.as_ref()
                    || region.theory.path != paper.path
                    || link.map(|link| &link.id) != self.selected_link.as_ref()
                    || link.is_some_and(|link| {
                        link.muted
                            || link.region_id.as_ref() != Some(&region.id)
                            || link.theory.path != paper.path
                            || link.code.path != pair.path
                    })
                {
                    return None;
                }
                Some(Details {
                    id: link.map_or(region.id.as_str(), |link| link.id.as_str()),
                    region: Some(region),
                    link,
                    code: link.map(|link| &link.code),
                    count,
                    note: link.map_or(region.summary.as_str(), |link| link.note.as_str()),
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::legacy_contract_file;
    use heron_domain::links::CodeBlock;

    #[test]
    fn independent_code_takes_priority_and_a_missing_id_never_revives_the_old_link() {
        let mut file = legacy_contract_file();
        let old = file.links[0].clone();
        let slot = file.code_blocks.len();
        let mut code = old.code.clone();
        code.path = "src/other.py".to_owned();
        file.code_blocks.push(CodeBlock {
            id: "code_other".to_owned(),
            color: 0,
            code,
        });
        let mut key = Selection {
            generation: 1,
            revision: 1,
            code: Some("code_other".into()),
            link: Some(old.id),
            region: old.region_id,
        };
        assert!(matches!(
            key.resolve(&file),
            Some(Record::Code { index, count: 0 }) if index == slot
        ));
        key.code = Some("gone".into());
        assert!(key.resolve(&file).is_none());
        key.code = None;
        assert!(matches!(
            key.resolve(&file),
            Some(Record::Paper { link: Some(0), .. })
        ));
    }
}
