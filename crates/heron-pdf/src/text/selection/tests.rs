use super::*;
use crate::text::{normalize_ligatures, normalize_quote};
use crate::{NormalizedRect, PdfDocument};
use std::path::Path;

fn point(left: f32, top: f32) -> NormalizedPoint {
    NormalizedPoint { x: left, y: top }
}

fn run(text: &str, left: f32, top: f32) -> TextRun {
    TextRun {
        text: text.into(),
        rect: NormalizedRect {
            x: left,
            y: top,
            width: 0.02,
            height: 0.02,
        },
    }
}

fn select(page: &PageText, start: NormalizedPoint, end: NormalizedPoint) -> TextMatch {
    let anchor = page.selection_anchor(start).unwrap();
    page.selection(page.selection_range(anchor, end).unwrap())
        .unwrap()
}

#[test]
fn selects_in_document_order_across_lines_in_both_directions() {
    let page = PageText::new(vec![
        run("前", 0.08, 0.1),
        run("中", 0.1, 0.1),
        run("文", 0.12, 0.1),
        run(" ", 0.14, 0.1),
        run("A", 0.16, 0.1),
        run("B", 0.1, 0.2),
        run("后", 0.12, 0.2),
    ]);
    let start = point(0.11, 0.11);
    let end = point(0.11, 0.21);
    let forward = select(&page, start, end);
    assert_eq!(forward, select(&page, end, start));
    assert_eq!(forward.text, "中文 A\nB");
    assert_eq!(forward.rects.len(), 2);
    assert_eq!(forward.rects[0].x, 0.1);
    assert_eq!(forward.rects[1].x, 0.1);
    assert!(forward.rects[1].right() <= 0.121);
}

#[test]
fn joins_only_nearby_ink_and_does_not_snap_across_a_column_gutter() {
    let page = PageText::new(vec![
        run("A", 0.1, 0.3),
        run("B", 0.125, 0.3),
        run(" ", 0.4, 0.3),
        run("C", 0.7, 0.3),
    ]);
    let start = point(0.11, 0.31);
    assert_eq!(select(&page, start, point(0.148, 0.31)).text, "A B");
    assert!(page.selection_anchor(point(0.148, 0.31)).is_none());
    assert!(page.selection_range(0, point(0.41, 0.31)).is_none());
    let across = select(&page, start, point(0.71, 0.31));
    assert_eq!(across.text, page.text());
    assert_eq!(across.rects.len(), 2);
    assert!(across.rects[0].right() < 0.15 && across.rects[1].x == 0.7);
}

#[test]
fn one_ligature_is_indivisible_including_both_edges() {
    let page = PageText::new(vec![run(&normalize_ligatures("\u{fb03}"), 0.1, 0.2)]);
    let rect = page.runs()[0].rect;
    let left = point(rect.x, rect.y);
    let right = point(rect.right(), rect.bottom());
    for (start, end) in [(left, right), (right, left), (left, left)] {
        let selected = select(&page, start, end);
        assert_eq!(selected.text, "ffi");
        assert_eq!(selected.rects, [rect]);
    }
}

#[test]
fn rejects_empty_pages_whitespace_and_invalid_geometry() {
    let mut flat = run("x", 0.1, 0.1);
    flat.rect.width = 0.;
    let mut invalid = run("y", 0.1, 0.1);
    invalid.rect.height = f32::NAN;
    for page in [
        PageText::new(vec![]),
        PageText::new(vec![run(" ", 0.1, 0.1), flat, invalid]),
    ] {
        assert!(!page.has_selectable_text());
        assert!(page.selection_anchor(point(0.11, 0.11)).is_none());
        assert!(page.selection(0..1).is_none());
    }
    let page = PageText::new(vec![run("x", 0.1, 0.1)]);
    assert!(page.has_selectable_text());
    assert!(page.selection(0..0).is_none());
    assert!(page.selection(0..2).is_none());
    assert!(page.selection_range(1, point(0.11, 0.11)).is_none());
    for invalid in [point(f32::NAN, 0.1), point(0.1, 1.1), point(-0.1, 0.)] {
        assert!(page.selection_anchor(invalid).is_none());
        assert!(page.selection_range(0, invalid).is_none());
    }
}

#[test]
fn flash_attention_title_matches_in_both_directions() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/flash-attention/papers/flash-attention.pdf");
    let page = PdfDocument::open(path).unwrap().page_text(0).unwrap();
    let title = "FlashAttention: Fast and Memory-Efficient Exact Attention\nwith IO-Awareness";
    let normalized = normalize_quote(title);
    assert!(page.normalized.starts_with(&normalized));
    let center = |byte: usize| {
        let rect = page.runs()[page.owners[byte]].rect;
        point(rect.x + rect.width * 0.5, rect.center_y())
    };
    let start = center(0);
    let end = center(normalized.len() - 1);
    let selected = select(&page, start, end);
    assert_eq!(selected.text, title);
    assert_eq!(selected, select(&page, end, start));
    assert!(selected.rects.len() >= 2);
}
