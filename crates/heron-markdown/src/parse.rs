use std::ops::Range;
use std::sync::Arc;

use pulldown_cmark::{
    Alignment as CmarkAlignment, BlockQuoteKind as CmarkQuoteKind,
    CodeBlockKind as CmarkCodeBlockKind, Event, HeadingLevel as CmarkHeadingLevel,
    MetadataBlockKind as CmarkMetadataBlockKind, Options, Parser, Tag, TagEnd,
};

use crate::{LinkTarget, MarkdownError};

pub const MAX_SOURCE_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_EVENTS: usize = 200_000;
const MAX_DEPTH: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeadingLevel {
    H1,
    H2,
    H3,
    H4,
    H5,
    H6,
}

impl HeadingLevel {
    pub fn number(self) -> u8 {
        match self {
            Self::H1 => 1,
            Self::H2 => 2,
            Self::H3 => 3,
            Self::H4 => 4,
            Self::H5 => 5,
            Self::H6 => 6,
        }
    }
}

impl From<CmarkHeadingLevel> for HeadingLevel {
    fn from(level: CmarkHeadingLevel) -> Self {
        match level {
            CmarkHeadingLevel::H1 => Self::H1,
            CmarkHeadingLevel::H2 => Self::H2,
            CmarkHeadingLevel::H3 => Self::H3,
            CmarkHeadingLevel::H4 => Self::H4,
            CmarkHeadingLevel::H5 => Self::H5,
            CmarkHeadingLevel::H6 => Self::H6,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Alignment {
    None,
    Left,
    Center,
    Right,
}

impl From<CmarkAlignment> for Alignment {
    fn from(alignment: CmarkAlignment) -> Self {
        match alignment {
            CmarkAlignment::None => Self::None,
            CmarkAlignment::Left => Self::Left,
            CmarkAlignment::Center => Self::Center,
            CmarkAlignment::Right => Self::Right,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockQuoteKind {
    Note,
    Tip,
    Important,
    Warning,
    Caution,
}

impl From<CmarkQuoteKind> for BlockQuoteKind {
    fn from(kind: CmarkQuoteKind) -> Self {
        match kind {
            CmarkQuoteKind::Note => Self::Note,
            CmarkQuoteKind::Tip => Self::Tip,
            CmarkQuoteKind::Important => Self::Important,
            CmarkQuoteKind::Warning => Self::Warning,
            CmarkQuoteKind::Caution => Self::Caution,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CodeBlockKind {
    Indented,
    Fenced(Option<String>),
}

impl CodeBlockKind {
    pub fn language(&self) -> Option<&str> {
        match self {
            Self::Indented => None,
            Self::Fenced(language) => language.as_deref(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MetadataBlockKind {
    Yaml,
    Pluses,
}

impl From<CmarkMetadataBlockKind> for MetadataBlockKind {
    fn from(kind: CmarkMetadataBlockKind) -> Self {
        match kind {
            CmarkMetadataBlockKind::YamlStyle => Self::Yaml,
            CmarkMetadataBlockKind::PlusesStyle => Self::Pluses,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Element {
    Paragraph,
    Heading {
        level: HeadingLevel,
        id: Option<String>,
        classes: Vec<String>,
    },
    BlockQuote(Option<BlockQuoteKind>),
    CodeBlock(CodeBlockKind),
    HtmlBlock,
    List(Option<u64>),
    Item,
    FootnoteDefinition(String),
    DefinitionList,
    DefinitionListTitle,
    DefinitionListDefinition,
    Table(Vec<Alignment>),
    TableHead,
    TableRow,
    TableCell,
    Emphasis,
    Strong,
    Strikethrough,
    Superscript,
    Subscript,
    Link {
        target: LinkTarget,
        title: String,
    },
    Image {
        target: LinkTarget,
        title: String,
    },
    MetadataBlock(MetadataBlockKind),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MarkdownEvent {
    Start(Element),
    End { block: bool },
    Text(String),
    Code(String),
    Math { display: bool, text: String },
    Html { inline: bool, text: String },
    FootnoteReference(String),
    SoftBreak,
    HardBreak,
    Rule,
    TaskListMarker(bool),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceEvent {
    pub event: MarkdownEvent,
    pub range: Range<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuoteMatch {
    pub text: String,
    pub ranges: Vec<Range<usize>>,
}

#[derive(Clone)]
pub struct MarkdownDocument {
    source: Arc<str>,
    events: Vec<SourceEvent>,
}

impl std::fmt::Debug for MarkdownDocument {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("MarkdownDocument")
            .field("source_len", &self.source.len())
            .field("events", &self.events.len())
            .finish()
    }
}

impl MarkdownDocument {
    pub fn parse(source: impl Into<String>) -> Result<Self, MarkdownError> {
        let source: String = source.into();
        if source.len() > MAX_SOURCE_BYTES {
            return Err(MarkdownError::TooLarge { size: source.len() });
        }
        let mut options = Options::empty();
        options.insert(Options::ENABLE_TABLES);
        options.insert(Options::ENABLE_FOOTNOTES);
        options.insert(Options::ENABLE_STRIKETHROUGH);
        options.insert(Options::ENABLE_TASKLISTS);
        options.insert(Options::ENABLE_GFM);
        options.insert(Options::ENABLE_DEFINITION_LIST);
        options.insert(Options::ENABLE_SUPERSCRIPT);
        options.insert(Options::ENABLE_SUBSCRIPT);
        options.insert(Options::ENABLE_HEADING_ATTRIBUTES);
        options.insert(Options::ENABLE_YAML_STYLE_METADATA_BLOCKS);
        options.insert(Options::ENABLE_PLUSES_DELIMITED_METADATA_BLOCKS);
        let structure = analyze_structure(&source, options);
        let math_spans = scan_math_spans(&source, &structure);
        let sentinel = choose_math_sentinel(&source);
        let shadow = build_math_shadow(&source, &math_spans, sentinel);
        let mut events = Vec::new();
        let mut depth = 0usize;
        for (event, range) in Parser::new_ext(&shadow, options).into_offset_iter() {
            match event {
                Event::Text(text) => {
                    let overlaps = math_spans
                        .iter()
                        .filter(|span| {
                            span.range.start >= range.start && span.range.end <= range.end
                        })
                        .collect::<Vec<_>>();
                    if overlaps.is_empty() {
                        push_event(&mut events, MarkdownEvent::Text(text.into_string()), range)?;
                    } else {
                        split_math_text(&mut events, &text, &range, &overlaps, &source, sentinel)?;
                    }
                    continue;
                }
                other => {
                    let converted = convert_event(other);
                    if let MarkdownEvent::Start(_) = converted {
                        depth += 1;
                        if depth > MAX_DEPTH {
                            return Err(MarkdownError::TooDeep);
                        }
                    } else if matches!(converted, MarkdownEvent::End { .. }) {
                        depth = depth.saturating_sub(1);
                    }
                    push_event(&mut events, converted, range)?;
                }
            }
        }
        Ok(Self {
            source: Arc::from(source),
            events,
        })
    }

    pub fn source(&self) -> &str {
        &self.source
    }

    pub fn source_arc(&self) -> Arc<str> {
        self.source.clone()
    }

    pub fn events(&self) -> &[SourceEvent] {
        &self.events
    }

    pub fn plain_text(&self) -> String {
        let mut output = String::new();
        for item in &self.events {
            match &item.event {
                MarkdownEvent::Text(text)
                | MarkdownEvent::Code(text)
                | MarkdownEvent::Html { text, .. } => output.push_str(text),
                MarkdownEvent::Math { text, .. } => output.push_str(text),
                MarkdownEvent::FootnoteReference(label) => {
                    output.push_str("[^");
                    output.push_str(label);
                    output.push(']');
                }
                MarkdownEvent::SoftBreak => output.push(' '),
                MarkdownEvent::HardBreak => output.push('\n'),
                MarkdownEvent::Rule => output.push('\n'),
                MarkdownEvent::TaskListMarker(checked) => {
                    output.push_str(if *checked { "[x] " } else { "[ ] " });
                }
                MarkdownEvent::End { block: true } => output.push('\n'),
                MarkdownEvent::Start(Element::Item) => output.push_str("- "),
                MarkdownEvent::Start(Element::Heading { .. }) => {}
                _ => {}
            }
        }
        output
    }

    pub fn locate_quote(&self, quote: &str) -> Option<QuoteMatch> {
        self.locate_occurrence(quote, 0)
    }

    pub fn locate_occurrence(&self, quote: &str, occurrence: usize) -> Option<QuoteMatch> {
        let needle = normalize(quote);
        if needle.is_empty() {
            return None;
        }
        let mut normalized = String::new();
        let mut owners = Vec::new();
        for (index, item) in self.events.iter().enumerate() {
            let text = match &item.event {
                MarkdownEvent::Text(text)
                | MarkdownEvent::Code(text)
                | MarkdownEvent::Html { text, .. } => Some(text.as_str()),
                MarkdownEvent::Math { text, .. } => Some(text.as_str()),
                MarkdownEvent::FootnoteReference(label) => Some(label.as_str()),
                _ => None,
            };
            if let Some(text) = text {
                append_normalized(&mut normalized, &mut owners, text, index);
            }
        }
        let (start, matched) = normalized.match_indices(&needle).nth(occurrence)?;
        let end = start + matched.len();
        let matched_owners = owners.get(start..end)?;
        let mut ranges = Vec::new();
        let mut previous_owner = None;
        for owner in matched_owners {
            if previous_owner == Some(*owner) {
                continue;
            }
            previous_owner = Some(*owner);
            let range = &self.events[*owner].range;
            if ranges.last() != Some(range) {
                ranges.push(range.clone());
            }
        }
        (!ranges.is_empty()).then(|| QuoteMatch {
            text: quote.to_string(),
            ranges,
        })
    }
}

fn convert_event(event: Event<'_>) -> MarkdownEvent {
    match event {
        Event::Start(tag) => MarkdownEvent::Start(convert_tag(tag)),
        Event::End(tag) => MarkdownEvent::End {
            block: is_block_end(tag),
        },
        Event::Text(text) => MarkdownEvent::Text(text.into_string()),
        Event::Code(text) => MarkdownEvent::Code(text.into_string()),
        Event::InlineMath(text) => MarkdownEvent::Math {
            display: false,
            text: text.into_string(),
        },
        Event::DisplayMath(text) => MarkdownEvent::Math {
            display: true,
            text: text.into_string(),
        },
        Event::Html(text) => MarkdownEvent::Html {
            inline: false,
            text: text.into_string(),
        },
        Event::InlineHtml(text) => MarkdownEvent::Html {
            inline: true,
            text: text.into_string(),
        },
        Event::FootnoteReference(label) => MarkdownEvent::FootnoteReference(label.into_string()),
        Event::SoftBreak => MarkdownEvent::SoftBreak,
        Event::HardBreak => MarkdownEvent::HardBreak,
        Event::Rule => MarkdownEvent::Rule,
        Event::TaskListMarker(checked) => MarkdownEvent::TaskListMarker(checked),
    }
}

fn push_event(
    events: &mut Vec<SourceEvent>,
    event: MarkdownEvent,
    range: Range<usize>,
) -> Result<(), MarkdownError> {
    if events.len() >= MAX_EVENTS {
        return Err(MarkdownError::TooManyEvents);
    }
    events.push(SourceEvent { event, range });
    Ok(())
}

#[derive(Clone, Debug)]
struct MathSpan {
    range: Range<usize>,
    content: String,
    display: bool,
}

#[derive(Debug, Default)]
struct DocumentStructure {
    code_ranges: Vec<Range<usize>>,
    inline_containers: Vec<Range<usize>>,
}

struct ContainerFrame {
    candidate: bool,
    range: Option<Range<usize>>,
}

fn is_inline_container_start(tag: &Tag<'_>) -> bool {
    matches!(
        tag,
        Tag::Paragraph
            | Tag::Heading { .. }
            | Tag::TableCell
            | Tag::DefinitionListTitle
            | Tag::DefinitionListDefinition
            | Tag::Item
            | Tag::FootnoteDefinition(_)
    )
}

fn is_block_start(tag: &Tag<'_>) -> bool {
    matches!(
        tag,
        Tag::Paragraph
            | Tag::Heading { .. }
            | Tag::BlockQuote(_)
            | Tag::CodeBlock(_)
            | Tag::HtmlBlock
            | Tag::List(_)
            | Tag::Item
            | Tag::FootnoteDefinition(_)
            | Tag::DefinitionList
            | Tag::DefinitionListTitle
            | Tag::DefinitionListDefinition
            | Tag::Table(_)
            | Tag::TableHead
            | Tag::TableRow
            | Tag::TableCell
            | Tag::MetadataBlock(_)
    )
}

fn accumulate_inline(frames: &mut [ContainerFrame], range: &Range<usize>) {
    let Some(frame) = frames.last_mut() else {
        return;
    };
    if !frame.candidate {
        return;
    }
    match &mut frame.range {
        Some(existing) => {
            existing.start = existing.start.min(range.start);
            existing.end = existing.end.max(range.end);
        }
        None => frame.range = Some(range.clone()),
    }
}

fn analyze_structure(source: &str, options: Options) -> DocumentStructure {
    let mut structure = DocumentStructure::default();
    let mut frames: Vec<ContainerFrame> = Vec::new();
    let mut code_depth = 0usize;
    for (event, range) in Parser::new_ext(source, options).into_offset_iter() {
        match event {
            Event::Start(tag) => {
                let code_block = matches!(tag, Tag::CodeBlock(_));
                if code_block {
                    code_depth += 1;
                    structure.code_ranges.push(range.clone());
                }
                if is_block_start(&tag) {
                    frames.push(ContainerFrame {
                        candidate: is_inline_container_start(&tag),
                        range: None,
                    });
                } else if code_depth > 0 {
                    if let Some(last) = structure.code_ranges.last_mut() {
                        last.end = last.end.max(range.end);
                    }
                } else {
                    accumulate_inline(&mut frames, &range);
                }
            }
            Event::End(end) => {
                if matches!(end, TagEnd::CodeBlock) {
                    if let Some(last) = structure.code_ranges.last_mut() {
                        last.end = last.end.max(range.end);
                    }
                    code_depth = code_depth.saturating_sub(1);
                    frames.pop();
                } else if is_block_end(end) {
                    if let Some(frame) = frames.pop() {
                        if frame.candidate {
                            if let Some(container) = frame.range {
                                structure.inline_containers.push(container);
                            }
                        }
                    }
                } else if code_depth > 0 {
                    if let Some(last) = structure.code_ranges.last_mut() {
                        last.end = last.end.max(range.end);
                    }
                } else {
                    accumulate_inline(&mut frames, &range);
                }
            }
            Event::Code(_) if code_depth == 0 => {
                structure.code_ranges.push(range.clone());
                accumulate_inline(&mut frames, &range);
            }
            _ => {
                if code_depth > 0 {
                    if let Some(last) = structure.code_ranges.last_mut() {
                        last.end = last.end.max(range.end);
                    }
                } else {
                    accumulate_inline(&mut frames, &range);
                }
            }
        }
    }
    sort_and_merge(&mut structure.code_ranges);
    structure.inline_containers.sort_by_key(|range| range.start);
    structure
}

fn sort_and_merge(ranges: &mut Vec<Range<usize>>) {
    ranges.sort_by_key(|range| range.start);
    let mut merged: Vec<Range<usize>> = Vec::with_capacity(ranges.len());
    for range in ranges.drain(..) {
        if let Some(last) = merged.last_mut() {
            if range.start <= last.end {
                last.end = last.end.max(range.end);
                continue;
            }
        }
        merged.push(range);
    }
    *ranges = merged;
}

fn choose_math_sentinel(source: &str) -> u8 {
    let bytes = source.as_bytes();
    (1u8..=8)
        .chain(14..=31)
        .find(|candidate| !bytes.contains(candidate))
        .unwrap_or(1)
}

fn split_math_text(
    events: &mut Vec<SourceEvent>,
    text: &str,
    range: &Range<usize>,
    overlaps: &[&MathSpan],
    source: &str,
    sentinel: u8,
) -> Result<(), MarkdownError> {
    let marker_char = char::from(sentinel);
    let mut cursor = 0usize;
    let mut source_cursor = range.start;
    for span in overlaps {
        let remaining = &text[cursor..];
        let marker = remaining.find(marker_char).unwrap_or(0);
        let prefix = &remaining[..marker];
        if !prefix.is_empty() {
            push_event(
                events,
                MarkdownEvent::Text(prefix.to_string()),
                source_cursor..span.range.start,
            )?;
        }
        let consumed = span.range.len();
        cursor = cursor.saturating_add(marker).saturating_add(consumed);
        if cursor > text.len() {
            let raw = source
                .get(span.range.clone())
                .unwrap_or(&span.content)
                .to_string();
            push_event(
                events,
                MarkdownEvent::Math {
                    display: span.display,
                    text: raw,
                },
                span.range.clone(),
            )?;
        } else {
            push_event(
                events,
                MarkdownEvent::Math {
                    display: span.display,
                    text: span.content.clone(),
                },
                span.range.clone(),
            )?;
        }
        source_cursor = span.range.end;
    }
    if cursor < text.len() {
        push_event(
            events,
            MarkdownEvent::Text(text[cursor..].to_string()),
            source_cursor..range.end,
        )?;
    }
    Ok(())
}

fn build_math_shadow(source: &str, spans: &[MathSpan], sentinel: u8) -> String {
    let mut bytes = source.as_bytes().to_vec();
    for span in spans {
        let len = span.range.len();
        if len == 0 {
            continue;
        }
        bytes[span.range.start] = sentinel;
        for byte in &mut bytes[span.range.start + 1..span.range.end] {
            *byte = b'q';
        }
        bytes[span.range.end - 1] = sentinel;
    }
    String::from_utf8(bytes).expect("math shadow remains valid UTF-8")
}

fn scan_math_spans(source: &str, structure: &DocumentStructure) -> Vec<MathSpan> {
    let lines = collect_lines(source);
    let mut protected = structure.code_ranges.clone();
    let mut spans = Vec::new();
    let mut code_index = 0usize;
    let mut index = 0usize;
    while index < lines.len() {
        let line = &lines[index];
        while code_index < structure.code_ranges.len()
            && structure.code_ranges[code_index].end <= line.start
        {
            code_index += 1;
        }
        if let Some(range) = structure.code_ranges.get(code_index) {
            if range.start <= line.start && line.start < range.end {
                index += 1;
                continue;
            }
        }
        let text = &source[line.start..line.content_end];
        let leading = text
            .bytes()
            .take_while(|byte| *byte == b' ' || *byte == b'\t')
            .count();
        let trimmed = &text[leading..];
        if leading <= 3 && trimmed.starts_with("$$") {
            let trimmed_end = trimmed.trim_end();
            if trimmed_end.len() > 4 && trimmed_end.ends_with("$$") {
                let content_start = line.start + leading + 2;
                let content_end = line.start + leading + trimmed_end.len() - 2;
                let range_end = line.start + leading + trimmed_end.len();
                if content_start <= content_end {
                    spans.push(MathSpan {
                        range: line.start..range_end,
                        content: source[content_start..content_end].to_string(),
                        display: true,
                    });
                    protected.push(line.start..line.next_start.min(source.len()));
                    index += 1;
                    continue;
                }
            } else if let Some(closing) = (index + 1..lines.len())
                .find(|next| source[lines[*next].start..lines[*next].content_end].trim() == "$$")
            {
                let content_start = line.start + leading + 2;
                let content_end = lines[closing].start;
                let range_end = lines[closing].content_end;
                if content_start <= content_end {
                    spans.push(MathSpan {
                        range: line.start..range_end,
                        content: source[content_start..content_end].trim().to_string(),
                        display: true,
                    });
                    protected.push(line.start..lines[closing].next_start.min(source.len()));
                    index = closing + 1;
                    continue;
                }
            }
        }
        index += 1;
    }
    sort_and_merge(&mut protected);
    scan_inline_math(source, &structure.inline_containers, &protected, &mut spans);
    spans.sort_by_key(|span| span.range.start);
    spans
}

struct LineOffsets {
    start: usize,
    content_end: usize,
    next_start: usize,
}

fn collect_lines(source: &str) -> Vec<LineOffsets> {
    let bytes = source.as_bytes();
    let mut lines = Vec::new();
    let mut start = 0usize;
    while start < bytes.len() {
        let newline = bytes[start..]
            .iter()
            .position(|byte| *byte == b'\n')
            .map(|offset| start + offset);
        let (content_end, next_start) = match newline {
            Some(position) => {
                let content_end = if position > start && bytes[position - 1] == b'\r' {
                    position - 1
                } else {
                    position
                };
                (content_end, position + 1)
            }
            None => (bytes.len(), bytes.len()),
        };
        lines.push(LineOffsets {
            start,
            content_end,
            next_start,
        });
        start = next_start;
    }
    lines
}

fn scan_inline_math(
    source: &str,
    containers: &[Range<usize>],
    protected: &[Range<usize>],
    spans: &mut Vec<MathSpan>,
) {
    let bytes = source.as_bytes();
    let mut protected_index = 0usize;
    for container in containers {
        let mut index = container.start;
        while index < container.end {
            while protected_index < protected.len() && protected[protected_index].end <= index {
                protected_index += 1;
            }
            if let Some(range) = protected.get(protected_index) {
                if range.start <= index && index < range.end {
                    index = range.end.min(container.end);
                    continue;
                }
            }
            match bytes[index] {
                b'\\' => {
                    index += 1;
                    if index < container.end {
                        index += 1;
                    }
                }
                b'`' => {
                    let run = bytes[index..container.end]
                        .iter()
                        .take_while(|byte| **byte == b'`')
                        .count();
                    let mut cursor = index + run;
                    let mut closing = None;
                    while cursor < container.end {
                        if bytes[cursor] == b'`' {
                            let closing_run = bytes[cursor..container.end]
                                .iter()
                                .take_while(|byte| **byte == b'`')
                                .count();
                            if closing_run == run {
                                closing = Some(cursor + closing_run);
                                break;
                            }
                            cursor += closing_run;
                        } else {
                            cursor += 1;
                        }
                    }
                    index = closing.unwrap_or(index + run);
                }
                b'$' => {
                    if bytes.get(index + 1) == Some(&b'$') {
                        index += 2;
                        continue;
                    }
                    let mut end = index + 1;
                    let mut found = None;
                    let mut lookahead_protected = protected_index;
                    while end < container.end {
                        while lookahead_protected < protected.len()
                            && protected[lookahead_protected].end <= end
                        {
                            lookahead_protected += 1;
                        }
                        if let Some(range) = protected.get(lookahead_protected) {
                            if range.start <= end && end < range.end {
                                end = range.end.min(container.end);
                                continue;
                            }
                        }
                        if bytes[end] == b'$' && bytes.get(end.wrapping_sub(1)) != Some(&b'\\') {
                            found = Some(end);
                            break;
                        }
                        if bytes[end] == b'\n' && is_blank_line_after(bytes, end + 1) {
                            break;
                        }
                        end += 1;
                    }
                    if let Some(end) = found {
                        if end > index + 1 {
                            spans.push(MathSpan {
                                range: index..end + 1,
                                content: source[index + 1..end].to_string(),
                                display: false,
                            });
                            index = end + 1;
                        } else {
                            index += 1;
                        }
                    } else {
                        index += 1;
                    }
                }
                _ => {
                    index += 1;
                }
            }
        }
    }
}

fn is_blank_line_after(bytes: &[u8], start: usize) -> bool {
    let mut index = start;
    while index < bytes.len() && bytes[index] != b'\n' {
        if bytes[index] != b' ' && bytes[index] != b'\t' && bytes[index] != b'\r' {
            return false;
        }
        index += 1;
    }
    true
}

fn convert_tag(tag: Tag<'_>) -> Element {
    match tag {
        Tag::Paragraph => Element::Paragraph,
        Tag::Heading {
            level, id, classes, ..
        } => Element::Heading {
            level: level.into(),
            id: id.map(String::from),
            classes: classes.into_iter().map(String::from).collect(),
        },
        Tag::BlockQuote(kind) => Element::BlockQuote(kind.map(Into::into)),
        Tag::CodeBlock(kind) => Element::CodeBlock(match kind {
            CmarkCodeBlockKind::Indented => CodeBlockKind::Indented,
            CmarkCodeBlockKind::Fenced(language) => {
                let language = language.trim();
                CodeBlockKind::Fenced((!language.is_empty()).then(|| language.to_string()))
            }
        }),
        Tag::HtmlBlock => Element::HtmlBlock,
        Tag::List(start) => Element::List(start),
        Tag::Item => Element::Item,
        Tag::FootnoteDefinition(label) => Element::FootnoteDefinition(String::from(label)),
        Tag::DefinitionList => Element::DefinitionList,
        Tag::DefinitionListTitle => Element::DefinitionListTitle,
        Tag::DefinitionListDefinition => Element::DefinitionListDefinition,
        Tag::Table(alignments) => Element::Table(alignments.into_iter().map(Into::into).collect()),
        Tag::TableHead => Element::TableHead,
        Tag::TableRow => Element::TableRow,
        Tag::TableCell => Element::TableCell,
        Tag::Emphasis => Element::Emphasis,
        Tag::Strong => Element::Strong,
        Tag::Strikethrough => Element::Strikethrough,
        Tag::Superscript => Element::Superscript,
        Tag::Subscript => Element::Subscript,
        Tag::Link {
            dest_url, title, ..
        } => Element::Link {
            target: LinkTarget::parse(&dest_url),
            title: title.into_string(),
        },
        Tag::Image {
            dest_url, title, ..
        } => Element::Image {
            target: LinkTarget::parse(&dest_url),
            title: title.into_string(),
        },
        Tag::MetadataBlock(kind) => Element::MetadataBlock(kind.into()),
    }
}

fn is_block_end(end: TagEnd) -> bool {
    matches!(
        end,
        TagEnd::Paragraph
            | TagEnd::Heading(_)
            | TagEnd::BlockQuote(_)
            | TagEnd::CodeBlock
            | TagEnd::HtmlBlock
            | TagEnd::List(_)
            | TagEnd::Item
            | TagEnd::FootnoteDefinition
            | TagEnd::DefinitionList
            | TagEnd::DefinitionListTitle
            | TagEnd::DefinitionListDefinition
            | TagEnd::Table
            | TagEnd::TableHead
            | TagEnd::TableRow
            | TagEnd::TableCell
            | TagEnd::MetadataBlock(_)
    )
}

fn normalize(text: &str) -> String {
    text.chars()
        .filter(|character| !character.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect()
}

fn append_normalized(output: &mut String, owners: &mut Vec<usize>, text: &str, owner: usize) {
    for character in text.chars().filter(|character| !character.is_whitespace()) {
        for lowercase in character.to_lowercase() {
            let mut buffer = [0; 4];
            output.push_str(lowercase.encode_utf8(&mut buffer));
            owners.resize(output.len(), owner);
        }
    }
}
