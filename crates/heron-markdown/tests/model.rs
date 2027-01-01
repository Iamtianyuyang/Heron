use std::fs;
use std::path::PathBuf;

use heron_markdown::{
    Alignment, Block, BlockKind, HeadingLevel, InlineSpan, InlineSpanKind, LinkTarget, LinkUsage,
    MarkdownModel, MathDiagnosticKind, MathNode, MathStyle,
};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn fixture(name: &str) -> String {
    fs::read_to_string(root().join("tests/fixtures/docs-project/theory").join(name)).unwrap()
}

fn assert_block_ranges(blocks: &[Block], source_len: usize) {
    for block in blocks {
        assert!(block.range.start <= block.range.end);
        assert!(block.range.end <= source_len, "{:?}", block.range);
        match &block.kind {
            BlockKind::Heading { inlines, .. } | BlockKind::Paragraph { inlines } => {
                assert_inline_ranges(inlines, source_len);
            }
            BlockKind::BlockQuote { blocks, .. } | BlockKind::FootnoteDefinition { blocks, .. } => {
                assert_block_ranges(blocks, source_len);
            }
            BlockKind::List { items, .. } => {
                for item in items {
                    assert!(item.range.end <= source_len);
                    assert_block_ranges(&item.blocks, source_len);
                }
            }
            BlockKind::DefinitionList { entries } => {
                for entry in entries {
                    assert!(entry.term_range.end <= source_len);
                    assert_inline_ranges(&entry.term, source_len);
                    for definition in &entry.definitions {
                        assert!(definition.range.end <= source_len);
                        assert_block_ranges(&definition.blocks, source_len);
                    }
                }
            }
            BlockKind::Table { header, rows, .. } => {
                for cell in header.iter().chain(rows.iter().flatten()) {
                    assert!(cell.range.end <= source_len);
                    assert_inline_ranges(&cell.inlines, source_len);
                }
            }
            _ => {}
        }
    }
}

fn assert_inline_ranges(spans: &[InlineSpan], source_len: usize) {
    for span in spans {
        assert!(span.range.start <= span.range.end);
        assert!(span.range.end <= source_len);
        match &span.kind {
            InlineSpanKind::Emphasis(children)
            | InlineSpanKind::Strong(children)
            | InlineSpanKind::Strikethrough(children)
            | InlineSpanKind::Superscript(children)
            | InlineSpanKind::Subscript(children) => assert_inline_ranges(children, source_len),
            InlineSpanKind::Link { children, .. } => assert_inline_ranges(children, source_len),
            InlineSpanKind::Image { alt, .. } => assert_inline_ranges(alt, source_len),
            _ => {}
        }
    }
}

#[test]
fn structured_blocks_cover_lists_tasks_quotes_tables_definitions_footnotes_and_math() {
    let source = r#"---
title: Demo
---

# Heading

- [x] task
  - [ ] nested

> quote

Term
: definition

| A | B |
| :- | -: |
| 1 | 2 |

Footnote[^a].

[^a]: note

---

```rust
fn main() {}
```

<script>alert("inert")</script>

$$
\frac{\sqrt{\bar\alpha_t}}{1-\bar\alpha_t}
$$
"#;
    let model = MarkdownModel::parse(source).unwrap();
    assert_eq!(model.source(), source);
    assert!(!model.blocks().is_empty());
    assert_block_ranges(model.blocks(), source.len());

    assert!(matches!(
        &model.blocks()[0].kind,
        BlockKind::Metadata { source, .. } if source.contains("title: Demo")
    ));
    assert!(matches!(
        &model.blocks()[1].kind,
        BlockKind::Heading {
            level: HeadingLevel::H1,
            id: Some(id),
            ..
        } if id == "heading"
    ));

    let task_list = model
        .blocks()
        .iter()
        .find_map(|block| match &block.kind {
            BlockKind::List { items, .. }
                if items.first().and_then(|item| item.task) == Some(true) =>
            {
                Some(items)
            }
            _ => None,
        })
        .unwrap();
    assert_eq!(task_list.len(), 1);
    assert_eq!(task_list[0].task, Some(true));
    assert!(matches!(
        &task_list[0].blocks.last().unwrap().kind,
        BlockKind::List { items, .. } if items.len() == 1 && items[0].task == Some(false)
    ));

    assert!(model.blocks().iter().any(|block| matches!(
        &block.kind,
        BlockKind::BlockQuote { blocks, .. }
            if blocks.len() == 1 && blocks[0].plain_text() == "quote"
    )));
    assert!(model.blocks().iter().any(|block| matches!(
        &block.kind,
        BlockKind::DefinitionList { entries }
            if entries.len() == 1
                && entries[0].term.iter().map(InlineSpan::plain_text).collect::<String>() == "Term"
                && entries[0].definitions.len() == 1
                && entries[0].definitions[0].blocks[0].plain_text() == "definition"
    )));
    assert!(model.blocks().iter().any(|block| matches!(
        &block.kind,
        BlockKind::Table {
            alignments,
            header,
            rows,
        } if alignments == &vec![Alignment::Left, Alignment::Right]
            && header.iter().map(|cell| cell.plain_text()).collect::<Vec<_>>() == vec!["A", "B"]
            && rows.len() == 1
            && rows[0].iter().map(|cell| cell.plain_text()).collect::<Vec<_>>() == vec!["1", "2"]
    )));
    assert!(model.blocks().iter().any(|block| matches!(
        &block.kind,
        BlockKind::FootnoteDefinition { label, blocks }
            if label == "a" && blocks[0].plain_text() == "note"
    )));
    assert!(model
        .blocks()
        .iter()
        .any(|block| matches!(block.kind, BlockKind::Rule)));
    assert!(model.blocks().iter().any(|block| matches!(
        &block.kind,
        BlockKind::CodeBlock {
            language: Some(language),
            text,
            ..
        } if language == "rust" && text.contains("fn main()")
    )));
    assert!(model.blocks().iter().any(|block| matches!(
        &block.kind,
        BlockKind::HtmlBlock { text } if block.kind.is_inert_html() && text.contains("<script>")
    )));
    let math = model
        .blocks()
        .iter()
        .find_map(|block| match &block.kind {
            BlockKind::MathBlock { formula } => Some(formula),
            _ => None,
        })
        .unwrap();
    assert!(math.display);
    assert!(math.is_valid(), "{:?}", math.diagnostics);
    assert!(math.fallback_text.contains('√'));
    assert!(math.fallback_text.contains('α'));
    assert!(math.layout.nodes.iter().any(|node| matches!(
        node,
        MathNode::Fraction { numerator, .. }
            if numerator.iter().any(|node| matches!(node, MathNode::Sqrt { .. }))
    )));
    assert!(!model.plain_text().contains("扩散"));
    assert!(model.plain_text().contains("task"));
    assert!(model.plain_text().contains("<script>"));
}

#[test]
fn heading_outline_matches_legacy_slug_contract() {
    let fixture_path = root().join("tests/fixtures/reference-contract.json");
    let contract: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(fixture_path).unwrap()).unwrap();
    for case in contract["heading_slugs"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let markdown = case["markdown"].as_str().unwrap();
        let expected = case["slugs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|value| value.as_str().unwrap().to_string())
            .collect::<Vec<_>>();
        let model = MarkdownModel::parse(markdown).unwrap();
        let ids = model
            .headings()
            .iter()
            .filter_map(|heading| heading.id.clone())
            .collect::<Vec<_>>();
        assert_eq!(ids, expected, "{name}");
    }
    assert_eq!(heron_markdown::slugify_heading("A, B & C"), "a-b--c");
    assert_eq!(
        heron_markdown::slugify_heading("扩散模型理论笔记"),
        "扩散模型理论笔记"
    );
}

#[test]
fn links_resolve_relative_to_document_while_unsafe_targets_stay_inert() {
    let missing =
        MarkdownModel::parse_for_path(fixture("missing-links.md"), "theory/missing-links.md")
            .unwrap();
    let targets = missing
        .links()
        .iter()
        .map(|link| link.target.clone())
        .collect::<Vec<_>>();
    assert_eq!(
        targets[0],
        LinkTarget::Project("code/demo.py#L10-L12".into())
    );
    assert_eq!(
        targets[1],
        LinkTarget::Project("code/absent.py#L4-L6".into())
    );
    assert_eq!(
        targets[2],
        LinkTarget::Project("theory/absent.md#missing-anchor".into())
    );
    assert!(matches!(targets[3], LinkTarget::Invalid(_)));
    assert!(targets[0].is_openable());
    assert!(!targets[3].is_openable());

    let zh = MarkdownModel::parse_for_path(fixture("zh.md"), "theory/zh.md").unwrap();
    assert!(zh.links().iter().any(|link| {
        link.target == LinkTarget::Project("code/demo.py#L6-L7".into())
            && link.usage == LinkUsage::Link
    }));
    assert!(zh.links().iter().any(|link| {
        link.target == LinkTarget::Project("theory/long-form.md#training-objective".into())
    }));
    assert!(zh.links().iter().any(|link| {
        matches!(&link.target, LinkTarget::External(href) if href == "https://arxiv.org/abs/2006.11239")
    }));
    assert!(zh
        .links()
        .iter()
        .any(|link| link.target == LinkTarget::Anchor("#前向过程".into())));

    let security =
        MarkdownModel::parse_for_path(fixture("security.md"), "theory/security.md").unwrap();
    assert!(security.links().iter().any(|link| {
        matches!(&link.target, LinkTarget::Invalid(raw) if raw.to_ascii_lowercase().contains("javascript:"))
    }));
    let html_blocks = security
        .blocks()
        .iter()
        .filter_map(|block| match &block.kind {
            BlockKind::HtmlBlock { text } => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert!(html_blocks.iter().any(|text| text.contains("<script>")));
    assert!(html_blocks.iter().any(|text| text.contains("<img")));
    assert!(html_blocks.iter().any(|text| text.contains("<iframe")));
    assert!(security
        .blocks()
        .iter()
        .filter(|block| matches!(block.kind, BlockKind::HtmlBlock { .. }))
        .all(|block| block.kind.is_inert_html()));
    let inline_security =
        MarkdownModel::parse_for_path("Text <span>raw</span> [bad](javascript:alert(1))", "a.md")
            .unwrap();
    let inline_html = match &inline_security.blocks()[0].kind {
        BlockKind::Paragraph { inlines } => inlines
            .iter()
            .filter(|span| matches!(span.kind, InlineSpanKind::RawHtml { .. }))
            .collect::<Vec<_>>(),
        other => panic!("expected paragraph, got {other:?}"),
    };
    assert!(!inline_html.is_empty());
    assert!(inline_html.iter().all(|span| span.is_inert()));
    assert!(!security
        .links()
        .iter()
        .any(|link| matches!(&link.target, LinkTarget::External(raw) if raw.to_ascii_lowercase().starts_with("javascript:"))));

    assert_eq!(
        LinkTarget::resolve_for_document("//example.com/paper", "theory/a.md"),
        LinkTarget::External("//example.com/paper".into())
    );
    assert_eq!(
        LinkTarget::parse("//example.com/paper")
            .external_href()
            .as_deref(),
        Some("https://example.com/paper")
    );
    assert!(matches!(
        LinkTarget::resolve_for_document("/absolute/path", "theory/a.md"),
        LinkTarget::Invalid(_)
    ));
    assert!(matches!(
        LinkTarget::resolve_for_document("%2e%2e/%2e%2e/outside.md", "theory/a.md"),
        LinkTarget::Invalid(_)
    ));
    assert_eq!(
        LinkTarget::resolve_for_document("papers/a%20b.pdf#page=2", "theory/a.md"),
        LinkTarget::Project("theory/papers/a b.pdf#page=2".into())
    );
}

#[test]
fn inline_model_covers_formatting_math_code_breaks_and_raw_html() {
    let source = concat!(
        "Text **bold *nested*** ~~strike~~ ^sup^ ~sub~ `code` $x^2$ ",
        "[link](target.md#sec \"T\") ![alt **img**](img.png) <span>raw</span>\n",
        "soft break  \n",
        "hard[^fn]\n",
        "\n[^fn]: footnote body\n"
    );
    let model = MarkdownModel::parse_for_path(source, "theory/a.md").unwrap();
    assert_block_ranges(model.blocks(), source.len());
    let inlines = match &model.blocks()[0].kind {
        BlockKind::Paragraph { inlines } => inlines,
        other => panic!("expected paragraph, got {other:?}"),
    };
    assert!(inlines.iter().any(|span| matches!(
        &span.kind,
        InlineSpanKind::Strong(children)
            if children.iter().any(|child| matches!(
                &child.kind,
                InlineSpanKind::Emphasis(nested)
                    if nested.iter().any(|item| matches!(&item.kind, InlineSpanKind::Text(text) if text == "nested"))
            ))
    )));
    assert!(inlines
        .iter()
        .any(|span| matches!(span.kind, InlineSpanKind::Strikethrough(_))));
    assert!(inlines
        .iter()
        .any(|span| matches!(span.kind, InlineSpanKind::Superscript(_))));
    assert!(inlines
        .iter()
        .any(|span| matches!(span.kind, InlineSpanKind::Subscript(_))));
    assert!(inlines
        .iter()
        .any(|span| matches!(&span.kind, InlineSpanKind::Code(text) if text == "code")));
    assert!(inlines.iter().any(|span| matches!(
        &span.kind,
        InlineSpanKind::Math(formula) if !formula.display && formula.is_valid()
    )));
    assert!(inlines.iter().any(|span| matches!(
        &span.kind,
        InlineSpanKind::Link { target: LinkTarget::Project(path), title, children, .. }
            if path == "theory/target.md#sec" && title == "T" && children[0].plain_text() == "link"
    )));
    assert!(inlines.iter().any(|span| matches!(
        &span.kind,
        InlineSpanKind::Image { target: LinkTarget::Project(path), alt, .. }
            if path == "theory/img.png" && alt.iter().map(InlineSpan::plain_text).collect::<String>() == "alt img"
    )));
    assert!(inlines.iter().any(|span| matches!(
        &span.kind,
        InlineSpanKind::RawHtml { text, inline: true } if text == "<span>" && span.is_inert()
    )));
    assert!(inlines
        .iter()
        .any(|span| matches!(span.kind, InlineSpanKind::SoftBreak)));
    assert!(inlines
        .iter()
        .any(|span| matches!(span.kind, InlineSpanKind::HardBreak)));
    assert!(inlines.iter().any(
        |span| matches!(&span.kind, InlineSpanKind::FootnoteReference(label) if label == "fn")
    ));
    assert_eq!(model.links().len(), 2);
    assert_eq!(model.links()[1].usage, LinkUsage::Image);
}

#[test]
fn math_native_layout_handles_structures_and_reports_unknown_commands() {
    let valid = heron_markdown::MathFormula::parse(
        r"\frac{\sqrt{\bar\alpha_t}}{1-\bar\alpha_t} + \left(\sum_{i=1}^{N} x_i\right)",
        true,
    );
    assert!(valid.is_valid(), "{:?}", valid.diagnostics);
    assert!(valid.fallback_text.contains('√'));
    assert!(valid.fallback_text.contains('∑'));
    let styled = heron_markdown::MathFormula::parse(r"\mathbb{E}_{t,x_0}\left[\|y\|\right]", false);
    assert!(styled.is_valid(), "{:?}", styled.diagnostics);
    assert!(styled.layout.nodes.iter().any(|node| matches!(
        node,
        MathNode::Script { base, .. }
            if base.iter().any(|node| matches!(
                node,
                MathNode::Styled { style: MathStyle::DoubleStruck, .. }
            ))
    )));

    let broken_fixture =
        MarkdownModel::parse_for_path(fixture("broken-math.md"), "theory/broken-math.md").unwrap();
    let math_blocks = broken_fixture
        .blocks()
        .iter()
        .filter_map(|block| match &block.kind {
            BlockKind::MathBlock { formula } => Some(formula),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(math_blocks.len(), 2);
    assert!(!math_blocks[0].is_valid());
    assert!(math_blocks[0]
        .diagnostics
        .iter()
        .any(
            |diagnostic| diagnostic.kind == MathDiagnosticKind::UnknownCommand
                && diagnostic.command.as_deref() == Some("notacommand")
        ));
    assert!(math_blocks[1].is_valid());
    assert!(math_blocks[1].fallback_text.contains("a"));
    assert!(broken_fixture.plain_text().contains("notacommand"));
    assert!(broken_fixture.plain_text().contains("a^(2)"));

    let unknown = heron_markdown::MathFormula::parse(r"\notacommand{x}", false);
    assert_eq!(unknown.diagnostics.len(), 1);
    assert!(matches!(
        unknown.layout.nodes.first(),
        Some(MathNode::Error { source, .. }) if source == r"\notacommand"
    ));
    let unbalanced = heron_markdown::MathFormula::parse(r"\frac{1}{2", true);
    assert!(unbalanced
        .diagnostics
        .iter()
        .any(|diagnostic| diagnostic.kind == MathDiagnosticKind::UnbalancedGroup));
    let missing_right = heron_markdown::MathFormula::parse(r"\left( x", true);
    assert!(missing_right
        .diagnostics
        .iter()
        .any(|diagnostic| diagnostic.kind == MathDiagnosticKind::UnbalancedDelimited));
    let empty = heron_markdown::MathFormula::parse("  ", false);
    assert!(empty
        .diagnostics
        .iter()
        .any(|diagnostic| diagnostic.kind == MathDiagnosticKind::Empty));
    let environment =
        heron_markdown::MathFormula::parse(r"\begin{tikzpicture} x \end{tikzpicture}", true);
    assert!(environment
        .diagnostics
        .iter()
        .any(|diagnostic| diagnostic.kind == MathDiagnosticKind::UnsupportedEnvironment));
    let deep = format!("{}x{}", "{".repeat(80), "}".repeat(80));
    let deep = heron_markdown::MathFormula::parse(&deep, false);
    assert!(deep
        .diagnostics
        .iter()
        .any(|diagnostic| diagnostic.kind == MathDiagnosticKind::TooDeep));
}

#[test]
fn real_chinese_fixture_has_traceable_ranges_and_valid_math() {
    let source = fixture("zh.md");
    let model = MarkdownModel::parse_for_path(&source, "theory/zh.md").unwrap();
    assert_block_ranges(model.blocks(), source.len());
    let headings = model
        .headings()
        .iter()
        .map(|heading| (heading.level, heading.id.as_deref(), heading.text.as_str()))
        .collect::<Vec<_>>();
    assert_eq!(
        headings[0],
        (
            HeadingLevel::H1,
            Some("扩散模型理论笔记"),
            "扩散模型理论笔记"
        )
    );
    assert!(headings.iter().any(|(_, id, _)| *id == Some("前向过程")));
    let math_blocks = model
        .blocks()
        .iter()
        .filter_map(|block| match &block.kind {
            BlockKind::MathBlock { formula } => Some(formula),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert!(math_blocks.len() >= 4);
    assert!(math_blocks.iter().all(|formula| formula.is_valid()));
    let inline_math = model
        .blocks()
        .iter()
        .flat_map(|block| match &block.kind {
            BlockKind::Paragraph { inlines } => inlines.iter().collect::<Vec<_>>(),
            _ => Vec::new(),
        })
        .filter_map(|span| match &span.kind {
            InlineSpanKind::Math(formula) => Some(formula),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert!(!inline_math.is_empty());
    assert!(inline_math.iter().all(|formula| formula.is_valid()));
}

#[test]
fn legacy_theory_fixtures_keep_all_display_and_inline_math_valid() {
    for name in ["zh.md", "long-form.md"] {
        let document = heron_markdown::MarkdownDocument::parse(fixture(name)).unwrap();
        let formulas = document
            .events()
            .iter()
            .filter_map(|event| match &event.event {
                heron_markdown::MarkdownEvent::Math { text, display } => {
                    Some(heron_markdown::MathFormula::parse(text, *display))
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(
            formulas.iter().filter(|formula| formula.display).count(),
            4,
            "{name}"
        );
        assert!(formulas.iter().any(|formula| !formula.display), "{name}");
        assert!(
            formulas.iter().all(|formula| formula.is_valid()),
            "{name}: {:?}",
            formulas
                .iter()
                .filter(|formula| !formula.is_valid())
                .map(|formula| &formula.diagnostics)
                .collect::<Vec<_>>()
        );
    }
}

#[test]
fn math_prescan_protects_code_and_respects_container_boundaries() {
    let source = concat!(
        "Inline $x^2$ and escaped \\$5 and `$code$`.\n\n",
        "```rust\n",
        "let cost = \"$not_math$\";\n",
        "let display = \"$$not block$$\";\n",
        "```\n\n",
        "    $indented$ $$\n\n",
        "- item $in_list$\n",
        "  ```text\n",
        "  $nested_fence$\n",
        "  ```\n\n",
        "| $cell$ | price |\n",
        "| --- | --- |\n",
        "| $other$ | 5$ |\n",
        "| $a | b$ |\n\n",
        "$a*b*c$ and $x +\ny$.\n\n",
        "Unclosed $x + 1 stays text.\n"
    );
    let document = heron_markdown::MarkdownDocument::parse(source).unwrap();
    let maths = document
        .events()
        .iter()
        .filter(|event| matches!(event.event, heron_markdown::MarkdownEvent::Math { .. }))
        .collect::<Vec<_>>();
    assert_eq!(maths.len(), 6);
    for event in &maths {
        let raw = &source[event.range.clone()];
        assert!(raw.starts_with('$') && raw.ends_with('$'), "{raw:?}");
    }

    let model = MarkdownModel::parse_for_path(source, "theory/a.md").unwrap();
    assert_block_ranges(model.blocks(), source.len());
    let code_blocks = model
        .blocks()
        .iter()
        .flat_map(|block| match &block.kind {
            BlockKind::List { items, .. } => items
                .iter()
                .flat_map(|item| item.blocks.iter())
                .collect::<Vec<_>>(),
            _ => vec![block],
        })
        .filter_map(|block| match &block.kind {
            BlockKind::CodeBlock { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert!(code_blocks
        .iter()
        .any(|text| text.contains("$not_math$") && text.contains("$$not block$$")));
    assert!(code_blocks
        .iter()
        .any(|text| text.contains("$indented$ $$")));
    assert!(code_blocks
        .iter()
        .any(|text| text.contains("$nested_fence$")));

    let inline_math = model
        .blocks()
        .iter()
        .flat_map(|block| match &block.kind {
            BlockKind::Paragraph { inlines } => inlines.clone(),
            BlockKind::List { items, .. } => items
                .iter()
                .flat_map(|item| item.blocks.iter())
                .flat_map(|block| match &block.kind {
                    BlockKind::Paragraph { inlines } => inlines.clone(),
                    _ => Vec::new(),
                })
                .collect(),
            BlockKind::Table { header, rows, .. } => header
                .iter()
                .chain(rows.iter().flatten())
                .flat_map(|cell| cell.inlines.clone())
                .collect(),
            _ => Vec::new(),
        })
        .filter_map(|span| match span.kind {
            InlineSpanKind::Math(formula) => Some(formula),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(inline_math.len(), 6);
    assert!(inline_math
        .iter()
        .all(|formula| !formula.display && formula.is_valid()));
    assert!(inline_math
        .iter()
        .any(|formula| formula.layout.nodes.len() == 1));
    let plain = model.plain_text();
    assert!(plain.contains("$5"));
    assert!(plain.contains("$a | b$"));
    assert!(plain.contains("$x + 1 stays text"));
    assert!(plain.contains("a*b*c"));
    assert!(plain.contains("x +"));

    let block_cases = "$$a^2 + b^2 = c^2$$\n\n$$\n+ \\frac{1}{2}\n+ x\n$$\n";
    let blocks = MarkdownModel::parse(block_cases).unwrap();
    let display = blocks
        .blocks()
        .iter()
        .filter_map(|block| match &block.kind {
            BlockKind::MathBlock { formula } => Some(formula),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(display.len(), 2);
    assert!(display.iter().all(|formula| formula.display));
    assert!(display[1].is_valid(), "{:?}", display[1].diagnostics);
    assert!(display[1].fallback_text.contains("1/2") || display[1].fallback_text.contains("1"));
}

#[test]
fn matrix_cells_preserve_nested_math_and_reject_bad_boundaries() {
    use heron_markdown::{MathFormula, MathNode};
    let f = MathFormula::parse(
        r"\begin{bmatrix}\frac{a}{b}&\sqrt{x}\\c&\begin{pmatrix}x&y\end{pmatrix}\\\end{bmatrix}",
        true,
    );
    assert!(f.is_valid(), "{:?}", f.diagnostics);
    let MathNode::Matrix { rows, .. } = &f.layout.nodes[0] else {
        panic!()
    };
    assert_eq!((rows.len(), rows[0].len()), (2, 2));
    assert_eq!(f.fallback_text, "[(a)/(b) √(x)\nc (x y)]");
    for bad in [
        r"\begin{matrix}x",
        r"\begin{bmatrix}1\end{pmatrix}",
        r"\begin{vmatrix}\end{vmatrix}",
    ] {
        assert!(!MathFormula::parse(bad, true).is_valid());
    }
    let huge = format!("\\begin{{matrix}}{}\\end{{matrix}}", "x&".repeat(150));
    assert!(!MathFormula::parse(&huge, true).is_valid());
}
