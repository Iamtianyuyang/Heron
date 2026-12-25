use super::*;

#[cfg(test)]
mod tests;

impl HeronApp {
    fn source_link_available(&self, link: &Link) -> bool {
        !self.snapshot_ui.checkpoint_blocks(&link.id)
            && !self.stale_parameter(&link.id)
            && self.parameter_mark(&link.id).is_none()
            && !self.showing_copy_edit(&link.id)
            && self.editor.as_ref().is_some_and(|editor| {
                self.snapshot_ui
                    .checkpoint_source(&link.id, &link.code.path, editor.file_hash())
                    .is_none()
            })
    }

    fn source_block_at(&self, position: Point<Pixels>, cursor: Position) -> Option<String> {
        let pair = self.reading_pair.as_ref()?;
        let file = &self.session.as_ref()?.registry().file;
        if self.editor.as_ref()?.dirty() || self.editor_error.is_some() {
            return None;
        }
        let line = u32::try_from(cursor.line).ok()?.checked_add(1)?;
        let gutter = position.x < self.editor_scroll.bounds().left() + px(EDITOR_GUTTER_WIDTH);
        let blocks = &pair.anchors.blocks.code;
        let first = blocks.partition_point(|(_, end, _)| *end < line);
        let standalone = blocks[first..]
            .iter()
            .take_while(|(start, _, _)| *start <= line)
            .filter_map(|&(_, _, index)| file.code_blocks.get(index))
            .map(|block| (&block.id, &block.code));
        let linked = self.page_links().filter_map(|(_, link, _)| {
            (link.code.start <= line && line <= link.code.end && self.source_link_available(link))
                .then_some((&link.id, &link.code))
        });
        linked
            .chain(standalone)
            .filter_map(|(id, code)| {
                if line > code.end {
                    return None;
                }
                let bounds = self.visible_code_bounds(code)?;
                if position.y < bounds.top()
                    || position.y >= bounds.bottom()
                    || (!gutter && !bounds.contains(&position))
                    || !self.cached_code_match(id, code)
                {
                    return None;
                }
                let area = f32::from(bounds.size.width) * f32::from(bounds.size.height);
                Some((area, id))
            })
            .min_by(|left, right| left.0.total_cmp(&right.0))
            .map(|(_, id)| id.clone())
    }

    pub(in crate::app) fn show_source_block_at(
        &mut self,
        position: Point<Pixels>,
        cursor: Position,
        context: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(id) = self.source_block_at(position, cursor) else {
            return false;
        };
        self.activate_block_port(&id, false, position, context, cx);
        true
    }

    pub(super) fn select_source_block(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        if self.guard_dirty_inspector("选择代码块") || self.guard_dirty_canvas_note("选择代码块")
        {
            cx.notify();
            return false;
        }
        let Some(session) = &self.session else {
            return false;
        };
        let file = &session.registry().file;
        let block = file.code_blocks.iter().find(|block| block.id == id);
        let anchor = block.map(|block| &block.code).or_else(|| {
            self.page_links()
                .find(|(_, link, _)| link.id == id)
                .map(|(_, link, _)| &link.code)
        });
        let Some(anchor) = anchor else {
            return false;
        };
        if self.visible_code_bounds(anchor).is_none() || !self.cached_code_match(id, anchor) {
            return false;
        }
        let link = self
            .page_links()
            .map(|(_, link, _)| link)
            .filter(|link| {
                Self::same_code_endpoint(anchor, &link.code) && self.source_link_available(link)
            })
            .min_by_key(|link| self.selected_link.as_ref() != Some(&link.id))
            .map(|link| link.id.clone());
        if let Some(link) = link {
            self.select_link(&link, cx);
            let selected = self.selected_link.as_deref() == Some(link.as_str());
            self.set_selected_source_code_link(selected.then_some(link));
            return selected;
        }
        if block.is_none() {
            return false;
        }
        self.discard_inspector_edit();
        self.cancel_association_pdf();
        self.selected_link = None;
        self.select_code_block(Some(id.to_owned()));
        cx.notify();
        true
    }

    pub(in crate::app) fn selected_source_code_link_id(&self) -> Option<&str> {
        let pair = self.reading_pair.as_ref()?;
        let blocks = &pair.anchors.blocks;
        if blocks.selected_code.is_some() {
            return None;
        }
        let id = blocks.selected_source_link.as_deref()?;
        if self.selected_link.as_deref() != Some(id) {
            return None;
        }
        let link = self
            .page_links()
            .map(|(_, link, _)| link)
            .find(|link| link.id.as_str() == id)?;
        (link.code.path == pair.path
            && self.selected_region.as_deref() == link.region_id.as_deref()
            && self.source_link_available(link)
            && self.visible_code_bounds(&link.code).is_some()
            && self.matches_code_anchor(&link.code))
        .then_some(id)
    }
}
