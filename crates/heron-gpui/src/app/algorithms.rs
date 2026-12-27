use std::ops::Range;
use std::path::Path;
use std::sync::Arc;

use gpui::{
    div, fill, point, prelude::*, px, relative, rgb, rgba, size, AnyElement, Bounds, Context, Div,
    Element, ElementId, ElementInputHandler, Entity, GlobalElementId, InspectorElementId,
    IntoElement, LayoutId, MouseButton, PaintQuad, ShapedLine, SharedString, Style, TextRun,
    UTF16Selection, Window,
};
use heron_app::{
    build_project_algorithm_index, filter_modules, memory_candidates, merge_code_candidates,
    suggest_index_candidates, AlgorithmIndex, AlgorithmInterface, AlgorithmModule,
    AlgorithmStatusFilter, CodeCandidate, CodeMemory, InterfaceParameter, LinkState, ModuleStatus,
    ParameterKind, Status as CodeMemoryStatus, TheoryReference, ValidationReference,
};

use super::design::{controls, tokens};
use super::{
    code_font, next_char_boundary, normalize_path, offset_from_utf16, offset_to_utf16,
    previous_char_boundary, HeronApp,
};
use crate::app::shell::{rail, rail_heading, rail_item, toolbar, Workspace};

mod rail;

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
    folders: std::collections::HashMap<String, String>,
    extra_cursor: Option<usize>,
    scroll: gpui::ScrollHandle,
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

    fn reload_algorithms_action(&mut self, cx: &mut Context<Self>) {
        self.reload_algorithms(cx);
    }

    pub(super) fn select_algorithm_module(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.algorithm_ui.extra_cursor.take().is_some() {
            cx.notify();
        }
        if self.algorithm_ui.selected_id.as_deref() != Some(id) {
            self.algorithm_ui.selected_id = Some(id.to_string());
            self.invalidate_algorithm_candidates();
            cx.notify();
        }
    }

    fn set_algorithm_filter(&mut self, filter: AlgorithmStatusFilter, cx: &mut Context<Self>) {
        if self.algorithm_ui.filter != filter {
            self.algorithm_ui.filter = filter;
            self.algorithm_ui.reset_list();
            cx.notify();
        }
    }

    fn clear_algorithm_filters(&mut self, cx: &mut Context<Self>) {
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

    pub(super) fn focus_algorithm_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
        self.algorithm_ui.reset_list();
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

impl HeronApp {
    pub(super) fn render_algorithms(&self, docked: bool, cx: &mut Context<Self>) -> Workspace {
        let mut notices = Vec::new();
        if let Some(index) = self.algorithm_ui.index.as_ref() {
            for (position, notice) in index.notices.iter().enumerate() {
                let selector = format!("algorithm-notice-{position}");
                notices.push(
                    div()
                        .debug_selector(move || selector.clone())
                        .flex_none()
                        .w_full()
                        .px(px(tokens::PAGE_PAD))
                        .py(px(tokens::GRID))
                        .bg(rgba(tokens::WARN_SOFT))
                        .text_size(px(tokens::CAPTION))
                        .text_color(rgb(tokens::WARN))
                        .child(notice.clone())
                        .into_any_element(),
                );
            }
        }
        let tools = div()
            .flex_none()
            .w_full()
            .flex()
            .flex_col()
            .child(self.render_algorithm_header(cx))
            .when(!notices.is_empty(), |panel| {
                panel.child(
                    div()
                        .id("algorithm-notices")
                        .flex_none()
                        .max_h(px(3. * tokens::ROW))
                        .overflow_y_scroll()
                        .children(notices),
                )
            });
        self.render_algorithm_body(docked, cx)
            .id("algorithms-panel")
            .selector("algorithms-panel")
            .tools(tools)
    }

    fn render_algorithm_header(&self, cx: &mut Context<Self>) -> AnyElement {
        let (modules, linked) = self
            .algorithm_ui
            .index
            .as_ref()
            .map_or((0, 0), |index| (index.counts.modules, index.counts.linked));
        let mut summary = format!("{modules} 个模块 · {linked} 个引用完整");
        if self.algorithm_ui.index.is_some() && self.algorithm_ui.loading {
            summary.push_str(" · 正在重新索引…");
        }
        toolbar()
            .debug_selector(|| "algorithm-header".to_string())
            .py(px(tokens::GRID))
            .child(
                div()
                    .min_w(px(0.))
                    .max_w(px(40. * tokens::GRID))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .truncate()
                    .font_features(tokens::tnum(&gpui::FontFeatures::default()))
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(tokens::MUTED))
                    .child(summary),
            )
            .child(self.render_algorithm_toolbar(cx))
            .into_any_element()
    }

    /// 上下文条右簇：搜索 → 三个筛选 → 未登记文件开关 → 重新索引。
    fn render_algorithm_toolbar(&self, cx: &mut Context<Self>) -> AnyElement {
        let counts = self
            .algorithm_ui
            .index
            .as_ref()
            .map(|index| index.counts)
            .unwrap_or_default();
        let unregistered = self
            .algorithm_ui
            .index
            .as_ref()
            .map(|index| index.unregistered_total)
            .unwrap_or_default();
        let mut toolbar = div()
            .debug_selector(|| "algorithm-toolbar".to_string())
            .flex_1()
            .min_w(px(0.))
            .flex()
            .flex_row()
            .items_center()
            .flex_wrap()
            .justify_end()
            .gap(px(tokens::GRID))
            .child(self.render_algorithm_search_input(cx))
            .child(
                div()
                    .flex_none()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(tokens::GRID))
                    .child(algorithm_filter_button(
                        "全部",
                        counts.modules,
                        "algorithm-filter-all",
                        AlgorithmStatusFilter::All,
                        self.algorithm_ui.filter == AlgorithmStatusFilter::All,
                        cx,
                    ))
                    .child(algorithm_filter_button(
                        "引用完整",
                        counts.linked,
                        "algorithm-filter-linked",
                        AlgorithmStatusFilter::Linked,
                        self.algorithm_ui.filter == AlgorithmStatusFilter::Linked,
                        cx,
                    ))
                    .child(algorithm_filter_button(
                        "待补充",
                        counts.attention(),
                        "algorithm-filter-attention",
                        AlgorithmStatusFilter::Attention,
                        self.algorithm_ui.filter == AlgorithmStatusFilter::Attention,
                        cx,
                    )),
            );
        if unregistered > 0 {
            let open = self.algorithm_ui.unregistered_open;
            toolbar = toolbar.child(controls::press_button(
                div()
                    .id("algorithm-unregistered-toggle")
                    .aria_label(format!("未登记文件 {unregistered}"))
                    .aria_selected(open)
                    .debug_selector(|| "algorithm-unregistered-toggle".to_string())
                    .role(gpui::Role::Button)
                    .flex_none()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(tokens::GRID))
                    .h(px(controls::INPUT_HEIGHT))
                    .px(px(2. * tokens::GRID))
                    .rounded(px(tokens::CONTROL_RADIUS))
                    .cursor_pointer()
                    .hover(|style| style.bg(rgba(tokens::HOVER_RGBA)))
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(tokens::MUTED))
                    .child(
                        div()
                            .font_features(tokens::tnum(&gpui::FontFeatures::default()))
                            .child(format!("{unregistered} 未登记")),
                    )
                    .child(if open { "▾" } else { "▸" }),
                cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    this.toggle_algorithm_unregistered(cx);
                }),
            ));
        }
        toolbar
            .child(algorithm_action_button(
                if self.algorithm_ui.loading {
                    "索引中…"
                } else {
                    "重新索引"
                },
                "algorithm-reload",
                !self.algorithm_ui.loading,
                self.algorithm_ui.index.is_none() && self.algorithm_ui.error.is_none(),
                Self::reload_algorithms_action,
                cx,
            ))
            .into_any_element()
    }

    fn render_algorithm_search_input(&self, cx: &mut Context<Self>) -> AnyElement {
        let active = self.algorithm_ui.search_active;
        let value = self.algorithm_ui.query.clone();
        let mut input = controls::input("algorithm-search-input", active)
            .flex_1()
            .min_w(px(28. * tokens::GRID))
            .max_w(px(60. * tokens::GRID))
            .track_focus(&self.algorithm_focus)
            .tab_stop(true)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    this.focus_algorithm_search(window, cx);
                }),
            );
        if active {
            input = input
                .on_key_down(cx.listener(Self::on_algorithm_search_key_down))
                .child(AlgorithmSearchInputElement { app: cx.entity() });
        } else if value.is_empty() {
            input = input.child(controls::placeholder(SEARCH_PLACEHOLDER));
        } else {
            input = input.child(controls::value(single_line_display(&value)));
        }
        input.into_any_element()
    }

    fn render_algorithm_body(&self, docked: bool, cx: &mut Context<Self>) -> Workspace {
        if self.algorithm_ui.loading && self.algorithm_ui.index.is_none() {
            return Workspace::new(controls::loading_rows(
                "algorithm-loading",
                "正在索引 code/ 与理论引用…",
            ));
        }
        if let Some(error) = self.algorithm_ui.error.clone() {
            let error_panel = div()
                .id("algorithm-error")
                .debug_selector(|| "algorithm-error".to_string())
                .overflow_y_scroll()
                .flex_1()
                .min_h(px(0.))
                .w_full()
                .p(px(tokens::PAGE_PAD))
                .flex()
                .flex_col()
                .items_start()
                .gap(px(tokens::SECTION_GAP))
                .child(
                    div()
                        .w_full()
                        .p(px(tokens::PAGE_PAD))
                        .bg(rgb(tokens::DANGER).opacity(0.08))
                        .text_size(px(tokens::BODY))
                        .line_height(px(5. * tokens::GRID))
                        .text_color(rgb(tokens::DANGER))
                        .child(error),
                )
                .child(algorithm_action_button(
                    "重新索引",
                    "algorithm-retry",
                    true,
                    true,
                    Self::reload_algorithms_action,
                    cx,
                ));
            return Workspace::new(error_panel);
        }
        if self.algorithm_ui.index.as_ref().is_some_and(|index| {
            index.modules.is_empty()
                && !(index.unregistered_total > 0 && self.algorithm_ui.unregistered_open)
        }) {
            return Workspace::new(controls::empty_state_action(
                "algorithm-empty",
                "还没有可索引的 Python 模块",
                Some("算法模块来自 code/ 下的 .py 实现文件；测试目录与包初始化文件不计入。"),
                Some(algorithm_action_button(
                    "重新索引",
                    "algorithm-retry",
                    !self.algorithm_ui.loading,
                    true,
                    Self::reload_algorithms_action,
                    cx,
                )),
            ));
        }
        if self.algorithm_ui.index.is_some() {
            return self
                .render_algorithm_detail(docked, cx)
                .rail(self.render_algorithm_module_list(cx));
        }
        let waiting = div()
            .debug_selector(|| "algorithm-waiting".to_string())
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .p(px(tokens::PAGE_PAD))
            .text_size(px(tokens::BODY))
            .text_color(rgb(tokens::MUTED))
            .child("打开算法视图后建立索引。");
        Workspace::new(waiting)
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
        let current = self
            .algorithm_ui
            .extra_cursor
            .map(|pos| visible.len() + pos)
            .or_else(|| {
                visible
                    .iter()
                    .position(|m| self.algorithm_ui.selected_id.as_deref() == Some(&m.id))
            })
            .unwrap_or(0);
        for (position, module) in visible.iter().enumerate() {
            let folder = self.algorithm_ui.folders.get(&module.path);
            let selected = self.algorithm_ui.extra_cursor.is_none()
                && self.algorithm_ui.selected_id.as_deref() == Some(module.id.as_str());
            let id = module.id.clone();
            let selector = format!("algorithm-module-{position}");
            let linked = module.resolved_theory() + module.resolved_validation();
            let mut row = rail_item(selected)
                .id(("algorithm-module", position))
                .when(current == position, |row| {
                    super::shell::rail_stop(row, &self.workspace_list_focus)
                })
                .role(gpui::Role::Button)
                .aria_label(format!("{} · {}", module.path, module.status.label()))
                .debug_selector(move || selector.clone())
                .aria_selected(selected)
                .tooltip({
                    let description = format!("{} · {}", module.path, module.status.label());
                    move |_, cx| {
                        cx.new(|_| super::sidebar::NavigationTip(description.clone()))
                            .into()
                    }
                })
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    if this.algorithm_ui.marked_range.is_some() {
                        return;
                    }
                    this.algorithm_ui.clear_input_focus();
                    window.focus(&this.workspace_list_focus, cx);
                    this.select_algorithm_module(&id, cx);
                }))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(2. * tokens::GRID))
                        .child(
                            div()
                                .min_w(px(0.))
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .truncate()
                                .text_ellipsis_middle()
                                .font_family(code_font())
                                .text_size(px(tokens::BODY))
                                .font_weight(if selected {
                                    gpui::FontWeight::MEDIUM
                                } else {
                                    gpui::FontWeight::NORMAL
                                })
                                .text_color(rgb(if selected {
                                    tokens::ACCENT
                                } else {
                                    tokens::TEXT
                                }))
                                .child(module.name.clone()),
                        )
                        .when_some(folder, |line, parent| {
                            line.child(
                                div()
                                    .flex_none()
                                    .max_w(relative(0.52))
                                    .truncate()
                                    .text_ellipsis_middle()
                                    .text_size(px(tokens::CAPTION))
                                    .text_color(rgb(tokens::MUTED))
                                    .child(parent.clone()),
                            )
                        })
                        .when(
                            matches!(
                                module.status,
                                ModuleStatus::Unreadable | ModuleStatus::Partial
                            ),
                            |line| line.child(algorithm_status_chip(module.status)),
                        ),
                )
                .child(
                    div()
                        .flex_none()
                        .w(px(6. * tokens::GRID))
                        .flex()
                        .justify_end()
                        .font_features(tokens::tnum(&gpui::FontFeatures::default()))
                        .text_size(px(tokens::CAPTION))
                        .text_color(rgb(tokens::MUTED))
                        .child(if linked == 0 {
                            "–".into()
                        } else {
                            linked.to_string()
                        }),
                );
            if !selected {
                row = row.hover(|style| style.bg(rgba(tokens::HOVER_RGBA)));
            }
            rows.push(row.into_any_element());
        }
        if visible.is_empty() && !index.modules.is_empty() {
            rows.push(controls::empty_state_action(
                "algorithm-filter-empty",
                "没有匹配的算法模块",
                None,
                Some(algorithm_action_button(
                    "重置筛选",
                    "algorithm-reset-filters",
                    true,
                    false,
                    Self::clear_algorithm_filters,
                    cx,
                )),
            ));
        }

        let mut content = div()
            .id("algorithm-module-list")
            .debug_selector(|| "algorithm-module-list".to_string())
            .track_scroll(&self.algorithm_ui.scroll)
            .when(
                !visible.is_empty() || self.algorithm_ui.unregistered_open,
                |list| {
                    list.aria_label("算法模块，按上下键选择")
                        .on_key_down(cx.listener(Self::on_module_key))
                },
            )
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .children(rows);
        if index.truncated_files > 0 {
            content = content.child(
                div()
                    .debug_selector(|| "algorithm-truncated-note".to_string())
                    .px(px(2. * tokens::GRID))
                    .py(px(tokens::GRID))
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(tokens::MUTED))
                    .child(format!(
                        "已索引前 {} 个实现文件，另有 {} 个超出上限未读取。",
                        index.counts.modules, index.truncated_files
                    )),
            );
        }
        if index.unregistered_total > 0 && self.algorithm_ui.unregistered_open {
            let total = index.unregistered_total;
            let shown = index.unregistered.len();
            let title = if shown < total {
                format!("未登记文件 · 前 {shown} / {total}")
            } else {
                format!("未登记文件 · {total}")
            };
            content = content.child(
                div()
                    .border_t_1()
                    .border_color(rgba(tokens::BORDER_RGBA))
                    .h(px(tokens::BAR))
                    .px(px(tokens::SECTION_GAP))
                    .flex_none()
                    .flex()
                    .items_center()
                    .text_size(px(tokens::BODY))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(rgb(tokens::TEXT))
                    .child(title),
            );
            for (position, file) in index.unregistered.iter().enumerate() {
                let path = file.path.clone();
                let selector = format!("algorithm-unregistered-{position}");
                let description = format!("{} · {}", file.path, file.reason);
                let selected = self.algorithm_ui.extra_cursor == Some(position);
                content = content.child(
                    rail_item(selected)
                        .id(("algorithm-unregistered", position))
                        .when(current == visible.len() + position, |row| {
                            super::shell::rail_stop(row, &self.workspace_list_focus)
                        })
                        .debug_selector(move || selector.clone())
                        .role(gpui::Role::Button)
                        .aria_label(description.clone())
                        .tooltip(move |_, cx| {
                            cx.new(|_| crate::app::sidebar::NavigationTip(description.clone()))
                                .into()
                        })
                        .h(px(tokens::ROW + 4. * tokens::GRID))
                        .flex_col()
                        .items_start()
                        .justify_center()
                        .gap(px(0.))
                        .cursor_pointer()
                        .when(!selected, |row| {
                            row.hover(|style| style.bg(rgba(tokens::HOVER_RGBA)))
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.open_algorithm_source(&path, None, cx);
                        }))
                        .child(
                            div()
                                .w_full()
                                .min_w(px(0.))
                                .truncate()
                                .text_ellipsis_middle()
                                .font_family(code_font())
                                .child(file.path.clone()),
                        )
                        .child(
                            div()
                                .w_full()
                                .min_w(px(0.))
                                .truncate()
                                .text_size(px(tokens::CAPTION))
                                .text_color(rgb(tokens::MUTED))
                                .child(
                                    file.reason
                                        .split('，')
                                        .next()
                                        .unwrap_or_default()
                                        .to_owned(),
                                ),
                        ),
                );
            }
        }

        rail()
            .min_h(px(0.))
            .child(rail_heading("算法模块").child("引用"))
            .child(content)
            .into_any_element()
    }

    fn render_algorithm_detail(&self, docked: bool, cx: &mut Context<Self>) -> Workspace {
        let selected = self.selected_algorithm_module();
        let mut support: Vec<AnyElement> = Vec::new();
        let mut children: Vec<AnyElement> = Vec::new();
        if let Some(module) = selected {
            children.push(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(tokens::GRID))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(2. * tokens::GRID))
                            .child(
                                div()
                                    .min_w(px(0.))
                                    .text_size(px(tokens::TITLE))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(rgb(tokens::TEXT))
                                    .truncate()
                                    .child(module.name.clone()),
                            )
                            .child(algorithm_status_chip(module.status)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(tokens::GRID))
                            .text_size(px(tokens::CAPTION))
                            .text_color(rgb(tokens::MUTED))
                            .child({
                                let path = module.path.clone();
                                controls::press_button(
                                    div()
                                        .id("algorithm-source-open")
                                        .role(gpui::Role::Button)
                                        .aria_label(format!("打开源码 {}", module.path))
                                        .debug_selector(|| "algorithm-source-open".to_string())
                                        .min_w(px(0.))
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .truncate()
                                        .cursor_pointer()
                                        .font_family(code_font())
                                        .text_color(rgb(tokens::ACCENT))
                                        .text_ellipsis_middle()
                                        .child(module.path.clone()),
                                    cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.open_algorithm_source(&path, None, cx);
                                    }),
                                )
                            })
                            .child(
                                div()
                                    .flex_none()
                                    .font_features(tokens::tnum(&gpui::FontFeatures::default()))
                                    .child(format!("· {} 行", module.line_count)),
                            )
                            .children(module.size.map(|size| {
                                div()
                                    .flex_none()
                                    .font_features(tokens::tnum(&gpui::FontFeatures::default()))
                                    .child(format!("· {}", format_bytes(size)))
                                    .into_any_element()
                            })),
                    )
                    .child(
                        div()
                            .whitespace_normal()
                            .line_height(px(5. * tokens::GRID))
                            .text_size(px(tokens::BODY))
                            .text_color(rgb(if module.summary.trim().is_empty() {
                                tokens::MUTED
                            } else {
                                tokens::TEXT
                            }))
                            .child(if module.summary.trim().is_empty() {
                                "该文件没有模块说明。".to_string()
                            } else {
                                module.summary.clone()
                            }),
                    )
                    .child(algorithm_fact_line(&module))
                    .into_any_element(),
            );
            if let Some(error) = module.error.clone() {
                children.push(
                    div()
                        .debug_selector(|| "algorithm-module-error".to_string())
                        .w_full()
                        .p(px(2. * tokens::GRID))
                        .rounded(px(tokens::CONTROL_RADIUS))
                        .bg(rgb(tokens::DANGER).opacity(0.08))
                        .text_size(px(tokens::BODY))
                        .line_height(px(5. * tokens::GRID))
                        .text_color(rgb(tokens::DANGER))
                        .child(error)
                        .into_any_element(),
                );
            }
            let references = if docked { &mut support } else { &mut children };
            references.extend(self.render_algorithm_candidates(&module, cx));
            if !module.missing.is_empty() {
                let mut gaps = div()
                    .debug_selector(|| "algorithm-gaps".to_string())
                    .w_full()
                    .p(px(2. * tokens::GRID))
                    .rounded(px(tokens::CONTROL_RADIUS))
                    .bg(rgba(tokens::WARN_SOFT))
                    .flex()
                    .flex_col()
                    .gap(px(tokens::GRID))
                    .child(
                        div()
                            .text_size(px(tokens::CAPTION))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(rgb(tokens::WARN))
                            .child("待补充"),
                    );
                for gap in &module.missing {
                    gaps = gaps.child(
                        div()
                            .text_size(px(tokens::CAPTION))
                            .line_height(px(5. * tokens::GRID))
                            .text_color(rgb(tokens::MUTED))
                            .child(format!("· {gap}")),
                    );
                }
                gaps = gaps
                    .child(
                        div()
                            .pt(px(tokens::GRID))
                            .text_size(px(tokens::CAPTION))
                            .text_color(rgb(tokens::MUTED))
                            .child("依据现有 docstring 约定填写以下引用后重新索引："),
                    )
                    .child(
                        div()
                            .font_family(code_font())
                            .text_size(px(tokens::CODE))
                            .line_height(px(tokens::CODE_LINE))
                            .text_color(rgb(tokens::MUTED))
                            .child("Theory: theory/…"),
                    )
                    .child(
                        div()
                            .font_family(code_font())
                            .text_size(px(tokens::CODE))
                            .line_height(px(tokens::CODE_LINE))
                            .text_color(rgb(tokens::MUTED))
                            .child("Validation: code/tests/…::test_name"),
                    );
                references.push(gaps.into_any_element());
            }

            let displayed = module.displayed_interfaces();
            if displayed.is_empty() {
                if module.error.is_none() {
                    children.push(
                        div()
                            .debug_selector(|| "algorithm-interfaces-empty".to_string())
                            .child(controls::hint("未发现顶层函数或类方法。"))
                            .into_any_element(),
                    );
                }
            } else {
                let mut interfaces = div().flex().flex_col().gap(px(tokens::GRID));
                if module.showing_private_only() {
                    interfaces =
                        interfaces.child(controls::hint("该文件没有公开接口，以下为内部函数。"));
                }
                for (position, interface) in displayed.iter().enumerate() {
                    interfaces = interfaces.child(self.render_algorithm_interface(
                        &module.path,
                        interface,
                        position,
                        cx,
                    ));
                }
                children.extend(controls::section(
                    "algorithm-section-interfaces",
                    "接口",
                    Some(controls::section_count(displayed.len())),
                    Some(interfaces.into_any_element()),
                ));
            }

            let mut theory = div().flex().flex_col().gap(px(tokens::GRID));
            for (position, reference) in module.theory.iter().enumerate() {
                theory =
                    theory.child(self.render_algorithm_theory_reference(reference, position, cx));
            }
            let theory_meta = {
                let mut meta = div()
                    .min_w(px(0.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(tokens::SECTION_GAP));
                if let Some(title) = module.theory_title.clone() {
                    meta = meta.child(controls::section_note(title));
                }
                meta.child(controls::section_count(module.theory.len()))
                    .into_any_element()
            };
            support.extend(controls::section(
                "algorithm-section-theory",
                "理论引用",
                Some(theory_meta),
                (!module.theory.is_empty()).then(|| theory.into_any_element()),
            ));

            let mut validation = div().flex().flex_col().gap(px(tokens::GRID));
            for (position, reference) in module.validation.iter().enumerate() {
                validation = validation
                    .child(self.render_algorithm_validation_reference(reference, position, cx));
            }
            support.extend(controls::section(
                "algorithm-section-validation",
                "验证",
                Some(controls::section_count(module.validation.len())),
                (!module.validation.is_empty()).then(|| validation.into_any_element()),
            ));

            support.push(
                div()
                    .debug_selector(|| "algorithm-evidence-note".to_string())
                    .w_full()
                    .pt(px(tokens::SECTION_GAP))
                    .border_t_1()
                    .border_color(rgba(tokens::BORDER_RGBA))
                    .text_size(px(tokens::CAPTION))
                    .line_height(px(5. * tokens::GRID))
                    .text_color(rgb(tokens::MUTED))
                    .child("这里只检查理论文件、标题和测试函数是否存在。Heron 未执行测试，也未判断实现是否符合理论。")
                    .into_any_element(),
            );
        } else {
            children.push(controls::empty_state_action(
                "algorithm-detail-placeholder",
                "还没有选择模块",
                Some("从左侧选择模块，或调整搜索和筛选条件。"),
                None,
            ));
        }

        if !docked {
            children.append(&mut support);
        }
        let detail = div()
            .id("algorithm-detail")
            .debug_selector(|| "algorithm-detail".to_string())
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .min_h(px(0.))
            .overflow_y_scroll()
            .p(px(tokens::SECTION_GAP * 2.))
            .flex()
            .flex_col()
            .gap(px(tokens::PAGE_PAD))
            .bg(rgb(tokens::PANEL))
            .children(children);
        let page = Workspace::new(detail);
        if support.is_empty() {
            return page;
        }
        page.details(
            div()
                .debug_selector(|| "algorithm-inspector".into())
                .w(relative(0.27))
                .min_w(px(320.))
                .max_w(px(392.))
                .h_full()
                .flex_none()
                .flex()
                .flex_col()
                .bg(rgb(tokens::SIDEBAR))
                .border_l_1()
                .border_color(rgba(tokens::BORDER_RGBA))
                .child(rail_heading("关联与验证"))
                .child(
                    div()
                        .id("algorithm-inspector-scroll")
                        .flex_1()
                        .min_h(px(0.))
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .p(px(tokens::PAGE_PAD))
                        .gap(px(tokens::PAGE_PAD))
                        .children(support),
                ),
        )
    }

    fn render_algorithm_candidates(
        &self,
        module: &AlgorithmModule,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let lookup = &self.algorithm_ui.candidates;
        let selected = lookup.module_id.as_deref() == Some(module.id.as_str());
        let loading = selected && lookup.loading;
        let completed = selected && lookup.completed;
        let action_label = if selected {
            "重新查找"
        } else {
            "查找相关代码"
        };
        let mut meta = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(tokens::SECTION_GAP));
        if completed {
            meta = meta.child(controls::section_count(lookup.candidates.len()));
        }
        meta = meta.child(algorithm_action_button(
            action_label,
            "algorithm-candidates-find",
            !loading,
            false,
            Self::lookup_algorithm_candidates,
            cx,
        ));

        let mut body = div().flex().flex_col().gap(px(2. * tokens::GRID));
        if !selected {
            body = body.child(controls::hint("按当前模块摘要与接口查找相关实现。"));
        } else if loading {
            body = body.child(
                div()
                    .debug_selector(|| "algorithm-candidates-loading".to_string())
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(tokens::MUTED))
                    .child("正在用 codebase-memory-mcp 查找相关代码位置…"),
            );
        } else {
            if let Some(error) = lookup.provider_error.as_ref() {
                let detail = if lookup.candidates.is_empty() {
                    format!("codebase-memory-mcp 暂不可用：{error}。本地 Python 索引也没有找到匹配接口。")
                } else {
                    format!("codebase-memory-mcp 暂不可用：{error}。以下仅来自本地 Python 候选。")
                };
                body = body.child(
                    div()
                        .debug_selector(|| "algorithm-candidates-error".to_string())
                        .w_full()
                        .p(px(2. * tokens::GRID))
                        .rounded(px(tokens::CONTROL_RADIUS))
                        .bg(rgba(tokens::WARN_SOFT))
                        .text_size(px(tokens::CAPTION))
                        .line_height(px(5. * tokens::GRID))
                        .text_color(rgb(tokens::WARN))
                        .child(detail),
                );
            } else if lookup.memory_hits == 0 && lookup.local_hits > 0 {
                body = body.child(
                    div()
                        .debug_selector(|| "algorithm-candidates-source-note".to_string())
                        .text_size(px(tokens::CAPTION))
                        .text_color(rgb(tokens::MUTED))
                        .child("codebase-memory-mcp 没有返回命中，当前显示本地 Python 候选。"),
                );
            }
            if lookup.candidates.is_empty() {
                body = body.child(
                    div()
                        .debug_selector(|| "algorithm-candidates-empty".to_string())
                        .text_size(px(tokens::CAPTION))
                        .text_color(rgb(tokens::MUTED))
                        .child("没有找到相关代码位置；可打开上方源码手动核对。"),
                );
            } else {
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
                    body = body.child(
                        div()
                            .id(selector.clone())
                            .debug_selector(move || selector.clone())
                            .w_full()
                            .px(px(2. * tokens::GRID))
                            .py(px(2. * tokens::GRID))
                            .rounded(px(tokens::CONTROL_RADIUS))
                            .cursor_pointer()
                            .hover(|style| style.bg(rgba(tokens::HOVER_RGBA)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.open_algorithm_source(&path, Some(line), cx);
                            }))
                            .flex()
                            .flex_col()
                            .gap(px(tokens::GRID))
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(2. * tokens::GRID))
                                    .child(
                                        div()
                                            .min_w(px(0.))
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .truncate()
                                            .font_family(code_font())
                                            .text_size(px(tokens::CODE))
                                            .line_height(px(tokens::CODE_LINE))
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .text_color(rgb(tokens::TEXT))
                                            .child(candidate.symbol.clone()),
                                    )
                                    .child(algorithm_candidate_source_chip(item.source))
                                    .child(div().flex_1().min_w(px(0.)))
                                    .child(
                                        div()
                                            .flex_none()
                                            .font_family(code_font())
                                            .font_features(tokens::tnum(
                                                &gpui::FontFeatures::default(),
                                            ))
                                            .text_size(px(tokens::CAPTION))
                                            .text_color(rgb(tokens::MUTED))
                                            .child(range),
                                    ),
                            )
                            .child(
                                div()
                                    .min_w(px(0.))
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .truncate()
                                    .font_family(code_font())
                                    .text_size(px(tokens::CAPTION))
                                    .text_color(rgb(tokens::ACCENT))
                                    .child(candidate.path.clone()),
                            )
                            .child(
                                div()
                                    .whitespace_normal()
                                    .line_height(px(5. * tokens::GRID))
                                    .text_size(px(tokens::CAPTION))
                                    .text_color(rgb(tokens::MUTED))
                                    .child(candidate.reason.clone()),
                            ),
                    );
                }
            }
        }
        controls::section(
            "algorithm-candidates",
            "相关代码",
            Some(meta.into_any_element()),
            Some(body.into_any_element()),
        )
    }

    fn render_algorithm_interface(
        &self,
        module_path: &str,
        interface: &AlgorithmInterface,
        position: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let interface_selector = format!("algorithm-interface-{position}");
        let mut content = div().flex().flex_col().gap(px(tokens::GRID)).child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(2. * tokens::GRID))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .truncate()
                        .font_family(code_font())
                        .text_size(px(tokens::CODE))
                        .line_height(px(tokens::CODE_LINE))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(rgb(tokens::TEXT))
                        .child(interface.name.clone()),
                )
                .child({
                    let path = module_path.to_string();
                    let line = interface.line;
                    let selector = format!("algorithm-interface-line-{position}");
                    div()
                        .id(selector.clone())
                        .debug_selector(move || selector.clone())
                        .role(gpui::Role::Button)
                        .flex_none()
                        .cursor_pointer()
                        .hover(|style| style.text_color(rgb(tokens::ACCENT)))
                        .font_family(code_font())
                        .font_features(tokens::tnum(&gpui::FontFeatures::default()))
                        .text_size(px(tokens::CAPTION))
                        .text_color(rgb(tokens::MUTED))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.open_algorithm_source(&path, Some(line), cx);
                        }))
                        .child(format!("第 {line} 行"))
                }),
        );
        if !interface.summary.is_empty() {
            content = content.child(
                div()
                    .whitespace_normal()
                    .line_height(px(5. * tokens::GRID))
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(tokens::MUTED))
                    .child(interface.summary.clone()),
            );
        }
        content = content.child(
            div()
                .debug_selector({
                    let selector = format!("algorithm-interface-signature-{position}");
                    move || selector.clone()
                })
                .w_full()
                .px(px(2. * tokens::GRID))
                .py(px(tokens::GRID))
                .rounded(px(tokens::CONTROL_RADIUS))
                .bg(rgb(tokens::CODE_RAIL))
                .font_family(code_font())
                .text_size(px(tokens::CODE))
                .line_height(px(tokens::CODE_LINE))
                .whitespace_normal()
                .text_color(rgb(tokens::TEXT))
                .child(interface.signature.clone()),
        );

        let mut parameters = div()
            .flex_1()
            .min_w(px(0.))
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(tokens::GRID));
        if interface.parameters.is_empty() {
            parameters = parameters.child(
                div()
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(tokens::MUTED))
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
        content = content
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(tokens::GRID))
                    .child(
                        div()
                            .w(px(tokens::ROW))
                            .flex_none()
                            .text_size(px(tokens::CAPTION))
                            .text_color(rgb(tokens::MUTED))
                            .child("输入"),
                    )
                    .child(parameters),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(tokens::GRID))
                    .child(
                        div()
                            .w(px(tokens::ROW))
                            .flex_none()
                            .text_size(px(tokens::CAPTION))
                            .text_color(rgb(tokens::MUTED))
                            .child("输出"),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .font_family(code_font())
                            .text_size(px(tokens::CAPTION))
                            .text_color(rgb(tokens::MUTED))
                            .child(
                                interface
                                    .returns
                                    .clone()
                                    .unwrap_or_else(|| "未标注".to_string()),
                            ),
                    ),
            );

        if !interface.theory.is_empty() || !interface.validation.is_empty() {
            let mut links = div()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(tokens::GRID));
            for (reference_index, reference) in interface.theory.iter().enumerate() {
                let selector = format!("algorithm-interface-{position}-theory-{reference_index}");
                if reference.state == LinkState::Resolved {
                    let path = reference.path.clone();
                    let label = format!("理论 · {}", theory_reference_text(reference));
                    links = links.child(
                        div()
                            .id(selector.clone())
                            .debug_selector(move || selector.clone())
                            .role(gpui::Role::Button)
                            .flex_none()
                            .px(px(tokens::GRID))
                            .py(px(1.))
                            .rounded(px(tokens::CONTROL_RADIUS))
                            .bg(rgb(tokens::ACCENT_SOFT))
                            .cursor_pointer()
                            .hover(|style| style.bg(rgb(tokens::ACCENT_SOFT)))
                            .font_family(code_font())
                            .text_size(px(tokens::CAPTION))
                            .text_color(rgb(tokens::ACCENT))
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
                            .role(gpui::Role::Button)
                            .flex_none()
                            .px(px(tokens::GRID))
                            .py(px(1.))
                            .rounded(px(tokens::CONTROL_RADIUS))
                            .bg(rgb(tokens::ACCENT_SOFT))
                            .cursor_pointer()
                            .hover(|style| style.bg(rgb(tokens::ACCENT_SOFT)))
                            .font_family(code_font())
                            .text_size(px(tokens::CAPTION))
                            .text_color(rgb(tokens::ACCENT))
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
            content = content.child(links);
        }

        div()
            .id(("algorithm-interface", position))
            .debug_selector(move || interface_selector.clone())
            .w_full()
            .py(px(tokens::SECTION_GAP))
            .border_t_1()
            .border_color(rgba(tokens::BORDER_RGBA))
            .child(content)
            .into_any_element()
    }

    fn render_algorithm_theory_reference(
        &self,
        reference: &TheoryReference,
        position: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let resolved = reference.state == LinkState::Resolved;
        let mut row = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(tokens::GRID));
        if resolved {
            let path = reference.path.clone();
            let click_path = path.clone();
            let selector = format!("algorithm-theory-open-{position}");
            row = row.child(
                div()
                    .id(selector.clone())
                    .debug_selector(move || selector.clone())
                    .role(gpui::Role::Button)
                    .flex_1()
                    .min_w(px(30. * tokens::GRID))
                    .whitespace_normal()
                    .cursor_pointer()
                    .font_family(code_font())
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(tokens::ACCENT))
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
                    .role(gpui::Role::Button)
                    .flex_none()
                    .px(px(tokens::GRID))
                    .rounded(px(tokens::CONTROL_RADIUS))
                    .cursor_pointer()
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(tokens::MUTED))
                    .hover(|style| {
                        style
                            .text_color(rgb(tokens::ACCENT))
                            .bg(rgba(tokens::HOVER_RGBA))
                    })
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
                    .min_w(px(30. * tokens::GRID))
                    .whitespace_normal()
                    .font_family(code_font())
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(tokens::DANGER))
                    .child(reference.reference.clone()),
            );
        }
        row = row.child(algorithm_link_state_chip(reference.state));
        let mut content = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(tokens::GRID))
            .child(row);
        if let Some(title) = reference.title.clone() {
            content = content.child(
                div()
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(tokens::MUTED))
                    .child(title),
            );
        }
        if let Some(detail) = reference.detail.clone() {
            content = content.child(
                div()
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(tokens::DANGER))
                    .child(detail),
            );
        }
        div()
            .w_full()
            .px(px(2. * tokens::GRID))
            .py(px(2. * tokens::GRID))
            .rounded(px(tokens::CONTROL_RADIUS))
            .hover(|style| style.bg(rgba(tokens::HOVER_RGBA)))
            .child(content)
            .into_any_element()
    }

    fn render_algorithm_validation_reference(
        &self,
        reference: &ValidationReference,
        position: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let resolved = reference.state == LinkState::Resolved;
        let mut row = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(tokens::GRID));
        if resolved {
            let path = reference.path.clone();
            let click_path = path.clone();
            let line = reference.line;
            let selector = format!("algorithm-validation-open-{position}");
            row = row.child(
                div()
                    .id(selector.clone())
                    .debug_selector(move || selector.clone())
                    .role(gpui::Role::Button)
                    .flex_1()
                    .min_w(px(30. * tokens::GRID))
                    .whitespace_normal()
                    .cursor_pointer()
                    .font_family(code_font())
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(tokens::ACCENT))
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
                    .role(gpui::Role::Button)
                    .flex_none()
                    .px(px(tokens::GRID))
                    .rounded(px(tokens::CONTROL_RADIUS))
                    .cursor_pointer()
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(tokens::MUTED))
                    .hover(|style| {
                        style
                            .text_color(rgb(tokens::ACCENT))
                            .bg(rgba(tokens::HOVER_RGBA))
                    })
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
                    .min_w(px(30. * tokens::GRID))
                    .whitespace_normal()
                    .font_family(code_font())
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(tokens::DANGER))
                    .child(reference.reference.clone()),
            );
        }
        row = row.child(algorithm_link_state_chip(reference.state));
        let mut content = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(tokens::GRID))
            .child(row);
        if let Some(line) = reference.line {
            content = content.child(
                div()
                    .font_features(tokens::tnum(&gpui::FontFeatures::default()))
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(tokens::MUTED))
                    .child(format!("测试函数位于第 {line} 行")),
            );
        }
        if let Some(detail) = reference.detail.clone() {
            content = content.child(
                div()
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(tokens::DANGER))
                    .child(detail),
            );
        }
        div()
            .w_full()
            .px(px(2. * tokens::GRID))
            .py(px(2. * tokens::GRID))
            .rounded(px(tokens::CONTROL_RADIUS))
            .hover(|style| style.bg(rgba(tokens::HOVER_RGBA)))
            .child(content)
            .into_any_element()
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

/// 「全部 / 引用完整 / 待补充」筛选按钮：与搜索框同高，选中态用浅底而不是边框。
fn algorithm_filter_button(
    label: &'static str,
    count: usize,
    selector: &'static str,
    filter: AlgorithmStatusFilter,
    active: bool,
    cx: &mut Context<HeronApp>,
) -> AnyElement {
    let mut button = div()
        .id(selector)
        .debug_selector(move || selector.to_owned())
        .role(gpui::Role::Button)
        .flex_none()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(tokens::GRID))
        .h(px(controls::INPUT_HEIGHT))
        .px(px(2. * tokens::GRID))
        .rounded(px(tokens::CONTROL_RADIUS))
        .cursor_pointer()
        .text_size(px(tokens::CAPTION))
        .aria_label(label)
        .aria_selected(active)
        .child(label)
        .child(
            div()
                .font_features(tokens::tnum(&gpui::FontFeatures::default()))
                .text_color(rgb(if active {
                    tokens::ACCENT
                } else {
                    tokens::DISABLED
                }))
                .child(count.to_string()),
        );
    if active {
        button = button
            .bg(rgb(tokens::ACCENT_SOFT))
            .text_color(rgb(tokens::ACCENT));
    } else {
        button = button
            .text_color(rgb(tokens::MUTED))
            .hover(|style| style.bg(rgba(tokens::HOVER_RGBA)));
    }
    controls::press_button(
        button,
        cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            this.set_algorithm_filter(filter, cx);
        }),
    )
    .into_any_element()
}

/// 页面级动作按钮。`primary` 只给首个可执行动作（索引为空时的重新索引）。
fn algorithm_action_button(
    label: &'static str,
    selector: &'static str,
    enabled: bool,
    primary: bool,
    action: fn(&mut HeronApp, &mut Context<HeronApp>),
    cx: &mut Context<HeronApp>,
) -> AnyElement {
    let frame = div()
        .id(selector)
        .debug_selector(move || selector.to_owned())
        .role(gpui::Role::Button)
        .flex_none()
        .flex()
        .items_center()
        .h(px(controls::INPUT_HEIGHT))
        .px(px(2. * tokens::GRID))
        .rounded(px(tokens::CONTROL_RADIUS))
        .text_size(px(tokens::CAPTION));
    if !enabled {
        return frame
            .text_color(rgb(tokens::DISABLED))
            .child(label)
            .into_any_element();
    }
    let frame = if primary {
        frame
            .bg(rgb(tokens::ACCENT))
            .text_color(rgb(tokens::PANEL))
            .cursor_pointer()
    } else {
        frame
            .text_color(rgb(tokens::ACCENT))
            .cursor_pointer()
            .hover(|style| style.bg(rgba(tokens::HOVER_RGBA)))
    };
    let button = controls::text_button(
        frame,
        label,
        cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            action(this, cx);
        }),
    );
    if primary { button.on_accent() } else { button }.into_any_element()
}

fn algorithm_chip(text: impl Into<SharedString>, background: gpui::Rgba, foreground: u32) -> Div {
    div()
        .flex_none()
        .px(px(tokens::GRID))
        .rounded(px(tokens::GRID))
        .bg(background)
        .text_size(px(tokens::CAPTION))
        .text_color(rgb(foreground))
        .child(text.into())
}

fn algorithm_status_chip(status: ModuleStatus) -> AnyElement {
    let (background, foreground) = match status {
        ModuleStatus::Linked => (rgb(tokens::ACCENT_SOFT), tokens::ACCENT),
        ModuleStatus::Partial | ModuleStatus::Pending => (rgba(tokens::WARN_SOFT), tokens::WARN),
        ModuleStatus::Unreadable => (rgb(tokens::DANGER).opacity(0.08), tokens::DANGER),
    };
    algorithm_chip(status.label(), background, foreground).into_any_element()
}

fn algorithm_link_state_chip(state: LinkState) -> AnyElement {
    let (background, foreground) = if state == LinkState::Resolved {
        (rgba(tokens::HOVER_RGBA), tokens::OK)
    } else {
        (rgb(tokens::DANGER).opacity(0.08), tokens::DANGER)
    };
    algorithm_chip(state.label(), background, foreground).into_any_element()
}

fn algorithm_candidate_source_chip(source: CandidateSource) -> AnyElement {
    let (background, foreground) = match source {
        CandidateSource::CodeMemory => (rgb(tokens::ACCENT_SOFT), tokens::ACCENT),
        CandidateSource::Local => (rgba(tokens::HOVER_RGBA), tokens::MUTED),
    };
    algorithm_chip(source.label(), background, foreground).into_any_element()
}

/// 参数药丸：`name: annotation = default · 可选`，等宽字体、无边框。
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
        .max_w(relative(1.))
        .whitespace_normal()
        .px(px(tokens::GRID))
        .rounded(px(tokens::GRID))
        .bg(rgba(tokens::HOVER_RGBA))
        .font_family(code_font())
        .text_size(px(tokens::CODE))
        .line_height(px(tokens::CODE_LINE))
        .text_color(rgb(tokens::MUTED))
        .child(text)
        .into_any_element()
}

fn parameter_flag(parameter: &InterfaceParameter) -> &'static str {
    match parameter.kind {
        ParameterKind::Variadic => "可变位置",
        ParameterKind::KeywordVariadic => "可变关键字",
        ParameterKind::KeywordOnly if parameter.required => "仅关键字 · 必填",
        ParameterKind::KeywordOnly => "仅关键字 · 可选",
        ParameterKind::Positional if parameter.required => "必填",
        ParameterKind::Positional => "可选",
    }
}

fn theory_reference_text(reference: &TheoryReference) -> String {
    match reference.anchor.as_deref() {
        Some(anchor) => format!("{}#{}", reference.path, anchor),
        None => reference.path.clone(),
    }
}

fn validation_reference_text(reference: &ValidationReference) -> String {
    match reference.test.as_deref() {
        Some(test) => format!("{}::{}", reference.path, test),
        None => reference.path.clone(),
    }
}

fn algorithm_broken_reference_chip(selector: String, label: String) -> AnyElement {
    div()
        .debug_selector(move || selector.clone())
        .max_w(relative(1.))
        .whitespace_normal()
        .px(px(tokens::GRID))
        .rounded(px(tokens::GRID))
        .bg(rgb(tokens::DANGER).opacity(0.08))
        .font_family(code_font())
        .text_size(px(tokens::CAPTION))
        .text_color(rgb(tokens::DANGER))
        .child(label)
        .into_any_element()
}

/// 详情首页的一行事实：接口数（公开 / 内部）、理论、验证的关联进度。
fn algorithm_fact_line(module: &AlgorithmModule) -> AnyElement {
    let numbers = tokens::tnum(&gpui::FontFeatures::default());
    div()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(2. * tokens::GRID))
        .font_features(numbers)
        .text_size(px(tokens::CAPTION))
        .text_color(rgb(tokens::MUTED))
        .child(format!("{} 个接口", module.interfaces.len()))
        .child("·")
        .child(format!(
            "公开 {} / 内部 {}",
            module.public_interface_count(),
            module.private_interface_count()
        ))
        .child("·")
        .child(format!(
            "理论 {}/{}",
            module.resolved_theory(),
            module.theory.len()
        ))
        .child("·")
        .child(format!(
            "验证 {}/{}",
            module.resolved_validation(),
            module.validation.len()
        ))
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
            rgb(tokens::DISABLED).into()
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
            rgb(tokens::ACCENT),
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
                            rgb(tokens::ACCENT).opacity(0.2),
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
