//! `algorithms` 的这一部分：从 `algorithms.rs` 原样切出，只是换了位置。

use super::*;
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ParsedPythonInterface {
    pub(crate) name: String,
    pub(crate) line: u32,
    pub(crate) end_line: u32,
    pub(crate) signature: String,
    pub(crate) parameters: Vec<InterfaceParameter>,
    pub(crate) returns: Option<String>,
    pub(crate) doc: String,
    pub(crate) summary: String,
    pub(crate) theory: Vec<String>,
    pub(crate) validation: Vec<String>,
    pub(crate) reference_surplus: usize,
    pub(crate) is_public: bool,
    pub(crate) is_method: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ParsedPythonModule {
    pub(crate) doc: String,
    pub(crate) summary: String,
    pub(crate) interfaces: Vec<ParsedPythonInterface>,
}

pub(crate) struct CappedInterfaces {
    pub(crate) interfaces: Vec<ParsedPythonInterface>,
    pub(crate) surplus: usize,
}

#[derive(Clone, Debug)]
pub(crate) struct StringSpan {
    pub(crate) start: usize,
    pub(crate) content_start: usize,
    pub(crate) content_end: usize,
}

pub(crate) struct MaskedSource {
    pub(crate) masked: String,
    pub(crate) spans: Vec<StringSpan>,
    pub(crate) line_starts: Vec<usize>,
}

pub(crate) fn blank_non_newlines(text: &str) -> String {
    let bytes = text
        .as_bytes()
        .iter()
        .map(|byte| if *byte == b'\n' { b'\n' } else { b' ' })
        .collect::<Vec<_>>();
    String::from_utf8(bytes).expect("blanked source remains valid UTF-8")
}

pub(crate) fn line_starts_of(source: &str) -> Vec<usize> {
    let mut starts = vec![0usize];
    for (index, byte) in source.bytes().enumerate() {
        if byte == b'\n' {
            starts.push(index + 1);
        }
    }
    starts
}

pub(crate) fn offset_to_line(starts: &[usize], offset: usize) -> u32 {
    starts.partition_point(|start| *start <= offset) as u32
}

pub(crate) fn string_prefix_start(source: &[u8], quote_index: usize) -> usize {
    let mut start = quote_index;
    let mut count = 0usize;
    while start > 0 && count < 2 {
        let character = source[start - 1];
        if !matches!(
            character,
            b'r' | b'R' | b'b' | b'B' | b'f' | b'F' | b'u' | b'U'
        ) {
            break;
        }
        start -= 1;
        count += 1;
    }
    if start > 0 && (source[start - 1].is_ascii_alphanumeric() || source[start - 1] == b'_') {
        return quote_index;
    }
    start
}

pub(crate) struct ParsedString {
    pub(crate) end: usize,
    pub(crate) content_start: usize,
    pub(crate) content_end: usize,
}

pub(crate) fn read_string(source: &[u8], quote_index: usize) -> ParsedString {
    let quote = source[quote_index];
    let triple = source
        .get(quote_index..quote_index + 3)
        .is_some_and(|slice| slice == [quote, quote, quote]);
    let delimiter_len = if triple { 3 } else { 1 };
    let content_start = quote_index + delimiter_len;
    let mut index = content_start;
    while index < source.len() {
        let character = source[index];
        if character == b'\\' {
            index = (index + 2).min(source.len());
            continue;
        }
        if triple {
            if source
                .get(index..index + 3)
                .is_some_and(|slice| slice == [quote, quote, quote])
            {
                return ParsedString {
                    end: index + 3,
                    content_start,
                    content_end: index,
                };
            }
            index += 1;
            continue;
        }
        if character == quote {
            return ParsedString {
                end: index + 1,
                content_start,
                content_end: index,
            };
        }
        if character == b'\n' {
            return ParsedString {
                end: index,
                content_start,
                content_end: index,
            };
        }
        index += 1;
    }
    ParsedString {
        end: source.len(),
        content_start,
        content_end: source.len(),
    }
}

pub(crate) fn mask_source(source: &str) -> MaskedSource {
    let bytes = source.as_bytes();
    let mut spans = Vec::new();
    let mut parts = String::with_capacity(source.len());
    let mut index = 0usize;
    let mut code_start = 0usize;
    while index < bytes.len() {
        let character = bytes[index];
        if character == b'#' {
            parts.push_str(&source[code_start..index]);
            let end = bytes[index..]
                .iter()
                .position(|byte| *byte == b'\n')
                .map(|offset| index + offset)
                .unwrap_or(bytes.len());
            parts.push_str(&blank_non_newlines(&source[index..end]));
            index = end;
            code_start = end;
            continue;
        }
        if character == b'\'' || character == b'"' {
            let start = string_prefix_start(bytes, index);
            let parsed = read_string(bytes, index);
            parts.push_str(&source[code_start..start]);
            parts.push_str(&blank_non_newlines(&source[start..parsed.end]));
            spans.push(StringSpan {
                start,
                content_start: parsed.content_start,
                content_end: parsed.content_end,
            });
            index = parsed.end;
            code_start = parsed.end;
            continue;
        }
        index += 1;
    }
    parts.push_str(&source[code_start..]);
    MaskedSource {
        masked: parts,
        spans,
        line_starts: line_starts_of(source),
    }
}

pub(crate) fn line_bounds(starts: &[usize], length: usize, line: usize) -> (usize, usize) {
    let start = starts
        .get(line.saturating_sub(1))
        .copied()
        .unwrap_or(length);
    let end = starts.get(line).copied().unwrap_or(length);
    (start.min(length), end.min(length))
}

pub(crate) fn indent_width(line: &str) -> usize {
    let mut width = 0usize;
    for byte in line.bytes() {
        match byte {
            b' ' => width += 1,
            b'\t' => width += 4,
            _ => break,
        }
    }
    width
}

pub(crate) fn first_body_line(
    masked: &str,
    starts: &[usize],
    from_line: usize,
) -> Option<(usize, usize)> {
    for line in from_line..=starts.len() {
        let (start, end) = line_bounds(starts, masked.len(), line);
        if start >= masked.len() {
            break;
        }
        let text = &masked[start..end];
        if !text.trim().is_empty() {
            return Some((line, indent_width(text)));
        }
    }
    None
}

pub(crate) fn matching_paren(masked: &str, open: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (offset, character) in masked[open..].char_indices() {
        match character {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(open + offset);
                }
            }
            _ => {}
        }
    }
    None
}

pub(crate) fn skip_whitespace(text: &str, from: usize) -> usize {
    let base = from.min(text.len());
    for (offset, character) in text[base..].char_indices() {
        if !character.is_whitespace() {
            return base + offset;
        }
    }
    text.len()
}

pub(crate) fn top_level_colon(text: &str, from: usize) -> Option<usize> {
    let mut depth = 0isize;
    for (offset, character) in text[from.min(text.len())..].char_indices() {
        match character {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            ':' if depth == 0 => return Some(from.min(text.len()) + offset),
            _ => {}
        }
    }
    None
}

pub(crate) fn top_level_separator_index(text: &str, separator: char) -> Option<usize> {
    let characters = text.char_indices().collect::<Vec<_>>();
    let mut depth = 0isize;
    let mut index = 0usize;
    let mut quote: Option<char> = None;
    let mut triple = false;
    let mut escaped = false;
    while index < characters.len() {
        let (byte_index, character) = characters[index];
        if escaped {
            escaped = false;
            index += 1;
            continue;
        }
        if let Some(active_quote) = quote {
            if character == '\\' {
                escaped = true;
                index += 1;
                continue;
            }
            if triple {
                if characters.get(index..index + 3).is_some_and(|slice| {
                    slice
                        .iter()
                        .all(|(_, candidate)| *candidate == active_quote)
                }) {
                    index += 3;
                    quote = None;
                    triple = false;
                    continue;
                }
            } else if character == active_quote {
                quote = None;
            }
            index += 1;
            continue;
        }
        if character == '\'' || character == '"' {
            quote = Some(character);
            triple = characters
                .get(index..index + 3)
                .is_some_and(|slice| slice.iter().all(|(_, candidate)| *candidate == character));
            index += if triple { 3 } else { 1 };
            continue;
        }
        match character {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            value if value == separator && depth == 0 => return Some(byte_index),
            _ => {}
        }
        index += 1;
    }
    None
}

pub(crate) fn split_top_level(text: &str, separator: char) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut rest = text;
    while let Some(index) = top_level_separator_index(rest, separator) {
        parts.push(&rest[..index]);
        rest = &rest[index + separator.len_utf8()..];
    }
    parts.push(rest);
    parts
}

pub(crate) fn split_first_top_level(text: &str, separator: char) -> (&str, Option<&str>) {
    match top_level_separator_index(text, separator) {
        Some(index) => (&text[..index], Some(&text[index + separator.len_utf8()..])),
        None => (text, None),
    }
}

pub(crate) fn compact_whitespace(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(crate) fn parse_parameters(raw: &str) -> Vec<InterfaceParameter> {
    let mut parameters = Vec::new();
    let mut keyword_only = false;
    for part in split_top_level(raw, ',') {
        let mut text = part.trim();
        if text.is_empty() || text == "/" {
            continue;
        }
        if text == "*" {
            keyword_only = true;
            continue;
        }
        let mut kind = if keyword_only {
            ParameterKind::KeywordOnly
        } else {
            ParameterKind::Positional
        };
        if let Some(rest) = text.strip_prefix("**") {
            kind = ParameterKind::KeywordVariadic;
            text = rest.trim();
        } else if let Some(rest) = text.strip_prefix('*') {
            kind = ParameterKind::Variadic;
            text = rest.trim();
            keyword_only = true;
        }
        let (before_default, default_after) = split_first_top_level(text, '=');
        let (name_part, annotation_after) = split_first_top_level(before_default, ':');
        let name = name_part.trim();
        if name.is_empty() {
            continue;
        }
        let annotation = annotation_after.map(str::trim).unwrap_or("");
        let default_value = default_after.map(|value| value.trim().to_string());
        parameters.push(InterfaceParameter {
            name: name.to_string(),
            annotation: (!annotation.is_empty()).then(|| annotation.to_string()),
            required: default_value.is_none()
                && !matches!(
                    kind,
                    ParameterKind::Variadic | ParameterKind::KeywordVariadic
                ),
            default_value,
            kind,
        });
    }
    parameters
}

pub(crate) fn clean_docstring(value: &str) -> String {
    let normalized = value.replace("\r\n", "\n").replace('\r', "\n");
    let mut lines = normalized
        .split('\n')
        .map(str::to_string)
        .collect::<Vec<_>>();
    while lines.first().is_some_and(|line| line.trim().is_empty()) {
        lines.remove(0);
    }
    if lines.is_empty() {
        return String::new();
    }
    lines[0] = lines[0].trim_end().to_string();
    let rest = lines
        .iter()
        .skip(1)
        .filter(|line| !line.trim().is_empty())
        .map(|line| line.replace('\t', "    "))
        .collect::<Vec<_>>();
    let indent = rest
        .iter()
        .map(|line| line.bytes().take_while(|byte| *byte == b' ').count())
        .min()
        .unwrap_or(0);
    let cleaned = lines
        .iter()
        .enumerate()
        .map(|(index, line)| {
            if index == 0 {
                return line.clone();
            }
            let expanded = line.replace('\t', "    ");
            let mut remove = 0usize;
            while remove < indent && expanded.as_bytes().get(remove) == Some(&b' ') {
                remove += 1;
            }
            expanded[remove..].to_string()
        })
        .collect::<Vec<_>>();
    cleaned.join("\n").trim().to_string()
}

pub(crate) fn doc_summary(doc: &str) -> String {
    let mut paragraph = String::new();
    for (index, line) in doc.split('\n').enumerate() {
        if index > 0 && line.trim().is_empty() {
            break;
        }
        if index > 0 {
            paragraph.push('\n');
        }
        paragraph.push_str(line);
    }
    compact_whitespace(&paragraph)
}

pub(crate) struct ParsedReferences {
    pub(crate) theory: Vec<String>,
    pub(crate) validation: Vec<String>,
    pub(crate) surplus: usize,
}

pub(crate) fn parse_references(doc: &str) -> ParsedReferences {
    let mut theory = Vec::new();
    let mut validation = Vec::new();
    for line in doc.split('\n') {
        let text = line.trim();
        if let Some(rest) = text.strip_prefix("Theory:") {
            theory.extend(split_references(rest));
        } else if let Some(rest) = text.strip_prefix("Validation:") {
            validation.extend(split_references(rest));
        }
    }
    let total = theory.len() + validation.len();
    if total <= MAX_REFERENCES_PER_SYMBOL {
        return ParsedReferences {
            theory,
            validation,
            surplus: 0,
        };
    }
    let kept_theory = theory
        .into_iter()
        .take(MAX_REFERENCES_PER_SYMBOL)
        .collect::<Vec<_>>();
    let remaining = MAX_REFERENCES_PER_SYMBOL.saturating_sub(kept_theory.len());
    let kept_validation = validation.into_iter().take(remaining).collect::<Vec<_>>();
    ParsedReferences {
        theory: kept_theory,
        validation: kept_validation,
        surplus: total - MAX_REFERENCES_PER_SYMBOL,
    }
}

pub(crate) fn split_references(value: &str) -> Vec<String> {
    value
        .split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(str::to_string)
        .collect()
}

pub(crate) fn first_docstring_span<'a>(
    spans: &'a [StringSpan],
    masked: &str,
    from: usize,
) -> Option<&'a StringSpan> {
    for span in spans {
        if span.start < from {
            continue;
        }
        let between = masked.get(from..span.start).unwrap_or("");
        if between.trim().is_empty() {
            return Some(span);
        }
        return None;
    }
    None
}

pub(crate) struct PythonParser<'a> {
    pub(crate) source: &'a str,
    pub(crate) masked: &'a str,
    pub(crate) spans: &'a [StringSpan],
    pub(crate) line_starts: &'a [usize],
}

impl<'a> PythonParser<'a> {
    fn parse_definition(
        &self,
        line: usize,
        name: &str,
        prefix: &str,
        is_method: bool,
    ) -> Option<ParsedPythonInterface> {
        let (line_start, _) = line_bounds(self.line_starts, self.masked.len(), line);
        let open = self.masked[line_start..]
            .find('(')
            .map(|offset| line_start + offset)?;
        let close = matching_paren(self.masked, open)?;
        let params_raw = &self.source[open + 1..close];
        let mut cursor = skip_whitespace(self.masked, close + 1);
        let mut returns: Option<String> = None;
        if self.masked[cursor..].starts_with("->") {
            let arrow = cursor + 2;
            if let Some(colon) = top_level_colon(self.masked, arrow) {
                let value = compact_whitespace(&self.source[arrow..colon]);
                returns = (!value.is_empty()).then_some(value);
                cursor = colon;
            }
        }
        let colon = if self.masked.as_bytes().get(cursor) == Some(&b':') {
            Some(cursor)
        } else {
            top_level_colon(self.masked, cursor)
        };
        let doc_span =
            colon.and_then(|value| first_docstring_span(self.spans, self.masked, value + 1));
        let doc = doc_span
            .map(|span| clean_docstring(&self.source[span.content_start..span.content_end]))
            .unwrap_or_default();
        let references = parse_references(&doc);
        let (line_start_bound, line_end_bound) =
            line_bounds(self.line_starts, self.masked.len(), line);
        let def_indent = indent_width(&self.masked[line_start_bound..line_end_bound]);
        let body_line = colon
            .map(|value| offset_to_line(self.line_starts, value) as usize)
            .unwrap_or(line);
        let mut end_line = offset_to_line(self.line_starts, colon.unwrap_or(0));
        for next in (body_line + 1)..=self.line_starts.len() {
            let (start, end) = line_bounds(self.line_starts, self.masked.len(), next);
            if start >= self.masked.len() {
                end_line = offset_to_line(self.line_starts, self.masked.len().saturating_sub(1));
                break;
            }
            let text = &self.masked[start..end];
            if text.trim().is_empty() {
                end_line = next as u32;
                continue;
            }
            if indent_width(text) <= def_indent {
                end_line = (next - 1) as u32;
                break;
            }
            end_line = next as u32;
        }
        let all_parameters = parse_parameters(params_raw);
        let receiver_removed = is_method
            && all_parameters
                .first()
                .is_some_and(|parameter| parameter.name == "self" || parameter.name == "cls");
        let parameters = if receiver_removed {
            all_parameters[1..].to_vec()
        } else {
            all_parameters
        };
        let signature_params = if receiver_removed {
            split_top_level(params_raw, ',')
                .into_iter()
                .skip(1)
                .collect::<Vec<_>>()
                .join(",")
        } else {
            params_raw.to_string()
        };
        let compact_params = compact_whitespace(&signature_params);
        let signature = match returns.as_ref() {
            Some(value) => format!("({compact_params}) -> {value}"),
            None => format!("({compact_params})"),
        };
        Some(ParsedPythonInterface {
            name: format!("{prefix}{name}"),
            line: line as u32,
            end_line,
            signature,
            parameters,
            returns,
            summary: doc_summary(&doc),
            doc,
            theory: references.theory,
            validation: references.validation,
            reference_surplus: references.surplus,
            is_public: !name.starts_with('_'),
            is_method,
        })
    }
}

pub(crate) fn parse_ascii_def(line: &str) -> Option<&str> {
    let rest = line.trim_start();
    let after_async = if let Some(rest) = rest.strip_prefix("async") {
        if !rest.chars().next().is_some_and(char::is_whitespace) {
            return None;
        }
        rest.trim_start()
    } else {
        rest
    };
    let after_def = after_async.strip_prefix("def")?;
    if !after_def.chars().next().is_some_and(char::is_whitespace) {
        return None;
    }
    let after_def = after_def.trim_start();
    let bytes = after_def.as_bytes();
    if bytes.is_empty() || !(bytes[0].is_ascii_alphabetic() || bytes[0] == b'_') {
        return None;
    }
    let mut end = 1usize;
    while end < bytes.len() && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_') {
        end += 1;
    }
    let name = &after_def[..end];
    let after_name = after_def[end..].trim_start();
    after_name.starts_with('(').then_some(name)
}

pub(crate) fn parse_ascii_class(line: &str) -> Option<&str> {
    let rest = line.trim_start().strip_prefix("class")?;
    if !rest.chars().next().is_some_and(char::is_whitespace) {
        return None;
    }
    let rest = rest.trim_start();
    let bytes = rest.as_bytes();
    if bytes.is_empty() || !(bytes[0].is_ascii_alphabetic() || bytes[0] == b'_') {
        return None;
    }
    let mut end = 1usize;
    while end < bytes.len() && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_') {
        end += 1;
    }
    Some(&rest[..end])
}

pub(crate) fn parse_unicode_def(line: &str) -> Option<&str> {
    let rest = line.trim_start();
    let after_async = if let Some(rest) = rest.strip_prefix("async") {
        if !rest.chars().next().is_some_and(char::is_whitespace) {
            return None;
        }
        rest.trim_start()
    } else {
        rest
    };
    let after_def = after_async.strip_prefix("def")?;
    if !after_def.chars().next().is_some_and(char::is_whitespace) {
        return None;
    }
    let after_def = after_def.trim_start();
    let mut iter = after_def.char_indices();
    let (_, first) = iter.next()?;
    if first != '_' && !first.is_alphabetic() {
        return None;
    }
    let mut end = first.len_utf8();
    for (offset, character) in iter {
        if character == '_' || character.is_alphabetic() || character.is_numeric() {
            end = offset + character.len_utf8();
        } else {
            break;
        }
    }
    let name = &after_def[..end];
    let after_name = after_def[end..].trim_start();
    after_name.starts_with('(').then_some(name)
}

pub(crate) fn function_definition_line(source: &str, name: &str) -> Option<u32> {
    let masked = mask_source(source);
    for line in 1..=masked.line_starts.len() {
        let (start, end) = line_bounds(&masked.line_starts, masked.masked.len(), line);
        if start >= masked.masked.len() {
            break;
        }
        let text = &masked.masked[start..end];
        if parse_unicode_def(text) == Some(name) {
            return Some(line as u32);
        }
    }
    None
}

pub(crate) fn parse_python_module(source: &str) -> ParsedPythonModule {
    let masked = mask_source(source);
    let module_span = first_docstring_span(&masked.spans, &masked.masked, 0);
    let module_doc = module_span
        .map(|span| clean_docstring(&source[span.content_start..span.content_end]))
        .unwrap_or_default();
    let parser = PythonParser {
        source,
        masked: &masked.masked,
        spans: &masked.spans,
        line_starts: &masked.line_starts,
    };
    let mut interfaces = Vec::new();
    let total_lines = masked.line_starts.len();
    for line in 1..=total_lines {
        let (start, end) = line_bounds(&masked.line_starts, masked.masked.len(), line);
        if start >= masked.masked.len() {
            break;
        }
        let text = &masked.masked[start..end];
        if text.trim().is_empty() || indent_width(text) != 0 {
            continue;
        }
        if let Some(name) = parse_ascii_def(text) {
            if let Some(parsed) = parser.parse_definition(line, name, "", false) {
                interfaces.push(parsed);
            }
            continue;
        }
        let Some(class_name) = parse_ascii_class(text) else {
            continue;
        };
        let Some((body_line, body_indent)) =
            first_body_line(&masked.masked, &masked.line_starts, line + 1)
        else {
            continue;
        };
        if body_indent == 0 {
            continue;
        }
        let prefix = format!("{class_name}.");
        for method_line in body_line..=total_lines {
            let (method_start, method_end) =
                line_bounds(&masked.line_starts, masked.masked.len(), method_line);
            if method_start >= masked.masked.len() {
                break;
            }
            let method_text = &masked.masked[method_start..method_end];
            if method_text.trim().is_empty() {
                continue;
            }
            let method_indent = indent_width(method_text);
            if method_indent < body_indent {
                break;
            }
            if method_indent != body_indent {
                continue;
            }
            if let Some(name) = parse_ascii_def(method_text) {
                if let Some(parsed) = parser.parse_definition(method_line, name, &prefix, true) {
                    interfaces.push(parsed);
                }
            }
        }
    }
    interfaces.sort_by_key(|item| item.line);
    ParsedPythonModule {
        summary: doc_summary(&module_doc),
        doc: module_doc,
        interfaces,
    }
}
