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

impl LinksFile {
    pub fn canonical_schema(&self) -> u32 {
        if self.schema == FRAME_LINKS_SCHEMA || !self.frame_links.is_empty() {
            FRAME_LINKS_SCHEMA
        } else if self.schema == CUSTOM_PORTS_SCHEMA
            || !self.frame_ports.is_empty()
            || !self.port_bindings.is_empty()
        {
            CUSTOM_PORTS_SCHEMA
        } else if self.schema == DRAWING_SCHEMA
            || !self.code_blocks.is_empty()
            || self.regions.iter().any(|r| r.theory.area.is_some())
        {
            DRAWING_SCHEMA
        } else {
            LINKS_SCHEMA
        }
    }

    pub fn sort(&mut self) {
        self.code_blocks.sort_by(compare_code_blocks);
        self.regions.sort_by(compare_regions);
        self.evidence.sort_by(compare_evidence);
        self.links.sort_by(compare_links);
        for set in &mut self.frame_ports {
            set.ports.sort();
        }
        self.frame_ports.sort_by(compare_frame_ports);
        self.port_bindings.sort_by(compare_port_bindings);
        self.frame_links.sort_by(compare_frame_links);
    }

    pub fn frame_owner(&self, endpoint: &FrameEndpoint) -> Option<FrameOwner> {
        match endpoint {
            FrameEndpoint::Region(id) => self
                .regions
                .iter()
                .find(|region| &region.id == id)
                .map(|region| FrameOwner::region(&region.id)),
            FrameEndpoint::Code(id) => self
                .code_blocks
                .iter()
                .find(|block| &block.id == id)
                .map(|block| FrameOwner::code(&block.code))
                .or_else(|| {
                    self.links
                        .iter()
                        .find(|link| &link.id == id && !link.muted)
                        .map(|link| FrameOwner::code(&link.code))
                }),
        }
    }

    pub fn frame_ports_for_owner(&self, owner: &FrameOwner) -> &[FramePort] {
        self.frame_ports
            .iter()
            .find(|set| &set.owner == owner)
            .map_or(&[], |set| set.ports.as_slice())
    }

    pub fn frame_ports_for_endpoint(&self, endpoint: &FrameEndpoint) -> Option<&[FramePort]> {
        let owner = self.frame_owner(endpoint)?;
        Some(self.frame_ports_for_owner(&owner))
    }

    pub fn frame_port(&self, owner: &FrameOwner, port_id: &str) -> Option<&FramePort> {
        self.frame_ports_for_owner(owner)
            .iter()
            .find(|port| port.id == port_id)
    }

    pub fn port_binding(&self, link_id: &str) -> Option<&PortBinding> {
        self.port_bindings
            .iter()
            .find(|binding| binding.link_id == link_id)
    }

    pub fn validate(&self) -> Result<(), String> {
        if !matches!(
            self.schema,
            LINKS_SCHEMA_V1
                | LINKS_SCHEMA_V2
                | LINKS_SCHEMA
                | DRAWING_SCHEMA
                | CUSTOM_PORTS_SCHEMA
                | FRAME_LINKS_SCHEMA
        ) {
            return Err(format!(
                "unsupported theory/links.yaml schema {}, expected 1 through {FRAME_LINKS_SCHEMA}",
                self.schema,
            ));
        }
        if self.schema < FRAME_LINKS_SCHEMA && !self.frame_links.is_empty() {
            return Err(format!("schema {} cannot carry frame links", self.schema));
        }
        if self.schema == LINKS_SCHEMA_V1 && !self.evidence.is_empty() {
            return Err("schema 1 cannot carry evidence entries".to_string());
        }
        if self.schema < CUSTOM_PORTS_SCHEMA
            && (!self.frame_ports.is_empty() || !self.port_bindings.is_empty())
        {
            return Err(format!(
                "schema {} cannot carry custom frame ports or port bindings",
                self.schema
            ));
        }
        if self.regions.len() > 10_000
            || self.links.len() > 100_000
            || self.evidence.len() > 10_000
            || self.code_blocks.len() > 10_000
            || self.frame_ports.len() > MAX_FRAME_PORTS
            || self.port_bindings.len() > 100_000
            || self.frame_links.len() > 100_000
        {
            return Err("theory/links.yaml is too large".to_string());
        }
        let mut code_ids = HashSet::new();
        for block in &self.code_blocks {
            if let Some(issue) = block_issue(block) {
                return Err(format!(
                    "theory/links.yaml：代码块 `{}` 的{issue}",
                    block.id
                ));
            }
            if !code_ids.insert(&block.id) {
                return Err(format!("duplicate code block id `{}`", block.id));
            }
        }
        let mut region_ids = HashSet::new();
        for region in &self.regions {
            if let Some(issue) = region_issue(region) {
                return Err(format!("theory/links.yaml：区域 `{}` 的{issue}", region.id));
            }
            if !region_ids.insert(region.id.as_str()) {
                return Err(format!("duplicate region id `{}`", region.id));
            }
        }
        // Parent chains are walked with a memo of ids already proven to end
        // without a cycle, so validating a deep chain stays linear instead of
        // rescanning every parent for every region.
        let parents: HashMap<&str, Option<&str>> = self
            .regions
            .iter()
            .map(|region| (region.id.as_str(), region.parent_id.as_deref()))
            .collect();
        let mut resolved: HashSet<&str> = HashSet::new();
        let mut on_path: HashSet<&str> = HashSet::new();
        for region in &self.regions {
            if let Some(parent) = &region.parent_id {
                if parent == &region.id {
                    return Err(format!("region `{}` cannot be its own parent", region.id));
                }
                if !region_ids.contains(parent.as_str()) {
                    return Err(format!(
                        "region `{}` references missing parent `{parent}`",
                        region.id
                    ));
                }
            }
            on_path.clear();
            let mut path: Vec<&str> = Vec::new();
            let mut current = region.parent_id.as_deref();
            while let Some(id) = current {
                if resolved.contains(id) {
                    break;
                }
                if !on_path.insert(id) {
                    return Err(format!("region `{}` has a parent cycle", region.id));
                }
                path.push(id);
                current = parents.get(id).copied().flatten();
            }
            resolved.extend(path);
        }

        let mut link_ids = HashSet::new();
        let mut edges = HashSet::new();
        for link in &self.links {
            if let Some(issue) = link_issue(link) {
                return Err(format!("theory/links.yaml：关联 `{}` 的{issue}", link.id));
            }
            if code_ids.contains(&link.id) {
                return Err(format!("conflicting code block and link id `{}`", link.id));
            }
            if !link_ids.insert(link.id.as_str()) {
                return Err(format!("duplicate link id `{}`", link.id));
            }
            if let Some(region_id) = &link.region_id {
                if !region_ids.contains(region_id.as_str()) {
                    return Err(format!(
                        "link `{}` references missing region `{region_id}`",
                        link.id
                    ));
                }
            }
            if !edges.insert(association_identity(link)) {
                return Err(format!("duplicate association `{}`", link.id));
            }
        }

        let mut evidence_ids = HashSet::new();
        for evidence in &self.evidence {
            if let Some(issue) = evidence_issue(evidence) {
                return Err(format!(
                    "theory/links.yaml：证据 `{}` 的{issue}",
                    evidence.id
                ));
            }
            if !evidence_ids.insert(evidence.id.as_str()) {
                return Err(format!("duplicate evidence id `{}`", evidence.id));
            }
            if let Some(link_id) = &evidence.link_id {
                if !link_ids.contains(link_id.as_str()) {
                    return Err(format!(
                        "evidence `{}` references missing link `{link_id}`",
                        evidence.id
                    ));
                }
            }
            if let Some(region_id) = &evidence.region_id {
                if !region_ids.contains(region_id.as_str()) {
                    return Err(format!(
                        "evidence `{}` references missing region `{region_id}`",
                        evidence.id
                    ));
                }
            }
        }
        let mut frame_link_ids = HashSet::new();
        let mut frame_link_pairs = HashSet::new();
        for frame_link in &self.frame_links {
            if !valid_id(&frame_link.id) {
                return Err(format!(
                    "theory/links.yaml：框间关联 `{}` 的 id 无效",
                    frame_link.id
                ));
            }
            if !frame_link_ids.insert(frame_link.id.as_str()) {
                return Err(format!("duplicate frame link id `{}`", frame_link.id));
            }
            if !region_ids.contains(frame_link.from_region_id.as_str())
                || !region_ids.contains(frame_link.to_region_id.as_str())
            {
                return Err(format!(
                    "frame link `{}` references a missing region",
                    frame_link.id
                ));
            }
            if frame_link.from_region_id == frame_link.to_region_id {
                return Err(format!(
                    "frame link `{}` connects a frame to itself",
                    frame_link.id
                ));
            }
            if !frame_link_pairs.insert(frame_link_pair(frame_link)) {
                return Err(format!("duplicate frame link `{}`", frame_link.id));
            }
            if frame_link
                .color
                .is_some_and(|color| color > MAX_REGION_TONE)
            {
                return Err(format!(
                    "frame link `{}` color is out of range",
                    frame_link.id
                ));
            }
        }
        self.validate_custom_ports(&link_ids)?;
        Ok(())
    }

    fn validate_custom_ports(&self, link_ids: &HashSet<&str>) -> Result<(), String> {
        let mut seen_port_ids: HashMap<&str, &FrameOwner> = HashMap::new();
        let mut total_ports = 0usize;
        let mut seen_owners = HashSet::new();
        for set in &self.frame_ports {
            if !seen_owners.insert(&set.owner) {
                return Err("duplicate custom frame port owner".to_string());
            }
            if set.ports.is_empty() {
                return Err("custom frame port set cannot be empty".to_string());
            }
            if set.ports.len() > MAX_FRAME_PORTS_PER_OWNER {
                return Err(format!(
                    "custom frame has more than {MAX_FRAME_PORTS_PER_OWNER} ports"
                ));
            }
            let owner_exists = match &set.owner {
                FrameOwner::Region { id } => self.regions.iter().any(|region| &region.id == id),
                FrameOwner::Code { .. } => self
                    .code_blocks
                    .iter()
                    .map(|block| &block.code)
                    .chain(self.links.iter().map(|link| &link.code))
                    .any(|code| set.owner.matches_code(code)),
            };
            if !owner_exists {
                return Err("custom frame port owner does not exist".to_string());
            }
            let mut positions = HashSet::new();
            for port in &set.ports {
                if !valid_id(&port.id) {
                    return Err(format!("invalid custom frame port id `{}`", port.id));
                }
                if port.offset_milli > 1000 {
                    return Err(format!(
                        "custom frame port `{}` offset must be between 0 and 1000",
                        port.id
                    ));
                }
                if !positions.insert((port.side, port.offset_milli)) {
                    return Err(format!(
                        "duplicate custom frame port position on `{}`",
                        port.id
                    ));
                }
                if seen_port_ids.insert(&port.id, &set.owner).is_some() {
                    return Err(format!("duplicate custom frame port id `{}`", port.id));
                }
                total_ports += 1;
                if total_ports > MAX_FRAME_PORTS {
                    return Err(format!(
                        "custom frame ports exceed the total limit of {MAX_FRAME_PORTS}"
                    ));
                }
            }
        }
        for frame_link in &self.frame_links {
            for (port_id, region_id, label) in [
                (&frame_link.from_port, &frame_link.from_region_id, "from"),
                (&frame_link.to_port, &frame_link.to_region_id, "to"),
            ] {
                let Some(port_id) = port_id else {
                    continue;
                };
                let owner = seen_port_ids
                    .get(port_id.as_str())
                    .copied()
                    .ok_or_else(|| {
                        format!(
                            "frame link `{}` {label} port `{port_id}` does not exist",
                            frame_link.id
                        )
                    })?;
                if !matches!(owner, FrameOwner::Region { id } if id == region_id) {
                    return Err(format!(
                        "frame link `{}` {label} port `{port_id}` belongs to another frame",
                        frame_link.id
                    ));
                }
            }
        }
        if self.port_bindings.is_empty() {
            return Ok(());
        }

        let mut seen_links = HashSet::new();
        for binding in &self.port_bindings {
            if !seen_links.insert(binding.link_id.as_str()) {
                return Err(format!(
                    "duplicate port binding for link `{}`",
                    binding.link_id
                ));
            }
            if !link_ids.contains(binding.link_id.as_str()) {
                return Err(format!(
                    "port binding references missing link `{}`",
                    binding.link_id
                ));
            }
            let link = self
                .links
                .iter()
                .find(|link| link.id == binding.link_id)
                .ok_or_else(|| "validated link disappeared".to_string())?;
            if binding.paper_port.is_none() && binding.code_port.is_none() {
                return Err(format!(
                    "port binding for link `{}` has no selected port",
                    binding.link_id
                ));
            }
            if let Some(port_id) = &binding.paper_port {
                let owner = seen_port_ids
                    .get(port_id.as_str())
                    .copied()
                    .ok_or_else(|| format!("port binding references missing port `{port_id}`"))?;
                let matches_region = matches!(
                    owner,
                    FrameOwner::Region { id } if link.region_id.as_deref() == Some(id.as_str())
                );
                if !matches_region {
                    return Err(format!(
                        "link `{}` paper port `{port_id}` belongs to another frame",
                        link.id
                    ));
                }
            }
            if let Some(port_id) = &binding.code_port {
                let owner = seen_port_ids
                    .get(port_id.as_str())
                    .copied()
                    .ok_or_else(|| format!("port binding references missing port `{port_id}`"))?;
                if !owner.matches_code(&link.code) {
                    return Err(format!(
                        "link `{}` code port `{port_id}` belongs to another frame",
                        link.id
                    ));
                }
            }
        }
        Ok(())
    }
}

pub fn compare_code_blocks(left: &CodeBlock, right: &CodeBlock) -> Ordering {
    (&left.code.path, left.code.start, &left.id).cmp(&(
        &right.code.path,
        right.code.start,
        &right.id,
    ))
}

pub fn compare_regions(left: &Region, right: &Region) -> Ordering {
    left.theory
        .path
        .cmp(&right.theory.path)
        .then_with(|| left.theory.heading.cmp(&right.theory.heading))
        .then_with(|| left.theory.start.text.cmp(&right.theory.start.text))
        .then_with(|| left.id.cmp(&right.id))
}

pub fn compare_evidence(left: &Evidence, right: &Evidence) -> Ordering {
    left.path
        .cmp(&right.path)
        .then_with(|| left.id.cmp(&right.id))
}

pub fn compare_links(left: &Link, right: &Link) -> Ordering {
    left.theory
        .path
        .cmp(&right.theory.path)
        .then_with(|| left.theory.heading.cmp(&right.theory.heading))
        .then_with(|| left.code.path.cmp(&right.code.path))
        .then_with(|| left.code.start.cmp(&right.code.start))
        .then_with(|| left.id.cmp(&right.id))
}

pub fn compare_frame_ports(left: &FramePortSet, right: &FramePortSet) -> Ordering {
    left.owner.cmp(&right.owner)
}

pub fn compare_port_bindings(left: &PortBinding, right: &PortBinding) -> Ordering {
    left.link_id.cmp(&right.link_id)
}

pub fn compare_frame_links(left: &FrameLink, right: &FrameLink) -> Ordering {
    left.from_region_id
        .cmp(&right.from_region_id)
        .then_with(|| left.to_region_id.cmp(&right.to_region_id))
        .then_with(|| left.id.cmp(&right.id))
}

fn frame_link_pair(frame_link: &FrameLink) -> (String, String) {
    if frame_link.from_region_id <= frame_link.to_region_id {
        (
            frame_link.from_region_id.clone(),
            frame_link.to_region_id.clone(),
        )
    } else {
        (
            frame_link.to_region_id.clone(),
            frame_link.from_region_id.clone(),
        )
    }
}

pub fn parse_links(text: &str) -> Result<LinksFile, String> {
    crate::yaml_guard::reject_yaml_anchors(text, "theory/links.yaml")?;
    let mut file: LinksFile = serde_norway::from_str(text)
        .map_err(|error| format!("invalid theory/links.yaml: {error}"))?;
    file.validate()?;
    file.schema = file.canonical_schema();
    Ok(file)
}

/// Loads as much of a registry as possible. One invalid record must not hide
/// every readable region and link, so bad items are skipped with a warning that
/// names the file and field. Structural problems that cannot be repaired still
/// fail the whole load.
pub fn parse_links_lenient(text: &str) -> Result<(LinksFile, Vec<String>, usize), String> {
    crate::yaml_guard::reject_yaml_anchors(text, "theory/links.yaml")?;

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct RegistryRecords {
        schema: u32,
        #[serde(default)]
        regions: Vec<serde_norway::Value>,
        #[serde(default)]
        code_blocks: Vec<serde_norway::Value>,
        #[serde(default)]
        links: Vec<serde_norway::Value>,
        #[serde(default)]
        evidence: Vec<serde_norway::Value>,
        #[serde(default)]
        frame_ports: Vec<serde_norway::Value>,
        #[serde(default)]
        port_bindings: Vec<serde_norway::Value>,
        #[serde(default)]
        frame_links: Vec<serde_norway::Value>,
    }

    fn read_records<T: serde::de::DeserializeOwned>(
        records: Vec<serde_norway::Value>,
        field: &str,
        warnings: &mut Vec<String>,
    ) -> Vec<T> {
        records
            .into_iter()
            .enumerate()
            .filter_map(|(index, record)| match serde_norway::from_value(record) {
                Ok(item) => Some(item),
                Err(error) => {
                    warnings.push(format!(
                        "theory/links.yaml：字段 {field}[{index}] 的记录无法读取，已跳过（{error}）。"
                    ));
                    None
                }
            })
            .collect()
    }

    let records: RegistryRecords = serde_norway::from_str(text)
        .map_err(|error| format!("theory/links.yaml 格式或结构无效：{error}"))?;
    let record_count = records.regions.len()
        + records.links.len()
        + records.evidence.len()
        + records.code_blocks.len()
        + records.frame_ports.len()
        + records.port_bindings.len()
        + records.frame_links.len();
    let mut warnings = Vec::new();
    let frame_ports = read_records(records.frame_ports, "frame_ports", &mut warnings);
    let port_bindings = read_records(records.port_bindings, "port_bindings", &mut warnings);
    let frame_links = read_records(records.frame_links, "frame_links", &mut warnings);
    let mut file = LinksFile {
        schema: records.schema,
        regions: read_records(records.regions, "regions", &mut warnings),
        code_blocks: read_records(records.code_blocks, "code_blocks", &mut warnings),
        links: read_records(records.links, "links", &mut warnings),
        evidence: read_records(records.evidence, "evidence", &mut warnings),
        frame_ports: Vec::new(),
        port_bindings: Vec::new(),
        frame_links: Vec::new(),
    };
    if !matches!(
        file.schema,
        LINKS_SCHEMA_V1
            | LINKS_SCHEMA_V2
            | LINKS_SCHEMA
            | DRAWING_SCHEMA
            | CUSTOM_PORTS_SCHEMA
            | FRAME_LINKS_SCHEMA
    ) {
        return Err(format!(
            "theory/links.yaml 的 schema {} 不受支持，应为 1 至 {FRAME_LINKS_SCHEMA}",
            file.schema,
        ));
    }

    if file.code_blocks.len() > 10_000 {
        warnings.push("theory/links.yaml：代码块数量超过 10000，多余的记录已跳过。".to_string());
        file.code_blocks.truncate(10_000);
    }
    let mut seen_blocks = HashSet::new();
    file.code_blocks.retain(|block| {
        if let Some(issue) = block_issue(block) {
            warnings.push(format!(
                "theory/links.yaml：代码块 `{}` 的{issue}，已跳过。",
                block.id
            ));
            return false;
        }
        if !seen_blocks.insert(block.id.clone()) {
            warnings.push(format!(
                "theory/links.yaml：代码块 `{}` 重复，已跳过。",
                block.id
            ));
            return false;
        }
        true
    });

    if file.regions.len() > 10_000 {
        warnings.push("theory/links.yaml：区域数量超过 10000，多余的记录已跳过。".to_string());
        file.regions.truncate(10_000);
    }
    let mut regions = Vec::new();
    let mut region_ids = HashSet::new();
    for region in file.regions.drain(..) {
        if let Some(issue) = region_issue(&region) {
            warnings.push(format!(
                "theory/links.yaml：区域 `{}` 的{issue}，已跳过。",
                region.id
            ));
            continue;
        }
        if !region_ids.insert(region.id.clone()) {
            warnings.push(format!(
                "theory/links.yaml：区域 id `{}` 重复，后一条已跳过。",
                region.id
            ));
            continue;
        }
        if region.parent_id.as_deref() == Some(region.id.as_str()) {
            warnings.push(format!(
                "theory/links.yaml：区域 `{}` 的 parent_id 指向自身，已跳过。",
                region.id
            ));
            continue;
        }
        regions.push(region);
    }
    let invalid_parents = invalid_region_parents(&regions);
    regions.retain(|region| {
        if let Some(reason) = invalid_parents.get(&region.id) {
            let parent = region.parent_id.as_deref().unwrap_or_default();
            warnings.push(format!(
                "theory/links.yaml：区域 `{}` 的 parent_id `{parent}` {reason}，已跳过。",
                region.id
            ));
            false
        } else {
            true
        }
    });
    let region_ids: HashSet<String> = regions.iter().map(|region| region.id.clone()).collect();

    if file.schema == LINKS_SCHEMA_V1 && !file.evidence.is_empty() {
        warnings.push("theory/links.yaml：schema 1 不支持证据记录，证据条目已跳过。".to_string());
        file.evidence.clear();
    }
    if file.links.len() > 100_000 {
        warnings.push("theory/links.yaml：关联数量超过 100000，多余的记录已跳过。".to_string());
        file.links.truncate(100_000);
    }
    let mut links = Vec::new();
    let mut link_ids = HashSet::new();
    let mut edges = HashSet::new();
    for link in file.links.drain(..) {
        if let Some(issue) = link_issue(&link) {
            warnings.push(format!(
                "theory/links.yaml：关联 `{}` 的{issue}，已跳过。",
                link.id
            ));
            continue;
        }
        if seen_blocks.contains(&link.id) || !link_ids.insert(link.id.clone()) {
            warnings.push(format!(
                "theory/links.yaml：关联 id `{}` 重复，后一条已跳过。",
                link.id
            ));
            continue;
        }
        if let Some(region_id) = link.region_id.as_deref() {
            if !region_ids.contains(region_id) {
                warnings.push(format!(
                    "theory/links.yaml：关联 `{}` 的 region_id `{region_id}` 不存在，已跳过。",
                    link.id
                ));
                continue;
            }
        }
        if !edges.insert(association_identity(&link)) {
            warnings.push(format!(
                "theory/links.yaml：关联 `{}` 与已有记录重复，已跳过。",
                link.id
            ));
            continue;
        }
        links.push(link);
    }
    let link_ids: HashSet<String> = links.iter().map(|link| link.id.clone()).collect();

    if file.evidence.len() > 10_000 {
        warnings.push("theory/links.yaml：证据数量超过 10000，多余的记录已跳过。".to_string());
        file.evidence.truncate(10_000);
    }
    let mut evidence = Vec::new();
    let mut evidence_ids = HashSet::new();
    for item in file.evidence.drain(..) {
        if let Some(issue) = evidence_issue(&item) {
            warnings.push(format!(
                "theory/links.yaml：证据 `{}` 的{issue}，已跳过。",
                item.id
            ));
            continue;
        }
        if !evidence_ids.insert(item.id.clone()) {
            warnings.push(format!(
                "theory/links.yaml：证据 id `{}` 重复，后一条已跳过。",
                item.id
            ));
            continue;
        }
        let missing_link = item
            .link_id
            .as_deref()
            .is_some_and(|id| !link_ids.contains(id));
        let missing_region = item
            .region_id
            .as_deref()
            .is_some_and(|id| !region_ids.contains(id));
        if missing_link || missing_region {
            warnings.push(format!(
                "theory/links.yaml：证据 `{}` 引用的关联或区域不存在，已跳过。",
                item.id
            ));
            continue;
        }
        evidence.push(item);
    }

    file.regions = regions;
    file.links = links;
    file.evidence = evidence;
    if file.schema < CUSTOM_PORTS_SCHEMA && (!frame_ports.is_empty() || !port_bindings.is_empty()) {
        warnings.push(format!(
            "theory/links.yaml：schema {} 不支持自定义连线点，相关记录已跳过。",
            file.schema
        ));
    } else {
        file.frame_ports = frame_ports;
        file.port_bindings = port_bindings;
        sanitize_custom_ports(&mut file, &mut warnings);
    }
    if file.schema < FRAME_LINKS_SCHEMA && !frame_links.is_empty() {
        warnings.push(format!(
            "theory/links.yaml：schema {} 不支持框间关联，相关记录已跳过。",
            file.schema
        ));
    } else {
        file.frame_links = frame_links;
        sanitize_frame_links(&mut file, &mut warnings);
    }
    file.schema = file.canonical_schema();
    file.validate()
        .map_err(|error| format!("theory/links.yaml 结构无效：{error}"))?;
    let skipped = record_count
        - file.regions.len()
        - file.links.len()
        - file.evidence.len()
        - file.code_blocks.len()
        - file.frame_ports.len()
        - file.port_bindings.len()
        - file.frame_links.len();
    Ok((file, warnings, skipped))
}

fn invalid_region_parents(regions: &[Region]) -> HashMap<String, &'static str> {
    let parents: HashMap<_, _> = regions
        .iter()
        .map(|region| (region.id.as_str(), region.parent_id.as_deref()))
        .collect();
    let mut checked = HashMap::new();

    for mut id in parents.keys().copied() {
        let mut trail = HashSet::new();
        let issue = loop {
            if let Some(&issue) = checked.get(id) {
                break issue;
            }
            match parents.get(id) {
                None => break Some("引用不存在的父区域或其子区域"),
                Some(None) => break None,
                Some(Some(parent)) if trail.insert(id) => id = parent,
                Some(Some(_)) => break Some("指向循环的父区域链"),
            }
        };
        checked.extend(trail.into_iter().map(|id| (id, issue)));
    }

    checked
        .into_iter()
        .filter_map(|(id, issue)| issue.map(|issue| (id.to_owned(), issue)))
        .collect()
}

fn sanitize_custom_ports(file: &mut LinksFile, warnings: &mut Vec<String>) {
    if file.frame_ports.is_empty() && file.port_bindings.is_empty() {
        return;
    }
    let region_ids: HashSet<String> = file.regions.iter().map(|r| r.id.clone()).collect();
    let code_anchors: Vec<CodeAnchor> = file
        .code_blocks
        .iter()
        .map(|block| &block.code)
        .chain(file.links.iter().map(|link| &link.code))
        .cloned()
        .collect();
    let links: HashMap<String, (Option<String>, CodeAnchor)> = file
        .links
        .iter()
        .map(|link| (link.id.clone(), (link.region_id.clone(), link.code.clone())))
        .collect();

    let raw_sets = std::mem::take(&mut file.frame_ports);
    let mut kept_sets = Vec::new();
    let mut seen_owners = HashSet::new();
    let mut port_owners: HashMap<String, FrameOwner> = HashMap::new();
    let mut total_ports = 0usize;
    for raw in raw_sets {
        let owner = raw.owner;
        let owner_exists = match &owner {
            FrameOwner::Region { id } => region_ids.contains(id),
            FrameOwner::Code { .. } => code_anchors.iter().any(|code| owner.matches_code(code)),
        };
        if !owner_exists {
            warnings
                .push("theory/links.yaml：自定义连线点的框或代码身份不存在，已跳过。".to_string());
            continue;
        }
        if !seen_owners.insert(owner.clone()) {
            warnings.push(
                "theory/links.yaml：同一框存在重复的自定义连线点集合，后一条已跳过。".to_string(),
            );
            continue;
        }
        let mut positions = HashSet::new();
        let mut ports = Vec::new();
        let mut dropped_ports = 0usize;
        for port in raw.ports {
            if ports.len() >= MAX_FRAME_PORTS_PER_OWNER {
                dropped_ports += 1;
                continue;
            }
            if !valid_id(&port.id) || port.offset_milli > 1000 {
                warnings.push(format!(
                    "theory/links.yaml：自定义连线点 `{}` 的标识或位置无效，已跳过。",
                    port.id
                ));
                continue;
            }
            if !positions.insert((port.side, port.offset_milli)) {
                warnings.push(format!(
                    "theory/links.yaml：自定义连线点 `{}` 位置重复，已跳过。",
                    port.id
                ));
                continue;
            }
            if port_owners.contains_key(&port.id) {
                warnings.push(format!(
                    "theory/links.yaml：自定义连线点 `{}` 标识重复，已跳过。",
                    port.id
                ));
                continue;
            }
            if total_ports >= MAX_FRAME_PORTS {
                dropped_ports += 1;
                continue;
            }
            total_ports += 1;
            port_owners.insert(port.id.clone(), owner.clone());
            ports.push(port);
        }
        if dropped_ports > 0 {
            warnings.push(format!(
                "theory/links.yaml：自定义连线点超过数量上限，已跳过 {dropped_ports} 个。"
            ));
        }
        if ports.is_empty() {
            warnings.push("theory/links.yaml：自定义连线点集合为空，已跳过。".to_string());
            continue;
        }
        kept_sets.push(FramePortSet { owner, ports });
    }
    file.frame_ports = kept_sets;

    let raw_bindings = std::mem::take(&mut file.port_bindings);
    let mut kept_bindings = Vec::new();
    let mut seen_links = HashSet::new();
    for binding in raw_bindings {
        let Some((region_id, code)) = links.get(&binding.link_id) else {
            warnings.push(format!(
                "theory/links.yaml：连线点绑定引用的关联 `{}` 不存在，已跳过。",
                binding.link_id
            ));
            continue;
        };
        if !seen_links.insert(binding.link_id.clone()) {
            warnings.push(format!(
                "theory/links.yaml：关联 `{}` 的连线点绑定重复，后一条已跳过。",
                binding.link_id
            ));
            continue;
        }
        let mut kept = binding.clone();
        if kept.paper_port.as_ref().is_some_and(|port_id| {
            !port_owners.get(port_id).is_some_and(|owner| {
                matches!(
                    owner,
                    FrameOwner::Region { id } if region_id.as_deref() == Some(id.as_str())
                )
            })
        }) {
            kept.paper_port = None;
        }
        if kept.code_port.as_ref().is_some_and(|port_id| {
            !port_owners
                .get(port_id)
                .is_some_and(|owner| owner.matches_code(code))
        }) {
            kept.code_port = None;
        }
        if kept.paper_port.is_none() && kept.code_port.is_none() {
            warnings.push(format!(
                "theory/links.yaml：关联 `{}` 的连线点绑定为空，已跳过。",
                kept.link_id
            ));
            continue;
        }
        if kept.paper_port != binding.paper_port || kept.code_port != binding.code_port {
            warnings.push(format!(
                "theory/links.yaml：关联 `{}` 的连线点绑定包含不属于对应框的端点，已清除。",
                kept.link_id
            ));
        }
        kept_bindings.push(kept);
    }
    file.port_bindings = kept_bindings;
}

fn sanitize_frame_links(file: &mut LinksFile, warnings: &mut Vec<String>) {
    if file.frame_links.is_empty() {
        return;
    }
    let region_ids: HashSet<String> = file.regions.iter().map(|r| r.id.clone()).collect();
    let port_owners: HashMap<String, FrameOwner> = file
        .frame_ports
        .iter()
        .flat_map(|set| {
            set.ports
                .iter()
                .map(move |port| (port.id.clone(), set.owner.clone()))
        })
        .collect();
    let raw = std::mem::take(&mut file.frame_links);
    if raw.len() > 100_000 {
        warnings.push("theory/links.yaml：框间关联数量超过 100000，多余的记录已跳过。".to_string());
    }
    let mut kept = Vec::new();
    let mut seen_ids = HashSet::new();
    let mut seen_pairs = HashSet::new();
    for mut frame_link in raw.into_iter().take(100_000) {
        if !valid_id(&frame_link.id) {
            warnings.push(format!(
                "theory/links.yaml：框间关联 `{}` 的 id 无效，已跳过。",
                frame_link.id
            ));
            continue;
        }
        if !seen_ids.insert(frame_link.id.clone()) {
            warnings.push(format!(
                "theory/links.yaml：框间关联 `{}` 重复，已跳过。",
                frame_link.id
            ));
            continue;
        }
        if !region_ids.contains(&frame_link.from_region_id)
            || !region_ids.contains(&frame_link.to_region_id)
            || frame_link.from_region_id == frame_link.to_region_id
        {
            warnings.push(format!(
                "theory/links.yaml：框间关联 `{}` 的端点区域不存在或指向自身，已跳过。",
                frame_link.id
            ));
            continue;
        }
        if !seen_pairs.insert(frame_link_pair(&frame_link)) {
            warnings.push(format!(
                "theory/links.yaml：框间关联 `{}` 与已有记录重复，已跳过。",
                frame_link.id
            ));
            continue;
        }
        if sanitize_frame_link_color(&mut frame_link) {
            warnings.push(format!(
                "theory/links.yaml：框间关联 `{}` 的颜色档超出 0–7，已回退为默认色。",
                frame_link.id
            ));
        }
        let mut cleared = false;
        for (port, region_id) in [
            (&mut frame_link.from_port, &frame_link.from_region_id),
            (&mut frame_link.to_port, &frame_link.to_region_id),
        ] {
            let invalid = port.as_ref().is_some_and(|port_id| {
                !port_owners.get(port_id).is_some_and(
                    |owner| matches!(owner, FrameOwner::Region { id } if id == region_id),
                )
            });
            if invalid {
                *port = None;
                cleared = true;
            }
        }
        if cleared {
            warnings.push(format!(
                "theory/links.yaml：框间关联 `{}` 的连线点不属于对应框，已清除。",
                frame_link.id
            ));
        }
        kept.push(frame_link);
    }
    file.frame_links = kept;
}

/// 框间关联线基因越界归一到默认色：YAML 导入与 SQLite 读取共用同一口径，
/// 避免两份实现漂移。返回是否发生了回退（`color` 被清成 `None`）。
pub fn sanitize_frame_link_color(frame_link: &mut FrameLink) -> bool {
    if frame_link
        .color
        .is_some_and(|color| color > MAX_REGION_TONE)
    {
        frame_link.color = None;
        true
    } else {
        false
    }
}

// The same formula or variable may occur in distinct paper or source blocks.
pub fn association_identity(link: &Link) -> String {
    format!(
        "{:?}|{:?}|{:?}|{:?}|{:?}|{}:{}:{:?}:{:?}|{}",
        link.region_id,
        link.theory.path,
        link.theory.quote.hash,
        link.code.path,
        link.code.hash,
        link.code.start,
        link.code.end,
        link.code.start_column,
        link.code.end_column,
        link.role.as_str()
    )
}

fn block_issue(block: &CodeBlock) -> Option<String> {
    if !valid_id(&block.id) || block.color > MAX_REGION_TONE {
        return Some("id 或 color 无效".into());
    }
    if !code_path(&block.code.path) {
        return Some("code.path 不是安全的项目路径".into());
    }
    validate_code(&block.code, &block.id).err()
}

fn region_issue(region: &Region) -> Option<String> {
    if let Some(area) = &region.theory.area {
        if !region.theory.path.to_ascii_lowercase().ends_with(".pdf")
            || area.page == 0
            || area.left >= area.right
            || area.top >= area.bottom
            || area.right > 1_000_000
            || area.bottom > 1_000_000
            || area.digest.len() != 64
            || !area.digest.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Some("字段 theory.area 无效".to_owned());
        }
    }
    if !valid_id(&region.id) {
        return Some("id 无效".to_string());
    }
    if !theory_path(&region.theory.path) {
        return Some("theory.path 不是可读取的理论文档".to_string());
    }
    if let Err(error) = validate_quote(&region.theory.start, &region.id) {
        return Some(format!("字段 theory.start 无效（{error}）"));
    }
    if let Err(error) = validate_quote(&region.theory.end, &region.id) {
        return Some(format!("字段 theory.end 无效（{error}）"));
    }
    if region.label.len() > MAX_LABEL {
        return Some(format!(
            "字段 label 超过 {MAX_LABEL} 字节（当前 {} 字节）",
            region.label.len()
        ));
    }
    if region.summary.len() > MAX_SUMMARY {
        return Some(format!("字段 summary 超过 {MAX_SUMMARY} 字节"));
    }
    if let Some(color) = region.color {
        if color > MAX_REGION_TONE {
            return Some(format!("字段 color 超出 0–{MAX_REGION_TONE}"));
        }
    }
    None
}

fn link_issue(link: &Link) -> Option<String> {
    if !valid_id(&link.id) {
        return Some("id 无效".to_string());
    }
    if !theory_path(&link.theory.path) {
        return Some("theory.path 不是可读取的理论文档".to_string());
    }
    if !code_path(&link.code.path) {
        return Some("code.path 不是安全的项目路径".to_string());
    }
    if let Err(error) = validate_quote(&link.theory.quote, &link.id) {
        return Some(format!("字段 theory.quote 无效（{error}）"));
    }
    if let Err(error) = validate_code(&link.code, &link.id) {
        return Some(format!("字段 code 无效（{error}）"));
    }
    if link.note.len() > MAX_NOTE {
        return Some(format!("字段 note 超过 {MAX_NOTE} 字节"));
    }
    None
}

fn evidence_issue(item: &Evidence) -> Option<String> {
    if !valid_id(&item.id) {
        return Some("id 无效".to_string());
    }
    if item.link_id.is_none() && item.region_id.is_none() {
        return Some("link_id 与 region_id 不能同时为空".to_string());
    }
    if !is_safe_relative(&item.path) {
        return Some("path 不是安全的项目路径".to_string());
    }
    if item.note.len() > MAX_NOTE {
        return Some(format!("字段 note 超过 {MAX_NOTE} 字节"));
    }
    None
}

pub fn links_yaml(file: &LinksFile) -> Result<String, String> {
    let mut file = file.clone();
    file.validate()?;
    file.schema = file.canonical_schema();
    file.sort();
    serde_norway::to_string(&file)
        .map_err(|error| format!("cannot write theory/links.yaml: {error}"))
}

impl CodeBlock {
    pub fn validate(&self) -> Result<(), String> {
        block_issue(self).map_or(Ok(()), |issue| {
            Err(format!("theory/links.yaml：代码块 `{}` 的{issue}", self.id))
        })
    }
}

impl Region {
    pub fn validate(&self) -> Result<(), String> {
        region_issue(self).map_or(Ok(()), |issue| {
            Err(format!("theory/links.yaml：区域 `{}` 的{issue}", self.id))
        })
    }
}

impl Link {
    pub fn validate(&self) -> Result<(), String> {
        link_issue(self).map_or(Ok(()), |issue| {
            Err(format!("theory/links.yaml：关联 `{}` 的{issue}", self.id))
        })
    }
}

impl Evidence {
    pub fn validate(&self) -> Result<(), String> {
        evidence_issue(self).map_or(Ok(()), |issue| {
            Err(format!("theory/links.yaml：证据 `{}` 的{issue}", self.id))
        })
    }
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_ID
        && id.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '_' | '-' | '.')
        })
}

fn theory_path(path: &str) -> bool {
    if !is_safe_relative(path) {
        return false;
    }
    let lower = path.to_ascii_lowercase();
    let markdown = lower.starts_with("theory/") && lower.ends_with(".md");
    let theory_pdf = lower.starts_with("theory/") && lower.ends_with(".pdf");
    let paper_pdf = lower.starts_with("papers/") && lower.ends_with(".pdf");
    markdown || theory_pdf || paper_pdf
}

fn code_path(path: &str) -> bool {
    is_safe_relative(path)
}

fn validate_quote(quote: &QuoteAnchor, owner: &str) -> Result<(), String> {
    validate_text("quote text", &quote.text, MAX_QUOTE_TEXT)?;
    validate_text("quote prefix", &quote.prefix, MAX_CONTEXT)?;
    validate_text("quote suffix", &quote.suffix, MAX_CONTEXT)?;
    if quote.ordinal == 0 {
        return Err(format!("`{owner}` has ordinal 0"));
    }
    if !quote.hash.starts_with("sha256:") || quote.hash.len() <= 7 {
        return Err(format!("`{owner}` has an invalid quote hash"));
    }
    Ok(())
}

fn validate_code(code: &CodeAnchor, owner: &str) -> Result<(), String> {
    if code.start == 0 || code.end < code.start {
        return Err(format!("`{owner}` has an invalid code range"));
    }
    match (code.start_column, code.end_column) {
        (None, None) => {}
        (Some(0), _) | (_, Some(0)) => {
            return Err(format!("`{owner}` has an invalid code column"));
        }
        (Some(start), Some(end)) => {
            // End column 1 represents selection through the end of the stored last line.
            if code.start == code.end && end != 1 && end <= start {
                return Err(format!("`{owner}` has an invalid code column range"));
            }
        }
        _ => return Err(format!("`{owner}` must specify both code columns")),
    }
    validate_text("code snippet", &code.snippet, MAX_SNIPPET)?;
    if !code.hash.starts_with("sha256:") || code.hash.len() <= 7 {
        return Err(format!("`{owner}` has an invalid code hash"));
    }
    if let Some(symbol) = &code.symbol {
        validate_text("code symbol", symbol, 512)?;
    }
    Ok(())
}

fn validate_text(label: &str, value: &str, limit: usize) -> Result<(), String> {
    if value.len() > limit {
        return Err(format!("{label} exceeds {limit} bytes"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const YAML: &str = r#"
schema: 1
regions:
  - id: reg_one
    theory:
      path: theory/ddpm.md
      heading: ["4. Training"]
      start:
        text: "start"
        hash: "sha256:aaaa"
      end:
        text: "end"
        hash: "sha256:bbbb"
    kind: objective
    label: "Loss"
    summary: "Noise prediction"
    source: user
    review: confirmed
links:
  - id: lnk_one
    region_id: reg_one
    theory:
      path: theory/ddpm.md
      quote:
        text: "noise prediction"
        hash: "sha256:cccc"
    code:
      path: code/ddpm.py
      start: 10
      end: 12
      hash: "sha256:dddd"
"#;

    #[test]
    fn parses_and_round_trips_a_links_file() {
        let file = parse_links(YAML).unwrap();
        assert_eq!(file.regions.len(), 1);
        assert_eq!(file.links[0].role, Role::Implements);
        assert_eq!(file.links[0].review, Review::Confirmed);
        let text = links_yaml(&file).unwrap();
        let reparsed = parse_links(&text).unwrap();
        assert_eq!(reparsed, file);
    }

    #[test]
    fn round_trips_code_links_outside_the_default_root() {
        let mut file = parse_links(YAML).unwrap();
        file.links[0].code.path = "src/model.py".to_string();
        let text = links_yaml(&file).unwrap();
        assert_eq!(parse_links(&text).unwrap(), file);
    }

    #[test]
    fn accepts_markdown_and_pdf_theory_paths() {
        let mut file = parse_links(YAML).unwrap();
        for path in ["theory/ddpm.md", "theory/notes.pdf", "papers/ddpm.pdf"] {
            file.regions[0].theory.path = path.to_string();
            assert!(file.validate().is_ok(), "{path} should be accepted");
        }
        for path in [
            "papers/notes.md",
            "theory/plot.png",
            "code/ddpm.py",
            "../x.pdf",
        ] {
            file.regions[0].theory.path = path.to_string();
            assert!(file.validate().is_err(), "{path} should be rejected");
        }
    }

    fn drawing() -> LinksFile {
        let mut file = parse_links(&YAML.replace("theory/ddpm.md", "papers/ddpm.pdf")).unwrap();
        file.regions[0].theory.area = Some(PageArea {
            page: 4,
            left: 500_000,
            top: 10_000,
            right: 900_000,
            bottom: 80_000,
            digest: "ab".repeat(32),
        });
        file.code_blocks.push(CodeBlock {
            id: "code_one".into(),
            color: 3,
            code: file.links[0].code.clone(),
        });
        file
    }

    #[test]
    fn drawing_schema_keeps_both_endpoints_after_detaching_the_last_wire() {
        let mut file = drawing();
        file.links.clear();
        let text = links_yaml(&file).unwrap();
        assert!(text.contains("schema: 4"));
        let (loaded, warnings, _) = parse_links_lenient(&text).unwrap();
        assert!(warnings.is_empty());
        assert_eq!(loaded.code_blocks, file.code_blocks);
        assert_eq!(loaded.regions, file.regions);
        assert!(loaded.links.is_empty());
        assert_eq!(links_yaml(&parse_links(&text).unwrap()).unwrap(), text);
    }

    #[test]
    fn invalid_drawing_data_cannot_silently_overwrite_the_registry() {
        let file = drawing();
        for field in ["page", "digest", "width", "bottom", "path", "tone", "id"] {
            let mut broken = file.clone();
            let area = broken.regions[0].theory.area.as_mut().unwrap();
            match field {
                "page" => area.page = 0,
                "digest" => area.digest = "z".repeat(64),
                "width" => area.right = area.left,
                "bottom" => area.bottom = 1_000_001,
                "path" => broken.code_blocks[0].code.path = "../unsafe".into(),
                "tone" => broken.code_blocks[0].color = 8,
                "id" => broken.code_blocks[0].id = broken.links[0].id.clone(),
                _ => unreachable!(),
            }
            assert!(links_yaml(&broken).is_err(), "{field}");
            let raw = serde_norway::to_string(&broken).unwrap();
            let (_, warnings, _) = parse_links_lenient(&raw).unwrap();
            assert!(!warnings.is_empty(), "{field}");
        }
    }

    #[test]
    fn identical_excerpts_at_different_positions_have_distinct_edges() {
        let mut file = drawing();
        let mut second = file.links[0].clone();
        second.id = "lnk_two".to_string();
        second.code.start += 10;
        second.code.end += 10;
        file.links.push(second);
        let mut child = file.regions[0].clone();
        child.id = "reg_child".into();
        child.parent_id = Some(file.regions[0].id.clone());
        let mut third = file.links[0].clone();
        third.id = "lnk_child".into();
        third.region_id = Some(child.id.clone());
        file.regions.push(child);
        file.links.push(third);
        let text = links_yaml(&file).unwrap();
        assert_eq!(parse_links(&text).unwrap().links.len(), 3);
    }

    #[test]
    fn stores_a_region_color_tone() {
        let mut file = parse_links(YAML).unwrap();
        assert_eq!(file.regions[0].color, None);
        file.regions[0].color = Some(3);
        let text = links_yaml(&file).unwrap();
        assert!(text.contains("color: 3"));
        assert_eq!(parse_links(&text).unwrap().regions[0].color, Some(3));
        file.regions[0].color = Some(8);
        assert!(file.validate().is_err());
    }

    #[test]
    fn rejects_escaping_paths_and_duplicate_edges() {
        let mut file = parse_links(YAML).unwrap();
        file.links[0].code.path = "../outside.py".to_string();
        assert!(file.validate().is_err());

        let mut file = parse_links(YAML).unwrap();
        let mut duplicate = file.links[0].clone();
        duplicate.id = "lnk_two".to_string();
        file.links.push(duplicate);
        assert!(file.validate().is_err());
    }

    #[test]
    fn rejects_missing_parents_and_cycles() {
        let mut file = parse_links(YAML).unwrap();
        file.regions[0].parent_id = Some("missing".to_string());
        assert!(file.validate().is_err());

        let mut file = parse_links(YAML).unwrap();
        let mut parent = file.regions[0].clone();
        parent.id = "reg_parent".to_string();
        file.regions[0].parent_id = Some(parent.id.clone());
        parent.parent_id = Some("reg_one".to_string());
        file.regions.push(parent);
        assert!(file.validate().is_err());
    }

    fn chained_regions_yaml(count: usize) -> String {
        let mut yaml = String::from("schema: 3\nregions:\n");
        for index in 0..count {
            yaml.push_str(&format!(
                "  - id: reg_{index}\n\
                 \x20   theory:\n\
                 \x20     path: theory/ddpm.md\n\
                 \x20     start:\n\
                 \x20       text: start\n\
                 \x20       hash: sha256:aaaa\n\
                 \x20     end:\n\
                 \x20       text: end\n\
                 \x20       hash: sha256:bbbb\n\
                 \x20   kind: objective\n\
                 \x20   label: Loss\n\
                 \x20   summary: Noise prediction\n\
                 \x20   source: user\n\
                 \x20   review: confirmed\n"
            ));
            if index > 0 {
                yaml.push_str(&format!("    parent_id: reg_{}\n", index - 1));
            }
        }
        yaml
    }

    #[test]
    fn validates_a_long_parent_chain_in_linear_time() {
        let yaml = chained_regions_yaml(5_000);
        let started = std::time::Instant::now();
        let file = parse_links(&yaml).unwrap();
        assert_eq!(file.regions.len(), 5_000);
        assert!(
            started.elapsed() < std::time::Duration::from_secs(5),
            "strict validation took {:?}",
            started.elapsed()
        );

        let started = std::time::Instant::now();
        let (file, warnings, skipped) = parse_links_lenient(&yaml).unwrap();
        assert_eq!(file.regions.len(), 5_000);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(skipped, 0);
        assert!(
            started.elapsed() < std::time::Duration::from_secs(5),
            "lenient validation took {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn rejects_anchors_and_aliases_in_both_loaders() {
        let aliased = YAML
            .replace("label: \"Loss\"", "label: &loss \"Loss\"")
            .replace("summary: \"Noise prediction\"", "summary: *loss");
        let bomb = YAML.replace(
            "summary: \"Noise prediction\"",
            "summary: &a [x, x, x]\n    note_extra: [*a, *a, *a]",
        );
        for text in [&aliased, &bomb] {
            let strict = parse_links(text).unwrap_err();
            assert!(
                strict.contains("theory/links.yaml") && strict.contains("锚点/别名"),
                "{strict}"
            );
            let lenient = parse_links_lenient(text).unwrap_err();
            assert!(
                lenient.contains("theory/links.yaml") && lenient.contains("锚点/别名"),
                "{lenient}"
            );
        }
    }

    #[test]
    fn upgrades_schemas_one_and_two_in_memory_and_on_write() {
        for schema in [LINKS_SCHEMA_V1, LINKS_SCHEMA_V2] {
            let yaml = YAML.replace("schema: 1", &format!("schema: {schema}"));
            let mut file = parse_links(&yaml).unwrap();
            assert_eq!(file.schema, 3);
            assert_eq!(file.links[0].code.start_column, None);
            assert_eq!(file.links[0].code.end_column, None);
            // Save accepts legacy command payloads as well as upgraded registries.
            file.schema = schema;
            let yaml = links_yaml(&file).unwrap();
            assert!(yaml.contains("schema: 3"));
            assert!(!yaml.contains("start_column"));
            assert!(!yaml.contains("end_column"));
        }
    }

    #[test]
    fn upgrades_schema_two_and_round_trips_evidence() {
        let mut file = parse_links(YAML).unwrap();
        file.schema = LINKS_SCHEMA_V2;
        file.evidence.push(Evidence {
            id: "ev_one".to_string(),
            link_id: Some("lnk_one".to_string()),
            region_id: None,
            path: "experiments/artifacts/loss.png".to_string(),
            note: "training loss".to_string(),
            created_at: String::new(),
        });
        let text = links_yaml(&file).unwrap();
        assert!(text.contains("schema: 3"));
        let schema_two = text.replace("schema: 3", "schema: 2");
        let reparsed = parse_links(&schema_two).unwrap();
        assert_eq!(reparsed.schema, 3);
        assert_eq!(reparsed.evidence, file.evidence);
    }

    #[test]
    fn rejects_invalid_evidence_entries() {
        let mut file = parse_links(YAML).unwrap();
        file.evidence.push(Evidence {
            id: "ev_one".to_string(),
            link_id: Some("lnk_one".to_string()),
            region_id: None,
            path: "experiments/loss.png".to_string(),
            note: String::new(),
            created_at: String::new(),
        });
        file.schema = LINKS_SCHEMA_V1;
        assert!(file.validate().is_err(), "schema 1 must not carry evidence");

        file.schema = LINKS_SCHEMA;
        file.evidence[0].link_id = None;
        file.evidence[0].region_id = None;
        assert!(file.validate().is_err(), "evidence needs a target");

        file.evidence[0].link_id = Some("missing".to_string());
        assert!(file.validate().is_err(), "unknown link target");

        file.evidence[0].link_id = Some("lnk_one".to_string());
        file.evidence[0].path = "../outside.png".to_string();
        assert!(file.validate().is_err(), "escaping evidence path");

        file.evidence[0].path = "experiments/loss.png".to_string();
        let mut duplicate = file.evidence[0].clone();
        duplicate.path = "experiments/other.png".to_string();
        file.evidence.push(duplicate);
        assert!(file.validate().is_err(), "duplicate evidence id");
    }

    #[test]
    fn stores_selection_columns_without_breaking_older_anchors() {
        let mut file = parse_links(YAML).unwrap();
        assert_eq!(file.links[0].code.start_column, None);
        assert_eq!(file.links[0].code.end_column, None);
        let legacy = links_yaml(&file).unwrap();
        assert!(
            !legacy.contains("start_column"),
            "columns stay out of legacy files"
        );

        file.links[0].code.start_column = Some(1);
        file.links[0].code.end_column = Some(20);
        let text = links_yaml(&file).unwrap();
        assert!(text.contains("start_column: 1"));
        assert!(text.contains("end_column: 20"));
        let reparsed = parse_links(&text).unwrap();
        assert_eq!(reparsed.links[0].code, file.links[0].code);
    }

    #[test]
    fn requires_paired_positive_code_columns_and_an_ordered_range() {
        let mut file = parse_links(YAML).unwrap();
        for (start, end) in [
            (Some(1), None),
            (None, Some(1)),
            (Some(0), Some(1)),
            (Some(1), Some(0)),
        ] {
            file.links[0].code.start_column = start;
            file.links[0].code.end_column = end;
            assert!(
                file.validate().is_err(),
                "accepted columns {start:?}–{end:?}"
            );
        }
        let code = &mut file.links[0].code;
        code.start_column = Some(5);
        code.end_column = Some(2);
        assert!(file.validate().is_ok(), "columns may decrease across lines");
        file.links[0].code.end = file.links[0].code.start;
        assert!(
            file.validate().is_err(),
            "same-line columns must be ordered"
        );
        file.links[0].code.end_column = Some(1);
        assert!(file.validate().is_ok(), "column 1 marks a full last line");
        file.links[0].code.end -= 1;
        assert!(
            file.validate().is_err(),
            "end line cannot precede start line"
        );
    }

    #[test]
    fn rejects_unsupported_schema_and_invalid_ids() {
        // Derive the unsupported version from the current maximum so this test
        // cannot silently go stale when a schema is added (as it did for schema 6).
        let unsupported = FRAME_LINKS_SCHEMA + 1;
        let yaml = YAML.replace("schema: 1", &format!("schema: {unsupported}"));
        assert!(parse_links(&yaml).unwrap_err().contains(&format!(
            "unsupported theory/links.yaml schema {unsupported}"
        )));

        let mut file = parse_links(YAML).unwrap();
        file.links[0].id = "bad id".to_string();
        assert!(file.validate().is_err());
    }

    #[test]
    fn lenient_load_skips_one_invalid_region_and_keeps_readable_records() {
        let mut file = parse_links(YAML).unwrap();
        let mut invalid = file.regions[0].clone();
        invalid.id = "reg_bad".to_string();
        invalid.label = "长".repeat(70);
        file.regions.push(invalid);
        let text = serde_norway::to_string(&file).unwrap();

        let (loaded, warnings, _skipped) = parse_links_lenient(&text).unwrap();
        assert_eq!(loaded.regions.len(), 1);
        assert_eq!(loaded.regions[0].id, "reg_one");
        assert_eq!(loaded.links.len(), 1);
        assert_eq!(loaded.evidence.len(), 0);
        assert!(
            warnings
                .iter()
                .any(|warning| warning.contains("theory/links.yaml")
                    && warning.contains("label")
                    && warning.contains("reg_bad")),
            "warnings should name the file, field and record: {warnings:?}"
        );
    }

    #[test]
    fn lenient_load_drops_links_that_point_at_a_skipped_region() {
        let mut file = parse_links(YAML).unwrap();
        file.regions[0].label = "x".repeat(201);
        let text = serde_norway::to_string(&file).unwrap();

        let (loaded, warnings, skipped) = parse_links_lenient(&text).unwrap();
        assert_eq!(skipped, 2);
        assert!(loaded.regions.is_empty());
        assert!(loaded.links.is_empty());
        assert!(warnings
            .iter()
            .any(|warning| warning.contains("label") && warning.contains("200")));
    }

    #[test]
    fn lenient_load_skips_a_malformed_record_without_hiding_other_entries() {
        let text = YAML.replace("links:\n", "links:\n  - id: broken\n    code: 123\n");
        let (loaded, warnings, _skipped) = parse_links_lenient(&text).unwrap();
        assert_eq!(loaded.regions.len(), 1);
        assert_eq!(loaded.links[0].id, "lnk_one");
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("theory/links.yaml") && warnings[0].contains("links[0]"));
    }

    #[test]
    fn lenient_load_skips_a_parent_cycle_and_its_dependants() {
        let mut file = parse_links(YAML).unwrap();
        let base = file.regions[0].clone();
        let mut first = base.clone();
        first.id = "reg_a".to_string();
        first.parent_id = Some("reg_b".to_string());
        let mut second = base.clone();
        second.id = "reg_b".to_string();
        second.parent_id = Some("reg_a".to_string());
        let mut child = base;
        child.id = "reg_child".to_string();
        child.parent_id = Some("reg_a".to_string());
        file.regions.extend([first, second, child]);
        let mut dependent = file.links[0].clone();
        dependent.id = "lnk_cycle".to_string();
        dependent.region_id = Some("reg_a".to_string());
        file.links.push(dependent);
        let text = serde_norway::to_string(&file).unwrap();

        let (loaded, warnings, _skipped) = parse_links_lenient(&text).unwrap();
        assert_eq!(loaded.regions.len(), 1);
        assert_eq!(loaded.regions[0].id, "reg_one");
        assert_eq!(loaded.links.len(), 1);
        assert_eq!(loaded.links[0].id, "lnk_one");
        assert_eq!(loaded.regions[0].parent_id, None);
        for id in ["reg_a", "reg_b", "reg_child"] {
            assert!(
                warnings.iter().any(|warning| warning.contains(id)
                    && warning.contains("parent_id")
                    && warning.contains("循环")),
                "missing cycle warning for {id}: {warnings:?}"
            );
        }
        assert!(warnings
            .iter()
            .any(|warning| warning.contains("lnk_cycle") && warning.contains("region_id")));
    }

    #[test]
    fn lenient_load_drops_a_self_parent_region() {
        let mut file = parse_links(YAML).unwrap();
        file.regions[0].parent_id = Some("reg_one".to_string());
        let text = serde_norway::to_string(&file).unwrap();
        let (loaded, warnings, _skipped) = parse_links_lenient(&text).unwrap();
        assert!(loaded.regions.is_empty());
        assert!(loaded.links.is_empty());
        assert!(warnings
            .iter()
            .any(|warning| warning.contains("parent_id") && warning.contains("reg_one")));
    }

    #[test]
    fn lenient_load_still_rejects_unparseable_yaml_and_unknown_schema() {
        assert!(parse_links_lenient("regions: [").is_err());
        let unsupported = FRAME_LINKS_SCHEMA + 1;
        let yaml = YAML.replace("schema: 1", &format!("schema: {unsupported}"));
        assert!(parse_links_lenient(&yaml).is_err());
    }

    #[test]
    fn lenient_load_rejects_an_alias_bomb_split_by_carriage_returns() {
        // `\r` is a libyaml line break, so the parser sees an anchored
        // sequence and an alias per record. A scanner that only splits on
        // `\n` reads the whole file as one line, accepts it, and the lenient
        // loader used to expand every alias before skipping the records.
        let mut text = String::from("schema: 1\rregions:\r");
        text.push_str("  - id: reg_0\r    note_extra:\r      &a [x, x, x, x, x, x, x, x]\r");
        for index in 1..200 {
            text.push_str(&format!("  - id: reg_{index}\r    note_extra:\r      *a\r"));
        }
        serde_norway::from_str::<serde_norway::Value>(&text)
            .expect("fixture must parse for the guard to matter");
        let error = match parse_links_lenient(&text) {
            Ok((file, _, _)) => panic!(
                "lenient loader accepted an alias bomb: {} regions",
                file.regions.len()
            ),
            Err(error) => error,
        };
        assert!(error.contains("锚点/别名"), "{error}");
    }

    fn ported_drawing() -> LinksFile {
        let mut file = drawing();
        file.schema = CUSTOM_PORTS_SCHEMA;
        file.frame_ports = vec![
            FramePortSet {
                owner: FrameOwner::region("reg_one"),
                ports: vec![
                    FramePort {
                        id: "port_paper_top".into(),
                        side: FrameSide::Top,
                        offset_milli: 250,
                    },
                    FramePort {
                        id: "port_paper_right".into(),
                        side: FrameSide::Right,
                        offset_milli: 750,
                    },
                ],
            },
            FramePortSet {
                owner: FrameOwner::code(&file.code_blocks[0].code),
                ports: vec![FramePort {
                    id: "port_code_left".into(),
                    side: FrameSide::Left,
                    offset_milli: 500,
                }],
            },
        ];
        file.port_bindings = vec![PortBinding {
            link_id: "lnk_one".into(),
            paper_port: Some("port_paper_top".into()),
            code_port: Some("port_code_left".into()),
        }];
        file.sort();
        file
    }

    #[test]
    fn round_trips_custom_ports_bindings_and_endpoint_lookup() {
        let file = ported_drawing();
        let text = links_yaml(&file).unwrap();
        assert!(text.contains("schema: 5"));
        assert!(text.contains("frame_ports:"));
        assert!(text.contains("port_bindings:"));
        let loaded = parse_links(&text).unwrap();
        assert_eq!(loaded, file);
        assert_eq!(links_yaml(&loaded).unwrap(), text);
        let code = FrameEndpoint::Code(file.code_blocks[0].id.clone());
        assert_eq!(
            file.frame_owner(&code),
            Some(FrameOwner::code(&file.code_blocks[0].code))
        );
        assert_eq!(
            file.frame_ports_for_endpoint(&code).unwrap()[0].id,
            "port_code_left"
        );
        assert_eq!(
            file.frame_ports_for_endpoint(&FrameEndpoint::Region("reg_one".into()))
                .unwrap()
                .len(),
            2
        );
        assert_eq!(
            file.frame_port(&FrameOwner::region("reg_one"), "port_paper_top")
                .unwrap()
                .offset_milli,
            250
        );
        assert_eq!(
            file.port_binding("lnk_one").unwrap().paper_port.as_deref(),
            Some("port_paper_top")
        );

        let mut legacy = drawing();
        legacy.schema = legacy.canonical_schema();
        let legacy_text = links_yaml(&legacy).unwrap();
        assert!(!legacy_text.contains("frame_ports"));
        assert!(!legacy_text.contains("port_bindings"));
        let loaded = parse_links(&legacy_text).unwrap();
        assert_eq!(loaded, legacy);
        assert_eq!(links_yaml(&loaded).unwrap(), legacy_text);
    }

    #[test]
    fn rejects_invalid_custom_ports_and_bindings() {
        fn paper_ports_mut(file: &mut LinksFile) -> &mut Vec<FramePort> {
            file.frame_ports
                .iter_mut()
                .find(|set| set.owner == FrameOwner::region("reg_one"))
                .map(|set| &mut set.ports)
                .unwrap()
        }

        fn paper_port_mut<'a>(file: &'a mut LinksFile, id: &str) -> &'a mut FramePort {
            paper_ports_mut(file)
                .iter_mut()
                .find(|port| port.id == id)
                .unwrap()
        }

        let base = ported_drawing();

        let mut file = base.clone();
        file.schema = DRAWING_SCHEMA;
        assert!(file.validate().unwrap_err().contains("schema 4"));

        let mut file = base.clone();
        paper_ports_mut(&mut file).clear();
        assert!(file.validate().unwrap_err().contains("cannot be empty"));

        let mut file = base.clone();
        file.frame_ports
            .iter_mut()
            .find(|set| set.owner == FrameOwner::region("reg_one"))
            .unwrap()
            .owner = FrameOwner::region("missing");
        assert!(file
            .validate()
            .unwrap_err()
            .contains("owner does not exist"));

        let mut file = base.clone();
        let duplicate = file
            .frame_ports
            .iter()
            .find(|set| set.owner == FrameOwner::region("reg_one"))
            .unwrap()
            .clone();
        file.frame_ports.push(duplicate);
        assert!(file.validate().unwrap_err().contains("duplicate"));

        let mut file = base.clone();
        let port = paper_port_mut(&mut file, "port_paper_right");
        port.side = FrameSide::Top;
        port.offset_milli = 250;
        assert!(file.validate().unwrap_err().contains("position"));

        let mut file = base.clone();
        paper_port_mut(&mut file, "port_paper_right").id = "port_paper_top".into();
        assert!(file.validate().unwrap_err().contains("port id"));

        let mut file = base.clone();
        paper_port_mut(&mut file, "port_paper_top").offset_milli = 1001;
        assert!(file.validate().unwrap_err().contains("offset"));

        let mut file = base.clone();
        let mut extra = paper_port_mut(&mut file, "port_paper_right").clone();
        for index in 0..MAX_FRAME_PORTS_PER_OWNER {
            extra.id = format!("overflow_{index}");
            extra.side = FrameSide::Bottom;
            extra.offset_milli = index as u16;
            paper_ports_mut(&mut file).push(extra.clone());
        }
        assert!(file.validate().unwrap_err().contains("more than"));

        let mut file = base.clone();
        file.port_bindings[0].link_id = "missing".into();
        assert!(file.validate().unwrap_err().contains("missing link"));

        let mut file = base.clone();
        file.port_bindings[0].code_port = Some("port_paper_top".into());
        assert!(file.validate().unwrap_err().contains("another frame"));

        let mut file = base.clone();
        file.port_bindings[0].code_port = None;
        file.port_bindings[0].paper_port = None;
        assert!(file.validate().unwrap_err().contains("no selected port"));

        let mut file = base.clone();
        file.port_bindings[0].paper_port = Some("missing".into());
        assert!(file.validate().unwrap_err().contains("missing port"));

        let mut file = base.clone();
        file.port_bindings.push(file.port_bindings[0].clone());
        assert!(file
            .validate()
            .unwrap_err()
            .contains("duplicate port binding"));
    }

    #[test]
    fn strict_and_lenient_loaders_handle_malformed_custom_ports() {
        let mut file = ported_drawing();
        file.frame_ports
            .iter_mut()
            .find(|set| set.owner == FrameOwner::region("reg_one"))
            .unwrap()
            .ports
            .iter_mut()
            .find(|port| port.id == "port_paper_top")
            .unwrap()
            .offset_milli = 1001;
        let text = serde_norway::to_string(&file).unwrap();
        assert!(parse_links(&text).is_err());
        let (loaded, warnings, skipped) = parse_links_lenient(&text).unwrap();
        assert_eq!(loaded.regions.len(), 1);
        assert_eq!(loaded.links.len(), 1);
        assert_eq!(
            loaded
                .frame_ports
                .iter()
                .find(|set| set.owner == FrameOwner::region("reg_one"))
                .unwrap()
                .ports
                .len(),
            1
        );
        assert_eq!(loaded.port_bindings[0].paper_port.as_deref(), None);
        assert_eq!(
            loaded.port_bindings[0].code_port.as_deref(),
            Some("port_code_left")
        );
        assert_eq!(skipped, 0);
        assert!(warnings.iter().any(|warning| warning.contains("已清除")));

        let unknown = format!(
            "{}frame_ports:\n  - owner:\n      kind: region\n      id: reg_one\n      extra: 1\n    ports: []\n",
            YAML.replace("schema: 1", "schema: 5")
        );
        let error = parse_links(&unknown).unwrap_err();
        assert!(
            error.contains("extra") || error.contains("unknown field"),
            "{error}"
        );
    }

    #[test]
    fn anchor_overlap_respects_columns_and_line_boundaries() {
        let anchor = |start, end, start_column, end_column| CodeAnchor {
            path: "src/model.py".into(),
            symbol: None,
            language: Some("python".into()),
            start,
            end,
            start_column,
            end_column,
            snippet: String::new(),
            hash: "sha256:aaaa".into(),
        };
        let left = anchor(2, 2, Some(3), Some(6));
        let touching = anchor(2, 2, Some(6), Some(9));
        let overlapping = anchor(2, 2, Some(5), Some(8));
        let next_line = anchor(3, 3, None, None);
        assert!(!left.overlaps(&touching));
        assert!(left.overlaps(&overlapping));
        assert!(!left.overlaps(&next_line));
        assert!(anchor(2, 2, None, None).overlaps(&left));
        assert!(!anchor(1, 1, None, None).overlaps(&left));
        assert!(anchor(2, 3, Some(3), Some(6)).overlaps(&anchor(3, 4, Some(5), None)));
        assert!(!anchor(2, 3, Some(3), Some(4)).overlaps(&anchor(3, 4, Some(4), None)));
        assert!(anchor(2, 2, Some(3), Some(1)).overlaps(&left));
    }

    #[test]
    fn out_of_range_frame_link_color_falls_back_with_warning_on_lenient_load() {
        let mut file = parse_links(YAML).unwrap();
        let mut second = file.regions[0].clone();
        second.id = "reg_two".to_string();
        let (from_id, to_id) = (file.regions[0].id.clone(), second.id.clone());
        file.regions.push(second);
        file.frame_links.push(FrameLink {
            id: "flk_tone".to_string(),
            from_region_id: from_id,
            to_region_id: to_id,
            from_port: None,
            to_port: None,
            color: Some(9),
            created_at: String::new(),
            updated_at: String::new(),
        });
        file.schema = file.canonical_schema();
        let text = serde_norway::to_string(&file).unwrap();
        assert!(parse_links(&text).is_err(), "严格解析必须拒绝越界 color");
        let (loaded, warnings, _) = parse_links_lenient(&text).unwrap();
        assert_eq!(loaded.frame_links.len(), 1);
        assert_eq!(loaded.frame_links[0].color, None, "宽松回退应为默认色");
        assert!(
            warnings.iter().any(|w| w.contains("颜色档超出")),
            "{warnings:?}"
        );
    }
}
