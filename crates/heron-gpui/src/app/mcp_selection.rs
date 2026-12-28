//! Desktop half of the read-only MCP current-selection request.
//!
//! The sampler freezes what the user is looking at at one instant and never
//! writes: no ids are minted, no registry entries are created, no file is
//! touched. Everything that leaves this module is a
//! [`CurrentSelectionSnapshot`], and only the user's explicit share turns it
//! into a channel row.

use heron_domain::links::{
    CodeAnchor, FrameLink, Link, LinksFile, PageArea, QuoteAnchor, Region, TheoryAnchor,
};
use heron_domain::selection::{
    link_pair_label, theory_item_label, CodeAnchorView, CodeOrigin, CodeRangeItem,
    CurrentSelectionSnapshot, FrameLinkItem, LinkItem, LinkOrigin, QuoteView, SelectionCodeRef,
    SelectionPairing, SelectionPaperRef, TheoryAnchorView, TheoryOrigin, TheoryRangeItem,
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
    path.len() <= 1024 && heron_mcp::project::project_path_parts(path).is_some()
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

pub(in crate::app) use heron_mcp::project::{area_quote, area_rect};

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
        role: heron_domain::links::Role::Implements,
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

impl HeronApp {
    /// A direct question follows the actual text drag. A saved navigator
    /// focus can outlive it, and is only a fallback when there is no drag.
    /// A snapshot-only request retains its original includeSelected contract.
    pub(in crate::app) fn analysis_selection_snapshot(
        &self,
        include_selected: bool,
    ) -> Result<CurrentSelectionSnapshot, String> {
        let code_drag = self.reading_pair.is_some()
            && self
                .editor
                .as_ref()
                .is_some_and(|e| e.selection().start != e.selection().end);
        let mut snapshot = self.current_selection_snapshot(include_selected && !code_drag)?;
        if snapshot.theory_ranges.is_empty() && !snapshot.code_ranges.is_empty() {
            snapshot.paper = None;
            snapshot.has_selected_saved_items = false;
        }
        Ok(snapshot)
    }

    /// Freeze the current unsaved selection. `include_selected` additionally
    /// expands the saved region / link / frame link the user has selected.
    pub(in crate::app) fn current_selection_snapshot(
        &self,
        include_selected: bool,
    ) -> Result<CurrentSelectionSnapshot, String> {
        if self.center_view != super::CenterView::Document || self.canvas.active {
            return Err("请回到「文档」中的论文或源码，再读取选区。".into());
        }
        let session = self
            .session
            .as_ref()
            .ok_or_else(|| "项目尚未打开，无法读取当前框选。".to_string())?;
        let mut snapshot =
            CurrentSelectionSnapshot::empty(now_ms(), session.state().registry_revision);
        let document = self.document.as_ref();
        let pdf = document.and_then(|document| document.pdf.as_ref());
        let page = pdf.map(|pdf| pdf.current_page as u32 + 1);
        if let Some(document) = document {
            if !safely_relative_path(&document.path) {
                return Err("当前论文路径不在可分享范围内。".into());
            }
            snapshot.paper = Some(SelectionPaperRef {
                path: document.path.clone(),
                pdf_digest: document.pdf_digest.clone(),
                page,
            });
        }
        let page_text = pdf.and_then(|pdf| pdf.texts.get(&pdf.current_page));
        let digest = document
            .and_then(|document| document.pdf_digest.clone())
            .filter(|_| pdf.is_some());

        // Paper side: the rectangle the user is dragging right now, and the
        // text they dragged over, if any.
        if let Some(pair) = self.reading_pair.as_ref() {
            if let Some(draft) = pair.draft_snapshot() {
                let digest = digest
                    .clone()
                    .ok_or_else(|| "请等待 PDF 校验完成后再读取当前框选。".to_string())?;
                let page = page.ok_or_else(|| "当前没有打开的 PDF 页面。".to_string())?;
                let area = PageArea {
                    page,
                    left: draft.left,
                    top: draft.top,
                    right: draft.right,
                    bottom: draft.bottom,
                    digest,
                };
                let paper = document.ok_or("请先打开论文。")?;
                let text = page_text.ok_or("论文文本层尚未就绪，请稍后重新读取。")?;
                let quote = area_quote(text, &area);
                snapshot
                    .theory_ranges
                    .push(draft_item(area, quote, draft.parameter, &paper.path));
            }
        }
        if snapshot.theory_ranges.is_empty() {
            if let (Some((rects, text)), Some(document), Some(page), Some(digest)) = (
                self.current_pdf_text_selection(),
                document,
                page,
                digest.as_ref(),
            ) {
                if let Some(item) = pdf_text_item(&rects, &text, page, digest, &document.path) {
                    snapshot.theory_ranges.push(item);
                }
            }
        }

        // A caret left by navigation (often the first line of the previous
        // match) must never masquerade as an intentional code selection.
        let mut code_anchor: Option<CodeAnchor> = None;
        if let Some(pair) = self.reading_pair.as_ref() {
            if let Some(editor) = self.editor.as_ref() {
                if safely_relative_path(&pair.path)
                    && editor.selection().start != editor.selection().end
                    && self.editor_marked_range.is_none()
                {
                    snapshot.code = Some(SelectionCodeRef {
                        path: pair.path.clone(),
                        buffer_dirty: editor.dirty(),
                        revision: editor.revision(),
                    });
                    code_anchor = super::editor::buffer_selection_anchor(editor, &pair.path);
                }
            }
        }
        if let Some(anchor) = code_anchor {
            let dirty = self.editor.as_ref().is_some_and(|editor| editor.dirty());
            snapshot
                .code_ranges
                .push(code_range(CodeOrigin::EditorSelection, anchor, dirty));
        }

        // The pair the user is about to save, expressed as a link plus indices.
        if let (Some(theory), Some(code)) = (
            snapshot.theory_ranges.first().cloned(),
            snapshot.code_ranges.first().cloned(),
        ) {
            let pairing = SelectionPairing {
                theory_index: 0,
                code_index: 0,
                label: link_pair_label(&theory.label, &code.label),
            };
            snapshot.links.push(unsaved_link_item(&theory, &code));
            snapshot.pairings.push(pairing);
        }

        let registry = &session.registry().file;
        // A new rectangle or text drag supersedes the saved focus that the
        // navigator keeps behind it. Don't disclose an unrelated old match.
        if include_selected && snapshot.theory_ranges.is_empty() {
            let visible_region = |id: &str| {
                registry
                    .regions
                    .iter()
                    .find(|r| r.id == id && !r.muted && safely_relative_path(&r.theory.path))
            };
            let link = self.selected_link.as_deref().and_then(|id| {
                registry.links.iter().find(|l| {
                    l.id == id
                        && !l.muted
                        && safely_relative_path(&l.code.path)
                        && safely_relative_path(&l.theory.path)
                })
            });
            let target = self
                .selected_region
                .as_deref()
                .or_else(|| link.and_then(|l| l.region_id.as_deref()));
            if let Some(region) = target.and_then(visible_region) {
                let mut item = saved_region_item(region);
                if let Some(area) = item.area.as_ref() {
                    if document.is_none_or(|doc| doc.path != item.path)
                        || digest.as_ref() != Some(&area.digest)
                        || page != Some(area.page)
                    {
                        return Err("选中的框与当前论文或页码不匹配。请重新定位到这个框。".into());
                    }
                    let text = page_text.ok_or("论文文本层尚未就绪，请稍后重新读取。")?;
                    item.quote = quote_view(area_quote(text, area));
                    item.start_quote = item.quote.clone();
                    item.end_quote = item.quote.clone();
                }
                if let Some(link) = link.filter(|l| {
                    l.region_id.as_deref() == Some(region.id.as_str()) && l.theory.path == item.path
                }) {
                    let mut saved = saved_link_item(link);
                    saved.theory.quote = item.quote.clone();
                    saved.label = link_pair_label(&item.label, &saved.code.label());
                    snapshot.links.push(saved);
                }
                snapshot.theory_ranges.push(item);
            }
            if let Some(frame_id) = self.selected_frame_link.as_ref() {
                if let Some(link) = registry.frame_links.iter().find(|link| {
                    link.id == *frame_id
                        && visible_region(&link.from_region_id).is_some()
                        && visible_region(&link.to_region_id).is_some()
                }) {
                    snapshot.frame_links.push(frame_link_item(link, registry));
                }
            }
            if snapshot.code_ranges.is_empty() && snapshot.links.is_empty() {
                if let Some(block) = self.selected_code_id().and_then(|id| {
                    registry
                        .code_blocks
                        .iter()
                        .find(|b| b.id == id && safely_relative_path(&b.code.path))
                }) {
                    let mut range =
                        code_range(CodeOrigin::SavedCodeBlock, block.code.clone(), false);
                    range.saved_block_id = Some(block.id.clone());
                    snapshot.code_ranges.push(range);
                }
            }
        } else if !include_selected {
            snapshot.has_selected_saved_items = self.selected_region.is_some()
                || self.selected_link.is_some()
                || self.selected_code_id().is_some()
                || self.selected_frame_link.is_some();
        }
        snapshot.refresh_empty();
        Ok(snapshot)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use heron_domain::links::{Review, Role, Source, TheoryRange};
    use heron_domain::selection::TheoryOrigin;

    fn area(page: u32) -> PageArea {
        PageArea {
            page,
            left: 100_000,
            top: 200_000,
            right: 800_000,
            bottom: 400_000,
            digest: "sha256:aa".to_string(),
        }
    }

    fn anchor() -> CodeAnchor {
        CodeAnchor {
            path: "code/sub/main.py".to_string(),
            symbol: None,
            language: None,
            start: 41,
            end: 58,
            start_column: None,
            end_column: None,
            snippet: "def q_sample():\n    pass".to_string(),
            hash: format!("sha256:{}", "a".repeat(64)),
        }
    }

    #[test]
    fn paths_follow_the_channel_rules() {
        assert!(safely_relative_path("code/sub/main.py"));
        assert!(!safely_relative_path(""));
        assert!(!safely_relative_path("/abs/main.py"));
        assert!(!safely_relative_path("code\\main.py"));
        assert!(!safely_relative_path("code//main.py"));
        assert!(!safely_relative_path("code/.hidden/main.py"));
        assert!(!safely_relative_path("code/\u{7}/main.py"));
    }

    #[test]
    fn a_draft_names_its_page_and_marks_parameter_drafts() {
        let item = draft_item(area(4), String::new(), false, "papers/x.pdf");
        assert_eq!(item.origin, TheoryOrigin::UnsavedDraft);
        assert_eq!(item.label, "p.4");
        assert!(
            item.quote.text.is_empty(),
            "no text layer means an empty quote"
        );
        assert_eq!(item.start_quote, item.end_quote);
        assert_eq!(item.saved_region_id, None);

        let parameter = draft_item(area(4), "x".to_string(), true, "papers/x.pdf");
        assert_eq!(parameter.origin, TheoryOrigin::UnsavedParameterDraft);
    }

    #[test]
    fn a_text_drag_merges_into_one_bounding_box() {
        let rects = [
            NormalizedRect {
                x: 0.1,
                y: 0.2,
                width: 0.1,
                height: 0.05,
            },
            NormalizedRect {
                x: 0.3,
                y: 0.1,
                width: 0.2,
                height: 0.05,
            },
        ];
        let item = pdf_text_item(
            &rects,
            "the reverse process",
            4,
            "sha256:aa",
            "papers/x.pdf",
        )
        .expect("item");
        let area = item.area.expect("area");
        assert_eq!(area.page, 4);
        assert_eq!((area.left, area.top), (100_000, 100_000));
        assert_eq!((area.right, area.bottom), (500_000, 250_000));
        assert_eq!(item.label, "p.4");
        assert_eq!(item.quote.text, "the reverse process");
        assert_eq!(item.origin, TheoryOrigin::PdfTextSelection);
        assert!(pdf_text_item(&[], "x", 1, "sha256:aa", "a.pdf").is_none());
    }

    #[test]
    fn a_saved_region_keeps_its_own_label_and_id() {
        let region = Region {
            id: "reg_1".to_string(),
            parent_id: None,
            theory: TheoryRange {
                path: "papers/x.pdf".to_string(),
                heading: vec!["3 Method".to_string()],
                start: QuoteAnchor {
                    text: "the reverse process".to_string(),
                    prefix: String::new(),
                    suffix: String::new(),
                    ordinal: 0,
                    hash: String::new(),
                },
                end: QuoteAnchor {
                    text: "the reverse process".to_string(),
                    prefix: String::new(),
                    suffix: String::new(),
                    ordinal: 0,
                    hash: String::new(),
                },
                area: Some(area(4)),
            },
            kind: heron_domain::links::RegionKind::Other,
            label: "反向过程".to_string(),
            summary: String::new(),
            source: Source::User,
            review: Review::Confirmed,
            muted: false,
            color: None,
            created_at: String::new(),
            updated_at: String::new(),
        };
        let item = saved_region_item(&region);
        assert_eq!(item.origin, TheoryOrigin::SavedRegion);
        assert_eq!(item.label, "反向过程");
        assert_eq!(item.saved_region_id.as_deref(), Some("reg_1"));
        assert_eq!(item.heading, vec!["3 Method".to_string()]);
    }

    #[test]
    fn a_template_label_falls_back_to_the_page() {
        let item = draft_item(area(7), String::new(), false, "papers/x.pdf");
        assert_eq!(item.label, "p.7");
        let heading_item = pdf_text_item(
            &[NormalizedRect {
                x: 0.,
                y: 0.,
                width: 1.,
                height: 1.,
            }],
            "x",
            2,
            "sha256:aa",
            "papers/x.pdf",
        )
        .expect("item");
        assert_eq!(heading_item.label, "p.2");
    }

    #[test]
    fn a_code_range_labels_its_lines_and_flags_a_dirty_buffer() {
        let item = code_range(CodeOrigin::EditorSelection, anchor(), true);
        assert_eq!(item.label, "main.py:41-58");
        assert!(item.buffer_dirty);
        assert_eq!(item.end, Some(58));
        assert_eq!(item.unresolved_reason, None);
        assert!(item.hash.starts_with("sha256:"));
    }

    #[test]
    fn the_unsaved_pair_becomes_one_link_with_one_pairing() {
        let theory = draft_item(
            area(4),
            "the reverse process".to_string(),
            false,
            "papers/x.pdf",
        );
        let code = code_range(CodeOrigin::EditorSelection, anchor(), false);
        let link = unsaved_link_item(&theory, &code);
        assert_eq!(link.origin, LinkOrigin::UnsavedDraftLink);
        assert_eq!(link.link_id, None);
        assert_eq!(link.label, "p.4 → main.py:41-58");
        assert_eq!(link.code.path, "code/sub/main.py");
        let pairing = SelectionPairing {
            theory_index: 0,
            code_index: 0,
            label: link.label.clone(),
        };
        assert_eq!(pairing.theory_index, 0);
    }

    #[test]
    fn every_origin_has_a_chinese_tag() {
        assert_eq!(
            theory_origin_label(TheoryOrigin::UnsavedDraft),
            "未保存框选"
        );
        assert_eq!(
            theory_origin_label(TheoryOrigin::UnsavedParameterDraft),
            "未保存参数框"
        );
        assert_eq!(
            theory_origin_label(TheoryOrigin::PdfTextSelection),
            "PDF 文本选区"
        );
        assert_eq!(theory_origin_label(TheoryOrigin::SavedRegion), "已保存区域");
        assert_eq!(code_origin_label(CodeOrigin::EditorSelection), "编辑器选区");
        assert_eq!(code_origin_label(CodeOrigin::GutterLines), "行号选区");
        assert_eq!(
            code_origin_label(CodeOrigin::SavedCodeBlock),
            "已保存代码块"
        );
    }

    #[test]
    fn a_frame_link_falls_back_to_the_region_placeholder() {
        let registry = LinksFile {
            schema: 1,
            regions: Vec::new(),
            code_blocks: Vec::new(),
            links: Vec::new(),
            evidence: Vec::new(),
            frame_ports: Vec::new(),
            port_bindings: Vec::new(),
            frame_links: Vec::new(),
        };
        let link = FrameLink {
            id: "frm_1".to_string(),
            from_region_id: "reg_a".to_string(),
            to_region_id: "reg_b".to_string(),
            from_port: None,
            to_port: None,
            color: None,
            created_at: String::new(),
            updated_at: String::new(),
        };
        let item = frame_link_item(&link, &registry);
        assert_eq!(item.id.as_deref(), Some("frm_1"));
        assert_eq!(item.from_label, "region");
        assert_eq!(item.to_label, "region");
        assert_eq!(item.label, "region → region");
    }

    #[test]
    fn a_saved_link_keeps_its_id_role_and_note() {
        let link = Link {
            id: "lnk_1".to_string(),
            region_id: Some("reg_1".to_string()),
            role: Role::Validates,
            theory: TheoryAnchor {
                path: "papers/x.pdf".to_string(),
                heading: vec![],
                quote: QuoteAnchor {
                    text: "the reverse process".to_string(),
                    prefix: String::new(),
                    suffix: String::new(),
                    ordinal: 0,
                    hash: String::new(),
                },
            },
            code: anchor(),
            note: "对应用".to_string(),
            source: Source::User,
            review: Review::Confirmed,
            muted: false,
            created_at: String::new(),
            updated_at: String::new(),
        };
        let item = saved_link_item(&link);
        assert_eq!(item.origin, LinkOrigin::SelectedLink);
        assert_eq!(item.link_id.as_deref(), Some("lnk_1"));
        assert_eq!(item.region_id.as_deref(), Some("reg_1"));
        assert_eq!(item.role, Role::Validates);
        assert_eq!(item.note, "对应用");
        assert!(item.label.ends_with("main.py:41-58"));
    }
}
