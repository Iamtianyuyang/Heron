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
mod convert;
mod lines;
mod math;
mod structure;

use convert::*;
use lines::*;
use math::*;
use structure::*;
