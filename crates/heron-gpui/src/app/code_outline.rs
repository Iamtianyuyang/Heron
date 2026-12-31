use std::ops::Range;
use std::sync::Arc;

use gpui::{
    div, fill, point, prelude::*, px, relative, rgb, rgba, size, uniform_list, AnyElement, Bounds,
    Context, CursorStyle, Element, ElementId, ElementInputHandler, Entity, FocusHandle,
    GlobalElementId, InspectorElementId, IntoElement, LayoutId, MouseButton, PaintQuad, ShapedLine,
    SharedString, Style, TextRun, UTF16Selection, Window,
};
use heron_app::{
    code_language_label, extract_code_symbols, filter_code_symbols, has_cbm_source_extension,
    outline_report_from_memory, CodeSymbol, CodeSymbolKind, CodeSymbolLanguage, CodeSymbolReport,
    Outline,
};

use super::design::tokens::{self, ACCENT, ACCENT_SOFT, DISABLED as FAINT, MUTED, PANEL, TEXT};
use super::{
    code_font, next_char_boundary, offset_from_utf16, offset_to_utf16, previous_char_boundary,
    CenterView, HeronApp,
};

const OUTLINE_FILTER_PLACEHOLDER: &str = "筛选类、函数、方法…";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum SidebarMode {
    Relations,
    #[default]
    Files,
    Outline,
    Paper,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum OutlineProvider {
    Memory,
    Local,
    Loading,
    Unavailable,
    Error,
}

pub(super) struct OutlineUiState {
    pub(super) sidebar_mode: SidebarMode,
    pub(super) filter: String,
    pub(super) filter_active: bool,
    pub(super) source_path: Option<String>,
    pub(super) source_content: String,
    pub(super) dirty: bool,
    pub(super) stale: bool,
    pub(super) loading: bool,
    pub(super) error: Option<String>,
    pub(super) local_report: Option<CodeSymbolReport>,
    pub(super) memory_report: Option<CodeSymbolReport>,
    pub(super) remote: Option<Outline>,
    pub(super) visible_symbols: Vec<CodeSymbol>,
    selected_row: Option<usize>,
    row_focus: Option<FocusHandle>,
    pub(super) generation: u64,
    pub(super) request: u64,
    cursor: usize,
    anchor: Option<usize>,
    marked_range: Option<Range<usize>>,
    last_layout: Option<ShapedLine>,
    last_bounds: Option<Bounds<gpui::Pixels>>,
}

impl Default for OutlineUiState {
    fn default() -> Self {
        Self {
            sidebar_mode: SidebarMode::Files,
            filter: String::new(),
            filter_active: false,
            source_path: None,
            source_content: String::new(),
            dirty: false,
            stale: false,
            loading: false,
            error: None,
            local_report: None,
            memory_report: None,
            remote: None,
            visible_symbols: Vec::new(),
            selected_row: None,
            row_focus: None,
            generation: 0,
            request: 0,
            cursor: 0,
            anchor: None,
            marked_range: None,
            last_layout: None,
            last_bounds: None,
        }
    }
}

impl OutlineUiState {
    pub(super) fn clear_input_focus(&mut self) {
        self.filter_active = false;
        self.cursor = 0;
        self.anchor = None;
        self.marked_range = None;
        self.last_layout = None;
        self.last_bounds = None;
    }

    fn clear_source(&mut self) {
        self.source_path = None;
        self.source_content.clear();
        self.dirty = false;
        self.stale = false;
        self.loading = false;
        self.error = None;
        self.local_report = None;
        self.memory_report = None;
        self.remote = None;
        self.visible_symbols.clear();
        self.selected_row = None;
        self.row_focus = None;
        self.clear_input_focus();
    }

    pub(super) fn effective_report(&self) -> Option<&CodeSymbolReport> {
        self.memory_report.as_ref().or(self.local_report.as_ref())
    }

    pub(super) fn provider(&self) -> OutlineProvider {
        if self.memory_report.is_some() {
            OutlineProvider::Memory
        } else if self.loading {
            OutlineProvider::Loading
        } else if let Some(error) = self.error.as_deref() {
            if error.contains("未找到 codebase-memory-mcp") {
                OutlineProvider::Unavailable
            } else {
                OutlineProvider::Error
            }
        } else {
            OutlineProvider::Local
        }
    }

    pub(super) fn provider_text(&self) -> &'static str {
        match self.provider() {
            OutlineProvider::Memory => "结构来自 codebase-memory-mcp",
            OutlineProvider::Loading => "正在用 codebase-memory-mcp 建立结构索引…",
            OutlineProvider::Unavailable => "本地解析 · 未找到 codebase-memory-mcp",
            OutlineProvider::Error => "本地解析 · codebase-memory-mcp 暂不可用",
            OutlineProvider::Local => "本地解析",
        }
    }

    pub(super) fn active_symbol_id(&self, line: u32) -> Option<&str> {
        let report = self.effective_report()?;
        let mut best: Option<&str> = None;
        let mut best_depth: i64 = -1;
        for symbol in &report.symbols {
            if symbol.line <= line
                && line <= symbol.end_line
                && i64::from(symbol.depth) >= best_depth
            {
                best = Some(symbol.id.as_str());
                best_depth = i64::from(symbol.depth);
            }
        }
        best
    }

    pub(super) fn recompute_visible_symbols(&mut self) {
        self.visible_symbols = self
            .effective_report()
            .map(|report| filter_code_symbols(&report.symbols, &self.filter))
            .unwrap_or_default();
        if self
            .selected_row
            .is_some_and(|row| row >= self.visible_symbols.len())
        {
            self.selected_row = None;
            self.row_focus = None;
        }
    }
}

impl HeronApp {
    pub(super) fn reset_code_outline_for_project(&mut self) {
        let generation = self.code_outline.generation.wrapping_add(1);
        let sidebar_mode = self.code_outline.sidebar_mode;
        self.code_outline = OutlineUiState {
            generation,
            sidebar_mode,
            ..OutlineUiState::default()
        };
    }

    pub(super) fn clear_code_outline_for_document(&mut self) {
        let request = self.code_outline.request.wrapping_add(1);
        let sidebar_mode = self.code_outline.sidebar_mode;
        let filter = std::mem::take(&mut self.code_outline.filter);
        self.code_outline = OutlineUiState {
            generation: self.code_outline.generation,
            request,
            sidebar_mode,
            filter,
            ..OutlineUiState::default()
        };
    }

    fn capture_code_outline_source(&self) -> Option<(String, String, bool)> {
        if self.center_view == CenterView::Writing {
            return None;
        }
        if let Some(pair) = &self.reading_pair {
            let editor = self.editor.as_ref()?;
            return Some((pair.path.clone(), editor.text(), editor.dirty()));
        }
        let document = self.document.as_ref()?;
        if document.is_pdf || document.error.is_some() {
            return None;
        }
        let path = document.path.clone();
        if let Some(editor) = self.editor.as_ref() {
            Some((path, editor.text(), editor.dirty()))
        } else {
            Some((path, document.lines.join("\n"), false))
        }
    }

    pub(super) fn reload_code_outline(&mut self, cx: &mut Context<Self>) {
        let generation = self.code_outline.generation;
        let request = self.code_outline.request.wrapping_add(1);
        self.code_outline.request = request;
        let Some((path, content, dirty)) = self.capture_code_outline_source() else {
            self.code_outline.clear_source();
            cx.notify();
            return;
        };
        if self.code_outline.source_path.as_deref() != Some(path.as_str()) {
            self.code_outline.selected_row = None;
            self.code_outline.row_focus = None;
        }
        let local_report = extract_code_symbols(&path, &content);
        self.code_outline.source_path = Some(path.clone());
        self.code_outline.source_content = content;
        self.code_outline.dirty = dirty;
        self.code_outline.stale = false;
        self.code_outline.error = None;
        self.code_outline.remote = None;
        self.code_outline.memory_report = None;
        self.code_outline.local_report = Some(local_report);
        self.code_outline.recompute_visible_symbols();
        cx.notify();
        if dirty {
            self.code_outline.loading = false;
            return;
        }
        let Some(root) = self
            .session
            .as_ref()
            .map(|session| session.root().to_path_buf())
        else {
            self.code_outline.loading = false;
            return;
        };
        self.code_outline.loading = true;
        cx.notify();
        let memory = Arc::clone(&self.code_memory);
        let task_path = path.clone();
        let task = cx
            .background_executor()
            .spawn(async move { memory.outline(&root, &task_path) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if this.apply_code_outline_result(generation, request, &path, result) {
                    if this.search_open && this.search_mode == super::SearchMode::Symbols {
                        this.refresh_search(cx);
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn ensure_code_outline_current(&mut self, cx: &mut Context<Self>) {
        let Some((path, content, dirty)) = self.capture_code_outline_source() else {
            if self.code_outline.source_path.is_some() {
                self.clear_code_outline_for_document();
                cx.notify();
            }
            return;
        };
        let needs_refresh = self.code_outline.source_path.as_deref() != Some(path.as_str())
            || self.code_outline.stale
            || self.code_outline.local_report.is_none();
        if !needs_refresh {
            return;
        }
        if dirty {
            self.code_outline.request = self.code_outline.request.wrapping_add(1);
            if self.code_outline.source_path.as_deref() != Some(path.as_str()) {
                self.code_outline.selected_row = None;
                self.code_outline.row_focus = None;
            }
            self.code_outline.source_path = Some(path.clone());
            self.code_outline.source_content = content.clone();
            self.code_outline.dirty = true;
            self.code_outline.stale = false;
            self.code_outline.loading = false;
            self.code_outline.error = None;
            self.code_outline.remote = None;
            self.code_outline.memory_report = None;
            self.code_outline.local_report = Some(extract_code_symbols(&path, &content));
            self.code_outline.recompute_visible_symbols();
            cx.notify();
        } else {
            self.reload_code_outline(cx);
        }
    }

    pub(super) fn mark_code_outline_stale_after_edit(&mut self, cx: &mut Context<Self>) {
        let needed = self.code_outline.sidebar_mode == SidebarMode::Outline
            || (self.search_open && self.search_mode == super::SearchMode::Symbols);
        if !needed && self.component.is_some() {
            self.code_outline.request = self.code_outline.request.wrapping_add(1);
            self.code_outline.stale = true;
            self.code_outline.dirty = self.editor.as_ref().is_some_and(|editor| editor.dirty());
            self.code_outline.source_content.clear();
            self.code_outline.loading = false;
            self.code_outline.error = None;
            self.code_outline.remote = None;
            self.code_outline.memory_report = None;
            return;
        }
        let Some((path, content, dirty)) = self.capture_code_outline_source() else {
            return;
        };
        self.code_outline.request = self.code_outline.request.wrapping_add(1);
        self.code_outline.source_path = Some(path.clone());
        self.code_outline.source_content = content.clone();
        self.code_outline.dirty = dirty;
        self.code_outline.stale = true;
        self.code_outline.loading = false;
        self.code_outline.error = None;
        self.code_outline.remote = None;
        self.code_outline.memory_report = None;
        if dirty {
            if needed {
                self.code_outline.local_report = Some(extract_code_symbols(&path, &content));
                self.code_outline.stale = false;
                self.code_outline.recompute_visible_symbols();
                if self.search_open && self.search_mode == super::SearchMode::Symbols {
                    self.refresh_search(cx);
                }
                cx.notify();
            }
        } else if needed {
            self.reload_code_outline(cx);
            if self.search_open && self.search_mode == super::SearchMode::Symbols {
                self.refresh_search(cx);
            }
        }
    }

    pub(super) fn apply_code_outline_result(
        &mut self,
        generation: u64,
        request: u64,
        path: &str,
        result: Result<Outline, String>,
    ) -> bool {
        if generation != self.code_outline.generation
            || request != self.code_outline.request
            || self.code_outline.source_path.as_deref() != Some(path)
            || self.code_outline.dirty
            || self.code_outline.stale
        {
            return false;
        }
        self.code_outline.loading = false;
        match result {
            Ok(outline) => {
                let local_has_symbols = self
                    .code_outline
                    .local_report
                    .as_ref()
                    .is_some_and(|report| !report.symbols.is_empty());
                let local_plain_unsupported = self
                    .code_outline
                    .local_report
                    .as_ref()
                    .is_some_and(|report| report.language == CodeSymbolLanguage::Plain)
                    && !has_cbm_source_extension(path);
                let memory_report = if outline.symbols.is_empty()
                    && (local_has_symbols || local_plain_unsupported)
                {
                    None
                } else {
                    Some(outline_report_from_memory(
                        path,
                        &self.code_outline.source_content,
                        &outline,
                    ))
                };
                self.code_outline.remote = Some(outline);
                self.code_outline.memory_report = memory_report;
                self.code_outline.error = None;
            }
            Err(error) => {
                self.code_outline.remote = None;
                self.code_outline.memory_report = None;
                self.code_outline.error = Some(error);
            }
        }
        self.code_outline.recompute_visible_symbols();
        true
    }

    pub(super) fn set_sidebar_mode(&mut self, mode: SidebarMode, cx: &mut Context<Self>) {
        if self.code_outline.sidebar_mode == mode {
            if mode == SidebarMode::Outline {
                self.ensure_code_outline_current(cx);
            }
            return;
        }
        self.code_outline.sidebar_mode = mode;
        if mode == SidebarMode::Outline {
            self.ensure_code_outline_current(cx);
        } else {
            self.code_outline.clear_input_focus();
        }
        cx.notify();
    }

    pub(in crate::app) fn activate_outline_symbol(
        &mut self,
        line: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.code_outline.clear_input_focus();
        self.go_to_document_line(line, cx);
        // A jump to a function should expose its implementation, even when
        // the cursor would otherwise just fit in the bottom row.
        if self.reading_pair.is_some()
            && self.center_view == CenterView::Document
            && self.editor_marked_range.is_none()
        {
            if let Some(cursor) = self
                .editor_cursor_position()
                .filter(|c| c.line + 1 == line as usize)
            {
                let height = self.editor_scroll.bounds().size.height;
                let pitch = self.editor_wrap.row_height();
                let row = self.editor_wrap.row_for(cursor);
                let y = px(tokens::CODE_TOP_PAD + row as f32 * pitch);
                let inset = (height * 0.2).min(px(pitch * 7.));
                let visible = y + self.editor_scroll.offset().y;
                if height > px(0.) && (visible < inset || visible > height * 0.48) {
                    self.editor_scroll
                        .set_offset(point(px(0.), (inset - y).min(px(0.))));
                }
            }
        }
        if self.editing && self.editor.is_some() {
            self.focus_source(window, cx);
        } else {
            window.focus(&self.root_focus, cx);
        }
        cx.notify();
    }

    fn focus_outline_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.code_outline.sidebar_mode != SidebarMode::Outline {
            return;
        }
        let was_active = self.code_outline.filter_active;
        self.code_outline.filter_active = true;
        if !was_active {
            self.code_outline.cursor = self.code_outline.filter.len();
            self.code_outline.anchor = None;
            self.code_outline.marked_range = None;
            self.code_outline.last_layout = None;
            self.code_outline.last_bounds = None;
        }
        window.focus(&self.outline_focus, cx);
        window.request_virtual_keyboard();
        window.notify_text_input_changed(&self.outline_focus);
        window.notify_text_selection_changed(&self.outline_focus);
        cx.notify();
    }

    fn outline_selection_bytes_for(&self, text: &str) -> Option<Range<usize>> {
        let cursor = clamp_boundary(text, self.code_outline.cursor);
        let anchor = self
            .code_outline
            .anchor
            .map(|anchor| clamp_boundary(text, anchor))?;
        (anchor != cursor).then(|| anchor.min(cursor)..anchor.max(cursor))
    }

    fn replace_outline_filter_range(
        &mut self,
        start: usize,
        end: usize,
        replacement: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = self.code_outline.filter.clone();
        let start = clamp_boundary(&current, start.min(current.len()));
        let end = clamp_boundary(&current, end.min(current.len())).max(start);
        let replacement = sanitize_single_line(replacement);
        let mut next = current;
        next.replace_range(start..end, &replacement);
        self.code_outline.filter = next;
        self.code_outline.cursor = start + replacement.len();
        self.code_outline.anchor = None;
        self.code_outline.marked_range = None;
        self.code_outline.recompute_visible_symbols();
        window.notify_text_input_changed(&self.outline_focus);
        window.notify_text_selection_changed(&self.outline_focus);
        cx.notify();
    }

    fn move_outline_cursor(
        &mut self,
        target: usize,
        extend_selection: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.code_outline.filter_active {
            return;
        }
        let text = self.code_outline.filter.clone();
        let target = clamp_boundary(&text, target);
        if extend_selection {
            if self.code_outline.anchor.is_none() {
                self.code_outline.anchor = Some(clamp_boundary(&text, self.code_outline.cursor));
            }
        } else {
            self.code_outline.anchor = None;
        }
        self.code_outline.cursor = target;
        self.code_outline.marked_range = None;
        window.notify_text_selection_changed(&self.outline_focus);
        cx.notify();
    }

    pub(super) fn outline_text_for_range(
        &self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
    ) -> Option<String> {
        if !self.code_outline.filter_active {
            return None;
        }
        let text = &self.code_outline.filter;
        let start = clamp_boundary(text, offset_from_utf16(text, range_utf16.start));
        let end = clamp_boundary(text, offset_from_utf16(text, range_utf16.end)).max(start);
        actual_range.replace(offset_to_utf16(text, start)..offset_to_utf16(text, end));
        text.get(start..end).map(str::to_string)
    }

    pub(super) fn outline_selection_for_input(&self) -> Option<UTF16Selection> {
        if !self.code_outline.filter_active {
            return None;
        }
        let text = &self.code_outline.filter;
        let cursor = clamp_boundary(text, self.code_outline.cursor);
        let anchor = self
            .code_outline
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

    pub(super) fn outline_marked_text_range(&self) -> Option<Range<usize>> {
        if !self.code_outline.filter_active {
            return None;
        }
        let text = &self.code_outline.filter;
        self.code_outline.marked_range.as_ref().map(|range| {
            let start = clamp_boundary(text, range.start);
            let end = clamp_boundary(text, range.end).max(start);
            offset_to_utf16(text, start)..offset_to_utf16(text, end)
        })
    }

    pub(super) fn outline_unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.code_outline.marked_range.take().is_some() {
            window.notify_text_input_changed(&self.outline_focus);
            cx.notify();
        }
    }

    pub(super) fn outline_replace_input_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.code_outline.filter_active {
            return;
        }
        let text = self.code_outline.filter.clone();
        let (start, end) = if let Some(range) = range_utf16 {
            (
                clamp_boundary(&text, offset_from_utf16(&text, range.start)),
                clamp_boundary(&text, offset_from_utf16(&text, range.end)),
            )
        } else if let Some(marked) = self.code_outline.marked_range.take() {
            (
                clamp_boundary(&text, marked.start),
                clamp_boundary(&text, marked.end),
            )
        } else if let Some(selection) = self.outline_selection_bytes_for(&text) {
            (selection.start, selection.end)
        } else {
            let cursor = clamp_boundary(&text, self.code_outline.cursor);
            (cursor, cursor)
        };
        self.replace_outline_filter_range(start, end.max(start), new_text, window, cx);
    }

    pub(super) fn outline_replace_and_mark_input_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.code_outline.filter_active {
            return;
        }
        let text = self.code_outline.filter.clone();
        let (start, end) = if let Some(range) = range_utf16 {
            (
                clamp_boundary(&text, offset_from_utf16(&text, range.start)),
                clamp_boundary(&text, offset_from_utf16(&text, range.end)),
            )
        } else if let Some(marked) = self.code_outline.marked_range.take() {
            (
                clamp_boundary(&text, marked.start),
                clamp_boundary(&text, marked.end),
            )
        } else if let Some(selection) = self.outline_selection_bytes_for(&text) {
            (selection.start, selection.end)
        } else {
            let cursor = clamp_boundary(&text, self.code_outline.cursor);
            (cursor, cursor)
        };
        let sanitized = sanitize_single_line(new_text);
        self.replace_outline_filter_range(start, end.max(start), &sanitized, window, cx);
        if !sanitized.is_empty() {
            self.code_outline.marked_range = Some(start..start + sanitized.len());
            if let Some(selected) = new_selected_range_utf16 {
                let relative_start = offset_from_utf16(&sanitized, selected.start);
                let relative_end = offset_from_utf16(&sanitized, selected.end).max(relative_start);
                self.code_outline.anchor = Some(start + relative_start);
                self.code_outline.cursor = start + relative_end;
            }
            window.notify_text_input_changed(&self.outline_focus);
            window.notify_text_selection_changed(&self.outline_focus);
            cx.notify();
        }
    }

    pub(super) fn outline_bounds_for_range(
        &self,
        range_utf16: Range<usize>,
        bounds: Bounds<gpui::Pixels>,
    ) -> Option<Bounds<gpui::Pixels>> {
        if !self.code_outline.filter_active {
            return None;
        }
        let text = &self.code_outline.filter;
        let line = self.code_outline.last_layout.as_ref()?;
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

    pub(super) fn outline_character_index_for_point(
        &self,
        point: gpui::Point<gpui::Pixels>,
    ) -> Option<usize> {
        if !self.code_outline.filter_active {
            return None;
        }
        let text = &self.code_outline.filter;
        let line = self.code_outline.last_layout.as_ref()?;
        let bounds = self.code_outline.last_bounds?;
        let point = bounds.localize(&point)?;
        let display = single_line_display(text);
        if line.text.as_ref() != display.as_str() {
            return None;
        }
        let utf8_index = clamp_boundary(text, line.closest_index_for_x(point.x));
        Some(offset_to_utf16(text, utf8_index))
    }

    pub(super) fn outline_text_length_utf16(&self) -> usize {
        if !self.code_outline.filter_active {
            return 0;
        }
        self.code_outline.filter.encode_utf16().count()
    }

    pub(super) fn outline_set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.code_outline.filter_active {
            return;
        }
        let text = self.code_outline.filter.clone();
        let start = clamp_boundary(&text, offset_from_utf16(&text, range_utf16.start));
        let end = clamp_boundary(&text, offset_from_utf16(&text, range_utf16.end));
        self.code_outline.cursor = end;
        self.code_outline.anchor = (start != end).then_some(start);
        window.notify_text_selection_changed(&self.outline_focus);
        cx.notify();
    }

    pub(super) fn outline_accepts_text_input(&self) -> bool {
        self.code_outline.filter_active
    }

    pub(super) fn on_outline_filter_key_down(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.code_outline.filter_active || self.code_outline.marked_range.is_some() {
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
            self.code_outline.anchor = Some(0);
            self.code_outline.cursor = self.code_outline.filter.len();
            self.code_outline.marked_range = None;
            window.notify_text_selection_changed(&self.outline_focus);
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if secondary && matches!(key.as_str(), "c" | "x" | "v") {
            let text = self.code_outline.filter.clone();
            let selection = self.outline_selection_bytes_for(&text);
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
                        self.replace_outline_filter_range(range.start, range.end, "", window, cx);
                    }
                }
                "v" => {
                    if let Some(pasted) = cx.read_from_clipboard().and_then(|item| item.text()) {
                        let (start, end) = selection.map_or_else(
                            || {
                                let cursor = clamp_boundary(&text, self.code_outline.cursor);
                                (cursor, cursor)
                            },
                            |range| (range.start, range.end),
                        );
                        self.replace_outline_filter_range(start, end, &pasted, window, cx);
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
        let text = self.code_outline.filter.clone();
        let cursor = clamp_boundary(&text, self.code_outline.cursor);
        let selection = self.outline_selection_bytes_for(&text);
        let extend = modifiers.shift;
        match key.as_str() {
            "escape" => {
                self.code_outline.clear_input_focus();
                window.focus(&self.root_focus, cx);
                cx.notify();
            }
            "left" => {
                let target = selection.map_or_else(
                    || previous_char_boundary(&text, cursor),
                    |range| range.start,
                );
                self.move_outline_cursor(target, extend, window, cx);
            }
            "right" => {
                let target =
                    selection.map_or_else(|| next_char_boundary(&text, cursor), |range| range.end);
                self.move_outline_cursor(target, extend, window, cx);
            }
            "home" => self.move_outline_cursor(0, extend, window, cx),
            "end" => self.move_outline_cursor(text.len(), extend, window, cx),
            "backspace" => {
                if let Some(range) = selection {
                    self.replace_outline_filter_range(range.start, range.end, "", window, cx);
                } else if cursor > 0 {
                    let previous = previous_char_boundary(&text, cursor);
                    self.replace_outline_filter_range(previous, cursor, "", window, cx);
                }
            }
            "delete" => {
                if let Some(range) = selection {
                    self.replace_outline_filter_range(range.start, range.end, "", window, cx);
                } else if cursor < text.len() {
                    let next = next_char_boundary(&text, cursor);
                    self.replace_outline_filter_range(cursor, next, "", window, cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    pub(super) fn render_code_outline(&self, cx: &mut Context<Self>) -> AnyElement {
        let source_path = self.code_outline.source_path.clone();
        let provider = self.code_outline.provider();
        let report = self.code_outline.effective_report();
        let symbol_count = report.map(|report| report.symbols.len()).unwrap_or(0);
        let language_label = source_path
            .as_deref()
            .map(|path| {
                code_language_label(
                    path,
                    report
                        .map(|report| report.language)
                        .unwrap_or(CodeSymbolLanguage::Plain),
                )
            })
            .unwrap_or_else(|| "通用".to_string());
        let file_name = source_path
            .as_deref()
            .and_then(|path| path.rsplit(['/', '\\']).next())
            .unwrap_or("")
            .to_string();
        let mut panel = div()
            .id("outline-panel")
            .debug_selector(|| "outline-panel".to_string())
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .flex()
            .flex_col()
            .bg(rgb(tokens::SIDEBAR))
            .child(
                div()
                    .flex_none()
                    .h(px(tokens::BAR))
                    .px(px(tokens::SECTION_GAP))
                    .flex()
                    .items_center()
                    .text_size(px(tokens::TITLE))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(rgb(TEXT))
                    .child("代码结构"),
            );

        let Some(source_path) = source_path else {
            return panel
                .child(outline_empty_state(
                    "outline-empty",
                    "打开一个源码文件",
                    Some("这里会列出它的类、函数、方法，以及各自所在的行号。"),
                ))
                .into_any_element();
        };

        let provider_color = if provider == OutlineProvider::Memory {
            ACCENT
        } else {
            MUTED
        };
        let provider_text = self.code_outline.provider_text();
        let provider_tip = self.code_outline.error.as_ref().map_or_else(
            || provider_text.to_string(),
            |message| format!("{provider_text} · {message}"),
        );
        let filter_active = self.code_outline.filter_active;
        panel = panel.child(
            div()
                .id("outline-header")
                .debug_selector(|| "outline-header".to_string())
                .flex_none()
                .flex()
                .flex_col()
                .gap(px(7.))
                .px(px(10.))
                .pt(px(tokens::GRID))
                .pb(px(8.))
                .border_b_1()
                .border_color(rgba(tokens::BORDER_RGBA))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_baseline()
                        .gap(px(7.))
                        .min_w(px(0.))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .truncate()
                                .text_size(px(tokens::CAPTION))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(rgb(TEXT))
                                .child(file_name),
                        )
                        .child(
                            div()
                                .flex_none()
                                .font_family(code_font())
                                .text_size(px(tokens::CAPTION))
                                .text_color(rgb(MUTED))
                                .child(format!("{language_label} · {symbol_count} 个声明")),
                        ),
                )
                .child(
                    div()
                        .id("outline-provider")
                        .debug_selector(|| "outline-provider".to_string())
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .truncate()
                        .text_size(px(tokens::CAPTION))
                        .text_color(rgb(provider_color))
                        .tooltip(move |_, cx| {
                            cx.new(|_| super::sidebar::NavigationTip(provider_tip.clone()))
                                .into()
                        })
                        .child(match provider {
                            OutlineProvider::Memory => "项目索引",
                            OutlineProvider::Loading => "正在索引项目…",
                            OutlineProvider::Unavailable | OutlineProvider::Error => {
                                "本地解析 · 项目索引不可用"
                            }
                            OutlineProvider::Local => provider_text,
                        }),
                )
                .child(
                    div()
                        .id("outline-filter")
                        .debug_selector(|| "outline-filter".to_string())
                        .track_focus(&self.outline_focus)
                        .on_key_down(cx.listener(Self::on_outline_filter_key_down))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, window, cx| {
                                cx.stop_propagation();
                                this.focus_outline_filter(window, cx);
                            }),
                        )
                        .h(px(tokens::ROW))
                        .px_2()
                        .flex()
                        .items_center()
                        .rounded_md()
                        .border_1()
                        .border_color(if filter_active {
                            rgb(ACCENT)
                        } else {
                            rgba(tokens::BORDER_RGBA)
                        })
                        .bg(rgb(if filter_active {
                            tokens::CURRENT_LINE
                        } else {
                            PANEL
                        }))
                        .text_size(px(tokens::CAPTION))
                        .text_color(rgb(TEXT))
                        .cursor(CursorStyle::IBeam)
                        .child(OutlineFilterInputElement { app: cx.entity() }),
                ),
        );

        let Some(report) = report else {
            panel = panel.child(outline_empty_state(
                "outline-empty",
                "没有找到函数或类声明",
                Some("文件可能只有数据、类型别名或很短的脚本。"),
            ));
            return panel.into_any_element();
        };

        if report.symbols.is_empty() {
            let plain = report.language == CodeSymbolLanguage::Plain;
            let title = if provider != OutlineProvider::Memory && plain {
                "这个文件类型暂不生成结构树"
            } else {
                "没有找到函数或类声明"
            };
            let detail = if provider != OutlineProvider::Memory && plain {
                match provider {
                    OutlineProvider::Loading => {
                        "项目索引就绪后，这里将显示代码结构。"
                    }
                    OutlineProvider::Unavailable | OutlineProvider::Error => {
                        "此文件需要 codebase-memory-mcp。请检查安装或将鼠标悬停在索引状态上查看详情。"
                    }
                    _ => "支持 Python、TypeScript / JavaScript、Rust 和 Go。文件仍可正常查看。",
                }
            } else if provider == OutlineProvider::Memory {
                "codebase-memory-mcp 已索引该文件，可能只有数据、类型别名或很短的脚本。"
            } else {
                "文件可能只有数据、类型别名或很短的脚本。"
            };
            panel = panel.child(outline_empty_state("outline-empty", title, Some(detail)));
        } else if self.code_outline.visible_symbols.is_empty() {
            let title = format!("没有匹配“{}”的声明", self.code_outline.filter.trim());
            panel = panel.child(outline_empty_state("outline-empty", &title, None));
        } else {
            let count = self.code_outline.visible_symbols.len();
            let processor = cx.processor(|this, range: Range<usize>, _window, cx| {
                let mut items: Vec<AnyElement> = Vec::new();
                let active_line = this
                    .reading_pair
                    .as_ref()
                    .and_then(|_| this.editor_cursor_position())
                    .map(|cursor| cursor.line as u32 + 1)
                    .or_else(|| this.document.as_ref().map(|document| document.line))
                    .unwrap_or(0);
                let active_id = this
                    .code_outline
                    .active_symbol_id(active_line)
                    .map(str::to_string);
                for index in range {
                    let Some(symbol) = this.code_outline.visible_symbols.get(index).cloned() else {
                        continue;
                    };
                    let active = active_id.as_deref() == Some(symbol.id.as_str());
                    let selected_row = this.code_outline.selected_row == Some(index);
                    let line = symbol.line;
                    let listener = cx.listener(move |this, _: &gpui::ClickEvent, window, cx| {
                        this.code_outline.selected_row = None;
                        this.activate_outline_symbol(line, window, cx);
                    });
                    let context_line = line;
                    let context_name = symbol.name.clone();
                    let glyph = symbol_visuals(symbol.kind);
                    let mut row = div()
                        .id(("outline-row", index))
                        .debug_selector(move || format!("outline-row-{index}"))
                        .role(gpui::Role::Button)
                        .aria_label(symbol.name.clone())
                        .aria_selected(active || selected_row)
                        .h(px(tokens::ROW))
                        .w_full()
                        .pl(px(9. + symbol.depth as f32 * 14.))
                        .pr(px(7.))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(4.))
                        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                        .cursor(CursorStyle::PointingHand)
                        .bg(rgb(if active || selected_row {
                            ACCENT_SOFT
                        } else {
                            tokens::SIDEBAR
                        }))
                        .when(!active && !selected_row, |row| {
                            row.hover(|style| style.bg(rgba(tokens::HOVER_RGBA)))
                        })
                        .child(
                            div()
                                .w(px(17.))
                                .h(px(17.))
                                .flex_none()
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(px(4.))
                                .bg(rgb(if active || selected_row {
                                    PANEL
                                } else {
                                    tokens::BG
                                }))
                                .font_family(code_font())
                                .text_size(px(tokens::CAPTION))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(rgb(if active || selected_row {
                                    ACCENT
                                } else {
                                    MUTED
                                }))
                                .child(glyph),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .truncate()
                                .font_family(code_font())
                                .text_size(px(this.nav_font))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(rgb(if active || selected_row { ACCENT } else { TEXT }))
                                .child(symbol.name),
                        )
                        .child(
                            div()
                                .flex_none()
                                .min_w(px(24.))
                                .text_right()
                                .font_family(code_font())
                                .text_size(px((this.nav_font - 1.).max(11.)))
                                .text_color(rgb(if active { ACCENT } else { MUTED }))
                                .child(format!("L{}", symbol.line)),
                        );
                    row = row.on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                            let valid = this.code_outline.visible_symbols.get(index).is_some_and(
                                |symbol| symbol.line == context_line && symbol.name == context_name,
                            );
                            if !valid {
                                return;
                            }
                            window.prevent_default();
                            cx.stop_propagation();
                            this.code_outline.selected_row = Some(index);
                            if this.code_outline.row_focus.is_none() {
                                this.code_outline.row_focus =
                                    Some(cx.focus_handle().tab_stop(true));
                            }
                            let focus = this
                                .code_outline
                                .row_focus
                                .as_ref()
                                .expect("selected outline row has focus")
                                .clone();
                            let expected_name = context_name.clone();
                            let copy_name = context_name.clone();
                            let items = vec![
                                crate::app::sidebar::ContextMenuItem::action(
                                    "跳转到此声明",
                                    move |app, window, cx| {
                                        let valid = app
                                            .code_outline
                                            .visible_symbols
                                            .get(index)
                                            .is_some_and(|symbol| {
                                                symbol.line == context_line
                                                    && symbol.name == expected_name
                                            });
                                        if valid {
                                            app.code_outline.selected_row = None;
                                            app.activate_outline_symbol(context_line, window, cx);
                                        }
                                    },
                                ),
                                crate::app::sidebar::ContextMenuItem::action(
                                    "复制名称",
                                    move |app, _, cx| {
                                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                            copy_name.clone(),
                                        ));
                                        app.status = super::Status {
                                            tone: super::Tone::Success,
                                            message: format!("已复制声明名称 · {copy_name}"),
                                        };
                                        cx.notify();
                                    },
                                ),
                            ];
                            this.open_sidebar_context_menu(
                                event.position,
                                focus,
                                items,
                                window,
                                cx,
                            );
                        }),
                    );
                    let mut action = crate::app::design::controls::press_button(row, listener);
                    if selected_row {
                        if let Some(focus) = this.code_outline.row_focus.clone() {
                            action = action
                                .with_focus_handle(focus)
                                .with_press_key(("outline-row-press", index).into());
                        }
                    }
                    items.push(action.into_any_element());
                }
                items
            });
            panel = panel.child(
                div()
                    .id("outline-list")
                    .debug_selector(|| "outline-list".to_string())
                    .flex_1()
                    .min_h(px(0.))
                    .w_full()
                    .px(px(6.))
                    .pt(px(5.))
                    .pb(px(12.))
                    .child(uniform_list("outline-rows", count, processor).size_full()),
            );
            if report.truncated {
                panel = panel.child(
                    div()
                        .id("outline-note")
                        .debug_selector(|| "outline-note".to_string())
                        .flex_none()
                        .px(px(9.))
                        .pb(px(8.))
                        .font_family(code_font())
                        .text_size(px(tokens::CAPTION))
                        .text_color(rgb(MUTED))
                        .child("文件声明超过 3000 个，仅列出前面的声明。"),
                );
            }
        }
        let _ = source_path;
        panel.into_any_element()
    }
}

fn outline_empty_state(selector: &'static str, title: &str, detail: Option<&str>) -> AnyElement {
    let mut empty = div()
        .id(selector)
        .debug_selector(move || selector.to_string())
        .px(px(13.))
        .py(px(19.))
        .flex()
        .flex_col()
        .gap(px(5.))
        .child(
            div()
                .text_size(px(tokens::CAPTION))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(rgb(TEXT))
                .child(title.to_string()),
        );
    if let Some(detail) = detail {
        empty = empty.child(
            div()
                .max_w(px(260.))
                .whitespace_normal()
                .text_size(px(tokens::CAPTION))
                .line_height(px(17.85))
                .text_color(rgb(MUTED))
                .child(detail.to_string()),
        );
    }
    empty.into_any_element()
}

fn symbol_visuals(kind: CodeSymbolKind) -> &'static str {
    match kind {
        CodeSymbolKind::Class
        | CodeSymbolKind::Struct
        | CodeSymbolKind::Interface
        | CodeSymbolKind::Trait => "C",
        CodeSymbolKind::Enum => "E",
        CodeSymbolKind::Type => "T",
        CodeSymbolKind::Constant | CodeSymbolKind::Macro => "K",
        CodeSymbolKind::Variable => "V",
        CodeSymbolKind::Method => "M",
        CodeSymbolKind::Function => "ƒ",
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

struct OutlineFilterInputElement {
    app: Entity<HeronApp>,
}

struct OutlineFilterInputPrepaint {
    line: ShapedLine,
    selection: Option<PaintQuad>,
    cursor: PaintQuad,
    scroll_x: gpui::Pixels,
}

impl Element for OutlineFilterInputElement {
    type RequestLayoutState = ();
    type PrepaintState = OutlineFilterInputPrepaint;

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
        let text = app.code_outline.filter.clone();
        let display_text: SharedString = if text.is_empty() {
            OUTLINE_FILTER_PLACEHOLDER.into()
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
            clamp_boundary(&text, app.code_outline.cursor)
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
            app.outline_selection_bytes_for(&text)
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
                            rgb(ACCENT_SOFT),
                        )
                    })
                })
        };
        OutlineFilterInputPrepaint {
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
        let focus_handle = self.app.read(cx).outline_focus.clone();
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
            app.code_outline.last_layout = Some(line);
            app.code_outline.last_bounds = Some(bounds);
            if !focused && app.code_outline.marked_range.is_some() {
                app.code_outline.marked_range = None;
            }
        });
    }
}
