use std::ops::Range;
use std::sync::Arc;

use gpui::{
    div, fill, point, prelude::*, px, rgb, rgba, size, uniform_list, AnyElement, Bounds, Context,
    CursorStyle, Element, ElementId, ElementInputHandler, Entity, FocusHandle, GlobalElementId,
    InspectorElementId, IntoElement, LayoutId, MouseButton, PaintQuad, ShapedLine, SharedString,
    TextRun, UTF16Selection, Window,
};
use heron_app::clamp_char_boundary as clamp_boundary;
use heron_app::sanitize_single_line;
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

mod actions;
mod render;
mod source;
mod widgets;
