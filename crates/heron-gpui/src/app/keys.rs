//! `app.rs` 拆出的按键分派。

use super::*;

impl HeronApp {
    pub(crate) fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.search_focus, cx);
        window.request_virtual_keyboard();
        window.notify_text_input_changed(&self.search_focus);
        cx.notify();
    }

    /// 编辑器与其他输入控件持有焦点时使用各自的历史。选中连线等阅读台对象后，
    /// 焦点回到工作区，此时 Ctrl+Z 和 Ctrl+Shift+Z 操作标注。
    pub(crate) fn on_desk_history_key_down(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = event.keystroke.key.to_ascii_lowercase();
        let modifiers = event.keystroke.modifiers;
        if key != "z" || modifiers.alt || self.tex.focused(window, cx) {
            return;
        }
        let secondary = if cx.platform_info().is_mac() {
            modifiers.platform
        } else {
            modifiers.control
        };
        if !secondary {
            return;
        }
        if self.center_view != CenterView::Document
            || self.search_open
            || self.project_prompt_open
            || self.pair_menu_open()
            || self.shell_menu_open()
            || self.research_copy_open()
        {
            return;
        }
        // 焦点在非源码的文本控件内（便签、inspector 输入等）→ 交还控件自身撤销。
        if self
            .active_input_target(window)
            .is_some_and(|target| target != InputTarget::Editor)
            || self.canvas.note_edit.is_some()
            || self.pdf_text.focus.is_focused(window)
        {
            return;
        }
        let source_focused = self.editor_focus.is_focused(window)
            || self
                .component
                .as_ref()
                .is_some_and(|c| c.state.read(cx).focus_handle(cx).is_focused(window));
        if source_focused && self.editing && self.editor.is_some() {
            // 保存只改变基准位置。编辑器历史耗尽时也不能顺带撤回标注。
            return;
        }
        if modifiers.shift {
            self.redo_action(cx);
        } else {
            self.undo_action(cx);
        }
        cx.stop_propagation();
    }

    pub(crate) fn on_root_key_down(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.research_copy_open() {
            return;
        }
        let key = event.keystroke.key.to_ascii_lowercase();
        let modifiers = event.keystroke.modifiers;
        if self.tex.focused(window, cx) {
            return;
        }
        let note_focused = self.editing_paper_note() && self.canvas_focus.is_focused(window);
        if note_focused
            && self.canvas.note_marked_range.is_some()
            && (modifiers.control || modifiers.platform)
            && matches!(key.as_str(), "enter" | "s")
        {
            cx.stop_propagation();
            return;
        }
        if key == "tab"
            && !modifiers.control
            && !modifiers.platform
            && !modifiers.alt
            && self.step_workspace_focus(modifiers.shift, window, cx)
        {
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if key == "escape" && !note_focused && self.cancel_paper_box(cx) {
            cx.stop_propagation();
            return;
        }
        if self.handle_canvas_key_down(event, window, cx) {
            cx.stop_propagation();
            return;
        }
        if self.handle_selected_code_block_delete_key(event, window, cx) {
            return;
        }
        if key == "enter"
            && !event.is_held
            && !modifiers.modified()
            && !self.inline_actions_focused(window, cx)
            && (self.root_focus.is_focused(window) || self.canvas_focus.is_focused(window))
            && self.retain_paper_draft(window, cx)
        {
            cx.stop_propagation();
            return;
        }
        #[cfg(feature = "performance-probe")]
        if crate::performance::handle_key(event, window, cx) {
            cx.stop_propagation();
            return;
        }
        let secondary = if cx.platform_info().is_mac() {
            modifiers.platform
        } else {
            modifiers.control
        };
        if secondary {
            let search = match key.as_str() {
                "p" => Some(SearchMode::QuickOpen),
                "k" => Some(SearchMode::Content),
                "f" if modifiers.shift => Some(SearchMode::Content),
                "t" if !modifiers.shift => Some(SearchMode::Symbols),
                _ => None,
            };
            if let Some(mode) = search {
                if self.session.is_some() {
                    self.search_from_bar(mode, window, cx);
                }
                cx.stop_propagation();
                return;
            }
        }
        if self.center_view == CenterView::Document && self.editing {
            if secondary && key == "s" {
                self.save_editor(window, cx);
                cx.stop_propagation();
            }
            return;
        }
        if self.center_view == CenterView::Writing && secondary && key == "s" {
            self.save_writing(window, cx);
            cx.stop_propagation();
            cx.notify();
        }
    }

    pub(crate) fn on_search_key_down(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = event.keystroke.key.to_ascii_lowercase();
        let modifiers = event.keystroke.modifiers;
        let secondary = if cx.platform_info().is_mac() {
            modifiers.platform
        } else {
            modifiers.control
        };
        if secondary && key == "p" {
            self.set_search_mode(SearchMode::QuickOpen, cx);
            self.focus_search(window, cx);
            cx.stop_propagation();
            return;
        }
        if secondary && (key == "k" || (key == "f" && modifiers.shift)) {
            self.set_search_mode(SearchMode::Content, cx);
            self.focus_search(window, cx);
            cx.stop_propagation();
            return;
        }
        if secondary && key == "t" && !modifiers.shift {
            self.set_search_mode(SearchMode::Symbols, cx);
            self.focus_search(window, cx);
            cx.stop_propagation();
            return;
        }
        if self.search_marked_range.is_some() {
            cx.stop_propagation();
            return;
        }
        match key.as_str() {
            "tab"
                if !secondary
                    && !modifiers.alt
                    && !self.canvas.active
                    && self.center_view == CenterView::Document =>
            {
                let count = SEARCH_MODES.len();
                let current = SEARCH_MODES
                    .iter()
                    .position(|entry| entry.0 == self.search_mode)
                    .unwrap_or(0);
                let delta = if modifiers.shift { count - 1 } else { 1 };
                self.set_search_mode(SEARCH_MODES[(current + delta) % count].0, cx);
                self.focus_search(window, cx);
                cx.stop_propagation();
            }
            "escape" => {
                self.close_search(Some(window), cx);
                cx.stop_propagation();
                cx.notify();
            }
            "enter" => {
                self.activate_search_selected(Some(window), cx);
                cx.stop_propagation();
            }
            "up" => {
                self.move_search_selection(-1, cx);
                cx.stop_propagation();
            }
            "down" => {
                self.move_search_selection(1, cx);
                cx.stop_propagation();
            }
            "left" => {
                self.search_cursor = previous_char_boundary(&self.search_query, self.search_cursor);
                window.notify_text_selection_changed(&self.search_focus);
                cx.stop_propagation();
                cx.notify();
            }
            "right" => {
                self.search_cursor = next_char_boundary(&self.search_query, self.search_cursor);
                window.notify_text_selection_changed(&self.search_focus);
                cx.stop_propagation();
                cx.notify();
            }
            "home" => {
                self.search_cursor = 0;
                window.notify_text_selection_changed(&self.search_focus);
                cx.stop_propagation();
                cx.notify();
            }
            "end" => {
                self.search_cursor = self.search_query.len();
                window.notify_text_selection_changed(&self.search_focus);
                cx.stop_propagation();
                cx.notify();
            }
            "backspace" => {
                if self.search_cursor > 0 {
                    let previous = previous_char_boundary(&self.search_query, self.search_cursor);
                    self.replace_search_range(previous, self.search_cursor, "", window, cx);
                }
                cx.stop_propagation();
            }
            "delete" => {
                if self.search_cursor < self.search_query.len() {
                    let next = next_char_boundary(&self.search_query, self.search_cursor);
                    self.replace_search_range(self.search_cursor, next, "", window, cx);
                }
                cx.stop_propagation();
            }
            "v" if secondary => {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    let text = text.replace(['\r', '\n'], " ");
                    let cursor = self.search_cursor;
                    self.replace_search_range(cursor, cursor, &text, window, cx);
                }
                cx.stop_propagation();
            }
            "c" if secondary => {
                if !self.search_query.is_empty() {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                        self.search_query.clone(),
                    ));
                }
                cx.stop_propagation();
            }
            _ => {}
        }
    }

    pub(crate) fn replace_search_range(
        &mut self,
        start: usize,
        end: usize,
        replacement: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let start = start.min(self.search_query.len());
        let end = end.min(self.search_query.len()).max(start);
        let mut query = self.search_query.clone();
        if !query.is_char_boundary(start) || !query.is_char_boundary(end) {
            return;
        }
        query.replace_range(start..end, replacement);
        self.search_cursor = start + replacement.len();
        window.notify_text_input_changed(&self.search_focus);
        self.set_search_query(query, cx);
    }
}
