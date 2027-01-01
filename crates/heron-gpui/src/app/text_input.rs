//! `app.rs` 拆出的输入法桥接。

use super::*;

impl EntityInputHandler for HeronApp {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        match self.active_input_target(window) {
            Some(InputTarget::Editor) => {
                return self.editor_text_for_range(range_utf16, actual_range);
            }
            Some(InputTarget::Algorithm) => {
                return self.algorithm_text_for_range(range_utf16, actual_range);
            }
            Some(InputTarget::Snapshot) => {
                return self.snapshot_text_for_range(range_utf16, actual_range);
            }
            Some(InputTarget::Inspector) => {
                return self.inspector_text_for_range(range_utf16, actual_range);
            }
            Some(InputTarget::CanvasNote) => {
                return self.canvas_note_text_for_range(range_utf16, actual_range);
            }
            Some(InputTarget::Writing) => {
                return self.writing_text_for_range(range_utf16, actual_range);
            }
            Some(InputTarget::Mcp) => {
                return self.mcp_text_for_range(range_utf16, actual_range);
            }
            Some(InputTarget::Outline) => {
                return self.outline_text_for_range(range_utf16, actual_range);
            }
            Some(InputTarget::Search) => {}
            None => return None,
        }
        let start = offset_from_utf16(&self.search_query, range_utf16.start);
        let end = offset_from_utf16(&self.search_query, range_utf16.end).max(start);
        actual_range.replace(
            offset_to_utf16(&self.search_query, start)..offset_to_utf16(&self.search_query, end),
        );
        self.search_query.get(start..end).map(str::to_string)
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        match self.active_input_target(window) {
            Some(InputTarget::Editor) => return self.editor_selection_for_input(),
            Some(InputTarget::Algorithm) => return self.algorithm_selection_for_input(),
            Some(InputTarget::Snapshot) => return self.snapshot_selection_for_input(),
            Some(InputTarget::Inspector) => return self.inspector_selection_for_input(),
            Some(InputTarget::CanvasNote) => return self.canvas_note_selection_for_input(),
            Some(InputTarget::Writing) => return self.writing_selection_for_input(),
            Some(InputTarget::Mcp) => return self.mcp_selection_for_input(),
            Some(InputTarget::Outline) => return self.outline_selection_for_input(),
            Some(InputTarget::Search) => {}
            None => return None,
        }
        self.search_open.then(|| {
            let cursor = offset_to_utf16(&self.search_query, self.search_cursor);
            UTF16Selection {
                range: cursor..cursor,
                reversed: false,
            }
        })
    }

    fn marked_text_range(
        &self,
        window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        match self.active_input_target(window) {
            Some(InputTarget::Editor) => return self.editor_marked_range.clone(),
            Some(InputTarget::Algorithm) => return self.algorithm_marked_text_range(),
            Some(InputTarget::Snapshot) => return self.snapshot_marked_text_range(),
            Some(InputTarget::Inspector) => return self.inspector_marked_text_range(),
            Some(InputTarget::CanvasNote) => return self.canvas_note_marked_text_range(),
            Some(InputTarget::Writing) => return self.writing_marked_text_range(),
            Some(InputTarget::Mcp) => return self.mcp_marked_text_range(),
            Some(InputTarget::Outline) => return self.outline_marked_text_range(),
            Some(InputTarget::Search) => {}
            None => return None,
        }
        if !self.search_open {
            return None;
        }
        self.search_marked_range.as_ref().map(|range| {
            offset_to_utf16(&self.search_query, range.start)
                ..offset_to_utf16(&self.search_query, range.end)
        })
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.active_input_target(window) == Some(InputTarget::Editor) {
            self.editor_unmark(window, cx);
            return;
        }
        if self.active_input_target(window) == Some(InputTarget::Algorithm) {
            self.algorithm_unmark_text(window, cx);
            return;
        }
        if self.active_input_target(window) == Some(InputTarget::Snapshot) {
            self.snapshot_unmark_text(window, cx);
            return;
        }
        if self.active_input_target(window) == Some(InputTarget::Inspector) {
            self.inspector_unmark_text(window, cx);
            return;
        }
        if self.active_input_target(window) == Some(InputTarget::CanvasNote) {
            self.canvas_note_unmark_text(window, cx);
            return;
        }
        if self.active_input_target(window) == Some(InputTarget::Writing) {
            self.writing_unmark_text(window, cx);
            return;
        }
        if self.active_input_target(window) == Some(InputTarget::Mcp) {
            self.mcp_unmark_text(window, cx);
            return;
        }
        if self.active_input_target(window) == Some(InputTarget::Outline) {
            self.outline_unmark_text(window, cx);
            return;
        }
        if self.search_marked_range.take().is_some() {
            window.notify_text_input_changed(&self.search_focus);
            cx.notify();
        }
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.active_input_target(window) == Some(InputTarget::Editor) {
            self.editor_replace_input_range(range_utf16, new_text, window, cx);
            return;
        }
        if self.active_input_target(window) == Some(InputTarget::Algorithm) {
            self.algorithm_replace_input_range(range_utf16, new_text, window, cx);
            return;
        }
        if self.active_input_target(window) == Some(InputTarget::Snapshot) {
            self.snapshot_replace_input_range(range_utf16, new_text, window, cx);
            return;
        }
        if self.active_input_target(window) == Some(InputTarget::Inspector) {
            self.inspector_replace_input_range(range_utf16, new_text, window, cx);
            return;
        }
        if self.active_input_target(window) == Some(InputTarget::CanvasNote) {
            self.canvas_note_replace_input_range(range_utf16, new_text, window, cx);
            return;
        }
        if self.active_input_target(window) == Some(InputTarget::Writing) {
            self.writing_replace_input_range(range_utf16, new_text, window, cx);
            return;
        }
        if self.active_input_target(window) == Some(InputTarget::Mcp) {
            self.mcp_replace_input_range(range_utf16, new_text, window, cx);
            return;
        }
        if self.active_input_target(window) == Some(InputTarget::Outline) {
            self.outline_replace_input_range(range_utf16, new_text, window, cx);
            return;
        }
        if !self.search_open {
            return;
        }
        let (start, end) = if let Some(range) = range_utf16 {
            let start = offset_from_utf16(&self.search_query, range.start);
            let end = offset_from_utf16(&self.search_query, range.end).max(start);
            (start, end)
        } else if let Some(marked) = self.search_marked_range.take() {
            (marked.start, marked.end)
        } else {
            (self.search_cursor, self.search_cursor)
        };
        self.replace_search_range(start, end, new_text, window, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.active_input_target(window) == Some(InputTarget::Editor) {
            self.editor_replace_and_mark_input_range(
                range_utf16,
                new_text,
                new_selected_range_utf16,
                window,
                cx,
            );
            return;
        }
        if self.active_input_target(window) == Some(InputTarget::Algorithm) {
            self.algorithm_replace_and_mark_input_range(
                range_utf16,
                new_text,
                new_selected_range_utf16,
                window,
                cx,
            );
            return;
        }
        if self.active_input_target(window) == Some(InputTarget::Snapshot) {
            self.snapshot_replace_and_mark_input_range(
                range_utf16,
                new_text,
                new_selected_range_utf16,
                window,
                cx,
            );
            return;
        }
        if self.active_input_target(window) == Some(InputTarget::Inspector) {
            self.inspector_replace_and_mark_input_range(
                range_utf16,
                new_text,
                new_selected_range_utf16,
                window,
                cx,
            );
            return;
        }
        if self.active_input_target(window) == Some(InputTarget::CanvasNote) {
            if self.editing_paper_note() {
                self.canvas.note_follow_cursor = true;
            }
            self.canvas_note_replace_and_mark_input_range(
                range_utf16,
                new_text,
                new_selected_range_utf16,
                window,
                cx,
            );
            return;
        }
        if self.active_input_target(window) == Some(InputTarget::Writing) {
            self.writing_replace_and_mark_input_range(
                range_utf16,
                new_text,
                new_selected_range_utf16,
                window,
                cx,
            );
            return;
        }
        if self.active_input_target(window) == Some(InputTarget::Mcp) {
            self.mcp_replace_and_mark_input_range(
                range_utf16,
                new_text,
                new_selected_range_utf16,
                window,
                cx,
            );
            return;
        }
        if self.active_input_target(window) == Some(InputTarget::Outline) {
            self.outline_replace_and_mark_input_range(
                range_utf16,
                new_text,
                new_selected_range_utf16,
                window,
                cx,
            );
            return;
        }
        if !self.search_open {
            return;
        }
        let (start, end) = if let Some(range) = range_utf16 {
            let start = offset_from_utf16(&self.search_query, range.start);
            let end = offset_from_utf16(&self.search_query, range.end).max(start);
            (start, end)
        } else if let Some(marked) = self.search_marked_range.take() {
            (marked.start, marked.end)
        } else {
            (self.search_cursor, self.search_cursor)
        };
        self.replace_search_range(start, end, new_text, window, cx);
        if !new_text.is_empty() {
            let insertion_start = self
                .search_marked_range
                .as_ref()
                .map_or(start, |range| range.start);
            self.search_marked_range = Some(insertion_start..insertion_start + new_text.len());
            if let Some(selected) = new_selected_range_utf16 {
                let relative_start = offset_from_utf16(new_text, selected.start);
                let relative_end = offset_from_utf16(new_text, selected.end).max(relative_start);
                self.search_cursor = insertion_start + relative_end;
            }
            window.notify_text_input_changed(&self.search_focus);
            cx.notify();
        }
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        if self.active_input_target(window) == Some(InputTarget::Editor) {
            return self.editor_bounds_for_range(range_utf16, bounds, window);
        }
        if self.active_input_target(window) == Some(InputTarget::Algorithm) {
            return self.algorithm_bounds_for_range(range_utf16, bounds);
        }
        if self.active_input_target(window) == Some(InputTarget::Snapshot) {
            return self.snapshot_bounds_for_range(range_utf16, bounds);
        }
        if self.active_input_target(window) == Some(InputTarget::Inspector) {
            return self.inspector_bounds_for_range(range_utf16, bounds);
        }
        if self.active_input_target(window) == Some(InputTarget::CanvasNote) {
            return self.canvas_note_bounds_for_range(range_utf16, bounds);
        }
        if self.active_input_target(window) == Some(InputTarget::Writing) {
            return self.writing_bounds_for_range(range_utf16, bounds);
        }
        if self.active_input_target(window) == Some(InputTarget::Mcp) {
            return self.mcp_bounds_for_range(range_utf16, bounds);
        }
        if self.active_input_target(window) == Some(InputTarget::Outline) {
            return self.outline_bounds_for_range(range_utf16, bounds);
        }
        let line = self.search_last_layout.as_ref()?;
        if line.text.as_ref() != self.search_query {
            return None;
        }
        let start = offset_from_utf16(&self.search_query, range_utf16.start);
        let end = offset_from_utf16(&self.search_query, range_utf16.end);
        Some(Bounds::from_corners(
            point(bounds.left() + line.x_for_index(start), bounds.top()),
            point(bounds.left() + line.x_for_index(end), bounds.bottom()),
        ))
    }

    fn character_index_for_point(
        &mut self,
        point: gpui::Point<Pixels>,
        window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        if self.active_input_target(window) == Some(InputTarget::Editor) {
            return self.editor_character_index_for_point(point, window);
        }
        if self.active_input_target(window) == Some(InputTarget::Algorithm) {
            return self.algorithm_character_index_for_point(point);
        }
        if self.active_input_target(window) == Some(InputTarget::Snapshot) {
            return self.snapshot_character_index_for_point(point);
        }
        if self.active_input_target(window) == Some(InputTarget::Inspector) {
            return self.inspector_character_index_for_point(point);
        }
        if self.active_input_target(window) == Some(InputTarget::CanvasNote) {
            return self.canvas_note_character_index_for_point(point);
        }
        if self.active_input_target(window) == Some(InputTarget::Writing) {
            return self.writing_character_index_for_point(point);
        }
        if self.active_input_target(window) == Some(InputTarget::Mcp) {
            return self.mcp_character_index_for_point(point);
        }
        if self.active_input_target(window) == Some(InputTarget::Outline) {
            return self.outline_character_index_for_point(point);
        }
        let line = self.search_last_layout.as_ref()?;
        let bounds = self.search_last_bounds?;
        let point = bounds.localize(&point)?;
        if line.text.as_ref() != self.search_query {
            return None;
        }
        let utf8_index = line.closest_index_for_x(point.x);
        Some(offset_to_utf16(&self.search_query, utf8_index))
    }

    fn text_length_utf16(&mut self, window: &mut Window, _cx: &mut Context<Self>) -> Option<usize> {
        match self.active_input_target(window) {
            Some(InputTarget::Editor) => {
                return self.editor.as_ref().map(|editor| editor.len_utf16());
            }
            Some(InputTarget::Algorithm) => {
                return Some(self.algorithm_text_length_utf16());
            }
            Some(InputTarget::Snapshot) => {
                return Some(self.snapshot_text_length_utf16());
            }
            Some(InputTarget::Inspector) => {
                return Some(self.inspector_text_length_utf16());
            }
            Some(InputTarget::CanvasNote) => {
                return Some(self.canvas_note_text_length_utf16());
            }
            Some(InputTarget::Writing) => {
                return Some(self.writing_text_length_utf16());
            }
            Some(InputTarget::Mcp) => {
                return Some(self.mcp_text_length_utf16());
            }
            Some(InputTarget::Outline) => {
                return Some(self.outline_text_length_utf16());
            }
            Some(InputTarget::Search) => {}
            None => return None,
        }
        self.search_open
            .then(|| self.search_query.encode_utf16().count())
    }

    fn set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.active_input_target(window) == Some(InputTarget::Editor) {
            self.editor_set_selected_text_range(range_utf16, window, cx);
            return;
        }
        if self.active_input_target(window) == Some(InputTarget::Algorithm) {
            self.algorithm_set_selected_text_range(range_utf16, window, cx);
            return;
        }
        if self.active_input_target(window) == Some(InputTarget::Snapshot) {
            self.snapshot_set_selected_text_range(range_utf16, window, cx);
            return;
        }
        if self.active_input_target(window) == Some(InputTarget::Inspector) {
            self.inspector_set_selected_text_range(range_utf16, window, cx);
            return;
        }
        if self.active_input_target(window) == Some(InputTarget::CanvasNote) {
            self.canvas_note_set_selected_text_range(range_utf16, window, cx);
            return;
        }
        if self.active_input_target(window) == Some(InputTarget::Writing) {
            self.writing_set_selected_text_range(range_utf16, window, cx);
            return;
        }
        if self.active_input_target(window) == Some(InputTarget::Mcp) {
            self.mcp_set_selected_text_range(range_utf16, window, cx);
            return;
        }
        if self.active_input_target(window) == Some(InputTarget::Outline) {
            self.outline_set_selected_text_range(range_utf16, window, cx);
            return;
        }
        if !self.search_open {
            return;
        }
        self.search_cursor = offset_from_utf16(&self.search_query, range_utf16.end);
        window.notify_text_selection_changed(&self.search_focus);
        cx.notify();
    }

    fn accepts_text_input(&self, window: &mut Window, _cx: &mut Context<Self>) -> bool {
        match self.active_input_target(window) {
            Some(InputTarget::Editor) => self.editor.is_some(),
            Some(InputTarget::Search) => self.search_open,
            Some(InputTarget::Algorithm) => self.algorithm_accepts_text_input(),
            Some(InputTarget::Snapshot) => self.snapshot_accepts_text_input(),
            Some(InputTarget::Inspector) => self.inspector_accepts_text_input(),
            Some(InputTarget::CanvasNote) => self.canvas_note_accepts_text_input(),
            Some(InputTarget::Writing) => self.writing_accepts_text_input(),
            Some(InputTarget::Mcp) => self.mcp_accepts_text_input(),
            Some(InputTarget::Outline) => self.outline_accepts_text_input(),
            None => false,
        }
    }
}
