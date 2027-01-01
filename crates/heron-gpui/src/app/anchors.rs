//! `app.rs` 拆出的选区与链接跳转。

use super::*;

impl HeronApp {
    pub(crate) fn select_region(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.select_region_in_memory(id, cx) {
            self.save_current_reading_selection();
        }
    }

    pub(crate) fn select_region_in_memory(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        if self.guard_paper_box(cx) {
            return false;
        }
        if self.guard_dirty_canvas_note("切换区域") {
            cx.notify();
            return false;
        }
        if self.inspector_has_unsaved_changes() {
            if self.selected_region.as_deref() == Some(id) && self.selected_link.is_none() {
                return false;
            }
            self.guard_dirty_inspector("切换区域");
            cx.notify();
            return false;
        }
        self.discard_inspector_edit();
        self.cancel_association_pdf();
        self.select_code_block(None);
        self.selected_region = Some(id.to_string());
        self.selected_link = None;
        self.selected_frame_link = None;
        self.refresh_highlight();
        self.refresh_excerpt();
        self.sync_pdf_selection(cx);
        true
    }

    pub(crate) fn select_frame_link_in_memory(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        if self.guard_paper_box(cx) {
            return false;
        }
        if self.guard_dirty_canvas_note("切换关联") {
            cx.notify();
            return false;
        }
        if self.inspector_has_unsaved_changes() {
            if self.selected_frame_link.as_deref() == Some(id) {
                return false;
            }
            self.guard_dirty_inspector("切换关联");
            cx.notify();
            return false;
        }
        let exists = self.session.as_ref().is_some_and(|session| {
            session
                .registry()
                .file
                .frame_links
                .iter()
                .any(|link| link.id == id)
        });
        if !exists {
            return false;
        }
        self.discard_inspector_edit();
        self.cancel_association_pdf();
        self.select_code_block(None);
        self.selected_region = None;
        self.selected_link = None;
        self.selected_frame_link = Some(id.to_string());
        self.refresh_highlight();
        self.refresh_excerpt();
        self.sync_pdf_selection(cx);
        true
    }

    pub(crate) fn select_link(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.select_link_in_memory(id, cx) {
            self.save_current_reading_selection();
        }
    }

    pub(crate) fn select_link_in_memory(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        if self.guard_paper_box(cx) {
            return false;
        }
        if self.guard_dirty_canvas_note("切换关联") {
            cx.notify();
            return false;
        }
        if self.inspector_has_unsaved_changes() {
            if self.selected_link.as_deref() == Some(id) {
                return false;
            }
            self.guard_dirty_inspector("切换关联");
            cx.notify();
            return false;
        }
        self.discard_inspector_edit();
        self.cancel_association_pdf();
        self.select_code_block(None);
        self.selected_frame_link = None;
        self.selected_link = Some(id.to_string());
        if let Some(session) = &self.session {
            if let Some(link) = session
                .registry()
                .file
                .links
                .iter()
                .find(|link| link.id == id)
            {
                if let Some(region_id) = &link.region_id {
                    self.selected_region = Some(region_id.clone());
                }
            }
        }
        self.refresh_highlight();
        self.refresh_excerpt();
        self.sync_pdf_selection(cx);
        true
    }

    pub(crate) fn go_to_document_line(&mut self, line: u32, cx: &mut Context<Self>) {
        if self.guard_component_composition(cx) {
            return;
        }
        if self.reading_pair.is_some() && self.center_view == CenterView::Document {
            self.jump_to_source_line(line, cx);
            return;
        }
        let editing_source = self.editing && self.standalone_source();
        let Some(document) = &mut self.document else {
            return;
        };
        if document.is_pdf {
            return;
        }
        let line_count = self
            .editor
            .as_ref()
            .filter(|_| editing_source)
            .map_or(document.lines.len(), EditorDocument::len_lines);
        let line = line.max(1).min(line_count.max(1) as u32);
        document.line = line;
        let uses_markdown = document.markdown.is_some();
        if uses_markdown {
            self.last_markdown_save = None;
            self.scroll_markdown_to_line(line);
        } else if !editing_source {
            self.document_scroll
                .scroll_to_item(line.saturating_sub(1) as usize, gpui::ScrollStrategy::Top);
        }
        self.save_current_reading_position(false, cx);
        if let Some(editor) = self.editor.as_mut() {
            let target_line =
                (line.saturating_sub(1) as usize).min(editor.len_lines().saturating_sub(1));
            if let Some(component) = &self.component {
                component.jump(target_line, cx);
            }
            let _ = editor.set_selection(TextRange::cursor(Position {
                line: target_line,
                column: 0,
            }));
            self.editor_anchor = None;
            self.editor_marked_range = None;
            if editing_source && self.component.is_none() {
                self.ensure_editor_line_visible(target_line);
            }
        }
        cx.notify();
    }

    pub(crate) fn editor_cursor_position(&self) -> Option<Position> {
        let editor = self.editor.as_ref()?;
        Some(cursor_position_for(editor, self.editor_anchor))
    }

    pub(crate) fn end_editor_typing_group(&mut self) {
        if self.editor_typing_group {
            if let Some(editor) = self.editor.as_mut() {
                if editor.is_group_active() {
                    let _ = editor.end_group();
                }
            }
            self.editor_typing_group = false;
        }
    }

    pub(crate) fn ensure_editor_line_visible(&self, line: usize) {
        let viewport = self.editor_scroll.bounds();
        let viewport_height = if viewport.size.height > px(0.) {
            viewport.size.height
        } else {
            px(520.)
        };
        let scroll_top = -self.editor_scroll.offset().y;
        let position = self
            .editor_cursor_position()
            .filter(|cursor| cursor.line == line)
            .unwrap_or(Position { line, column: 0 });
        let first = self.editor_wrap.row_for(Position { line, column: 0 });
        let after = self.editor_wrap.row_for(Position {
            line: line + 1,
            column: 0,
        });
        let (first, after) = if px((after - first) as f32 * self.editor_wrap.row_height() + 20.)
            <= viewport_height
        {
            (first, after)
        } else {
            let cursor = self.editor_wrap.row_for(position);
            (cursor, cursor + 1)
        };
        let target_top = px(tokens::CODE_TOP_PAD + first as f32 * self.editor_wrap.row_height());
        let target_bottom = px(tokens::CODE_TOP_PAD + after as f32 * self.editor_wrap.row_height());
        let mut next_top = scroll_top;
        if target_top < scroll_top + px(10.) {
            next_top = (target_top - px(10.)).max(px(0.));
        } else if target_bottom > scroll_top + viewport_height - px(10.) {
            next_top = target_bottom - viewport_height + px(10.);
        }
        if next_top != scroll_top {
            self.editor_scroll.set_offset(point(px(0.), -next_top));
        }
    }
}
