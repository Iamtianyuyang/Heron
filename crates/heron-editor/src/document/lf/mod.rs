use ropey::RopeSlice;

use super::{EditorDocument, EditorError, Position, TextRange};

#[cfg(test)]
mod tests;

impl EditorDocument {
    pub fn lf_text(&self) -> String {
        let mut text = String::with_capacity(self.text.len_bytes());
        for chunk in self.text.chunks() {
            if chunk.contains('\r') {
                text.push_str(&chunk.replace("\r\n", "\n").replace('\r', "\n"));
            } else {
                text.push_str(chunk);
            }
        }
        text
    }

    pub fn range_from_utf8(
        &self,
        start: (usize, usize),
        end: (usize, usize),
    ) -> Result<TextRange, EditorError> {
        let position = |(line, byte)| {
            let content = self.text.get_line(line).ok_or(EditorError::InvalidRange)?;
            let column = content
                .try_byte_to_char(byte)
                .map_err(|_| EditorError::InvalidRange)?;
            if content.char_to_byte(column) != byte
                || byte > content.len_bytes() - ending(content).len()
            {
                return Err(EditorError::InvalidRange);
            }
            Ok(Position { line, column })
        };
        if start > end {
            return Err(EditorError::InvalidRange);
        }
        Ok(TextRange {
            start: position(start)?,
            end: position(end)?,
        })
    }

    pub(super) fn replace_lf(
        &mut self,
        range: TextRange,
        replacement: &str,
    ) -> Result<(), EditorError> {
        let (start, end) = self.offsets(range)?;
        let normalized;
        let replacement = if replacement.contains('\r') {
            normalized = replacement.replace("\r\n", "\n").replace('\r', "\n");
            normalized.as_str()
        } else {
            replacement
        };
        let original = self.text.slice(start..end);
        let (left, first) = common_extent(original.chars(), replacement.chars(), false);
        let rest = original.slice(left..);
        let (right, last) = common_extent(
            rest.chars_at(rest.len_chars()).reversed(),
            replacement[first..].chars().rev(),
            true,
        );
        let replacement = &replacement[first..replacement.len() - last];
        if left + right == original.len_chars() && replacement.is_empty() {
            return Ok(());
        }
        let changed = TextRange {
            start: self
                .position_at(start + left)
                .ok_or(EditorError::InvalidRange)?,
            end: self
                .position_at(end - right)
                .ok_or(EditorError::InvalidRange)?,
        };
        if !replacement.contains('\n') {
            return self.apply_replacement(changed, replacement);
        }
        let fallback = match ending(self.text.line(changed.start.line)) {
            "" if self
                .mirror
                .as_ref()
                .map_or(self.contains_crlf, |mirror| mirror.crlf) =>
            {
                "\r\n"
            }
            "" => "\n",
            local => local,
        };
        let mut restored = String::with_capacity(replacement.len());
        for (index, part) in replacement.split_inclusive('\n').enumerate() {
            if let Some(content) = part.strip_suffix('\n') {
                restored.push_str(content);
                let line = changed.start.line + index;
                restored.push_str(if line < changed.end.line {
                    ending(self.text.line(line))
                } else {
                    fallback
                });
            } else {
                restored.push_str(part);
            }
        }
        self.apply_replacement(changed, &restored)
    }
}

fn ending(line: RopeSlice<'_>) -> &'static str {
    let mut chars = line.chars_at(line.len_chars()).reversed();
    match chars.next() {
        Some('\n') if chars.next() == Some('\r') => "\r\n",
        Some('\n') => "\n",
        Some('\r') => "\r",
        _ => "",
    }
}

fn common_extent(
    original: impl Iterator<Item = char>,
    replacement: impl Iterator<Item = char>,
    reversed: bool,
) -> (usize, usize) {
    let mut original = original.peekable();
    let mut chars = 0;
    let mut bytes = 0;
    for incoming in replacement {
        let Some(current) = original.next() else {
            break;
        };
        if current != incoming && !(current == '\r' && incoming == '\n') {
            break;
        }
        if (reversed && current == '\n' && original.next_if_eq(&'\r').is_some())
            || (!reversed && current == '\r' && original.next_if_eq(&'\n').is_some())
        {
            chars += 1;
        }
        chars += 1;
        bytes += incoming.len_utf8();
    }
    (chars, bytes)
}
