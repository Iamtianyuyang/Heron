use std::fs;
use std::path::Path;

use heron_markdown::{
    Alignment, Element, LinkTarget, MarkdownDocument, MarkdownError, MarkdownEvent,
    MAX_SOURCE_BYTES,
};

fn fixture(name: &str) -> String {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    fs::read_to_string(
        root.join("frontend/tests/fixtures/docs-project/theory")
            .join(name),
    )
    .unwrap()
}

#[test]
fn parses_chinese_math_tables_and_source_ranges() {
    let document = MarkdownDocument::parse(fixture("zh.md")).unwrap();
    assert!(!document.events().is_empty());
    assert!(document.source().contains("中文"));
    let display_math = document
        .events()
        .iter()
        .filter(|item| matches!(item.event, MarkdownEvent::Math { display: true, .. }))
        .count();
    assert!(display_math >= 3);
    assert!(document.events().iter().any(|item| matches!(
        item.event,
        MarkdownEvent::Start(Element::Table(ref alignments))
            if alignments == &vec![Alignment::None, Alignment::None, Alignment::None]
    )));
    for item in document.events() {
        assert!(item.range.end <= document.source().len());
        assert!(document.source().get(item.range.clone()).is_some());
    }
    let plain = document.plain_text();
    assert!(plain.contains("扩散"));
    assert!(plain.contains("\\beta"));
}

#[test]
fn keeps_raw_html_and_dangerous_links_inert() {
    let document = MarkdownDocument::parse(fixture("security.md")).unwrap();
    assert!(document.events().iter().any(|item| matches!(
        item.event,
        MarkdownEvent::Html { ref text, .. } if text.contains("<script>")
    )));
    assert!(document.events().iter().any(|item| matches!(
        item.event,
        MarkdownEvent::Start(Element::Link {
            target: LinkTarget::Invalid(ref target),
            ..
        }) if target.to_ascii_lowercase().starts_with("javascript:")
    )));
    assert!(!document
        .events()
        .iter()
        .any(|item| matches!(item.event, MarkdownEvent::Math { ref text, .. } if text.contains("<script>"))));
}

#[test]
fn link_targets_are_classified_before_ui_use() {
    assert_eq!(
        LinkTarget::parse("https://example.com/a"),
        LinkTarget::External("https://example.com/a".into())
    );
    assert_eq!(
        LinkTarget::parse("papers/flash-attention.pdf#page=2"),
        LinkTarget::Project("papers/flash-attention.pdf#page=2".into())
    );
    assert_eq!(
        LinkTarget::parse("#section-1"),
        LinkTarget::Anchor("#section-1".into())
    );
    for unsafe_target in [
        "javascript:alert(1)",
        "data:text/html,<script>",
        "../outside.md",
        "/absolute/path",
        "C:\\Windows\\system.ini",
    ] {
        assert!(
            !LinkTarget::parse(unsafe_target).is_openable(),
            "{unsafe_target}"
        );
    }
}

#[test]
fn locates_quotes_across_inline_formatting_and_occurrences() {
    let document = MarkdownDocument::parse(
        "Predict **noise** from *signal*.\n\nPredict **noise** from *signal*.\n",
    )
    .unwrap();
    let first = document.locate_quote("predict noise from signal").unwrap();
    let second = document
        .locate_occurrence("predict noise from signal", 1)
        .unwrap();
    assert_eq!(first.ranges.len(), 4);
    assert!(first.ranges[0].end < second.ranges[0].start);
    for range in first.ranges.iter().chain(second.ranges.iter()) {
        assert!(document.source().get(range.clone()).is_some());
    }
    assert!(document
        .locate_occurrence("predict noise from signal", 2)
        .is_none());
}

#[test]
fn rejects_oversized_deep_and_event_explosive_documents() {
    let oversized = "a".repeat(MAX_SOURCE_BYTES + 1);
    assert!(matches!(
        MarkdownDocument::parse(oversized),
        Err(MarkdownError::TooLarge { .. })
    ));
    let deep = format!("{}x", "> ".repeat(70));
    assert!(matches!(
        MarkdownDocument::parse(deep),
        Err(MarkdownError::TooDeep)
    ));
    let many = "a\n\n".repeat(70_000);
    assert!(matches!(
        MarkdownDocument::parse(many),
        Err(MarkdownError::TooManyEvents)
    ));
}

#[test]
fn parses_all_legacy_document_fixtures() {
    for name in [
        "broken-math.md",
        "long-form.md",
        "missing-links.md",
        "security.md",
        "zh.md",
    ] {
        let document = MarkdownDocument::parse(fixture(name)).unwrap();
        assert!(!document.events().is_empty(), "{name}");
        assert!(!document.plain_text().is_empty(), "{name}");
    }
}
