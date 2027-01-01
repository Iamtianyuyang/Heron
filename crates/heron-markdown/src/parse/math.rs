use super::*;

pub(super) fn split_math_text(
    events: &mut Vec<SourceEvent>,
    text: &str,
    range: &Range<usize>,
    overlaps: &[&MathSpan],
    source: &str,
    sentinel: u8,
) -> Result<(), MarkdownError> {
    let marker_char = char::from(sentinel);
    let mut cursor = 0usize;
    let mut source_cursor = range.start;
    for span in overlaps {
        let remaining = &text[cursor..];
        let marker = remaining.find(marker_char).unwrap_or(0);
        let prefix = &remaining[..marker];
        if !prefix.is_empty() {
            push_event(
                events,
                MarkdownEvent::Text(prefix.to_string()),
                source_cursor..span.range.start,
            )?;
        }
        let consumed = span.range.len();
        cursor = cursor.saturating_add(marker).saturating_add(consumed);
        if cursor > text.len() {
            let raw = source
                .get(span.range.clone())
                .unwrap_or(&span.content)
                .to_string();
            push_event(
                events,
                MarkdownEvent::Math {
                    display: span.display,
                    text: raw,
                },
                span.range.clone(),
            )?;
        } else {
            push_event(
                events,
                MarkdownEvent::Math {
                    display: span.display,
                    text: span.content.clone(),
                },
                span.range.clone(),
            )?;
        }
        source_cursor = span.range.end;
    }
    if cursor < text.len() {
        push_event(
            events,
            MarkdownEvent::Text(text[cursor..].to_string()),
            source_cursor..range.end,
        )?;
    }
    Ok(())
}

pub(super) fn build_math_shadow(source: &str, spans: &[MathSpan], sentinel: u8) -> String {
    let mut bytes = source.as_bytes().to_vec();
    for span in spans {
        let len = span.range.len();
        if len == 0 {
            continue;
        }
        bytes[span.range.start] = sentinel;
        for byte in &mut bytes[span.range.start + 1..span.range.end] {
            *byte = b'q';
        }
        bytes[span.range.end - 1] = sentinel;
    }
    String::from_utf8(bytes).expect("math shadow remains valid UTF-8")
}

pub(super) fn scan_math_spans(source: &str, structure: &DocumentStructure) -> Vec<MathSpan> {
    let lines = collect_lines(source);
    let mut protected = structure.code_ranges.clone();
    let mut spans = Vec::new();
    let mut code_index = 0usize;
    let mut index = 0usize;
    while index < lines.len() {
        let line = &lines[index];
        while code_index < structure.code_ranges.len()
            && structure.code_ranges[code_index].end <= line.start
        {
            code_index += 1;
        }
        if let Some(range) = structure.code_ranges.get(code_index) {
            if range.start <= line.start && line.start < range.end {
                index += 1;
                continue;
            }
        }
        let text = &source[line.start..line.content_end];
        let leading = text
            .bytes()
            .take_while(|byte| *byte == b' ' || *byte == b'\t')
            .count();
        let trimmed = &text[leading..];
        if leading <= 3 && trimmed.starts_with("$$") {
            let trimmed_end = trimmed.trim_end();
            if trimmed_end.len() > 4 && trimmed_end.ends_with("$$") {
                let content_start = line.start + leading + 2;
                let content_end = line.start + leading + trimmed_end.len() - 2;
                let range_end = line.start + leading + trimmed_end.len();
                if content_start <= content_end {
                    spans.push(MathSpan {
                        range: line.start..range_end,
                        content: source[content_start..content_end].to_string(),
                        display: true,
                    });
                    protected.push(line.start..line.next_start.min(source.len()));
                    index += 1;
                    continue;
                }
            } else if let Some(closing) = (index + 1..lines.len())
                .find(|next| source[lines[*next].start..lines[*next].content_end].trim() == "$$")
            {
                let content_start = line.start + leading + 2;
                let content_end = lines[closing].start;
                let range_end = lines[closing].content_end;
                if content_start <= content_end {
                    spans.push(MathSpan {
                        range: line.start..range_end,
                        content: source[content_start..content_end].trim().to_string(),
                        display: true,
                    });
                    protected.push(line.start..lines[closing].next_start.min(source.len()));
                    index = closing + 1;
                    continue;
                }
            }
        }
        index += 1;
    }
    sort_and_merge(&mut protected);
    scan_inline_math(source, &structure.inline_containers, &protected, &mut spans);
    spans.sort_by_key(|span| span.range.start);
    spans
}

pub(super) fn scan_inline_math(
    source: &str,
    containers: &[Range<usize>],
    protected: &[Range<usize>],
    spans: &mut Vec<MathSpan>,
) {
    let bytes = source.as_bytes();
    let mut protected_index = 0usize;
    for container in containers {
        let mut index = container.start;
        while index < container.end {
            while protected_index < protected.len() && protected[protected_index].end <= index {
                protected_index += 1;
            }
            if let Some(range) = protected.get(protected_index) {
                if range.start <= index && index < range.end {
                    index = range.end.min(container.end);
                    continue;
                }
            }
            match bytes[index] {
                b'\\' => {
                    index += 1;
                    if index < container.end {
                        index += 1;
                    }
                }
                b'`' => {
                    let run = bytes[index..container.end]
                        .iter()
                        .take_while(|byte| **byte == b'`')
                        .count();
                    let mut cursor = index + run;
                    let mut closing = None;
                    while cursor < container.end {
                        if bytes[cursor] == b'`' {
                            let closing_run = bytes[cursor..container.end]
                                .iter()
                                .take_while(|byte| **byte == b'`')
                                .count();
                            if closing_run == run {
                                closing = Some(cursor + closing_run);
                                break;
                            }
                            cursor += closing_run;
                        } else {
                            cursor += 1;
                        }
                    }
                    index = closing.unwrap_or(index + run);
                }
                b'$' => {
                    if bytes.get(index + 1) == Some(&b'$') {
                        index += 2;
                        continue;
                    }
                    let mut end = index + 1;
                    let mut found = None;
                    let mut lookahead_protected = protected_index;
                    while end < container.end {
                        while lookahead_protected < protected.len()
                            && protected[lookahead_protected].end <= end
                        {
                            lookahead_protected += 1;
                        }
                        if let Some(range) = protected.get(lookahead_protected) {
                            if range.start <= end && end < range.end {
                                end = range.end.min(container.end);
                                continue;
                            }
                        }
                        if bytes[end] == b'$' && bytes.get(end.wrapping_sub(1)) != Some(&b'\\') {
                            found = Some(end);
                            break;
                        }
                        if bytes[end] == b'\n' && is_blank_line_after(bytes, end + 1) {
                            break;
                        }
                        end += 1;
                    }
                    if let Some(end) = found {
                        if end > index + 1 {
                            spans.push(MathSpan {
                                range: index..end + 1,
                                content: source[index + 1..end].to_string(),
                                display: false,
                            });
                            index = end + 1;
                        } else {
                            index += 1;
                        }
                    } else {
                        index += 1;
                    }
                }
                _ => {
                    index += 1;
                }
            }
        }
    }
}
