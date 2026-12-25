use super::*;
use heron_app::{CheckpointInput, CheckpointLocation};
use heron_domain::links::Link;

mod resume;
#[cfg(test)]
mod tests;
mod view;

#[derive(Default)]
pub(super) struct CheckpointState {
    pub(super) available: bool,
    current: Option<ResearchCheckpoint>,
    verified_file: Option<String>,
    location: Option<CheckpointLocation>,
    expanded: bool,
    unverified: Option<String>,
}

impl HeronApp {
    pub(in crate::app) fn editing_checkpoint(&self) -> bool {
        matches!(
            self.snapshot_ui
                .research
                .dialog
                .as_ref()
                .map(|dialog| &dialog.stage),
            Some(Stage::Editing { .. })
        )
    }

    fn checkpoint_target(&self) -> Option<(&Link, u32)> {
        self.snapshot_ui.research.baseline.as_ref()?;
        let selected = self.selected_link.as_ref()?;
        if self.snapshot_ui.checkpoint_blocks(selected) {
            return None;
        }
        self.page_links()
            .find(|(_, link, _)| &link.id == selected)
            .map(|(area, link, _)| (link, area.page))
    }

    fn edit_checkpoint(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.checkpoint_target().is_none() || !self.begin_research_dialog(window, cx) {
            return;
        }
        self.snapshot_ui.reason.clear();
        self.snapshot_ui.next.clear();
        if let Some(dialog) = &mut self.snapshot_ui.research.dialog {
            dialog.stage = Stage::Editing {
                error: None,
                saving: false,
            };
        }
        self.focus_snapshot_field(SnapshotField::Reason, window, cx);
    }

    pub(super) fn cancel_checkpoint(
        &mut self,
        explicit: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(dialog) = &mut self.snapshot_ui.research.dialog else {
            return;
        };
        let Stage::Editing {
            error,
            saving: false,
        } = &mut dialog.stage
        else {
            return;
        };
        if !explicit && (!self.snapshot_ui.reason.is_empty() || !self.snapshot_ui.next.is_empty()) {
            *error = Some("已保留草稿。请保存断点，或点「放弃草稿」取消。".into());
            cx.notify();
            return;
        }
        self.close_checkpoint(window, cx);
    }

    fn close_checkpoint(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.snapshot_ui.clear_input_focus();
        self.snapshot_ui.reason.clear();
        self.snapshot_ui.next.clear();
        if let Some(dialog) = self.snapshot_ui.research.dialog.take() {
            window.focus(&dialog.previous, cx);
        }
        cx.notify();
    }

    pub(super) fn checkpoint_save_error(
        &mut self,
        message: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(dialog) = &mut self.snapshot_ui.research.dialog {
            dialog.stage = Stage::Editing {
                error: Some(message),
                saving: false,
            };
            let field = if self.snapshot_ui.reason.trim().is_empty() {
                SnapshotField::Reason
            } else {
                SnapshotField::Next
            };
            self.focus_snapshot_field(field, window, cx);
            cx.notify();
        }
    }

    fn save_checkpoint(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(
            self.snapshot_ui
                .research
                .dialog
                .as_ref()
                .map(|dialog| &dialog.stage),
            Some(Stage::Editing { saving: false, .. })
        ) || self.snapshot_ui.marked_range.is_some()
        {
            return;
        }
        let reason = self.snapshot_ui.reason.trim();
        let next = self.snapshot_ui.next.trim();
        if reason.is_empty() || next.is_empty() || reason.len() > 4096 || next.len() > 4096 {
            self.checkpoint_save_error(
                "请填写修改理由与下一步，每项不超过 4096 字节。".into(),
                window,
                cx,
            );
            return;
        }
        let (Some(session), Some(document), Some(editor), Some((link, page))) = (
            self.session.as_ref(),
            self.document.as_ref(),
            self.editor.as_ref().filter(|editor| !editor.dirty()),
            self.checkpoint_target(),
        ) else {
            self.checkpoint_save_error(
                "请先保存源码，并确认当前论文与源码仍有关联。".into(),
                window,
                cx,
            );
            return;
        };
        let input = CheckpointInput {
            paper: document.path.clone(),
            page,
            link_id: link.id.clone(),
            path: link.code.path.clone(),
            file_hash: editor.file_hash().to_string(),
            reason: reason.to_owned(),
            next: next.to_owned(),
        };
        let context = match session.research_copy_context() {
            Ok(context) => context,
            Err(error) => return self.checkpoint_save_error(error.to_string(), window, cx),
        };
        if let Some(dialog) = &mut self.snapshot_ui.research.dialog {
            dialog.stage = Stage::Editing {
                error: None,
                saving: true,
            };
        }
        self.snapshot_ui.clear_input_focus();
        window.focus(&self.root_focus, cx);
        self.run_copy_task(window, cx, move || {
            context.save_checkpoint(input).map(Outcome::Saved)
        });
    }

    pub(in crate::app::snapshots::research_copy) fn finish_checkpoint_save(
        &mut self,
        checkpoint: ResearchCheckpoint,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_checkpoint(window, cx);
        let file_hash = self
            .editor
            .as_ref()
            .map(|editor| editor.file_hash().to_owned());
        self.set_visible_checkpoint(checkpoint, None, file_hash);
        self.status = Status {
            tone: Tone::Success,
            message: "研究断点已保存 · 可随时继续研究".into(),
        };
    }

    fn set_visible_checkpoint(
        &mut self,
        checkpoint: ResearchCheckpoint,
        location: Option<CheckpointLocation>,
        verified_file: Option<String>,
    ) {
        self.snapshot_ui.research.checkpoint = CheckpointState {
            available: true,
            current: Some(checkpoint),
            verified_file,
            location,
            expanded: true,
            unverified: None,
        };
        if let Some(pair) = &mut self.reading_pair {
            pair.margins = Default::default();
        }
    }
}
