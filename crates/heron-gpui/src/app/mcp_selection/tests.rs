use super::*;
use heron_domain::TheoryOrigin;
use heron_domain::{Review, Role, Source, TheoryRange};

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
        kind: heron_domain::RegionKind::Other,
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
