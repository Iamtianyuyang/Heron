//! `app.rs` 拆出的编辑器输入法范围。

use super::*;

impl HeronApp {
    pub(crate) fn active_input_target(&self, window: &Window) -> Option<InputTarget> {
        if self.research_copy_open() {
            return (self.editing_checkpoint()
                && self.snapshot_ui.active_field.is_some()
                && self.snapshot_focus.is_focused(window))
            .then_some(InputTarget::Snapshot);
        }
        if self.search_open {
            return Some(InputTarget::Search);
        }
        if self.mcp_ui.open
            && self.mcp_ui.field.active.is_some()
            && self.mcp_focus.is_focused(window)
        {
            return Some(InputTarget::Mcp);
        }
        if self.code_outline.filter_active && self.outline_focus.is_focused(window) {
            return Some(InputTarget::Outline);
        }
        match self.center_view {
            CenterView::Document => {
                if self.canvas.note_edit.is_some() && self.canvas_focus.is_focused(window) {
                    return Some(InputTarget::CanvasNote);
                }
                if self.inspector_edit.is_some() && self.inspector_focus.is_focused(window) {
                    return Some(InputTarget::Inspector);
                }
                if self.pdf_text.focus.is_focused(window) {
                    return None;
                }
                if self.editing && self.editor.is_some() && self.component.is_none() {
                    return Some(InputTarget::Editor);
                }
            }
            CenterView::Algorithms => {
                if self.algorithm_ui.search_active && self.algorithm_focus.is_focused(window) {
                    return Some(InputTarget::Algorithm);
                }
            }
            CenterView::Snapshots => {
                if self.snapshot_ui.active_field.is_some() && self.snapshot_focus.is_focused(window)
                {
                    return Some(InputTarget::Snapshot);
                }
            }
            CenterView::Writing => {
                if self.writing_ui.active_field.is_some() && self.writing_focus().is_focused(window)
                {
                    return Some(InputTarget::Writing);
                }
                if self.editing && self.editor.is_some() && !self.writing_ui.preview_open {
                    return Some(InputTarget::Editor);
                }
            }
            // 设置页只有开关与按钮，没有可输入的文本域。
            CenterView::Settings => {}
        }
        None
    }

    pub(crate) fn editor_text_for_range(
        &self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
    ) -> Option<String> {
        let editor = self.editor.as_ref()?;
        let len = editor.len_utf16();
        let start = range_utf16.start.min(len);
        let end = range_utf16.end.clamp(start, len);
        actual_range.replace(start..end);
        editor.slice_utf16(start..end).ok()
    }

    pub(crate) fn editor_selection_for_input(&self) -> Option<UTF16Selection> {
        let editor = self.editor.as_ref()?;
        let range = editor.selection_utf16().ok()?;
        let cursor = editor
            .utf16_offset_at(cursor_position_for(editor, self.editor_anchor))
            .ok()?;
        Some(UTF16Selection {
            reversed: cursor == range.start && range.start != range.end,
            range,
        })
    }

    pub(crate) fn editor_unmark(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.end_editor_typing_group();
        let had_mark = self.editor_marked_range.take().is_some();
        let ended_group = self
            .editor
            .as_mut()
            .is_some_and(|editor| editor.is_group_active() && editor.end_group().is_ok());
        if had_mark || ended_group {
            self.schedule_source_draft(cx);
            window.notify_text_input_changed(&self.editor_focus);
            cx.notify();
        }
    }

    pub(crate) fn editor_replace_input_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let selection_range = self
            .editor
            .as_ref()
            .and_then(|editor| editor.selection_utf16().ok());
        let was_composing = self.editor_marked_range.is_some();
        let range = if let Some(range) = range_utf16 {
            Some(range)
        } else if was_composing {
            self.editor_marked_range.take()
        } else {
            selection_range
        };
        let Some(range) = range else {
            return;
        };
        let replacement = normalize_line_endings(new_text, self.editor_crlf);
        let empty_insert = range.start == range.end && !replacement.is_empty();
        let single_line = !replacement.contains('\n');
        let whitespace_only =
            !replacement.is_empty() && replacement.chars().all(char::is_whitespace);
        let coalesce = !was_composing && empty_insert && single_line;
        if !coalesce {
            self.end_editor_typing_group();
        }
        let result = match self.editor.as_mut() {
            Some(editor) => {
                if coalesce {
                    if !self.editor_typing_group {
                        let _ = editor.begin_group();
                        self.editor_typing_group = true;
                    }
                    let result = editor.replace_utf16(range, &replacement);
                    if whitespace_only {
                        if editor.is_group_active() {
                            let _ = editor.end_group();
                        }
                        self.editor_typing_group = false;
                    }
                    result
                } else {
                    let had_active_group = editor.is_group_active();
                    if !had_active_group {
                        let _ = editor.begin_group();
                    }
                    let result = editor.replace_utf16(range, &replacement);
                    if editor.is_group_active() {
                        let _ = editor.end_group();
                    }
                    self.editor_typing_group = false;
                    result
                }
            }
            None => return,
        };
        self.editor_anchor = None;
        self.editor_marked_range = None;
        match result {
            Ok(()) => {
                let line = self
                    .editor
                    .as_ref()
                    .map(|editor| editor.selection().end.line)
                    .unwrap_or(0);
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
                if self.editor_typing_group {
                    if let Some(editor) = self.editor.as_mut() {
                        if editor.is_group_active() {
                            let _ = editor.end_group();
                        }
                    }
                    self.editor_typing_group = false;
                }
                self.editor_error = Some(error.to_string());
                self.status = Status {
                    tone: Tone::Error,
                    message: error.to_string(),
                };
                cx.notify();
            }
        }
    }

    pub(crate) fn editor_replace_and_mark_input_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.editor_marked_range.is_none() {
            self.end_editor_typing_group();
        }
        let selection_range = self
            .editor
            .as_ref()
            .and_then(|editor| editor.selection_utf16().ok());
        let range = if let Some(range) = range_utf16 {
            Some(range)
        } else if self.editor_marked_range.is_some() {
            self.editor_marked_range.take()
        } else {
            selection_range
        };
        let Some(range) = range else {
            return;
        };
        let replacement = normalize_line_endings(new_text, self.editor_crlf);
        let replacement_utf16 = replacement.encode_utf16().count();
        let result = match self.editor.as_mut() {
            Some(editor) => {
                if !editor.is_group_active() {
                    let _ = editor.begin_group();
                }
                editor.replace_utf16(range.clone(), &replacement)
            }
            None => return,
        };
        match result {
            Ok(()) => {
                if new_text.is_empty() {
                    self.editor_typing_group = false;
                    self.editor_marked_range = None;
                    if let Some(editor) = self.editor.as_mut() {
                        let _ = editor.end_group();
                    }
                    self.editor_anchor = None;
                } else {
                    let insertion_start = range.start;
                    self.editor_marked_range =
                        Some(insertion_start..insertion_start + replacement_utf16);
                    if let Some(selected) = new_selected_range_utf16 {
                        let start = insertion_start + selected.start.min(replacement_utf16);
                        let end = insertion_start
                            + selected
                                .end
                                .min(replacement_utf16)
                                .max(selected.start.min(replacement_utf16));
                        if let Some(editor) = self.editor.as_mut() {
                            let _ = editor.set_selection_utf16(start..end);
                        }
                    }
                    self.editor_anchor = None;
                }
                let line = self
                    .editor
                    .as_ref()
                    .map(|editor| editor.selection().end.line)
                    .unwrap_or(0);
                self.source_edited(cx);
                self.ensure_editor_line_visible(line);
                window.notify_text_input_changed(&self.editor_focus);
                window.notify_text_selection_changed(&self.editor_focus);
                cx.notify();
            }
            Err(error) => {
                if let Some(editor) = self.editor.as_mut() {
                    if editor.is_group_active() {
                        let _ = editor.end_group();
                    }
                }
                self.editor_marked_range = None;
                self.editor_error = Some(error.to_string());
                self.status = Status {
                    tone: Tone::Error,
                    message: error.to_string(),
                };
                cx.notify();
            }
        }
    }

    pub(crate) fn editor_bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        window: &mut Window,
    ) -> Option<Bounds<Pixels>> {
        let editor = self.editor.as_ref()?;
        let start_position = editor.position_at_utf16(range_utf16.start)?;
        let end_position = editor
            .position_at_utf16(range_utf16.end)
            .unwrap_or(start_position);
        let index = self.editor_wrap.row_for(start_position);
        let row = self.editor_wrap.row(index);
        let layout = self
            .editor_visible_layouts
            .iter()
            .find(|(visible_row, _)| *visible_row == index)
            .map(|(_, layout)| layout)?;
        let start_byte =
            byte_index_for_column(&layout.text, start_position.column - row.start.column);
        let end_byte = if end_position.line == start_position.line {
            byte_index_for_column(
                &layout.text,
                end_position.column.saturating_sub(row.start.column),
            )
        } else {
            layout.text.len()
        };
        let origin = bounds.left() + px(tokens::CODE_GUTTER) + row.indent;
        let x_start = origin + layout.x_for_index(start_byte);
        let x_end = origin + layout.x_for_index(end_byte);
        let scroll_top = -self.editor_scroll.offset().y;
        let y = bounds.top()
            + px(tokens::CODE_TOP_PAD + index as f32 * self.editor_wrap.row_height())
            - scroll_top;
        let _ = window;
        Some(Bounds::from_corners(
            point(x_start, y),
            point(
                x_end.max(x_start + px(1.)),
                y + px(self.editor_wrap.row_height() - 2.),
            ),
        ))
    }

    pub(crate) fn editor_character_index_for_point(
        &mut self,
        position: gpui::Point<Pixels>,
        _window: &mut Window,
    ) -> Option<usize> {
        let cursor = self.editor_position_for_window_point(position)?;
        self.editor.as_ref()?.utf16_offset_at(cursor).ok()
    }

    pub(crate) fn editor_set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let len = self
            .editor
            .as_ref()
            .map(|editor| editor.len_utf16())
            .unwrap_or(0);
        let start = range_utf16.start.min(len);
        let end = range_utf16.end.clamp(start, len);
        let selected = self
            .editor
            .as_mut()
            .is_some_and(|editor| editor.set_selection_utf16(start..end).is_ok());
        if selected {
            self.editor_anchor = None;
            window.notify_text_selection_changed(&self.editor_focus);
            cx.notify();
        }
    }
}
