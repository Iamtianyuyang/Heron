use super::*;
use gpui::Point;
use heron_app::CodeFrameRange;
use heron_domain::links::CodeAnchor;

mod pointer;
#[cfg(test)]
mod tests;

impl HeronApp {
    pub(in crate::app) fn active_code_anchor(&self) -> Option<CodeAnchor> {
        let pair = self.reading_pair.as_ref()?;
        selection_anchor(self.editor.as_ref()?, &pair.path)
    }

    pub(in crate::app) fn code_anchor_for_range(&self, range: TextRange) -> Option<CodeAnchor> {
        let pair = self.reading_pair.as_ref()?;
        range_anchor(self.editor.as_ref()?, &pair.path, range)
    }

    pub(in crate::app) fn visible_code_bounds(
        &self,
        anchor: &CodeAnchor,
    ) -> Option<Bounds<Pixels>> {
        let pair = self.reading_pair.as_ref()?;
        let editor = self.editor.as_ref()?;
        if pair.path != anchor.path || anchor.start == 0 || anchor.end as usize > editor.len_lines()
        {
            return None;
        }
        let viewport = self.editor_scroll.bounds();
        let layouts = &self.editor_visible_layouts;
        let first_line = anchor.start as usize - 1;
        let last_line = anchor.end.checked_sub(1)? as usize;
        if first_line > self.editor_wrap.row(layouts.last()?.0).start.line
            || last_line < self.editor_wrap.row(layouts.first()?.0).start.line
        {
            return None;
        }
        let start = column_position(editor, first_line, anchor.start_column.unwrap_or(1))?;
        let end = match anchor.end_column {
            None | Some(1) => Position {
                line: last_line,
                column: usize::MAX,
            },
            Some(column) => column_position(editor, last_line, column)?,
        };
        let first_row = self.editor_wrap.row_for(start);
        let offset = layouts.partition_point(|(index, _)| *index < first_row);
        let mut visible: Option<Bounds<Pixels>> = None;
        for (index, layout) in &layouts[offset..] {
            let row = self.editor_wrap.row(*index);
            if row.start >= end {
                break;
            }
            let left = start.max(row.start).column - row.start.column;
            let right_byte = if row.start.line == end.line && end.column < usize::MAX {
                byte_index_for_column(&layout.text, end.column - row.start.column)
            } else {
                layout.text.len()
            };
            let origin = viewport.left() + px(EDITOR_GUTTER_WIDTH) + row.indent;
            let start_x = origin + layout.x_for_index(byte_index_for_column(&layout.text, left));
            let end_x = origin + layout.x_for_index(right_byte);
            let top = viewport.top() + px(EDITOR_TOP_PADDING + *index as f32 * EDITOR_LINE_HEIGHT)
                - self.editor_scroll_offset;
            let bounds = Bounds::from_corners(
                point(start_x, top),
                point(end_x.max(start_x + px(1.)), top + px(EDITOR_LINE_HEIGHT)),
            )
            .intersect(&viewport);
            if bounds.size.width > px(0.) && bounds.size.height > px(0.) {
                visible = Some(visible.map_or(bounds, |prior| prior.union(&bounds)));
            }
        }
        visible
    }

    pub(in crate::app) fn code_frame_resize_range(
        &self,
        anchor: &CodeAnchor,
        top: bool,
        position: Point<Pixels>,
    ) -> Option<CodeFrameRange> {
        let editor = self.editor.as_ref()?;
        let rows: Vec<_> = self
            .editor_visible_layouts
            .iter()
            .map(|(row, _)| (*row, (self.editor_wrap.row(*row).start.line + 1) as u32))
            .collect();
        snap_code_frame_range(
            anchor,
            top,
            &rows,
            editor.len_lines(),
            self.editor_scroll.bounds().top(),
            self.editor_scroll_offset,
            position.y,
        )
    }

    pub(in crate::app) fn code_frame_resize_edges(
        &self,
        anchor: &CodeAnchor,
    ) -> (Option<Pixels>, Option<Pixels>) {
        let (Some(pair), Some(editor)) = (&self.reading_pair, &self.editor) else {
            return (None, None);
        };
        if pair.path != anchor.path
            || anchor.start == 0
            || anchor.end < anchor.start
            || anchor.end as usize > editor.len_lines()
        {
            return (None, None);
        }
        let layouts = &self.editor_visible_layouts;
        let viewport = self.editor_scroll.bounds();
        let first_line = anchor.start as usize - 1;
        let last_line = anchor.end.saturating_sub(1) as usize;
        let Some(start) = column_position(editor, first_line, anchor.start_column.unwrap_or(1))
        else {
            return (None, None);
        };
        let end = match anchor.end_column {
            None | Some(1) => Position {
                line: last_line,
                column: usize::MAX,
            },
            Some(column) => {
                let Some(position) = column_position(editor, last_line, column) else {
                    return (None, None);
                };
                position
            }
        };
        let first_row = self.editor_wrap.row_for(start);
        let offset = layouts.partition_point(|(index, _)| *index < first_row);
        let row_top = |index: usize| {
            viewport.top() + px(EDITOR_TOP_PADDING + index as f32 * EDITOR_LINE_HEIGHT)
                - self.editor_scroll_offset
        };
        let top = layouts.get(offset).and_then(|(index, _)| {
            if *index != first_row || self.editor_wrap.row(*index).start >= end {
                return None;
            }
            let top = row_top(*index);
            (top >= viewport.top()).then_some(top)
        });
        let mut bottom = None;
        for (index, _) in &layouts[offset..] {
            if self.editor_wrap.row(*index).start >= end {
                break;
            }
            let next = row_top(*index) + px(EDITOR_LINE_HEIGHT);
            if next <= viewport.bottom() {
                bottom = Some(next);
            } else {
                bottom = None;
                break;
            }
        }
        (top, bottom)
    }
}

fn snap_code_frame_range(
    anchor: &CodeAnchor,
    top: bool,
    rows: &[(usize, u32)],
    total_lines: usize,
    viewport_top: Pixels,
    scroll_offset: Pixels,
    pointer_y: Pixels,
) -> Option<CodeFrameRange> {
    if anchor.start == 0 || anchor.end < anchor.start || rows.is_empty() {
        return None;
    }
    let last_line = u32::try_from(total_lines).ok()?.max(1);
    if anchor.start > last_line || anchor.end > last_line {
        return None;
    }
    let pointer_y = if top {
        pointer_y + px(EDITOR_LINE_HEIGHT * 0.5)
    } else {
        pointer_y - px(EDITOR_LINE_HEIGHT * 0.5)
    };
    let target = rows
        .iter()
        .min_by(|(left_row, _), (right_row, _)| {
            let center = |row: usize| {
                f32::from(viewport_top)
                    + EDITOR_TOP_PADDING
                    + (row as f32 + 0.5) * EDITOR_LINE_HEIGHT
                    - f32::from(scroll_offset)
            };
            (center(*left_row) - f32::from(pointer_y))
                .abs()
                .total_cmp(&(center(*right_row) - f32::from(pointer_y)).abs())
        })?
        .1;
    let (start, end) = if top {
        (target.clamp(1, anchor.end), anchor.end)
    } else {
        (anchor.start, target.clamp(anchor.start, last_line))
    };
    (start >= 1 && start <= end).then(|| CodeFrameRange::preserve_columns(anchor, start, end))
}

fn column_position(editor: &EditorDocument, line: usize, column: u32) -> Option<Position> {
    let start = Position { line, column: 0 };
    if column == 1 {
        return (line < editor.len_lines()).then_some(start);
    }
    let origin = editor.utf16_offset_at(start).ok()?;
    let offset = origin.checked_add(column.checked_sub(1)? as usize)?;
    let position = editor.position_at_utf16(offset)?;
    (position.line == line).then_some(position)
}

pub(super) fn selection_anchor(editor: &EditorDocument, path: &str) -> Option<CodeAnchor> {
    range_anchor(editor, path, editor.selection())
}

/// Same anchor, but computed from the in-memory buffer even when the editor has
/// unsaved changes. Only the read-only MCP selection sampler uses this: it must
/// show the user what they are looking at, while a draft that will be saved must
/// keep waiting for a clean buffer.
pub(in crate::app) fn buffer_selection_anchor(
    editor: &EditorDocument,
    path: &str,
) -> Option<CodeAnchor> {
    anchor_from_range(editor, path, editor.selection(), true)
}

fn range_anchor(editor: &EditorDocument, path: &str, range: TextRange) -> Option<CodeAnchor> {
    anchor_from_range(editor, path, range, false)
}

fn anchor_from_range(
    editor: &EditorDocument,
    path: &str,
    range: TextRange,
    allow_dirty: bool,
) -> Option<CodeAnchor> {
    if editor.dirty() && !allow_dirty {
        return None;
    }
    let TextRange { start, end } = range;
    let whole_line = start == end;
    let mut snippet = if whole_line {
        editor.line_text(start.line)?
    } else {
        editor
            .slice_utf16(editor.utf16_offset_at(start).ok()?..editor.utf16_offset_at(end).ok()?)
            .ok()?
    };
    if snippet.contains('\r') {
        snippet = snippet.replace("\r\n", "\n").replace('\r', "\n");
    }
    let through_break = end.line > start.line && end.column == 0;
    if through_break {
        snippet.pop();
    }
    if snippet.trim().is_empty() {
        return None;
    }
    let column = |position: Position| {
        let origin = editor
            .utf16_offset_at(Position {
                column: 0,
                ..position
            })
            .ok()?;
        u32::try_from(editor.utf16_offset_at(position).ok()? - origin + 1).ok()
    };
    let (start_column, end_column) = if whole_line {
        (None, None)
    } else {
        (Some(column(start)?), Some(column(end)?))
    };
    let hash = format!(
        "sha256:{}",
        heron_store::sha256_hex(snippet.trim().as_bytes())
    );
    snippet.truncate(snippet.floor_char_boundary(4000));
    Some(CodeAnchor {
        path: path.to_string(),
        symbol: None,
        language: None,
        start: u32::try_from(start.line + 1).ok()?,
        end: u32::try_from(end.line + 1 - usize::from(through_break)).ok()?,
        start_column,
        end_column,
        snippet,
        hash,
    })
}
