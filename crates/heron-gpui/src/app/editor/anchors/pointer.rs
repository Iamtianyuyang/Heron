use super::*;
use gpui::Point;

impl HeronApp {
    fn accepts_source_actions(&self, position: Point<Pixels>) -> bool {
        self.reading_pair.is_some()
            && self.center_view == CenterView::Document
            && self.editing
            && self.component.is_none()
            && self.editor_marked_range.is_none()
            && !self.picking_parameter()
            && !self.editing_paper_note()
            && !self.sticky_hit_needed()
            && !self.paper_gesture_active()
            && !self.search_open
            && !self.pair_menu_open()
            && !self.choosing_stroke()
            && !self.confirming_file_reload()
            && self.editor_scroll.bounds().contains(&position)
    }

    pub(in crate::app) fn finish_source_selection(
        &mut self,
        event: &gpui::MouseUpEvent,
        cx: &mut Context<Self>,
    ) {
        if event.click_count > 1 || !self.accepts_source_actions(event.position) {
            return;
        }
        let Some(range) = self.editor.as_ref().map(EditorDocument::selection) else {
            return;
        };
        if range.start != range.end {
            self.show_code_actions(None, event.position, false, cx);
        } else if !self.paper_box_active() && self.editor_anchor.is_none() {
            if !self.show_source_block_at(event.position, range.start, false, cx) {
                self.clear_block_selection(cx);
            }
        }
    }

    pub(in crate::app) fn source_context_actions(
        &mut self,
        event: &gpui::MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let position = event.position;
        if self.editor_selecting || !self.accepts_source_actions(position) {
            return;
        }
        let Some(cursor) = self.editor_position_for_window_point(position) else {
            return;
        };
        let Some(range) = self.editor.as_ref().map(EditorDocument::selection) else {
            return;
        };
        window.prevent_default();
        cx.stop_propagation();
        let inside = position.x >= self.editor_scroll.bounds().left() + px(EDITOR_GUTTER_WIDTH)
            && range.start <= cursor
            && cursor < range.end;
        if !inside {
            self.end_editor_typing_group();
            if let Some(editor) = &mut self.editor {
                if editor.set_selection(TextRange::cursor(cursor)).is_err() {
                    return;
                }
            }
            self.editor_anchor = None;
            window.notify_text_selection_changed(&self.editor_focus);
            cx.notify();
            if !self.paper_box_active() && self.show_source_block_at(position, cursor, true, cx) {
                return;
            }
        }
        self.show_code_actions(None, position, true, cx);
    }
}
