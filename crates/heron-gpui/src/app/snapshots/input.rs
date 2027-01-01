//! `impl HeronApp` 的input部分：从 `snapshots.rs` 原样切出。

use super::super::{CenterView, HeronApp, Status, Tone};
use super::*;
impl HeronApp {
    pub(crate) fn create_snapshot_fork(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.snapshot_ui.busy() || self.snapshot_ui.base.is_none() {
            return;
        }
        if self.snapshot_ui.fork_name.trim().is_empty() {
            let message = "请填写 1 到 80 字的有效目录名。".to_string();
            self.snapshot_ui.error = Some(message.clone());
            self.status = Status {
                tone: Tone::Error,
                message,
            };
            cx.notify();
            return;
        }
        if self.snapshot_ui.fork_local {
            self.start_snapshot_fork(None, window, cx);
            return;
        }
        if self.snapshot_session_binding().is_none() {
            return;
        }
        let generation = self.snapshot_generation;
        let request = self.snapshot_ui.fork_request.wrapping_add(1);
        self.snapshot_ui.fork_request = request;
        self.snapshot_ui.forking = true;
        self.snapshot_ui.error = None;
        let receiver = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("选择研究副本位置".into()),
        });
        cx.spawn(async move |this, cx| {
            let response = receiver.await;
            let _ = this.update_in(cx, |this, window, cx| {
                if generation != this.snapshot_generation
                    || request != this.snapshot_ui.fork_request
                {
                    return;
                }
                this.snapshot_ui.forking = false;
                match response {
                    Ok(Ok(Some(paths))) => {
                        if let Some(parent) = paths.into_iter().next() {
                            this.start_snapshot_fork(Some(parent), window, cx);
                        }
                    }
                    Ok(Ok(None)) | Err(_) => {
                        this.status = Status {
                            tone: Tone::Info,
                            message: "已取消选择副本位置".to_string(),
                        };
                    }
                    Ok(Err(error)) => {
                        let message = format!("无法打开目录选择器：{error}");
                        this.snapshot_ui.error = Some(message.clone());
                        this.status = Status {
                            tone: Tone::Error,
                            message,
                        };
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn start_snapshot_fork(
        &mut self,
        parent: Option<PathBuf>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(base) = self.snapshot_ui.base.clone() else {
            return;
        };
        let name = self.snapshot_ui.fork_name.trim().to_string();
        if name.is_empty() || name.chars().count() > MAX_FORK_NAME_CHARS {
            let message = "请填写 1 到 80 字的有效目录名。".to_string();
            self.snapshot_ui.error = Some(message.clone());
            self.status = Status {
                tone: Tone::Error,
                message,
            };
            cx.notify();
            return;
        }
        let Some((root, data_dir, session_generation)) = self.snapshot_session_binding() else {
            return;
        };
        let generation = self.snapshot_generation;
        let request = self.snapshot_ui.fork_request.wrapping_add(1);
        self.snapshot_ui.fork_request = request;
        self.snapshot_ui.forking = true;
        self.snapshot_ui.fork_target = None;
        self.snapshot_ui.error = None;
        let task_base_id = base.id.clone();
        let task = cx.background_executor().spawn(async move {
            let context = SnapshotContext::new(&root, &data_dir, session_generation)
                .map_err(|error| error.to_string())?;
            context
                .fork(session_generation, &task_base_id, &name, parent.as_deref())
                .map_err(|error| error.to_string())
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if generation != this.snapshot_generation
                    || request != this.snapshot_ui.fork_request
                {
                    return;
                }
                this.snapshot_ui.forking = false;
                match result {
                    Ok(path) => {
                        this.snapshot_ui.fork_target = Some(path);
                        this.snapshot_ui.error = None;
                        this.status = Status {
                            tone: Tone::Success,
                            message: "已从快照另建独立项目，原项目保持不变".to_string(),
                        };
                    }
                    Err(error) => {
                        this.snapshot_ui.error = Some(error.clone());
                        this.status = Status {
                            tone: Tone::Error,
                            message: error,
                        };
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn open_snapshot_fork(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.snapshot_ui.busy() {
            return;
        }
        let Some(path) = self.snapshot_ui.fork_target.clone() else {
            return;
        };
        if self.snapshot_has_any_code_draft() {
            self.status = Status {
                tone: Tone::Warn,
                message: "请先处理当前项目的源码草稿，再打开研究副本。".to_string(),
            };
            cx.notify();
            return;
        }
        self.snapshot_ui.clear_input_focus();
        self.load_project(path, cx);
        if self.center_view == CenterView::Snapshots {
            if let Some(error) = self.open_error.clone() {
                self.snapshot_ui.error = Some(error);
            }
        }
    }

    pub(crate) fn focus_snapshot_field(
        &mut self,
        field: SnapshotField,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.snapshot_ui.active_field == Some(field) && self.snapshot_focus.is_focused(window) {
            window.request_virtual_keyboard();
            return;
        }
        self.snapshot_ui.active_field = Some(field);
        let text = self.snapshot_field_text().to_string();
        self.snapshot_ui.cursor = text.len();
        self.snapshot_ui.anchor = None;
        self.snapshot_ui.marked_range = None;
        self.snapshot_ui.last_layout = None;
        self.snapshot_ui.last_bounds = None;
        self.snapshot_ui.last_scroll_x = px(0.);
        window.focus(&self.snapshot_focus, cx);
        window.request_virtual_keyboard();
        window.notify_text_input_changed(&self.snapshot_focus);
        window.notify_text_selection_changed(&self.snapshot_focus);
        cx.notify();
    }

    pub(crate) fn snapshot_field_text(&self) -> &str {
        self.snapshot_value(
            self.snapshot_ui
                .active_field
                .unwrap_or(SnapshotField::ForkName),
        )
    }

    pub(crate) fn snapshot_value(&self, field: SnapshotField) -> &str {
        match field {
            SnapshotField::ForkName => &self.snapshot_ui.fork_name,
            SnapshotField::Reason => &self.snapshot_ui.reason,
            SnapshotField::Next => &self.snapshot_ui.next,
        }
    }

    pub(crate) fn snapshot_field_selection_bytes(&self, text: &str) -> Option<Range<usize>> {
        let cursor = clamp_boundary(text, self.snapshot_ui.cursor);
        let anchor = self
            .snapshot_ui
            .anchor
            .map(|anchor| clamp_boundary(text, anchor))?;
        (anchor != cursor).then(|| anchor.min(cursor)..anchor.max(cursor))
    }

    pub(crate) fn replace_snapshot_field_range(
        &mut self,
        start: usize,
        end: usize,
        replacement: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> String {
        let Some(field) = self.snapshot_ui.active_field else {
            return String::new();
        };
        let current = self.snapshot_field_text().to_owned();
        let start = clamp_boundary(&current, start.min(current.len()));
        let end = clamp_boundary(&current, end.min(current.len())).max(start);
        let prefix_chars = current[..start].chars().count();
        let suffix_chars = current[end..].chars().count();
        let limit = if field == SnapshotField::ForkName {
            MAX_FORK_NAME_CHARS
        } else {
            4096
        };
        let remaining = limit.saturating_sub(prefix_chars.saturating_add(suffix_chars));
        let replacement = sanitize_limited(replacement, remaining);
        let mut next = current;
        next.replace_range(start..end, &replacement);
        match field {
            SnapshotField::ForkName => {
                self.snapshot_ui.fork_name = next;
                self.snapshot_ui.error = None;
                self.snapshot_ui.fork_target = None;
            }
            SnapshotField::Reason => self.snapshot_ui.reason = next,
            SnapshotField::Next => self.snapshot_ui.next = next,
        }
        self.snapshot_ui.cursor = start + replacement.len();
        self.snapshot_ui.anchor = None;
        self.snapshot_ui.marked_range = None;
        window.notify_text_input_changed(&self.snapshot_focus);
        window.notify_text_selection_changed(&self.snapshot_focus);
        cx.notify();
        replacement
    }

    pub(crate) fn move_snapshot_cursor(
        &mut self,
        target: usize,
        extend_selection: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = self.snapshot_field_text().to_owned();
        let target = clamp_boundary(&text, target);
        if extend_selection {
            if self.snapshot_ui.anchor.is_none() {
                self.snapshot_ui.anchor = Some(clamp_boundary(&text, self.snapshot_ui.cursor));
            }
        } else {
            self.snapshot_ui.anchor = None;
        }
        self.snapshot_ui.cursor = target;
        self.snapshot_ui.marked_range = None;
        window.notify_text_selection_changed(&self.snapshot_focus);
        cx.notify();
    }

    pub(crate) fn on_snapshot_field_key_down(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if (self.center_view != CenterView::Snapshots && !self.editing_checkpoint())
            || self.snapshot_ui.active_field.is_none()
            || self.snapshot_ui.marked_range.is_some()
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
                "a" => {
                    self.snapshot_ui.anchor = Some(0);
                    self.snapshot_ui.cursor = self.snapshot_field_text().len();
                    self.snapshot_ui.marked_range = None;
                    window.notify_text_selection_changed(&self.snapshot_focus);
                    cx.stop_propagation();
                    cx.notify();
                    return;
                }
                "c" | "x" | "v" => {
                    let text = self.snapshot_field_text().to_owned();
                    let selection = self.snapshot_field_selection_bytes(&text);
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
                                self.replace_snapshot_field_range(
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
                                    let cursor = clamp_boundary(&text, self.snapshot_ui.cursor);
                                    cursor..cursor
                                });
                                self.replace_snapshot_field_range(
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
                    let text = self.snapshot_field_text().to_owned();
                    let cursor = clamp_boundary(&text, self.snapshot_ui.cursor);
                    let target = if key == "left" {
                        previous_char_boundary(&text, cursor)
                    } else {
                        next_char_boundary(&text, cursor)
                    };
                    self.move_snapshot_cursor(target, modifiers.shift, window, cx);
                    cx.stop_propagation();
                    return;
                }
                _ => {}
            }
        }
        if modifiers.platform {
            return;
        }
        let text = self.snapshot_field_text().to_owned();
        let cursor = clamp_boundary(&text, self.snapshot_ui.cursor);
        let selection = self.snapshot_field_selection_bytes(&text);
        let extend = modifiers.shift;
        match key.as_str() {
            "escape" => {
                self.snapshot_ui.clear_input_focus();
                window.focus(&self.root_focus, cx);
            }
            "enter" if self.snapshot_ui.active_field == Some(SnapshotField::ForkName) => {
                self.create_snapshot_fork(window, cx)
            }
            "left" => {
                let target = selection.map_or_else(
                    || previous_char_boundary(&text, cursor),
                    |range| range.start,
                );
                self.move_snapshot_cursor(target, extend, window, cx);
            }
            "right" => {
                let target =
                    selection.map_or_else(|| next_char_boundary(&text, cursor), |range| range.end);
                self.move_snapshot_cursor(target, extend, window, cx);
            }
            "home" => self.move_snapshot_cursor(0, extend, window, cx),
            "end" => self.move_snapshot_cursor(text.len(), extend, window, cx),
            "backspace" => {
                if let Some(range) = selection {
                    self.replace_snapshot_field_range(range.start, range.end, "", window, cx);
                } else if cursor > 0 {
                    let previous = previous_char_boundary(&text, cursor);
                    self.replace_snapshot_field_range(previous, cursor, "", window, cx);
                }
            }
            "delete" => {
                if let Some(range) = selection {
                    self.replace_snapshot_field_range(range.start, range.end, "", window, cx);
                } else if cursor < text.len() {
                    let next = next_char_boundary(&text, cursor);
                    self.replace_snapshot_field_range(cursor, next, "", window, cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    pub(crate) fn snapshot_text_for_range(
        &self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
    ) -> Option<String> {
        self.snapshot_ui.active_field?;
        let text = self.snapshot_field_text();
        let start = offset_from_utf16(text, range_utf16.start).min(text.len());
        let end = offset_from_utf16(text, range_utf16.end)
            .max(start)
            .min(text.len());
        let start = clamp_boundary(text, start);
        let end = clamp_boundary(text, end).max(start);
        actual_range.replace(offset_to_utf16(text, start)..offset_to_utf16(text, end));
        text.get(start..end).map(str::to_string)
    }

    pub(crate) fn snapshot_selection_for_input(&self) -> Option<UTF16Selection> {
        self.snapshot_ui.active_field?;
        let text = self.snapshot_field_text();
        let cursor = clamp_boundary(text, self.snapshot_ui.cursor);
        let anchor = self
            .snapshot_ui
            .anchor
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

    pub(crate) fn snapshot_marked_text_range(&self) -> Option<Range<usize>> {
        self.snapshot_ui.active_field?;
        let text = self.snapshot_field_text();
        self.snapshot_ui.marked_range.as_ref().map(|range| {
            let start = clamp_boundary(text, range.start);
            let end = clamp_boundary(text, range.end).max(start);
            offset_to_utf16(text, start)..offset_to_utf16(text, end)
        })
    }

    pub(crate) fn snapshot_unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.snapshot_ui.marked_range.take().is_some() {
            window.notify_text_input_changed(&self.snapshot_focus);
            cx.notify();
        }
    }

    pub(crate) fn snapshot_replace_input_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.snapshot_ui.active_field.is_none() {
            return;
        }
        let text = self.snapshot_field_text().to_owned();
        let (start, end) = if let Some(range) = range_utf16 {
            (
                clamp_boundary(&text, offset_from_utf16(&text, range.start)),
                clamp_boundary(&text, offset_from_utf16(&text, range.end)),
            )
        } else if let Some(marked) = self.snapshot_ui.marked_range.take() {
            (
                clamp_boundary(&text, marked.start),
                clamp_boundary(&text, marked.end),
            )
        } else if let Some(selection) = self.snapshot_field_selection_bytes(&text) {
            (selection.start, selection.end)
        } else {
            let cursor = clamp_boundary(&text, self.snapshot_ui.cursor);
            (cursor, cursor)
        };
        self.replace_snapshot_field_range(start, end.max(start), new_text, window, cx);
    }

    pub(crate) fn snapshot_replace_and_mark_input_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.snapshot_ui.active_field.is_none() {
            return;
        }
        let text = self.snapshot_field_text().to_owned();
        let (start, end) = if let Some(range) = range_utf16 {
            (
                clamp_boundary(&text, offset_from_utf16(&text, range.start)),
                clamp_boundary(&text, offset_from_utf16(&text, range.end)),
            )
        } else if let Some(marked) = self.snapshot_ui.marked_range.take() {
            (
                clamp_boundary(&text, marked.start),
                clamp_boundary(&text, marked.end),
            )
        } else if let Some(selection) = self.snapshot_field_selection_bytes(&text) {
            (selection.start, selection.end)
        } else {
            let cursor = clamp_boundary(&text, self.snapshot_ui.cursor);
            (cursor, cursor)
        };
        let sanitized =
            self.replace_snapshot_field_range(start, end.max(start), new_text, window, cx);
        if !sanitized.is_empty() {
            let insertion_start = start;
            self.snapshot_ui.marked_range =
                Some(insertion_start..insertion_start + sanitized.len());
            if let Some(selected) = new_selected_range_utf16 {
                let relative_start = offset_from_utf16(&sanitized, selected.start);
                let relative_end = offset_from_utf16(&sanitized, selected.end).max(relative_start);
                self.snapshot_ui.anchor = Some(insertion_start + relative_start);
                self.snapshot_ui.cursor = insertion_start + relative_end;
            }
            window.notify_text_input_changed(&self.snapshot_focus);
            window.notify_text_selection_changed(&self.snapshot_focus);
            cx.notify();
        }
    }

    pub(crate) fn snapshot_bounds_for_range(
        &self,
        range_utf16: Range<usize>,
        bounds: Bounds<gpui::Pixels>,
    ) -> Option<Bounds<gpui::Pixels>> {
        self.snapshot_ui.active_field?;
        let text = self.snapshot_field_text();
        let line = self.snapshot_ui.last_layout.as_ref()?;
        if line.text.as_ref() != text {
            return None;
        }
        let start = clamp_boundary(text, offset_from_utf16(text, range_utf16.start));
        let end = clamp_boundary(text, offset_from_utf16(text, range_utf16.end));
        Some(Bounds::from_corners(
            point(
                bounds.left() + line.x_for_index(start) - self.snapshot_ui.last_scroll_x,
                bounds.top(),
            ),
            point(
                bounds.left() + line.x_for_index(end) - self.snapshot_ui.last_scroll_x,
                bounds.bottom(),
            ),
        ))
    }

    pub(crate) fn snapshot_character_index_for_point(
        &self,
        point: gpui::Point<gpui::Pixels>,
    ) -> Option<usize> {
        self.snapshot_ui.active_field?;
        let text = self.snapshot_field_text();
        let line = self.snapshot_ui.last_layout.as_ref()?;
        let bounds = self.snapshot_ui.last_bounds?;
        let point = bounds.localize(&point)?;
        if line.text.as_ref() != text {
            return None;
        }
        let utf8_index = clamp_boundary(
            text,
            line.closest_index_for_x(point.x + self.snapshot_ui.last_scroll_x),
        );
        Some(offset_to_utf16(text, utf8_index))
    }

    pub(crate) fn snapshot_text_length_utf16(&self) -> usize {
        self.snapshot_field_text().encode_utf16().count()
    }

    pub(crate) fn snapshot_set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.snapshot_ui.active_field.is_none() {
            return;
        }
        let text = self.snapshot_field_text().to_owned();
        let start = clamp_boundary(&text, offset_from_utf16(&text, range_utf16.start));
        let end = clamp_boundary(&text, offset_from_utf16(&text, range_utf16.end));
        self.snapshot_ui.cursor = end;
        self.snapshot_ui.anchor = (start != end).then_some(start);
        window.notify_text_selection_changed(&self.snapshot_focus);
        cx.notify();
    }

    pub(crate) fn snapshot_accepts_text_input(&self) -> bool {
        self.snapshot_ui.active_field.is_some()
    }
}
