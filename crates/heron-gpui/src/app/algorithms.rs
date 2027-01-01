use heron_app::{clamp_char_boundary as clamp_boundary, sanitize_single_line, single_line_display};

use std::ops::Range;
use std::path::Path;

// 子模块通过 `use super::*` 取这些名字，根模块自身不直接用。
#[allow(unused_imports)]
use gpui::{prelude::*, Bounds, Context, Div, Element, MouseButton, ShapedLine, Window};
use heron_app::{
    build_project_algorithm_index, filter_modules, memory_candidates, merge_code_candidates,
    suggest_index_candidates, AlgorithmIndex, AlgorithmInterface, AlgorithmModule,
    AlgorithmStatusFilter, CodeCandidate, InterfaceParameter, LinkState, ModuleStatus,
    ParameterKind, Status as CodeMemoryStatus, TheoryReference, ValidationReference,
};

use super::design::{controls, tokens};
use super::HeronApp;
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

mod detail;
mod list;
mod references;
mod render;
mod state;
use render::*;
