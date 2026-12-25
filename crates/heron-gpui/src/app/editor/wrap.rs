use gpui::{px, Font, FontId, IndentAdjustment, LineFragment, Pixels, TextSystem};
use heron_editor::{EditorDocument, Position};
use std::sync::Arc;

#[derive(Default)]
pub(in crate::app) struct WrapMap {
    metrics: Option<(FontId, Pixels, Pixels)>,
    revision: u64,
    line_count: usize,
    breaks: Vec<Continuation>,
}

struct Continuation {
    start: Position,
    row: usize,
    byte: usize,
    indent: Pixels,
}

pub(in crate::app) struct DisplayRow {
    pub start: Position,
    pub start_byte: usize,
    pub end_byte: Option<usize>,
    pub indent: Pixels,
}

impl DisplayRow {
    pub fn text<'a>(&self, line: &'a str) -> &'a str {
        &line[self.start_byte..self.end_byte.unwrap_or(line.len())]
    }

    pub fn position(&self, column: usize, length: usize) -> Position {
        let last = length.saturating_sub(usize::from(self.end_byte.is_some()));
        Position {
            line: self.start.line,
            column: self.start.column + column.min(last),
        }
    }
}

impl WrapMap {
    pub fn row_count(&self, logical_lines: usize) -> usize {
        logical_lines + self.breaks.len()
    }

    pub fn row_for(&self, position: Position) -> usize {
        position.line + self.breaks.partition_point(|entry| entry.start <= position)
    }

    pub fn row(&self, index: usize) -> DisplayRow {
        let count = self.breaks.partition_point(|entry| entry.row <= index);
        let line = index - count;
        let continuation = count
            .checked_sub(1)
            .map(|last| &self.breaks[last])
            .filter(|entry| entry.row == index);
        DisplayRow {
            start: continuation.map_or(Position { line, column: 0 }, |entry| entry.start),
            start_byte: continuation.map_or(0, |entry| entry.byte),
            end_byte: self
                .breaks
                .get(count)
                .filter(|entry| entry.start.line == line)
                .map(|entry| entry.byte),
            indent: continuation.map_or(px(0.), |entry| entry.indent),
        }
    }

    pub fn refresh(
        &mut self,
        editor: &EditorDocument,
        system: &Arc<TextSystem>,
        font: Font,
        size: Pixels,
        width: Pixels,
    ) -> bool {
        let font_id = system.resolve_font(&font);
        let metrics = Some((font_id, size, width));
        if self.metrics == metrics && self.revision == editor.revision() {
            return false;
        }
        let previous = if self.metrics == metrics {
            editor.replaced_lines_since(self.revision)
        } else {
            None
        }
        .unwrap_or(0..self.line_count);
        let line_delta = editor.len_lines() as isize - self.line_count as isize;
        let current = previous.start..previous.end.saturating_add_signed(line_delta);
        let first = self
            .breaks
            .partition_point(|entry| entry.start.line < previous.start);
        let end = self
            .breaks
            .partition_point(|entry| entry.start.line < previous.end);
        let mut wrapper = system.line_wrapper(font, size);
        let space = system.layout_width(font_id, size, ' ');
        let mut replacements = Vec::new();
        editor.visit_lines(current, |line, text| {
            if text.is_empty()
                || (text.is_ascii() && space * text.len() as f32 <= width && !text.contains('\t'))
            {
                return;
            }
            let mut byte = 0;
            let mut column = 0;
            let fragments = [LineFragment::text(text)];
            for boundary in wrapper.wrap_line(&fragments, width, IndentAdjustment::ExtraColumns(4))
            {
                column += text[byte..boundary.ix].chars().count();
                byte = boundary.ix;
                replacements.push(Continuation {
                    start: Position { line, column },
                    byte,
                    row: line + first + replacements.len() + 1,
                    indent: space * boundary.next_indent as f32,
                });
            }
        });
        let row_delta = line_delta + replacements.len() as isize - (end - first) as isize;
        if row_delta != 0 || line_delta != 0 {
            for entry in &mut self.breaks[end..] {
                entry.start.line = entry.start.line.saturating_add_signed(line_delta);
                entry.row = entry.row.saturating_add_signed(row_delta);
            }
        }
        self.breaks.splice(first..end, replacements);
        self.metrics = metrics;
        self.revision = editor.revision();
        self.line_count = editor.len_lines();
        true
    }
}
