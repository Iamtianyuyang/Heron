use super::{hash_bytes, EditorDocument, Position, TextRange};
use heron_app::CodeAnchor;
use ropey::RopeSlice;
use sha2::{Digest, Sha256};
use std::collections::HashMap;

mod identifier;
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParameterMark {
    pub number: usize,
    pub tone: u8,
    pub range: TextRange,
}

#[derive(Clone, Debug, Default)]
pub struct ParameterPairs {
    links: HashMap<usize, Option<ParameterMark>>,
}

impl ParameterPairs {
    pub fn resolve<'a>(
        editor: &EditorDocument,
        links: impl IntoIterator<Item = (usize, &'a CodeAnchor, u8)>,
    ) -> Self {
        let mut pairs = Self::default();
        let mut unique = HashMap::new();
        for (index, anchor, tone) in links {
            if anchor.start != anchor.end
                || (anchor.start_column.is_none() && anchor.end_column.is_none())
            {
                continue;
            }
            let Some((range, width)) = match_selection(editor, anchor) else {
                pairs.links.insert(index, None);
                continue;
            };
            if !anchor.is_inline_anchor(width) {
                continue;
            }
            let key = (
                anchor.path.as_str(),
                anchor.start,
                range.start.column,
                range.end.column,
                anchor.hash.as_str(),
            );
            let number = unique.len() + 1;
            let mark = unique.entry(key).or_insert(ParameterMark {
                number,
                tone,
                range,
            });
            pairs.links.insert(index, Some(*mark));
        }
        pairs
    }

    pub fn get(&self, link_index: usize) -> Option<ParameterMark> {
        self.links.get(&link_index).copied().flatten()
    }

    pub fn is_stale(&self, link_index: usize) -> bool {
        matches!(self.links.get(&link_index), Some(None))
    }
}

fn match_selection(editor: &EditorDocument, anchor: &CodeAnchor) -> Option<(TextRange, usize)> {
    if editor.dirty() {
        return None;
    }
    let line = anchor.start.checked_sub(1)? as usize;
    let text = editor.text.get_line(line)?;
    let mut width = text.len_utf16_cu();
    let chars = text.len_chars();
    if chars != 0 && text.char(chars - 1) == '\n' {
        width -= 1 + usize::from(chars > 1 && text.char(chars - 2) == '\r');
    }
    let columns = anchor.single_line_columns(width)?;
    let origin = editor.text.line_to_char(line);
    let offset = editor.text.char_to_utf16_cu(origin);
    let start = editor.utf16_to_char_boundary(offset + columns.start)?;
    let end = editor.utf16_to_char_boundary(offset + columns.end)?;
    if !matches_selection(editor.text.slice(start..end), anchor) {
        return None;
    }
    let range = TextRange {
        start: Position {
            line,
            column: start - origin,
        },
        end: Position {
            line,
            column: end - origin,
        },
    };
    if anchor.symbol.as_deref() == Some(&anchor.snippet) && !editor.is_identifier(range) {
        return None;
    }
    Some((range, width))
}

fn matches_selection(selected: RopeSlice<'_>, anchor: &CodeAnchor) -> bool {
    const PREVIEW_BYTES: usize = 4000;
    let snippet = anchor.snippet.as_str();
    if selected == snippet {
        return hash_bytes(snippet.trim().as_bytes()) == anchor.hash;
    }
    if selected.len_bytes() <= PREVIEW_BYTES
        || anchor.symbol.as_deref() == Some(snippet)
        || selected.slice(..selected.byte_to_char(PREVIEW_BYTES)) != snippet
    {
        return false;
    }
    let Some(start) = selected.chars().position(|ch| !ch.is_whitespace()) else {
        return false;
    };
    let trailing = selected
        .chars_at(selected.len_chars())
        .reversed()
        .take_while(|ch| ch.is_whitespace())
        .count();
    let mut hash = Sha256::new();
    let trimmed = selected.slice(start..selected.len_chars() - trailing);
    for chunk in trimmed.chunks() {
        hash.update(chunk.as_bytes());
    }
    format!("sha256:{:x}", hash.finalize()) == anchor.hash
}
