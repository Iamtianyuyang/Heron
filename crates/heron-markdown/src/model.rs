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

struct ModelBuilder<'a> {
    events: &'a [SourceEvent],
    index: usize,
    document_path: Option<&'a str>,
    headings: Vec<Heading>,
    links: Vec<LinkReference>,
    slugger: HeadingSlugger,
    pending_task: Option<bool>,
}

impl<'a> ModelBuilder<'a> {
    fn new(events: &'a [SourceEvent], document_path: Option<&'a str>) -> Self {
        Self {
            events,
            index: 0,
            document_path,
            headings: Vec::new(),
            links: Vec::new(),
            slugger: HeadingSlugger::default(),
            pending_task: None,
        }
    }

    fn build(&mut self) -> Vec<Block> {
        let (blocks, _, _, _) = self.parse_blocks(false);
        blocks
    }

    fn parse_blocks(
        &mut self,
        stop_at_end: bool,
    ) -> (Vec<Block>, Option<bool>, Range<usize>, bool) {
        self.pending_task = None;
        let mut blocks = Vec::new();
        let mut task = None;
        let mut range = RangeAccumulator::default();
        while self.index < self.events.len() {
            let event = &self.events[self.index].event;
            match event {
                MarkdownEvent::End { .. } if stop_at_end => {
                    range.include(&self.events[self.index].range);
                    self.index += 1;
                    break;
                }
                MarkdownEvent::End { .. } => {
                    self.index += 1;
                }
                MarkdownEvent::TaskListMarker(checked) => {
                    let checked = *checked;
                    range.include(&self.events[self.index].range);
                    self.index += 1;
                    if task.is_none() && blocks.is_empty() {
                        task = Some(checked);
                    }
                }
                MarkdownEvent::Rule => {
                    let block_range = self.events[self.index].range.clone();
                    self.index += 1;
                    range.include(&block_range);
                    blocks.push(Block {
                        kind: BlockKind::Rule,
                        range: block_range,
                    });
                }
                MarkdownEvent::Start(element) if is_block_element(element) => {
                    let element = element.clone();
                    let start_range = self.events[self.index].range.clone();
                    self.index += 1;
                    let block = self.parse_block_after_start(element, start_range);
                    range.include(&block.range);
                    blocks.push(block);
                    let first_block = blocks.len() == 1;
                    if let Some(checked) = self.pending_task.take() {
                        if task.is_none() && first_block {
                            task = Some(checked);
                        }
                    }
                }
                _ => {
                    let (spans, inline_range) = self.parse_inlines(true);
                    let Some(inline_range) = inline_range else {
                        if self.index < self.events.len() {
                            self.index += 1;
                        }
                        continue;
                    };
                    range.include(&inline_range);
                    if !spans.is_empty() {
                        blocks.push(paragraph_or_display_math(spans, inline_range));
                    }
                    let first_block = blocks.len() == 1;
                    if let Some(checked) = self.pending_task.take() {
                        if task.is_none() && first_block {
                            task = Some(checked);
                        }
                    }
                }
            }
        }
        let (range, has_range) = range.finish();
        (blocks, task, range, has_range)
    }

    fn parse_block_after_start(&mut self, element: Element, start_range: Range<usize>) -> Block {
        match element {
            Element::Paragraph => {
                let (spans, child_range) = self.parse_inlines(false);
                let range = merge_ranges(start_range, child_range);
                paragraph_or_display_math(spans, range)
            }
            Element::Heading { level, id, classes } => {
                let (inlines, child_range) = self.parse_inlines(false);
                let range = merge_ranges(start_range, child_range);
                let raw_text = inline_spans_plain_text(&inlines);
                let text = raw_text
                    .replace('\r', "")
                    .replace('\n', " ")
                    .trim()
                    .to_string();
                let explicit = id
                    .as_deref()
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .map(str::to_string);
                let resolved_id = if let Some(explicit_id) = explicit {
                    self.slugger.reserve(&explicit_id);
                    Some(explicit_id)
                } else {
                    let slug = self.slugger.slug(&text);
                    (!slug.is_empty()).then_some(slug)
                };
                self.headings.push(Heading {
                    level,
                    id: resolved_id.clone(),
                    text,
                    range: range.clone(),
                });
                Block {
                    kind: BlockKind::Heading {
                        level,
                        id: resolved_id,
                        classes,
                        inlines,
                    },
                    range,
                }
            }
            Element::BlockQuote(kind) => {
                let (blocks, _, child_range, _) = self.parse_blocks(true);
                let range = merge_ranges(start_range, Some(child_range));
                Block {
                    kind: BlockKind::BlockQuote { kind, blocks },
                    range,
                }
            }
            Element::CodeBlock(kind) => {
                let language = kind.language().map(str::to_string);
                let (text, child_range) = self.parse_raw_until_end();
                let range = merge_ranges(start_range, child_range);
                Block {
                    kind: BlockKind::CodeBlock {
                        kind,
                        language,
                        text,
                    },
                    range,
                }
            }
            Element::HtmlBlock => {
                let (text, child_range) = self.parse_raw_until_end();
                let range = merge_ranges(start_range, child_range);
                Block {
                    kind: BlockKind::HtmlBlock { text },
                    range,
                }
            }
            Element::List(start) => self.parse_list(start, start_range),
            Element::FootnoteDefinition(label) => {
                let (blocks, _, child_range, _) = self.parse_blocks(true);
                let range = merge_ranges(start_range, Some(child_range));
                Block {
                    kind: BlockKind::FootnoteDefinition { label, blocks },
                    range,
                }
            }
            Element::DefinitionList => self.parse_definition_list(start_range),
            Element::Table(alignments) => self.parse_table(alignments, start_range),
            Element::MetadataBlock(kind) => {
                let (source, child_range) = self.parse_raw_until_end();
                let range = merge_ranges(start_range, child_range);
                Block {
                    kind: BlockKind::Metadata { kind, source },
                    range,
                }
            }
            _ => {
                let (spans, child_range) = self.parse_inlines(false);
                let range = merge_ranges(start_range, child_range);
                paragraph_or_display_math(spans, range)
            }
        }
    }

    fn parse_list(&mut self, start: Option<u64>, start_range: Range<usize>) -> Block {
        let mut items = Vec::new();
        let mut range = RangeAccumulator::default();
        range.include(&start_range);
        while self.index < self.events.len() {
            match &self.events[self.index].event {
                MarkdownEvent::End { .. } => {
                    range.include(&self.events[self.index].range);
                    self.index += 1;
                    break;
                }
                MarkdownEvent::Start(Element::Item) => {
                    let item_start = self.events[self.index].range.clone();
                    self.index += 1;
                    let (blocks, task, child_range, _) = self.parse_blocks(true);
                    let item_range = merge_ranges(item_start, Some(child_range));
                    range.include(&item_range);
                    items.push(ListItem {
                        task,
                        blocks,
                        range: item_range,
                    });
                }
                _ => {
                    self.index += 1;
                }
            }
        }
        let (range, _) = range.finish();
        Block {
            kind: BlockKind::List { start, items },
            range,
        }
    }

    fn parse_definition_list(&mut self, start_range: Range<usize>) -> Block {
        let mut entries: Vec<DefinitionEntry> = Vec::new();
        let mut range = RangeAccumulator::default();
        range.include(&start_range);
        while self.index < self.events.len() {
            match &self.events[self.index].event {
                MarkdownEvent::End { .. } => {
                    range.include(&self.events[self.index].range);
                    self.index += 1;
                    break;
                }
                MarkdownEvent::Start(Element::DefinitionListTitle) => {
                    let title_start = self.events[self.index].range.clone();
                    self.index += 1;
                    let (term, child_range) = self.parse_inlines(false);
                    let term_range = merge_ranges(title_start, child_range);
                    range.include(&term_range);
                    entries.push(DefinitionEntry {
                        term,
                        term_range,
                        definitions: Vec::new(),
                    });
                }
                MarkdownEvent::Start(Element::DefinitionListDefinition) => {
                    let definition_start = self.events[self.index].range.clone();
                    self.index += 1;
                    let (blocks, _, child_range, _) = self.parse_blocks(true);
                    let definition_range = merge_ranges(definition_start, Some(child_range));
                    range.include(&definition_range);
                    if entries.is_empty() {
                        entries.push(DefinitionEntry {
                            term: Vec::new(),
                            term_range: definition_range.clone(),
                            definitions: Vec::new(),
                        });
                    }
                    entries.last_mut().unwrap().definitions.push(Definition {
                        blocks,
                        range: definition_range,
                    });
                }
                _ => {
                    self.index += 1;
                }
            }
        }
        let (range, _) = range.finish();
        Block {
            kind: BlockKind::DefinitionList { entries },
            range,
        }
    }

    fn parse_table(&mut self, alignments: Vec<Alignment>, start_range: Range<usize>) -> Block {
        let mut header = Vec::new();
        let mut rows = Vec::new();
        let mut range = RangeAccumulator::default();
        range.include(&start_range);
        while self.index < self.events.len() {
            match &self.events[self.index].event {
                MarkdownEvent::End { .. } => {
                    range.include(&self.events[self.index].range);
                    self.index += 1;
                    break;
                }
                MarkdownEvent::Start(Element::TableHead) => {
                    let (cells, head_range) = self.parse_table_head();
                    header = cells;
                    range.include_optional(head_range.as_ref());
                }
                MarkdownEvent::Start(Element::TableRow) => {
                    let (cells, row_range) = self.parse_table_row();
                    rows.push(cells);
                    range.include_optional(row_range.as_ref());
                }
                _ => {
                    self.index += 1;
                }
            }
        }
        let (range, _) = range.finish();
        Block {
            kind: BlockKind::Table {
                alignments,
                header,
                rows,
            },
            range,
        }
    }

    fn parse_table_head(&mut self) -> (Vec<TableCell>, Option<Range<usize>>) {
        let mut cells = Vec::new();
        let mut range = RangeAccumulator::default();
        if let Some(event) = self.events.get(self.index) {
            if matches!(event.event, MarkdownEvent::Start(Element::TableHead)) {
                range.include(&event.range);
                self.index += 1;
            }
        }
        let mut open_row = 0usize;
        while self.index < self.events.len() {
            match &self.events[self.index].event {
                MarkdownEvent::Start(Element::TableRow) => {
                    range.include(&self.events[self.index].range);
                    self.index += 1;
                    open_row += 1;
                }
                MarkdownEvent::Start(Element::TableCell) => {
                    let cell = self.parse_table_cell();
                    range.include(&cell.range);
                    cells.push(cell);
                }
                MarkdownEvent::End { .. } => {
                    range.include(&self.events[self.index].range);
                    self.index += 1;
                    if open_row > 0 {
                        open_row -= 1;
                        continue;
                    }
                    break;
                }
                _ => {
                    self.index += 1;
                }
            }
        }
        let (range, has_range) = range.finish();
        (cells, has_range.then_some(range))
    }

    fn parse_table_row(&mut self) -> (Vec<TableCell>, Option<Range<usize>>) {
        let mut cells = Vec::new();
        let mut range = RangeAccumulator::default();
        if let Some(event) = self.events.get(self.index) {
            if matches!(event.event, MarkdownEvent::Start(Element::TableRow)) {
                range.include(&event.range);
                self.index += 1;
            }
        }
        while self.index < self.events.len() {
            match &self.events[self.index].event {
                MarkdownEvent::Start(Element::TableCell) => {
                    let cell = self.parse_table_cell();
                    range.include(&cell.range);
                    cells.push(cell);
                }
                MarkdownEvent::End { .. } => {
                    range.include(&self.events[self.index].range);
                    self.index += 1;
                    break;
                }
                _ => {
                    self.index += 1;
                }
            }
        }
        let (range, has_range) = range.finish();
        (cells, has_range.then_some(range))
    }

    fn parse_table_cell(&mut self) -> TableCell {
        let mut range = RangeAccumulator::default();
        if let Some(event) = self.events.get(self.index) {
            if matches!(event.event, MarkdownEvent::Start(Element::TableCell)) {
                range.include(&event.range);
                self.index += 1;
            }
        }
        let (inlines, child_range) = self.parse_inlines(false);
        range.include_optional(child_range.as_ref());
        let (range, _) = range.finish();
        TableCell { inlines, range }
    }

    fn parse_raw_until_end(&mut self) -> (String, Option<Range<usize>>) {
        let mut text = String::new();
        let mut range = RangeAccumulator::default();
        while self.index < self.events.len() {
            let item = &self.events[self.index];
            match &item.event {
                MarkdownEvent::End { .. } => {
                    range.include(&item.range);
                    self.index += 1;
                    break;
                }
                MarkdownEvent::Text(value)
                | MarkdownEvent::Code(value)
                | MarkdownEvent::Math { text: value, .. } => {
                    text.push_str(value);
                    range.include(&item.range);
                    self.index += 1;
                }
                MarkdownEvent::Html { text: value, .. } => {
                    text.push_str(value);
                    range.include(&item.range);
                    self.index += 1;
                }
                _ => {
                    range.include(&item.range);
                    self.index += 1;
                }
            }
        }
        let (range, has_range) = range.finish();
        (text, has_range.then_some(range))
    }

    fn parse_inlines(
        &mut self,
        stop_at_block_start: bool,
    ) -> (Vec<InlineSpan>, Option<Range<usize>>) {
        let mut spans = Vec::new();
        let mut range = RangeAccumulator::default();
        while self.index < self.events.len() {
            if stop_at_block_start {
                let event = &self.events[self.index].event;
                if matches!(event, MarkdownEvent::Rule)
                    || matches!(event, MarkdownEvent::Start(element) if is_block_element(element))
                {
                    break;
                }
            }
            let event_range = self.events[self.index].range.clone();
            let event = self.events[self.index].event.clone();
            match event {
                MarkdownEvent::End { .. } => {
                    if stop_at_block_start {
                        break;
                    }
                    range.include(&event_range);
                    self.index += 1;
                    break;
                }
                MarkdownEvent::Start(element) => {
                    range.include(&event_range);
                    self.index += 1;
                    let (children, child_range) = self.parse_inlines(false);
                    range.include_optional(child_range.as_ref());
                    let span_range = merge_ranges(event_range, child_range);
                    match element {
                        Element::Emphasis => {
                            spans.push(InlineSpan {
                                kind: InlineSpanKind::Emphasis(children),
                                range: span_range,
                            });
                        }
                        Element::Strong => {
                            spans.push(InlineSpan {
                                kind: InlineSpanKind::Strong(children),
                                range: span_range,
                            });
                        }
                        Element::Strikethrough => {
                            spans.push(InlineSpan {
                                kind: InlineSpanKind::Strikethrough(children),
                                range: span_range,
                            });
                        }
                        Element::Superscript => {
                            spans.push(InlineSpan {
                                kind: InlineSpanKind::Superscript(children),
                                range: span_range,
                            });
                        }
                        Element::Subscript => {
                            spans.push(InlineSpan {
                                kind: InlineSpanKind::Subscript(children),
                                range: span_range,
                            });
                        }
                        Element::Link { target, title } => {
                            let raw_href = target.raw().to_string();
                            let resolved = self.resolve_link(&raw_href);
                            self.links.push(LinkReference {
                                raw_href: raw_href.clone(),
                                target: resolved.clone(),
                                title: title.clone(),
                                usage: LinkUsage::Link,
                                range: span_range.clone(),
                            });
                            spans.push(InlineSpan {
                                kind: InlineSpanKind::Link {
                                    target: resolved,
                                    raw_href,
                                    title,
                                    children,
                                },
                                range: span_range,
                            });
                        }
                        Element::Image { target, title } => {
                            let raw_href = target.raw().to_string();
                            let resolved = self.resolve_link(&raw_href);
                            self.links.push(LinkReference {
                                raw_href: raw_href.clone(),
                                target: resolved.clone(),
                                title: title.clone(),
                                usage: LinkUsage::Image,
                                range: span_range.clone(),
                            });
                            spans.push(InlineSpan {
                                kind: InlineSpanKind::Image {
                                    target: resolved,
                                    raw_href,
                                    title,
                                    alt: children,
                                },
                                range: span_range,
                            });
                        }
                        _ => {
                            spans.extend(children);
                        }
                    }
                }
                MarkdownEvent::Text(text) => {
                    range.include(&event_range);
                    self.index += 1;
                    spans.push(InlineSpan {
                        kind: InlineSpanKind::Text(text),
                        range: event_range,
                    });
                }
                MarkdownEvent::Code(text) => {
                    range.include(&event_range);
                    self.index += 1;
                    spans.push(InlineSpan {
                        kind: InlineSpanKind::Code(text),
                        range: event_range,
                    });
                }
                MarkdownEvent::Math { display, text } => {
                    range.include(&event_range);
                    self.index += 1;
                    spans.push(InlineSpan {
                        kind: InlineSpanKind::Math(MathFormula::parse(&text, display)),
                        range: event_range,
                    });
                }
                MarkdownEvent::Html { inline, text } => {
                    range.include(&event_range);
                    self.index += 1;
                    spans.push(InlineSpan {
                        kind: InlineSpanKind::RawHtml { text, inline },
                        range: event_range,
                    });
                }
                MarkdownEvent::FootnoteReference(label) => {
                    range.include(&event_range);
                    self.index += 1;
                    spans.push(InlineSpan {
                        kind: InlineSpanKind::FootnoteReference(label),
                        range: event_range,
                    });
                }
                MarkdownEvent::SoftBreak => {
                    range.include(&event_range);
                    self.index += 1;
                    spans.push(InlineSpan {
                        kind: InlineSpanKind::SoftBreak,
                        range: event_range,
                    });
                }
                MarkdownEvent::HardBreak => {
                    range.include(&event_range);
                    self.index += 1;
                    spans.push(InlineSpan {
                        kind: InlineSpanKind::HardBreak,
                        range: event_range,
                    });
                }
                MarkdownEvent::TaskListMarker(checked) => {
                    range.include(&event_range);
                    self.index += 1;
                    self.pending_task = Some(checked);
                }
                MarkdownEvent::Rule => {
                    range.include(&event_range);
                    self.index += 1;
                }
            }
        }
        let (range, has_range) = range.finish();
        (spans, has_range.then_some(range))
    }

    fn resolve_link(&self, raw_href: &str) -> LinkTarget {
        LinkTarget::resolve_for_document(raw_href, self.document_path.unwrap_or(""))
    }
}

fn merge_ranges(start: Range<usize>, child: Option<Range<usize>>) -> Range<usize> {
    match child {
        Some(child) => Range {
            start: start.start.min(child.start),
            end: start.end.max(child.end),
        },
        None => start,
    }
}

fn paragraph_or_display_math(spans: Vec<InlineSpan>, range: Range<usize>) -> Block {
    let visible = spans
        .iter()
        .filter(|span| !matches!(&span.kind, InlineSpanKind::Text(text) if text.trim().is_empty()))
        .collect::<Vec<_>>();
    if visible.len() == 1 {
        if let InlineSpanKind::Math(formula) = &visible[0].kind {
            if formula.display {
                return Block {
                    kind: BlockKind::MathBlock {
                        formula: formula.clone(),
                    },
                    range,
                };
            }
        }
    }
    Block {
        kind: BlockKind::Paragraph { inlines: spans },
        range,
    }
}

#[derive(Default)]
struct HeadingSlugger {
    occurrences: HashMap<String, u32>,
}

impl HeadingSlugger {
    fn slug(&mut self, text: &str) -> String {
        let base = slugify_heading(text);
        if base.is_empty() {
            return base;
        }
        let mut result = base.clone();
        while self.occurrences.contains_key(&result) {
            let count = self.occurrences.get(&base).copied().unwrap_or(0) + 1;
            self.occurrences.insert(base.clone(), count);
            result = format!("{base}-{count}");
        }
        self.occurrences.insert(result.clone(), 0);
        result
    }

    fn reserve(&mut self, id: &str) {
        self.occurrences.entry(id.to_string()).or_insert(0);
    }
}

pub fn slugify_heading(text: &str) -> String {
    let mut slug = String::new();
    for character in text.trim().to_lowercase().chars() {
        if character.is_alphanumeric() || matches!(character, '_' | '-') {
            slug.push(character);
        } else if character.is_whitespace() {
            slug.push('-');
        }
    }
    slug
}
