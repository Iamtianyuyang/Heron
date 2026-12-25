use super::{EditorDocument, Position, TextRange};
use heron_app::session::{is_identifier_continue, is_identifier_start};

impl EditorDocument {
    pub fn identifier_at(&self, position: Position) -> Option<TextRange> {
        let line = self.text.get_line(position.line)?;
        if !is_identifier_continue(line.get_char(position.column)?) {
            return None;
        }
        let mut left = line.chars_at(position.column);
        let mut start = position;
        while left.prev().is_some_and(is_identifier_continue) {
            start.column -= 1;
        }
        if !is_identifier_start(line.char(start.column)) {
            return None;
        }
        let width = line
            .chars_at(position.column)
            .take_while(|&character| is_identifier_continue(character))
            .count();
        let end = Position {
            column: position.column + width,
            ..position
        };
        Some(TextRange { start, end })
    }

    pub fn is_identifier(&self, range: TextRange) -> bool {
        if range.start.line != range.end.line || range.start >= range.end {
            return false;
        }
        let Some(line) = self.text.get_line(range.start.line) else {
            return false;
        };
        let start = range.start.column;
        let end = range.end.column;
        end <= line.len_chars()
            && line.get_char(start).is_some_and(is_identifier_start)
            && (start == 0 || !is_identifier_continue(line.char(start - 1)))
            && !line.get_char(end).is_some_and(is_identifier_continue)
            && line
                .slice(start + 1..end)
                .chars()
                .all(is_identifier_continue)
    }
}
