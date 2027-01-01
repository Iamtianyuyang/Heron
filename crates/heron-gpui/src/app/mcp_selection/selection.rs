use super::*;

impl HeronApp {
    /// A direct question follows the actual text drag. A saved navigator
    /// focus can outlive it, and is only a fallback when there is no drag.
    /// A snapshot-only request retains its original includeSelected contract.
    pub(in crate::app) fn analysis_selection_snapshot(
        &self,
        include_selected: bool,
    ) -> Result<CurrentSelectionSnapshot, String> {
        let code_drag = self.reading_pair.is_some()
            && self
                .editor
                .as_ref()
                .is_some_and(|e| e.selection().start != e.selection().end);
        let mut snapshot = self.current_selection_snapshot(include_selected && !code_drag)?;
        if snapshot.theory_ranges.is_empty() && !snapshot.code_ranges.is_empty() {
            snapshot.paper = None;
            snapshot.has_selected_saved_items = false;
        }
        Ok(snapshot)
    }

    /// Freeze the current unsaved selection. `include_selected` additionally
    /// expands the saved region / link / frame link the user has selected.
    pub(in crate::app) fn current_selection_snapshot(
        &self,
        include_selected: bool,
    ) -> Result<CurrentSelectionSnapshot, String> {
        if self.center_view != super::super::CenterView::Document || self.canvas.active {
            return Err("请回到「文档」中的论文或源码，再读取选区。".into());
        }
        let session = self
            .session
            .as_ref()
            .ok_or_else(|| "项目尚未打开，无法读取当前框选。".to_string())?;
        let mut snapshot =
            CurrentSelectionSnapshot::empty(now_ms(), session.state().registry_revision);
        let document = self.document.as_ref();
        let pdf = document.and_then(|document| document.pdf.as_ref());
        let page = pdf.map(|pdf| pdf.current_page as u32 + 1);
        if let Some(document) = document {
            if !safely_relative_path(&document.path) {
                return Err("当前论文路径不在可分享范围内。".into());
            }
            snapshot.paper = Some(SelectionPaperRef {
                path: document.path.clone(),
                pdf_digest: document.pdf_digest.clone(),
                page,
            });
        }
        let page_text = pdf.and_then(|pdf| pdf.texts.get(&pdf.current_page));
        let digest = document
            .and_then(|document| document.pdf_digest.clone())
            .filter(|_| pdf.is_some());

        // Paper side: the rectangle the user is dragging right now, and the
        // text they dragged over, if any.
        if let Some(pair) = self.reading_pair.as_ref() {
            if let Some(draft) = pair.draft_snapshot() {
                let digest = digest
                    .clone()
                    .ok_or_else(|| "请等待 PDF 校验完成后再读取当前框选。".to_string())?;
                let page = page.ok_or_else(|| "当前没有打开的 PDF 页面。".to_string())?;
                let area = PageArea {
                    page,
                    left: draft.left,
                    top: draft.top,
                    right: draft.right,
                    bottom: draft.bottom,
                    digest,
                };
                let paper = document.ok_or("请先打开论文。")?;
                let text = page_text.ok_or("论文文本层尚未就绪，请稍后重新读取。")?;
                let quote = area_quote(text, &area);
                snapshot
                    .theory_ranges
                    .push(draft_item(area, quote, draft.parameter, &paper.path));
            }
        }
        if snapshot.theory_ranges.is_empty() {
            if let (Some((rects, text)), Some(document), Some(page), Some(digest)) = (
                self.current_pdf_text_selection(),
                document,
                page,
                digest.as_ref(),
            ) {
                if let Some(item) = pdf_text_item(&rects, &text, page, digest, &document.path) {
                    snapshot.theory_ranges.push(item);
                }
            }
        }

        // A caret left by navigation (often the first line of the previous
        // match) must never masquerade as an intentional code selection.
        let mut code_anchor: Option<CodeAnchor> = None;
        if let Some(pair) = self.reading_pair.as_ref() {
            if let Some(editor) = self.editor.as_ref() {
                if safely_relative_path(&pair.path)
                    && editor.selection().start != editor.selection().end
                    && self.editor_marked_range.is_none()
                {
                    snapshot.code = Some(SelectionCodeRef {
                        path: pair.path.clone(),
                        buffer_dirty: editor.dirty(),
                        revision: editor.revision(),
                    });
                    code_anchor = super::super::editor::buffer_selection_anchor(editor, &pair.path);
                }
            }
        }
        if let Some(anchor) = code_anchor {
            let dirty = self.editor.as_ref().is_some_and(|editor| editor.dirty());
            snapshot
                .code_ranges
                .push(code_range(CodeOrigin::EditorSelection, anchor, dirty));
        }

        // The pair the user is about to save, expressed as a link plus indices.
        if let (Some(theory), Some(code)) = (
            snapshot.theory_ranges.first().cloned(),
            snapshot.code_ranges.first().cloned(),
        ) {
            let pairing = SelectionPairing {
                theory_index: 0,
                code_index: 0,
                label: link_pair_label(&theory.label, &code.label),
            };
            snapshot.links.push(unsaved_link_item(&theory, &code));
            snapshot.pairings.push(pairing);
        }

        let registry = &session.registry().file;
        // A new rectangle or text drag supersedes the saved focus that the
        // navigator keeps behind it. Don't disclose an unrelated old match.
        if include_selected && snapshot.theory_ranges.is_empty() {
            let visible_region = |id: &str| {
                registry
                    .regions
                    .iter()
                    .find(|r| r.id == id && !r.muted && safely_relative_path(&r.theory.path))
            };
            let link = self.selected_link.as_deref().and_then(|id| {
                registry.links.iter().find(|l| {
                    l.id == id
                        && !l.muted
                        && safely_relative_path(&l.code.path)
                        && safely_relative_path(&l.theory.path)
                })
            });
            let target = self
                .selected_region
                .as_deref()
                .or_else(|| link.and_then(|l| l.region_id.as_deref()));
            if let Some(region) = target.and_then(visible_region) {
                let mut item = saved_region_item(region);
                if let Some(area) = item.area.as_ref() {
                    if document.is_none_or(|doc| doc.path != item.path)
                        || digest.as_ref() != Some(&area.digest)
                        || page != Some(area.page)
                    {
                        return Err("选中的框与当前论文或页码不匹配。请重新定位到这个框。".into());
                    }
                    let text = page_text.ok_or("论文文本层尚未就绪，请稍后重新读取。")?;
                    item.quote = quote_view(area_quote(text, area));
                    item.start_quote = item.quote.clone();
                    item.end_quote = item.quote.clone();
                }
                if let Some(link) = link.filter(|l| {
                    l.region_id.as_deref() == Some(region.id.as_str()) && l.theory.path == item.path
                }) {
                    let mut saved = saved_link_item(link);
                    saved.theory.quote = item.quote.clone();
                    saved.label = link_pair_label(&item.label, &saved.code.label());
                    snapshot.links.push(saved);
                }
                snapshot.theory_ranges.push(item);
            }
            if let Some(frame_id) = self.selected_frame_link.as_ref() {
                if let Some(link) = registry.frame_links.iter().find(|link| {
                    link.id == *frame_id
                        && visible_region(&link.from_region_id).is_some()
                        && visible_region(&link.to_region_id).is_some()
                }) {
                    snapshot.frame_links.push(frame_link_item(link, registry));
                }
            }
            if snapshot.code_ranges.is_empty() && snapshot.links.is_empty() {
                if let Some(block) = self.selected_code_id().and_then(|id| {
                    registry
                        .code_blocks
                        .iter()
                        .find(|b| b.id == id && safely_relative_path(&b.code.path))
                }) {
                    let mut range =
                        code_range(CodeOrigin::SavedCodeBlock, block.code.clone(), false);
                    range.saved_block_id = Some(block.id.clone());
                    snapshot.code_ranges.push(range);
                }
            }
        } else if !include_selected {
            snapshot.has_selected_saved_items = self.selected_region.is_some()
                || self.selected_link.is_some()
                || self.selected_code_id().is_some()
                || self.selected_frame_link.is_some();
        }
        snapshot.refresh_empty();
        Ok(snapshot)
    }
}
