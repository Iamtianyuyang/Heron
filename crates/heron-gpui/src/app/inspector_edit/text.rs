use super::*;

impl HeronApp {
    pub(in crate::app) fn inspector_selection_bytes(&self, text: &str) -> Option<Range<usize>> {
        let cursor = clamp_char_boundary(text, self.inspector_cursor);
        let anchor = self
            .inspector_anchor
            .map(|anchor| clamp_char_boundary(text, anchor))?;
        (anchor != cursor).then(|| anchor.min(cursor)..anchor.max(cursor))
    }

    pub(in crate::app) fn inspector_marked_text_range(&self) -> Option<Range<usize>> {
        let text = self.inspector_edit.as_ref()?.text();
        self.inspector_marked_range.as_ref().map(|range| {
            let start = clamp_char_boundary(text, range.start);
            let end = clamp_char_boundary(text, range.end).max(start);
            offset_to_utf16(text, start)..offset_to_utf16(text, end)
        })
    }

    pub(in crate::app) fn inspector_unmark_text(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.inspector_marked_range.take().is_some() {
            window.notify_text_input_changed(&self.inspector_focus);
            cx.notify();
        }
    }

    pub(in crate::app) fn replace_inspector_range(
        &mut self,
        start: usize,
        end: usize,
        replacement: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let replacement = sanitize_single_line(replacement);
        let Some(edit) = self.inspector_edit.as_mut() else {
            return;
        };
        let text = edit.text_mut();
        let start = clamp_char_boundary(text, start.min(text.len()));
        let end = clamp_char_boundary(text, end.min(text.len())).max(start);
        text.replace_range(start..end, &replacement);
        let cursor = start + replacement.len();
        edit.set_error(None);
        self.inspector_cursor = cursor;
        self.inspector_anchor = None;
        self.inspector_marked_range = None;
        window.notify_text_input_changed(&self.inspector_focus);
        window.notify_text_selection_changed(&self.inspector_focus);
        cx.notify();
    }

    pub(in crate::app) fn inspector_replace_input_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(text) = self
            .inspector_edit
            .as_ref()
            .map(|edit| edit.text().to_string())
        else {
            return;
        };
        let (start, end) = if let Some(range) = range_utf16 {
            (
                clamp_char_boundary(&text, offset_from_utf16(&text, range.start)),
                clamp_char_boundary(&text, offset_from_utf16(&text, range.end)),
            )
        } else if let Some(marked) = self.inspector_marked_range.take() {
            (
                clamp_char_boundary(&text, marked.start),
                clamp_char_boundary(&text, marked.end),
            )
        } else if let Some(selection) = self.inspector_selection_bytes(&text) {
            (selection.start, selection.end)
        } else {
            let cursor = clamp_char_boundary(&text, self.inspector_cursor);
            (cursor, cursor)
        };
        self.replace_inspector_range(start, end.max(start), new_text, window, cx);
    }

    pub(in crate::app) fn inspector_replace_and_mark_input_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(text) = self
            .inspector_edit
            .as_ref()
            .map(|edit| edit.text().to_string())
        else {
            return;
        };
        let (start, end) = if let Some(range) = range_utf16 {
            (
                clamp_char_boundary(&text, offset_from_utf16(&text, range.start)),
                clamp_char_boundary(&text, offset_from_utf16(&text, range.end)),
            )
        } else if let Some(marked) = self.inspector_marked_range.take() {
            (
                clamp_char_boundary(&text, marked.start),
                clamp_char_boundary(&text, marked.end),
            )
        } else if let Some(selection) = self.inspector_selection_bytes(&text) {
            (selection.start, selection.end)
        } else {
            let cursor = clamp_char_boundary(&text, self.inspector_cursor);
            (cursor, cursor)
        };
        let sanitized = sanitize_single_line(new_text);
        self.replace_inspector_range(start, end.max(start), &sanitized, window, cx);
        if !sanitized.is_empty() {
            let insertion_start = start;
            self.inspector_marked_range = Some(insertion_start..insertion_start + sanitized.len());
            if let Some(selected) = new_selected_range_utf16 {
                let relative_start = offset_from_utf16(&sanitized, selected.start);
                let relative_end = offset_from_utf16(&sanitized, selected.end).max(relative_start);
                self.inspector_anchor = Some(insertion_start + relative_start);
                self.inspector_cursor = insertion_start + relative_end;
            }
            window.notify_text_input_changed(&self.inspector_focus);
            window.notify_text_selection_changed(&self.inspector_focus);
            cx.notify();
        }
    }

    pub(in crate::app) fn inspector_bounds_for_range(
        &self,
        range_utf16: Range<usize>,
        bounds: Bounds<gpui::Pixels>,
    ) -> Option<Bounds<gpui::Pixels>> {
        let text = self.inspector_edit.as_ref()?.text();
        let line = self.inspector_last_layout.as_ref()?;
        let display = single_line_display(text);
        if line.text.as_ref() != display.as_str() {
            return None;
        }
        let start = clamp_char_boundary(text, offset_from_utf16(text, range_utf16.start));
        let end = clamp_char_boundary(text, offset_from_utf16(text, range_utf16.end));
        Some(Bounds::from_corners(
            point(bounds.left() + line.x_for_index(start), bounds.top()),
            point(bounds.left() + line.x_for_index(end), bounds.bottom()),
        ))
    }

    pub(in crate::app) fn inspector_character_index_for_point(
        &self,
        point: gpui::Point<gpui::Pixels>,
    ) -> Option<usize> {
        let text = self.inspector_edit.as_ref()?.text();
        let line = self.inspector_last_layout.as_ref()?;
        let bounds = self.inspector_last_bounds?;
        let point = bounds.localize(&point)?;
        let display = single_line_display(text);
        if line.text.as_ref() != display.as_str() {
            return None;
        }
        let utf8_index = clamp_char_boundary(text, line.closest_index_for_x(point.x));
        Some(offset_to_utf16(text, utf8_index))
    }

    pub(in crate::app) fn inspector_text_length_utf16(&self) -> usize {
        self.inspector_edit
            .as_ref()
            .map_or(0, |edit| edit.text().encode_utf16().count())
    }

    pub(in crate::app) fn inspector_set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(text) = self
            .inspector_edit
            .as_ref()
            .map(|edit| edit.text().to_string())
        else {
            return;
        };
        let start = clamp_char_boundary(&text, offset_from_utf16(&text, range_utf16.start));
        let end = clamp_char_boundary(&text, offset_from_utf16(&text, range_utf16.end));
        self.inspector_cursor = end;
        self.inspector_anchor = (start != end).then_some(start);
        window.notify_text_selection_changed(&self.inspector_focus);
        cx.notify();
    }

    pub(in crate::app) fn inspector_accepts_text_input(&self) -> bool {
        self.inspector_edit.is_some()
    }

    pub(in crate::app) fn move_inspector_cursor(
        &mut self,
        target: usize,
        extend_selection: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(text) = self
            .inspector_edit
            .as_ref()
            .map(|edit| edit.text().to_string())
        else {
            return;
        };
        let new_cursor = clamp_char_boundary(&text, target);
        if extend_selection {
            if self.inspector_anchor.is_none() {
                self.inspector_anchor = Some(clamp_char_boundary(&text, self.inspector_cursor));
            }
        } else {
            self.inspector_anchor = None;
        }
        self.inspector_cursor = new_cursor;
        self.inspector_marked_range = None;
        window.notify_text_selection_changed(&self.inspector_focus);
        cx.notify();
    }

    pub(in crate::app) fn on_inspector_key_down(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.inspector_edit.is_none() || self.inspector_marked_range.is_some() {
            return;
        }
        let key = event.keystroke.key.to_ascii_lowercase();
        let modifiers = event.keystroke.modifiers;
        let secondary = if cx.platform_info().is_mac() {
            modifiers.platform
        } else {
            modifiers.control
        };
        if secondary && key == "s" {
            self.commit_inspector_edit(Some(window), cx);
            cx.stop_propagation();
            return;
        }
        if secondary && key == "a" {
            let Some(text) = self
                .inspector_edit
                .as_ref()
                .map(|edit| edit.text().to_string())
            else {
                return;
            };
            self.inspector_anchor = Some(0);
            self.inspector_cursor = text.len();
            self.inspector_marked_range = None;
            window.notify_text_selection_changed(&self.inspector_focus);
            cx.notify();
            cx.stop_propagation();
            return;
        }
        if secondary && matches!(key.as_str(), "c" | "x" | "v") {
            let Some(text) = self
                .inspector_edit
                .as_ref()
                .map(|edit| edit.text().to_string())
            else {
                return;
            };
            let selection = self.inspector_selection_bytes(&text);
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
                        self.replace_inspector_range(range.start, range.end, "", window, cx);
                    }
                }
                "v" => {
                    if let Some(pasted) = cx.read_from_clipboard().and_then(|item| item.text()) {
                        let (start, end) = selection.map_or_else(
                            || {
                                let cursor = clamp_char_boundary(&text, self.inspector_cursor);
                                (cursor, cursor)
                            },
                            |range| (range.start, range.end),
                        );
                        self.replace_inspector_range(start, end, &pasted, window, cx);
                    }
                }
                _ => {}
            }
            cx.stop_propagation();
            return;
        }
        let Some(text) = self
            .inspector_edit
            .as_ref()
            .map(|edit| edit.text().to_string())
        else {
            return;
        };
        let cursor = clamp_char_boundary(&text, self.inspector_cursor);
        let selection = self.inspector_selection_bytes(&text);
        let extend = modifiers.shift;
        match key.as_str() {
            "escape" => {
                self.cancel_inspector_edit(Some(window), cx);
            }
            "enter" => {
                self.commit_inspector_edit(Some(window), cx);
            }
            "tab" => {
                if let Some(InspectorEdit::Region { field, .. }) = self.inspector_edit.as_mut() {
                    let next = if *field == InspectorField::RegionLabel {
                        InspectorField::RegionSummary
                    } else {
                        InspectorField::RegionLabel
                    };
                    self.focus_inspector_field(next, window, cx);
                }
            }
            "left" => {
                let target = selection.map_or_else(
                    || previous_char_boundary(&text, cursor),
                    |range| range.start,
                );
                self.move_inspector_cursor(target, extend, window, cx);
            }
            "right" => {
                let target =
                    selection.map_or_else(|| next_char_boundary(&text, cursor), |range| range.end);
                self.move_inspector_cursor(target, extend, window, cx);
            }
            "home" => self.move_inspector_cursor(0, extend, window, cx),
            "end" => self.move_inspector_cursor(text.len(), extend, window, cx),
            "backspace" => {
                if let Some(range) = selection {
                    self.replace_inspector_range(range.start, range.end, "", window, cx);
                } else if cursor > 0 {
                    let previous = previous_char_boundary(&text, cursor);
                    self.replace_inspector_range(previous, cursor, "", window, cx);
                }
            }
            "delete" => {
                if let Some(range) = selection {
                    self.replace_inspector_range(range.start, range.end, "", window, cx);
                } else if cursor < text.len() {
                    let next = next_char_boundary(&text, cursor);
                    self.replace_inspector_range(cursor, next, "", window, cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
    }
}
