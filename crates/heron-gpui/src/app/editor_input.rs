//! `app.rs` 拆出的编辑器按键与鼠标。

use super::*;

impl HeronApp {
    pub(crate) fn on_editor_key_down(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.center_view == CenterView::Writing {
            if self.writing_ui.preview_open || self.editor.is_none() {
                return;
            }
            self.writing_ui.clear_input_focus();
        } else if !self.editing || self.editor.is_none() {
            return;
        }
        if self.editor_marked_range.is_some() {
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
                    if self.center_view == CenterView::Writing {
                        self.save_writing(window, cx);
                    } else {
                        self.save_editor(window, cx);
                    }
                    cx.stop_propagation();
                    return;
                }
                "z" if modifiers.shift => {
                    self.redo_editor(window, cx);
                    cx.stop_propagation();
                    return;
                }
                "z" => {
                    self.undo_editor(window, cx);
                    cx.stop_propagation();
                    return;
                }
                "y" => {
                    self.redo_editor(window, cx);
                    cx.stop_propagation();
                    return;
                }
                "a" => {
                    self.select_all_editor(window, cx);
                    cx.stop_propagation();
                    return;
                }
                "c" => {
                    self.copy_editor(cx);
                    cx.stop_propagation();
                    return;
                }
                "x" => {
                    self.cut_editor(window, cx);
                    cx.stop_propagation();
                    return;
                }
                "v" => {
                    self.paste_editor(window, cx);
                    cx.stop_propagation();
                    return;
                }
                "left" => {
                    self.move_editor_word(-1, modifiers.shift, window, cx);
                    cx.stop_propagation();
                    return;
                }
                "right" => {
                    self.move_editor_word(1, modifiers.shift, window, cx);
                    cx.stop_propagation();
                    return;
                }
                "home" => {
                    self.move_editor_line_edge(false, true, modifiers.shift, window, cx);
                    cx.stop_propagation();
                    return;
                }
                "end" => {
                    self.move_editor_line_edge(true, true, modifiers.shift, window, cx);
                    cx.stop_propagation();
                    return;
                }
                _ => return,
            }
        }
        if modifiers.platform {
            return;
        }
        match key.as_str() {
            "escape" => {
                if self.cancel_paper_box(cx) {
                    cx.stop_propagation();
                    return;
                }
                if self.center_view == CenterView::Writing {
                    window.focus(&self.root_focus, cx);
                } else {
                    self.stop_editing(window, cx);
                }
                cx.stop_propagation();
            }
            "enter" if !modifiers.alt => {
                self.insert_editor_newline(window, cx);
                cx.stop_propagation();
            }
            "tab" => {
                self.insert_editor_text("    ", window, cx);
                cx.stop_propagation();
            }
            "backspace" => {
                self.delete_editor_backward(window, cx);
                cx.stop_propagation();
            }
            "delete" => {
                self.delete_editor_forward(window, cx);
                cx.stop_propagation();
            }
            "left" => {
                self.move_editor_horizontal(-1, modifiers.shift, window, cx);
                cx.stop_propagation();
            }
            "right" => {
                self.move_editor_horizontal(1, modifiers.shift, window, cx);
                cx.stop_propagation();
            }
            "up" => {
                self.move_editor_vertical(-1, modifiers.shift, window, cx);
                cx.stop_propagation();
            }
            "down" => {
                self.move_editor_vertical(1, modifiers.shift, window, cx);
                cx.stop_propagation();
            }
            "pageup" => {
                self.move_editor_page(-1, modifiers.shift, window, cx);
                cx.stop_propagation();
            }
            "pagedown" => {
                self.move_editor_page(1, modifiers.shift, window, cx);
                cx.stop_propagation();
            }
            "home" => {
                self.move_editor_line_edge(false, false, modifiers.shift, window, cx);
                cx.stop_propagation();
            }
            "end" => {
                self.move_editor_line_edge(true, false, modifiers.shift, window, cx);
                cx.stop_propagation();
            }
            _ => {}
        }
    }

    pub(crate) fn editor_position_for_window_point(
        &self,
        position: gpui::Point<Pixels>,
    ) -> Option<Position> {
        let editor = self.editor.as_ref()?;
        let viewport = if self.editor_scroll.bounds().size.height > px(0.) {
            self.editor_scroll.bounds()
        } else {
            self.editor_last_bounds?
        };
        let scroll_top = -self.editor_scroll.offset().y;
        let y = position.y - viewport.top() + scroll_top - px(tokens::CODE_TOP_PAD);
        let index = ((f32::from(y) / self.editor_wrap.row_height()).floor() as usize).min(
            self.editor_wrap
                .row_count(editor.len_lines())
                .saturating_sub(1),
        );
        let row = self.editor_wrap.row(index);
        let line = editor.line_text(row.start.line)?;
        let text = row.text(&line);
        let x = position.x - viewport.left() - px(tokens::CODE_GUTTER) - row.indent;
        let column = if x <= px(0.) || text.is_empty() {
            0
        } else if let Some((_, layout)) = self
            .editor_visible_layouts
            .iter()
            .find(|(visible_row, _)| *visible_row == index)
        {
            byte_index_to_column(text, layout.closest_index_for_x(x))
        } else {
            (f32::from(x) / 7.2).round().max(0.) as usize
        };
        Some(row.position(column, text.chars().count()))
    }

    pub(crate) fn on_editor_mouse_down(
        &mut self,
        event: &gpui::MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.editing {
            return;
        }
        if self.picking_parameter() {
            self.pick_parameter(event.position, cx);
            cx.stop_propagation();
            return;
        }
        if self.center_view == CenterView::Writing {
            self.writing_ui.clear_input_focus();
        }
        self.end_editor_typing_group();
        window.focus(&self.editor_focus, cx);
        window.request_virtual_keyboard();
        window.notify_text_input_changed(&self.editor_focus);
        let Some(position) = self.editor_position_for_window_point(event.position) else {
            return;
        };
        // 行号栏上按下 = 框代码（S1 的唯一入口：省掉「先选文字再找菜单」这一步）。
        // 单击仍然是老行为（光标落到该行 → 选中已有块），只有按住换行拖才画行框。
        if event.position.x < self.editor_scroll.bounds().left() + px(tokens::CODE_GUTTER) {
            self.editor_selecting = false;
            self.editor_anchor = None;
            self.editor_gutter_anchor = Some(position.line);
            if let Some(editor) = self.editor.as_mut() {
                let _ = editor.set_selection(TextRange::cursor(Position {
                    line: position.line,
                    column: 0,
                }));
            }
            if let Some(document) = self.editable_document_mut() {
                document.line = position.line.saturating_add(1) as u32;
            }
            window.notify_text_selection_changed(&self.editor_focus);
            cx.notify();
            return;
        }
        self.editor_selecting = true;
        if event.modifiers.shift {
            let anchor = self.editor_anchor.or_else(|| self.editor_cursor_position());
            if let Some(anchor) = anchor {
                let range = if anchor <= position {
                    TextRange {
                        start: anchor,
                        end: position,
                    }
                } else {
                    TextRange {
                        start: position,
                        end: anchor,
                    }
                };
                if let Some(editor) = self.editor.as_mut() {
                    if editor.set_selection(range).is_ok() {
                        self.editor_anchor = Some(anchor);
                    }
                }
            }
        } else {
            self.editor_anchor = None;
            if let Some(editor) = self.editor.as_mut() {
                let _ = editor.set_selection(TextRange::cursor(position));
            }
        }
        if let Some(document) = self.editable_document_mut() {
            document.line = position.line.saturating_add(1) as u32;
        }
        window.notify_text_selection_changed(&self.editor_focus);
        cx.notify();
    }

    pub(crate) fn on_editor_mouse_move(
        &mut self,
        event: &gpui::MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(anchor) = self.editor_gutter_anchor {
            if event.pressed_button != Some(gpui::MouseButton::Left) {
                return;
            }
            let Some(position) = self.editor_position_for_window_point(event.position) else {
                return;
            };
            // 同一行内移动不算拖选：光标留着，跨行才把整行拉成行框。
            if position.line != anchor {
                self.set_gutter_selection(anchor, position.line, window, cx);
            }
            if let Some(document) = self.editable_document_mut() {
                document.line = position.line.saturating_add(1) as u32;
            }
            cx.notify();
            return;
        }
        if !self.editor_selecting || event.pressed_button != Some(gpui::MouseButton::Left) {
            return;
        }
        self.end_editor_typing_group();
        let Some(position) = self.editor_position_for_window_point(event.position) else {
            return;
        };
        let anchor = self.editor_anchor.or_else(|| self.editor_cursor_position());
        let Some(anchor) = anchor else {
            return;
        };
        self.editor_anchor = Some(anchor);
        let range = if anchor <= position {
            TextRange {
                start: anchor,
                end: position,
            }
        } else {
            TextRange {
                start: position,
                end: anchor,
            }
        };
        if let Some(editor) = self.editor.as_mut() {
            let _ = editor.set_selection(range);
        }
        if let Some(document) = self.editable_document_mut() {
            document.line = position.line.saturating_add(1) as u32;
        }
        window.notify_text_selection_changed(&self.editor_focus);
        cx.notify();
    }

    pub(crate) fn on_editor_mouse_up(
        &mut self,
        event: &gpui::MouseUpEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(anchor) = self.editor_gutter_anchor.take() {
            let line = self
                .editor_position_for_window_point(event.position)
                .map_or(anchor, |position| position.line);
            if line != anchor {
                self.set_gutter_selection(anchor, line, window, cx);
            }
            // 跨行拖 = 整行行框，就地给「建代码块」；单击 = 老行为（选中已有块或清选）。
            if self.reading_pair.is_some() {
                if self.tex_gutter(anchor, line, window, cx) {
                    return;
                }
                self.finish_source_selection(event, cx);
            }
            cx.notify();
            return;
        }
        if std::mem::take(&mut self.editor_selecting) && self.reading_pair.is_some() {
            if self.tex.selecting_code() {
                if let Some(e) = &self.editor {
                    let range = e.selection();
                    let last = if range.end.column == 0 && range.end.line > range.start.line {
                        range.end.line - 1
                    } else {
                        range.end.line
                    };
                    if self.tex_gutter(range.start.line, last, window, cx) {
                        return;
                    }
                }
            }
            self.finish_source_selection(event, cx);
            cx.notify();
        }
    }

    /// 行号栏拖选整行：选区结束在下一行行首（`range_anchor` 按 `through_break`
    /// 解释成整行），落库就是一条行框；最后一行退到行尾。
    pub(crate) fn set_gutter_selection(
        &mut self,
        first: usize,
        last: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (first, last) = if first <= last {
            (first, last)
        } else {
            (last, first)
        };
        let Some(editor) = self.editor.as_mut() else {
            return;
        };
        let lines = editor.len_lines();
        if lines == 0 {
            return;
        }
        let last = last.min(lines.saturating_sub(1));
        let end = if last + 1 < lines {
            Position {
                line: last + 1,
                column: 0,
            }
        } else {
            Position {
                line: last,
                column: editor
                    .line_text(last)
                    .map(|text| text.trim_end_matches(['\r', '\n']).chars().count())
                    .unwrap_or_default(),
            }
        };
        let range = TextRange {
            start: Position {
                line: first.min(last),
                column: 0,
            },
            end,
        };
        self.editor_anchor = Some(range.start);
        if let Some(editor) = self.editor.as_mut() {
            let _ = editor.set_selection(range);
        }
        window.notify_text_selection_changed(&self.editor_focus);
        cx.notify();
    }
}
