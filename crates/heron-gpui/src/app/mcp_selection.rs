//! Desktop half of the read-only MCP current-selection request.
//!
//! The sampler freezes what the user is looking at at one instant and never
//! writes: no ids are minted, no registry entries are created, no file is
//! touched. Everything that leaves this module is a
//! [`CurrentSelectionSnapshot`], and only the user's explicit share turns it
//! into a channel row.

use heron_domain::{
    link_pair_label, theory_item_label, CodeAnchorView, CodeOrigin, CodeRangeItem,
    CurrentSelectionSnapshot, FrameLinkItem, LinkItem, LinkOrigin, QuoteView, SelectionCodeRef,
    SelectionPairing, SelectionPaperRef, TheoryAnchorView, TheoryOrigin, TheoryRangeItem,
};
use heron_domain::{
    CodeAnchor, FrameLink, Link, LinksFile, PageArea, QuoteAnchor, Region, TheoryAnchor,
};
use heron_pdf::NormalizedRect;

use super::HeronApp;

/// Geometry is stored in millionths of the rotated page, matching
/// `PageArea`'s own comment in `heron_domain::links`.
const UNIT: f32 = 1_000_000.;

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as u64)
        .unwrap_or_default()
}

/// Project-relative path rules, the same ones the channel enforces before a
/// path may appear in an audit row. A path that would fail there is refused
/// here instead of being shown to the agent and then rejected.
pub(in crate::app) fn safely_relative_path(path: &str) -> bool {
    path.len() <= 1024 && heron_mcp::project_path_parts(path).is_some()
}

fn quote_view(text: impl Into<String>) -> QuoteView {
    QuoteView {
        text: text.into(),
        prefix: String::new(),
        suffix: String::new(),
    }
}

fn quote_from_anchor(anchor: &QuoteAnchor) -> QuoteView {
    QuoteView {
        text: anchor.text.clone(),
        prefix: anchor.prefix.clone(),
        suffix: anchor.suffix.clone(),
    }
}

fn theory_anchor_view(anchor: &TheoryAnchor) -> TheoryAnchorView {
    TheoryAnchorView {
        path: anchor.path.clone(),
        heading: anchor.heading.clone(),
        quote: quote_from_anchor(&anchor.quote),
    }
}

pub(in crate::app) use heron_mcp::{area_quote, area_rect};

/// Bound a reviewed step to the actual PDF text within the original selection.
/// The model can cite line numbers, never arbitrary coordinates.
pub(in crate::app) fn cited_area(
    area: &PageArea,
    selection: &[heron_pdf::TextMatch],
) -> Result<PageArea, String> {
    text_bounds(area, selection, 4500)
}

pub(in crate::app) fn text_bounds(
    area: &PageArea,
    selection: &[heron_pdf::TextMatch],
    side_margin: u32,
) -> Result<PageArea, String> {
    let mut result = area.clone();
    let (mut left, mut top, mut right, mut bottom) = (area.right, area.bottom, area.left, area.top);
    for r in selection.iter().flat_map(|line| &line.rects) {
        left = left.min((r.x * UNIT).floor() as u32);
        top = top.min((r.y * UNIT).floor() as u32);
        right = right.max((r.right() * UNIT).ceil() as u32);
        bottom = bottom.max((r.bottom() * UNIT).ceil() as u32);
    }
    if left >= right || top >= bottom {
        return Err("没有可定位的文字。".into());
    }
    // A short line in a left-hand column may only have a clear exit on
    // the left. Leave room for a 1.2 px routing band plus raster rounding
    // at reading widths, without expanding past the approved rectangle.
    result.left = left.saturating_sub(side_margin).max(area.left);
    result.right = (right + side_margin).min(area.right);
    result.top = top.saturating_sub(1100).max(area.top);
    result.bottom = (bottom + 1100).min(area.bottom);
    Ok(result)
}

/// One unsaved paper rectangle.
pub(in crate::app) fn draft_item(
    area: PageArea,
    quote: String,
    parameter: bool,
    path: &str,
) -> TheoryRangeItem {
    let quote = quote_view(quote);
    let origin = if parameter {
        TheoryOrigin::UnsavedParameterDraft
    } else {
        TheoryOrigin::UnsavedDraft
    };
    TheoryRangeItem {
        origin,
        path: path.to_string(),
        heading: Vec::new(),
        label: theory_item_label(&[], Some(&area), None),
        start_quote: quote.clone(),
        end_quote: quote.clone(),
        quote,
        area: Some(area),
        quote_truncated: false,
        saved_region_id: None,
    }
}

/// One un-saved PDF text drag, merged into its bounding box.
pub(in crate::app) fn pdf_text_item(
    rects: &[NormalizedRect],
    text: &str,
    page: u32,
    digest: &str,
    path: &str,
) -> Option<TheoryRangeItem> {
    let first = rects.first()?;
    let mut left = first.x;
    let mut top = first.y;
    let mut right = first.right();
    let mut bottom = first.bottom();
    for rect in &rects[1..] {
        left = left.min(rect.x);
        top = top.min(rect.y);
        right = right.max(rect.right());
        bottom = bottom.max(rect.bottom());
    }
    let scale = |value: f32| ((value.clamp(0., 1.) * UNIT).round() as u32).min(1_000_000);
    let area = PageArea {
        page,
        left: scale(left),
        top: scale(top),
        right: scale(right),
        bottom: scale(bottom),
        digest: digest.to_string(),
    };
    let quote = quote_view(text);
    Some(TheoryRangeItem {
        origin: TheoryOrigin::PdfTextSelection,
        path: path.to_string(),
        heading: Vec::new(),
        label: theory_item_label(&[], Some(&area), None),
        start_quote: quote.clone(),
        end_quote: quote.clone(),
        quote,
        area: Some(area),
        quote_truncated: false,
        saved_region_id: None,
    })
}

/// A saved region the user currently has selected.
pub(in crate::app) fn saved_region_item(region: &Region) -> TheoryRangeItem {
    let heading = region.theory.heading.clone();
    let area = region.theory.area.clone();
    let start_quote = quote_from_anchor(&region.theory.start);
    TheoryRangeItem {
        origin: TheoryOrigin::SavedRegion,
        path: region.theory.path.clone(),
        heading: heading.clone(),
        label: theory_item_label(&heading, area.as_ref(), Some(&region.label)),
        start_quote: start_quote.clone(),
        end_quote: quote_from_anchor(&region.theory.end),
        quote: start_quote,
        area,
        quote_truncated: false,
        saved_region_id: Some(region.id.clone()),
    }
}

/// One code range, reusing the editor's own anchor computation.
pub(in crate::app) fn code_range(
    origin: CodeOrigin,
    anchor: CodeAnchor,
    buffer_dirty: bool,
) -> CodeRangeItem {
    let view = CodeAnchorView {
        path: anchor.path.clone(),
        symbol: anchor.symbol.clone(),
        language: anchor.language.clone(),
        start: Some(anchor.start),
        end: Some(anchor.end),
        start_column: anchor.start_column,
        end_column: anchor.end_column,
        snippet: anchor.snippet.clone(),
        hash: anchor.hash.clone(),
    };
    let label = view.label();
    CodeRangeItem {
        origin,
        path: anchor.path,
        symbol: anchor.symbol,
        language: anchor.language,
        start: Some(anchor.start),
        end: Some(anchor.end),
        start_column: anchor.start_column,
        end_column: anchor.end_column,
        snippet: anchor.snippet,
        snippet_truncated: false,
        hash: anchor.hash,
        buffer_dirty,
        unresolved_reason: None,
        saved_block_id: None,
        label,
    }
}

/// The paper + code combination the user has on screen but has not saved.
pub(in crate::app) fn unsaved_link_item(
    theory: &TheoryRangeItem,
    code: &CodeRangeItem,
) -> LinkItem {
    LinkItem {
        link_id: None,
        region_id: theory.saved_region_id.clone(),
        origin: LinkOrigin::UnsavedDraftLink,
        role: heron_domain::Role::Implements,
        note: String::new(),
        label: link_pair_label(&theory.label, &code.label),
        theory: TheoryAnchorView {
            path: theory.path.clone(),
            heading: theory.heading.clone(),
            quote: theory.quote.clone(),
        },
        code: code.view(),
    }
}

/// A saved link the user currently has selected.
pub(in crate::app) fn saved_link_item(link: &Link) -> LinkItem {
    let code = CodeAnchorView {
        path: link.code.path.clone(),
        symbol: link.code.symbol.clone(),
        language: link.code.language.clone(),
        start: Some(link.code.start),
        end: Some(link.code.end),
        start_column: link.code.start_column,
        end_column: link.code.end_column,
        snippet: link.code.snippet.clone(),
        hash: link.code.hash.clone(),
    };
    let theory_label = theory_item_label(
        &link.theory.heading,
        None,
        Some(link.theory.quote.text.as_str()),
    );
    LinkItem {
        link_id: Some(link.id.clone()),
        region_id: link.region_id.clone(),
        origin: LinkOrigin::SelectedLink,
        role: link.role,
        note: link.note.clone(),
        label: link_pair_label(&theory_label, &code.label()),
        theory: theory_anchor_view(&link.theory),
        code,
    }
}

/// Short Chinese tag for a paper-side item, used by the review card.
pub(in crate::app) fn theory_origin_label(origin: TheoryOrigin) -> &'static str {
    match origin {
        TheoryOrigin::UnsavedDraft => "未保存框选",
        TheoryOrigin::UnsavedParameterDraft => "未保存参数框",
        TheoryOrigin::PdfTextSelection => "PDF 文本选区",
        TheoryOrigin::SavedRegion => "已保存区域",
    }
}

/// Short Chinese tag for a code-side item, used by the review card.
pub(in crate::app) fn code_origin_label(origin: CodeOrigin) -> &'static str {
    match origin {
        CodeOrigin::EditorSelection => "编辑器选区",
        CodeOrigin::GutterLines => "行号选区",
        CodeOrigin::SavedCodeBlock => "已保存代码块",
    }
}

/// Short Chinese tag for a saved/unsaved link, used by the review card.
pub(in crate::app) fn link_origin_label(origin: LinkOrigin) -> &'static str {
    match origin {
        LinkOrigin::UnsavedDraftLink => "未保存关联",
        LinkOrigin::SelectedLink => "已保存关联",
    }
}

fn region_label(registry: &LinksFile, region_id: &str) -> String {
    registry
        .regions
        .iter()
        .find(|region| region.id == region_id)
        .map(|region| region.label.clone())
        .filter(|label| !label.trim().is_empty())
        .unwrap_or_else(|| "region".to_string())
}

/// A saved frame link, with region labels rather than quotes or code.
pub(in crate::app) fn frame_link_item(link: &FrameLink, registry: &LinksFile) -> FrameLinkItem {
    let from_label = region_label(registry, &link.from_region_id);
    let to_label = region_label(registry, &link.to_region_id);
    FrameLinkItem {
        id: Some(link.id.clone()),
        from_region_id: link.from_region_id.clone(),
        to_region_id: link.to_region_id.clone(),
        from_port: link.from_port.clone(),
        to_port: link.to_port.clone(),
        label: link_pair_label(&from_label, &to_label),
        from_label,
        to_label,
    }
}

mod selection;

#[cfg(test)]
mod tests;
