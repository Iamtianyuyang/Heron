use std::collections::BTreeMap;

use heron_editor::{ParameterMark, ParameterPairs};

use super::*;

mod badges;
#[cfg(test)]
mod ddpm;
mod groups;
pub(in crate::app) use groups::sort_band;
pub(super) use groups::Label;
mod interaction;
pub(super) mod layout;
#[cfg(test)]
mod tests;
mod tracks;

pub(super) use badges::{Badges, LayoutCache};
pub(super) use interaction::{Reveal, RevealedFrame};

fn creation_order(id: &str) -> Option<u128> {
    u128::from_str_radix(id.strip_prefix("lnk_gpui_")?, 16).ok()
}

#[derive(Default)]
pub(super) struct Index {
    key: Option<(u64, u64, bool)>,
    file_hash: String,
    digest: String,
    path: String,
    paper: String,
    pairs: ParameterPairs,
    by_id: HashMap<String, usize>,
    groups: groups::Groups,
    // For nested steps whose source is in a different file, keep one
    // paper-side navigation target. Its code is checked only after opening.
    remote: HashMap<String, (usize, usize)>,
}

impl Index {
    pub(super) fn refresh(
        &mut self,
        session: &ProjectSession,
        editor: &EditorDocument,
        path: &str,
        paper: &str,
        digest: &str,
    ) {
        let revision = if editor.dirty() { 0 } else { editor.revision() };
        let key = (session.state().registry_revision, revision, editor.dirty());
        if self.key == Some(key)
            && self.file_hash == editor.file_hash()
            && self.digest == digest
            && self.path == path
            && self.paper == paper
        {
            return;
        }
        let file = &session.registry().file;
        let blocks: HashSet<_> = file
            .code_blocks
            .iter()
            .filter(|block| block.code.path == path)
            .map(|block| blocks::CodeKey::from(&block.code))
            .collect();
        let regions: HashMap<_, _> = file
            .regions
            .iter()
            .enumerate()
            .filter_map(|(index, region)| {
                let area = region.theory.area.as_ref()?;
                (!region.muted
                    && region.theory.path == paper
                    && area.digest.eq_ignore_ascii_case(digest))
                .then_some((region.id.as_str(), index))
            })
            .collect();
        self.by_id.clear();
        self.remote.clear();
        let mut anchors = Vec::new();
        let mut local = HashSet::new();
        for (index, link) in file.links.iter().enumerate() {
            if link.muted {
                continue;
            }
            let Some(&region) = link.region_id.as_deref().and_then(|id| regions.get(id)) else {
                continue;
            };
            let region_index = region;
            let region = &file.regions[region_index];
            if link.code.path != path {
                if region.parent_id.is_some() {
                    let item = self
                        .remote
                        .entry(region.id.clone())
                        .or_insert((region_index, index));
                    let prior = &file.links[item.1].code;
                    if (&link.code.path, link.code.start, link.code.end)
                        < (&prior.path, prior.start, prior.end)
                    {
                        item.1 = index;
                    }
                }
                continue;
            }
            if region.parent_id.is_some() {
                local.insert(region.id.as_str());
            }
            let inline = link.code.start == link.code.end
                && (link.code.start_column.is_some() || link.code.end_column.is_some())
                && !(link.code.symbol.is_none()
                    && !link.id.starts_with("lnk_gpui_")
                    && blocks.contains(&blocks::CodeKey::from(&link.code)));
            if inline {
                anchors.push((index, &link.code, region.color.unwrap_or_default()));
            }
            if inline || region.parent_id.is_some() {
                self.by_id.insert(link.id.clone(), index);
            }
        }
        self.remote.retain(|id, _| !local.contains(id.as_str()));
        for &(_, index) in self.remote.values() {
            self.by_id.insert(file.links[index].id.clone(), index);
        }
        anchors.sort_by_cached_key(|(index, _, _)| creation_order(&file.links[*index].id));
        self.pairs = ParameterPairs::resolve(editor, anchors);
        self.groups = groups::Groups::build(
            file,
            &regions,
            self.by_id.values().copied(),
            &self.pairs,
            path,
        );
        self.remote
            .retain(|_, (_, i)| self.groups.labels.contains_key(i));
        self.key = Some(key);
        self.file_hash = editor.file_hash().to_owned();
        self.digest = digest.to_owned();
        self.path = path.to_owned();
        self.paper = paper.to_owned();
    }

    pub(super) fn mark(&self, id: &str) -> Option<ParameterMark> {
        let index = *self.by_id.get(id)?;
        let label = self.groups.labels.get(&index)?;
        Some(ParameterMark {
            number: label.number,
            ..self.pairs.get(index)?
        })
    }

    pub(super) fn remote(&self, region: &str) -> Option<(usize, usize)> {
        self.remote.get(region).copied()
    }

    pub(super) fn is_empty(&self) -> bool {
        self.groups.labels.is_empty()
    }

    pub(super) fn numbered(&self, id: &str) -> bool {
        self.by_id
            .get(id)
            .is_some_and(|i| self.groups.labels.contains_key(i))
    }
}

impl HeronApp {
    pub(in crate::app) fn record_badge_gutter(&mut self, space: Pixels) {
        if let Some(pair) = &mut self.reading_pair {
            pair.anchors.gutter_space = space;
        }
    }

    pub(in crate::app) fn number_and_color(&self, link: &Link) -> Option<(usize, u32)> {
        let label = self.paper_label(link)?;
        Some((label.number, badges::ink(label.tone)))
    }

    pub(in crate::app::reading_pair) fn numbered_note(&self, id: &str) -> bool {
        self.reading_pair.as_ref().is_some_and(|pair| {
            let index = &pair.anchors.parameters;
            index.numbered(id) || index.groups.regions.contains_key(id)
        })
    }

    pub(super) fn paper_label(&self, link: &Link) -> Option<Label> {
        let pair = self.reading_pair.as_ref()?;
        if pair.path == link.code.path {
            return self.reading_label(&link.id);
        }
        let index = &pair.anchors.parameters;
        let (_, i) = index.remote(link.region_id.as_deref()?)?;
        if index.by_id.get(&link.id) != Some(&i)
            || self.snapshot_ui.checkpoint_paper_stale(&link.id)
            || self.snapshot_ui.checkpoint_blocks(&link.id)
            || self.editor.as_ref().is_none_or(EditorDocument::dirty)
            || self.editor_error.is_some()
            || self.editor_marked_range.is_some()
        {
            return None;
        }
        index.groups.labels.get(&i).copied()
    }

    /// A multi-line child keeps block editing, review and unpair semantics.
    /// Sharing its *appearance* with an inline token never bypasses validation.
    pub(super) fn reading_label(&self, id: &str) -> Option<Label> {
        let index = &self.reading_pair.as_ref()?.anchors.parameters;
        let i = *index.by_id.get(id)?;
        let label = *index.groups.labels.get(&i)?;
        let link = self.session.as_ref()?.registry().file.links.get(i)?;
        if link.id != id || self.verified_source_lines(link)? != (link.code.start, link.code.end) {
            return None;
        }
        Some(label)
    }

    pub(super) fn has_reading_label(&self, region: &str) -> bool {
        let Some(pair) = self.reading_pair.as_ref() else {
            return false;
        };
        let Some(session) = self.session.as_ref() else {
            return false;
        };
        pair.anchors
            .parameters
            .groups
            .regions
            .get(region)
            .is_some_and(|indices| {
                indices.iter().any(|&i| {
                    session.registry().file.links.get(i).is_some_and(|link| {
                        !self.snapshot_ui.checkpoint_paper_stale(&link.id)
                            && self.paper_label(link).is_some()
                    })
                })
            })
    }

    pub(in crate::app::reading_pair) fn parameter_mark(&self, id: &str) -> Option<ParameterMark> {
        if self.editor_error.is_some() {
            return None;
        }
        let pair = self.reading_pair.as_ref()?;
        let index = &pair.anchors.parameters;
        let mark = index.mark(id)?;
        let link = self
            .session
            .as_ref()?
            .registry()
            .file
            .links
            .get(*index.by_id.get(id)?)?;
        (link.id == id
            && !self.snapshot_ui.checkpoint_blocks(id)
            && self.snapshot_ui.checkpoint_lines(link) == (link.code.start, link.code.end))
            .then_some(mark)
    }

    pub(in crate::app::reading_pair) fn stale_parameter(&self, id: &str) -> bool {
        let Some(pair) = &self.reading_pair else {
            return false;
        };
        let index = &pair.anchors.parameters;
        index.by_id.get(id).is_some_and(|&link| {
            index.pairs.is_stale(link)
                || (index.pairs.get(link).is_some() && self.parameter_mark(id).is_none())
        })
    }
}
