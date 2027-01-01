//! `impl HeronApp` 的selection部分：从 `snapshots.rs` 原样切出。

use super::super::{CenterView, HeronApp, Status, Tone};
use super::*;
impl HeronApp {
    pub(crate) fn inspect_project_changes(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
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

    pub(crate) fn begin_snapshot_fork(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.snapshot_ui.base.is_none() || self.snapshot_ui.busy() {
            return;
        }
        self.snapshot_ui.mode = Some(SnapshotMode::Fork);
        self.snapshot_ui.confirming_restore = false;
        self.snapshot_ui.error = None;
        self.snapshot_ui.clear_input_focus();
        cx.notify();
    }

    pub(crate) fn toggle_snapshot_file(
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

    pub(crate) fn clear_snapshot_selection(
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

    pub(crate) fn show_more_snapshot_files(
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

    pub(crate) fn compare_snapshot_file(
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
                    let (rows, truncated) = diff_rows(&pair);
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

    pub(crate) fn request_restore_selected(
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

    pub(crate) fn cancel_restore_confirmation(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.snapshot_ui.confirming_restore = false;
        cx.notify();
    }

    pub(crate) fn confirm_restore_selected(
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

    pub(crate) fn toggle_snapshot_local(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.snapshot_ui.busy() {
            return;
        }
        self.snapshot_ui.fork_local = !self.snapshot_ui.fork_local;
        self.snapshot_ui.error = None;
        cx.notify();
    }
}
