use super::*;

#[derive(Default)]
pub(super) enum Alignment {
    #[default]
    Inactive,
    Requested,
    Review,
    Positioned {
        link: Option<String>,
        selection: TextRange,
        revision: u64,
        offset: Pixels,
        pending_page: Option<usize>,
    },
}

impl HeronApp {
    /// A reference near EOF needs room below the last line, or GPUI clamps
    /// the destination to the bottom edge. Reserve only what this selection
    /// can use. This changes scroll geometry without adding rows to the file.
    pub(in crate::app) fn source_content_height(&self, rows: usize) -> Pixels {
        let pitch = self.editor_wrap.row_height();
        let text = px(EDITOR_TOP_PADDING + rows as f32 * pitch + EDITOR_BOTTOM_PADDING);
        let Some(pair) = &self.reading_pair else {
            return text;
        };
        let range = self.mcp_preview_source().or_else(|| {
            let excerpt = self.excerpt.as_ref()?;
            (self.selected_link.is_some() && excerpt.error.is_none() && pair.path == excerpt.path)
                .then_some((excerpt.start, excerpt.end))
        });
        let Some((start, _)) = range else { return text };
        if self.center_view != CenterView::Document
            || start == 0
            || self
                .editor
                .as_ref()
                .is_none_or(|editor| start as usize > editor.len_lines())
        {
            return text;
        }
        let first = self.editor_wrap.row_for(Position {
            line: start as usize - 1,
            column: 0,
        });
        let height = self.editor_scroll.bounds().size.height;
        let start = px(EDITOR_TOP_PADDING + first as f32 * pitch);
        text.max(start + height * 0.8)
    }

    pub(in crate::app) fn request_review_alignment(&self) {
        if let Some(pair) = &self.reading_pair {
            pair.anchors.alignment.set(Alignment::Review);
        }
    }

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

    /// If another implementation of this passage already starts on screen
    /// below the active range, spend the spare rows above it on that branch.
    /// Keep the first line visible, the selected wire straight and manual
    /// bindings intact. Only adjust an explicit navigation or reflow.
    fn shared_passage_shift(
        &self,
        selected: &Link,
        first: usize,
        target: Pixels,
        max_shift: Pixels,
        height: Pixels,
    ) -> Pixels {
        let row = px(self.editor_wrap.row_height());
        if max_shift < row || selected.region_id.is_none() || self.research_copy_open() {
            return px(0.);
        }
        let Some(session) = self.session.as_ref() else {
            return px(0.);
        };
        let file = &session.registry().file;
        if file.port_binding(&selected.id).is_some() || self.reading_label(&selected.id).is_some() {
            return px(0.);
        }
        let mut lower = false;
        for (_, other, _) in self.page_links() {
            if other.id == selected.id
                || other.code.path != selected.code.path
                || self.reading_label(&other.id).is_some()
            {
                continue;
            }
            // An off-screen function far below or above cannot lose its
            // place. Logical lines are a lower bound on the wrapped distance.
            let room = (height / row).ceil() as u32 + 1;
            if other.code.start > selected.code.start.saturating_add(room)
                || other.code.end.saturating_add(room) < selected.code.start
            {
                continue;
            }
            if other.region_id != selected.region_id
                || other.code.start <= selected.code.end
                || file.port_binding(&other.id).is_some()
            {
                // A different or earlier passage may need the existing space.
                return px(0.);
            }
            let Some((start, _)) = self.verified_source_lines(other) else {
                continue;
            };
            let next = self.editor_wrap.row_for(Position {
                line: start as usize - 1,
                column: 0,
            });
            let destination = target + row * next.saturating_sub(first) as f32;
            lower |= destination + row * 0.5 <= height;
        }
        if lower {
            row * (max_shift / row).floor()
        } else {
            px(0.)
        }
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
                let resized = self
                    .editor_last_bounds
                    .is_some_and(|old| old.size != viewport.size);
                // On the first frame of a taller viewport GPUI can clamp a
                // near-EOF offset against the previous content height. Only
                // accept that exact clamp, never an arbitrary manual scroll.
                let current = self.editor_scroll.offset().y;
                let clamped =
                    resized && *offset < current && current == -self.editor_scroll.max_offset().y;
                if (*offset != current && !clamped)
                    || (link.is_some() && !visible)
                    || link.as_ref().is_some_and(|link| {
                        self.selected_link.as_ref().is_some_and(|id| id != link)
                    })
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
                if !page_ready && !resized {
                    alignment.set(state);
                    return false;
                }
                if page_ready && link.as_ref().is_some_and(|id| !self.located_wire(id)) {
                    return false;
                }
            }
            Alignment::Requested | Alignment::Review => {}
        }
        let Some(editor) = &self.editor else {
            return false;
        };
        if self.center_view != CenterView::Document
            || editor.dirty()
            || self.editor_marked_range.is_some()
            || viewport.is_empty()
        {
            return false;
        }
        let review = matches!(
            &state,
            Alignment::Review | Alignment::Positioned { link: None, .. }
        );
        let (start, end, selected) = if review {
            let Some((first, last)) = self.mcp_preview_source() else {
                return false;
            };
            (first, last, None)
        } else {
            let (Some(excerpt), Some(selected)) = (&self.excerpt, &self.selected_link) else {
                return false;
            };
            if excerpt.path != pair.path
                || excerpt.error.is_some()
                || !(excerpt.start..=excerpt.end).contains(&(cursor.line as u32 + 1))
            {
                return false;
            }
            (excerpt.start, excerpt.end, Some(selected))
        };

        let first = self.editor_wrap.row_for(Position {
            line: start as usize - 1,
            column: 0,
        });
        let after = self.editor_wrap.row_for(Position {
            line: end as usize,
            column: 0,
        });
        let height = viewport.size.height;
        let block_height = px((after - first) as f32 * self.editor_wrap.row_height());

        let passage = selected.and_then(|id| self.page_links().find(|(_, link, _)| &link.id == id));
        let layout = pair.anchors.layout.get();
        let pending_page = passage
            .filter(|_| layout.is_none())
            .map(|(area, _, _)| area.page as usize - 1);
        let paper_y = if review {
            layout
                .zip(self.mcp_preview_area())
                .and_then(|(layout, area)| {
                    let bounds = layout.area(area).intersect(&layout.visible);
                    (!bounds.is_empty()).then(|| bounds.center().y - viewport.top())
                })
        } else {
            layout.zip(passage).and_then(|(layout, (area, link, _))| {
                let bounds = layout.area(area).intersect(&layout.visible);
                (!bounds.is_empty()).then(|| self.paper_port(layout, bounds, link) - viewport.top())
            })
        };
        // Prefer an aligned first row with some surrounding context. When the
        // viewport limits this, the wire can still land further into the block.
        let row = px(self.editor_wrap.row_height());
        let margin = if block_height <= row * 3. {
            height * 0.2
        } else {
            row
        };
        let first_center =
            px(EDITOR_TOP_PADDING + first as f32 * self.editor_wrap.row_height()) + row * 0.5;
        let top = margin + row * 0.5;
        // A long wrapped function can exceed the viewport. Reserve its first ten
        // rows rather than pinning its first line to the top, far from the paper.
        let visible_height = block_height.min(row * 10.).min(height * 0.45);
        let bottom = (height - margin - visible_height + row * 0.5).max(top);
        let target = paper_y
            .unwrap_or((height - visible_height + row) * 0.5)
            .clamp(top, bottom);
        let target = match passage {
            Some((_, selected, _)) if paper_y == Some(target) => {
                let room = (target - top).min(block_height - row);
                target - self.shared_passage_shift(selected, first, target, room, height)
            }
            _ => target,
        };
        let rows = self.editor_wrap.row_count(editor.len_lines());
        let document_height = self.source_content_height(rows);
        // A sliver of the next row at the bottom can introduce an entire
        // second wire. Snap only within the alignment tolerance on navigation.
        let sliver = (height - target + row * 0.5) % row;
        let last_row = first + ((height - target + row * 0.5) / row).floor() as usize;
        let clipped_entry = sliver > px(0.)
            && sliver < px(4.)
            && last_row < rows
            && self.page_links().any(|(_, link, _)| {
                link.code.path == pair.path
                    && link.code.start as usize == self.editor_wrap.row(last_row).start.line + 1
            });
        let target = if clipped_entry {
            target + sliver
        } else {
            target
        };
        let offset = (target - first_center).clamp((height - document_height).min(px(0.)), px(0.));
        self.editor_scroll.set_offset(point(px(0.), offset));
        alignment.set(Alignment::Positioned {
            link: match state {
                Alignment::Positioned { link, .. } => link,
                _ => selected.cloned(),
            },
            selection: editor.selection(),
            revision: editor.revision(),
            offset,
            pending_page,
        });
        true
    }
}
