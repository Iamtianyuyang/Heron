use std::collections::BTreeMap;

use heron_editor::{ParameterMark, ParameterPairs};

use super::*;

mod badges;
mod interaction;
pub(super) mod layout;
#[cfg(test)]
mod tests;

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
    by_line: BTreeMap<usize, Vec<usize>>,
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
        let tones: HashMap<_, _> = file
            .regions
            .iter()
            .filter_map(|region| {
                let area = region.theory.area.as_ref()?;
                (!region.muted
                    && region.theory.path == paper
                    && area.digest.eq_ignore_ascii_case(digest))
                .then_some((region.id.as_str(), region.color.unwrap_or_default()))
            })
            .collect();
        self.by_id.clear();
        self.by_line.clear();
        let mut anchors: Vec<_> = file
            .links
            .iter()
            .enumerate()
            .filter_map(|(index, link)| {
                if link.muted
                    || link.code.path != path
                    || link.code.start != link.code.end
                    || (link.code.start_column.is_none() && link.code.end_column.is_none())
                    || (link.code.symbol.is_none()
                        && !link.id.starts_with("lnk_gpui_")
                        && blocks.contains(&blocks::CodeKey::from(&link.code)))
                {
                    return None;
                }
                let tone = *tones.get(link.region_id.as_deref()?)?;
                self.by_id.insert(link.id.clone(), index);
                Some((index, &link.code, tone))
            })
            .collect();
        anchors.sort_by_cached_key(|(index, _, _)| creation_order(&file.links[*index].id));
        self.pairs = ParameterPairs::resolve(editor, anchors);
        for index in self.by_id.values().copied() {
            if let Some(mark) = self.pairs.get(index) {
                self.by_line
                    .entry(mark.range.start.line)
                    .or_default()
                    .push(index);
            }
        }
        for links in self.by_line.values_mut() {
            links.sort_unstable();
        }
        self.key = Some(key);
        self.file_hash = editor.file_hash().to_owned();
        self.digest = digest.to_owned();
        self.path = path.to_owned();
        self.paper = paper.to_owned();
    }

    pub(super) fn mark(&self, id: &str) -> Option<ParameterMark> {
        self.pairs.get(*self.by_id.get(id)?)
    }
}

impl HeronApp {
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
