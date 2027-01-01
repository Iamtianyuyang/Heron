//! 精简对比的界面状态：模式、字段与 `SnapshotUiState`。

use super::super::shell;
use super::*;


#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SnapshotMode {
    Restore,
    Fork,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SnapshotField {
    ForkName,
    Reason,
    Next,
}

impl SnapshotField {
    pub(crate) fn placeholder(self) -> &'static str {
        match self {
            Self::ForkName => "例如，反向采样第二版",
            Self::Reason => "为什么修改这段代码？",
            Self::Next => "下次回来要验证什么？",
        }
    }
}

pub(crate) struct SnapshotUiState {
    pub(crate) research: research_copy::ResearchCopyUi,
    pub(crate) base: Option<ProjectSnapshot>,
    pub(crate) history: Vec<(std::time::SystemTime, ProjectSnapshot)>,
    pub(crate) timeline: shell::RailCursor,
    pub(crate) mode: Option<SnapshotMode>,
    pub(crate) diff: Option<SnapshotDiff>,
    pub(crate) selected: Vec<String>,
    pub(crate) shown: usize,
    pub(crate) pair: Option<SnapshotPair>,
    pub(crate) pair_rows: Vec<SnapshotDiffRow>,
    pub(crate) pair_truncated: bool,
    pub(crate) confirming_restore: bool,
    pub(crate) fork_name: String,
    pub(crate) reason: String,
    pub(crate) next: String,
    pub(crate) fork_local: bool,
    pub(crate) fork_target: Option<PathBuf>,
    pub(crate) active_field: Option<SnapshotField>,
    pub(crate) capturing: bool,
    pub(crate) inspecting: bool,
    pub(crate) loading_pair: Option<String>,
    pub(crate) restoring: bool,
    pub(crate) forking: bool,
    pub(crate) error: Option<String>,
    pub(crate) capture_request: u64,
    pub(crate) inspect_request: u64,
    pub(crate) pair_request: u64,
    pub(crate) restore_request: u64,
    pub(crate) fork_request: u64,
    pub(crate) cursor: usize,
    pub(crate) anchor: Option<usize>,
    pub(crate) marked_range: Option<Range<usize>>,
    pub(crate) last_layout: Option<ShapedLine>,
    pub(crate) last_bounds: Option<Bounds<gpui::Pixels>>,
    pub(crate) last_scroll_x: gpui::Pixels,
}

impl Default for SnapshotUiState {
    fn default() -> Self {
        Self {
            research: Default::default(),
            base: None,
            history: Vec::new(),
            timeline: Default::default(),
            mode: None,
            diff: None,
            selected: Vec::new(),
            shown: SNAPSHOT_PAGE_SIZE,
            pair: None,
            pair_rows: Vec::new(),
            pair_truncated: false,
            confirming_restore: false,
            fork_name: String::new(),
            reason: String::new(),
            next: String::new(),
            fork_local: true,
            fork_target: None,
            active_field: None,
            capturing: false,
            inspecting: false,
            loading_pair: None,
            restoring: false,
            forking: false,
            error: None,
            capture_request: 0,
            inspect_request: 0,
            pair_request: 0,
            restore_request: 0,
            fork_request: 0,
            cursor: 0,
            anchor: None,
            marked_range: None,
            last_layout: None,
            last_bounds: None,
            last_scroll_x: px(0.),
        }
    }
}

impl SnapshotUiState {
    pub(crate) fn record_snapshot(&mut self, snapshot: ProjectSnapshot) {
        // The store exposes a capture result, but no persisted timeline or capture time.
        self.history.retain(|(_, saved)| saved.id != snapshot.id);
        self.history
            .insert(0, (std::time::SystemTime::now(), snapshot.clone()));
        self.history.truncate(20);
        self.select_base(snapshot);
    }

    pub(crate) fn select_base(&mut self, snapshot: ProjectSnapshot) {
        self.timeline.reset();
        self.base = Some(snapshot);
        self.shown = SNAPSHOT_PAGE_SIZE;
        self.mode = None;
        self.diff = None;
        self.selected.clear();
        self.clear_pair();
        self.clear_input_focus();
        self.confirming_restore = false;
        self.fork_target = None;
        self.error = None;
    }

    pub(crate) fn clear_input_focus(&mut self) {
        self.active_field = None;
        self.cursor = 0;
        self.anchor = None;
        self.marked_range = None;
        self.last_layout = None;
        self.last_bounds = None;
        self.last_scroll_x = px(0.);
    }

    pub(crate) fn clear_pair(&mut self) {
        self.pair = None;
        self.pair_rows.clear();
        self.pair_truncated = false;
    }

    pub(crate) fn busy(&self) -> bool {
        self.capturing
            || self.inspecting
            || self.loading_pair.is_some()
            || self.restoring
            || self.forking
    }
}
