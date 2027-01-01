//! `impl HeronApp` 的capture部分：从 `snapshots.rs` 原样切出。

use super::super::{CenterView, HeronApp, Status, Tone};
use super::*;
impl HeronApp {
    pub(crate) fn reset_snapshots_for_project(&mut self) {
        self.snapshot_generation = self.snapshot_generation.wrapping_add(1);
        self.snapshot_ui = SnapshotUiState::default();
    }

    pub(crate) fn snapshot_has_draft_for(&self, path: &str) -> bool {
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
    pub(crate) fn snapshot_pair_row_count(&self) -> usize {
        self.snapshot_ui.pair_rows.len()
    }

    pub(crate) fn snapshot_has_any_code_draft(&self) -> bool {
        self.has_parked_source_drafts()
            || self.standalone_conflict()
            || (self.editing && self.editor.as_ref().is_some_and(|editor| editor.dirty()))
    }

    pub(crate) fn snapshot_session_binding(&self) -> Option<(PathBuf, PathBuf, u64)> {
        self.session.as_ref().map(|session| {
            (
                session.root().to_path_buf(),
                session.data_dir().to_path_buf(),
                session.generation(),
            )
        })
    }

    pub(crate) fn capture_project_snapshot(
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
}
