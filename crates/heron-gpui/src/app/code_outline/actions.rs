use super::*;

impl HeronApp {
    pub(in crate::app) fn activate_outline_symbol(
        &mut self,
        line: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.code_outline.clear_input_focus();
        self.go_to_document_line(line, cx);
        // A jump to a function should expose its implementation, even when
        // the cursor would otherwise just fit in the bottom row.
        if self.reading_pair.is_some()
            && self.center_view == CenterView::Document
            && self.editor_marked_range.is_none()
        {
            if let Some(cursor) = self
                .editor_cursor_position()
                .filter(|c| c.line + 1 == line as usize)
            {
                let height = self.editor_scroll.bounds().size.height;
                let pitch = self.editor_wrap.row_height();
                let row = self.editor_wrap.row_for(cursor);
                let y = px(tokens::CODE_TOP_PAD + row as f32 * pitch);
                let inset = (height * 0.2).min(px(pitch * 7.));
                let visible = y + self.editor_scroll.offset().y;
                if height > px(0.) && (visible < inset || visible > height * 0.48) {
                    self.editor_scroll
                        .set_offset(point(px(0.), (inset - y).min(px(0.))));
                }
            }
        }
        if self.editing && self.editor.is_some() {
            self.focus_source(window, cx);
        } else {
            window.focus(&self.root_focus, cx);
        }
        cx.notify();
    }

    pub(in crate::app) fn focus_outline_filter(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.code_outline.sidebar_mode != SidebarMode::Outline {
            return;
        }
        let was_active = self.code_outline.filter_active;
        self.code_outline.filter_active = true;
        if !was_active {
            self.code_outline.cursor = self.code_outline.filter.len();
            self.code_outline.anchor = None;
            self.code_outline.marked_range = None;
            self.code_outline.last_layout = None;
            self.code_outline.last_bounds = None;
        }
        window.focus(&self.outline_focus, cx);
        window.request_virtual_keyboard();
        window.notify_text_input_changed(&self.outline_focus);
        window.notify_text_selection_changed(&self.outline_focus);
        cx.notify();
    }

    pub(in crate::app) fn outline_selection_bytes_for(&self, text: &str) -> Option<Range<usize>> {
        let cursor = clamp_boundary(text, self.code_outline.cursor);
        let anchor = self
            .code_outline
            .anchor
            .map(|anchor| clamp_boundary(text, anchor))?;
        (anchor != cursor).then(|| anchor.min(cursor)..anchor.max(cursor))
    }

    pub(in crate::app) fn replace_outline_filter_range(
        &mut self,
        start: usize,
        end: usize,
        replacement: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = self.code_outline.filter.clone();
        let start = clamp_boundary(&current, start.min(current.len()));
        let end = clamp_boundary(&current, end.min(current.len())).max(start);
        let replacement = sanitize_single_line(replacement);
        let mut next = current;
        next.replace_range(start..end, &replacement);
        self.code_outline.filter = next;
        self.code_outline.cursor = start + replacement.len();
        self.code_outline.anchor = None;
        self.code_outline.marked_range = None;
        self.code_outline.recompute_visible_symbols();
        window.notify_text_input_changed(&self.outline_focus);
        window.notify_text_selection_changed(&self.outline_focus);
        cx.notify();
    }
}
