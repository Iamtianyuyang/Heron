use super::*;

// ---------------------------------------------------------------------------
// Label helpers (pure)
// ---------------------------------------------------------------------------

/// Collapse any run of whitespace into a single space and trim the ends.
pub fn collapse_whitespace(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut pending_space = false;
    for ch in text.chars() {
        if ch.is_whitespace() {
            pending_space = !out.is_empty();
            continue;
        }
        if pending_space {
            out.push(' ');
            pending_space = false;
        }
        out.push(ch);
    }
    out
}

/// Truncate to `max` UTF-16 units without splitting a surrogate pair, adding an
/// ellipsis when anything was dropped.
pub fn clip(text: &str, max: usize) -> String {
    if utf16_len(text) <= max {
        return text.to_string();
    }
    let budget = max.saturating_sub(1).max(1);
    let mut used = 0;
    let mut out = String::new();
    for ch in text.chars() {
        let width = ch.len_utf16();
        if used + width > budget {
            break;
        }
        used += width;
        out.push(ch);
    }
    out.push('…');
    out
}

/// UTF-16 length, matching the channel's own accounting.
pub fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

/// `name.py`, or `<unnamed>` when the path has no usable segment.
pub fn code_file_name(path: &str) -> String {
    path.rsplit('/')
        .find(|segment| !segment.is_empty())
        .map(|segment| clip(segment, MAX_SUBLEVEL_LABEL))
        .unwrap_or_else(|| "<unnamed>".to_string())
}

/// `train.py`, `train.py:41`, `train.py:41-58`, `train.py::num_timesteps`.
pub fn code_anchor_label(
    path: &str,
    start: Option<u32>,
    end: Option<u32>,
    symbol: Option<&str>,
    start_column: Option<u32>,
) -> String {
    let name = code_file_name(path);
    match (start, end) {
        (Some(start), Some(end)) if end > start => format!("{name}:{start}-{end}"),
        (Some(start), _) => {
            let _ = start_column;
            format!("{name}:{start}")
        }
        (None, _) => match symbol.map(str::trim).filter(|value| !value.is_empty()) {
            Some(symbol) => format!("{name}::{}", clip(symbol, MAX_SUBLEVEL_LABEL)),
            None => name,
        },
    }
}

/// The desktop writes `第 4 页 · 原文框` / `第 4 页 · 第 12 行` when saving a
/// paper box. Those are placeholders, not names a user chose.
pub fn is_template_region_label(label: &str) -> bool {
    let trimmed = label.trim();
    trimmed.starts_with("第 ")
        && (trimmed.contains("页 · 原文框")
            || trimmed.contains("页 · 第 ")
            || trimmed.contains("页 · 参数"))
}

fn heading_label(heading: &[String]) -> Option<String> {
    let last = heading
        .iter()
        .rev()
        .map(|value| collapse_whitespace(value))
        .find(|value| !value.is_empty())?;
    let clipped = clip(&last, MAX_SUBLEVEL_LABEL);
    let first = clipped.chars().next()?;
    if first.is_ascii_digit() {
        Some(format!("§{clipped}"))
    } else {
        Some(clipped)
    }
}

/// Theory label priority: saved name → deepest heading → page → fallback.
pub fn theory_item_label(
    heading: &[String],
    area: Option<&PageArea>,
    saved_label: Option<&str>,
) -> String {
    if let Some(label) = saved_label {
        let collapsed = collapse_whitespace(label);
        if !collapsed.is_empty() && !is_template_region_label(&collapsed) {
            return clip(&collapsed, MAX_LABEL);
        }
    }
    if let Some(label) = heading_label(heading) {
        return label;
    }
    if let Some(area) = area {
        if area.page >= 1 {
            return format!("p.{}", area.page);
        }
    }
    EMPTY_THEORY_LABEL.to_string()
}

/// `§3.2 反向过程 → main.py:41-58`, bounded to [`MAX_LABEL`].
pub fn link_pair_label(theory: &str, code: &str) -> String {
    let theory = clip(&collapse_whitespace(theory), 96);
    let code = clip(&collapse_whitespace(code), 96);
    let combined = format!("{theory}{ARROW}{code}");
    clip(&combined, MAX_LABEL)
}

/// Title of the single shared material row.
pub fn snapshot_title(snapshot: &CurrentSelectionSnapshot) -> String {
    if let Some(link) = snapshot.links.first() {
        return clip(&link.label, MAX_MATERIAL_TITLE);
    }
    let theory = snapshot
        .theory_ranges
        .first()
        .map(|item| item.label.clone());
    let code = snapshot.code_ranges.first().map(|item| item.label.clone());
    let title = match (theory, code) {
        (Some(theory), Some(code)) => format!("{theory}{ARROW}{code}"),
        (Some(theory), None) => theory,
        (None, Some(code)) => code,
        (None, None) => "当前框选（空）".to_string(),
    };
    clip(&title, MAX_MATERIAL_TITLE)
}

fn degrade_quotes(snapshot: &mut CurrentSelectionSnapshot) -> bool {
    let mut changed = false;
    for item in &mut snapshot.theory_ranges {
        for quote in [&mut item.start_quote, &mut item.end_quote, &mut item.quote] {
            if utf16_len(&quote.text) > ROUND_ONE_QUOTE {
                quote.text = clip(&quote.text, ROUND_ONE_QUOTE);
                quote.prefix = clip(&quote.prefix, MAX_SUBLEVEL_LABEL);
                quote.suffix = clip(&quote.suffix, MAX_SUBLEVEL_LABEL);
                changed = true;
            }
        }
        if changed {
            item.quote_truncated = true;
        }
    }
    for link in &mut snapshot.links {
        if utf16_len(&link.theory.quote.text) > ROUND_ONE_QUOTE {
            link.theory.quote.text = clip(&link.theory.quote.text, ROUND_ONE_QUOTE);
            changed = true;
        }
    }
    changed
}

fn degrade_snippets(snapshot: &mut CurrentSelectionSnapshot, limit: usize) -> bool {
    let mut changed = false;
    for item in &mut snapshot.code_ranges {
        if utf16_len(&item.snippet) > limit {
            item.snippet = clip(&item.snippet, limit);
            item.snippet_truncated = true;
            changed = true;
        }
    }
    for link in &mut snapshot.links {
        if utf16_len(&link.code.snippet) > limit {
            link.code.snippet = clip(&link.code.snippet, limit);
            changed = true;
        }
    }
    for item in &mut snapshot.theory_ranges {
        for quote in [&mut item.start_quote, &mut item.end_quote, &mut item.quote] {
            if utf16_len(&quote.text) > limit {
                quote.text = clip(&quote.text, limit);
                item.quote_truncated = true;
                changed = true;
            }
        }
    }
    changed
}

/// Serialize the snapshot into the single `(title, text)` material row,
/// degrading body text before ever touching the JSON string itself.
pub fn encode_selection_material(
    snapshot: &CurrentSelectionSnapshot,
) -> Result<(String, String), String> {
    let title = snapshot_title(snapshot);
    if utf16_len(&title) > MAX_MATERIAL_TITLE {
        return Err("当前选区标签过长，无法分享。".to_string());
    }
    let mut candidate = snapshot.clone();
    let mut text = candidate.to_material_text()?;
    if utf16_len(&text) <= MAX_SELECTION_TEXT {
        return Ok((title, text));
    }
    if degrade_quotes(&mut candidate) | degrade_snippets(&mut candidate, ROUND_ONE_SNIPPET) {
        text = candidate.to_material_text()?;
        if utf16_len(&text) <= MAX_SELECTION_TEXT {
            let title = snapshot_title(&candidate);
            return Ok((title, text));
        }
    }
    if degrade_snippets(&mut candidate, ROUND_TWO_TEXT) {
        text = candidate.to_material_text()?;
        if utf16_len(&text) <= MAX_SELECTION_TEXT {
            let title = snapshot_title(&candidate);
            return Ok((title, text));
        }
    }
    Err("当前选区内容过大，请缩小框选范围。".to_string())
}
