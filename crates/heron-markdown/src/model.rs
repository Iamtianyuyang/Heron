use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use crate::math::MathFormula;
use crate::{
    Alignment, BlockQuoteKind, CodeBlockKind, Element, HeadingLevel, LinkTarget, MarkdownDocument,
    MarkdownError, MarkdownEvent, MetadataBlockKind, SourceEvent,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MarkdownModel {
    source: Arc<str>,
    document_path: Option<String>,
    blocks: Vec<Block>,
    headings: Vec<Heading>,
    links: Vec<LinkReference>,
}

impl MarkdownModel {
    pub fn parse(source: impl Into<String>) -> Result<Self, MarkdownError> {
        let document = MarkdownDocument::parse(source)?;
        Ok(Self::from_document(&document, None))
    }

    pub fn parse_for_path(
        source: impl Into<String>,
        document_path: &str,
    ) -> Result<Self, MarkdownError> {
        let document = MarkdownDocument::parse(source)?;
        Ok(Self::from_document(&document, Some(document_path)))
    }

    pub fn from_document(document: &MarkdownDocument, document_path: Option<&str>) -> Self {
        let mut builder = ModelBuilder::new(document.events(), document_path);
        let blocks = builder.build();
        Self {
            source: document.source_arc(),
            document_path: document_path.map(str::to_string),
            blocks,
            headings: builder.headings,
            links: builder.links,
        }
    }

    pub fn source(&self) -> &str {
        &self.source
    }

    pub fn document_path(&self) -> Option<&str> {
        self.document_path.as_deref()
    }

    pub fn blocks(&self) -> &[Block] {
        &self.blocks
    }

    pub fn headings(&self) -> &[Heading] {
        &self.headings
    }

    pub fn links(&self) -> &[LinkReference] {
        &self.links
    }

    pub fn plain_text(&self) -> String {
        self.blocks
            .iter()
            .map(Block::plain_text)
            .collect::<Vec<_>>()
            .join("\n")
    }
}

impl MarkdownDocument {
    pub fn model(&self) -> MarkdownModel {
        MarkdownModel::from_document(self, None)
    }

    pub fn model_for_path(&self, document_path: &str) -> MarkdownModel {
        MarkdownModel::from_document(self, Some(document_path))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub kind: BlockKind,
    pub range: Range<usize>,
}

impl Block {
    pub fn plain_text(&self) -> String {
        match &self.kind {
            BlockKind::Heading { inlines, .. } | BlockKind::Paragraph { inlines } => {
                inline_spans_plain_text(inlines)
            }
            BlockKind::BlockQuote { blocks, .. } => blocks_plain_text(blocks),
            BlockKind::CodeBlock { text, .. } => text.clone(),
            BlockKind::HtmlBlock { text } => text.clone(),
            BlockKind::List { items, .. } => items
                .iter()
                .map(ListItem::plain_text)
                .collect::<Vec<_>>()
                .join("\n"),
            BlockKind::DefinitionList { entries } => entries
                .iter()
                .map(DefinitionEntry::plain_text)
                .collect::<Vec<_>>()
                .join("\n"),
            BlockKind::Table { header, rows, .. } => {
                let mut lines = Vec::new();
                if !header.is_empty() {
                    lines.push(
                        header
                            .iter()
                            .map(TableCell::plain_text)
                            .collect::<Vec<_>>()
                            .join(" | "),
                    );
                }
                for row in rows {
                    lines.push(
                        row.iter()
                            .map(TableCell::plain_text)
                            .collect::<Vec<_>>()
                            .join(" | "),
                    );
                }
                lines.join("\n")
            }
            BlockKind::Rule => "---".to_string(),
            BlockKind::FootnoteDefinition { label, blocks } => {
                format!("[^{label}]: {}", blocks_plain_text(blocks))
            }
            BlockKind::MathBlock { formula } => formula.fallback_text.clone(),
            BlockKind::Metadata { source, .. } => source.clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BlockKind {
    Heading {
        level: HeadingLevel,
        id: Option<String>,
        classes: Vec<String>,
        inlines: Vec<InlineSpan>,
    },
    Paragraph {
        inlines: Vec<InlineSpan>,
    },
    BlockQuote {
        kind: Option<BlockQuoteKind>,
        blocks: Vec<Block>,
    },
    CodeBlock {
        kind: CodeBlockKind,
        language: Option<String>,
        text: String,
    },
    HtmlBlock {
        text: String,
    },
    List {
        start: Option<u64>,
        items: Vec<ListItem>,
    },
    DefinitionList {
        entries: Vec<DefinitionEntry>,
    },
    Table {
        alignments: Vec<Alignment>,
        header: Vec<TableCell>,
        rows: Vec<Vec<TableCell>>,
    },
    Rule,
    FootnoteDefinition {
        label: String,
        blocks: Vec<Block>,
    },
    MathBlock {
        formula: MathFormula,
    },
    Metadata {
        kind: MetadataBlockKind,
        source: String,
    },
}

impl BlockKind {
    pub fn is_inert_html(&self) -> bool {
        matches!(self, Self::HtmlBlock { .. })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListItem {
    pub task: Option<bool>,
    pub blocks: Vec<Block>,
    pub range: Range<usize>,
}

impl ListItem {
    pub fn plain_text(&self) -> String {
        let marker = match self.task {
            Some(true) => "- [x] ",
            Some(false) => "- [ ] ",
            None => "- ",
        };
        format!("{marker}{}", blocks_plain_text(&self.blocks))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DefinitionEntry {
    pub term: Vec<InlineSpan>,
    pub term_range: Range<usize>,
    pub definitions: Vec<Definition>,
}

impl DefinitionEntry {
    pub fn plain_text(&self) -> String {
        let term = inline_spans_plain_text(&self.term);
        let definitions = self
            .definitions
            .iter()
            .map(|definition| blocks_plain_text(&definition.blocks))
            .collect::<Vec<_>>()
            .join("\n");
        if definitions.is_empty() {
            term
        } else {
            format!("{term}: {definitions}")
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Definition {
    pub blocks: Vec<Block>,
    pub range: Range<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableCell {
    pub inlines: Vec<InlineSpan>,
    pub range: Range<usize>,
}

impl TableCell {
    pub fn plain_text(&self) -> String {
        inline_spans_plain_text(&self.inlines)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Heading {
    pub level: HeadingLevel,
    pub id: Option<String>,
    pub text: String,
    pub range: Range<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkReference {
    pub raw_href: String,
    pub target: LinkTarget,
    pub title: String,
    pub usage: LinkUsage,
    pub range: Range<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkUsage {
    Link,
    Image,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InlineSpan {
    pub kind: InlineSpanKind,
    pub range: Range<usize>,
}

impl InlineSpan {
    pub fn plain_text(&self) -> String {
        match &self.kind {
            InlineSpanKind::Text(text) | InlineSpanKind::Code(text) => text.clone(),
            InlineSpanKind::Emphasis(children)
            | InlineSpanKind::Strong(children)
            | InlineSpanKind::Strikethrough(children)
            | InlineSpanKind::Superscript(children)
            | InlineSpanKind::Subscript(children) => inline_spans_plain_text(children),
            InlineSpanKind::Math(formula) => formula.fallback_text.clone(),
            InlineSpanKind::RawHtml { text, .. } => text.clone(),
            InlineSpanKind::Link { children, .. } => inline_spans_plain_text(children),
            InlineSpanKind::Image { alt, .. } => inline_spans_plain_text(alt),
            InlineSpanKind::FootnoteReference(label) => format!("[^{label}]"),
            InlineSpanKind::SoftBreak => " ".to_string(),
            InlineSpanKind::HardBreak => "\n".to_string(),
        }
    }

    pub fn is_inert(&self) -> bool {
        match &self.kind {
            InlineSpanKind::RawHtml { .. } => true,
            InlineSpanKind::Link { target, .. } | InlineSpanKind::Image { target, .. } => {
                !target.is_openable()
            }
            _ => false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InlineSpanKind {
    Text(String),
    Emphasis(Vec<InlineSpan>),
    Strong(Vec<InlineSpan>),
    Strikethrough(Vec<InlineSpan>),
    Superscript(Vec<InlineSpan>),
    Subscript(Vec<InlineSpan>),
    Code(String),
    Math(MathFormula),
    RawHtml {
        text: String,
        inline: bool,
    },
    Link {
        target: LinkTarget,
        raw_href: String,
        title: String,
        children: Vec<InlineSpan>,
    },
    Image {
        target: LinkTarget,
        raw_href: String,
        title: String,
        alt: Vec<InlineSpan>,
    },
    FootnoteReference(String),
    SoftBreak,
    HardBreak,
}

fn blocks_plain_text(blocks: &[Block]) -> String {
    blocks
        .iter()
        .map(Block::plain_text)
        .collect::<Vec<_>>()
        .join("\n")
}

fn inline_spans_plain_text(spans: &[InlineSpan]) -> String {
    spans.iter().map(InlineSpan::plain_text).collect()
}

fn is_block_element(element: &Element) -> bool {
    matches!(
        element,
        Element::Paragraph
            | Element::Heading { .. }
            | Element::BlockQuote(_)
            | Element::CodeBlock(_)
            | Element::HtmlBlock
            | Element::List(_)
            | Element::Item
            | Element::FootnoteDefinition(_)
            | Element::DefinitionList
            | Element::DefinitionListTitle
            | Element::DefinitionListDefinition
            | Element::Table(_)
            | Element::TableHead
            | Element::TableRow
            | Element::TableCell
            | Element::MetadataBlock(_)
    )
}

#[derive(Default)]
struct RangeAccumulator {
    range: Option<Range<usize>>,
}

impl RangeAccumulator {
    fn include(&mut self, range: &Range<usize>) {
        let Some(existing) = &mut self.range else {
            self.range = Some(range.clone());
            return;
        };
        existing.start = existing.start.min(range.start);
        existing.end = existing.end.max(range.end);
    }

    fn include_optional(&mut self, range: Option<&Range<usize>>) {
        if let Some(range) = range {
            self.include(range);
        }
    }

    fn finish(self) -> (Range<usize>, bool) {
        match self.range {
            Some(range) => (range, true),
            None => (0..0, false),
        }
    }
}

mod builder;
mod helpers;
use builder::*;
pub use helpers::slugify_heading;
