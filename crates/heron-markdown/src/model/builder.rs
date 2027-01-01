use super::helpers::*;
use super::*;

pub(super) struct ModelBuilder<'a> {
    pub(super) events: &'a [SourceEvent],
    pub(super) index: usize,
    pub(super) document_path: Option<&'a str>,
    pub(super) headings: Vec<Heading>,
    pub(super) links: Vec<LinkReference>,
    pub(super) slugger: HeadingSlugger,
    pub(super) pending_task: Option<bool>,
}

impl<'a> ModelBuilder<'a> {
    pub(super) fn new(events: &'a [SourceEvent], document_path: Option<&'a str>) -> Self {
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

    pub(super) fn build(&mut self) -> Vec<Block> {
        let (blocks, _, _, _) = self.parse_blocks(false);
        blocks
    }

    pub(super) fn parse_blocks(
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

    pub(super) fn parse_block_after_start(
        &mut self,
        element: Element,
        start_range: Range<usize>,
    ) -> Block {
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

    pub(super) fn parse_list(&mut self, start: Option<u64>, start_range: Range<usize>) -> Block {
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

    pub(super) fn parse_definition_list(&mut self, start_range: Range<usize>) -> Block {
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

    pub(super) fn parse_table(
        &mut self,
        alignments: Vec<Alignment>,
        start_range: Range<usize>,
    ) -> Block {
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

    pub(super) fn parse_table_head(&mut self) -> (Vec<TableCell>, Option<Range<usize>>) {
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

    pub(super) fn parse_table_row(&mut self) -> (Vec<TableCell>, Option<Range<usize>>) {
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

    pub(super) fn parse_table_cell(&mut self) -> TableCell {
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

    pub(super) fn parse_raw_until_end(&mut self) -> (String, Option<Range<usize>>) {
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

    pub(super) fn parse_inlines(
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

    pub(super) fn resolve_link(&self, raw_href: &str) -> LinkTarget {
        LinkTarget::resolve_for_document(raw_href, self.document_path.unwrap_or(""))
    }
}
