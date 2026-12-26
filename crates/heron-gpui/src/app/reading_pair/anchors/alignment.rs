use super::*;

#[derive(Default)]
pub(super) enum Alignment {
    #[default]
    Inactive,
    Requested,
    Positioned {
        link: String,
        selection: TextRange,
        revision: u64,
        offset: Pixels,
        pending_page: Option<usize>,
    },
}

impl HeronApp {
    pub(in crate::app) fn request_source_alignment(&self) {
        if let Some(pair) = &self.reading_pair {
            pair.anchors.alignment.set(Alignment::Requested);
        }
    }

    pub(in crate::app) fn track_source_on_page_jump(&self, page: usize) {
        let Some(pair) = &self.reading_pair else {
            return;
        };
        let alignment = &pair.anchors.alignment;
        let mut state = alignment.take();
        if let Alignment::Positioned { pending_page, .. } = &mut state {
            *pending_page = self
                .document
                .as_ref()
                .and_then(|document| document.pdf.as_ref()?.linked_page)
                .filter(|linked| *linked == page);
        }
        alignment.set(state);
    }

    pub(in crate::app) fn align_source_after_layout(
        &self,
        cursor: Position,
        visible: bool,
    ) -> bool {
        let Some(pair) = &self.reading_pair else {
            return false;
        };
        let viewport = self.editor_scroll.bounds();
        let alignment = &pair.anchors.alignment;
        let state = alignment.take();
        match &state {
            Alignment::Inactive => return false,
            Alignment::Positioned {
                link,
                selection,
                revision,
                offset,
                pending_page,
            } => {
                if *offset != self.editor_scroll.offset().y
                    || !visible
                    || self.selected_link.as_ref().is_some_and(|id| id != link)
                    || self.editor.as_ref().is_none_or(|editor| {
                        editor.selection() != *selection || editor.revision() != *revision
                    })
                {
                    return false;
                }
                let page_ready = pending_page.is_some_and(|page| {
                    pair.anchors
                        .cache_key
                        .is_some_and(|(_, current)| current == page)
                        && pair.anchors.layout.get().is_some()
                });
                let resized = self
                    .editor_last_bounds
                    .is_some_and(|old| old.size != viewport.size);
                if !page_ready && !resized {
                    alignment.set(state);
                    return false;
                }
                if page_ready && !self.located_wire(link) {
                    return false;
                }
            }
            Alignment::Requested => {}
        }
        let (Some(editor), Some(excerpt), Some(selected)) =
            (&self.editor, &self.excerpt, &self.selected_link)
        else {
            return false;
        };
        if self.center_view != CenterView::Document
            || editor.dirty()
            || self.editor_marked_range.is_some()
            || excerpt.path != pair.path
            || excerpt.error.is_some()
            || viewport.is_empty()
            || !(excerpt.start..=excerpt.end).contains(&(cursor.line as u32 + 1))
        {
            return false;
        }

        let first = self.editor_wrap.row_for(Position {
            line: excerpt.start as usize - 1,
            column: 0,
        });
        let after = self.editor_wrap.row_for(Position {
            line: excerpt.end as usize,
            column: 0,
        });
        let height = viewport.size.height;
        let block_height = px((after - first) as f32 * EDITOR_LINE_HEIGHT);

        let area = self
            .page_links()
            .find(|(_, link, _)| &link.id == selected)
            .map(|(area, _, _)| area);
        let layout = pair.anchors.layout.get();
        let pending_page = area
            .filter(|_| layout.is_none())
            .map(|area| area.page as usize - 1);
        let paper_y = layout.zip(area).and_then(|(layout, area)| {
            let bounds = layout.area(area).intersect(&layout.visible);
            (!bounds.is_empty()).then(|| bounds.center().y - viewport.top())
        });
        // The automatic source port sits on the first rendered line. Keep nearby
        // context for short snippets, but let longer excerpts use the whole pane.
        let row = px(EDITOR_LINE_HEIGHT);
        let margin = if block_height <= row * 3. {
            height * 0.2
        } else {
            row
        };
        let first_center = px(EDITOR_TOP_PADDING + first as f32 * EDITOR_LINE_HEIGHT) + row * 0.5;
        let top = margin + row * 0.5;
        // A long wrapped function can exceed the viewport. Reserve its first ten
        // rows rather than pinning its first line to the top, far from the paper.
        let visible_height = block_height.min(row * 10.).min(height * 0.45);
        let bottom = (height - margin - visible_height + row * 0.5).max(top);
        let target = paper_y
            .unwrap_or((height - visible_height + row) * 0.5)
            .clamp(top, bottom);
        let rows = self.editor_wrap.row_count(editor.len_lines());
        let document_height =
            px(EDITOR_TOP_PADDING + rows as f32 * EDITOR_LINE_HEIGHT + EDITOR_BOTTOM_PADDING);
        let offset = (target - first_center).clamp((height - document_height).min(px(0.)), px(0.));
        self.editor_scroll.set_offset(point(px(0.), offset));
        alignment.set(Alignment::Positioned {
            link: match state {
                Alignment::Positioned { link, .. } => link,
                _ => selected.clone(),
            },
            selection: editor.selection(),
            revision: editor.revision(),
            offset,
            pending_page,
        });
        true
    }
}
