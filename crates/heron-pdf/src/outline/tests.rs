use super::*;
use std::fmt::Write;
use std::fs;
use std::path::Path;

fn fixture(catalog: &str, extra: &[&str]) -> Vec<u8> {
    let mut pdf = String::from("%PDF-1.7\n");
    let mut offsets = Vec::new();
    let root = format!("<< /Type /Catalog /Pages 2 0 R {catalog} >>");
    for object in [
        root.as_str(),
        "<< /Type /Pages /Count 2 /Kids [4 0 R 3 0 R] /MediaBox [0 0 100 100] >>",
        "<< /Type /Page /Parent 2 0 R >>",
        "<< /Type /Page /Parent 2 0 R >>",
    ]
    .into_iter()
    .chain(extra.iter().copied())
    {
        offsets.push(pdf.len());
        writeln!(pdf, "{} 0 obj\n{object}\nendobj", offsets.len()).unwrap();
    }
    let start = pdf.len();
    let size = offsets.len() + 1;
    writeln!(pdf, "xref\n0 {size}\n0000000000 65535 f ").unwrap();
    for offset in offsets {
        writeln!(pdf, "{offset:010} 00000 n ").unwrap();
    }
    writeln!(
        pdf,
        "trailer\n<< /Root 1 0 R /Size {size} >>\nstartxref\n{start}\n%%EOF"
    )
    .unwrap();
    pdf.into_bytes()
}

#[test]
fn digest_and_outline_share_the_open_document_after_disk_replacement() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("paper.pdf");
    let original = fixture(
        "/Outlines << /First 5 0 R >>",
        &["<< /Dest [3 0 R /Fit] >>"],
    );
    fs::write(&path, &original).unwrap();
    let document = PdfDocument::open(&path).unwrap();
    fs::write(&path, fixture("", &[])).unwrap();
    assert_eq!(document.source_bytes(), original);
    let outline = document.outline().unwrap();
    assert_eq!(outline.entries[0].title, "未命名书签");
    assert_eq!(outline.entries[0].page_index, Some(1));
    assert_eq!(
        PdfDocument::open(path).unwrap().outline().unwrap(),
        PdfOutline::default()
    );
}

#[test]
fn named_destinations_resolve_in_tree_order_and_only_inside_this_paper() {
    let bytes = fixture(
        "/Outlines << /First 5 0 R >> /Names << /Dests 10 0 R >> /Dests << /legacy [0 /Fit] /child [4 0 R /Fit] >>",
        &[
            "<< /Title <FEFF4E2DD83DDE00> /Dest /legacy /First 6 0 R /Next 8 0 R >>",
            "<< /Title (Link) /A << /S /URI /URI (https://example.org) >> /First 7 0 R >>",
            "<< /Title ( Child ) /A 12 0 R >>",
            "<< /Title (Remote) /A << /S /GoToR /F (other.pdf) /D [1 /Fit] >> /Next 9 0 R >>",
            "<< /Title (Missing) /Dest (unknown) >>",
            "<< /Kids [11 0 R] >>",
            "<< /Names [(child) 13 0 R] >>",
            "<< /S /GoTo /D (child) >>",
            "<< /D [3 0 R /XYZ null null null] >>",
        ],
    );
    let outline = PdfDocument::from_bytes(bytes).unwrap().outline().unwrap();
    assert!(!outline.truncated);
    let rows: Vec<_> = outline
        .entries
        .iter()
        .map(|entry| (entry.title.as_str(), entry.depth, entry.page_index))
        .collect();
    assert_eq!(
        rows,
        [
            ("中😀", 0, Some(0)),
            ("Child", 1, Some(1)),
            ("Missing", 0, None)
        ]
    );
}

#[test]
fn cycles_and_bad_destinations_cannot_jump_to_the_wrong_page() {
    let bytes = fixture(
        "/Outlines << /First 5 0 R >> /Names << /Dests 9 0 R >>",
        &[
            "<< /Dest [3 1 R /Fit] /Next 6 0 R >>",
            "<< /Dest [2 /Fit] /Next 7 0 R >>",
            "<< /Dest [0.5 /Fit] /Next 8 0 R >>",
            "<< /Dest (loop) /Next 5 0 R >>",
            "<< /Kids [9 0 R] >>",
        ],
    );
    let outline = PdfDocument::from_bytes(bytes).unwrap().outline().unwrap();
    assert!(outline.truncated);
    assert_eq!(outline.entries.len(), 4);
    assert!(outline
        .entries
        .iter()
        .all(|entry| entry.page_index.is_none()));
}

#[test]
fn nested_groups_have_a_physical_depth_limit_and_bounded_titles() {
    let long_title = "x".repeat(title::MAX_CHARS + 1);
    let nodes: Vec<_> = (0..=MAX_DEPTH)
        .map(|index| {
            format!(
                "<< /Title ({long_title}) /Dest [1 /Fit] /First {} 0 R >>",
                index + 6
            )
        })
        .collect();
    let references: Vec<_> = nodes.iter().map(String::as_str).collect();
    let bytes = fixture("/Outlines << /First 5 0 R >>", &references);
    let outline = PdfDocument::from_bytes(bytes).unwrap().outline().unwrap();
    assert!(outline.truncated);
    assert_eq!(outline.entries.len(), MAX_DEPTH);
    assert!(outline
        .entries
        .iter()
        .all(|entry| entry.title.chars().count() == title::MAX_CHARS));
}

#[test]
fn missing_and_duplicate_named_destinations_stay_disabled() {
    let bytes = fixture(
        "/Outlines << /First 5 0 R >> /Names << /Dests << /Names [(same) [0 /Fit] (same) [1 /Fit]] >> >>",
        &[
            "<< /Dest (same) /Next 6 0 R >>",
            "<< /Dest 99 0 R /Next 7 0 R >>",
            "<< /A << /S /JavaScript /JS (ignored) >> >>",
        ],
    );
    let outline = PdfDocument::from_bytes(bytes).unwrap().outline().unwrap();
    assert_eq!(outline.entries.len(), 2);
    assert!(outline.entries.iter().all(|row| row.page_index.is_none()));
}

#[test]
fn title_decoding_handles_pdfdocencoding_utf8_and_single_line_display() {
    let mut truncated = false;
    assert_eq!(title::decode(b"A\x80\rB\xa0", &mut truncated), "A• B€");
    assert_eq!(
        title::decode("\u{feff}论文\u{202e}目录".as_bytes(), &mut truncated),
        "论文目录"
    );
    assert!(!truncated);
}

#[test]
fn flash_attention_matches_the_pdfjs_outline() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/flash-attention/papers/flash-attention.pdf");
    let outline = PdfDocument::open(path).unwrap().outline().unwrap();
    assert!(!outline.truncated);
    assert_eq!(outline.entries.len(), 31);
    assert!(outline
        .entries
        .iter()
        .all(|entry| entry.page_index.is_some()));
    let section = &outline.entries[3];
    assert_eq!(section.title, "2.2 Standard Attention Implementation");
    assert_eq!(section.depth, 1);
    assert_eq!(section.page_index, Some(3));
}
