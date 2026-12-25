use std::ops::Range;
use std::path::Path;
use std::sync::Arc;

use gpui::{
    div, fill, point, prelude::*, px, relative, rgb, rgba, size, AnyElement, Bounds, Context,
    CursorStyle, Element, ElementId, ElementInputHandler, Entity, GlobalElementId,
    InspectorElementId, IntoElement, LayoutId, MouseButton, PaintQuad, ShapedLine, SharedString,
    Style, TextRun, UTF16Selection, Window,
};
use heron_app::{
    build_project_algorithm_index, filter_modules, memory_candidates, merge_code_candidates,
    suggest_index_candidates, AlgorithmIndex, AlgorithmInterface, AlgorithmModule,
    AlgorithmStatusFilter, CodeCandidate, CodeMemory, InterfaceParameter, LinkState, ModuleStatus,
    ParameterKind, Status as CodeMemoryStatus, TheoryReference, ValidationReference,
};

use super::{
    code_font, next_char_boundary, normalize_path, offset_from_utf16, offset_to_utf16,
    previous_char_boundary, HeronApp, ACCENT, ACCENT_SOFT, BG, BORDER, ERROR, FAINT, MUTED, PANEL,
    SIDEBAR, TEXT, WARN,
};

const MODULE_PANE_WIDTH: f32 = 252.0;
const FACT_CARD_WIDTH: f32 = 168.0;
const SEARCH_PLACEHOLDER: &str = "搜索模块、接口、理论或测试…";
const CANDIDATE_LIMIT: usize = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CandidateSource {
    CodeMemory,
    Local,
}

impl CandidateSource {
    fn label(self) -> &'static str {
        match self {
            Self::CodeMemory => "codebase-memory-mcp",
            Self::Local => "本地 Python 回退",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct AlgorithmCandidate {
    pub(super) candidate: CodeCandidate,
    pub(super) source: CandidateSource,
}

#[derive(Default)]
pub(super) struct CandidateLookupState {
    pub(super) module_id: Option<String>,
    pub(super) loading: bool,
    pub(super) completed: bool,
    pub(super) candidates: Vec<AlgorithmCandidate>,
    pub(super) provider_error: Option<String>,
    pub(super) memory_hits: usize,
    pub(super) local_hits: usize,
}

pub(super) struct CandidateLookupResult {
    pub(super) candidates: Vec<AlgorithmCandidate>,
    pub(super) provider_error: Option<String>,
    pub(super) memory_hits: usize,
    pub(super) local_hits: usize,
}

#[derive(Default)]
pub(super) struct AlgorithmUiState {
    pub(super) index: Option<AlgorithmIndex>,
    pub(super) loading: bool,
    pub(super) error: Option<String>,
    pub(super) selected_id: Option<String>,
    pub(super) query: String,
    pub(super) filter: AlgorithmStatusFilter,
    pub(super) unregistered_open: bool,
    pub(super) search_active: bool,
    pub(super) requested: bool,
    pub(super) request: u64,
    pub(super) candidates: CandidateLookupState,
    pub(super) candidate_request: u64,
    pub(super) code_memory_status: Option<CodeMemoryStatus>,
    cursor: usize,
    anchor: Option<usize>,
    marked_range: Option<Range<usize>>,
    last_layout: Option<ShapedLine>,
    last_bounds: Option<Bounds<gpui::Pixels>>,
}

impl AlgorithmUiState {
    pub(super) fn clear_input_focus(&mut self) {
        self.search_active = false;
        self.cursor = 0;
        self.anchor = None;
        self.marked_range = None;
        self.last_layout = None;
        self.last_bounds = None;
    }
}

impl HeronApp {
    pub(super) fn reset_algorithms_for_project(&mut self) {
        self.reset_code_outline_for_project();
        self.code_memory.stop();
        self.algorithm_generation = self.algorithm_generation.wrapping_add(1);
        self.algorithm_ui = AlgorithmUiState::default();
    }

    pub(super) fn prepare_code_memory_for_project(&mut self, cx: &mut Context<Self>) {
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

    fn invalidate_algorithm_candidates(&mut self) {
        self.algorithm_ui.candidate_request = self.algorithm_ui.candidate_request.wrapping_add(1);
        self.algorithm_ui.candidates = CandidateLookupState::default();
    }

    pub(super) fn ensure_algorithms_loaded(&mut self, cx: &mut Context<Self>) {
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

    pub(super) fn reload_algorithms(&mut self, cx: &mut Context<Self>) {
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

    pub(super) fn apply_algorithm_index_result(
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
                self.algorithm_ui.index = Some(index);
                self.algorithm_ui.error = None;
            }
            Err(error) => {
                self.algorithm_ui.error = Some(error);
            }
        }
        true
    }

    fn reload_algorithms_action(&mut self, cx: &mut Context<Self>) {
        self.reload_algorithms(cx);
    }

    pub(super) fn select_algorithm_module(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.algorithm_ui.selected_id.as_deref() != Some(id) {
            self.algorithm_ui.selected_id = Some(id.to_string());
            self.invalidate_algorithm_candidates();
            cx.notify();
        }
    }

    fn set_algorithm_filter(&mut self, filter: AlgorithmStatusFilter, cx: &mut Context<Self>) {
        if self.algorithm_ui.filter != filter {
            self.algorithm_ui.filter = filter;
            cx.notify();
        }
    }

    fn clear_algorithm_filters(&mut self, cx: &mut Context<Self>) {
        let previous = self.algorithm_ui.selected_id.clone();
        self.algorithm_ui.query.clear();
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

    fn toggle_algorithm_unregistered(&mut self, cx: &mut Context<Self>) {
        self.algorithm_ui.unregistered_open = !self.algorithm_ui.unregistered_open;
        cx.notify();
    }

    fn open_algorithm_source(&mut self, path: &str, line: Option<u32>, cx: &mut Context<Self>) {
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

    fn selected_algorithm_module(&self) -> Option<AlgorithmModule> {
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

    pub(super) fn lookup_algorithm_candidates(&mut self, cx: &mut Context<Self>) {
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

    pub(super) fn apply_algorithm_candidates_result(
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

    fn focus_algorithm_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    fn algorithm_selection_bytes_for(&self, text: &str) -> Option<Range<usize>> {
        let cursor = clamp_boundary(text, self.algorithm_ui.cursor);
        let anchor = self
            .algorithm_ui
            .anchor
            .map(|anchor| clamp_boundary(text, anchor))?;
        (anchor != cursor).then(|| anchor.min(cursor)..anchor.max(cursor))
    }

    fn replace_algorithm_query_range(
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
        self.algorithm_ui.cursor = start + replacement.len();
        self.algorithm_ui.anchor = None;
        self.algorithm_ui.marked_range = None;
        window.notify_text_input_changed(&self.algorithm_focus);
        window.notify_text_selection_changed(&self.algorithm_focus);
        cx.notify();
    }

    fn move_algorithm_cursor(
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

    pub(super) fn algorithm_text_for_range(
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

    pub(super) fn algorithm_selection_for_input(&self) -> Option<UTF16Selection> {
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

    pub(super) fn algorithm_marked_text_range(&self) -> Option<Range<usize>> {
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

    pub(super) fn algorithm_unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.algorithm_ui.marked_range.take().is_some() {
            window.notify_text_input_changed(&self.algorithm_focus);
            cx.notify();
        }
    }

    pub(super) fn algorithm_replace_input_range(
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

    pub(super) fn algorithm_replace_and_mark_input_range(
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

    pub(super) fn algorithm_bounds_for_range(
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

    pub(super) fn algorithm_character_index_for_point(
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

    pub(super) fn algorithm_text_length_utf16(&self) -> usize {
        if !self.algorithm_ui.search_active {
            return 0;
        }
        self.algorithm_ui.query.encode_utf16().count()
    }

    pub(super) fn algorithm_set_selected_text_range(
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

    pub(super) fn algorithm_accepts_text_input(&self) -> bool {
        self.algorithm_ui.search_active
    }

    pub(super) fn on_algorithm_search_key_down(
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

impl HeronApp {
    pub(super) fn render_algorithms(&self, cx: &mut Context<Self>) -> AnyElement {
        let summary = if let Some(index) = self.algorithm_ui.index.as_ref() {
            let mut value = format!(
                "{} 个模块 · {} 个已关联",
                index.counts.modules, index.counts.linked
            );
            if self.algorithm_ui.loading {
                value.push_str(" · 正在重新索引…");
            }
            value
        } else if self.algorithm_ui.loading {
            "正在索引…".to_string()
        } else {
            "未索引".to_string()
        };
        let mut notices = Vec::new();
        if let Some(index) = self.algorithm_ui.index.as_ref() {
            for (position, notice) in index.notices.iter().enumerate() {
                let selector = format!("algorithm-notice-{position}");
                notices.push(
                    div()
                        .debug_selector(move || selector.clone())
                        .flex_none()
                        .px_4()
                        .py_1()
                        .bg(rgb(0xFFF9EC))
                        .border_b_1()
                        .border_color(rgb(0xF1E2BC))
                        .text_size(px(10.5))
                        .text_color(rgb(WARN))
                        .child(notice.clone())
                        .into_any_element(),
                );
            }
        }
        let body =
            if self.algorithm_ui.loading && self.algorithm_ui.index.is_none() {
                algorithm_message("algorithm-loading", "正在索引 code/ 与理论引用…", MUTED)
            } else if let Some(error) = self.algorithm_ui.error.clone() {
                div()
                    .id("algorithm-error")
                    .debug_selector(|| "algorithm-error".to_string())
                    .flex_1()
                    .min_h(px(0.))
                    .w_full()
                    .p_4()
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap_2()
                    .child(div().text_size(px(12.)).text_color(rgb(ERROR)).child(error))
                    .child(algorithm_action_button(
                        "重新索引",
                        "algorithm-retry",
                        true,
                        false,
                        Self::reload_algorithms_action,
                        cx,
                    ))
                    .into_any_element()
            } else if self
                .algorithm_ui
                .index
                .as_ref()
                .is_some_and(|index| index.modules.is_empty())
            {
                div()
                    .id("algorithm-empty")
                    .debug_selector(|| "algorithm-empty".to_string())
                    .flex_1()
                    .min_h(px(0.))
                    .w_full()
                    .p_4()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(rgb(MUTED))
                            .child("code/ 中还没有可索引的 Python 实现文件。"),
                    )
                    .child(div().text_size(px(10.5)).text_color(rgb(FAINT)).child(
                        "算法模块来自 code/ 的 .py 文件；测试目录与包初始化文件不计入模块。",
                    ))
                    .into_any_element()
            } else if self.algorithm_ui.index.is_some() {
                self.render_algorithm_columns(cx)
            } else {
                algorithm_message("algorithm-waiting", "打开算法视图后建立索引。", MUTED)
            };

        div()
            .id("algorithms-panel")
            .debug_selector(|| "algorithms-panel".to_string())
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .overflow_hidden()
            .flex()
            .flex_col()
            .bg(rgb(BG))
            .child(
                div()
                    .debug_selector(|| "algorithm-header".to_string())
                    .flex_none()
                    .h(px(42.))
                    .px_4()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .bg(rgb(PANEL))
                    .border_b_1()
                    .border_color(rgb(BORDER))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .min_w(px(0.))
                            .gap(px(1.))
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(rgb(TEXT))
                                    .child("算法模块"),
                            )
                            .child(
                                div()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .truncate()
                                    .text_size(px(10.5))
                                    .text_color(rgb(MUTED))
                                    .child("从 code_roots 下的实现与函数 docstring 索引；入口只校验文件、标题和测试函数存在。"),
                            ),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(10.5))
                            .text_color(rgb(MUTED))
                            .child(summary),
                    ),
            )
            .child(self.render_algorithm_toolbar(cx))
            .children(notices)
            .child(body)
            .into_any_element()
    }

    fn render_algorithm_toolbar(&self, cx: &mut Context<Self>) -> AnyElement {
        let counts = self
            .algorithm_ui
            .index
            .as_ref()
            .map(|index| index.counts)
            .unwrap_or_default();
        div()
            .debug_selector(|| "algorithm-toolbar".to_string())
            .flex_none()
            .h(px(42.))
            .px_4()
            .flex()
            .flex_row()
            .items_center()
            .gap_2()
            .bg(rgb(PANEL))
            .border_b_1()
            .border_color(rgb(BORDER))
            .child(self.render_algorithm_search_input(cx))
            .child(div().flex_1().min_w(px(0.)))
            .child(
                div()
                    .flex_none()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_1()
                    .child(algorithm_filter_button(
                        format!("全部 {}", counts.modules),
                        "algorithm-filter-all",
                        AlgorithmStatusFilter::All,
                        self.algorithm_ui.filter == AlgorithmStatusFilter::All,
                        cx,
                    ))
                    .child(algorithm_filter_button(
                        format!("已关联 {}", counts.linked),
                        "algorithm-filter-linked",
                        AlgorithmStatusFilter::Linked,
                        self.algorithm_ui.filter == AlgorithmStatusFilter::Linked,
                        cx,
                    ))
                    .child(algorithm_filter_button(
                        format!("待补充 {}", counts.attention()),
                        "algorithm-filter-attention",
                        AlgorithmStatusFilter::Attention,
                        self.algorithm_ui.filter == AlgorithmStatusFilter::Attention,
                        cx,
                    )),
            )
            .child(algorithm_action_button(
                if self.algorithm_ui.loading {
                    "索引中…"
                } else {
                    "重新索引"
                },
                "algorithm-reload",
                !self.algorithm_ui.loading,
                false,
                Self::reload_algorithms_action,
                cx,
            ))
            .into_any_element()
    }

    fn render_algorithm_search_input(&self, cx: &mut Context<Self>) -> AnyElement {
        let active = self.algorithm_ui.search_active;
        let value = self.algorithm_ui.query.clone();
        let mut input = div()
            .id("algorithm-search-input")
            .debug_selector(|| "algorithm-search-input".to_string())
            .flex_1()
            .min_w(px(160.))
            .max_w(px(340.))
            .h(px(26.))
            .px_2()
            .flex()
            .items_center()
            .rounded_md()
            .border_1()
            .border_color(rgb(if active { ACCENT } else { BORDER }))
            .bg(rgb(if active { 0xFAFBFD } else { PANEL }))
            .text_size(px(11.))
            .text_color(rgb(TEXT))
            .cursor(CursorStyle::IBeam)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    this.focus_algorithm_search(window, cx);
                }),
            );
        if active {
            input = input
                .track_focus(&self.algorithm_focus)
                .on_key_down(cx.listener(Self::on_algorithm_search_key_down))
                .child(AlgorithmSearchInputElement { app: cx.entity() });
        } else if value.is_empty() {
            input = input.child(
                div()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .truncate()
                    .text_size(px(10.5))
                    .text_color(rgb(FAINT))
                    .child(SEARCH_PLACEHOLDER),
            );
        } else {
            input = input.child(
                div()
                    .min_w(px(0.))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .truncate()
                    .text_size(px(11.))
                    .text_color(rgb(TEXT))
                    .child(single_line_display(&value)),
            );
        }
        input.into_any_element()
    }

    fn render_algorithm_columns(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .flex()
            .flex_row()
            .overflow_hidden()
            .child(self.render_algorithm_module_list(cx))
            .child(self.render_algorithm_detail(cx))
            .into_any_element()
    }

    fn render_algorithm_module_list(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(index) = self.algorithm_ui.index.as_ref() else {
            return div().into_any_element();
        };
        let visible = filter_modules(
            &index.modules,
            &self.algorithm_ui.query,
            self.algorithm_ui.filter,
        );
        let mut rows = Vec::new();
        for (position, module) in visible.iter().enumerate() {
            let selected = self.algorithm_ui.selected_id.as_deref() == Some(module.id.as_str());
            let id = module.id.clone();
            let selector = format!("algorithm-module-{position}");
            let summary = if module.summary.trim().is_empty() {
                "无模块说明".to_string()
            } else {
                module.summary.clone()
            };
            let meta = format!(
                "接口 {} · 理论 {}/{} · 验证 {}/{}",
                module.interfaces.len(),
                module.resolved_theory(),
                module.theory.len(),
                module.resolved_validation(),
                module.validation.len()
            );
            rows.push(
                div()
                    .id(("algorithm-module", position))
                    .debug_selector(move || selector.clone())
                    .w_full()
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .px_2()
                    .py_2()
                    .rounded_md()
                    .border_1()
                    .border_color(if selected {
                        rgb(ACCENT).into()
                    } else {
                        rgba(0x00000000)
                    })
                    .bg(if selected {
                        rgb(ACCENT_SOFT).into()
                    } else {
                        rgba(0x00000000)
                    })
                    .cursor_pointer()
                    .hover(|style| style.bg(rgb(if selected { ACCENT_SOFT } else { 0xEDF1F6 })))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.select_algorithm_module(&id, cx);
                    }))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .min_w(px(0.))
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .truncate()
                                    .font_family(code_font())
                                    .text_size(px(11.5))
                                    .text_color(rgb(TEXT))
                                    .child(module.name.clone()),
                            )
                            .child(algorithm_status_chip(module.status)),
                    )
                    .child(
                        div()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .truncate()
                            .font_family(code_font())
                            .text_size(px(10.))
                            .text_color(rgb(MUTED))
                            .child(module.path.clone()),
                    )
                    .child(
                        div()
                            .max_h(px(34.))
                            .overflow_hidden()
                            .whitespace_normal()
                            .line_height(px(17.))
                            .text_size(px(10.5))
                            .text_color(rgb(0x4B5563))
                            .child(summary),
                    )
                    .child(
                        div()
                            .font_family(code_font())
                            .text_size(px(9.5))
                            .text_color(rgb(FAINT))
                            .child(meta),
                    )
                    .into_any_element(),
            );
        }
        if visible.is_empty() {
            rows.push(
                div()
                    .debug_selector(|| "algorithm-filter-empty".to_string())
                    .p_2()
                    .text_size(px(11.))
                    .text_color(rgb(MUTED))
                    .child(
                        if self.algorithm_ui.query.trim().is_empty()
                            && self.algorithm_ui.filter == AlgorithmStatusFilter::All
                        {
                            "code/ 下还没有模块。"
                        } else {
                            "没有匹配的算法模块。"
                        },
                    )
                    .into_any_element(),
            );
        }

        let mut content = div()
            .id("algorithm-module-list")
            .debug_selector(|| "algorithm-module-list".to_string())
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .overflow_y_scroll()
            .p_2()
            .flex()
            .flex_col()
            .gap_1()
            .children(rows);
        if index.truncated_files > 0 {
            content = content.child(
                div()
                    .debug_selector(|| "algorithm-truncated-note".to_string())
                    .px_2()
                    .py_1()
                    .text_size(px(10.))
                    .text_color(rgb(FAINT))
                    .child(format!(
                        "已索引前 {} 个实现文件，另有 {} 个超出上限未读取。",
                        index.counts.modules, index.truncated_files
                    )),
            );
        }
        if index.unregistered_total > 0 {
            let mut unregistered = div()
                .flex()
                .flex_col()
                .gap_1()
                .mt_2()
                .pt_2()
                .border_t_1()
                .border_color(rgb(BORDER))
                .child(
                    div()
                        .id("algorithm-unregistered-toggle")
                        .debug_selector(|| "algorithm-unregistered-toggle".to_string())
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .cursor_pointer()
                        .hover(|style| style.bg(rgb(0xEDF1F6)))
                        .text_size(px(10.5))
                        .text_color(rgb(MUTED))
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.toggle_algorithm_unregistered(cx);
                        }))
                        .child(format!(
                            "{} 未登记文件 {}",
                            if self.algorithm_ui.unregistered_open {
                                "▾"
                            } else {
                                "▸"
                            },
                            index.unregistered_total
                        )),
                );
            if self.algorithm_ui.unregistered_open {
                for (position, file) in index.unregistered.iter().enumerate() {
                    let path = file.path.clone();
                    let selector = format!("algorithm-unregistered-{position}");
                    unregistered = unregistered.child(
                        div()
                            .id(("algorithm-unregistered", position))
                            .debug_selector(move || selector.clone())
                            .w_full()
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .cursor_pointer()
                            .hover(|style| style.bg(rgb(0xEDF1F6)))
                            .flex()
                            .flex_col()
                            .gap(px(1.))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.open_algorithm_source(&path, None, cx);
                            }))
                            .child(
                                div()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .truncate()
                                    .font_family(code_font())
                                    .text_size(px(10.))
                                    .text_color(rgb(ACCENT))
                                    .child(file.path.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(9.5))
                                    .text_color(rgb(FAINT))
                                    .child(file.reason.clone()),
                            ),
                    );
                }
                if index.unregistered_total > index.unregistered.len() {
                    unregistered = unregistered.child(
                        div()
                            .px_2()
                            .text_size(px(10.))
                            .text_color(rgb(FAINT))
                            .child(format!("仅显示前 {} 个。", index.unregistered.len())),
                    );
                }
            }
            content = content.child(unregistered);
        }

        div()
            .w(px(MODULE_PANE_WIDTH))
            .flex_none()
            .h_full()
            .min_h(px(0.))
            .flex()
            .flex_col()
            .bg(rgb(SIDEBAR))
            .border_r_1()
            .border_color(rgb(BORDER))
            .child(content)
            .into_any_element()
    }

    fn render_algorithm_detail(&self, cx: &mut Context<Self>) -> AnyElement {
        let selected = self.selected_algorithm_module();
        let mut children = Vec::new();
        if let Some(module) = selected {
            children.push(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .text_size(px(15.))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(rgb(TEXT))
                                    .child(module.name.clone()),
                            )
                            .child(algorithm_status_chip(module.status)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .child({
                                let path = module.path.clone();
                                div()
                                    .id("algorithm-source-open")
                                    .debug_selector(|| "algorithm-source-open".to_string())
                                    .min_w(px(0.))
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .truncate()
                                    .rounded_md()
                                    .cursor_pointer()
                                    .font_family(code_font())
                                    .text_size(px(10.5))
                                    .text_color(rgb(ACCENT))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.open_algorithm_source(&path, None, cx);
                                    }))
                                    .child(module.path.clone())
                            })
                            .children(module.size.map(|size| {
                                div()
                                    .flex_none()
                                    .font_family(code_font())
                                    .text_size(px(10.))
                                    .text_color(rgb(MUTED))
                                    .child(format!("· {}", format_bytes(size)))
                                    .into_any_element()
                            }))
                            .child(
                                div()
                                    .flex_none()
                                    .font_family(code_font())
                                    .text_size(px(10.))
                                    .text_color(rgb(MUTED))
                                    .child(format!("· {} 行", module.line_count)),
                            ),
                    )
                    .child(
                        div()
                            .whitespace_normal()
                            .line_height(px(20.))
                            .text_size(px(11.5))
                            .text_color(rgb(0x4B5563))
                            .child(if module.summary.trim().is_empty() {
                                "该文件没有模块说明。".to_string()
                            } else {
                                module.summary.clone()
                            }),
                    )
                    .into_any_element(),
            );
            if let Some(error) = module.error.clone() {
                children.push(
                    div()
                        .debug_selector(|| "algorithm-module-error".to_string())
                        .p_2()
                        .rounded_md()
                        .border_1()
                        .border_color(rgb(0xF0D0D0))
                        .bg(rgb(0xFFF7F7))
                        .text_size(px(10.5))
                        .text_color(rgb(ERROR))
                        .child(error)
                        .into_any_element(),
                );
            }
            children.push(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap_2()
                    .child(algorithm_fact(
                        "领域",
                        "未标注 · project.yaml 0.1 不包含领域字段",
                    ))
                    .child(algorithm_fact(
                        "理论主题",
                        module
                            .theory_title
                            .clone()
                            .unwrap_or_else(|| "未解析到理论文档标题".to_string()),
                    ))
                    .child(algorithm_fact(
                        "接口",
                        format!(
                            "{} 个公开 · {} 个内部",
                            module.public_interface_count(),
                            module.private_interface_count()
                        ),
                    ))
                    .child(algorithm_fact(
                        "理论参考",
                        format!(
                            "{}/{} 可解析",
                            module.resolved_theory(),
                            module.theory.len()
                        ),
                    ))
                    .child(algorithm_fact(
                        "验证入口",
                        format!(
                            "{}/{} 可解析",
                            module.resolved_validation(),
                            module.validation.len()
                        ),
                    ))
                    .into_any_element(),
            );
            children.push(self.render_algorithm_candidates(&module, cx));
            if !module.missing.is_empty() {
                let mut gaps = div()
                    .debug_selector(|| "algorithm-gaps".to_string())
                    .p_3()
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(BORDER))
                    .bg(rgb(SIDEBAR))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_size(px(11.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(rgb(TEXT))
                            .child("待补充"),
                    );
                for gap in &module.missing {
                    gaps = gaps.child(
                        div()
                            .text_size(px(10.5))
                            .text_color(rgb(MUTED))
                            .child(format!("· {gap}")),
                    );
                }
                gaps = gaps
                    .child(
                        div()
                            .pt_1()
                            .text_size(px(10.))
                            .text_color(rgb(FAINT))
                            .child("依据现有 docstring 约定填写以下引用后重新索引："),
                    )
                    .child(
                        div()
                            .font_family(code_font())
                            .text_size(px(10.))
                            .text_color(rgb(MUTED))
                            .child("Theory: theory/…"),
                    )
                    .child(
                        div()
                            .font_family(code_font())
                            .text_size(px(10.))
                            .text_color(rgb(MUTED))
                            .child("Validation: code/tests/…::test_name"),
                    );
                children.push(gaps.into_any_element());
            }

            let mut interfaces = vec![algorithm_section_heading("接口", module.interfaces.len())];
            if module.showing_private_only() {
                interfaces.push(
                    div()
                        .text_size(px(10.))
                        .text_color(rgb(FAINT))
                        .child("该文件没有公开接口，以下为内部函数。")
                        .into_any_element(),
                );
            }
            let displayed = module.displayed_interfaces();
            if displayed.is_empty() {
                interfaces.push(
                    div()
                        .debug_selector(|| "algorithm-interfaces-empty".to_string())
                        .text_size(px(10.5))
                        .text_color(rgb(MUTED))
                        .child("未发现顶层函数或类方法。")
                        .into_any_element(),
                );
            } else {
                for (position, interface) in displayed.iter().enumerate() {
                    interfaces.push(self.render_algorithm_interface(
                        &module.path,
                        interface,
                        position,
                        cx,
                    ));
                }
            }
            children.push(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .children(interfaces)
                    .into_any_element(),
            );

            if !module.theory.is_empty() {
                let mut references =
                    vec![algorithm_section_heading("理论参考", module.theory.len())];
                for (position, reference) in module.theory.iter().enumerate() {
                    references
                        .push(self.render_algorithm_theory_reference(reference, position, cx));
                }
                children.push(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .children(references)
                        .into_any_element(),
                );
            }
            if !module.validation.is_empty() {
                let mut references = vec![algorithm_section_heading(
                    "验证入口",
                    module.validation.len(),
                )];
                for (position, reference) in module.validation.iter().enumerate() {
                    references
                        .push(self.render_algorithm_validation_reference(reference, position, cx));
                }
                children.push(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .children(references)
                        .into_any_element(),
                );
            }
            children.push(
                div()
                    .debug_selector(|| "algorithm-evidence-note".to_string())
                    .mt_1()
                    .pt_2()
                    .border_t_1()
                    .border_color(rgb(BORDER))
                    .text_size(px(10.))
                    .line_height(px(17.))
                    .text_color(rgb(FAINT))
                    .child("证据边界：这里只校验理论文件、标题和测试函数是否存在；Heron 未运行测试，也不判断实现是否符合理论。")
                    .into_any_element(),
            );
        } else {
            let filter_active = !self.algorithm_ui.query.trim().is_empty()
                || self.algorithm_ui.filter != AlgorithmStatusFilter::All;
            let mut placeholder = div()
                .debug_selector(|| "algorithm-detail-placeholder".to_string())
                .p_4()
                .flex()
                .flex_col()
                .items_start()
                .gap_2()
                .text_size(px(11.5))
                .text_color(rgb(MUTED))
                .child(if filter_active {
                    "没有匹配的算法模块。"
                } else {
                    "当前筛选结果中没有选中模块，从结果中选择一个模块。"
                });
            if filter_active {
                placeholder = placeholder.child(algorithm_action_button(
                    "清除搜索 / 重置筛选",
                    "algorithm-reset-filters",
                    true,
                    false,
                    |this, cx| this.clear_algorithm_filters(cx),
                    cx,
                ));
            }
            children.push(placeholder.into_any_element());
        }

        div()
            .id("algorithm-detail")
            .debug_selector(|| "algorithm-detail".to_string())
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .min_h(px(0.))
            .overflow_y_scroll()
            .p_4()
            .flex()
            .flex_col()
            .gap_3()
            .bg(rgb(PANEL))
            .children(children)
            .into_any_element()
    }
}

impl HeronApp {
    fn render_algorithm_candidates(
        &self,
        module: &AlgorithmModule,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let lookup = &self.algorithm_ui.candidates;
        let selected = lookup.module_id.as_deref() == Some(module.id.as_str());
        let loading = selected && lookup.loading;
        let completed = selected && lookup.completed;
        let count = if completed {
            lookup.candidates.len().to_string()
        } else {
            String::new()
        };
        let action_label = if selected {
            "重新查找"
        } else {
            "查找相关代码"
        };
        let mut section = div()
            .debug_selector(|| "algorithm-candidates".to_string())
            .mt_2()
            .pt_2()
            .border_t_1()
            .border_color(rgb(BORDER))
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_baseline()
                            .gap_2()
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(rgb(TEXT))
                                    .child("相关代码位置"),
                            )
                            .child(
                                div()
                                    .font_family(code_font())
                                    .text_size(px(10.))
                                    .text_color(rgb(FAINT))
                                    .child(count),
                            ),
                    )
                    .child(algorithm_action_button(
                        action_label,
                        "algorithm-candidates-find",
                        true,
                        false,
                        |this, cx| this.lookup_algorithm_candidates(cx),
                        cx,
                    )),
            );

        if !selected {
            return section
                .child(
                    div()
                        .text_size(px(10.))
                        .line_height(px(17.))
                        .text_color(rgb(FAINT))
                        .child("按当前模块摘要与接口查找相关实现；优先使用 codebase-memory-mcp，缺失或未命中时由本地 Python 索引补齐。"),
                )
                .into_any_element();
        }
        if loading {
            return section
                .child(
                    div()
                        .debug_selector(|| "algorithm-candidates-loading".to_string())
                        .text_size(px(10.5))
                        .text_color(rgb(MUTED))
                        .child("正在用 codebase-memory-mcp 查找相关代码位置…"),
                )
                .into_any_element();
        }

        if let Some(error) = lookup.provider_error.as_ref() {
            let detail = if lookup.candidates.is_empty() {
                format!(
                    "codebase-memory-mcp 暂不可用：{error}。本地 Python 索引也没有找到匹配接口。"
                )
            } else {
                format!("codebase-memory-mcp 暂不可用：{error}。以下仅来自本地 Python 候选。")
            };
            section = section.child(
                div()
                    .debug_selector(|| "algorithm-candidates-error".to_string())
                    .p_2()
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(0xF1E2BC))
                    .bg(rgb(0xFFF9EC))
                    .text_size(px(10.))
                    .line_height(px(17.))
                    .text_color(rgb(WARN))
                    .child(detail),
            );
        } else if lookup.memory_hits == 0 && lookup.local_hits > 0 {
            section = section.child(
                div()
                    .debug_selector(|| "algorithm-candidates-source-note".to_string())
                    .text_size(px(10.))
                    .text_color(rgb(MUTED))
                    .child("codebase-memory-mcp 没有返回命中，当前显示本地 Python 候选。"),
            );
        }

        if lookup.candidates.is_empty() {
            return section
                .child(
                    div()
                        .debug_selector(|| "algorithm-candidates-empty".to_string())
                        .text_size(px(10.5))
                        .text_color(rgb(MUTED))
                        .child("没有找到相关代码位置；可打开上方源码手动核对。"),
                )
                .into_any_element();
        }

        for (position, item) in lookup.candidates.iter().enumerate() {
            let candidate = &item.candidate;
            let path = candidate.path.clone();
            let line = candidate.start;
            let selector = format!("algorithm-candidate-{position}");
            let range = if candidate.end > candidate.start {
                format!("L{}–{}", candidate.start, candidate.end)
            } else {
                format!("L{}", candidate.start)
            };
            section = section.child(
                div()
                    .id(selector.clone())
                    .debug_selector(move || selector.clone())
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(BORDER))
                    .bg(rgb(SIDEBAR))
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .cursor_pointer()
                    .hover(|style| style.bg(rgb(0xEEF2F7)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.open_algorithm_source(&path, Some(line), cx);
                    }))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .min_w(px(0.))
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .min_w(px(0.))
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .truncate()
                                            .font_family(code_font())
                                            .text_size(px(10.5))
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .text_color(rgb(TEXT))
                                            .child(candidate.symbol.clone()),
                                    )
                                    .child(algorithm_candidate_source_chip(item.source)),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .font_family(code_font())
                                    .text_size(px(9.5))
                                    .text_color(rgb(MUTED))
                                    .child(range),
                            ),
                    )
                    .child(
                        div()
                            .font_family(code_font())
                            .text_size(px(9.5))
                            .text_color(rgb(ACCENT))
                            .child(candidate.path.clone()),
                    )
                    .child(
                        div()
                            .whitespace_normal()
                            .text_size(px(9.5))
                            .text_color(rgb(FAINT))
                            .child(candidate.reason.clone()),
                    ),
            );
        }
        section.into_any_element()
    }

    fn render_algorithm_interface(
        &self,
        module_path: &str,
        interface: &AlgorithmInterface,
        position: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut content = vec![div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap_2()
            .child(
                div()
                    .min_w(px(0.))
                    .font_family(code_font())
                    .text_size(px(11.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(rgb(TEXT))
                    .child(interface.name.clone()),
            )
            .child({
                let path = module_path.to_string();
                let line = interface.line;
                let selector = format!("algorithm-interface-line-{position}");
                div()
                    .id(selector.clone())
                    .debug_selector(move || selector.clone())
                    .flex_none()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|style| style.text_color(rgb(ACCENT)))
                    .font_family(code_font())
                    .text_size(px(10.))
                    .text_color(rgb(MUTED))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.open_algorithm_source(&path, Some(line), cx);
                    }))
                    .child(format!("第 {line} 行"))
            })
            .into_any_element()];
        if !interface.summary.is_empty() {
            content.push(
                div()
                    .whitespace_normal()
                    .line_height(px(18.))
                    .text_size(px(10.5))
                    .text_color(rgb(0x4B5563))
                    .child(interface.summary.clone())
                    .into_any_element(),
            );
        }
        content.push(
            div()
                .debug_selector({
                    let selector = format!("algorithm-interface-signature-{position}");
                    move || selector.clone()
                })
                .p_2()
                .rounded_md()
                .border_1()
                .border_color(rgb(BORDER))
                .bg(rgb(SIDEBAR))
                .font_family(code_font())
                .text_size(px(10.5))
                .line_height(px(18.))
                .whitespace_normal()
                .text_color(rgb(TEXT))
                .child(interface.signature.clone())
                .into_any_element(),
        );

        let mut parameters = div()
            .flex_1()
            .min_w(px(0.))
            .flex()
            .flex_row()
            .flex_wrap()
            .gap_1();
        if interface.parameters.is_empty() {
            parameters = parameters.child(
                div()
                    .text_size(px(10.))
                    .text_color(rgb(MUTED))
                    .child("无参数"),
            );
        } else {
            parameters = parameters.children(
                interface
                    .parameters
                    .iter()
                    .map(algorithm_parameter_chip)
                    .collect::<Vec<_>>(),
            );
        }
        content.push(
            div()
                .flex()
                .flex_row()
                .gap_2()
                .child(
                    div()
                        .w(px(34.))
                        .flex_none()
                        .pt(px(2.))
                        .text_size(px(10.))
                        .text_color(rgb(FAINT))
                        .child("输入"),
                )
                .child(parameters)
                .into_any_element(),
        );
        content.push(
            div()
                .flex()
                .flex_row()
                .gap_2()
                .child(
                    div()
                        .w(px(34.))
                        .flex_none()
                        .text_size(px(10.))
                        .text_color(rgb(FAINT))
                        .child("输出"),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .font_family(code_font())
                        .text_size(px(10.))
                        .text_color(rgb(MUTED))
                        .child(
                            interface
                                .returns
                                .clone()
                                .unwrap_or_else(|| "未标注".to_string()),
                        ),
                )
                .into_any_element(),
        );

        if !interface.theory.is_empty() || !interface.validation.is_empty() {
            let mut links = div().flex().flex_row().flex_wrap().gap_1();
            for (reference_index, reference) in interface.theory.iter().enumerate() {
                let selector = format!("algorithm-interface-{position}-theory-{reference_index}");
                if reference.state == LinkState::Resolved {
                    let path = reference.path.clone();
                    let label = format!("理论 · {}", theory_reference_text(reference));
                    links = links.child(
                        div()
                            .id(selector.clone())
                            .debug_selector(move || selector.clone())
                            .px(px(6.))
                            .py(px(1.))
                            .rounded_md()
                            .border_1()
                            .border_color(rgb(0xBFD0FA))
                            .bg(rgb(ACCENT_SOFT))
                            .cursor_pointer()
                            .hover(|style| style.border_color(rgb(ACCENT)))
                            .font_family(code_font())
                            .text_size(px(9.5))
                            .text_color(rgb(ACCENT))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.open_algorithm_source(&path, None, cx);
                            }))
                            .child(label),
                    );
                } else {
                    links = links.child(algorithm_broken_reference_chip(
                        selector,
                        format!(
                            "理论 · {}（{}）",
                            reference.reference,
                            reference.state.label()
                        ),
                    ));
                }
            }
            for (reference_index, reference) in interface.validation.iter().enumerate() {
                let selector =
                    format!("algorithm-interface-{position}-validation-{reference_index}");
                if reference.state == LinkState::Resolved {
                    let path = reference.path.clone();
                    let line = reference.line;
                    let label = format!("验证 · {}", validation_reference_text(reference));
                    links = links.child(
                        div()
                            .id(selector.clone())
                            .debug_selector(move || selector.clone())
                            .px(px(6.))
                            .py(px(1.))
                            .rounded_md()
                            .border_1()
                            .border_color(rgb(0xBFD0FA))
                            .bg(rgb(ACCENT_SOFT))
                            .cursor_pointer()
                            .hover(|style| style.border_color(rgb(ACCENT)))
                            .font_family(code_font())
                            .text_size(px(9.5))
                            .text_color(rgb(ACCENT))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.open_algorithm_source(&path, line, cx);
                            }))
                            .child(label),
                    );
                } else {
                    links = links.child(algorithm_broken_reference_chip(
                        selector,
                        format!(
                            "验证 · {}（{}）",
                            reference.reference,
                            reference.state.label()
                        ),
                    ));
                }
            }
            content.push(links.into_any_element());
        }

        div()
            .id(("algorithm-interface", position))
            .debug_selector({
                let selector = format!("algorithm-interface-{position}");
                move || selector.clone()
            })
            .py_2()
            .border_b_1()
            .border_color(rgb(0xECF0F4))
            .flex()
            .flex_col()
            .gap_2()
            .children(content)
            .into_any_element()
    }

    fn render_algorithm_theory_reference(
        &self,
        reference: &TheoryReference,
        position: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let resolved = reference.state == LinkState::Resolved;
        let mut row = div().flex().flex_row().flex_wrap().items_center().gap_2();
        if resolved {
            let path = reference.path.clone();
            let click_path = path.clone();
            let selector = format!("algorithm-theory-open-{position}");
            row = row.child(
                div()
                    .id(selector.clone())
                    .debug_selector(move || selector.clone())
                    .flex_1()
                    .min_w(px(120.))
                    .whitespace_normal()
                    .rounded_md()
                    .cursor_pointer()
                    .font_family(code_font())
                    .text_size(px(10.))
                    .text_color(rgb(ACCENT))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.open_algorithm_source(&click_path, None, cx);
                    }))
                    .child(theory_reference_text(reference)),
            );
            let action_selector = format!("algorithm-theory-action-{position}");
            row = row.child(
                div()
                    .id(action_selector.clone())
                    .debug_selector(move || action_selector.clone())
                    .flex_none()
                    .px_1()
                    .rounded_md()
                    .cursor_pointer()
                    .text_size(px(10.))
                    .text_color(rgb(MUTED))
                    .hover(|style| style.text_color(rgb(ACCENT)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.open_algorithm_source(&path, None, cx);
                    }))
                    .child("打开文档"),
            );
        } else {
            let selector = format!("algorithm-theory-broken-{position}");
            row = row.child(
                div()
                    .debug_selector(move || selector.clone())
                    .flex_1()
                    .min_w(px(120.))
                    .whitespace_normal()
                    .font_family(code_font())
                    .text_size(px(10.))
                    .text_color(rgb(ERROR))
                    .child(reference.reference.clone()),
            );
        }
        row = row.child(algorithm_link_state_chip(reference.state));
        let mut content = div()
            .py_2()
            .border_b_1()
            .border_color(rgb(0xECF0F4))
            .flex()
            .flex_col()
            .gap_1()
            .child(row);
        if let Some(title) = reference.title.clone() {
            content = content.child(div().text_size(px(10.)).text_color(rgb(FAINT)).child(title));
        }
        if let Some(detail) = reference.detail.clone() {
            content = content.child(
                div()
                    .text_size(px(10.))
                    .text_color(rgb(ERROR))
                    .child(detail),
            );
        }
        content.into_any_element()
    }

    fn render_algorithm_validation_reference(
        &self,
        reference: &ValidationReference,
        position: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let resolved = reference.state == LinkState::Resolved;
        let mut row = div().flex().flex_row().flex_wrap().items_center().gap_2();
        if resolved {
            let path = reference.path.clone();
            let click_path = path.clone();
            let line = reference.line;
            let selector = format!("algorithm-validation-open-{position}");
            row = row.child(
                div()
                    .id(selector.clone())
                    .debug_selector(move || selector.clone())
                    .flex_1()
                    .min_w(px(120.))
                    .whitespace_normal()
                    .rounded_md()
                    .cursor_pointer()
                    .font_family(code_font())
                    .text_size(px(10.))
                    .text_color(rgb(ACCENT))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.open_algorithm_source(&click_path, line, cx);
                    }))
                    .child(validation_reference_text(reference)),
            );
            let action_selector = format!("algorithm-validation-action-{position}");
            row = row.child(
                div()
                    .id(action_selector.clone())
                    .debug_selector(move || action_selector.clone())
                    .flex_none()
                    .px_1()
                    .rounded_md()
                    .cursor_pointer()
                    .text_size(px(10.))
                    .text_color(rgb(MUTED))
                    .hover(|style| style.text_color(rgb(ACCENT)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.open_algorithm_source(&path, line, cx);
                    }))
                    .child("打开测试"),
            );
        } else {
            let selector = format!("algorithm-validation-broken-{position}");
            row = row.child(
                div()
                    .debug_selector(move || selector.clone())
                    .flex_1()
                    .min_w(px(120.))
                    .whitespace_normal()
                    .font_family(code_font())
                    .text_size(px(10.))
                    .text_color(rgb(ERROR))
                    .child(reference.reference.clone()),
            );
        }
        row = row.child(algorithm_link_state_chip(reference.state));
        let mut content = div()
            .py_2()
            .border_b_1()
            .border_color(rgb(0xECF0F4))
            .flex()
            .flex_col()
            .gap_1()
            .child(row);
        if let Some(line) = reference.line {
            content = content.child(
                div()
                    .text_size(px(10.))
                    .text_color(rgb(FAINT))
                    .child(format!("测试函数位于第 {line} 行")),
            );
        }
        if let Some(detail) = reference.detail.clone() {
            content = content.child(
                div()
                    .text_size(px(10.))
                    .text_color(rgb(ERROR))
                    .child(detail),
            );
        }
        content.into_any_element()
    }
}

fn reconcile_algorithm_selection(
    index: &AlgorithmIndex,
    selected_id: Option<&str>,
    query: &str,
    filter: AlgorithmStatusFilter,
) -> Option<String> {
    if index.modules.is_empty() {
        return None;
    }
    if let Some(selected) = selected_id {
        if index.modules.iter().any(|module| module.id == selected) {
            return Some(selected.to_string());
        }
    }
    let visible = filter_modules(&index.modules, query, filter);
    visible
        .iter()
        .find(|module| module.status == ModuleStatus::Linked)
        .or_else(|| visible.first())
        .map(|module| module.id.clone())
}

fn push_query_text(parts: &mut Vec<String>, text: &str, limit: usize) {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return;
    }
    let clipped = trimmed.chars().take(limit).collect::<String>();
    if !parts.contains(&clipped) {
        parts.push(clipped);
    }
}

fn algorithm_module_query(module: &AlgorithmModule) -> String {
    let mut parts = Vec::new();
    push_query_text(&mut parts, &module.summary, 400);
    push_query_text(&mut parts, &module.doc, 600);
    let mut interfaces = module
        .interfaces
        .iter()
        .filter(|interface| interface.is_public)
        .collect::<Vec<_>>();
    if interfaces.is_empty() {
        interfaces.extend(module.interfaces.iter());
    }
    for interface in interfaces.into_iter().take(8) {
        let mut detail = interface.name.clone();
        if !interface.summary.trim().is_empty() {
            detail.push_str(": ");
            detail.push_str(interface.summary.trim());
        } else if !interface.doc.trim().is_empty() {
            detail.push_str(": ");
            detail.push_str(interface.doc.trim());
        }
        push_query_text(&mut parts, &detail, 220);
    }
    if parts.is_empty() {
        push_query_text(&mut parts, &module.name.replace('_', " "), 200);
        push_query_text(&mut parts, &module.path, 260);
    }
    parts.join("\n").chars().take(1600).collect()
}

fn lookup_code_candidates(
    root: &Path,
    module: &AlgorithmModule,
    modules: &[AlgorithmModule],
    memory: &CodeMemory,
) -> CandidateLookupResult {
    let query = algorithm_module_query(module);
    let (remote_candidates, provider_error) =
        match memory.locate(root, &query, Some(CANDIDATE_LIMIT as u32)) {
            Ok(locations) => (memory_candidates(&locations), None),
            Err(error) => (Vec::new(), Some(error)),
        };
    let local_candidates = suggest_index_candidates(&query, modules, CANDIDATE_LIMIT);
    let merged = merge_code_candidates(&remote_candidates, &local_candidates, CANDIDATE_LIMIT);
    let mut memory_hits = 0usize;
    let mut local_hits = 0usize;
    let candidates = merged
        .into_iter()
        .map(|candidate| {
            let source = if remote_candidates.contains(&candidate) {
                memory_hits += 1;
                CandidateSource::CodeMemory
            } else {
                local_hits += 1;
                CandidateSource::Local
            };
            AlgorithmCandidate { candidate, source }
        })
        .collect();
    CandidateLookupResult {
        candidates,
        provider_error,
        memory_hits,
        local_hits,
    }
}

fn algorithm_parameter_chip(parameter: &InterfaceParameter) -> AnyElement {
    let mut text = parameter.name.clone();
    if let Some(annotation) = parameter.annotation.as_deref() {
        text.push_str(": ");
        text.push_str(annotation);
    }
    if let Some(default) = parameter.default_value.as_deref() {
        text.push_str(" = ");
        text.push_str(default);
    }
    text.push_str(" · ");
    text.push_str(parameter_flag(parameter));
    div()
        .px(px(5.))
        .py(px(1.))
        .rounded_md()
        .border_1()
        .border_color(rgb(BORDER))
        .bg(rgb(PANEL))
        .font_family(code_font())
        .text_size(px(9.5))
        .text_color(rgb(MUTED))
        .child(text)
        .into_any_element()
}

fn parameter_flag(parameter: &InterfaceParameter) -> &'static str {
    match parameter.kind {
        ParameterKind::Variadic => "可变位置",
        ParameterKind::KeywordVariadic => "可变关键字",
        ParameterKind::KeywordOnly => "仅关键字",
        ParameterKind::Positional => {
            if parameter.required {
                "必填"
            } else {
                "可选"
            }
        }
    }
}

fn theory_reference_text(reference: &TheoryReference) -> String {
    match reference.anchor.as_deref() {
        Some(anchor) => format!("{}#{anchor}", reference.path),
        None => reference.path.clone(),
    }
}

fn validation_reference_text(reference: &ValidationReference) -> String {
    match reference.test.as_deref() {
        Some(test) => format!("{}::{test}", reference.path),
        None => reference.path.clone(),
    }
}

fn algorithm_broken_reference_chip(selector: String, label: String) -> AnyElement {
    div()
        .debug_selector(move || selector.clone())
        .px(px(6.))
        .py(px(1.))
        .rounded_md()
        .border_1()
        .border_color(rgb(0xF0D0D0))
        .bg(rgb(0xFFF7F7))
        .font_family(code_font())
        .text_size(px(9.5))
        .text_color(rgb(ERROR))
        .child(label)
        .into_any_element()
}

fn algorithm_link_state_chip(state: LinkState) -> AnyElement {
    let resolved = state == LinkState::Resolved;
    div()
        .flex_none()
        .px(px(4.))
        .py(px(1.))
        .rounded_md()
        .border_1()
        .border_color(rgb(if resolved { 0xBFD0FA } else { 0xF0D0D0 }))
        .bg(rgb(if resolved { ACCENT_SOFT } else { 0xFFF7F7 }))
        .text_size(px(9.5))
        .text_color(rgb(if resolved { ACCENT } else { ERROR }))
        .child(state.label())
        .into_any_element()
}

fn algorithm_status_chip(status: ModuleStatus) -> AnyElement {
    let (border, background, color) = match status {
        ModuleStatus::Linked => (0xBFD0FA, ACCENT_SOFT, ACCENT),
        ModuleStatus::Partial => (BORDER, PANEL, 0x374151),
        ModuleStatus::Pending => (0xF1E2BC, 0xFFF9EC, WARN),
        ModuleStatus::Unreadable => (0xF0D0D0, 0xFFF7F7, ERROR),
    };
    div()
        .flex_none()
        .px(px(5.))
        .py(px(1.))
        .rounded_md()
        .border_1()
        .border_color(rgb(border))
        .bg(rgb(background))
        .text_size(px(9.5))
        .text_color(rgb(color))
        .child(status.label())
        .into_any_element()
}

fn algorithm_candidate_source_chip(source: CandidateSource) -> AnyElement {
    let (border, background, color) = match source {
        CandidateSource::CodeMemory => (0xBFD0FA, ACCENT_SOFT, ACCENT),
        CandidateSource::Local => (BORDER, PANEL, MUTED),
    };
    div()
        .flex_none()
        .px(px(5.))
        .py(px(1.))
        .rounded_md()
        .border_1()
        .border_color(rgb(border))
        .bg(rgb(background))
        .text_size(px(9.))
        .text_color(rgb(color))
        .child(source.label())
        .into_any_element()
}

fn algorithm_section_heading(label: &str, count: usize) -> AnyElement {
    div()
        .mt_2()
        .pt_2()
        .border_t_1()
        .border_color(rgb(BORDER))
        .flex()
        .flex_row()
        .items_baseline()
        .gap_2()
        .child(
            div()
                .text_size(px(11.))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(rgb(TEXT))
                .child(label.to_string()),
        )
        .child(
            div()
                .font_family(code_font())
                .text_size(px(10.))
                .text_color(rgb(FAINT))
                .child(count.to_string()),
        )
        .into_any_element()
}

fn algorithm_fact(label: &str, value: impl Into<String>) -> AnyElement {
    div()
        .w(px(FACT_CARD_WIDTH))
        .min_h(px(48.))
        .px_2()
        .py(px(6.))
        .rounded_md()
        .border_1()
        .border_color(rgb(BORDER))
        .bg(rgb(SIDEBAR))
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(
            div()
                .text_size(px(9.5))
                .text_color(rgb(FAINT))
                .child(label.to_string()),
        )
        .child(
            div()
                .whitespace_normal()
                .text_size(px(10.5))
                .text_color(rgb(TEXT))
                .child(value.into()),
        )
        .into_any_element()
}

fn algorithm_filter_button(
    label: String,
    selector: &'static str,
    filter: AlgorithmStatusFilter,
    active: bool,
    cx: &mut Context<HeronApp>,
) -> AnyElement {
    div()
        .id(selector)
        .debug_selector(move || selector.to_string())
        .h(px(24.))
        .px_2()
        .flex()
        .items_center()
        .rounded_md()
        .border_1()
        .border_color(if active {
            rgb(BORDER).into()
        } else {
            rgba(0x00000000)
        })
        .bg(if active {
            rgb(PANEL).into()
        } else {
            rgba(0x00000000)
        })
        .cursor_pointer()
        .hover(|style| style.bg(rgb(0xEEF2F7)))
        .text_size(px(10.5))
        .text_color(rgb(if active { TEXT } else { MUTED }))
        .on_click(cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            this.set_algorithm_filter(filter, cx);
        }))
        .child(label)
        .into_any_element()
}

fn algorithm_action_button(
    label: impl Into<SharedString>,
    selector: &'static str,
    enabled: bool,
    primary: bool,
    action: fn(&mut HeronApp, &mut Context<HeronApp>),
    cx: &mut Context<HeronApp>,
) -> AnyElement {
    let label = label.into();
    let (border, background, color) = if primary {
        (
            if enabled { ACCENT } else { 0xCBD5E1 },
            if enabled { ACCENT } else { 0xCBD5E1 },
            PANEL,
        )
    } else {
        (BORDER, PANEL, if enabled { 0x374151 } else { FAINT })
    };
    let mut button = div()
        .id(selector)
        .debug_selector(move || selector.to_string())
        .h(px(26.))
        .px_2()
        .flex()
        .items_center()
        .rounded_md()
        .border_1()
        .border_color(rgb(border))
        .bg(rgb(background))
        .cursor(if enabled {
            CursorStyle::PointingHand
        } else {
            CursorStyle::Arrow
        })
        .text_size(px(10.5))
        .text_color(rgb(color))
        .child(label);
    if enabled {
        button = button
            .hover(|style| style.bg(rgb(0xEEF2F7)))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                action(this, cx);
            }));
    }
    button.into_any_element()
}

fn algorithm_message(selector: &'static str, text: &str, color: u32) -> AnyElement {
    div()
        .id(selector)
        .debug_selector(move || selector.to_string())
        .flex_1()
        .min_h(px(0.))
        .w_full()
        .p_4()
        .text_size(px(12.))
        .text_color(rgb(color))
        .child(text.to_string())
        .into_any_element()
}

fn format_bytes(size: u64) -> String {
    if size < 1024 {
        format!("{size} B")
    } else if size < 1024 * 1024 {
        format!("{:.1} KiB", size as f64 / 1024.0)
    } else {
        format!("{:.1} MiB", size as f64 / (1024.0 * 1024.0))
    }
}

fn sanitize_single_line(text: &str) -> String {
    text.chars()
        .map(|character| match character {
            '\r' | '\n' | '\t' => ' ',
            other => other,
        })
        .collect()
}

fn single_line_display(text: &str) -> String {
    sanitize_single_line(text)
}

fn clamp_boundary(text: &str, mut index: usize) -> usize {
    index = index.min(text.len());
    while index > 0 && !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}

struct AlgorithmSearchInputElement {
    app: Entity<HeronApp>,
}

struct AlgorithmSearchInputPrepaint {
    line: ShapedLine,
    selection: Option<PaintQuad>,
    cursor: PaintQuad,
    scroll_x: gpui::Pixels,
}

impl Element for AlgorithmSearchInputElement {
    type RequestLayoutState = ();
    type PrepaintState = AlgorithmSearchInputPrepaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut gpui::App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = window.line_height().max(px(20.)).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<gpui::Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut gpui::App,
    ) -> Self::PrepaintState {
        let app = self.app.read(cx);
        let style = window.text_style();
        let text = app.algorithm_ui.query.clone();
        let display_text: SharedString = if text.is_empty() {
            SEARCH_PLACEHOLDER.into()
        } else {
            single_line_display(&text).into()
        };
        let display_color = if text.is_empty() {
            rgb(FAINT).into()
        } else {
            style.color
        };
        let run = TextRun {
            len: display_text.len(),
            font: style.font(),
            color: display_color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let font_pixels = style.font_size.to_pixels(window.rem_size());
        let line = window
            .text_system()
            .shape_line(display_text, font_pixels, &[run], None);
        let cursor_index = if text.is_empty() {
            0
        } else {
            clamp_boundary(&text, app.algorithm_ui.cursor)
        };
        let cursor_x = line.x_for_index(cursor_index);
        let max_visible_x = (bounds.size.width - px(12.)).max(px(0.));
        let scroll_x = if cursor_x > max_visible_x {
            cursor_x - max_visible_x
        } else {
            px(0.)
        };
        let visible_cursor_x = (cursor_x - scroll_x).max(px(0.));
        let cursor = fill(
            Bounds::new(
                point(bounds.left() + visible_cursor_x, bounds.top() + px(2.)),
                size(px(1.5), bounds.size.height - px(4.)),
            ),
            rgb(ACCENT),
        );
        let selection = if text.is_empty() {
            None
        } else {
            app.algorithm_selection_bytes_for(&text)
                .filter(|range| range.end > range.start)
                .and_then(|range| {
                    let start_x = (line.x_for_index(range.start) - scroll_x).max(px(0.));
                    let end_x = (line.x_for_index(range.end) - scroll_x).max(start_x);
                    (end_x > start_x).then(|| {
                        fill(
                            Bounds::from_corners(
                                point(bounds.left() + start_x, bounds.top() + px(2.)),
                                point(bounds.left() + end_x, bounds.bottom() - px(2.)),
                            ),
                            rgba(0x2563EB33),
                        )
                    })
                })
        };
        AlgorithmSearchInputPrepaint {
            line,
            selection,
            cursor,
            scroll_x,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<gpui::Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut gpui::App,
    ) {
        let focus_handle = self.app.read(cx).algorithm_focus.clone();
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.app.clone()),
            cx,
        );
        if let Some(selection) = &prepaint.selection {
            window.paint_quad(selection.clone());
        }
        prepaint
            .line
            .paint(
                point(bounds.left() - prepaint.scroll_x, bounds.top()),
                bounds.size.height,
                gpui::TextAlign::Left,
                None,
                window,
                cx,
            )
            .ok();
        let focused = focus_handle.is_focused(window);
        if focused {
            window.paint_quad(prepaint.cursor.clone());
        }
        let line = prepaint.line.clone();
        self.app.update(cx, |app, _| {
            app.algorithm_ui.last_layout = Some(line);
            app.algorithm_ui.last_bounds = Some(bounds);
            if !focused && app.algorithm_ui.marked_range.is_some() {
                app.algorithm_ui.marked_range = None;
            }
        });
    }
}
