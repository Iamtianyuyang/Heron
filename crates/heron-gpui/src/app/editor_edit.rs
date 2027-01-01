//! `app.rs` 拆出的编辑器增删改存。

use super::*;

impl HeronApp {
    pub(crate) fn start_editing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.guard_dirty_canvas_note("进入文件编辑") {
            cx.notify();
            return;
        }
        if self.guard_dirty_inspector("进入文件编辑") {
            cx.notify();
            return;
        }
        let target_line = match self.document.as_ref() {
            Some(document) if !document.is_pdf && document.error.is_none() => {
                document.line.max(1).saturating_sub(1) as usize
            }
            _ => return,
        };
        if self.editor.is_none() {
            self.status = Status {
                tone: Tone::Error,
                message: "编辑器尚未准备好，请重新打开文件".to_string(),
            };
            cx.notify();
            return;
        }
        self.end_editor_typing_group();
        self.discard_inspector_edit();
        self.canvas.active = false;
        self.canvas.return_pair = None;
        self.canvas.drag = None;
        let target_line = {
            let Some(editor) = self.editor.as_mut() else {
                return;
            };
            let target_line = target_line.min(editor.len_lines().saturating_sub(1));
            if self.component.is_none() {
                let _ = editor.set_selection(TextRange::cursor(Position {
                    line: target_line,
                    column: 0,
                }));
                self.editor_anchor = None;
            }
            target_line
        };
        self.editing = true;
        self.editor_typing_group = false;
        self.editor_focus_was_active = true;
        self.editor_marked_range = None;
        self.editor_selecting = false;
        if self.enter_source_editor(target_line, window, cx) {
            return;
        }
        self.ensure_editor_line_visible(target_line);
        window.focus(&self.editor_focus, cx);
        window.request_virtual_keyboard();
        window.notify_text_input_changed(&self.editor_focus);
        window.notify_text_selection_changed(&self.editor_focus);
        cx.notify();
    }

    pub(crate) fn stop_editing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.guard_file_composition(cx) {
            self.focus_source(window, cx);
            return;
        }
        if !self.standalone_source() && self.guard_source_draft(cx) {
            return;
        }
        if self.standalone_conflict() && !self.editor.as_ref().is_some_and(EditorDocument::dirty) {
            self.status = Status {
                tone: Tone::Warn,
                message: "文件状态待确认，请重新载入后再完成编辑".into(),
            };
            self.focus_source(window, cx);
            cx.notify();
            return;
        }
        if self.editor.as_ref().is_some_and(|editor| editor.dirty()) {
            if let Some(component) = &self.component {
                component.focus(window, cx);
            }
            self.status = Status {
                tone: Tone::Warn,
                message: "当前文件有未保存修改，请先保存（Ctrl+S）".to_string(),
            };
            cx.notify();
            return;
        }
        self.end_editor_typing_group();
        if self.reading_pair.is_some() {
            self.restore_paper_editor(cx);
            self.remember_pdf_choice(cx);
        }
        self.editing = false;
        self.editor_focus_was_active = false;
        self.editor_selecting = false;
        if self.component.is_none() {
            self.editor_anchor = None;
        }
        self.editor_marked_range = None;
        self.editor_reload = None;
        window.focus(&self.root_focus, cx);
        if matches!(
            self.status.tone,
            Tone::Info | Tone::PaperCancelled | Tone::Success | Tone::EditorSaved
        ) {
            self.status = Status::ready();
        }
        cx.notify();
    }

    pub(crate) fn sync_document_from_editor(&mut self, cx: &mut Context<Self>) {
        if self.reading_pair.is_some() {
            self.refresh_excerpt();
            return;
        }
        let Some(editor) = self.editor.as_ref() else {
            return;
        };
        let cursor_line = cursor_position_for(editor, self.editor_anchor).line + 1;
        if let Some(document) = &mut self.document {
            document.lines = editor::document_lines(editor);
            document.encoding = editor.encoding().name().to_owned();
            document.bytes = editor.byte_len();
            document.line = cursor_line as u32;
        }
        self.refresh_markdown_model();
        self.refresh_highlight();
        self.save_current_reading_position(false, cx);
    }

    pub(crate) fn save_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.guard_anchor_write(cx) {
            return;
        }
        self.editor_reload = None;
        if self.guard_file_composition(cx) {
            self.focus_source(window, cx);
            return;
        }
        if self.editor_error.is_some() && self.editor.as_ref().is_some_and(|editor| !editor.dirty())
        {
            self.status = Status {
                tone: Tone::Warn,
                message: "文件状态待确认，请重新载入后再保存".into(),
            };
            cx.notify();
            return;
        }
        let result = match self.editor.as_mut() {
            Some(editor) => editor.save(),
            None => return,
        };
        self.editor_typing_group = false;
        match result {
            Ok(_) => {
                if let Some(component) = &self.component {
                    component.checkpoint(cx);
                } else {
                    self.editor_anchor = None;
                }
                self.editor_error = None;
                self.editor_marked_range = None;
                self.remember_pdf_choice(cx);
                self.schedule_source_draft(cx);
                self.sync_document_from_editor(cx);
                self.reload_code_outline(cx);
                if self.search_open && self.search_mode == SearchMode::Symbols {
                    self.refresh_search(cx);
                }
                self.status = Status {
                    tone: Tone::EditorSaved,
                    message: match (&self.reading_pair, &self.document) {
                        (Some(pair), _) => format!("已保存 {}", pair.path),
                        (_, Some(doc)) => format!("已保存 {} · {} 字节", doc.path, doc.bytes),
                        _ => "已保存".to_string(),
                    },
                };
            }
            Err(error) => {
                let message = error.to_string();
                self.editor_error = Some(message.clone());
                self.status = Status {
                    tone: Tone::Error,
                    message,
                };
            }
        }
        cx.notify();
    }

    pub(crate) fn reload_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editor_reload = None;
        if self.guard_file_composition(cx) {
            self.focus_source(window, cx);
            return;
        }
        let result = match self.editor.as_mut() {
            Some(editor) => editor.reload(),
            None => return,
        };
        match result {
            Ok(()) => {
                self.editor_crlf = self
                    .editor
                    .as_ref()
                    .is_some_and(EditorDocument::contains_crlf);
                self.editor_typing_group = false;
                self.editor_error = None;
                self.editor_anchor = None;
                self.editor_marked_range = None;
                self.editor_selecting = false;
                self.editor_scroll.set_offset(point(px(0.), px(0.)));
                self.editor_syntax = editor::Syntax::default();
                if self.component.take().is_some() && !self.start_component(0, window, cx) {
                    self.focus_source(window, cx);
                }
                self.schedule_source_draft(cx);
                self.sync_document_from_editor(cx);
                self.remember_pdf_choice(cx);
                if let Some(document) = self.editable_document_mut() {
                    document.line = 1;
                }
                self.reload_code_outline(cx);
                if self.search_open && self.search_mode == SearchMode::Symbols {
                    self.refresh_search(cx);
                }
                self.status = Status {
                    tone: Tone::Info,
                    message: "已重新载入文件".to_string(),
                };
            }
            Err(error) => {
                let message = error.to_string();
                self.editor_error = Some(message.clone());
                self.status = Status {
                    tone: Tone::Error,
                    message,
                };
            }
        }
        cx.notify();
    }

    pub(crate) fn start_editing_action(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.standalone_source() && self.guard_source_draft(cx) {
            return;
        }
        if self.reading_pair.is_some() {
            self.restore_paper_editor(cx);
        }
        self.start_editing(window, cx);
    }

    pub(crate) fn stop_editing_action(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stop_editing(window, cx);
    }

    pub(crate) fn save_editor_action(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.save_editor(window, cx);
        if let Some(component) = &self.component {
            component.focus(window, cx);
        }
    }

    pub(crate) fn set_editor_cursor(
        &mut self,
        target: Position,
        extend: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.end_editor_typing_group();
        let Some(editor) = self.editor.as_ref() else {
            return;
        };
        let current = cursor_position_for(editor, self.editor_anchor);
        let anchor = if extend {
            Some(self.editor_anchor.unwrap_or(current))
        } else {
            None
        };
        let range = if let Some(anchor) = anchor {
            if anchor <= target {
                TextRange {
                    start: anchor,
                    end: target,
                }
            } else {
                TextRange {
                    start: target,
                    end: anchor,
                }
            }
        } else {
            TextRange::cursor(target)
        };
        let selected = self
            .editor
            .as_mut()
            .is_some_and(|editor| editor.set_selection(range).is_ok());
        if !selected {
            return;
        }
        self.editor_anchor = anchor;
        if let Some(document) = self.editable_document_mut() {
            document.line = target.line.saturating_add(1) as u32;
        }
        self.ensure_editor_line_visible(target.line);
        window.notify_text_selection_changed(&self.editor_focus);
        cx.notify();
    }

    pub(crate) fn move_editor_horizontal(
        &mut self,
        delta: isize,
        extend: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(editor) = self.editor.as_ref() else {
            return;
        };
        let selection = editor.selection();
        if !extend && selection.start != selection.end {
            let target = if delta < 0 {
                selection.start
            } else {
                selection.end
            };
            self.editor_anchor = None;
            self.set_editor_cursor(target, false, window, cx);
            return;
        }
        let cursor = cursor_position_for(editor, self.editor_anchor);
        let target = if delta < 0 {
            if cursor.column > 0 {
                Position {
                    line: cursor.line,
                    column: cursor.column - 1,
                }
            } else if cursor.line > 0 {
                Position {
                    line: cursor.line - 1,
                    column: editor_line_char_len(editor, cursor.line - 1),
                }
            } else {
                cursor
            }
        } else {
            let line_len = editor_line_char_len(editor, cursor.line);
            if cursor.column < line_len {
                Position {
                    line: cursor.line,
                    column: cursor.column + 1,
                }
            } else if cursor.line + 1 < editor.len_lines() {
                Position {
                    line: cursor.line + 1,
                    column: 0,
                }
            } else {
                cursor
            }
        };
        self.set_editor_cursor(target, extend, window, cx);
    }

    pub(crate) fn move_editor_word(
        &mut self,
        direction: isize,
        extend: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(editor) = self.editor.as_ref() else {
            return;
        };
        let cursor = cursor_position_for(editor, self.editor_anchor);
        let line = editor.line_text(cursor.line).unwrap_or_default();
        let chars: Vec<char> = line.chars().collect();
        let mut column = cursor.column.min(chars.len());
        let mut target = cursor;
        if direction < 0 {
            if column == 0 {
                if cursor.line > 0 {
                    target = Position {
                        line: cursor.line - 1,
                        column: editor_line_char_len(editor, cursor.line - 1),
                    };
                }
            } else {
                while column > 0 && chars[column - 1].is_whitespace() {
                    column -= 1;
                }
                while column > 0 && is_word_char(chars[column - 1]) {
                    column -= 1;
                }
                target = Position {
                    line: cursor.line,
                    column,
                };
            }
        } else if column >= chars.len() {
            if cursor.line + 1 < editor.len_lines() {
                target = Position {
                    line: cursor.line + 1,
                    column: 0,
                };
            }
        } else {
            while column < chars.len() && chars[column].is_whitespace() {
                column += 1;
            }
            while column < chars.len() && is_word_char(chars[column]) {
                column += 1;
            }
            target = Position {
                line: cursor.line,
                column,
            };
        }
        self.set_editor_cursor(target, extend, window, cx);
    }

    pub(crate) fn move_editor_vertical(
        &mut self,
        delta: isize,
        extend: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(editor) = self.editor.as_ref() else {
            return;
        };
        let cursor = cursor_position_for(editor, self.editor_anchor);
        let row = self.editor_wrap.row_for(cursor);
        let target = row.saturating_add_signed(delta).min(
            self.editor_wrap
                .row_count(editor.len_lines())
                .saturating_sub(1),
        );
        let start = self.editor_wrap.row(row);
        let destination = self.editor_wrap.row(target);
        let Some(text) = editor.line_text(destination.start.line) else {
            return;
        };
        let column = cursor.column.saturating_sub(start.start.column);
        let position = destination.position(column, destination.text(&text).chars().count());
        self.set_editor_cursor(position, extend, window, cx);
    }

    pub(crate) fn move_editor_page(
        &mut self,
        direction: isize,
        extend: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let viewport = self.editor_scroll.bounds();
        let height = if viewport.size.height > px(0.) {
            viewport.size.height
        } else {
            px(520.)
        };
        let rows = ((height / px(self.editor_wrap.row_height())).floor() as isize).max(1) - 1;
        self.move_editor_vertical(rows.max(1) * direction, extend, window, cx);
    }

    pub(crate) fn move_editor_line_edge(
        &mut self,
        end: bool,
        document_edge: bool,
        extend: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(editor) = self.editor.as_ref() else {
            return;
        };
        let cursor = cursor_position_for(editor, self.editor_anchor);
        let target = if document_edge {
            if end {
                let line = editor.len_lines().saturating_sub(1);
                Position {
                    line,
                    column: editor_line_char_len(editor, line),
                }
            } else {
                Position::default()
            }
        } else {
            Position {
                line: cursor.line,
                column: if end {
                    editor_line_char_len(editor, cursor.line)
                } else {
                    0
                },
            }
        };
        self.set_editor_cursor(target, extend, window, cx);
    }

    pub(crate) fn replace_editor_utf16(
        &mut self,
        range: Range<usize>,
        replacement: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(component) = &self.component {
            let text = normalize_line_endings(replacement, false);
            component.state.update(cx, |state, cx| {
                state.replace_text_in_range(Some(range), &text, window, cx)
            });
            return;
        }
        self.end_editor_typing_group();
        let replacement = normalize_line_endings(replacement, self.editor_crlf);
        let result = match self.editor.as_mut() {
            Some(editor) => editor.replace_utf16(range, &replacement),
            None => return,
        };
        match result {
            Ok(()) => {
                let line = self
                    .editor
                    .as_ref()
                    .map(|editor| editor.selection().end.line)
                    .unwrap_or(0);
                self.editor_anchor = None;
                self.editor_marked_range = None;
                if let Some(document) = self.editable_document_mut() {
                    document.line = line.saturating_add(1) as u32;
                }
                self.source_edited(cx);
                self.ensure_editor_line_visible(line);
                window.notify_text_input_changed(&self.editor_focus);
                window.notify_text_selection_changed(&self.editor_focus);
                cx.notify();
            }
            Err(error) => {
                self.editor_error = Some(error.to_string());
                self.status = Status {
                    tone: Tone::Error,
                    message: error.to_string(),
                };
                cx.notify();
            }
        }
    }

    pub(crate) fn insert_editor_text(
        &mut self,
        replacement: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(range) = self
            .editor
            .as_ref()
            .and_then(|editor| editor.selection_utf16().ok())
        else {
            return;
        };
        self.replace_editor_utf16(range, replacement, window, cx);
    }

    pub(crate) fn insert_editor_newline(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let replacement = if self.editor_crlf { "\r\n" } else { "\n" };
        self.insert_editor_text(replacement, window, cx);
    }

    pub(crate) fn delete_editor_backward(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.editor.as_ref() else {
            return;
        };
        let selection = editor.selection();
        let range = if selection.start != selection.end {
            editor.selection_utf16().ok()
        } else {
            let cursor = cursor_position_for(editor, self.editor_anchor);
            let previous = if cursor.column > 0 {
                Position {
                    line: cursor.line,
                    column: cursor.column - 1,
                }
            } else if cursor.line > 0 {
                Position {
                    line: cursor.line - 1,
                    column: editor_line_char_len(editor, cursor.line - 1),
                }
            } else {
                return;
            };
            match (
                editor.utf16_offset_at(previous),
                editor.utf16_offset_at(cursor),
            ) {
                (Ok(start), Ok(end)) => Some(start..end),
                _ => None,
            }
        };
        if let Some(range) = range {
            if range.start < range.end {
                self.replace_editor_utf16(range, "", window, cx);
            }
        }
    }

    pub(crate) fn delete_editor_forward(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.editor.as_ref() else {
            return;
        };
        let selection = editor.selection();
        let range = if selection.start != selection.end {
            editor.selection_utf16().ok()
        } else {
            let cursor = cursor_position_for(editor, self.editor_anchor);
            let line_len = editor_line_char_len(editor, cursor.line);
            let next = if cursor.column < line_len {
                Position {
                    line: cursor.line,
                    column: cursor.column + 1,
                }
            } else if cursor.line + 1 < editor.len_lines() {
                Position {
                    line: cursor.line + 1,
                    column: 0,
                }
            } else {
                return;
            };
            match (editor.utf16_offset_at(cursor), editor.utf16_offset_at(next)) {
                (Ok(start), Ok(end)) => Some(start..end),
                _ => None,
            }
        };
        if let Some(range) = range {
            if range.start < range.end {
                self.replace_editor_utf16(range, "", window, cx);
            }
        }
    }

    pub(crate) fn undo_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.end_editor_typing_group();
        let result = match self.editor.as_mut() {
            Some(editor) => editor.undo(),
            None => return,
        };
        match result {
            Ok(true) => {
                let line = self
                    .editor
                    .as_ref()
                    .map(|editor| editor.selection().end.line)
                    .unwrap_or(0);
                self.editor_anchor = None;
                self.editor_marked_range = None;
                self.source_edited(cx);
                self.ensure_editor_line_visible(line);
                window.notify_text_input_changed(&self.editor_focus);
                window.notify_text_selection_changed(&self.editor_focus);
                self.status = Status {
                    tone: Tone::Success,
                    message: "已撤销编辑".to_string(),
                };
                cx.notify();
            }
            Ok(false) => {}
            Err(error) => {
                self.editor_error = Some(error.to_string());
                self.status = Status {
                    tone: Tone::Error,
                    message: error.to_string(),
                };
                cx.notify();
            }
        }
    }

    pub(crate) fn redo_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.end_editor_typing_group();
        let result = match self.editor.as_mut() {
            Some(editor) => editor.redo(),
            None => return,
        };
        match result {
            Ok(true) => {
                let line = self
                    .editor
                    .as_ref()
                    .map(|editor| editor.selection().end.line)
                    .unwrap_or(0);
                self.editor_anchor = None;
                self.editor_marked_range = None;
                self.source_edited(cx);
                self.ensure_editor_line_visible(line);
                window.notify_text_input_changed(&self.editor_focus);
                window.notify_text_selection_changed(&self.editor_focus);
                self.status = Status {
                    tone: Tone::Success,
                    message: "已重做编辑".to_string(),
                };
                cx.notify();
            }
            Ok(false) => {}
            Err(error) => {
                self.editor_error = Some(error.to_string());
                self.status = Status {
                    tone: Tone::Error,
                    message: error.to_string(),
                };
                cx.notify();
            }
        }
    }

    pub(crate) fn select_all_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.end_editor_typing_group();
        let Some(editor) = self.editor.as_ref() else {
            return;
        };
        let len = editor.len_utf16();
        let selected = self
            .editor
            .as_mut()
            .is_some_and(|editor| editor.set_selection_utf16(0..len).is_ok());
        if selected {
            self.editor_anchor = Some(Position::default());
            window.notify_text_selection_changed(&self.editor_focus);
            cx.notify();
        }
    }

    pub(crate) fn copy_editor(&mut self, cx: &mut Context<Self>) {
        if let Some(editor) = self.editor.as_ref() {
            if let Ok(text) = editor.selected_text() {
                if !text.is_empty() {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
                }
            }
        }
    }

    pub(crate) fn cut_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let selected = self
            .editor
            .as_ref()
            .and_then(|editor| editor.selected_text().ok().filter(|text| !text.is_empty()));
        if let Some(text) = selected {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
            self.delete_editor_forward(window, cx);
        }
    }

    pub(crate) fn paste_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            let Some(range) = self
                .editor
                .as_ref()
                .and_then(|editor| editor.selection_utf16().ok())
            else {
                return;
            };
            self.replace_editor_utf16(range, &text, window, cx);
        }
    }
}
