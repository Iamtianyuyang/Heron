use super::super::*;
use super::render::*;
use super::*;

impl HeronApp {
    pub(in crate::app) fn reset_algorithms_for_project(&mut self) {
        self.reset_code_outline_for_project();
        self.code_memory.stop();
        self.algorithm_generation = self.algorithm_generation.wrapping_add(1);
        self.algorithm_ui = AlgorithmUiState::default();
    }

    pub(in crate::app) fn prepare_code_memory_for_project(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self
            .session
            .as_ref()
            .map(|session| session.root().to_path_buf())
        else {
            return;
        };
        let generation = self.algorithm_generation;
        let memory = Arc::clone(&self.code_memory);
        let task = cx
            .background_executor()
            .spawn(async move { memory.prepare(Some(&root)) });
        cx.spawn(async move |this, cx| {
            let status = task.await;
            let _ = this.update(cx, |this, cx| {
                if this.algorithm_generation != generation {
                    return;
                }
                this.algorithm_ui.code_memory_status = Some(status);
                cx.notify();
            });
        })
        .detach();
    }

    pub(in crate::app) fn invalidate_algorithm_candidates(&mut self) {
        self.algorithm_ui.candidate_request = self.algorithm_ui.candidate_request.wrapping_add(1);
        self.algorithm_ui.candidates = CandidateLookupState::default();
    }

    pub(in crate::app) fn ensure_algorithms_loaded(&mut self, cx: &mut Context<Self>) {
        if self.session.is_none() || self.algorithm_ui.loading {
            return;
        }
        if self.algorithm_ui.requested
            && (self.algorithm_ui.index.is_some() || self.algorithm_ui.error.is_some())
        {
            return;
        }
        self.reload_algorithms(cx);
    }

    pub(in crate::app) fn reload_algorithms(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self
            .session
            .as_ref()
            .map(|session| session.root().to_path_buf())
        else {
            return;
        };
        self.algorithm_ui.requested = true;
        let generation = self.algorithm_generation;
        let request = self.algorithm_ui.request.wrapping_add(1);
        self.algorithm_ui.request = request;
        self.algorithm_ui.loading = true;
        self.algorithm_ui.error = None;
        self.invalidate_algorithm_candidates();
        cx.notify();
        let task = cx.background_executor().spawn(async move {
            build_project_algorithm_index(&root).map_err(|error| error.to_string())
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if this.apply_algorithm_index_result(generation, request, result) {
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(in crate::app) fn apply_algorithm_index_result(
        &mut self,
        generation: u64,
        request: u64,
        result: Result<AlgorithmIndex, String>,
    ) -> bool {
        if generation != self.algorithm_generation || request != self.algorithm_ui.request {
            return false;
        }
        self.algorithm_ui.loading = false;
        match result {
            Ok(index) => {
                let next = reconcile_algorithm_selection(
                    &index,
                    self.algorithm_ui.selected_id.as_deref(),
                    &self.algorithm_ui.query,
                    self.algorithm_ui.filter,
                );
                self.algorithm_ui.selected_id = next;
                self.algorithm_ui.folders = rail::duplicate_labels(
                    index
                        .modules
                        .iter()
                        .map(|m| (m.name.as_str(), m.path.as_str())),
                );
                self.algorithm_ui.extra_cursor = None;
                self.algorithm_ui.index = Some(index);
                self.algorithm_ui.error = None;
            }
            Err(error) => {
                self.algorithm_ui.error = Some(error);
            }
        }
        true
    }

    pub(in crate::app) fn reload_algorithms_action(&mut self, cx: &mut Context<Self>) {
        self.reload_algorithms(cx);
    }

    pub(in crate::app) fn select_algorithm_module(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.algorithm_ui.extra_cursor.take().is_some() {
            cx.notify();
        }
        if self.algorithm_ui.selected_id.as_deref() != Some(id) {
            self.algorithm_ui.selected_id = Some(id.to_string());
            self.invalidate_algorithm_candidates();
            cx.notify();
        }
    }

    pub(in crate::app) fn set_algorithm_filter(
        &mut self,
        filter: AlgorithmStatusFilter,
        cx: &mut Context<Self>,
    ) {
        if self.algorithm_ui.filter != filter {
            self.algorithm_ui.filter = filter;
            self.algorithm_ui.reset_list();
            cx.notify();
        }
    }

    pub(in crate::app) fn clear_algorithm_filters(&mut self, cx: &mut Context<Self>) {
        let previous = self.algorithm_ui.selected_id.clone();
        self.algorithm_ui.query.clear();
        self.algorithm_ui.reset_list();
        self.algorithm_ui.cursor = 0;
        self.algorithm_ui.anchor = None;
        self.algorithm_ui.marked_range = None;
        self.algorithm_ui.filter = AlgorithmStatusFilter::All;
        if let Some(index) = self.algorithm_ui.index.as_ref() {
            self.algorithm_ui.selected_id = reconcile_algorithm_selection(
                index,
                self.algorithm_ui.selected_id.as_deref(),
                &self.algorithm_ui.query,
                self.algorithm_ui.filter,
            );
        }
        if self.algorithm_ui.selected_id != previous {
            self.invalidate_algorithm_candidates();
        }
        cx.notify();
    }

    pub(in crate::app) fn open_algorithm_source(
        &mut self,
        path: &str,
        line: Option<u32>,
        cx: &mut Context<Self>,
    ) {
        self.open_document(path, cx);
        if let Some(line) = line {
            let opened = self.document.as_ref().is_some_and(|document| {
                normalize_path(&document.path) == normalize_path(path)
                    && document.error.is_none()
                    && !document.is_pdf
            });
            if opened {
                self.go_to_document_line(line, cx);
            }
        }
    }

    pub(in crate::app) fn selected_algorithm_module(&self) -> Option<AlgorithmModule> {
        let index = self.algorithm_ui.index.as_ref()?;
        filter_modules(
            &index.modules,
            &self.algorithm_ui.query,
            self.algorithm_ui.filter,
        )
        .into_iter()
        .find(|module| self.algorithm_ui.selected_id.as_deref() == Some(module.id.as_str()))
        .cloned()
    }

    pub(in crate::app) fn lookup_algorithm_candidates(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self
            .session
            .as_ref()
            .map(|session| session.root().to_path_buf())
        else {
            return;
        };
        let Some(module) = self.selected_algorithm_module() else {
            return;
        };
        let modules = self
            .algorithm_ui
            .index
            .as_ref()
            .map(|index| index.modules.clone())
            .unwrap_or_default();
        let generation = self.algorithm_generation;
        let request = self.algorithm_ui.candidate_request.wrapping_add(1);
        self.algorithm_ui.candidate_request = request;
        self.algorithm_ui.candidates = CandidateLookupState {
            module_id: Some(module.id.clone()),
            loading: true,
            ..CandidateLookupState::default()
        };
        cx.notify();
        let memory = Arc::clone(&self.code_memory);
        let module_id = module.id.clone();
        let task = cx.background_executor().spawn(async move {
            lookup_code_candidates(&root, &module, &modules, memory.as_ref())
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if this.apply_algorithm_candidates_result(generation, request, &module_id, result) {
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(in crate::app) fn apply_algorithm_candidates_result(
        &mut self,
        generation: u64,
        request: u64,
        module_id: &str,
        result: CandidateLookupResult,
    ) -> bool {
        if generation != self.algorithm_generation
            || request != self.algorithm_ui.candidate_request
            || self.algorithm_ui.selected_id.as_deref() != Some(module_id)
            || self
                .algorithm_ui
                .candidates
                .module_id
                .as_deref()
                .is_none_or(|current| current != module_id)
        {
            return false;
        }
        let state = &mut self.algorithm_ui.candidates;
        state.loading = false;
        state.completed = true;
        state.candidates = result.candidates;
        state.provider_error = result.provider_error;
        state.memory_hits = result.memory_hits;
        state.local_hits = result.local_hits;
        true
    }

    pub(in crate::app) fn focus_algorithm_search(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let was_active = self.algorithm_ui.search_active;
        self.algorithm_ui.search_active = true;
        if !was_active {
            self.algorithm_ui.cursor = self.algorithm_ui.query.len();
            self.algorithm_ui.anchor = None;
            self.algorithm_ui.marked_range = None;
            self.algorithm_ui.last_layout = None;
            self.algorithm_ui.last_bounds = None;
        }
        window.focus(&self.algorithm_focus, cx);
        window.request_virtual_keyboard();
        window.notify_text_input_changed(&self.algorithm_focus);
        window.notify_text_selection_changed(&self.algorithm_focus);
        cx.notify();
    }

    pub(in crate::app) fn algorithm_selection_bytes_for(&self, text: &str) -> Option<Range<usize>> {
        let cursor = clamp_boundary(text, self.algorithm_ui.cursor);
        let anchor = self
            .algorithm_ui
            .anchor
            .map(|anchor| clamp_boundary(text, anchor))?;
        (anchor != cursor).then(|| anchor.min(cursor)..anchor.max(cursor))
    }

    pub(in crate::app) fn replace_algorithm_query_range(
        &mut self,
        start: usize,
        end: usize,
        replacement: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = self.algorithm_ui.query.clone();
        let start = clamp_boundary(&current, start.min(current.len()));
        let end = clamp_boundary(&current, end.min(current.len())).max(start);
        let replacement = sanitize_single_line(replacement);
        let mut next = current;
        next.replace_range(start..end, &replacement);
        self.algorithm_ui.query = next;
        self.algorithm_ui.reset_list();
        self.algorithm_ui.cursor = start + replacement.len();
        self.algorithm_ui.anchor = None;
        self.algorithm_ui.marked_range = None;
        window.notify_text_input_changed(&self.algorithm_focus);
        window.notify_text_selection_changed(&self.algorithm_focus);
        cx.notify();
    }

    pub(in crate::app) fn move_algorithm_cursor(
        &mut self,
        target: usize,
        extend_selection: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.algorithm_ui.search_active {
            return;
        }
        let text = self.algorithm_ui.query.clone();
        let target = clamp_boundary(&text, target);
        if extend_selection {
            if self.algorithm_ui.anchor.is_none() {
                self.algorithm_ui.anchor = Some(clamp_boundary(&text, self.algorithm_ui.cursor));
            }
        } else {
            self.algorithm_ui.anchor = None;
        }
        self.algorithm_ui.cursor = target;
        self.algorithm_ui.marked_range = None;
        window.notify_text_selection_changed(&self.algorithm_focus);
        cx.notify();
    }

    pub(in crate::app) fn algorithm_text_for_range(
        &self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
    ) -> Option<String> {
        if !self.algorithm_ui.search_active {
            return None;
        }
        let text = &self.algorithm_ui.query;
        let start = clamp_boundary(text, offset_from_utf16(text, range_utf16.start));
        let end = clamp_boundary(text, offset_from_utf16(text, range_utf16.end)).max(start);
        actual_range.replace(offset_to_utf16(text, start)..offset_to_utf16(text, end));
        text.get(start..end).map(str::to_string)
    }

    pub(in crate::app) fn algorithm_selection_for_input(&self) -> Option<UTF16Selection> {
        if !self.algorithm_ui.search_active {
            return None;
        }
        let text = &self.algorithm_ui.query;
        let cursor = clamp_boundary(text, self.algorithm_ui.cursor);
        let anchor = self
            .algorithm_ui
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

    pub(in crate::app) fn algorithm_marked_text_range(&self) -> Option<Range<usize>> {
        if !self.algorithm_ui.search_active {
            return None;
        }
        let text = &self.algorithm_ui.query;
        self.algorithm_ui.marked_range.as_ref().map(|range| {
            let start = clamp_boundary(text, range.start);
            let end = clamp_boundary(text, range.end).max(start);
            offset_to_utf16(text, start)..offset_to_utf16(text, end)
        })
    }

    pub(in crate::app) fn algorithm_unmark_text(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.algorithm_ui.marked_range.take().is_some() {
            window.notify_text_input_changed(&self.algorithm_focus);
            cx.notify();
        }
    }

    pub(in crate::app) fn algorithm_replace_input_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.algorithm_ui.search_active {
            return;
        }
        let text = self.algorithm_ui.query.clone();
        let (start, end) = if let Some(range) = range_utf16 {
            (
                clamp_boundary(&text, offset_from_utf16(&text, range.start)),
                clamp_boundary(&text, offset_from_utf16(&text, range.end)),
            )
        } else if let Some(marked) = self.algorithm_ui.marked_range.take() {
            (
                clamp_boundary(&text, marked.start),
                clamp_boundary(&text, marked.end),
            )
        } else if let Some(selection) = self.algorithm_selection_bytes_for(&text) {
            (selection.start, selection.end)
        } else {
            let cursor = clamp_boundary(&text, self.algorithm_ui.cursor);
            (cursor, cursor)
        };
        self.replace_algorithm_query_range(start, end.max(start), new_text, window, cx);
    }

    pub(in crate::app) fn algorithm_replace_and_mark_input_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.algorithm_ui.search_active {
            return;
        }
        let text = self.algorithm_ui.query.clone();
        let (start, end) = if let Some(range) = range_utf16 {
            (
                clamp_boundary(&text, offset_from_utf16(&text, range.start)),
                clamp_boundary(&text, offset_from_utf16(&text, range.end)),
            )
        } else if let Some(marked) = self.algorithm_ui.marked_range.take() {
            (
                clamp_boundary(&text, marked.start),
                clamp_boundary(&text, marked.end),
            )
        } else if let Some(selection) = self.algorithm_selection_bytes_for(&text) {
            (selection.start, selection.end)
        } else {
            let cursor = clamp_boundary(&text, self.algorithm_ui.cursor);
            (cursor, cursor)
        };
        let sanitized = sanitize_single_line(new_text);
        self.replace_algorithm_query_range(start, end.max(start), &sanitized, window, cx);
        if !sanitized.is_empty() {
            self.algorithm_ui.marked_range = Some(start..start + sanitized.len());
            if let Some(selected) = new_selected_range_utf16 {
                let relative_start = offset_from_utf16(&sanitized, selected.start);
                let relative_end = offset_from_utf16(&sanitized, selected.end).max(relative_start);
                self.algorithm_ui.anchor = Some(start + relative_start);
                self.algorithm_ui.cursor = start + relative_end;
            }
            window.notify_text_input_changed(&self.algorithm_focus);
            window.notify_text_selection_changed(&self.algorithm_focus);
            cx.notify();
        }
    }

    pub(in crate::app) fn algorithm_bounds_for_range(
        &self,
        range_utf16: Range<usize>,
        bounds: Bounds<gpui::Pixels>,
    ) -> Option<Bounds<gpui::Pixels>> {
        if !self.algorithm_ui.search_active {
            return None;
        }
        let text = &self.algorithm_ui.query;
        let line = self.algorithm_ui.last_layout.as_ref()?;
        let display = single_line_display(text);
        if line.text.as_ref() != display.as_str() {
            return None;
        }
        let start = clamp_boundary(text, offset_from_utf16(text, range_utf16.start));
        let end = clamp_boundary(text, offset_from_utf16(text, range_utf16.end));
        Some(Bounds::from_corners(
            point(bounds.left() + line.x_for_index(start), bounds.top()),
            point(bounds.left() + line.x_for_index(end), bounds.bottom()),
        ))
    }

    pub(in crate::app) fn algorithm_character_index_for_point(
        &self,
        point: gpui::Point<gpui::Pixels>,
    ) -> Option<usize> {
        if !self.algorithm_ui.search_active {
            return None;
        }
        let text = &self.algorithm_ui.query;
        let line = self.algorithm_ui.last_layout.as_ref()?;
        let bounds = self.algorithm_ui.last_bounds?;
        let point = bounds.localize(&point)?;
        let display = single_line_display(text);
        if line.text.as_ref() != display.as_str() {
            return None;
        }
        let utf8_index = clamp_boundary(text, line.closest_index_for_x(point.x));
        Some(offset_to_utf16(text, utf8_index))
    }

    pub(in crate::app) fn algorithm_text_length_utf16(&self) -> usize {
        if !self.algorithm_ui.search_active {
            return 0;
        }
        self.algorithm_ui.query.encode_utf16().count()
    }

    pub(in crate::app) fn algorithm_set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.algorithm_ui.search_active {
            return;
        }
        let text = self.algorithm_ui.query.clone();
        let start = clamp_boundary(&text, offset_from_utf16(&text, range_utf16.start));
        let end = clamp_boundary(&text, offset_from_utf16(&text, range_utf16.end));
        self.algorithm_ui.cursor = end;
        self.algorithm_ui.anchor = (start != end).then_some(start);
        window.notify_text_selection_changed(&self.algorithm_focus);
        cx.notify();
    }

    pub(in crate::app) fn algorithm_accepts_text_input(&self) -> bool {
        self.algorithm_ui.search_active
    }

    pub(in crate::app) fn on_algorithm_search_key_down(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.algorithm_ui.search_active || self.algorithm_ui.marked_range.is_some() {
            return;
        }
        let key = event.keystroke.key.to_ascii_lowercase();
        let modifiers = event.keystroke.modifiers;
        let secondary = if cx.platform_info().is_mac() {
            modifiers.platform
        } else {
            modifiers.control
        };
        if secondary && key == "a" {
            self.algorithm_ui.anchor = Some(0);
            self.algorithm_ui.cursor = self.algorithm_ui.query.len();
            self.algorithm_ui.marked_range = None;
            window.notify_text_selection_changed(&self.algorithm_focus);
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if secondary && matches!(key.as_str(), "c" | "x" | "v") {
            let text = self.algorithm_ui.query.clone();
            let selection = self.algorithm_selection_bytes_for(&text);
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
                        self.replace_algorithm_query_range(range.start, range.end, "", window, cx);
                    }
                }
                "v" => {
                    if let Some(pasted) = cx.read_from_clipboard().and_then(|item| item.text()) {
                        let (start, end) = selection.map_or_else(
                            || {
                                let cursor = clamp_boundary(&text, self.algorithm_ui.cursor);
                                (cursor, cursor)
                            },
                            |range| (range.start, range.end),
                        );
                        self.replace_algorithm_query_range(start, end, &pasted, window, cx);
                    }
                }
                _ => {}
            }
            cx.stop_propagation();
            return;
        }
        if modifiers.platform {
            return;
        }
        let text = self.algorithm_ui.query.clone();
        let cursor = clamp_boundary(&text, self.algorithm_ui.cursor);
        let selection = self.algorithm_selection_bytes_for(&text);
        let extend = modifiers.shift;
        match key.as_str() {
            "enter" | "down" => return self.on_module_key(event, window, cx),
            "escape" => {
                self.algorithm_ui.clear_input_focus();
                window.focus(&self.root_focus, cx);
                cx.notify();
            }
            "left" => {
                let target = selection.map_or_else(
                    || previous_char_boundary(&text, cursor),
                    |range| range.start,
                );
                self.move_algorithm_cursor(target, extend, window, cx);
            }
            "right" => {
                let target =
                    selection.map_or_else(|| next_char_boundary(&text, cursor), |range| range.end);
                self.move_algorithm_cursor(target, extend, window, cx);
            }
            "home" => self.move_algorithm_cursor(0, extend, window, cx),
            "end" => self.move_algorithm_cursor(text.len(), extend, window, cx),
            "backspace" => {
                if let Some(range) = selection {
                    self.replace_algorithm_query_range(range.start, range.end, "", window, cx);
                } else if cursor > 0 {
                    let previous = previous_char_boundary(&text, cursor);
                    self.replace_algorithm_query_range(previous, cursor, "", window, cx);
                }
            }
            "delete" => {
                if let Some(range) = selection {
                    self.replace_algorithm_query_range(range.start, range.end, "", window, cx);
                } else if cursor < text.len() {
                    let next = next_char_boundary(&text, cursor);
                    self.replace_algorithm_query_range(cursor, next, "", window, cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
    }
}
