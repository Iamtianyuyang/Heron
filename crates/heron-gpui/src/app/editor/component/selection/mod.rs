use super::*;

#[cfg(test)]
mod tests;

impl HeronApp {
    pub(super) fn component_cursor(&mut self, state: Entity<EditorState>, cx: &mut Context<Self>) {
        if !self.editing || !self.owns_component(&state) || self.center_view != CenterView::Document
        {
            return;
        }
        let state = state.read(cx);
        if state.is_composing() {
            return;
        }
        let Some(editor) = self.editor.as_mut() else {
            return;
        };
        let bytes = state.selected_range();
        let position = |offset| {
            let point = state.text().offset_to_point(offset);
            (point.row, point.column)
        };
        let Ok(range) = editor.range_from_utf8(position(bytes.start), position(bytes.end)) else {
            return;
        };
        let anchor = if bytes.is_empty() {
            None
        } else if state.is_selection_reversed() {
            Some(range.end)
        } else {
            Some(range.start)
        };
        let mut changed = editor.selection() != range;
        if changed && editor.set_selection(range).is_err() {
            return;
        }
        changed |= self.editor_anchor != anchor;
        self.editor_anchor = anchor;
        if self.reading_pair.is_none() {
            if let Some(document) = &mut self.document {
                let line = cursor_position_for(editor, anchor).line as u32 + 1;
                changed |= document.line != line;
                document.line = line;
            }
        }
        if changed {
            cx.notify();
        }
    }

    pub(in crate::app) fn component_selection_chars(&self) -> Option<usize> {
        self.component.as_ref()?;
        let editor = self.editor.as_ref()?;
        let TextRange { start, end } = editor.selection();
        if start == end {
            return None;
        }
        let chars = editor.offset_at(end).ok()? - editor.offset_at(start).ok()?;
        let extra = if self.editor_crlf {
            end.line - start.line
        } else {
            0
        };
        Some(chars - extra)
    }
}
