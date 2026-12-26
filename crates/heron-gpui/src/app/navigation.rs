//! Switching workspaces preserves editor, draft and inspector guards.
use super::*;

impl HeronApp {
    pub(super) fn guard_navigation_composition(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.guard_component_composition(cx) {
            self.focus_source(window, cx);
            return true;
        }
        if self.marked_text_range(window, cx).is_none() {
            return false;
        }
        self.status = Status {
            tone: Tone::Warn,
            message: "请先完成输入法选字，或按 Esc 取消选字".into(),
        };
        cx.notify();
        true
    }

    pub(super) fn switch_center_view(
        &mut self,
        view: CenterView,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.guard_navigation_composition(window, cx) {
            return;
        }
        if self.center_view == view {
            match view {
                CenterView::Algorithms => self.ensure_algorithms_loaded(cx),
                CenterView::Snapshots => {}
                CenterView::Writing => self.refresh_writing_drafts(cx),
                CenterView::Settings => {}
                CenterView::Document => {}
            }
            cx.notify();
            return;
        }
        if self.center_view == CenterView::Document {
            if self.guard_paper_box(cx)
                || self.panel_gesture_active()
                || self.guard_file_composition(cx)
                || self.guard_dirty_canvas_note("切换页面")
            {
                cx.notify();
                return;
            }
            self.close_pair_menu(window, cx);
            self.close_stroke_menu(cx);
        }
        if self.standalone_source() && self.guard_parked_source_drafts(cx) {
            return;
        }
        if self.center_view == CenterView::Snapshots && view != CenterView::Snapshots {
            self.snapshot_ui.clear_input_focus();
        }
        // Retire a previous page's success message only after a successful switch.
        // Warnings, recovery actions and new feedback must remain visible.
        let previous = matches!(
            self.status.tone,
            Tone::Success | Tone::EditorSaved | Tone::PaperCancelled
        )
        .then(|| self.status.message.clone());
        match view {
            CenterView::Document => {
                if self.center_view == CenterView::Writing {
                    if self.guard_dirty_writing("切换到文档") {
                        cx.notify();
                        return;
                    }
                    self.leave_writing_view(CenterView::Document, cx);
                } else if self.finish_pending_document_reload(window, cx) {
                    return;
                }
                self.center_view = CenterView::Document;
                self.algorithm_ui.clear_input_focus();
                if self.editing && self.editor.is_some() {
                    self.focus_source(window, cx);
                } else {
                    window.focus(&self.root_focus, cx);
                }
            }
            CenterView::Algorithms => {
                if self.center_view == CenterView::Writing && self.guard_dirty_writing("切换到算法")
                {
                    cx.notify();
                    return;
                }
                if self.guard_dirty_inspector("切换到算法") {
                    cx.notify();
                    return;
                }
                if self.center_view == CenterView::Writing {
                    self.leave_writing_view(CenterView::Algorithms, cx);
                }
                self.center_view = CenterView::Algorithms;
                self.algorithm_ui.clear_input_focus();
                window.focus(&self.root_focus, cx);
                self.ensure_algorithms_loaded(cx);
            }
            CenterView::Snapshots => {
                if self.center_view == CenterView::Writing && self.guard_dirty_writing("切换到快照")
                {
                    cx.notify();
                    return;
                }
                if self.guard_dirty_inspector("切换到快照") {
                    cx.notify();
                    return;
                }
                if self.center_view == CenterView::Writing {
                    self.leave_writing_view(CenterView::Snapshots, cx);
                }
                self.center_view = CenterView::Snapshots;
                self.algorithm_ui.clear_input_focus();
                self.snapshot_ui.clear_input_focus();
                window.focus(&self.root_focus, cx);
            }
            CenterView::Writing => {
                if !self.begin_writing_view(window, cx) {
                    return;
                }
            }
            CenterView::Settings => {
                if self.center_view == CenterView::Writing && self.guard_dirty_writing("切换到设置")
                {
                    cx.notify();
                    return;
                }
                if self.guard_dirty_inspector("切换到设置") {
                    cx.notify();
                    return;
                }
                if self.center_view == CenterView::Writing {
                    self.leave_writing_view(CenterView::Settings, cx);
                }
                self.center_view = CenterView::Settings;
                self.algorithm_ui.clear_input_focus();
                self.snapshot_ui.clear_input_focus();
                self.settings_data_dir_error = None;
                window.focus(&self.root_focus, cx);
            }
        }
        if previous.as_ref() == Some(&self.status.message)
            && matches!(
                self.status.tone,
                Tone::Success | Tone::EditorSaved | Tone::PaperCancelled
            )
        {
            self.status = Status::ready();
        }
        cx.notify();
    }
}
