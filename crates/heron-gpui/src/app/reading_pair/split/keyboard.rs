use super::*;

impl HeronApp {
    pub(in crate::app) fn on_split_key(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.center_view != CenterView::Document
            || self.research_copy_open()
            || self.pair_menu_open()
        {
            return;
        }
        let (Some(pair), Some(session)) = (&self.reading_pair, &self.session) else {
            return;
        };
        let key = event.keystroke.key.as_str();
        if pair.split.press.is_some() {
            if key == "escape" {
                self.cancel_split(cx);
            }
            if key != "f11" {
                cx.stop_propagation();
            }
            return;
        }
        if key == "escape"
            && (pair.split.drawer || pair.split.inspector == Inspector::Drawer)
            && !self.search_open
            && !self.choosing_stroke()
            && !self.confirming_file_reload()
            && !self.paper_box_active()
            && !self.editing_paper_note()
            && self.editor_marked_range.is_none()
            && self.outline_marked_text_range().is_none()
            && self.mcp_ui.field.marked_range.is_none()
            && !self.panel_gesture_active()
        {
            if pair.split.drawer {
                self.dismiss_pair_drawer(cx);
                if !self.editor_focus.is_focused(window) {
                    self.restore_pair_edit_focus(window, cx);
                }
            } else {
                self.toggle_pair_inspector(window, cx);
            }
            cx.stop_propagation();
            return;
        }
        if self.editing_paper_note()
            || !pair.split.focus.is_focused(window)
            || event.keystroke.modifiers.modified()
        {
            return;
        }
        let mut layout = session.split_layout();
        let geometry = pair.split.geometry;
        if geometry.single() || layout.collapsed.is_some() {
            if matches!(key, "space" | "enter") && !event.is_held {
                self.restore_split(window, cx);
                cx.stop_propagation();
            }
            return;
        }
        match key {
            "left" | "right" => {
                let current = geometry.paper(layout.ratio) / geometry.width;
                layout.ratio = (current + if key == "left" { -0.03 } else { 0.03 }).clamp(0.1, 0.9);
            }
            "home" | "enter" if !event.is_held => layout.collapsed = Some(CollapsedPane::Paper),
            "end" if !event.is_held => layout.collapsed = Some(CollapsedPane::Source),
            _ => return,
        }
        self.save_split(layout, cx);
        if let Some(pair) = self.reading_pair.as_ref() {
            window.focus(&pair.split.focus, cx);
        }
        cx.stop_propagation();
    }

    pub(super) fn restore_split(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.canvas.note_marked_range.is_some() || self.guard_paper_note("切换分栏", cx) {
            return;
        }
        let (Some(pair), Some(session)) = (&mut self.reading_pair, &self.session) else {
            return;
        };
        window.focus(&pair.split.focus, cx);
        if let Some(hidden) = pair.split.fallback {
            pair.split.fallback = Some(match hidden {
                CollapsedPane::Paper => CollapsedPane::Source,
                CollapsedPane::Source => CollapsedPane::Paper,
            });
            cx.notify();
        } else {
            self.save_split(
                SplitLayout {
                    collapsed: None,
                    ..session.split_layout()
                },
                cx,
            );
        }
    }
}
