use super::paths::*;
use super::session::*;
use super::*;

pub(super) enum Freshness {
    Clean,
    Changed,
    New,
    Excluded,
    Missing,
    Unknown,
}

#[derive(Debug)]
pub(super) struct OutlineEntry {
    pub(super) name: String,
    pub(super) kind: String,
    pub(super) line: u32,
    pub(super) end_line: u32,
}

pub(super) fn reader_loop(stdout: ChildStdout, sender: mpsc::Sender<ServerEvent>) {
    let mut reader = BufReader::new(stdout);
    loop {
        let mut bytes = Vec::new();
        let mut too_long = false;
        let mut newline = false;
        let mut eof = false;
        loop {
            let (chunk_len, done) = {
                let available = match reader.fill_buf() {
                    Ok([]) => {
                        eof = true;
                        break;
                    }
                    Ok(buffer) => buffer,
                    Err(_) => return,
                };
                let newline_index = available.iter().position(|byte| *byte == b'\n');
                let chunk_len = newline_index
                    .map(|index| index + 1)
                    .unwrap_or(available.len());
                if !too_long {
                    if bytes.len().saturating_add(chunk_len) > MAX_MESSAGE_BYTES {
                        too_long = true;
                    } else {
                        bytes.extend_from_slice(&available[..chunk_len]);
                    }
                }
                (chunk_len, newline_index.is_some())
            };
            reader.consume(chunk_len);
            newline = done;
            if newline {
                break;
            }
        }
        if too_long {
            let _ = sender.send(ServerEvent::Broken(
                "codebase-memory-mcp 输出超过 8 MiB 上限".to_string(),
            ));
            return;
        }
        if newline {
            if bytes.last() == Some(&b'\n') {
                bytes.pop();
            }
            if bytes.last() == Some(&b'\r') {
                bytes.pop();
            }
        }
        if bytes.is_empty() {
            if eof {
                return;
            }
            continue;
        }
        let text = match std::str::from_utf8(&bytes) {
            Ok(text) => text,
            Err(_) => {
                let _ = sender.send(ServerEvent::Broken(
                    "codebase-memory-mcp 输出了无效 UTF-8".to_string(),
                ));
                return;
            }
        };
        match serde_json::from_str::<Value>(text.trim()) {
            Ok(value) => {
                if sender.send(ServerEvent::Message(value)).is_err() {
                    return;
                }
            }
            Err(_) => {
                let _ = sender.send(ServerEvent::Broken(
                    "codebase-memory-mcp 输出了无法解析的消息".to_string(),
                ));
                return;
            }
        }
        if eof {
            return;
        }
    }
}

pub(super) fn tool_payload(result: &Value) -> Result<Value, String> {
    let is_error = result
        .get("isError")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let text = result
        .get("content")
        .and_then(Value::as_array)
        .and_then(|content| content.first())
        .and_then(|item| item.get("text"))
        .and_then(Value::as_str);
    if is_error {
        let message = text
            .and_then(|text| serde_json::from_str::<Value>(text).ok())
            .and_then(|value| {
                value
                    .get("error")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned)
            })
            .or_else(|| text.map(ToOwned::to_owned))
            .unwrap_or_else(|| "codebase-memory-mcp 调用失败".to_string());
        return Err(clip_text(&message, 400));
    }
    if let Some(text) = text {
        if let Ok(value) = serde_json::from_str::<Value>(text) {
            return Ok(value);
        }
        return Ok(Value::String(text.to_string()));
    }
    if let Some(structured) = result.get("structuredContent") {
        if !structured.is_null() {
            return Ok(structured.clone());
        }
    }
    Err("codebase-memory-mcp 返回了无法识别的内容".to_string())
}

pub(super) fn clip_text(text: &str, limit: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= limit {
        return text.to_string();
    }
    let mut clipped: String = text.chars().take(limit).collect();
    clipped.push('…');
    clipped
}

pub(super) fn payload_columns(payload: &Value) -> Vec<String> {
    payload
        .get("cols")
        .and_then(Value::as_array)
        .map(|columns| {
            columns
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

pub(super) fn payload_rows(payload: &Value) -> Vec<&Value> {
    payload
        .get("rows")
        .and_then(Value::as_array)
        .map(|rows| rows.iter().collect())
        .unwrap_or_default()
}

pub(super) fn row_field<'a>(columns: &[String], row: &'a Value, name: &str) -> Option<&'a str> {
    let values = row.as_array()?;
    let index = columns.iter().position(|column| column == name)?;
    values.get(index).and_then(Value::as_str)
}

pub(super) fn parse_outline_row(row: &Value, columns: &[String]) -> Option<OutlineEntry> {
    let name = row_field(columns, row, "name")?.trim();
    if name.is_empty() {
        return None;
    }
    let label = row_field(columns, row, "label")?;
    let kind = map_label_kind(label)?;
    let (line, end_line) = parse_line_range(row_field(columns, row, "lines")?)?;
    Some(OutlineEntry {
        name: name.to_string(),
        kind: kind.to_string(),
        line,
        end_line,
    })
}

pub(super) fn build_outline(entries: Vec<OutlineEntry>, truncated: bool) -> Outline {
    let mut symbols: Vec<OutlineSymbol> = Vec::new();
    let mut stack: Vec<(usize, u32, bool)> = Vec::new();
    for entry in entries {
        while let Some(&(_, end_line, container)) = stack.last() {
            if end_line < entry.line || (!container && end_line <= entry.line) {
                stack.pop();
            } else {
                break;
            }
        }
        let parent = stack
            .last()
            .map(|&(index, _, _)| symbols[index].name.clone());
        let depth = stack.len() as u32;
        let container = matches!(
            entry.kind.as_str(),
            "class" | "struct" | "interface" | "trait" | "enum" | "type"
        );
        let index = symbols.len();
        symbols.push(OutlineSymbol {
            name: entry.name,
            kind: entry.kind,
            line: entry.line,
            end_line: entry.end_line,
            depth,
            parent,
        });
        if container || entry.end_line > entry.line {
            stack.push((index, entry.end_line, container));
        }
    }
    Outline { symbols, truncated }
}

pub(super) fn map_label_kind(label: &str) -> Option<&'static str> {
    match label.to_ascii_lowercase().as_str() {
        "function" | "subroutine" | "lambda" => Some("function"),
        "method" | "constructor" | "getter" | "setter" => Some("method"),
        "class" => Some("class"),
        "struct" | "union" => Some("struct"),
        "interface" => Some("interface"),
        "trait" => Some("trait"),
        "enum" => Some("enum"),
        "type" | "typedef" => Some("type"),
        "constant" => Some("constant"),
        "macro" => Some("macro"),
        "variable" | "field" | "property" => Some("variable"),
        "decorator" => Some("function"),
        _ => None,
    }
}

pub(super) fn parse_line_range(text: &str) -> Option<(u32, u32)> {
    let first = text.split(',').next()?.trim();
    let mut parts = first.split('-');
    let start = parts.next()?.trim().parse::<u32>().ok()?;
    let end = match parts.next() {
        Some(value) => value.trim().parse::<u32>().ok()?,
        None => start,
    };
    if start == 0 || end < start {
        return None;
    }
    Some((start, end))
}

pub(super) fn location_from_row(
    row: &Value,
    columns: &[String],
    roots: &[String],
    source: &str,
) -> Option<CodeLocation> {
    let qualified = row_field(columns, row, "qn")?;
    let label = row_field(columns, row, "label")?;
    let kind = map_label_kind(label)?;
    let raw_file = row_field(columns, row, "file")?;
    let raw_file = raw_file.strip_prefix("@utf8:").unwrap_or(raw_file);
    if raw_file.is_empty()
        || raw_file.starts_with("@bytes:")
        || !path_in_roots(raw_file, roots)
        || is_test_path(raw_file)
    {
        return None;
    }
    let (start_line, end_line) = parse_line_range(row_field(columns, row, "lines")?)?;
    let path = encode_cbm_relative_path(raw_file)?;
    let symbol = qualified
        .rsplit('.')
        .next()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .or_else(|| raw_file.rsplit('/').next())?;
    let reason = if source == "graph" {
        format!("codebase-memory-mcp · 图检索 · {}", label_display(label))
    } else {
        String::new()
    };
    Some(CodeLocation {
        path,
        start_line,
        end_line,
        symbol: symbol.to_string(),
        kind: kind.to_string(),
        reason,
        score: 0.0,
    })
}

pub(super) fn merge_location(candidates: &mut Vec<CodeLocation>, location: CodeLocation) {
    if let Some(existing) = candidates.iter_mut().find(|candidate| {
        candidate.path == location.path
            && candidate.start_line == location.start_line
            && candidate.end_line == location.end_line
    }) {
        if location.score > existing.score {
            existing.score = location.score;
            existing.symbol = location.symbol;
            existing.kind = location.kind;
        }
        if !location.reason.is_empty() && !existing.reason.contains(&location.reason) {
            let extra = location
                .reason
                .strip_prefix("codebase-memory-mcp · ")
                .filter(|_| existing.reason.starts_with("codebase-memory-mcp · "))
                .unwrap_or(&location.reason);
            if existing.reason.is_empty() {
                existing.reason = location.reason;
            } else {
                existing.reason = format!("{}；{}", existing.reason, extra);
            }
        }
        return;
    }
    candidates.push(location);
}

pub(super) fn label_display(label: &str) -> &'static str {
    match label.to_ascii_lowercase().as_str() {
        "function" | "subroutine" | "lambda" => "函数",
        "method" | "constructor" | "getter" | "setter" => "方法",
        "class" => "类",
        "struct" | "union" => "结构体",
        "interface" => "接口",
        "trait" => "Trait",
        "enum" => "枚举",
        "type" | "typedef" => "类型",
        "constant" => "常量",
        "macro" => "宏",
        "variable" | "field" | "property" => "变量",
        "decorator" => "装饰器",
        _ => "符号",
    }
}

pub(super) fn search_terms(query: &str) -> Vec<String> {
    const STOPWORDS: &[&str] = &[
        "the",
        "and",
        "for",
        "with",
        "that",
        "this",
        "from",
        "into",
        "are",
        "was",
        "were",
        "has",
        "have",
        "had",
        "not",
        "can",
        "will",
        "use",
        "used",
        "using",
        "its",
        "our",
        "their",
        "they",
        "them",
        "then",
        "than",
        "when",
        "where",
        "which",
        "while",
        "also",
        "such",
        "each",
        "any",
        "all",
        "one",
        "two",
        "over",
        "under",
        "between",
        "through",
        "after",
        "before",
        "def",
        "return",
        "class",
        "self",
        "import",
        "none",
        "true",
        "false",
        "model",
        "models",
        "data",
        "result",
        "results",
        "value",
        "values",
        "function",
        "method",
        "variable",
        "compute",
        "computed",
        "following",
        "given",
        "shown",
        "used",
    ];
    let mut tokens: Vec<(i32, String)> = Vec::new();
    for token in
        query.split(|character: char| !(character.is_ascii_alphanumeric() || character == '_'))
    {
        let token = token.trim_matches('_');
        if token.len() < 3 || token.len() > 48 || !token.as_bytes()[0].is_ascii_alphabetic() {
            continue;
        }
        if tokens
            .iter()
            .any(|(_, existing)| existing.eq_ignore_ascii_case(token))
        {
            continue;
        }
        let lower = token.to_ascii_lowercase();
        if STOPWORDS.contains(&lower.as_str()) {
            continue;
        }
        let mut score = 0;
        if token.contains('_') {
            score += 4;
        }
        if token
            .chars()
            .skip(1)
            .any(|character| character.is_ascii_uppercase())
        {
            score += 4;
        }
        if token.chars().any(|character| character.is_ascii_digit()) {
            score += 2;
        }
        if token.len() >= 7 {
            score += 2;
        } else if token.len() >= 5 {
            score += 1;
        }
        tokens.push((score, token.to_string()));
    }
    tokens.sort_by(|left, right| {
        right
            .0
            .cmp(&left.0)
            .then_with(|| right.1.len().cmp(&left.1.len()))
    });
    tokens
        .into_iter()
        .take(MAX_TERMS)
        .map(|(_, token)| token)
        .collect()
}
