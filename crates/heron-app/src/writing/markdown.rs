/// Removes top-level Heron markers outside code fences without normalizing line endings.
pub fn clean_markdown(source: &str) -> String {
    if source.is_empty() {
        return String::new();
    }
    let lines = source_lines(source);
    let literal = literal_line_flags(&lines);
    let mut output = String::with_capacity(source.len());
    for (index, line) in lines.iter().enumerate() {
        let drop_line = if index == 0 && line.terminated_by_lf && is_refs_marker(line.content) {
            true
        } else {
            !literal[index] && line.terminated_by_lf && is_block_marker(line.content)
        };
        if !drop_line {
            output.push_str(&source[line.start..line.end]);
        }
    }
    output
}

#[derive(Clone, Copy)]
pub(super) struct SourceLine<'a> {
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) content: &'a str,
    pub(super) terminated_by_lf: bool,
}

pub(super) fn source_lines(source: &str) -> Vec<SourceLine<'_>> {
    let bytes = source.as_bytes();
    let mut lines = Vec::new();
    let mut start = 0usize;
    let mut index = 0usize;
    while index < bytes.len() {
        match bytes[index] {
            b'\n' => {
                lines.push(SourceLine {
                    start,
                    end: index + 1,
                    content: &source[start..index],
                    terminated_by_lf: true,
                });
                start = index + 1;
                index += 1;
            }
            b'\r' => {
                let end = if index + 1 < bytes.len() && bytes[index + 1] == b'\n' {
                    index + 2
                } else {
                    index + 1
                };
                lines.push(SourceLine {
                    start,
                    end,
                    content: &source[start..index],
                    terminated_by_lf: end == index + 2,
                });
                start = end;
                index = end;
            }
            _ => index += 1,
        }
    }
    if start < bytes.len() {
        lines.push(SourceLine {
            start,
            end: bytes.len(),
            content: &source[start..],
            terminated_by_lf: false,
        });
    }
    lines
}

pub(super) fn literal_line_flags(lines: &[SourceLine<'_>]) -> Vec<bool> {
    let mut flags = vec![false; lines.len()];
    let mut fence: Option<(u8, usize)> = None;
    for (index, line) in lines.iter().enumerate() {
        if let Some((character, length)) = fence {
            flags[index] = true;
            if let Some((closing_character, closing_length, rest)) = fence_prefix(line.content) {
                if closing_character == character
                    && closing_length >= length
                    && rest.trim().is_empty()
                {
                    fence = None;
                }
            }
        } else if let Some((character, length, rest)) = fence_prefix(line.content) {
            if !(character == b'`' && rest.contains('`')) {
                flags[index] = true;
                fence = Some((character, length));
            }
        }
    }
    flags
}

pub(super) fn fence_prefix(line: &str) -> Option<(u8, usize, &str)> {
    let bytes = line.as_bytes();
    let spaces = bytes.iter().take_while(|byte| **byte == b' ').count();
    if spaces > 3 || spaces >= bytes.len() {
        return None;
    }
    let character = bytes[spaces];
    if character != b'`' && character != b'~' {
        return None;
    }
    let length = bytes[spaces..]
        .iter()
        .take_while(|byte| **byte == character)
        .count();
    if length < 3 {
        return None;
    }
    let rest = line.get(spaces + length..)?;
    Some((character, length, rest))
}

pub(super) fn is_refs_marker(line: &str) -> bool {
    let Some(hash) = line
        .strip_prefix("<!-- heron:refs ")
        .and_then(|rest| rest.strip_suffix(" -->"))
    else {
        return false;
    };
    hash.len() == 64 && hash.bytes().all(is_lower_hex)
}

pub(super) fn is_block_marker(line: &str) -> bool {
    let Some(id) = line
        .strip_prefix("<!-- heron:block ")
        .and_then(|rest| rest.strip_suffix(" -->"))
    else {
        return false;
    };
    let bytes = id.as_bytes();
    if bytes.len() != 36 {
        return false;
    }
    bytes.iter().enumerate().all(|(index, byte)| {
        if matches!(index, 8 | 13 | 18 | 23) {
            *byte == b'-'
        } else {
            is_lower_hex(*byte)
        }
    })
}

pub(super) fn is_lower_hex(byte: u8) -> bool {
    matches!(byte, b'0'..=b'9' | b'a'..=b'f')
}
