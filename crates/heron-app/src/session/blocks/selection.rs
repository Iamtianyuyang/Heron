use crate::files::decode_source_text;
use crate::{AppError, CodeAnchor};
use heron_store::sha256_hex;
use regex::Regex;
use std::sync::OnceLock;

pub(in crate::session) fn block_text(bytes: &[u8]) -> Result<String, AppError> {
    decode_source_text(bytes).map(normalize_breaks)
}

fn normalize_breaks(text: String) -> String {
    if text.contains('\r') {
        text.replace("\r\n", "\n").replace('\r', "\n")
    } else {
        text
    }
}

pub(crate) fn lines(text: &str, start: u32, end: u32) -> Option<&str> {
    let first = start.checked_sub(1)? as usize;
    let count = end.checked_sub(start)? as usize;
    let from = if first == 0 {
        0
    } else {
        text.match_indices('\n').nth(first - 1)?.0 + 1
    };
    let tail = &text[from..];
    let mut breaks = tail.match_indices('\n');
    for _ in 0..count {
        breaks.next()?;
    }
    Some(&tail[..breaks.next().map_or(tail.len(), |(offset, _)| offset)])
}

fn column_offset(line: &str, column: u32) -> Option<usize> {
    let mut remaining = column.checked_sub(1)? as usize;
    for (byte, character) in line.char_indices() {
        if remaining == 0 {
            return Some(byte);
        }
        remaining = remaining.checked_sub(character.len_utf16())?;
    }
    (remaining == 0).then_some(line.len())
}

pub(crate) fn selected<'a>(text: &'a str, anchor: &CodeAnchor) -> Option<&'a str> {
    let block = lines(text, anchor.start, anchor.end)?;
    match (anchor.start_column, anchor.end_column) {
        (None, None) => Some(block),
        (Some(start), Some(end)) => {
            let first = block.split('\n').next()?;
            let last = block.rsplit('\n').next()?;
            let left = column_offset(first, start)?;
            let right = if end == 1 {
                block.len()
            } else {
                block.len() - last.len() + column_offset(last, end)?
            };
            block.get(left..right)
        }
        _ => None,
    }
}

pub(super) fn matches(text: &str, code: &CodeAnchor) -> bool {
    let Some(actual) = selected(text, code) else {
        return false;
    };
    let snippet = code.snippet.replace("\r\n", "\n").replace('\r', "\n");
    !actual.trim().is_empty()
        && (actual == snippet || actual[..actual.floor_char_boundary(4000)] == snippet)
        && code.hash.strip_prefix("sha256:") == Some(sha256_hex(actual.trim().as_bytes()).as_str())
}

pub fn is_identifier_start(character: char) -> bool {
    if character.is_ascii() {
        return character.is_ascii_alphabetic() || matches!(character, '$' | '_');
    }
    static START: OnceLock<Regex> = OnceLock::new();
    START
        .get_or_init(|| Regex::new(r"\p{ID_Start}").expect("valid Unicode ID_Start"))
        .is_match(character.encode_utf8(&mut [0; 4]))
}

pub fn is_identifier_continue(character: char) -> bool {
    if character.is_ascii() {
        return character.is_ascii_alphanumeric() || matches!(character, '$' | '_');
    }
    static CONTINUE: OnceLock<Regex> = OnceLock::new();
    matches!(character, '\u{200c}' | '\u{200d}')
        || CONTINUE
            .get_or_init(|| Regex::new(r"\p{ID_Continue}").expect("valid Unicode ID_Continue"))
            .is_match(character.encode_utf8(&mut [0; 4]))
}

fn verify_line_breaks(text: &str, code: &CodeAnchor) -> Result<(), AppError> {
    let through_end = lines(text, 1, code.end).unwrap_or(text);
    if let Some(offset) = through_end.find(['\u{b}', '\u{c}', '\u{85}', '\u{2028}', '\u{2029}']) {
        if code.end_column.is_none_or(|column| column <= 1)
            || selected(&text[..offset], code).is_none()
        {
            return Err(AppError::Validation(
                "选区或前文包含特殊换行符，无法准确核对行号。请先统一为 LF 或 CRLF。".into(),
            ));
        }
    }
    Ok(())
}

pub(super) fn verify_parameter_range(text: &str, code: &CodeAnchor) -> Result<(), AppError> {
    verify_line_breaks(text, code)?;
    let line = lines(text, code.start, code.start).ok_or_else(super::stale)?;
    if !code.is_inline_anchor(line.encode_utf16().count()) {
        return Err(super::stale());
    }
    if code.symbol.as_deref() == Some(&code.snippet) {
        let start = code.start_column.ok_or_else(super::stale)?;
        if selected(text, code) != Some(code.snippet.as_str())
            || !whole_identifier(line, start, &code.snippet)
        {
            return Err(super::stale());
        }
    }
    Ok(())
}

pub(super) fn verify_quick_range(text: &str, code: &CodeAnchor) -> Result<(), AppError> {
    verify_line_breaks(text, code)?;
    if let Some(symbol) = &code.symbol {
        if !matches_parameter(text, code, symbol) {
            return Err(AppError::Validation("请重新选择完整的单行变量名。".into()));
        }
    }
    Ok(())
}

fn matches_parameter(text: &str, code: &CodeAnchor, symbol: &str) -> bool {
    let (Some(start), Some(end)) = (code.start_column, code.end_column) else {
        return false;
    };
    if code.start != code.end || end <= start || symbol != code.snippet.as_str() {
        return false;
    }
    let Some(line) = lines(text, code.start, code.end) else {
        return false;
    };
    whole_identifier(line, start, symbol)
}

fn whole_identifier(line: &str, start: u32, symbol: &str) -> bool {
    let Some(left) = column_offset(line, start) else {
        return false;
    };
    let Some(right) = line[left..].strip_prefix(symbol) else {
        return false;
    };
    let mut name = symbol.chars();
    name.next().is_some_and(is_identifier_start)
        && name.all(is_identifier_continue)
        && !line[..left]
            .chars()
            .next_back()
            .is_some_and(is_identifier_continue)
        && !right.chars().next().is_some_and(is_identifier_continue)
}
