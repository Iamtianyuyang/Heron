use super::*;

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
