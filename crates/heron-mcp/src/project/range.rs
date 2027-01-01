use super::candidate::*;
use super::*;

pub(super) struct RangeResolution {
    pub(super) start: u32,
    pub(super) end: u32,
    pub(super) status: ResolveStatus,
    pub(super) start_column: Option<u32>,
    pub(super) end_column: Option<u32>,
}

#[derive(Clone, Debug)]
pub(super) struct VerifiedColumns {
    pub(super) start: u32,
    pub(super) end: u32,
    pub(super) selection: String,
}

pub(super) enum ColumnState {
    Absent,
    Invalid,
    Verified(VerifiedColumns),
}

pub(super) fn resolve_code_range(content: &str, code: &CodeAnchor) -> RangeResolution {
    let normalized = normalize_newlines(content);
    let line_strings = normalized.split('\n').collect::<Vec<_>>();
    let lines = line_strings
        .iter()
        .map(|line| line.encode_utf16().collect::<Vec<_>>())
        .collect::<Vec<_>>();
    let text = normalized.encode_utf16().collect::<Vec<_>>();
    let start = code.start.max(1).min(lines.len() as u32);
    let end = code.end.max(start).min(lines.len() as u32);
    let snippet = normalize_newlines(&code.snippet);
    let snippet_strings = snippet.split('\n').collect::<Vec<_>>();
    let snippet_lines = snippet_strings
        .iter()
        .map(|line| line.encode_utf16().collect::<Vec<_>>())
        .collect::<Vec<_>>();
    let snippet_units = snippet.encode_utf16().collect::<Vec<_>>();
    let columns = code.start_column.zip(code.end_column);
    let precise = columns.is_some_and(|(start_column, end_column)| {
        code.start == code.end
            && snippet_lines.len() == 1
            && end_column >= start_column
            && (end_column - start_column) as usize == snippet_units.len()
    });
    let symbol = precise && code.symbol.as_deref() == Some(snippet.as_str());
    if !snippet.trim().is_empty() && code.start == start && code.end == end {
        let exact = if let Some((start_column, end_column)) = columns {
            matches_selection_columns(
                &lines,
                start as usize,
                end as usize,
                start_column as usize,
                end_column as usize,
                &snippet_lines,
            )
        } else {
            lines[start as usize - 1..end as usize]
                .iter()
                .map(|line| String::from_utf16_lossy(line))
                .collect::<Vec<_>>()
                .join("\n")
                .trim()
                == snippet.trim()
        };
        if exact
            && (!symbol
                || whole_identifier_at(
                    &lines[start as usize - 1],
                    code.start_column.unwrap_or(1).saturating_sub(1) as usize,
                    &snippet,
                ))
        {
            return RangeResolution {
                start,
                end,
                status: ResolveStatus::Exact,
                start_column: None,
                end_column: None,
            };
        }
    }
    if !snippet.trim().is_empty() {
        if let Some(first) = unique_offset(&text, &snippet_units, symbol) {
            let line = text[..first]
                .iter()
                .filter(|unit| **unit == u16::from(b'\n'))
                .count() as u32
                + 1;
            let moved_end = line + snippet_lines.len() as u32 - 1;
            if columns.is_none()
                && line == code.start
                && (moved_end == code.end || moved_end + 1 == code.end)
            {
                return RangeResolution {
                    start: line,
                    end: moved_end,
                    status: ResolveStatus::Exact,
                    start_column: None,
                    end_column: None,
                };
            }
            if precise {
                let start_column = first_unit_column(&text, first) as u32;
                if Some(start_column) != code.start_column {
                    return RangeResolution {
                        start: line,
                        end: moved_end,
                        status: ResolveStatus::Moved,
                        start_column: Some(start_column),
                        end_column: Some(start_column + snippet_units.len() as u32),
                    };
                }
            }
            return RangeResolution {
                start: line,
                end: moved_end,
                status: ResolveStatus::Moved,
                start_column: None,
                end_column: None,
            };
        }
    }
    let python_path = code.path.to_ascii_lowercase();
    if (python_path.ends_with(".py") || python_path.ends_with(".pyi"))
        && !snippet.trim().is_empty()
        && find_subslice(&text, &snippet_units, 0).is_none()
        && (columns.is_none() || code.start_column == Some(1))
    {
        if let Some(moved) = python_layout_range(&normalized, &snippet, snippet_lines.len()) {
            return moved;
        }
    }
    RangeResolution {
        start,
        end,
        status: ResolveStatus::Stale,
        start_column: None,
        end_column: None,
    }
}

pub(super) fn first_unit_column(text: &[u16], offset: usize) -> usize {
    let last_newline = text[..offset]
        .iter()
        .rposition(|unit| *unit == u16::from(b'\n'));
    match last_newline {
        Some(index) => offset - index,
        None => offset + 1,
    }
}

pub(super) fn find_subslice(haystack: &[u16], needle: &[u16], from: usize) -> Option<usize> {
    if needle.is_empty() || from >= haystack.len() || needle.len() > haystack.len() - from {
        return None;
    }
    let first = needle[0];
    let mut index = from;
    let limit = haystack.len() - needle.len();
    while index <= limit {
        if haystack[index] == first && haystack[index..index + needle.len()] == *needle {
            return Some(index);
        }
        index += 1;
    }
    None
}

pub(super) fn unique_offset(text: &[u16], snippet: &[u16], symbol: bool) -> Option<usize> {
    let mut first = None;
    let mut cursor = 0usize;
    while let Some(found) = find_subslice(text, snippet, cursor) {
        if symbol && !whole_identifier_at(text, found, &String::from_utf16_lossy(snippet)) {
            cursor = found + 1;
            continue;
        }
        if first.is_some() {
            return None;
        }
        first = Some(found);
        cursor = found + 1;
    }
    first
}

pub(super) const PYTHON_MULTI_OPERATORS: &[&str] = &[
    "**=", "//=", "<<=", ">>=", "==", "!=", "<=", ">=", ":=", "->", "**", "//", "<<", ">>", "+=",
    "-=", "*=", "/=", "%=", "&=", "^=", "|=", "@=",
];

pub(super) fn python_layout_range(
    text: &str,
    snippet: &str,
    count: usize,
) -> Option<RangeResolution> {
    if text.encode_utf16().count() > 1_048_576 || snippet.encode_utf16().count() > 4000 {
        return None;
    }
    let contents = format!("\n{}\n", python_layout(text));
    let key = format!("\n{}\n", python_layout(snippet));
    let first = contents.find(&key)?;
    if contents[first + 1..].contains(&key) {
        return None;
    }
    let start = contents[..first]
        .bytes()
        .filter(|byte| *byte == b'\n')
        .count() as u32
        + 1;
    Some(RangeResolution {
        start,
        end: start + count as u32 - 1,
        status: ResolveStatus::Moved,
        start_column: None,
        end_column: None,
    })
}

pub(super) fn python_layout(source: &str) -> String {
    let mut multiline: Option<&str> = None;
    let mut output = Vec::new();
    for line in source.split('\n') {
        if let Some(marker) = multiline {
            if line.contains(marker) {
                multiline = None;
            }
            output.push(serde_json::to_string(&[line]).expect("string serialization cannot fail"));
            continue;
        }
        let indent_len = line
            .bytes()
            .take_while(|byte| *byte == b' ' || *byte == b'\t')
            .count();
        let mut tokens = vec![&line[..indent_len]];
        let mut cursor = indent_len;
        let mut raw_line = false;
        while cursor < line.len() {
            let rest = &line[cursor..];
            let first = rest
                .chars()
                .next()
                .expect("cursor is on a character boundary");
            if first == ' ' || first == '\t' {
                cursor += first.len_utf8();
                while cursor < line.len() && matches!(line.as_bytes()[cursor], b' ' | b'\t') {
                    cursor += 1;
                }
                continue;
            }
            if first == '#' {
                break;
            }
            if rest.starts_with("\"\"\"") || rest.starts_with("'''") {
                let marker = &rest[..3];
                if !rest[3..].contains(marker) {
                    multiline = Some(marker);
                }
                raw_line = true;
                break;
            }
            if first == '"' || first == '\'' {
                if let Some(length) = quoted_token_len(rest, first) {
                    tokens.push(&rest[..length]);
                    cursor += length;
                    continue;
                }
                raw_line = true;
                break;
            }
            if first == '$' || first == '_' || first.is_alphabetic() {
                let mut length = first.len_utf8();
                for character in rest[length..].chars() {
                    if is_identifier_continue(character) {
                        length += character.len_utf8();
                    } else {
                        break;
                    }
                }
                tokens.push(&rest[..length]);
                cursor += length;
                continue;
            }
            if first.is_ascii_digit() {
                let bytes = rest.as_bytes();
                let mut length = 1;
                while length < bytes.len() && bytes[length].is_ascii_digit() {
                    length += 1;
                }
                if length + 1 < bytes.len()
                    && bytes[length] == b'.'
                    && bytes[length + 1].is_ascii_digit()
                {
                    length += 2;
                    while length < bytes.len() && bytes[length].is_ascii_digit() {
                        length += 1;
                    }
                }
                tokens.push(&rest[..length]);
                cursor += length;
                continue;
            }
            if let Some(operator) = PYTHON_MULTI_OPERATORS
                .iter()
                .find(|operator| rest.starts_with(**operator))
            {
                tokens.push(&rest[..operator.len()]);
                cursor += operator.len();
                continue;
            }
            if !first.is_whitespace() {
                tokens.push(&rest[..first.len_utf8()]);
            }
            cursor += first.len_utf8();
        }
        if raw_line {
            output.push(serde_json::to_string(&[line]).expect("string serialization cannot fail"));
        } else {
            output.push(serde_json::to_string(&tokens).expect("string serialization cannot fail"));
        }
    }
    output.join("\n")
}

pub(super) fn quoted_token_len(text: &str, quote: char) -> Option<usize> {
    let mut characters = text[quote.len_utf8()..].char_indices();
    while let Some((offset, character)) = characters.next() {
        if character == '\\' {
            characters.next()?;
        } else if character == quote {
            return Some(quote.len_utf8() + offset + character.len_utf8());
        }
    }
    None
}

pub(super) fn whole_identifier_at(text: &[u16], offset: usize, name: &str) -> bool {
    let mut name_chars = name.chars();
    let Some(first) = name_chars.next() else {
        return false;
    };
    if !is_identifier_start(first) || !name_chars.all(is_identifier_continue) {
        return false;
    }
    let before = String::from_utf16_lossy(&text[..offset.min(text.len())]);
    if before
        .chars()
        .next_back()
        .is_some_and(is_identifier_continue)
    {
        return false;
    }
    let end = offset
        .saturating_add(name.encode_utf16().count())
        .min(text.len());
    let after = String::from_utf16_lossy(&text[end..]);
    !after.chars().next().is_some_and(is_identifier_continue)
}

pub(crate) fn is_identifier_start(character: char) -> bool {
    matches!(character, '$' | '_') || character.is_alphabetic()
}

pub(crate) fn is_identifier_continue(character: char) -> bool {
    matches!(character, '$' | '_' | '\u{200c}' | '\u{200d}') || character.is_alphanumeric()
}

pub(super) fn matches_selection_columns(
    lines: &[Vec<u16>],
    start: usize,
    end: usize,
    start_column: usize,
    end_column: usize,
    snippet_lines: &[Vec<u16>],
) -> bool {
    if start == 0 || end > lines.len() || start_column == 0 || end_column == 0 || start > end {
        return false;
    }
    if snippet_lines.is_empty() || snippet_lines.len() > end - start + 1 {
        return false;
    }
    let Some(first) = lines[start - 1].get(start_column - 1..) else {
        return false;
    };
    if snippet_lines.len() == 1 {
        if end != start || end_column < start_column {
            return false;
        }
        let selected = if end_column == 1 {
            first
        } else {
            let length = end_column - start_column;
            if length > first.len() {
                return false;
            }
            &first[..length]
        };
        return selected == snippet_lines[0].as_slice();
    }
    if first != snippet_lines[0].as_slice() {
        return false;
    }
    for index in 1..snippet_lines.len() - 1 {
        if lines[start - 1 + index] != snippet_lines[index] {
            return false;
        }
    }
    let stored_last = String::from_utf16_lossy(snippet_lines.last().unwrap());
    let last = &lines[end - 1];
    if end_column > 1 {
        let Some(prefix) = last.get(..end_column - 1) else {
            return false;
        };
        prefix == snippet_lines.last().unwrap().as_slice()
    } else {
        String::from_utf16_lossy(last).trim() == stored_last.trim()
    }
}

pub(super) fn verify_columns(
    content: &str,
    code: &CodeAnchor,
    resolution: &RangeResolution,
) -> ColumnState {
    let (Some(code_start), Some(code_end)) = (code.start_column, code.end_column) else {
        return ColumnState::Absent;
    };
    if resolution.status == ResolveStatus::Stale {
        return ColumnState::Invalid;
    }
    let snippet = normalize_newlines(&code.snippet);
    if snippet.trim().is_empty() {
        return ColumnState::Invalid;
    }
    let normalized = normalize_newlines(content);
    let lines = normalized.split('\n').collect::<Vec<_>>();
    if resolution.start == 0 || resolution.end as usize > lines.len() {
        return ColumnState::Invalid;
    }
    let excerpt = lines[resolution.start as usize - 1..resolution.end as usize].join("\n");
    let excerpt_units = excerpt.encode_utf16().collect::<Vec<_>>();
    let snippet_units = snippet.encode_utf16().collect::<Vec<_>>();
    let last_start = excerpt_units
        .iter()
        .rposition(|unit| *unit == u16::from(b'\n'))
        .map(|index| index + 1)
        .unwrap_or(0);
    let first_end = excerpt_units
        .iter()
        .position(|unit| *unit == u16::from(b'\n'))
        .unwrap_or(excerpt_units.len());
    let mut start_column = resolution.start_column.unwrap_or(code_start);
    let mut end_column = resolution.end_column.unwrap_or(code_end);
    if end_column == 1 {
        end_column = (excerpt_units.len() - last_start + 1) as u32;
    }
    if resolution.status == ResolveStatus::Moved && resolution.start_column.is_none() {
        if let Some(at) = unique_offset(&excerpt_units, &snippet_units, false) {
            start_column = at as u32 + 1;
            end_column = (at + snippet_units.len() - last_start + 1) as u32;
        }
    }
    if start_column < 1
        || start_column as usize > first_end + 1
        || end_column < 1
        || end_column as usize > excerpt_units.len() - last_start + 1
    {
        return ColumnState::Invalid;
    }
    let start = start_column as usize - 1;
    let end = last_start + end_column as usize - 1;
    if end < start || end > excerpt_units.len() || excerpt_units[start..end] != snippet_units {
        return ColumnState::Invalid;
    }
    if excerpt == snippet && code.symbol.as_deref() != Some(snippet.as_str()) {
        return ColumnState::Absent;
    }
    ColumnState::Verified(VerifiedColumns {
        start: start_column,
        end: end_column,
        selection: snippet,
    })
}

pub fn keeps_outside_selection(before: &str, after: &str, columns: &Value) -> bool {
    let Some(start_column) = columns.get("startColumn").and_then(Value::as_u64) else {
        return true;
    };
    let Some(end_column) = columns.get("endColumn").and_then(Value::as_u64) else {
        return true;
    };
    if start_column == 0 || end_column == 0 {
        return false;
    }
    let before_units = before.encode_utf16().collect::<Vec<_>>();
    let after_units = after.encode_utf16().collect::<Vec<_>>();
    let left_end = (start_column as usize - 1).min(before_units.len());
    let last_newline = before_units
        .iter()
        .rposition(|unit| *unit == u16::from(b'\n'));
    let right_start = match last_newline {
        Some(index) => index.saturating_add(end_column as usize),
        None => (end_column as usize).saturating_sub(1),
    };
    if right_start < left_end || right_start > before_units.len() {
        return false;
    }
    let left = &before_units[..left_end];
    let right = &before_units[right_start..];
    if after_units.len() < left.len() + right.len() {
        return false;
    }
    after_units.starts_with(left)
        && after_units.ends_with(right)
        && (before.contains('\n') || !after.contains(['\r', '\n']))
}
