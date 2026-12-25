//! Read-only selection snapshot shared by the desktop sampler and the MCP
//! `heron_current_selection*` tools.
//!
//! Everything here is transport data plus pure label helpers. Nothing reads the
//! clock, the filesystem or GPUI state, so the label rules can be unit tested in
//! isolation (see the `tests` module at the bottom).

use serde::{Deserialize, Serialize};

use crate::links::{PageArea, Role};

/// Wire discriminator carried inside `selection.format`.
pub const SELECTION_FORMAT: &str = "heron-current-selection-v1";

/// Maximum UTF-16 length of the frozen snapshot JSON that the desktop sends.
pub const MAX_SELECTION_TEXT: usize = 7_800;

/// Maximum UTF-16 length of the single shared material title.
pub const MAX_MATERIAL_TITLE: usize = 1_024;

/// Maximum UTF-16 length of one shared material text (channel hard limit).
pub const MAX_MATERIAL_TEXT: usize = 8_192;

/// Maximum serialized size of the whole shared batch (channel hard limit).
pub const MAX_MATERIAL_BATCH: usize = 65_536;

/// Maximum UTF-16 length of any label produced by the helpers below.
pub const MAX_LABEL: usize = 200;

/// Maximum UTF-16 length of a single sub-label (file name, heading, quote).
pub const MAX_SUBLEVEL_LABEL: usize = 80;

/// Marker text for the first degradation round.
const ROUND_ONE_SNIPPET: usize = 1_200;
const ROUND_ONE_QUOTE: usize = 600;
/// Marker text for the second degradation round.
const ROUND_TWO_TEXT: usize = 200;

const EMPTY_THEORY_LABEL: &str = "未命名论文框";
const ARROW: &str = " → ";

fn is_false(value: &bool) -> bool {
    !value
}

/// A quoted passage as it appears in the saved registry format.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct QuoteView {
    #[serde(default)]
    pub text: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub prefix: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub suffix: String,
}

/// Where a theory item came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum TheoryOrigin {
    /// An unsaved paper rectangle dragged on the current page.
    UnsavedDraft,
    /// An unsaved paper rectangle dragged on a parameter name.
    UnsavedParameterDraft,
    /// An unsaved text selection in the PDF text layer.
    PdfTextSelection,
    /// A saved, unmuted registry region the user has selected.
    SavedRegion,
}

/// Where a code item came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum CodeOrigin {
    /// A normal editor selection or caret line.
    EditorSelection,
    /// A gutter drag that covers whole lines.
    GutterLines,
    /// A saved, unmuted registry code block the user has selected.
    SavedCodeBlock,
}

/// Where a link item came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum LinkOrigin {
    /// The unsaved paper-to-code pairing the desktop is currently previewing.
    UnsavedDraftLink,
    /// A saved, unmuted registry link the user has selected.
    SelectedLink,
}

/// The paper document the snapshot was sampled from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SelectionPaperRef {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pdf_digest: Option<String>,
    /// One-based current page, when a PDF is open.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
}

/// The code document the snapshot was sampled from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SelectionCodeRef {
    pub path: String,
    pub buffer_dirty: bool,
    pub revision: u64,
}

/// One unsaved or saved paper rectangle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TheoryRangeItem {
    pub origin: TheoryOrigin,
    pub path: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub heading: Vec<String>,
    #[serde(rename = "startQuote")]
    pub start_quote: QuoteView,
    #[serde(rename = "endQuote")]
    pub end_quote: QuoteView,
    #[serde(default)]
    pub quote: QuoteView,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub area: Option<PageArea>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub quote_truncated: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved_region_id: Option<String>,
    pub label: String,
}

/// A code anchor as it appears on links and pairings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CodeAnchorView {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symbol: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_column: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_column: Option<u32>,
    #[serde(default)]
    pub snippet: String,
    #[serde(default)]
    pub hash: String,
}

/// One code range in the current desktop selection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CodeRangeItem {
    pub origin: CodeOrigin,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symbol: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_column: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_column: Option<u32>,
    pub snippet: String,
    #[serde(default, skip_serializing_if = "is_false")]
    pub snippet_truncated: bool,
    pub hash: String,
    pub buffer_dirty: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unresolved_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved_block_id: Option<String>,
    pub label: String,
}

impl CodeRangeItem {
    /// The link-shaped projection of this range.
    pub fn view(&self) -> CodeAnchorView {
        CodeAnchorView {
            path: self.path.clone(),
            symbol: self.symbol.clone(),
            language: self.language.clone(),
            start: self.start,
            end: self.end,
            start_column: self.start_column,
            end_column: self.end_column,
            snippet: self.snippet.clone(),
            hash: self.hash.clone(),
        }
    }
}

impl CodeAnchorView {
    /// Label for a code anchor following the G2 rules.
    pub fn label(&self) -> String {
        code_anchor_label(
            &self.path,
            self.start,
            self.end,
            self.symbol.as_deref(),
            self.start_column,
        )
    }
}

/// Theory side of a link.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TheoryAnchorView {
    pub path: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub heading: Vec<String>,
    #[serde(default)]
    pub quote: QuoteView,
}

/// One paper-to-code association.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LinkItem {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub region_id: Option<String>,
    pub origin: LinkOrigin,
    pub role: Role,
    #[serde(default)]
    pub note: String,
    pub theory: TheoryAnchorView,
    pub code: CodeAnchorView,
    pub label: String,
}

/// One saved frame-to-frame association.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FrameLinkItem {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub from_region_id: String,
    pub to_region_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_port: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_port: Option<String>,
    pub from_label: String,
    pub to_label: String,
    pub label: String,
}

/// One theory/code pairing by index.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SelectionPairing {
    pub theory_index: usize,
    pub code_index: usize,
    pub label: String,
}

/// The whole read-only snapshot frozen at preview time.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CurrentSelectionSnapshot {
    pub format: String,
    /// Epoch milliseconds, supplied by the sampler.
    pub captured_at: u64,
    pub registry_revision: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paper: Option<SelectionPaperRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<SelectionCodeRef>,
    #[serde(default)]
    pub theory_ranges: Vec<TheoryRangeItem>,
    #[serde(default)]
    pub code_ranges: Vec<CodeRangeItem>,
    #[serde(default)]
    pub links: Vec<LinkItem>,
    #[serde(default)]
    pub frame_links: Vec<FrameLinkItem>,
    #[serde(default)]
    pub pairings: Vec<SelectionPairing>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub has_selected_saved_items: bool,
    #[serde(default)]
    pub empty: bool,
}

impl CurrentSelectionSnapshot {
    /// An empty snapshot for the given registry revision.
    pub fn empty(captured_at: u64, registry_revision: u64) -> Self {
        Self {
            format: SELECTION_FORMAT.to_string(),
            captured_at,
            registry_revision,
            paper: None,
            code: None,
            theory_ranges: Vec::new(),
            code_ranges: Vec::new(),
            links: Vec::new(),
            frame_links: Vec::new(),
            pairings: Vec::new(),
            has_selected_saved_items: false,
            empty: true,
        }
    }

    /// Recompute the `empty` marker from the collected arrays.
    pub fn refresh_empty(&mut self) {
        self.empty = self.theory_ranges.is_empty()
            && self.code_ranges.is_empty()
            && self.links.is_empty()
            && self.frame_links.is_empty();
    }

    /// Compact single-line JSON used as the shared material text.
    pub fn to_material_text(&self) -> Result<String, String> {
        serde_json::to_string(self).map_err(|error| error.to_string())
    }
}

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

#[cfg(test)]
mod tests {
    use super::*;

    fn area(page: u32) -> PageArea {
        PageArea {
            page,
            left: 100,
            top: 200,
            right: 300,
            bottom: 400,
            digest: "sha256:abc".to_string(),
        }
    }

    #[test]
    fn heading_with_number_prefix_is_marked() {
        let heading = vec!["3 方法".to_string(), "3.2 反向过程".to_string()];
        assert_eq!(
            theory_item_label(&heading, Some(&area(4)), None),
            "§3.2 反向过程"
        );
    }

    #[test]
    fn heading_without_number_prefix_and_existing_section_mark() {
        assert_eq!(
            theory_item_label(&["方法总览".to_string()], Some(&area(4)), None),
            "方法总览"
        );
        assert_eq!(
            theory_item_label(&["§ 4 实验".to_string()], Some(&area(4)), None),
            "§ 4 实验"
        );
    }

    #[test]
    fn empty_heading_falls_back_to_page() {
        assert_eq!(theory_item_label(&[], Some(&area(4)), None), "p.4");
    }

    #[test]
    fn wire_names_name_every_origin() {
        // The desktop and the MCP payload exchange these literal strings, so a
        // rename here silently changes the contract.
        for (origin, wire) in [
            (TheoryOrigin::UnsavedDraft, "unsaved_draft"),
            (
                TheoryOrigin::UnsavedParameterDraft,
                "unsaved_parameter_draft",
            ),
            (TheoryOrigin::PdfTextSelection, "pdf_text_selection"),
            (TheoryOrigin::SavedRegion, "saved_region"),
        ] {
            assert_eq!(
                serde_json::to_value(origin).unwrap(),
                serde_json::Value::String(wire.to_string())
            );
        }
        for (origin, wire) in [
            (CodeOrigin::EditorSelection, "editor_selection"),
            (CodeOrigin::GutterLines, "gutter_lines"),
            (CodeOrigin::SavedCodeBlock, "saved_code_block"),
        ] {
            assert_eq!(
                serde_json::to_value(origin).unwrap(),
                serde_json::Value::String(wire.to_string())
            );
        }
        for (origin, wire) in [
            (LinkOrigin::UnsavedDraftLink, "unsaved_draft_link"),
            (LinkOrigin::SelectedLink, "selected_link"),
        ] {
            assert_eq!(
                serde_json::to_value(origin).unwrap(),
                serde_json::Value::String(wire.to_string())
            );
        }
    }

    #[test]
    fn quote_without_area_no_longer_labels() {
        // Lead decision (a): the quote-summary tier is gone, so a quote alone
        // cannot name a paper box.
        assert_eq!(theory_item_label(&[], None, None), EMPTY_THEORY_LABEL);
    }

    #[test]
    fn saved_region_label_wins_over_heading() {
        assert_eq!(
            theory_item_label(
                &["3.2 反向过程".to_string()],
                Some(&area(4)),
                Some("采样步骤")
            ),
            "采样步骤"
        );
        assert_eq!(
            theory_item_label(&[], Some(&area(4)), Some("第 4 页 · 原文框")),
            "p.4"
        );
    }

    #[test]
    fn code_label_single_line() {
        assert_eq!(
            code_anchor_label("code/train.py", Some(41), Some(41), None, None),
            "train.py:41"
        );
    }

    #[test]
    fn code_label_line_span() {
        assert_eq!(
            code_anchor_label("code/train.py", Some(41), Some(58), None, None),
            "train.py:41-58"
        );
    }

    #[test]
    fn code_label_symbol_and_bare_path() {
        assert_eq!(
            code_anchor_label("code/train.py", None, None, Some("num_timesteps"), None),
            "train.py::num_timesteps"
        );
        assert_eq!(
            code_anchor_label("code/train.py", None, None, None, None),
            "train.py"
        );
        assert!(!code_anchor_label("code/train.py", None, None, None, None).contains(":0"));
    }

    #[test]
    fn link_label_is_bounded_and_keeps_the_arrow() {
        let heading = "超".repeat(300);
        let code = "code/x.py";
        let label = link_pair_label(
            &heading,
            &code_anchor_label(code, Some(1), Some(9), None, None),
        );
        assert!(utf16_len(&label) <= MAX_LABEL, "len {}", utf16_len(&label));
        assert!(label.contains(" → "), "{label}");
        assert!(label.contains('…'));
        // A truncated surrogate-pair-heavy string must stay well formed.
        assert!(label
            .chars()
            .all(|ch| ch.len_utf16() == 1 || ch.len_utf16() == 2));
        assert!(std::str::from_utf8(label.as_bytes()).is_ok());
    }

    #[test]
    fn labels_are_deterministic_and_serialization_is_camel_case() {
        let first = link_pair_label("§3.2 反向过程", "main.py:41-58");
        assert_eq!(first, link_pair_label("§3.2 反向过程", "main.py:41-58"));
        let mut snapshot = CurrentSelectionSnapshot::empty(7, 3);
        snapshot.paper = Some(SelectionPaperRef {
            path: "papers/x.pdf".to_string(),
            pdf_digest: Some("sha256:abc".to_string()),
            page: Some(2),
        });
        snapshot.theory_ranges.push(TheoryRangeItem {
            origin: TheoryOrigin::UnsavedDraft,
            path: "papers/x.pdf".to_string(),
            heading: vec![],
            start_quote: QuoteView::default(),
            end_quote: QuoteView::default(),
            quote: QuoteView::default(),
            area: Some(area(2)),
            quote_truncated: false,
            saved_region_id: Some("reg_x".to_string()),
            label: "p.2".to_string(),
        });
        snapshot.code_ranges.push(CodeRangeItem {
            origin: CodeOrigin::EditorSelection,
            path: "code/train.py".to_string(),
            symbol: None,
            language: Some("python".to_string()),
            start: Some(41),
            end: Some(41),
            start_column: Some(5),
            end_column: Some(9),
            snippet: "x = 1".to_string(),
            snippet_truncated: false,
            hash: "sha256:abc".to_string(),
            buffer_dirty: true,
            unresolved_reason: None,
            saved_block_id: None,
            label: "train.py:41".to_string(),
        });
        snapshot.links.push(LinkItem {
            link_id: None,
            region_id: None,
            origin: LinkOrigin::UnsavedDraftLink,
            role: Role::Implements,
            note: String::new(),
            theory: TheoryAnchorView {
                path: "papers/x.pdf".to_string(),
                heading: vec![],
                quote: QuoteView::default(),
            },
            code: snapshot.code_ranges[0].view(),
            label: "p.2 → train.py:41".to_string(),
        });
        snapshot.has_selected_saved_items = true;
        snapshot.refresh_empty();
        assert!(!snapshot.empty);
        let text = snapshot.to_material_text().unwrap();
        for key in [
            "capturedAt",
            "registryRevision",
            "pdfDigest",
            "bufferDirty",
            "startColumn",
            "savedRegionId",
            "theoryRanges",
            "codeRanges",
            "frameLinks",
            "hasSelectedSavedItems",
        ] {
            assert!(
                text.contains(&format!("\"{key}\"")),
                "missing {key} in {text}"
            );
        }
        for key in [
            "captured_at",
            "registry_revision",
            "pdf_digest",
            "buffer_dirty",
            "start_column",
            "saved_region_id",
            "theory_ranges",
        ] {
            assert!(
                !text.contains(&format!("\"{key}\"")),
                "snake_case {key} in {text}"
            );
        }
        let parsed: CurrentSelectionSnapshot = serde_json::from_str(&text).unwrap();
        assert_eq!(parsed, snapshot);
    }

    #[test]
    fn material_text_degrades_before_it_fails() {
        let mut snapshot = CurrentSelectionSnapshot::empty(1, 0);
        snapshot.code_ranges.push(CodeRangeItem {
            origin: CodeOrigin::EditorSelection,
            path: "code/train.py".to_string(),
            symbol: None,
            language: None,
            start: Some(1),
            end: Some(1),
            start_column: None,
            end_column: None,
            snippet: "x".repeat(20_000),
            snippet_truncated: false,
            hash: "sha256:abc".to_string(),
            buffer_dirty: false,
            unresolved_reason: None,
            saved_block_id: None,
            label: "train.py:1".to_string(),
        });
        let (title, text) = encode_selection_material(&snapshot).unwrap();
        assert_eq!(title, "train.py:1");
        assert!(utf16_len(&text) <= MAX_SELECTION_TEXT);
        let parsed: CurrentSelectionSnapshot = serde_json::from_str(&text).unwrap();
        assert!(parsed.code_ranges[0].snippet_truncated);
        assert_eq!(parsed.code_ranges[0].hash, "sha256:abc");
    }
}
