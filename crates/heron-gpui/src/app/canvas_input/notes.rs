use super::*;

impl HeronApp {
    pub(in crate::app) fn canvas_note_selection_bytes(&self, text: &str) -> Option<Range<usize>> {
        let cursor = clamp_canvas_byte(text, self.canvas.note_cursor);
        let anchor = self
            .canvas
            .note_anchor
            .map(|anchor| clamp_canvas_byte(text, anchor))?;
        (anchor != cursor).then(|| anchor.min(cursor)..anchor.max(cursor))
    }

    pub(in crate::app) fn push_canvas_note_history(&mut self, typing: bool) {
        let Some(text) = self.canvas.note_edit.as_ref().map(|edit| edit.text.clone()) else {
            return;
        };
        let index = self
            .canvas
            .note_history_index
            .min(self.canvas.note_history.len().saturating_sub(1));
        if self.canvas.note_history.get(index) == Some(&text) {
            return;
        }
        if typing && self.canvas.note_typing_group {
            if let Some(slot) = self.canvas.note_history.get_mut(index) {
                *slot = text;
                self.canvas.note_history.truncate(index + 1);
                self.canvas.note_history_index = index;
                return;
            }
        }
        self.canvas.note_history.truncate(index + 1);
        self.canvas.note_history.push(text);
        if self.canvas.note_history.len() > CANVAS_NOTE_HISTORY_LIMIT {
            let excess = self.canvas.note_history.len() - CANVAS_NOTE_HISTORY_LIMIT;
            self.canvas.note_history.drain(0..excess);
        }
        self.canvas.note_history_index = self.canvas.note_history.len().saturating_sub(1);
        self.canvas.note_typing_group = typing;
    }

    pub(in crate::app) fn set_canvas_note_text(
        &mut self,
        text: String,
        cursor: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let target = self
            .canvas
            .note_edit
            .as_ref()
            .map(|edit| edit.target.clone());
        let Some(target) = target else {
            return;
        };
        let error = canvas_note_limit_error(&target, &text);
        if let Some(edit) = self.canvas.note_edit.as_mut() {
            edit.text = text;
            edit.error = error;
            edit.confirm_cancel = false;
        }
        self.canvas.note_cursor = cursor;
        self.canvas.note_anchor = None;
        self.canvas.note_marked_range = None;
        self.canvas.note_follow_cursor = true;
        window.notify_text_input_changed(&self.canvas_focus);
        window.notify_text_selection_changed(&self.canvas_focus);
        cx.notify();
    }

    #[allow(clippy::too_many_arguments)] // debt: 参数聚合后再去掉
    pub(in crate::app) fn apply_canvas_note_range(
        &mut self,
        start: usize,
        end: usize,
        replacement: &str,
        record_history: bool,
        typing: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (usize, usize) {
        let Some(current) = self.canvas.note_edit.as_ref().map(|edit| edit.text.clone()) else {
            return (0, 0);
        };
        let start = clamp_canvas_byte(&current, start);
        let end = clamp_canvas_byte(&current, end).max(start);
        let replacement = normalize_canvas_text(replacement);
        let mut next = current;
        next.replace_range(start..end, &replacement);
        let inserted_end = start + replacement.len();
        self.set_canvas_note_text(next, inserted_end, window, cx);
        if record_history {
            self.push_canvas_note_history(typing);
        }
        (start, inserted_end)
    }

    pub(in crate::app) fn canvas_note_undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.canvas.note_edit.is_none() || self.canvas.note_history_index == 0 {
            return;
        }
        self.canvas.note_history_index -= 1;
        self.canvas.note_typing_group = false;
        let Some(text) = self
            .canvas
            .note_history
            .get(self.canvas.note_history_index)
            .cloned()
        else {
            return;
        };
        let cursor = text.len();
        self.set_canvas_note_text(text, cursor, window, cx);
    }

    pub(in crate::app) fn canvas_note_redo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.canvas.note_edit.is_none()
            || self.canvas.note_history_index + 1 >= self.canvas.note_history.len()
        {
            return;
        }
        self.canvas.note_history_index += 1;
        self.canvas.note_typing_group = false;
        let Some(text) = self
            .canvas
            .note_history
            .get(self.canvas.note_history_index)
            .cloned()
        else {
            return;
        };
        let cursor = text.len();
        self.set_canvas_note_text(text, cursor, window, cx);
    }

    pub(in crate::app) fn move_canvas_note_cursor(
        &mut self,
        target: usize,
        extend: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(text) = self.canvas.note_edit.as_ref().map(|edit| edit.text.clone()) else {
            return;
        };
        let new_cursor = clamp_canvas_byte(&text, target);
        if extend {
            if self.canvas.note_anchor.is_none() {
                self.canvas.note_anchor = Some(clamp_canvas_byte(&text, self.canvas.note_cursor));
            }
        } else {
            self.canvas.note_anchor = None;
        }
        self.canvas.note_cursor = new_cursor;
        self.canvas.note_marked_range = None;
        self.canvas.note_typing_group = false;
        self.canvas.note_follow_cursor = true;
        window.notify_text_selection_changed(&self.canvas_focus);
        cx.notify();
    }

    pub(in crate::app) fn move_canvas_note_vertical(
        &mut self,
        down: bool,
        extend: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(text) = self.canvas.note_edit.as_ref().map(|edit| edit.text.clone()) else {
            return;
        };
        let cursor = clamp_canvas_byte(&text, self.canvas.note_cursor);
        let layout = &self.canvas.note_layout;
        let target = if layout.is_empty() {
            if down {
                text.len()
            } else {
                0
            }
        } else {
            let current = layout
                .iter()
                .min_by(|left, right| {
                    let left_delta = (left.byte as isize - cursor as isize).abs();
                    let right_delta = (right.byte as isize - cursor as isize).abs();
                    left_delta
                        .cmp(&right_delta)
                        .then_with(|| left.x.total_cmp(&right.x))
                })
                .copied();
            let Some(current) = current else {
                return;
            };
            let target_y = current.y
                + if down {
                    current.line_height
                } else {
                    -current.line_height
                };
            let candidates: Vec<_> = layout
                .iter()
                .filter(|position| (position.y - target_y).abs() < current.line_height * 0.55)
                .collect();
            if candidates.is_empty() {
                if down {
                    text.len()
                } else {
                    0
                }
            } else {
                candidates
                    .iter()
                    .min_by(|left, right| {
                        let left_distance =
                            (left.x - current.x).abs() + (left.y - target_y).abs() * 0.25;
                        let right_distance =
                            (right.x - current.x).abs() + (right.y - target_y).abs() * 0.25;
                        left_distance.total_cmp(&right_distance)
                    })
                    .map_or(cursor, |position| position.byte)
            }
        };
        self.move_canvas_note_cursor(target, extend, window, cx);
    }

    pub(in crate::app) fn on_canvas_note_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.canvas.note_edit.is_none() {
            return false;
        }
        let key = event.keystroke.key.to_ascii_lowercase();
        let modifiers = event.keystroke.modifiers;
        if self.canvas.note_marked_range.is_some() && !matches!(key.as_str(), "escape" | "enter") {
            return false;
        }
        let secondary = if cx.platform_info().is_mac() {
            modifiers.platform
        } else {
            modifiers.control
        };
        if secondary && key == "enter" {
            self.commit_canvas_note_edit(Some(window), cx);
            return true;
        }
        if secondary && key == "s" {
            self.commit_canvas_note_edit(Some(window), cx);
            return true;
        }
        if key == "escape" {
            let needs_confirm = self.canvas.note_edit.as_ref().is_some_and(|edit| {
                matches!(edit.target, CanvasNoteTarget::Sticky { .. })
                    && edit.is_dirty()
                    && !edit.text.trim().is_empty()
                    && !edit.confirm_cancel
            });
            if needs_confirm {
                if let Some(edit) = self.canvas.note_edit.as_mut() {
                    edit.confirm_cancel = true;
                }
                self.status = Status {
                    tone: Tone::Warn,
                    message: "便签还没有保存。再按一次 Esc 放弃修改，或 Ctrl+S 保存。".into(),
                };
                cx.notify();
                return true;
            }
            self.cancel_canvas_note_edit(Some(window), cx);
            return true;
        }
        if secondary && key == "a" {
            let Some(text) = self.canvas.note_edit.as_ref().map(|edit| edit.text.clone()) else {
                return false;
            };
            self.canvas.note_anchor = Some(0);
            self.canvas.note_cursor = text.len();
            self.canvas.note_marked_range = None;
            self.canvas.note_typing_group = false;
            self.canvas.note_follow_cursor = true;
            window.notify_text_selection_changed(&self.canvas_focus);
            cx.notify();
            return true;
        }
        if secondary && matches!(key.as_str(), "c" | "x" | "v") {
            let Some(text) = self.canvas.note_edit.as_ref().map(|edit| edit.text.clone()) else {
                return false;
            };
            let selection = self.canvas_note_selection_bytes(&text);
            match key.as_str() {
                "c" => {
                    if let Some(range) = selection {
                        if let Some(selected) = text.get(range) {
                            cx.write_to_clipboard(ClipboardItem::new_string(selected.to_string()));
                        }
                    }
                }
                "x" => {
                    if let Some(range) = selection {
                        self.apply_canvas_note_range(
                            range.start,
                            range.end,
                            "",
                            true,
                            false,
                            window,
                            cx,
                        );
                    }
                }
                "v" => {
                    if let Some(pasted) = cx.read_from_clipboard().and_then(|item| item.text()) {
                        let (start, end) = selection.map_or_else(
                            || {
                                let cursor = clamp_canvas_byte(&text, self.canvas.note_cursor);
                                (cursor, cursor)
                            },
                            |range| (range.start, range.end),
                        );
                        self.apply_canvas_note_range(start, end, &pasted, true, false, window, cx);
                    }
                }
                _ => {}
            }
            return true;
        }
        if secondary && key == "z" {
            if modifiers.shift {
                self.canvas_note_redo(window, cx);
            } else {
                self.canvas_note_undo(window, cx);
            }
            return true;
        }
        if secondary && key == "y" {
            self.canvas_note_redo(window, cx);
            return true;
        }
        let Some(text) = self.canvas.note_edit.as_ref().map(|edit| edit.text.clone()) else {
            return false;
        };
        let cursor = clamp_canvas_byte(&text, self.canvas.note_cursor);
        let selection = self.canvas_note_selection_bytes(&text);
        let extend = modifiers.shift;
        match key.as_str() {
            "left" => {
                let target = selection.map_or_else(
                    || previous_char_boundary(&text, cursor),
                    |range| range.start,
                );
                self.move_canvas_note_cursor(target, extend, window, cx);
                true
            }
            "right" => {
                let target =
                    selection.map_or_else(|| next_char_boundary(&text, cursor), |range| range.end);
                self.move_canvas_note_cursor(target, extend, window, cx);
                true
            }
            "up" => {
                self.move_canvas_note_vertical(false, extend, window, cx);
                true
            }
            "down" => {
                self.move_canvas_note_vertical(true, extend, window, cx);
                true
            }
            "home" => {
                let target = text[..cursor].rfind('\n').map_or(0, |index| index + 1);
                self.move_canvas_note_cursor(target, extend, window, cx);
                true
            }
            "end" => {
                let target = text[cursor..]
                    .find('\n')
                    .map_or(text.len(), |index| cursor + index);
                self.move_canvas_note_cursor(target, extend, window, cx);
                true
            }
            "enter" => {
                let (start, end) =
                    selection.map_or((cursor, cursor), |range| (range.start, range.end));
                self.apply_canvas_note_range(start, end, "\n", true, false, window, cx);
                true
            }
            "backspace" => {
                if let Some(range) = selection {
                    self.apply_canvas_note_range(
                        range.start,
                        range.end,
                        "",
                        true,
                        false,
                        window,
                        cx,
                    );
                } else if cursor > 0 {
                    let previous = previous_char_boundary(&text, cursor);
                    self.apply_canvas_note_range(previous, cursor, "", true, false, window, cx);
                }
                true
            }
            "delete" => {
                if let Some(range) = selection {
                    self.apply_canvas_note_range(
                        range.start,
                        range.end,
                        "",
                        true,
                        false,
                        window,
                        cx,
                    );
                } else if cursor < text.len() {
                    let next = next_char_boundary(&text, cursor);
                    self.apply_canvas_note_range(cursor, next, "", true, false, window, cx);
                }
                true
            }
            "tab" => {
                let (start, end) =
                    selection.map_or((cursor, cursor), |range| (range.start, range.end));
                self.apply_canvas_note_range(start, end, "  ", true, false, window, cx);
                true
            }
            _ => modifiers.control || modifiers.platform || modifiers.alt,
        }
    }

    pub(in crate::app) fn canvas_note_byte_for_window_point(
        &self,
        point: gpui::Point<gpui::Pixels>,
    ) -> Option<usize> {
        let text = self.canvas.note_edit.as_ref()?.text.as_str();
        let bounds = self.canvas.note_last_bounds?;
        let local = bounds.localize(&point)?;
        let byte = nearest_glyph_position(
            &self.canvas.note_layout,
            CanvasPoint::new(
                f32::from(local.x),
                f32::from(local.y) + self.canvas.note_scroll_y,
            ),
        );
        Some(clamp_canvas_byte(text, byte))
    }

    pub(in crate::app) fn on_canvas_note_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.canvas.note_edit.is_none() {
            return;
        }
        cx.stop_propagation();
        self.canvas.note_typing_group = false;
        window.focus(&self.canvas_focus, cx);
        window.request_virtual_keyboard();
        if let Some(byte) = self.canvas_note_byte_for_window_point(event.position) {
            if event.modifiers.shift {
                let anchor = self.canvas.note_anchor.or(Some(clamp_canvas_byte(
                    self.canvas
                        .note_edit
                        .as_ref()
                        .map(|edit| edit.text.as_str())
                        .unwrap_or(""),
                    self.canvas.note_cursor,
                )));
                self.canvas.note_anchor = anchor;
                self.canvas.note_cursor = byte;
            } else {
                self.canvas.note_anchor = Some(byte);
                self.canvas.note_cursor = byte;
            }
            self.canvas.note_selecting = true;
            self.canvas.note_marked_range = None;
            self.canvas.note_follow_cursor = true;
            window.notify_text_selection_changed(&self.canvas_focus);
            cx.notify();
        }
    }

    pub(in crate::app) fn on_canvas_note_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.canvas.note_selecting
            || event.pressed_button != Some(MouseButton::Left)
            || self.canvas.note_edit.is_none()
        {
            return;
        }
        if let Some(byte) = self.canvas_note_byte_for_window_point(event.position) {
            if self.canvas.note_cursor != byte {
                self.canvas.note_cursor = byte;
                self.canvas.note_marked_range = None;
                self.canvas.note_follow_cursor = true;
                window.notify_text_selection_changed(&self.canvas_focus);
                cx.notify();
            }
        }
    }

    pub(in crate::app) fn on_canvas_note_mouse_up(
        &mut self,
        _event: &MouseUpEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.canvas.note_selecting {
            return;
        }
        self.canvas.note_selecting = false;
        let text = self
            .canvas
            .note_edit
            .as_ref()
            .map(|edit| edit.text.as_str())
            .unwrap_or("");
        let cursor = clamp_canvas_byte(text, self.canvas.note_cursor);
        if self.canvas.note_anchor == Some(cursor) {
            self.canvas.note_anchor = None;
        }
        window.notify_text_selection_changed(&self.canvas_focus);
        cx.notify();
    }

    pub(in crate::app) fn canvas_note_text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
    ) -> Option<String> {
        let text = self.canvas.note_edit.as_ref()?.text.as_str();
        let start = clamp_canvas_byte(text, offset_from_utf16(text, range_utf16.start));
        let end = clamp_canvas_byte(text, offset_from_utf16(text, range_utf16.end).max(start));
        actual_range.replace(offset_to_utf16(text, start)..offset_to_utf16(text, end));
        text.get(start..end).map(str::to_string)
    }

    pub(in crate::app) fn canvas_note_selection_for_input(&self) -> Option<UTF16Selection> {
        let text = self.canvas.note_edit.as_ref()?.text.as_str();
        let cursor = clamp_canvas_byte(text, self.canvas.note_cursor);
        let anchor = self
            .canvas
            .note_anchor
            .map(|anchor| clamp_canvas_byte(text, anchor))
            .unwrap_or(cursor);
        let (start, end, reversed) = if anchor <= cursor {
            (anchor, cursor, false)
        } else {
            (cursor, anchor, true)
        };
        Some(UTF16Selection {
            range: offset_to_utf16(text, start)..offset_to_utf16(text, end),
            reversed,
        })
    }

    pub(in crate::app) fn canvas_note_marked_text_range(&self) -> Option<Range<usize>> {
        let text = self.canvas.note_edit.as_ref()?.text.as_str();
        self.canvas.note_marked_range.as_ref().map(|range| {
            let start = clamp_canvas_byte(text, range.start);
            let end = clamp_canvas_byte(text, range.end).max(start);
            offset_to_utf16(text, start)..offset_to_utf16(text, end)
        })
    }

    pub(in crate::app) fn canvas_note_unmark_text(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.canvas.note_marked_range.take().is_some() {
            self.push_canvas_note_history(true);
            window.notify_text_input_changed(&self.canvas_focus);
            cx.notify();
        }
    }

    pub(in crate::app) fn canvas_note_replace_input_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(text) = self.canvas.note_edit.as_ref().map(|edit| edit.text.clone()) else {
            return;
        };
        let (start, end) = if let Some(range) = range_utf16 {
            (
                clamp_canvas_byte(&text, offset_from_utf16(&text, range.start)),
                clamp_canvas_byte(&text, offset_from_utf16(&text, range.end)),
            )
        } else if let Some(marked) = self.canvas.note_marked_range.take() {
            (
                clamp_canvas_byte(&text, marked.start),
                clamp_canvas_byte(&text, marked.end),
            )
        } else if let Some(selection) = self.canvas_note_selection_bytes(&text) {
            (selection.start, selection.end)
        } else {
            let cursor = clamp_canvas_byte(&text, self.canvas.note_cursor);
            (cursor, cursor)
        };
        let typing = !new_text.is_empty() && !new_text.contains(['\n', '\r']);
        self.apply_canvas_note_range(start, end.max(start), new_text, true, typing, window, cx);
    }

    pub(in crate::app) fn canvas_note_replace_and_mark_input_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(text) = self.canvas.note_edit.as_ref().map(|edit| edit.text.clone()) else {
            return;
        };
        let (start, end) = if let Some(range) = range_utf16 {
            (
                clamp_canvas_byte(&text, offset_from_utf16(&text, range.start)),
                clamp_canvas_byte(&text, offset_from_utf16(&text, range.end)),
            )
        } else if let Some(marked) = self.canvas.note_marked_range.take() {
            (
                clamp_canvas_byte(&text, marked.start),
                clamp_canvas_byte(&text, marked.end),
            )
        } else if let Some(selection) = self.canvas_note_selection_bytes(&text) {
            (selection.start, selection.end)
        } else {
            let cursor = clamp_canvas_byte(&text, self.canvas.note_cursor);
            (cursor, cursor)
        };
        let replacement = normalize_canvas_text(new_text);
        let mut next = text;
        next.replace_range(start..end.max(start), &replacement);
        let insertion_end = start + replacement.len();
        if let Some(selected) = new_selected_range_utf16 {
            let relative_start = clamp_canvas_byte(
                &replacement,
                offset_from_utf16(&replacement, selected.start),
            );
            let relative_end = clamp_canvas_byte(
                &replacement,
                offset_from_utf16(&replacement, selected.end).max(relative_start),
            );
            if let Some(edit) = self.canvas.note_edit.as_mut() {
                edit.text = next;
                edit.error = canvas_note_limit_error(&edit.target, &edit.text);
            }
            self.canvas.note_anchor =
                (relative_start != relative_end).then_some(start + relative_start);
            self.canvas.note_cursor = start + relative_end;
        } else if let Some(edit) = self.canvas.note_edit.as_mut() {
            edit.text = next;
            edit.error = canvas_note_limit_error(&edit.target, &edit.text);
            self.canvas.note_cursor = insertion_end;
            self.canvas.note_anchor = None;
        } else {
            return;
        }
        self.canvas.note_marked_range = if replacement.is_empty() {
            None
        } else {
            Some(start..insertion_end)
        };
        window.notify_text_input_changed(&self.canvas_focus);
        window.notify_text_selection_changed(&self.canvas_focus);
        cx.notify();
    }

    pub(in crate::app) fn canvas_note_bounds_for_range(
        &self,
        range_utf16: Range<usize>,
        bounds: Bounds<gpui::Pixels>,
    ) -> Option<Bounds<gpui::Pixels>> {
        let text = self.canvas.note_edit.as_ref()?.text.as_str();
        let layout = &self.canvas.note_layout;
        if layout.is_empty() {
            return None;
        }
        let start_byte = clamp_canvas_byte(text, offset_from_utf16(text, range_utf16.start));
        let end_byte = clamp_canvas_byte(
            text,
            offset_from_utf16(text, range_utf16.end).max(start_byte),
        );
        let start = layout
            .iter()
            .find(|position| position.byte >= start_byte)
            .or_else(|| layout.last())?;
        let end = layout
            .iter()
            .rev()
            .find(|position| position.byte <= end_byte)
            .or_else(|| layout.first())?;
        let scroll_y = self.canvas.note_scroll_y;
        let top = bounds.top() + px(start.y - scroll_y);
        let bottom = bounds.top() + px(start.y.max(end.y) + start.line_height - scroll_y);
        let left = bounds.left() + px(start.x.min(end.x));
        let right = bounds.left() + px(start.x.max(end.x));
        Some(Bounds::from_corners(point(left, top), point(right, bottom)))
    }

    pub(in crate::app) fn canvas_note_character_index_for_point(
        &self,
        point: gpui::Point<gpui::Pixels>,
    ) -> Option<usize> {
        let text = self.canvas.note_edit.as_ref()?.text.as_str();
        let bounds = self.canvas.note_last_bounds?;
        let local = bounds.localize(&point)?;
        let byte = nearest_glyph_position(
            &self.canvas.note_layout,
            CanvasPoint::new(
                f32::from(local.x),
                f32::from(local.y) + self.canvas.note_scroll_y,
            ),
        );
        Some(offset_to_utf16(text, clamp_canvas_byte(text, byte)))
    }

    pub(in crate::app) fn canvas_note_text_length_utf16(&self) -> usize {
        self.canvas
            .note_edit
            .as_ref()
            .map_or(0, |edit| edit.text.encode_utf16().count())
    }

    pub(in crate::app) fn canvas_note_set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(text) = self.canvas.note_edit.as_ref().map(|edit| edit.text.clone()) else {
            return;
        };
        let start = clamp_canvas_byte(&text, offset_from_utf16(&text, range_utf16.start));
        let end = clamp_canvas_byte(&text, offset_from_utf16(&text, range_utf16.end).max(start));
        self.canvas.note_cursor = end;
        self.canvas.note_anchor = (start != end).then_some(start);
        window.notify_text_selection_changed(&self.canvas_focus);
        cx.notify();
    }

    pub(in crate::app) fn canvas_note_accepts_text_input(&self) -> bool {
        self.canvas.note_edit.is_some()
    }
}
