use std::ops::Range;
use std::path::PathBuf;

use gpui::{
    div, fill, point, prelude::*, px, relative, rgb, rgba, size, AnyElement, Bounds, Context,
    CursorStyle, Element, ElementId, ElementInputHandler, Entity, GlobalElementId,
    InspectorElementId, IntoElement, LayoutId, MouseButton, PaintQuad, ShapedLine, SharedString,
    Style, TextRun, UTF16Selection, Window,
};
use heron_app::{ProjectSnapshot, SnapshotChangeKind, SnapshotContext, SnapshotDiff, SnapshotPair};

use super::{
    code_font,
    design::{motion, tokens},
    next_char_boundary, offset_from_utf16, offset_to_utf16, previous_char_boundary,
    reading_pair::same_source,
    CenterView, HeronApp, Status, Tone,
};
use crate::app::shell::{rail, rail_heading, rail_item, start_view, toolbar, Workspace};

mod research_copy;

const SNAPSHOT_PAGE_SIZE: usize = 50;
const DIFF_LINE_LIMIT: usize = 2_000;
const DIFF_LCS_CELL_LIMIT: usize = 1_000_000;
const MAX_FORK_NAME_CHARS: usize = 80;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SnapshotMode {
    Restore,
    Fork,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SnapshotField {
    ForkName,
    Reason,
    Next,
}

impl SnapshotField {
    fn placeholder(self) -> &'static str {
        match self {
            Self::ForkName => "例如，反向采样第二版",
            Self::Reason => "为什么修改这段代码？",
            Self::Next => "下次回来要验证什么？",
        }
    }
}

pub(super) struct SnapshotUiState {
    research: research_copy::ResearchCopyUi,
    pub(super) base: Option<ProjectSnapshot>,
    history: Vec<(std::time::SystemTime, ProjectSnapshot)>,
    timeline: super::shell::RailCursor,
    pub(super) mode: Option<SnapshotMode>,
    pub(super) diff: Option<SnapshotDiff>,
    pub(super) selected: Vec<String>,
    pub(super) shown: usize,
    pub(super) pair: Option<SnapshotPair>,
    pair_rows: Vec<SnapshotPairRow>,
    pair_truncated: bool,
    pub(super) confirming_restore: bool,
    pub(super) fork_name: String,
    reason: String,
    next: String,
    pub(super) fork_local: bool,
    pub(super) fork_target: Option<PathBuf>,
    pub(super) active_field: Option<SnapshotField>,
    pub(super) capturing: bool,
    pub(super) inspecting: bool,
    pub(super) loading_pair: Option<String>,
    pub(super) restoring: bool,
    pub(super) forking: bool,
    pub(super) error: Option<String>,
    capture_request: u64,
    inspect_request: u64,
    pair_request: u64,
    restore_request: u64,
    fork_request: u64,
    cursor: usize,
    anchor: Option<usize>,
    marked_range: Option<Range<usize>>,
    last_layout: Option<ShapedLine>,
    last_bounds: Option<Bounds<gpui::Pixels>>,
    last_scroll_x: gpui::Pixels,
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
    fn record_snapshot(&mut self, snapshot: ProjectSnapshot) {
        // The store exposes a capture result, but no persisted timeline or capture time.
        self.history.retain(|(_, saved)| saved.id != snapshot.id);
        self.history
            .insert(0, (std::time::SystemTime::now(), snapshot.clone()));
        self.history.truncate(20);
        self.select_base(snapshot);
    }

    fn select_base(&mut self, snapshot: ProjectSnapshot) {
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

    pub(super) fn clear_input_focus(&mut self) {
        self.active_field = None;
        self.cursor = 0;
        self.anchor = None;
        self.marked_range = None;
        self.last_layout = None;
        self.last_bounds = None;
        self.last_scroll_x = px(0.);
    }

    fn clear_pair(&mut self) {
        self.pair = None;
        self.pair_rows.clear();
        self.pair_truncated = false;
    }

    fn busy(&self) -> bool {
        self.capturing
            || self.inspecting
            || self.loading_pair.is_some()
            || self.restoring
            || self.forking
    }
}

impl HeronApp {
    pub(super) fn reset_snapshots_for_project(&mut self) {
        self.snapshot_generation = self.snapshot_generation.wrapping_add(1);
        self.snapshot_ui = SnapshotUiState::default();
    }

    pub(super) fn snapshot_has_draft_for(&self, path: &str) -> bool {
        if self.has_parked_source_draft(path) {
            return true;
        }
        self.editing
            && self.center_view != CenterView::Writing
            && self
                .reading_pair
                .as_ref()
                .map(|pair| &pair.path)
                .or_else(|| self.document.as_ref().map(|document| &document.path))
                .is_some_and(|active| same_source(active, path))
            && (self.editor.as_ref().is_some_and(|editor| editor.dirty())
                || self.standalone_conflict())
    }

    #[cfg(test)]
    pub(super) fn snapshot_pair_row_count(&self) -> usize {
        self.snapshot_ui.pair_rows.len()
    }

    fn snapshot_has_any_code_draft(&self) -> bool {
        self.has_parked_source_drafts()
            || self.standalone_conflict()
            || (self.editing && self.editor.as_ref().is_some_and(|editor| editor.dirty()))
    }

    fn snapshot_session_binding(&self) -> Option<(PathBuf, PathBuf, u64)> {
        self.session.as_ref().map(|session| {
            (
                session.root().to_path_buf(),
                session.data_dir().to_path_buf(),
                session.generation(),
            )
        })
    }

    pub(super) fn capture_project_snapshot(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.snapshot_ui.busy() {
            return;
        }
        let dirty_canvas = self
            .canvas
            .note_edit
            .as_ref()
            .is_some_and(|edit| edit.is_dirty());
        if self.guard_dirty_inspector("保存项目快照")
            || (dirty_canvas && self.guard_dirty_canvas_note("保存项目快照"))
            || self.guard_dirty_writing("保存项目快照")
            || self.guard_parked_source_drafts(cx)
        {
            self.snapshot_ui.error = Some(self.status.message.clone());
            cx.notify();
            return;
        }
        if let Some(path) = self
            .reading_pair
            .as_ref()
            .map(|pair| &pair.path)
            .or_else(|| self.document.as_ref().map(|document| &document.path))
            .filter(|_| self.snapshot_has_any_code_draft())
        {
            let message = if self.has_parked_source_drafts() {
                "其他源码状态待核对，请打开「文档」中的「草稿」查看。".into()
            } else {
                format!("{path} 还有草稿，请保存后再创建项目快照。")
            };
            self.snapshot_ui.error = Some(message.clone());
            self.status = Status {
                tone: Tone::Warn,
                message,
            };
            cx.notify();
            return;
        }
        let Some((root, data_dir, session_generation)) = self.snapshot_session_binding() else {
            return;
        };
        let generation = self.snapshot_generation;
        let request = self.snapshot_ui.capture_request.wrapping_add(1);
        self.snapshot_ui.capture_request = request;
        self.snapshot_ui.capturing = true;
        self.snapshot_ui.error = None;
        let task = cx.background_executor().spawn(async move {
            let context = SnapshotContext::new(&root, &data_dir, session_generation)
                .map_err(|error| error.to_string())?;
            context
                .capture(session_generation, false)
                .map_err(|error| error.to_string())
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if generation != this.snapshot_generation
                    || request != this.snapshot_ui.capture_request
                {
                    return;
                }
                this.snapshot_ui.capturing = false;
                match result {
                    Ok(snapshot) => {
                        this.snapshot_ui.record_snapshot(snapshot.clone());
                        this.status = Status {
                            tone: Tone::Success,
                            message: format!(
                                "已保存项目快照 {} · {} 个文件",
                                short_snapshot_id(&snapshot.id),
                                snapshot.files.len()
                            ),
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

    pub(super) fn inspect_project_changes(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.snapshot_ui.busy() {
            return;
        }
        let Some(base) = self.snapshot_ui.base.clone() else {
            self.snapshot_ui.error = Some("请先保存当前项目快照。".to_string());
            cx.notify();
            return;
        };
        let Some((root, data_dir, session_generation)) = self.snapshot_session_binding() else {
            return;
        };
        let generation = self.snapshot_generation;
        let request = self.snapshot_ui.inspect_request.wrapping_add(1);
        self.snapshot_ui.inspect_request = request;
        self.snapshot_ui.inspecting = true;
        self.snapshot_ui.error = None;
        self.snapshot_ui.clear_pair();
        self.snapshot_ui.confirming_restore = false;
        let task_base = base.clone();
        let task = cx.background_executor().spawn(async move {
            let context = SnapshotContext::new(&root, &data_dir, session_generation)
                .map_err(|error| error.to_string())?;
            context
                .compare(session_generation, &task_base)
                .map_err(|error| error.to_string())
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if generation != this.snapshot_generation
                    || request != this.snapshot_ui.inspect_request
                {
                    return;
                }
                this.snapshot_ui.inspecting = false;
                match result {
                    Ok(diff) => {
                        let selected = diff
                            .changes
                            .iter()
                            .filter(|row| row.eligible && !this.snapshot_has_draft_for(&row.path))
                            .map(|row| row.path.clone())
                            .collect::<Vec<_>>();
                        let count = diff.changes.len();
                        let records_changed = diff.records_changed;
                        this.snapshot_ui.diff = Some(diff);
                        this.snapshot_ui.selected = selected;
                        this.snapshot_ui.mode = Some(SnapshotMode::Restore);
                        this.snapshot_ui.shown = SNAPSHOT_PAGE_SIZE;
                        this.snapshot_ui.clear_pair();
                        this.snapshot_ui.confirming_restore = false;
                        this.snapshot_ui.error = None;
                        // Keep the diff for a return visit. A late comparison must not
                        // replace feedback on the page the user has switched to.
                        if this.center_view == CenterView::Snapshots {
                            this.status = Status {
                                tone: Tone::Success,
                                message: if records_changed {
                                    format!("标注或关联有变化，另有 {count} 项文件变化")
                                } else if count == 0 {
                                    "磁盘上的项目文件与快照一致".to_string()
                                } else {
                                    format!("已核对 {count} 项项目变化")
                                },
                            };
                        }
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

    pub(super) fn begin_snapshot_fork(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.snapshot_ui.base.is_none() || self.snapshot_ui.busy() {
            return;
        }
        self.snapshot_ui.mode = Some(SnapshotMode::Fork);
        self.snapshot_ui.confirming_restore = false;
        self.snapshot_ui.error = None;
        self.snapshot_ui.clear_input_focus();
        cx.notify();
    }

    pub(super) fn toggle_snapshot_file(
        &mut self,
        _window: &mut Window,
        path: String,
        cx: &mut Context<Self>,
    ) {
        if self.snapshot_ui.busy() || self.snapshot_has_draft_for(&path) {
            return;
        }
        let eligible = self
            .snapshot_ui
            .diff
            .as_ref()
            .and_then(|diff| diff.changes.iter().find(|row| row.path == path))
            .is_some_and(|row| row.eligible);
        if !eligible {
            return;
        }
        if let Some(index) = self
            .snapshot_ui
            .selected
            .iter()
            .position(|selected| selected == &path)
        {
            self.snapshot_ui.selected.remove(index);
        } else {
            self.snapshot_ui.selected.push(path);
        }
        self.snapshot_ui.confirming_restore = false;
        self.snapshot_ui.error = None;
        cx.notify();
    }

    pub(super) fn clear_snapshot_selection(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.snapshot_ui.busy() {
            return;
        }
        self.snapshot_ui.selected.clear();
        self.snapshot_ui.confirming_restore = false;
        self.snapshot_ui.error = None;
        cx.notify();
    }

    pub(super) fn show_more_snapshot_files(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.snapshot_ui.busy() {
            return;
        }
        self.snapshot_ui.shown = self.snapshot_ui.shown.saturating_add(SNAPSHOT_PAGE_SIZE);
        cx.notify();
    }

    pub(super) fn compare_snapshot_file(
        &mut self,
        _window: &mut Window,
        path: String,
        cx: &mut Context<Self>,
    ) {
        if self.snapshot_ui.busy() {
            return;
        }
        let Some(base) = self.snapshot_ui.base.clone() else {
            return;
        };
        let Some(current) = self
            .snapshot_ui
            .diff
            .as_ref()
            .map(|diff| diff.current.clone())
        else {
            return;
        };
        let Some((root, data_dir, session_generation)) = self.snapshot_session_binding() else {
            return;
        };
        let generation = self.snapshot_generation;
        let request = self.snapshot_ui.pair_request.wrapping_add(1);
        self.snapshot_ui.pair_request = request;
        self.snapshot_ui.loading_pair = Some(path.clone());
        self.snapshot_ui.clear_pair();
        self.snapshot_ui.error = None;
        let task_path = path.clone();
        let task = cx.background_executor().spawn(async move {
            let context = SnapshotContext::new(&root, &data_dir, session_generation)
                .map_err(|error| error.to_string())?;
            context
                .read_pair(session_generation, &base, &current, &task_path)
                .map(|pair| {
                    let (rows, truncated) = snapshot_diff_rows(&pair);
                    (pair, rows, truncated)
                })
                .map_err(|error| error.to_string())
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if generation != this.snapshot_generation
                    || request != this.snapshot_ui.pair_request
                {
                    return;
                }
                this.snapshot_ui.loading_pair = None;
                match result {
                    Ok((pair, rows, truncated)) => {
                        this.snapshot_ui.pair = Some(pair);
                        this.snapshot_ui.pair_rows = rows;
                        this.snapshot_ui.pair_truncated = truncated;
                        this.snapshot_ui.error = None;
                    }
                    Err(error) => {
                        this.snapshot_ui.clear_pair();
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

    pub(super) fn request_restore_selected(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.snapshot_ui.busy() || self.snapshot_ui.selected.is_empty() {
            return;
        }
        self.snapshot_ui.confirming_restore = true;
        self.snapshot_ui.error = None;
        cx.notify();
    }

    pub(super) fn cancel_restore_confirmation(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.snapshot_ui.confirming_restore = false;
        cx.notify();
    }

    pub(super) fn confirm_restore_selected(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.snapshot_ui.busy() || !self.snapshot_ui.confirming_restore {
            return;
        }
        let Some(base) = self.snapshot_ui.base.clone() else {
            return;
        };
        let Some(current) = self
            .snapshot_ui
            .diff
            .as_ref()
            .map(|diff| diff.current.clone())
        else {
            return;
        };
        if self.snapshot_ui.selected.is_empty() {
            return;
        }
        let Some((root, data_dir, session_generation)) = self.snapshot_session_binding() else {
            return;
        };
        let selected = self.snapshot_ui.selected.clone();
        let blocked_drafts = selected
            .iter()
            .filter(|path| self.snapshot_has_draft_for(path))
            .cloned()
            .collect::<Vec<_>>();
        let generation = self.snapshot_generation;
        let request = self.snapshot_ui.restore_request.wrapping_add(1);
        self.snapshot_ui.restore_request = request;
        self.snapshot_ui.restoring = true;
        self.snapshot_ui.confirming_restore = false;
        self.snapshot_ui.error = None;
        let task_base = base.clone();
        let task_selected = selected.clone();
        let task = cx.background_executor().spawn(async move {
            let context = SnapshotContext::new(&root, &data_dir, session_generation)
                .map_err(|error| error.to_string())?;
            context
                .restore_selected(
                    session_generation,
                    &task_base,
                    &current,
                    &task_selected,
                    &blocked_drafts,
                )
                .map_err(|error| error.to_string())
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if generation != this.snapshot_generation
                    || request != this.snapshot_ui.restore_request
                {
                    return;
                }
                this.snapshot_ui.restoring = false;
                match result {
                    Ok(restored) => {
                        let active_path = this
                            .document
                            .as_ref()
                            .map(|document| document.path.clone())
                            .filter(|path| restored.restored.contains(path));
                        this.snapshot_ui.mode = None;
                        this.snapshot_ui.diff = None;
                        this.snapshot_ui.selected.clear();
                        this.snapshot_ui.clear_pair();
                        this.snapshot_ui.loading_pair = None;
                        this.snapshot_ui.confirming_restore = false;
                        this.snapshot_ui.error = None;
                        if let Some(path) = active_path {
                            this.open_document(&path, cx);
                            this.center_view = CenterView::Snapshots;
                            this.snapshot_ui.clear_input_focus();
                        }
                        this.status = Status {
                            tone: Tone::Success,
                            message: format!(
                                "已回退 {} 份源码，当前卡片和笔记已保留。安全快照 {}。",
                                restored.restored.len(),
                                short_snapshot_id(&restored.safety_snapshot_id)
                            ),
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

    pub(super) fn toggle_snapshot_local(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.snapshot_ui.busy() {
            return;
        }
        self.snapshot_ui.fork_local = !self.snapshot_ui.fork_local;
        self.snapshot_ui.error = None;
        cx.notify();
    }

    pub(super) fn create_snapshot_fork(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    fn start_snapshot_fork(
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

    pub(super) fn open_snapshot_fork(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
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

    pub(super) fn focus_snapshot_field(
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

    fn snapshot_field_text(&self) -> &str {
        self.snapshot_value(
            self.snapshot_ui
                .active_field
                .unwrap_or(SnapshotField::ForkName),
        )
    }

    fn snapshot_value(&self, field: SnapshotField) -> &str {
        match field {
            SnapshotField::ForkName => &self.snapshot_ui.fork_name,
            SnapshotField::Reason => &self.snapshot_ui.reason,
            SnapshotField::Next => &self.snapshot_ui.next,
        }
    }

    fn snapshot_field_selection_bytes(&self, text: &str) -> Option<Range<usize>> {
        let cursor = clamp_boundary(text, self.snapshot_ui.cursor);
        let anchor = self
            .snapshot_ui
            .anchor
            .map(|anchor| clamp_boundary(text, anchor))?;
        (anchor != cursor).then(|| anchor.min(cursor)..anchor.max(cursor))
    }

    fn replace_snapshot_field_range(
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
        let replacement = sanitize_snapshot_name(replacement, remaining);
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

    fn move_snapshot_cursor(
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

    pub(super) fn on_snapshot_field_key_down(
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

    pub(super) fn snapshot_text_for_range(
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

    pub(super) fn snapshot_selection_for_input(&self) -> Option<UTF16Selection> {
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

    pub(super) fn snapshot_marked_text_range(&self) -> Option<Range<usize>> {
        self.snapshot_ui.active_field?;
        let text = self.snapshot_field_text();
        self.snapshot_ui.marked_range.as_ref().map(|range| {
            let start = clamp_boundary(text, range.start);
            let end = clamp_boundary(text, range.end).max(start);
            offset_to_utf16(text, start)..offset_to_utf16(text, end)
        })
    }

    pub(super) fn snapshot_unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.snapshot_ui.marked_range.take().is_some() {
            window.notify_text_input_changed(&self.snapshot_focus);
            cx.notify();
        }
    }

    pub(super) fn snapshot_replace_input_range(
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

    pub(super) fn snapshot_replace_and_mark_input_range(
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

    pub(super) fn snapshot_bounds_for_range(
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

    pub(super) fn snapshot_character_index_for_point(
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

    pub(super) fn snapshot_text_length_utf16(&self) -> usize {
        self.snapshot_field_text().encode_utf16().count()
    }

    pub(super) fn snapshot_set_selected_text_range(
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

    pub(super) fn snapshot_accepts_text_input(&self) -> bool {
        self.snapshot_ui.active_field.is_some()
    }

    fn on_snapshot_input_mouse_down(
        &mut self,
        field: SnapshotField,
        event: &gpui::MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let was_active =
            self.snapshot_ui.active_field == Some(field) && self.snapshot_focus.is_focused(window);
        if !was_active {
            self.focus_snapshot_field(field, window, cx);
            return;
        }
        let Some(index) = self.snapshot_character_index_for_point(event.position) else {
            return;
        };
        let text = self.snapshot_field_text().to_owned();
        self.snapshot_ui.cursor = clamp_boundary(&text, offset_from_utf16(&text, index));
        self.snapshot_ui.anchor = None;
        self.snapshot_ui.marked_range = None;
        window.notify_text_selection_changed(&self.snapshot_focus);
        cx.notify();
    }

    pub(super) fn render_snapshots(&self, cx: &mut Context<Self>) -> Workspace {
        let ui = &self.snapshot_ui;
        let busy = ui.busy();
        let has_base = ui.base.is_some();
        let capture_label = if ui.capturing {
            "保存中…"
        } else if has_base {
            "保存快照"
        } else {
            "保存当前快照"
        };
        let inspect_label = if ui.inspecting {
            "核对中…"
        } else {
            "核对变化"
        };
        let count = ui.history.len();
        let focused = ui.timeline.position(
            ui.history
                .iter()
                .position(|(_, s)| ui.base.as_ref().is_some_and(|b| b.id == s.id)),
            count,
        );
        let mut timeline = div()
            .id("snapshot-timeline")
            .track_scroll(&ui.timeline.scroll)
            .on_key_down(cx.listener(move |app, event, _, cx| {
                app.snapshot_ui
                    .timeline
                    .navigate(event, focused, count, 0, cx);
            }))
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll();
        for (index, (saved, snapshot)) in ui.history.iter().enumerate() {
            let selected = ui.base.as_ref().is_some_and(|base| base.id == snapshot.id);
            let id = snapshot.id.clone();
            let generation = self.snapshot_generation;
            let seconds = saved
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs();
            let time = format!(
                "{:02}:{:02}:{:02}",
                seconds / 3600 % 24,
                seconds / 60 % 60,
                seconds % 60
            );
            timeline = timeline.child(
                rail_item(selected)
                    .id(("snapshot-time", index))
                    .role(gpui::Role::Button)
                    .aria_selected(selected)
                    .aria_label(format!("{time} UTC · {}", snapshot.id))
                    .when(!busy && count > 1 && index == focused, |row| {
                        super::shell::rail_stop(row, &self.workspace_list_focus)
                    })
                    .debug_selector(move || format!("snapshot-time-{index}"))
                    .when(!selected && !busy, |row| {
                        row.cursor_pointer()
                            .hover(|s| s.bg(rgba(tokens::HOVER_RGBA)))
                            .on_click(cx.listener(move |app, _, window, cx| {
                                cx.stop_propagation();
                                if generation != app.snapshot_generation || app.snapshot_ui.busy() {
                                    return;
                                }
                                let Some((_, base)) =
                                    app.snapshot_ui.history.iter().find(|(_, s)| s.id == id)
                                else {
                                    return;
                                };
                                let base = base.clone();
                                app.snapshot_ui.select_base(base);
                                app.inspect_project_changes(window, cx);
                            }))
                    })
                    .child(
                        div()
                            .flex_none()
                            .font_family(code_font())
                            .text_size(px(tokens::CAPTION))
                            .child(time),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .truncate()
                            .child(short_snapshot_id(&snapshot.id).to_owned()),
                    ),
            );
        }
        let rail = rail()
            .child(rail_heading("本次会话"))
            .child(
                div()
                    .h(px(tokens::ROW_COMPACT))
                    .flex_none()
                    .px_2()
                    .flex()
                    .items_center()
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(tokens::MUTED))
                    .truncate()
                    .child("最近 20 条 · UTC"),
            )
            .child(timeline);
        let header_actions =
            div()
                .flex()
                .items_center()
                .gap_1()
                .flex_none()
                .when(has_base, |actions| {
                    actions
                        .child(snapshot_button(
                            capture_label,
                            "snapshot-capture",
                            ui.mode.is_none(),
                            !busy,
                            Self::capture_project_snapshot,
                            cx,
                        ))
                        .child(snapshot_button(
                            inspect_label,
                            "snapshot-inspect",
                            false,
                            !busy,
                            Self::inspect_project_changes,
                            cx,
                        ))
                        .child(snapshot_button(
                            "另建项目",
                            "snapshot-fork-mode",
                            false,
                            !busy,
                            Self::begin_snapshot_fork,
                            cx,
                        ))
                });
        let header = toolbar()
            .id("snapshot-header")
            .debug_selector(|| "snapshot-header".to_string())
            .overflow_x_scroll()
            .child(motion::appear(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .truncate()
                    .text_size(px(tokens::TITLE))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(match ui.mode {
                        Some(SnapshotMode::Restore) => "文件变化",
                        Some(SnapshotMode::Fork) => "另建项目",
                        None => "快照详情",
                    }),
                match ui.mode {
                    Some(SnapshotMode::Restore) => "snapshot-title-restore",
                    Some(SnapshotMode::Fork) => "snapshot-title-fork",
                    None => "snapshot-title-detail",
                },
                cx,
            ))
            .child(header_actions);

        let mut body = div()
            .id("snapshot-body-scroll")
            .debug_selector(|| "snapshot-body".to_string())
            .text_size(px(tokens::BODY))
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .overflow_y_scroll()
            .bg(rgb(tokens::PANEL))
            .p_4()
            .flex()
            .flex_col()
            .gap_3();

        if let Some(error) = ui
            .error
            .as_ref()
            .filter(|error| **error != self.status.message)
        {
            body = body.child(
                div()
                    .debug_selector(|| "snapshot-error".to_string())
                    .w_full()
                    .px_3()
                    .py_2()
                    .border_l(px(2.))
                    .border_color(rgb(tokens::DANGER))
                    .bg(rgb(tokens::DANGER_SOFT))
                    .text_size(px(tokens::BODY))
                    .text_color(rgb(tokens::DANGER))
                    .child(error.clone()),
            );
        }

        let Some(base) = &ui.base else {
            body = body.child(
                start_view(
                    "snapshot-empty",
                    super::design::icons::Icon::History.draw(32., tokens::MUTED),
                    if ui.capturing {
                        "正在保存快照…"
                    } else {
                        "还没有快照"
                    },
                    "快照会在本机保存项目文件、标注和关联。你可以比较源码改动，或从快照另建项目。",
                )
                .child(
                    div()
                        .debug_selector(|| "snapshot-empty-capture".into())
                        .child(snapshot_button(
                            capture_label,
                            "snapshot-capture",
                            true,
                            !busy,
                            Self::capture_project_snapshot,
                            cx,
                        )),
                ),
            );
            let page = Workspace::new(body).selector("snapshot-panel");
            return if ui.history.is_empty() {
                page
            } else {
                page.rail(rail)
            };
        };

        let git_meta = match (&base.branch, &base.revision) {
            (Some(branch), Some(revision)) => format!(
                "{branch} · {revision}{}",
                if base.dirty {
                    " · 有本地修改"
                } else {
                    ""
                }
            ),
            (None, Some(revision)) => revision.to_string(),
            _ => "未记录 Git 提交".to_string(),
        };
        body = body.child(
            div()
                .debug_selector(|| "snapshot-base-card".to_string())
                .w_full()
                .pb_3()
                .border_b_1()
                .border_color(rgba(tokens::BORDER_RGBA))
                .flex_none()
                .bg(rgb(tokens::PANEL))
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
                                .text_size(px(tokens::BODY))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(rgb(tokens::TEXT))
                                .child(format!("快照 {}", short_snapshot_id(&base.id))),
                        )
                        .child(
                            div()
                                .px_2()
                                .py(px(1.))
                                .text_size(px(tokens::CAPTION))
                                .text_color(rgb(tokens::ACCENT))
                                .child(format!("{} 个文件", base.files.len())),
                        )
                        .child(
                            div()
                                .text_size(px(tokens::CAPTION))
                                .text_color(rgb(tokens::MUTED))
                                .child(format_snapshot_size(base.bytes)),
                        ),
                )
                .when_some(base.records.as_ref(), |panel, records| {
                    panel.child(
                        div()
                            .text_size(px(tokens::BODY))
                            .text_color(rgb(tokens::TEXT))
                            .child(format!(
                                "{} 个区域　{} 处关联　{} 条 PDF 标注　{} 张便签",
                                records.regions,
                                records.links,
                                records.annotations,
                                records.stickies
                            )),
                    )
                })
                .child(
                    div()
                        .text_size(px(tokens::CAPTION))
                        .text_color(rgb(tokens::MUTED))
                        .truncate()
                        .child(git_meta),
                ),
        );

        match ui.mode {
            Some(SnapshotMode::Restore) => {
                if let Some(diff) = &ui.diff {
                    body = self.render_snapshot_restore(body, diff, cx);
                }
            }
            Some(SnapshotMode::Fork) => {
                body = self.render_snapshot_fork(body, cx);
            }
            None => {
                let mut files = div().flex_none().flex().flex_col().child(
                    div()
                        .h(px(tokens::ROW))
                        .flex()
                        .items_center()
                        .text_size(px(tokens::CAPTION))
                        .text_color(rgb(tokens::MUTED))
                        .child("快照内的文件"),
                );
                for path in base.files.keys().take(ui.shown) {
                    files = files.child(
                        div()
                            .h(px(tokens::ROW))
                            .flex_none()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(super::design::icons::Icon::Document.draw(16., tokens::MUTED))
                            .child(
                                div()
                                    .min_w(px(0.))
                                    .truncate()
                                    .font_family(code_font())
                                    .text_size(px(tokens::CODE))
                                    .line_height(px(tokens::CODE_LINE))
                                    .child(path.clone()),
                            ),
                    );
                }
                if base.files.len() > ui.shown {
                    files = files.child(snapshot_button(
                        "再显示 50 项",
                        "snapshot-inventory-more",
                        false,
                        !busy,
                        Self::show_more_snapshot_files,
                        cx,
                    ));
                }
                body = body.child(files);
            }
        }

        Workspace::new(body)
            .selector("snapshot-panel")
            .tools(header)
            .rail(rail)
    }

    fn render_snapshot_restore(
        &self,
        mut body: gpui::Stateful<gpui::Div>,
        diff: &SnapshotDiff,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let ui = &self.snapshot_ui;
        let busy = ui.busy();
        let changes = &diff.changes;
        if diff.records_changed {
            body = body.child(
                div()
                    .text_size(px(tokens::BODY))
                    .text_color(rgb(tokens::TEXT))
                    .child(
                        "标注或关联已有变化。恢复源码会保留当前标注，另建项目可查看快照中的版本。",
                    ),
            );
        }
        if changes.is_empty() {
            return body.child(
                div()
                    .debug_selector(|| "snapshot-no-changes".to_string())
                    .w_full()
                    .p_4()
                    .flex_none()
                    .border_b_1()
                    .border_color(rgba(tokens::BORDER_RGBA))
                    .bg(rgb(tokens::PANEL))
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(tokens::OK))
                    .child("磁盘上的项目文件与快照一致。"),
            );
        }
        body = body.child(
            div()
                .debug_selector(|| "snapshot-summary".to_string())
                .w_full()
                .text_size(px(tokens::BODY))
                .text_color(rgb(tokens::MUTED))
                .child(format!(
                    "共 {} 项变化。仅勾选两边都有的源码；论文、笔记、卡片、新增和移走的文件保持现状。",
                    changes.len()
                )),
        );
        let mut file_list = div()
            .id("snapshot-files-scroll")
            .debug_selector(|| "snapshot-files".to_string())
            .w_full()
            .flex_none()
            .max_h(px(tokens::ROW * 6.))
            .overflow_y_scroll()
            .border_b_1()
            .border_color(rgba(tokens::BORDER_RGBA))
            .bg(rgb(tokens::PANEL));
        let visible = ui.shown.min(changes.len());
        for (index, row) in changes.iter().take(visible).enumerate() {
            let path = row.path.clone();
            let selected = ui.selected.contains(&row.path);
            let has_draft = self.snapshot_has_draft_for(&row.path);
            let enabled = row.eligible && !has_draft && !busy;
            let toggle_path = path.clone();
            let checkbox = div()
                .debug_selector(move || format!("snapshot-file-toggle-{index}"))
                .w(px(15.))
                .h(px(15.))
                .flex_none()
                .rounded_sm()
                .border_1()
                .border_color(if selected {
                    rgb(tokens::ACCENT)
                } else if enabled {
                    rgb(tokens::DISABLED)
                } else {
                    rgba(tokens::BORDER_RGBA)
                })
                .bg(rgb(if selected {
                    tokens::ACCENT
                } else {
                    tokens::PANEL
                }))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(tokens::CAPTION))
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(rgb(tokens::PANEL))
                .child(if selected { "✓" } else { "" });
            let label = div()
                .id(("snapshot-file-row", index))
                .debug_selector(move || format!("snapshot-file-{index}"))
                .w_full()
                .min_w(px(0.))
                .px_2()
                .h(px(tokens::ROW))
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .border_b_1()
                .border_color(rgba(tokens::BORDER_RGBA))
                .when(enabled, |this| {
                    this.cursor_pointer()
                        .hover(|style| style.bg(rgba(tokens::HOVER_RGBA)))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.toggle_snapshot_file(window, toggle_path.clone(), cx);
                        }))
                })
                .child(checkbox)
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .truncate()
                        .text_size(px(tokens::BODY))
                        .text_color(rgb(if enabled || selected {
                            tokens::TEXT
                        } else {
                            tokens::DISABLED
                        }))
                        .child(row.path.clone()),
                )
                .child(
                    div()
                        .flex_none()
                        .text_size(px(tokens::CAPTION))
                        .text_color(rgb(if has_draft {
                            tokens::WARN
                        } else {
                            tokens::MUTED
                        }))
                        .child(if has_draft {
                            "有草稿".to_string()
                        } else {
                            snapshot_kind_label(row.kind).to_string()
                        }),
                );
            let mut row_element = label;
            if row.kind == SnapshotChangeKind::Changed && row.preview_available {
                let diff_path = path.clone();
                let loading = ui.loading_pair.as_deref() == Some(path.as_str());
                let enabled = !busy;
                let mut button = div()
                    .id(("snapshot-diff-button", index))
                    .debug_selector(move || format!("snapshot-diff-{index}"))
                    .px_2()
                    .py(px(4.))
                    .rounded(px(tokens::CONTROL_RADIUS))
                    .border_1()
                    .border_color(rgba(tokens::BORDER_RGBA))
                    .bg(rgb(tokens::PANEL))
                    .text_size(px(tokens::BODY))
                    .text_color(rgb(if enabled {
                        tokens::TEXT
                    } else {
                        tokens::DISABLED
                    }))
                    .child(if loading { "读取中…" } else { "看差异" });
                if enabled {
                    button = button
                        .hover(|style| style.opacity(0.88))
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.compare_snapshot_file(window, diff_path.clone(), cx);
                        }));
                }
                row_element = row_element.child(button);
            }
            file_list = file_list.child(row_element);
        }
        if visible < changes.len() {
            file_list = file_list.child(div().w_full().p_2().flex().justify_center().child(
                snapshot_button(
                    "再显示 50 项",
                    "snapshot-show-more",
                    false,
                    !busy,
                    Self::show_more_snapshot_files,
                    cx,
                ),
            ));
        }
        body = body.child(file_list);

        if let Some(pair) = &ui.pair {
            body = body.child(self.render_snapshot_pair(pair));
        } else if ui.loading_pair.is_some() {
            body = body.child(
                div()
                    .debug_selector(|| "snapshot-diff-loading".to_string())
                    .w_full()
                    .p_3()
                    .flex_none()
                    .border_b_1()
                    .border_color(rgba(tokens::BORDER_RGBA))
                    .bg(rgb(tokens::PANEL))
                    .text_size(px(tokens::BODY))
                    .text_color(rgb(tokens::MUTED))
                    .child("正在读取差异…"),
            );
        }

        if ui.confirming_restore {
            body = body
                .child(
                    div()
                        .debug_selector(|| "snapshot-confirm".to_string())
                        .w_full()
                        .p_3()
                        .rounded(px(tokens::CARD_RADIUS))
                        .border_1()
                        .border_color(rgba((tokens::DANGER << 8) | 102))
                        .bg(rgba(tokens::DIFF_DEL_RGBA))
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(
                            div()
                                .text_size(px(tokens::BODY))
                                .text_color(rgb(tokens::DANGER))
                                .child("恢复会覆盖当前内容。回退前会保存当前版本，若文件再次变化，整组停止。"),
                        )
                        .child(
                            div()
                                .text_size(px(tokens::BODY))
                                .text_color(rgb(tokens::TEXT))
                                .child(ui.selected.join("、")),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .gap_2()
                                .flex_wrap().justify_end().child(snapshot_button(
                                    "取消",
                                    "snapshot-cancel-confirm",
                                    false,
                                    !busy,
                                    Self::cancel_restore_confirmation,
                                    cx,
                                )).child(snapshot_button(
                                    "确认回退所选源码",
                                    "snapshot-confirm-restore",
                                    true,
                                    !busy,
                                    Self::confirm_restore_selected,
                                    cx,
                                )),
                        ),
                );
        } else {
            body = body.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(snapshot_button(
                        if ui.restoring {
                            "回退中…".to_string()
                        } else {
                            format!("回退所选 {} 份源码…", ui.selected.len())
                        },
                        "snapshot-restore",
                        true,
                        !busy && !ui.selected.is_empty(),
                        Self::request_restore_selected,
                        cx,
                    ))
                    .child(snapshot_button(
                        "清空选择",
                        "snapshot-clear-selection",
                        false,
                        !busy && !ui.selected.is_empty(),
                        Self::clear_snapshot_selection,
                        cx,
                    )),
            );
        }
        body
    }

    fn render_snapshot_pair(&self, pair: &SnapshotPair) -> AnyElement {
        Self::render_diff_panel(
            &pair.path,
            &self.snapshot_ui.pair_rows,
            self.snapshot_ui.pair_truncated,
            false,
        )
    }

    fn render_diff_panel(
        path: &str,
        rows: &[SnapshotPairRow],
        truncated: bool,
        research: bool,
    ) -> AnyElement {
        let has_rows = !rows.is_empty();
        let mut list = div()
            .id(format!("snapshot-diff-scroll-{path}"))
            .debug_selector(|| "snapshot-diff-scroll".to_string())
            .w_full()
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll()
            .font_family(code_font())
            .text_size(px(tokens::CODE))
            .line_height(px(tokens::CODE_LINE))
            .font_features(tokens::tnum(&gpui::FontFeatures::default()));
        for (index, row) in rows.iter().enumerate() {
            let cell = |line: &Option<(usize, String)>, addition: bool| {
                let changed = row.changed && line.is_some();
                let text = line
                    .as_ref()
                    .map(|(number, text)| {
                        let sign = if !changed {
                            " "
                        } else if addition {
                            "+"
                        } else {
                            "-"
                        };
                        format!("{number:>4} {sign} {text}")
                    })
                    .unwrap_or_default();
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .px_2()
                    .py(px(2.))
                    .truncate()
                    .when(changed, |cell| {
                        cell.bg(rgba(if addition {
                            tokens::DIFF_ADD_RGBA
                        } else {
                            tokens::DIFF_DEL_RGBA
                        }))
                    })
                    .text_color(rgb(tokens::TEXT))
                    .child(text)
            };
            list = list.child(
                div()
                    .id(("snapshot-diff-row", index))
                    .w_full()
                    .flex()
                    .flex_row()
                    .h(px(tokens::ROW_COMPACT))
                    .hover(|style| style.bg(rgba(tokens::HOVER_RGBA)))
                    .child(
                        cell(&row.current, research)
                            .border_r_1()
                            .border_color(rgba(tokens::BORDER_RGBA)),
                    )
                    .child(cell(&row.snapshot, !research)),
            );
        }
        if !has_rows {
            list = list.child(
                div()
                    .p_3()
                    .text_size(px(tokens::BODY))
                    .text_color(rgb(tokens::MUTED))
                    .child("两个版本都是空文件"),
            );
        }
        div()
            .debug_selector(|| "snapshot-diff-panel".to_string())
            .w_full()
            .h(px(if research {
                (rows.len() as f32 * 24. + 48.).clamp(90., 330.)
            } else {
                300.
            }))
            .flex()
            .flex_col()
            .flex_none()
            .border_b_1()
            .border_color(rgba(tokens::BORDER_RGBA))
            .bg(rgb(tokens::PANEL))
            .overflow_hidden()
            .child(
                div()
                    .flex_none()
                    .h(px(tokens::ROW))
                    .w_full()
                    .flex()
                    .flex_row()
                    .border_b_1()
                    .border_color(rgba(tokens::BORDER_RGBA))
                    .bg(rgb(tokens::SIDEBAR))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .h_full()
                            .flex()
                            .items_center()
                            .border_r_1()
                            .border_color(rgba(tokens::BORDER_RGBA))
                            .child(
                                div()
                                    .debug_selector(|| "snapshot-diff-current".to_string())
                                    .flex_1()
                                    .min_w(px(0.))
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .truncate()
                                    .px_2()
                                    .text_size(px(tokens::CAPTION))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(rgb(tokens::TEXT))
                                    .child(if research {
                                        format!("+ 副本当前 · {path}")
                                    } else {
                                        format!("- 当前磁盘 · {path}")
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .h_full()
                            .flex()
                            .items_center()
                            .child(
                                div()
                                    .debug_selector(|| "snapshot-diff-snapshot".to_string())
                                    .flex_1()
                                    .min_w(px(0.))
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .truncate()
                                    .px_2()
                                    .text_size(px(tokens::CAPTION))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(rgb(tokens::TEXT))
                                    .child(if research {
                                        "− 创建时"
                                    } else {
                                        "+ 项目快照"
                                    }),
                            ),
                    ),
            )
            .when(truncated, |this| {
                this.child(
                    div()
                        .flex_none()
                        .px_2()
                        .py_1()
                        .bg(rgba(tokens::WARN_SOFT))
                        .text_size(px(tokens::CAPTION))
                        .text_color(rgb(tokens::WARN))
                        .child(if research {
                            format!("从首处差异起仅比较 {DIFF_LINE_LIMIT} 行，后续内容未比较。")
                        } else {
                            format!("差异较大，仅显示前 {DIFF_LINE_LIMIT} 行")
                        }),
                )
            })
            .child(list)
            .into_any_element()
    }

    fn render_snapshot_fork(
        &self,
        mut body: gpui::Stateful<gpui::Div>,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let ui = &self.snapshot_ui;
        let busy = ui.busy();
        let local_active = ui.fork_local;
        let mut form = div()
            .debug_selector(|| "snapshot-fork-panel".to_string())
            .w_full()
            .flex_none()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(tokens::MUTED))
                    .child("项目文件会写入新目录，标注和关联保存在本机。副本与原项目各自独立。"),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child("新项目目录名")
                    .child(self.render_snapshot_input(cx)),
            )
            .child(
                div()
                    .id("snapshot-fork-local")
                    .debug_selector(|| "snapshot-fork-local".to_string())
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, window, cx| {
                        cx.stop_propagation();
                        this.toggle_snapshot_local(window, cx);
                    }))
                    .child(
                        div()
                            .w(px(15.))
                            .h(px(15.))
                            .rounded_sm()
                            .border_1()
                            .border_color(rgb(if local_active {
                                tokens::ACCENT
                            } else {
                                tokens::DISABLED
                            }))
                            .bg(rgb(if local_active {
                                tokens::ACCENT
                            } else {
                                tokens::PANEL
                            }))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(tokens::CAPTION))
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(rgb(tokens::PANEL))
                            .child(if local_active { "✓" } else { "" }),
                    )
                    .child(
                        div()
                            .text_size(px(tokens::BODY))
                            .text_color(rgb(tokens::TEXT))
                            .child("放在本机研究副本目录"),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_end()
                    .gap_2()
                    .child(snapshot_button(
                        "取消",
                        "snapshot-fork-cancel",
                        false,
                        !busy,
                        |app, window, cx| {
                            if app.snapshot_ui.busy() {
                                return;
                            }
                            app.snapshot_ui.clear_input_focus();
                            app.snapshot_ui.mode = None;
                            window.focus(&app.root_focus, cx);
                            cx.notify();
                        },
                        cx,
                    ))
                    .child(snapshot_button(
                        if ui.forking {
                            "创建中…"
                        } else if local_active {
                            "创建研究副本"
                        } else {
                            "选择位置并创建副本"
                        },
                        "snapshot-fork-create",
                        ui.fork_target.is_none(),
                        !busy && !ui.fork_name.trim().is_empty(),
                        Self::create_snapshot_fork,
                        cx,
                    )),
            );
        if let Some(target) = &ui.fork_target {
            form = form.child(
                div()
                    .debug_selector(|| "snapshot-fork-result".to_string())
                    .w_full()
                    .p_3()
                    .rounded(px(tokens::CONTROL_RADIUS))
                    .bg(rgba(tokens::DIFF_ADD_RGBA))
                    .border_1()
                    .border_color(rgba(tokens::BORDER_RGBA))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .debug_selector(|| "snapshot-fork-target".to_string())
                            .flex_1()
                            .min_w(px(0.))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .truncate()
                            .text_size(px(tokens::BODY))
                            .text_color(rgb(tokens::TEXT))
                            .child(target.display().to_string()),
                    )
                    .child(snapshot_button(
                        "打开研究副本",
                        "snapshot-open-fork",
                        true,
                        !busy,
                        Self::open_snapshot_fork,
                        cx,
                    )),
            );
        }
        body = body.child(form);
        body
    }

    fn render_snapshot_input(&self, cx: &mut Context<Self>) -> AnyElement {
        self.render_snapshot_field(SnapshotField::ForkName, "snapshot-fork-name", cx)
    }

    fn render_snapshot_field(
        &self,
        field: SnapshotField,
        selector: &'static str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let active = self.snapshot_ui.active_field == Some(field);
        let value = self.snapshot_value(field).to_owned();
        let listener = cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
            cx.stop_propagation();
            this.on_snapshot_input_mouse_down(field, event, window, cx);
        });
        let mut input = div()
            .id(selector)
            .debug_selector(move || selector.to_string())
            .h(px(28.))
            .w_full()
            .overflow_hidden()
            .px_2()
            .flex()
            .items_center()
            .rounded(px(tokens::CONTROL_RADIUS))
            .border_1()
            .border_color(if active {
                rgb(tokens::ACCENT)
            } else {
                rgba(tokens::BORDER_RGBA)
            })
            .bg(rgb(tokens::PANEL))
            .text_size(px(tokens::BODY))
            .text_color(rgb(tokens::TEXT))
            .cursor(CursorStyle::IBeam)
            .aria_label(field.placeholder())
            .when(field == SnapshotField::ForkName, |input| {
                input.track_focus(&self.snapshot_focus).tab_stop(true)
            })
            .on_mouse_down(MouseButton::Left, listener);
        if active {
            input = input
                .when(field != SnapshotField::ForkName, |input| {
                    input.track_focus(&self.snapshot_focus)
                })
                .on_key_down(cx.listener(Self::on_snapshot_field_key_down))
                .child(SnapshotInputElement { app: cx.entity() });
        } else if value.is_empty() {
            input = input.child(
                div()
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(tokens::DISABLED))
                    .child(field.placeholder()),
            );
        } else {
            input = input.child(
                div()
                    .min_w(px(0.))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .truncate()
                    .child(value),
            );
        }
        input.into_any_element()
    }
}

fn snapshot_button<F>(
    label: impl Into<SharedString>,
    selector: &'static str,
    primary: bool,
    enabled: bool,
    action: F,
    cx: &mut Context<HeronApp>,
) -> AnyElement
where
    F: Fn(&mut HeronApp, &mut Window, &mut Context<HeronApp>) + 'static,
{
    let label = label.into();
    let danger = selector == "snapshot-confirm-restore";
    let fill = if danger {
        tokens::DANGER
    } else {
        tokens::ACCENT
    };
    let (border, background, color) = if primary && enabled {
        (rgb(fill), rgb(fill), tokens::PANEL)
    } else if !enabled {
        (
            rgba(tokens::BORDER_RGBA),
            rgb(tokens::ACCENT_SOFT),
            tokens::DISABLED,
        )
    } else {
        (rgba(tokens::BORDER_RGBA), rgb(tokens::PANEL), tokens::TEXT)
    };
    let button = div()
        .id(selector)
        .role(gpui::Role::Button)
        .aria_label(label.clone())
        .debug_selector(move || selector.to_string())
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .h(px(28.))
        .px_2()
        .rounded(px(tokens::CONTROL_RADIUS))
        .border_1()
        .border_color(border)
        .bg(background)
        .text_size(px(tokens::BODY))
        .font_weight(if primary {
            gpui::FontWeight::SEMIBOLD
        } else {
            gpui::FontWeight::NORMAL
        })
        .text_color(rgb(color))
        .child(label);
    if !enabled {
        return button.aria_description("不可用").into_any_element();
    }
    let button = button.cursor_pointer();
    let button = if primary && !danger {
        button.hover(|style| style.bg(rgb(tokens::ACCENT_HOVER)))
    } else if primary {
        button.hover(|style| style.opacity(0.88))
    } else {
        button.hover(|style| style.bg(rgba(tokens::HOVER_RGBA)))
    };
    let action = super::design::controls::press_button(
        button,
        cx.listener(move |this, _, window, cx| {
            cx.stop_propagation();
            action(this, window, cx);
        }),
    );
    if primary { action.on_accent() } else { action }.into_any_element()
}

struct SnapshotInputElement {
    app: Entity<HeronApp>,
}

struct SnapshotInputPrepaint {
    line: ShapedLine,
    selection: Option<PaintQuad>,
    cursor: PaintQuad,
    scroll_x: gpui::Pixels,
}

impl Element for SnapshotInputElement {
    type RequestLayoutState = ();
    type PrepaintState = SnapshotInputPrepaint;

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
        // 这四个文件按归位表判在应用层，等到拆出视图代码时再共用 design::layout。
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = window.line_height().max(px(22.)).into();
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
        let text = app.snapshot_field_text().to_owned();
        let placeholder = app
            .snapshot_ui
            .active_field
            .unwrap_or(SnapshotField::ForkName)
            .placeholder();
        let display_text: SharedString = if text.is_empty() {
            placeholder.into()
        } else {
            text.clone().into()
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
            clamp_boundary(&text, app.snapshot_ui.cursor)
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
            app.snapshot_field_selection_bytes(&text)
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
                            rgba((tokens::ACCENT << 8) | 51),
                        )
                    })
                })
        };
        SnapshotInputPrepaint {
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
        let focus_handle = self.app.read(cx).snapshot_focus.clone();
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
        if focus_handle.is_focused(window) {
            window.paint_quad(prepaint.cursor.clone());
        }
        let line = prepaint.line.clone();
        let scroll_x = prepaint.scroll_x;
        self.app.update(cx, |app, _| {
            app.snapshot_ui.last_layout = Some(line);
            app.snapshot_ui.last_bounds = Some(bounds);
            app.snapshot_ui.last_scroll_x = scroll_x;
        });
    }
}

fn snapshot_kind_label(kind: SnapshotChangeKind) -> &'static str {
    match kind {
        SnapshotChangeKind::OnlyInSnapshot => "仅在快照中",
        SnapshotChangeKind::AddedLater => "后来新增",
        SnapshotChangeKind::Changed => "已变化",
    }
}

fn short_snapshot_id(id: &str) -> &str {
    id.get(..10).unwrap_or(id)
}

fn format_snapshot_size(bytes: u64) -> String {
    format!("{:.2} MiB", bytes as f64 / 1_048_576.0)
}

fn sanitize_snapshot_name(text: &str, max_chars: usize) -> String {
    text.chars()
        .map(|character| match character {
            '\r' | '\n' | '\t' => ' ',
            other => other,
        })
        .take(max_chars)
        .collect()
}

fn clamp_boundary(text: &str, mut index: usize) -> usize {
    index = index.min(text.len());
    while index > 0 && !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}

#[test]
fn changing_snapshot_clears_restore_intent_and_keeps_session_history() {
    let snapshot = |id: &str| ProjectSnapshot {
        id: id.to_owned(),
        records: None,
        files: Default::default(),
        bytes: 0,
        branch: None,
        revision: None,
        dirty: false,
    };
    let mut ui = SnapshotUiState::default();
    ui.record_snapshot(snapshot("first"));
    ui.record_snapshot(snapshot("second"));
    ui.record_snapshot(snapshot("second"));
    assert_eq!(ui.history.len(), 2);
    assert_eq!(ui.history[0].1.id, "second");
    ui.selected.push("src/main.rs".into());
    ui.confirming_restore = true;
    ui.select_base(ui.history[1].1.clone());
    assert_eq!(ui.base.as_ref().unwrap().id, "first");
    assert!(ui.selected.is_empty());
    assert!(!ui.confirming_restore);
    assert_eq!(ui.history[0].1.id, "second");
}

struct SnapshotPairRow {
    current: Option<(usize, String)>,
    snapshot: Option<(usize, String)>,
    changed: bool,
}

fn snapshot_diff_rows(pair: &SnapshotPair) -> (Vec<SnapshotPairRow>, bool) {
    let current_all = split_diff_lines(&pair.current);
    let snapshot_all = split_diff_lines(&pair.snapshot);
    let truncated = current_all.len() > DIFF_LINE_LIMIT || snapshot_all.len() > DIFF_LINE_LIMIT;
    let current = &current_all[..current_all.len().min(DIFF_LINE_LIMIT)];
    let snapshot = &snapshot_all[..snapshot_all.len().min(DIFF_LINE_LIMIT)];
    if current.len().saturating_mul(snapshot.len()) > DIFF_LCS_CELL_LIMIT {
        let mut rows = Vec::new();
        let count = current.len().max(snapshot.len());
        for index in 0..count {
            let left = current.get(index).cloned();
            let right = snapshot.get(index).cloned();
            let changed = left != right;
            rows.push(SnapshotPairRow {
                current: left.map(|line| (index + 1, line)),
                snapshot: right.map(|line| (index + 1, line)),
                changed,
            });
        }
        return (rows, truncated);
    }
    let old_count = snapshot.len();
    let new_count = current.len();
    let stride = new_count + 1;
    let mut table = vec![0u32; (old_count + 1) * stride];
    for old_index in 1..=old_count {
        for new_index in 1..=new_count {
            table[old_index * stride + new_index] =
                if snapshot[old_index - 1] == current[new_index - 1] {
                    table[(old_index - 1) * stride + new_index - 1] + 1
                } else {
                    table[(old_index - 1) * stride + new_index]
                        .max(table[old_index * stride + new_index - 1])
                };
        }
    }
    enum Op {
        Keep(usize, usize),
        Delete(usize),
        Insert(usize),
    }
    let mut reversed = Vec::new();
    let mut old_index = old_count;
    let mut new_index = new_count;
    while old_index > 0 || new_index > 0 {
        if old_index > 0 && new_index > 0 && snapshot[old_index - 1] == current[new_index - 1] {
            reversed.push(Op::Keep(old_index - 1, new_index - 1));
            old_index -= 1;
            new_index -= 1;
        } else if new_index > 0
            && (old_index == 0
                || table[old_index * stride + new_index - 1]
                    >= table[(old_index - 1) * stride + new_index])
        {
            reversed.push(Op::Insert(new_index - 1));
            new_index -= 1;
        } else {
            reversed.push(Op::Delete(old_index - 1));
            old_index -= 1;
        }
    }
    reversed.reverse();
    let mut rows = Vec::new();
    let mut pending_current: Vec<(usize, String)> = Vec::new();
    let mut pending_snapshot: Vec<(usize, String)> = Vec::new();
    let flush = |rows: &mut Vec<SnapshotPairRow>,
                 pending_current: &mut Vec<(usize, String)>,
                 pending_snapshot: &mut Vec<(usize, String)>| {
        let count = pending_current.len().max(pending_snapshot.len());
        for index in 0..count {
            rows.push(SnapshotPairRow {
                current: pending_current.get(index).cloned(),
                snapshot: pending_snapshot.get(index).cloned(),
                changed: true,
            });
        }
        pending_current.clear();
        pending_snapshot.clear();
    };
    for op in reversed {
        match op {
            Op::Delete(index) => pending_snapshot.push((index + 1, snapshot[index].clone())),
            Op::Insert(index) => pending_current.push((index + 1, current[index].clone())),
            Op::Keep(old_index, new_index) => {
                flush(&mut rows, &mut pending_current, &mut pending_snapshot);
                rows.push(SnapshotPairRow {
                    current: Some((new_index + 1, current[new_index].clone())),
                    snapshot: Some((old_index + 1, snapshot[old_index].clone())),
                    changed: false,
                });
            }
        }
    }
    flush(&mut rows, &mut pending_current, &mut pending_snapshot);
    (rows, truncated)
}

fn split_diff_lines(text: &str) -> Vec<String> {
    if text.is_empty() {
        return Vec::new();
    }
    let mut lines = text
        .split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line).to_string())
        .collect::<Vec<_>>();
    if text.ends_with('\n') && lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    lines
}
