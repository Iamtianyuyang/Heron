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

mod labels;
mod types;
pub use labels::*;
pub use types::*;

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
