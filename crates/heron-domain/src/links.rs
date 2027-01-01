use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::paths::is_safe_relative;

mod parameters;

/// Keep plain quote-based registries compatible with the v3 reader.
pub const LINKS_SCHEMA: u32 = 3;
pub const DRAWING_SCHEMA: u32 = 4;
pub const CUSTOM_PORTS_SCHEMA: u32 = 5;
pub const FRAME_LINKS_SCHEMA: u32 = 6;
pub const LINKS_SCHEMA_V1: u32 = 1;
const LINKS_SCHEMA_V2: u32 = 2;
pub const LINKS_PATH: &str = "theory/links.yaml";
const MAX_QUOTE_TEXT: usize = 8192;
const MAX_CONTEXT: usize = 256;
const MAX_SNIPPET: usize = 4096;
const MAX_NOTE: usize = 4096;
const MAX_LABEL: usize = 200;
const MAX_SUMMARY: usize = 2000;
const MAX_ID: usize = 128;
const MAX_REGION_TONE: u8 = 7;
pub const MAX_FRAME_PORTS_PER_OWNER: usize = 32;
pub const MAX_FRAME_PORTS: usize = 4096;

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct LinksFile {
    pub schema: u32,
    #[serde(default)]
    pub regions: Vec<Region>,
    /// Independently drawn source endpoints. A link embeds the same anchor,
    /// so removing the last connection preserves the original block and color.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub code_blocks: Vec<CodeBlock>,
    #[serde(default)]
    pub links: Vec<Link>,
    #[serde(default)]
    pub evidence: Vec<Evidence>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub frame_ports: Vec<FramePortSet>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub port_bindings: Vec<PortBinding>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub frame_links: Vec<FrameLink>,
}

impl Default for LinksFile {
    fn default() -> Self {
        Self {
            schema: LINKS_SCHEMA,
            regions: Vec::new(),
            code_blocks: Vec::new(),
            links: Vec::new(),
            evidence: Vec::new(),
            frame_ports: Vec::new(),
            port_bindings: Vec::new(),
            frame_links: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct FrameLink {
    pub id: String,
    pub from_region_id: String,
    pub to_region_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_port: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_port: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<u8>,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
}

#[derive(
    Debug, Clone, Copy, Serialize, Deserialize, specta::Type, PartialEq, Eq, PartialOrd, Ord, Hash,
)]
#[serde(rename_all = "lowercase")]
pub enum FrameSide {
    Top,
    Right,
    Bottom,
    Left,
}

#[derive(
    Debug, Clone, Serialize, Deserialize, specta::Type, PartialEq, Eq, PartialOrd, Ord, Hash,
)]
#[serde(deny_unknown_fields)]
pub struct FramePort {
    pub id: String,
    pub side: FrameSide,
    pub offset_milli: u16,
}

#[derive(
    Debug, Clone, Serialize, Deserialize, specta::Type, PartialEq, Eq, PartialOrd, Ord, Hash,
)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum FrameOwner {
    Region {
        id: String,
    },
    Code {
        path: String,
        start: u32,
        end: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        start_column: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        end_column: Option<u32>,
        hash: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct FramePortSet {
    pub owner: FrameOwner,
    pub ports: Vec<FramePort>,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PortBinding {
    pub link_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paper_port: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code_port: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FrameEndpoint {
    Region(String),
    Code(String),
}

impl FrameOwner {
    pub fn region(id: impl Into<String>) -> Self {
        Self::Region { id: id.into() }
    }

    pub fn code(code: &CodeAnchor) -> Self {
        Self::Code {
            path: code.path.clone(),
            start: code.start,
            end: code.end,
            start_column: code.start_column,
            end_column: code.end_column,
            hash: code.hash.clone(),
        }
    }

    pub fn matches_code(&self, code: &CodeAnchor) -> bool {
        match self {
            Self::Region { .. } => false,
            Self::Code {
                path,
                start,
                end,
                start_column,
                end_column,
                hash,
            } => {
                path == &code.path
                    && start == &code.start
                    && end == &code.end
                    && start_column == &code.start_column
                    && end_column == &code.end_column
                    && hash == &code.hash
            }
        }
    }
}

impl From<&CodeAnchor> for FrameOwner {
    fn from(code: &CodeAnchor) -> Self {
        Self::code(code)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Region {
    pub id: String,
    #[serde(default)]
    pub parent_id: Option<String>,
    pub theory: TheoryRange,
    pub kind: RegionKind,
    pub label: String,
    pub summary: String,
    pub source: Source,
    pub review: Review,
    #[serde(default)]
    pub muted: bool,
    /// Palette tone (0..=7) for the region identity color.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<u8>,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct TheoryRange {
    pub path: String,
    #[serde(default)]
    pub heading: Vec<String>,
    pub start: QuoteAnchor,
    pub end: QuoteAnchor,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub area: Option<PageArea>,
}

/// One-based PDF page. Coordinates are millionths of the page after rotation.
/// Never reuse an area on a different revision of a paper.
#[derive(Debug, Clone, Serialize, Deserialize, specta::Type, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PageArea {
    pub page: u32,
    pub left: u32,
    pub top: u32,
    pub right: u32,
    pub bottom: u32,
    pub digest: String,
}

impl PageArea {
    pub fn strictly_contains(&self, inner: &Self) -> bool {
        self.page == inner.page
            && self.digest == inner.digest
            && self.left <= inner.left
            && self.top <= inner.top
            && self.right >= inner.right
            && self.bottom >= inner.bottom
            && self != inner
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct CodeBlock {
    pub id: String,
    pub color: u8,
    pub code: CodeAnchor,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Link {
    pub id: String,
    #[serde(default)]
    pub region_id: Option<String>,
    #[serde(default)]
    pub role: Role,
    pub theory: TheoryAnchor,
    pub code: CodeAnchor,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub source: Source,
    #[serde(default)]
    pub review: Review,
    #[serde(default)]
    pub muted: bool,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Evidence {
    pub id: String,
    #[serde(default)]
    pub link_id: Option<String>,
    #[serde(default)]
    pub region_id: Option<String>,
    /// Project-relative path to an experiment artifact or output file.
    pub path: String,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct TheoryAnchor {
    pub path: String,
    #[serde(default)]
    pub heading: Vec<String>,
    pub quote: QuoteAnchor,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct QuoteAnchor {
    pub text: String,
    #[serde(default)]
    pub prefix: String,
    #[serde(default)]
    pub suffix: String,
    #[serde(default = "default_ordinal")]
    pub ordinal: u32,
    pub hash: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct CodeAnchor {
    pub path: String,
    #[serde(default)]
    pub symbol: Option<String>,
    #[serde(default)]
    pub language: Option<String>,
    pub start: u32,
    pub end: u32,
    /// 1-based inclusive column of the first selected character. Absent on anchors written before columns were stored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_column: Option<u32>,
    /// Exclusive UTF-16 column. A value of 1 includes the remainder of the last stored line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_column: Option<u32>,
    #[serde(default)]
    pub snippet: String,
    pub hash: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, specta::Type, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum RegionKind {
    Assumption,
    Definition,
    Derivation,
    Objective,
    Algorithm,
    Experiment,
    Caveat,
    Other,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, specta::Type, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    #[default]
    Implements,
    Assumes,
    Validates,
    Caveat,
    Reference,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, specta::Type, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    #[default]
    User,
    Agent,
    Import,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, specta::Type, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Review {
    Draft,
    #[default]
    Confirmed,
}

fn default_ordinal() -> u32 {
    1
}

impl Role {
    fn as_str(self) -> &'static str {
        match self {
            Self::Implements => "implements",
            Self::Assumes => "assumes",
            Self::Validates => "validates",
            Self::Caveat => "caveat",
            Self::Reference => "reference",
        }
    }
}

mod compare;
mod edit;
mod parse;
mod sanitize;
mod validate;
mod yaml;
use compare::*;
use sanitize::*;
use validate::*;
use yaml::*;

pub use compare::{
    compare_code_blocks, compare_evidence, compare_frame_links, compare_frame_ports, compare_links,
    compare_port_bindings, compare_regions,
};
pub use parse::{parse_links, parse_links_lenient};
pub use sanitize::sanitize_frame_link_color;
pub use validate::association_identity;
pub use yaml::links_yaml;

#[cfg(test)]
mod tests;
