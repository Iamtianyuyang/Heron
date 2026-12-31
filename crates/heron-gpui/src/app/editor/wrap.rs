use gpui::{px, Font, FontId, IndentAdjustment, LineFragment, Pixels, TextSystem};
use heron_editor::{EditorDocument, Position};
use std::sync::Arc;

use crate::app::design::tokens;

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
    /// Row pitch for the font size this map was last wrapped with. The
    /// paired reading pane changes that size, so callers read the pitch
    /// here instead of from a constant.
    pub(in crate::app) fn row_height(&self) -> f32 {
        self.metrics.map_or(tokens::CODE_LINE, |(_, size, _)| {
            tokens::source_leading(f32::from(size))
        })
    }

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
            if text.is_ascii() && !text.contains('\t') && space > px(0.) {
                let cols = (f32::from(width) / f32::from(space)).floor().max(1.) as usize;
                if (12..=80).contains(&cols) {
                    ascii_rows(text, cols, |byte, indent| {
                        replacements.push(Continuation {
                            start: Position { line, column: byte },
                            byte,
                            row: line + first + replacements.len() + 1,
                            indent: space * indent as f32,
                        });
                    });
                    return;
                }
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

fn is_ascii_ident(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

/// Wraps one ASCII source line to `cols` columns using the monospaced space
/// metric. `push(byte, indent_columns)` reports the start of every row after
/// the first, where `byte` is the row's first source byte and
/// `indent_columns` is its visual indentation in columns.
fn ascii_rows(text: &str, cols: usize, mut push: impl FnMut(usize, usize)) {
    let bytes = text.as_bytes();
    let leading = bytes.iter().take_while(|&&byte| byte == b' ').count();
    let indent = (leading + 4).min(cols / 4);
    let continuation = cols.saturating_sub(indent).max(1);
    let mut start = 0;
    let mut first = true;
    loop {
        let capacity = if first { cols } else { continuation };
        if bytes.len() - start <= capacity {
            break;
        }
        let mut boundary = start + capacity;
        if is_ascii_ident(bytes[boundary - 1]) && is_ascii_ident(bytes[boundary]) {
            let mut word_start = boundary;
            while word_start > start && is_ascii_ident(bytes[word_start - 1]) {
                word_start -= 1;
            }
            let row_has_content = bytes[start..word_start]
                .iter()
                .any(|byte| !byte.is_ascii_whitespace());
            if row_has_content {
                let look_end = (word_start + continuation + 1).min(bytes.len());
                let mut word_end = boundary;
                while word_end < look_end && is_ascii_ident(bytes[word_end]) {
                    word_end += 1;
                }
                if word_end - word_start <= continuation {
                    boundary = word_start;
                }
            }
        }
        push(boundary, indent);
        start = boundary;
        first = false;
    }
}

#[cfg(test)]
mod tests {
    use super::ascii_rows;

    fn rows(text: &str, cols: usize) -> Vec<(usize, usize)> {
        let mut starts = vec![(0usize, 0usize)];
        ascii_rows(text, cols, |byte, indent| starts.push((byte, indent)));
        starts
    }

    fn rebuild(text: &str, starts: &[(usize, usize)]) -> String {
        let mut out = String::new();
        for (index, &(start, _)) in starts.iter().enumerate() {
            let end = starts.get(index + 1).map_or(text.len(), |next| next.0);
            out.push_str(&text[start..end]);
        }
        out
    }

    fn row_width(text: &str, starts: &[(usize, usize)], index: usize) -> usize {
        let (start, indent) = starts[index];
        let end = starts.get(index + 1).map_or(text.len(), |next| next.0);
        if index == 0 {
            end - start
        } else {
            indent + end - start
        }
    }

    fn assert_token_unbroken(text: &str, starts: &[(usize, usize)], token: &str) {
        let mut from = 0;
        while let Some(found) = text[from..].find(token) {
            let start = from + found;
            let end = start + token.len();
            for &(boundary, _) in starts.iter().skip(1) {
                assert!(
                    boundary <= start || boundary >= end,
                    "{token:?} split at byte {boundary} in {text:?}"
                );
            }
            from = start + 1;
        }
    }

    fn leading_spaces(text: &str) -> usize {
        text.len() - text.trim_start_matches(' ').len()
    }

    #[test]
    fn nested_cpp_template_keeps_short_tokens_whole() {
        let text = "    std::map<Shape<float>, std::vector<std::pair<int, float>>> lookup;";
        for cols in 12..=80 {
            let starts = rows(text, cols);
            assert_eq!(rebuild(text, &starts), text, "cols {cols} reconstruction");
            let expected = (leading_spaces(text) + 4).min(cols / 4);
            for (index, &(_, indent)) in starts.iter().enumerate().skip(1) {
                assert_eq!(indent, expected, "cols {cols} row {index} indent");
            }
            for (index, _) in starts.iter().enumerate() {
                assert!(
                    row_width(text, &starts, index) <= cols,
                    "cols {cols} row {index} exceeds the width"
                );
            }
            for token in ["Shape", "float", "int", "vector"] {
                assert_token_unbroken(text, &starts, token);
            }
        }
    }

    #[test]
    fn hard_wraps_long_identifier_after_leading_whitespace() {
        let text = "        averyveryverylongidentifierthatexceedstherowwidthbyalotandkeepsgoingwithoutanybreak";
        for cols in 12..=80 {
            let starts = rows(text, cols);
            assert_eq!(rebuild(text, &starts), text, "cols {cols} reconstruction");
            for (index, _) in starts.iter().enumerate() {
                assert!(
                    row_width(text, &starts, index) <= cols,
                    "cols {cols} row {index} exceeds the width"
                );
            }
            assert!(
                starts.len() > 1,
                "cols {cols} expected the identifier to wrap"
            );
        }
    }
}
