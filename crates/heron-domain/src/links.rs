use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::paths::is_safe_relative;

/// Keep plain quote-based registries compatible with the v3 reader.
pub const LINKS_SCHEMA: u32 = 3;
pub const DRAWING_SCHEMA: u32 = 4;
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
}

impl Default for LinksFile {
    fn default() -> Self {
        Self {
            schema: LINKS_SCHEMA,
            regions: Vec::new(),
            code_blocks: Vec::new(),
            links: Vec::new(),
            evidence: Vec::new(),
        }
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
    /// 1-based column where the selection ends on the last line; 1 means it stopped at that line's start.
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
        if self.schema == DRAWING_SCHEMA
            || !self.code_blocks.is_empty()
            || self.regions.iter().any(|r| r.theory.area.is_some())
        {
            DRAWING_SCHEMA
        } else {
            LINKS_SCHEMA
        }
    }

    pub fn sort(&mut self) {
        self.code_blocks.sort_by(|a, b| {
            (&a.code.path, a.code.start, &a.id).cmp(&(&b.code.path, b.code.start, &b.id))
        });
        self.regions.sort_by(|left, right| {
            left.theory
                .path
                .cmp(&right.theory.path)
                .then_with(|| left.theory.heading.cmp(&right.theory.heading))
                .then_with(|| left.theory.start.text.cmp(&right.theory.start.text))
                .then_with(|| left.id.cmp(&right.id))
        });
        self.evidence.sort_by(|left, right| {
            left.path
                .cmp(&right.path)
                .then_with(|| left.id.cmp(&right.id))
        });
        self.links.sort_by(|left, right| {
            left.theory
                .path
                .cmp(&right.theory.path)
                .then_with(|| left.theory.heading.cmp(&right.theory.heading))
                .then_with(|| left.code.path.cmp(&right.code.path))
                .then_with(|| left.code.start.cmp(&right.code.start))
                .then_with(|| left.id.cmp(&right.id))
        });
    }

    pub fn validate(&self) -> Result<(), String> {
        if !matches!(
            self.schema,
            LINKS_SCHEMA_V1 | LINKS_SCHEMA_V2 | LINKS_SCHEMA | DRAWING_SCHEMA
        ) {
            return Err(format!(
                "unsupported theory/links.yaml schema {}, expected 1 through {DRAWING_SCHEMA}",
                self.schema
            ));
        }
        if self.schema == LINKS_SCHEMA_V1 && !self.evidence.is_empty() {
            return Err("schema 1 cannot carry evidence entries".to_string());
        }
        if self.regions.len() > 10_000
            || self.links.len() > 100_000
            || self.evidence.len() > 10_000
            || self.code_blocks.len() > 10_000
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
        Ok(())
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
        + records.code_blocks.len();
    let mut warnings = Vec::new();
    let mut file = LinksFile {
        schema: records.schema,
        regions: read_records(records.regions, "regions", &mut warnings),
        code_blocks: read_records(records.code_blocks, "code_blocks", &mut warnings),
        links: read_records(records.links, "links", &mut warnings),
        evidence: read_records(records.evidence, "evidence", &mut warnings),
    };
    if !matches!(
        file.schema,
        LINKS_SCHEMA_V1 | LINKS_SCHEMA_V2 | LINKS_SCHEMA | DRAWING_SCHEMA
    ) {
        return Err(format!(
            "theory/links.yaml 的 schema {} 不受支持，应为 1 至 {DRAWING_SCHEMA}",
            file.schema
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
    file.schema = file.canonical_schema();
    file.validate()
        .map_err(|error| format!("theory/links.yaml 结构无效：{error}"))?;
    let skipped = record_count
        - file.regions.len()
        - file.links.len()
        - file.evidence.len()
        - file.code_blocks.len();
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

// The same formula or variable may occur in distinct paper or source blocks.
fn association_identity(link: &Link) -> String {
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
        assert!(parse_links(&YAML.replace("schema: 1", "schema: 5"))
            .unwrap_err()
            .contains("unsupported theory/links.yaml schema 5"));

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
        assert!(parse_links_lenient(&YAML.replace("schema: 1", "schema: 5")).is_err());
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
}
