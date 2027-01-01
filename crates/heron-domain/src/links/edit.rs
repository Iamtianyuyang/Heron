use super::*;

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
