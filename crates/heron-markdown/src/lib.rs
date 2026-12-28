mod error;
mod link;
mod math;
mod model;
mod parse;

pub use error::MarkdownError;
pub use link::LinkTarget;
pub use math::{
    MathAccent, MathAlignment, MathDiagnostic, MathDiagnosticKind, MathFormula, MathLayout,
    MathNode, MathStyle, MAX_MATH_DEPTH, MAX_MATH_TOKENS,
};
pub use model::{
    slugify_heading, Block, BlockKind, Definition, DefinitionEntry, Heading, InlineSpan,
    InlineSpanKind, LinkReference, LinkUsage, ListItem, MarkdownModel, TableCell,
};
pub use parse::{
    Alignment, BlockQuoteKind, CodeBlockKind, Element, HeadingLevel, MarkdownDocument,
    MarkdownEvent, MetadataBlockKind, QuoteMatch, SourceEvent, MAX_EVENTS, MAX_SOURCE_BYTES,
};
