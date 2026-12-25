use super::*;
use crate::app::{
    byte_index_for_column, byte_index_to_column, EDITOR_GUTTER_WIDTH, EDITOR_LINE_HEIGHT,
    EDITOR_TOP_PADDING,
};

pub(super) struct NativeLayout {
    pub(super) viewport: Bounds<Pixels>,
    scroll: Point<Pixels>,
    left: Pixels,
}

impl NativeLayout {
    pub(super) fn measure(app: &HeronApp, bounds: Bounds<Pixels>) -> Self {
        Self {
            viewport: app.editor_scroll.bounds(),
            scroll: app.editor_scroll.offset(),
            left: bounds.left() + px(EDITOR_GUTTER_WIDTH),
        }
    }

    pub(super) fn accepts(&self, position: Point<Pixels>) -> bool {
        self.viewport.contains(&position) && position.x >= self.left
    }

    pub(super) fn caret(
        &self,
        app: &HeronApp,
        editor: &EditorDocument,
        input: Location,
    ) -> Option<Caret> {
        if app.editor_scroll.bounds() != self.viewport
            || app.editor_scroll.offset() != self.scroll
            || app.editor_scroll_offset != -self.scroll.y
        {
            return None;
        }
        let top = self.viewport.top() + self.scroll.y + px(EDITOR_TOP_PADDING);
        let height = px(EDITOR_LINE_HEIGHT);
        let index = match input {
            Location::Pin(position) => app.editor_wrap.row_for(position),
            Location::Hit(position) => {
                let last = app
                    .editor_wrap
                    .row_count(editor.len_lines())
                    .checked_sub(1)?;
                let visual = ((position.y - top) / height).floor().max(0.) as usize;
                visual.min(last)
            }
        };
        let layouts = &app.editor_visible_layouts;
        let slot = layouts.binary_search_by_key(&index, |(row, _)| *row).ok()?;
        let layout = &layouts[slot].1;
        let row = app.editor_wrap.row(index);
        let text: &str = &layout.text;
        let snapshot = editor.snapshot();
        let line = snapshot.get_line(row.start.line)?;
        let start = line.try_char_to_byte(row.start.column).ok()?;
        let end = start.checked_add(text.len())?;
        if start != row.start_byte || line.get_byte_slice(start..end)? != text {
            return None;
        }
        if let Some(limit) = row.end_byte {
            if limit != end {
                return None;
            }
        } else {
            let ending = line.get_byte_slice(end..)?;
            if ending != "" && ending != "\n" && ending != "\r\n" {
                return None;
            }
        }
        let left = self.left + row.indent;
        let position = match input {
            Location::Pin(position) => position,
            Location::Hit(hit) => {
                let horizontal = (hit.x - left).max(px(0.));
                let byte = if horizontal >= layout.width() {
                    text.len()
                } else {
                    layout.closest_index_for_x(horizontal)
                };
                if !text.is_char_boundary(byte) {
                    return None;
                }
                row.position(byte_index_to_column(text, byte), text.chars().count())
            }
        };
        if position.line != row.start.line || app.editor_wrap.row_for(position) != index {
            return None;
        }
        let column = position.column.checked_sub(row.start.column)?;
        let byte = byte_index_for_column(text, column);
        if byte_index_to_column(text, byte) != column {
            return None;
        }
        Some(Caret {
            position,
            center: point(
                left + layout.x_for_index(byte),
                top + height * (index as f32 + 0.5),
            ),
            height,
        })
    }
}
