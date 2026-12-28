//! Switching workspaces preserves editor, draft and inspector guards.
use super::*;

impl Status {
    pub(super) fn page_result(&self) -> Option<&str> {
        matches!(
            self.tone,
            Tone::Success | Tone::EditorSaved | Tone::PaperCancelled
        )
        .then_some(self.message.as_str())
    }
}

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

    /// A page has one continuous tab order. Text editors keep indentation,
    /// and composition, search and modal dialogs retain their own keys.
    pub(super) fn step_workspace_focus(
        &mut self,
        backwards: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.inline_actions_open()
            || self.search_open
            || self.project_prompt_open
            || self.pair_menu_open()
            || self.choosing_stroke()
            || self.editing_paper_note()
            || (self.center_view == CenterView::Document
                && self.canvas.active
                && (self.canvas.note_edit.is_some()
                    || self.canvas.drag.is_some()
                    || self.canvas.menu.is_some()
                    || self.canvas.pending_rewire.is_some()))
            || matches!(
                self.active_input_target(window),
                Some(
                    InputTarget::Inspector
                        | InputTarget::CanvasNote
                        | InputTarget::Mcp
                        | InputTarget::Outline
                )
            )
            || self.marked_text_range(window, cx).is_some()
            || self.editor_focus.is_focused(window)
            || self.pdf_text.focus.is_focused(window)
            || self.component.as_ref().is_some_and(|component| {
                component.state.read(cx).focus_handle(cx).is_focused(window)
            })
        {
            return false;
        }
        if backwards {
            window.focus_prev(cx);
        } else {
            window.focus_next(cx);
        }
        match self.center_view {
            CenterView::Algorithms if self.algorithm_focus.is_focused(window) => {
                self.focus_algorithm_search(window, cx)
            }
            CenterView::Algorithms => self.algorithm_ui.clear_input_focus(),
            CenterView::Writing if self.writing_title_focus.is_focused(window) => {
                self.focus_writing_field(writing::WritingField::NewTitle, window, cx)
            }
            CenterView::Writing if self.writing_export_focus.is_focused(window) => {
                self.focus_writing_field(writing::WritingField::ExportTitle, window, cx)
            }
            CenterView::Writing => self.writing_ui.clear_input_focus(),
            CenterView::Snapshots if self.snapshot_focus.is_focused(window) => {
                self.focus_snapshot_field(snapshots::SnapshotField::ForkName, window, cx)
            }
            CenterView::Snapshots => self.snapshot_ui.clear_input_focus(),
            _ => {}
        }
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
                CenterView::Document if self.canvas.active => {
                    self.toggle_canvas_from_control(window, cx);
                }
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
        let previous = self.status.page_result().map(str::to_owned);
        match view {
            CenterView::Document => {
                if self.center_view == CenterView::Writing {
                    if self.guard_dirty_writing("切换到文档") {
                        cx.notify();
                        return;
                    }
                    self.leave_writing_view();
                }
                if self.finish_pending_document_reload(window, cx) {
                    return;
                }
                self.center_view = CenterView::Document;
                self.algorithm_ui.clear_input_focus();
                if self.canvas.active {
                    self.toggle_canvas_from_control(window, cx);
                } else if self.editing && self.editor.is_some() {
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
                    self.leave_writing_view();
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
                    self.leave_writing_view();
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
                    self.leave_writing_view();
                }
                self.center_view = CenterView::Settings;
                self.algorithm_ui.clear_input_focus();
                self.snapshot_ui.clear_input_focus();
                self.settings_data_dir_error = None;
                window.focus(&self.root_focus, cx);
            }
        }
        if previous.is_some() && previous.as_deref() == self.status.page_result() {
            self.status = Status::ready();
        }
        cx.notify();
    }
}
