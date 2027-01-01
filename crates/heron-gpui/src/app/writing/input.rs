use super::*;

impl HeronApp {
    pub(in crate::app) fn focus_writing_editor(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.writing_ui.clear_input_focus();
        if self.writing_ui.preview_open {
            window.focus(&self.root_focus, cx);
            cx.notify();
            return;
        }
        window.focus(&self.editor_focus, cx);
        window.request_virtual_keyboard();
        window.notify_text_input_changed(&self.editor_focus);
        window.notify_text_selection_changed(&self.editor_focus);
        cx.notify();
    }

    pub(in crate::app) fn focus_writing_field(
        &mut self,
        field: WritingField,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.writing_ui.active_field = Some(field);
        let text = self
            .writing_field_text(field)
            .unwrap_or_default()
            .to_string();
        self.writing_ui.title_cursor = text.len();
        self.writing_ui.title_anchor = None;
        self.writing_ui.title_marked_range = None;
        self.writing_ui.title_last_layout = None;
        self.writing_ui.title_last_bounds = None;
        window.focus(self.writing_focus(), cx);
        window.request_virtual_keyboard();
        window.notify_text_input_changed(self.writing_focus());
        window.notify_text_selection_changed(self.writing_focus());
        cx.notify();
    }

    pub(in crate::app) fn writing_field_text(&self, field: WritingField) -> Option<&str> {
        match field {
            WritingField::NewTitle => Some(&self.writing_ui.new_title),
            WritingField::ExportTitle => Some(&self.writing_ui.export_title),
        }
    }

    pub(in crate::app) fn writing_field_selection_bytes(&self, text: &str) -> Option<Range<usize>> {
        let cursor = clamp_boundary(text, self.writing_ui.title_cursor);
        let anchor = self
            .writing_ui
            .title_anchor
            .map(|anchor| clamp_boundary(text, anchor))?;
        (anchor != cursor).then(|| anchor.min(cursor)..anchor.max(cursor))
    }

    pub(in crate::app) fn replace_writing_field_range(
        &mut self,
        start: usize,
        end: usize,
        replacement: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(field) = self.writing_ui.active_field else {
            return;
        };
        let current = self
            .writing_field_text(field)
            .unwrap_or_default()
            .to_string();
        let start = clamp_boundary(&current, start.min(current.len()));
        let end = clamp_boundary(&current, end.min(current.len())).max(start);
        let replacement = sanitize_title_input(replacement);
        match field {
            WritingField::NewTitle => {
                let mut next = current;
                next.replace_range(start..end, &replacement);
                self.writing_ui.new_title = next;
                self.writing_ui.new_title_error = None;
            }
            WritingField::ExportTitle => {
                let mut next = current;
                next.replace_range(start..end, &replacement);
                self.writing_ui.export_title = next;
                self.writing_ui.export_error = None;
                self.writing_ui.export_notice = None;
            }
        }
        self.writing_ui.title_cursor = start + replacement.len();
        self.writing_ui.title_anchor = None;
        self.writing_ui.title_marked_range = None;
        window.notify_text_input_changed(self.writing_focus());
        window.notify_text_selection_changed(self.writing_focus());
        cx.notify();
    }

    pub(in crate::app) fn move_writing_title_cursor(
        &mut self,
        target: usize,
        extend_selection: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(field) = self.writing_ui.active_field else {
            return;
        };
        let Some(text) = self.writing_field_text(field).map(str::to_string) else {
            return;
        };
        let target = clamp_boundary(&text, target);
        if extend_selection {
            if self.writing_ui.title_anchor.is_none() {
                self.writing_ui.title_anchor =
                    Some(clamp_boundary(&text, self.writing_ui.title_cursor));
            }
        } else {
            self.writing_ui.title_anchor = None;
        }
        self.writing_ui.title_cursor = target;
        self.writing_ui.title_marked_range = None;
        window.notify_text_selection_changed(self.writing_focus());
        cx.notify();
    }

    pub(in crate::app) fn field_focus(&self, field: WritingField) -> &gpui::FocusHandle {
        match field {
            WritingField::NewTitle => &self.writing_title_focus,
            WritingField::ExportTitle => &self.writing_export_focus,
        }
    }

    pub(in crate::app) fn writing_focus(&self) -> &gpui::FocusHandle {
        self.field_focus(
            self.writing_ui
                .active_field
                .unwrap_or(WritingField::NewTitle),
        )
    }

    pub(in crate::app) fn on_writing_field_key_down(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.center_view != CenterView::Writing
            || self.writing_ui.active_field.is_none()
            || self.writing_ui.title_marked_range.is_some()
        {
            return;
        }
        let key = event.keystroke.key.to_ascii_lowercase();
        let modifiers = event.keystroke.modifiers;
        let secondary = if cx.platform_info().is_mac() {
            modifiers.platform
        } else {
            modifiers.control
        };
        if secondary {
            match key.as_str() {
                "s" => {
                    self.save_writing(window, cx);
                    cx.stop_propagation();
                    return;
                }
                "a" => {
                    let Some(text) = self
                        .writing_ui
                        .active_field
                        .and_then(|field| self.writing_field_text(field))
                        .map(str::to_string)
                    else {
                        return;
                    };
                    self.writing_ui.title_anchor = Some(0);
                    self.writing_ui.title_cursor = text.len();
                    self.writing_ui.title_marked_range = None;
                    window.notify_text_selection_changed(self.writing_focus());
                    cx.stop_propagation();
                    cx.notify();
                    return;
                }
                "c" | "x" | "v" => {
                    let Some(text) = self
                        .writing_ui
                        .active_field
                        .and_then(|field| self.writing_field_text(field))
                        .map(str::to_string)
                    else {
                        return;
                    };
                    let selection = self.writing_field_selection_bytes(&text);
                    match key.as_str() {
                        "c" => {
                            if let Some(range) = selection {
                                if let Some(selected) = text.get(range) {
                                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                        selected.to_string(),
                                    ));
                                }
                            }
                        }
                        "x" => {
                            if let Some(range) = selection {
                                self.replace_writing_field_range(
                                    range.start,
                                    range.end,
                                    "",
                                    window,
                                    cx,
                                );
                            }
                        }
                        "v" => {
                            if let Some(pasted) =
                                cx.read_from_clipboard().and_then(|item| item.text())
                            {
                                let range = selection.unwrap_or_else(|| {
                                    let cursor =
                                        clamp_boundary(&text, self.writing_ui.title_cursor);
                                    cursor..cursor
                                });
                                self.replace_writing_field_range(
                                    range.start,
                                    range.end,
                                    &pasted,
                                    window,
                                    cx,
                                );
                            }
                        }
                        _ => {}
                    }
                    cx.stop_propagation();
                    return;
                }
                "left" | "right" => {
                    let Some(text) = self
                        .writing_ui
                        .active_field
                        .and_then(|field| self.writing_field_text(field))
                        .map(str::to_string)
                    else {
                        return;
                    };
                    let cursor = clamp_boundary(&text, self.writing_ui.title_cursor);
                    let target = if key == "left" {
                        previous_char_boundary(&text, cursor)
                    } else {
                        next_char_boundary(&text, cursor)
                    };
                    self.move_writing_title_cursor(target, modifiers.shift, window, cx);
                    cx.stop_propagation();
                    return;
                }
                _ => {}
            }
        }
        if modifiers.platform {
            return;
        }
        let Some(field) = self.writing_ui.active_field else {
            return;
        };
        let Some(text) = self.writing_field_text(field).map(str::to_string) else {
            return;
        };
        let cursor = clamp_boundary(&text, self.writing_ui.title_cursor);
        let selection = self.writing_field_selection_bytes(&text);
        let extend = modifiers.shift;
        match key.as_str() {
            "escape" => {
                self.writing_ui.clear_input_focus();
                window.focus(&self.root_focus, cx);
            }
            "enter" => match field {
                WritingField::NewTitle => self.create_writing_draft(window, cx),
                WritingField::ExportTitle => self.export_writing_draft(window, cx),
            },
            "left" => {
                let target = selection.map_or_else(
                    || previous_char_boundary(&text, cursor),
                    |range| range.start,
                );
                self.move_writing_title_cursor(target, extend, window, cx);
            }
            "right" => {
                let target =
                    selection.map_or_else(|| next_char_boundary(&text, cursor), |range| range.end);
                self.move_writing_title_cursor(target, extend, window, cx);
            }
            "home" => self.move_writing_title_cursor(0, extend, window, cx),
            "end" => self.move_writing_title_cursor(text.len(), extend, window, cx),
            "backspace" => {
                if let Some(range) = selection {
                    self.replace_writing_field_range(range.start, range.end, "", window, cx);
                } else if cursor > 0 {
                    let previous = previous_char_boundary(&text, cursor);
                    self.replace_writing_field_range(previous, cursor, "", window, cx);
                }
            }
            "delete" => {
                if let Some(range) = selection {
                    self.replace_writing_field_range(range.start, range.end, "", window, cx);
                } else if cursor < text.len() {
                    let next = next_char_boundary(&text, cursor);
                    self.replace_writing_field_range(cursor, next, "", window, cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    pub(in crate::app) fn writing_text_for_range(
        &self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
    ) -> Option<String> {
        let field = self.writing_ui.active_field?;
        let text = self.writing_field_text(field)?;
        let start = offset_from_utf16(text, range_utf16.start).min(text.len());
        let end = offset_from_utf16(text, range_utf16.end)
            .max(start)
            .min(text.len());
        let start = clamp_boundary(text, start);
        let end = clamp_boundary(text, end).max(start);
        actual_range.replace(offset_to_utf16(text, start)..offset_to_utf16(text, end));
        text.get(start..end).map(str::to_string)
    }

    pub(in crate::app) fn writing_selection_for_input(&self) -> Option<UTF16Selection> {
        let field = self.writing_ui.active_field?;
        let text = self.writing_field_text(field)?;
        let cursor = clamp_boundary(text, self.writing_ui.title_cursor);
        let anchor = self
            .writing_ui
            .title_anchor
            .map(|anchor| clamp_boundary(text, anchor))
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

    pub(in crate::app) fn writing_marked_text_range(&self) -> Option<Range<usize>> {
        let field = self.writing_ui.active_field?;
        let text = self.writing_field_text(field)?;
        self.writing_ui.title_marked_range.as_ref().map(|range| {
            let start = clamp_boundary(text, range.start);
            let end = clamp_boundary(text, range.end).max(start);
            offset_to_utf16(text, start)..offset_to_utf16(text, end)
        })
    }

    pub(in crate::app) fn writing_unmark_text(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.writing_ui.title_marked_range.take().is_some() {
            window.notify_text_input_changed(self.writing_focus());
            cx.notify();
        }
    }

    pub(in crate::app) fn writing_replace_input_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(field) = self.writing_ui.active_field else {
            return;
        };
        let Some(text) = self.writing_field_text(field).map(str::to_string) else {
            return;
        };
        let (start, end) = if let Some(range) = range_utf16 {
            (
                clamp_boundary(&text, offset_from_utf16(&text, range.start)),
                clamp_boundary(&text, offset_from_utf16(&text, range.end)),
            )
        } else if let Some(marked) = self.writing_ui.title_marked_range.take() {
            (
                clamp_boundary(&text, marked.start),
                clamp_boundary(&text, marked.end),
            )
        } else if let Some(selection) = self.writing_field_selection_bytes(&text) {
            (selection.start, selection.end)
        } else {
            let cursor = clamp_boundary(&text, self.writing_ui.title_cursor);
            (cursor, cursor)
        };
        self.replace_writing_field_range(start, end.max(start), new_text, window, cx);
    }

    pub(in crate::app) fn writing_replace_and_mark_input_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(field) = self.writing_ui.active_field else {
            return;
        };
        let Some(text) = self.writing_field_text(field).map(str::to_string) else {
            return;
        };
        let (start, end) = if let Some(range) = range_utf16 {
            (
                clamp_boundary(&text, offset_from_utf16(&text, range.start)),
                clamp_boundary(&text, offset_from_utf16(&text, range.end)),
            )
        } else if let Some(marked) = self.writing_ui.title_marked_range.take() {
            (
                clamp_boundary(&text, marked.start),
                clamp_boundary(&text, marked.end),
            )
        } else if let Some(selection) = self.writing_field_selection_bytes(&text) {
            (selection.start, selection.end)
        } else {
            let cursor = clamp_boundary(&text, self.writing_ui.title_cursor);
            (cursor, cursor)
        };
        let sanitized = sanitize_title_input(new_text);
        self.replace_writing_field_range(start, end.max(start), &sanitized, window, cx);
        if !sanitized.is_empty() {
            let insertion_start = start;
            self.writing_ui.title_marked_range =
                Some(insertion_start..insertion_start + sanitized.len());
            if let Some(selected) = new_selected_range_utf16 {
                let relative_start = offset_from_utf16(&sanitized, selected.start);
                let relative_end = offset_from_utf16(&sanitized, selected.end).max(relative_start);
                self.writing_ui.title_anchor = Some(insertion_start + relative_start);
                self.writing_ui.title_cursor = insertion_start + relative_end;
            }
            window.notify_text_input_changed(self.writing_focus());
            window.notify_text_selection_changed(self.writing_focus());
            cx.notify();
        }
    }

    pub(in crate::app) fn writing_bounds_for_range(
        &self,
        range_utf16: Range<usize>,
        bounds: Bounds<gpui::Pixels>,
    ) -> Option<Bounds<gpui::Pixels>> {
        let field = self.writing_ui.active_field?;
        let text = self.writing_field_text(field)?;
        let line = self.writing_ui.title_last_layout.as_ref()?;
        if line.text.as_ref() != text {
            return None;
        }
        let start = clamp_boundary(text, offset_from_utf16(text, range_utf16.start));
        let end = clamp_boundary(text, offset_from_utf16(text, range_utf16.end));
        Some(Bounds::from_corners(
            point(bounds.left() + line.x_for_index(start), bounds.top()),
            point(bounds.left() + line.x_for_index(end), bounds.bottom()),
        ))
    }

    pub(in crate::app) fn writing_character_index_for_point(
        &self,
        point: gpui::Point<gpui::Pixels>,
    ) -> Option<usize> {
        let field = self.writing_ui.active_field?;
        let text = self.writing_field_text(field)?;
        let line = self.writing_ui.title_last_layout.as_ref()?;
        let bounds = self.writing_ui.title_last_bounds?;
        let point = bounds.localize(&point)?;
        if line.text.as_ref() != text {
            return None;
        }
        let utf8_index = clamp_boundary(text, line.closest_index_for_x(point.x));
        Some(offset_to_utf16(text, utf8_index))
    }

    pub(in crate::app) fn writing_text_length_utf16(&self) -> usize {
        self.writing_ui
            .active_field
            .and_then(|field| self.writing_field_text(field))
            .map_or(0, |text| text.encode_utf16().count())
    }

    pub(in crate::app) fn writing_set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(field) = self.writing_ui.active_field else {
            return;
        };
        let Some(text) = self.writing_field_text(field).map(str::to_string) else {
            return;
        };
        let start = clamp_boundary(&text, offset_from_utf16(&text, range_utf16.start));
        let end = clamp_boundary(&text, offset_from_utf16(&text, range_utf16.end));
        self.writing_ui.title_cursor = end;
        self.writing_ui.title_anchor = (start != end).then_some(start);
        window.notify_text_selection_changed(self.writing_focus());
        cx.notify();
    }

    pub(in crate::app) fn writing_accepts_text_input(&self) -> bool {
        self.writing_ui.active_field.is_some()
    }
}
