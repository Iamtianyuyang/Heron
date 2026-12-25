use super::*;
use crate::app::{byte_index_for_column, byte_index_to_column};
use gpui_component::{
    input::{EditorState, InputHitArea, RopeExt},
    scroll::Scrollbar,
};

#[derive(PartialEq)]
pub(super) struct ComponentLayout {
    version: usize,
    viewport: Bounds<Pixels>,
    bounds: Bounds<Pixels>,
    offset: Point<Pixels>,
    scroll_y: f64,
    height: Pixels,
    left: Pixels,
    right: Pixels,
}

impl ComponentLayout {
    pub(super) fn measure(state: &EditorState) -> Option<Self> {
        let viewport = state.input_bounds();
        let height = state.line_height()?;
        if state.is_composing() || viewport.is_empty() || height <= px(0.) {
            return None;
        }
        Some(Self {
            version: state.display_map().version(),
            viewport,
            bounds: state.text_bounds()?,
            offset: state.scroll_offset(),
            scroll_y: state.scroll_y_f64(),
            height,
            left: viewport.left() + state.text_origin_offset()?,
            right: viewport.right() - Scrollbar::width(),
        })
    }

    pub(super) fn accepts(&self, position: Point<Pixels>) -> bool {
        self.viewport.contains(&position) && position.x >= self.left && position.x < self.right
    }

    fn hit(
        &self,
        state: &EditorState,
        editor: &EditorDocument,
        point: Point<Pixels>,
    ) -> Option<Position> {
        if !self.accepts(point) {
            return None;
        }
        let hit = state.hit_test(point)?;
        let InputHitArea::Text { offset, .. } = hit.area else {
            return None;
        };
        let location = state.text().offset_to_point(offset);
        if hit.spacer || hit.row != Some(location.row) {
            return None;
        }
        let byte = (location.row, location.column);
        Some(editor.range_from_utf8(byte, byte).ok()?.start)
    }

    pub(super) fn caret(
        &self,
        state: &EditorState,
        editor: &EditorDocument,
        input: Location,
    ) -> Option<Caret> {
        if Self::measure(state).as_ref() != Some(self)
            || state.text().lines_len() != editor.len_lines()
        {
            return None;
        }
        let position = match input {
            Location::Pin(position) => position,
            Location::Hit(point) => self.hit(state, editor, point)?,
        };
        let row = position.line;
        if row >= editor.len_lines() || state.display_map().is_buffer_line_hidden(row) {
            return None;
        }
        state.row_bounds(row)?;
        let line = editor.line_text(row)?;
        let rendered = state.text().slice_line(row);
        if line.len() != rendered.len() || !line.chars().eq(rendered.chars()) {
            return None;
        }
        let first = state.text().line_start_offset(row);
        let locate = |column| {
            let byte = byte_index_for_column(&line, column);
            if byte_index_to_column(&line, byte) != column {
                return None;
            }
            let offset = first.checked_add(byte)?;
            let bounds = state.range_to_bounds(&(offset..offset))?;
            Some(Caret {
                position: Position { line: row, column },
                center: bounds.center(),
                height: self.height,
            })
        };
        let Location::Hit(point) = input else {
            return locate(position.column);
        };
        [
            Some(position.column),
            position.column.checked_sub(1),
            position.column.checked_add(1),
        ]
        .into_iter()
        .flatten()
        .filter_map(locate)
        .find(|caret| {
            point.y >= caret.center.y - self.height * 0.5
                && point.y < caret.center.y + self.height * 0.5
        })
    }
}
