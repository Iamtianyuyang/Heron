use super::*;

impl HeronApp {
    pub(in crate::app) fn handle_selected_code_block_delete_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(key) = selected_block_delete_key(
            &event.keystroke.key,
            event.keystroke.modifiers,
            event.is_held,
        ) else {
            return false;
        };
        let composing = self.editor_marked_range.is_some()
            || self.search_marked_range.is_some()
            || self.inspector_marked_range.is_some()
            || self.canvas.note_marked_range.is_some()
            || self
                .component
                .as_ref()
                .is_some_and(|component| component.state.read(cx).is_composing());
        let component_focused = self
            .component
            .as_ref()
            .is_some_and(|component| component.state.read(cx).focus_handle(cx).is_focused(window));
        let text_focused = self
            .active_input_target(window)
            .is_some_and(|target| target != super::super::InputTarget::Editor)
            || self.editor_focus.is_focused(window)
            || component_focused
            || self.pdf_text.focus.is_focused(window)
            || self
                .editor
                .as_ref()
                .is_some_and(|editor| editor.selection().start != editor.selection().end)
            || self.canvas.note_edit.is_some()
            || self.inspector_edit.is_some();
        let overlay_open = self.center_view != CenterView::Document
            || self.search_open
            || self.project_prompt_open
            || self.editor_error.is_some()
            || self.shell_menu_open()
            || self.research_copy_open()
            || self.pair_menu_open()
            || self.choosing_stroke()
            || self.confirming_file_reload()
            || self.picking_parameter()
            || self.editing_paper_note()
            || self.inspector_edit.is_some()
            || self.inline_actions_open()
            || self.canvas.menu.is_some();
        let gesture_active = self.paper_gesture_active()
            || self.paper_box_active()
            || self.canvas.note_edit.is_some()
            || self.canvas.drag.is_some()
            || self.canvas.pending_rewire.is_some();
        let pending_write =
            self.paper_box_active() || self.sticky_pending() || self.pdf_render_busy;
        let selected_id = self.selected_code_id().map(str::to_owned);
        let source_link_id = if selected_id.is_none() {
            self.selected_source_code_link_id().map(str::to_owned)
        } else {
            None
        };
        let refusal = if let Some(id) = selected_id.as_deref() {
            self.selected_code_block_delete_refusal(id)
        } else {
            source_link_id
                .as_deref()
                .and_then(|id| self.selected_source_link_delete_refusal(id))
        };
        let state = SelectedBlockDeleteState {
            composing,
            text_focused,
            overlay_open,
            gesture_active,
            pending_write,
            parked_drafts: self.has_parked_source_drafts(),
            eligible_block: selected_id.is_some() && refusal.is_none(),
        };
        if !selected_block_delete_input_allowed(Some(key), state) {
            return false;
        }
        // 选中的是连线时先断线：线留着框、框留着线，两个动词不许混。
        // 只有「在画布上选中了这条线」才走断线：源码里选中的行、选中的代码块
        // 都还是走各自的删除路径，删键不许改语义。
        let handled = if selected_id.is_none() && source_link_id.is_none() {
            self.delete_selected_wire(cx)
        } else {
            None
        };
        if let Some(handled) = handled {
            if handled {
                cx.stop_propagation();
            }
            return handled;
        }
        let Some(id) = selected_id else {
            if let Some(message) = refusal {
                if apply_selected_block_delete_warning(&mut self.status, message) {
                    cx.notify();
                }
            }
            return false;
        };
        if !selected_block_delete_allowed(Some(key), state) {
            if let Some(message) = refusal {
                if apply_selected_block_delete_warning(&mut self.status, message) {
                    cx.notify();
                }
            }
            return false;
        }
        self.remove_desk_code_block(&id, cx);
        cx.stop_propagation();
        true
    }
}
