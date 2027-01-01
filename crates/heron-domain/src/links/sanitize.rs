use super::*;

pub(super) fn invalid_region_parents(regions: &[Region]) -> HashMap<String, &'static str> {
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

pub(super) fn sanitize_custom_ports(file: &mut LinksFile, warnings: &mut Vec<String>) {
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

pub(super) fn sanitize_frame_links(file: &mut LinksFile, warnings: &mut Vec<String>) {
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
