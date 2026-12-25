use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use heron_domain::links::{
    compare_frame_links, compare_frame_ports, compare_port_bindings, FrameEndpoint, FrameOwner,
    FramePort, FrameSide, LinksFile,
};
use heron_store::workspace::{CustomPortsState, PortBindingUpdate};

use super::*;

static NEXT_FRAME_PORT: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FramePortReceipt {
    pub state: ProjectState,
    pub port: FramePort,
}

fn closed() -> AppError {
    AppError::Validation("项目已关闭。".into())
}

fn next_port_id(file: &LinksFile) -> String {
    loop {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |duration| duration.as_nanos());
        let sequence = NEXT_FRAME_PORT.fetch_add(1, Ordering::Relaxed);
        let candidate = format!("port_{stamp:x}_{sequence:x}");
        if !file
            .frame_ports
            .iter()
            .any(|set| set.ports.iter().any(|port| port.id == candidate))
        {
            return candidate;
        }
    }
}

impl ProjectSession {
    fn apply_custom_state(
        &mut self,
        state: ProjectState,
        custom: CustomPortsState,
    ) -> ProjectState {
        self.registry.file.frame_ports = custom.frame_ports;
        self.registry.file.port_bindings = custom.port_bindings;
        self.finish_mutation(state)
    }
}

pub(super) fn validate_port_selection(
    file: &LinksFile,
    link: &Link,
    paper_port: Option<&str>,
    code_port: Option<&str>,
) -> Result<(), AppError> {
    if let Some(port_id) = paper_port {
        let owner = file
            .frame_ports
            .iter()
            .find(|set| set.ports.iter().any(|port| port.id == port_id))
            .map(|set| &set.owner)
            .ok_or_else(|| AppError::Validation(format!("自定义连线点 `{port_id}` 不存在。")))?;
        let valid = matches!(
            owner,
            FrameOwner::Region { id } if link.region_id.as_deref() == Some(id.as_str())
        );
        if !valid {
            return Err(AppError::Validation(format!(
                "关联 `{}` 不能使用另一框的连线点 `{port_id}`。",
                link.id
            )));
        }
    }
    if let Some(port_id) = code_port {
        let owner = file
            .frame_ports
            .iter()
            .find(|set| set.ports.iter().any(|port| port.id == port_id))
            .map(|set| &set.owner)
            .ok_or_else(|| AppError::Validation(format!("自定义连线点 `{port_id}` 不存在。")))?;
        if !owner.matches_code(&link.code) {
            return Err(AppError::Validation(format!(
                "关联 `{}` 不能使用另一框的连线点 `{port_id}`。",
                link.id
            )));
        }
    }
    Ok(())
}

pub(crate) fn prune_file_ports(file: &mut LinksFile) {
    if file.frame_ports.is_empty() && file.port_bindings.is_empty() && file.frame_links.is_empty() {
        return;
    }
    let regions: HashSet<String> = file
        .regions
        .iter()
        .map(|region| region.id.clone())
        .collect();
    let code_anchors: Vec<CodeAnchor> = file
        .code_blocks
        .iter()
        .map(|block| block.code.clone())
        .chain(file.links.iter().map(|link| link.code.clone()))
        .collect();
    let links: HashMap<String, (Option<String>, CodeAnchor)> = file
        .links
        .iter()
        .map(|link| (link.id.clone(), (link.region_id.clone(), link.code.clone())))
        .collect();

    let mut seen_owners = HashSet::new();
    let mut port_owners: HashMap<String, FrameOwner> = HashMap::new();
    let mut sets = Vec::new();
    for raw in std::mem::take(&mut file.frame_ports) {
        let owner_exists = match &raw.owner {
            FrameOwner::Region { id } => regions.contains(id),
            FrameOwner::Code { .. } => code_anchors.iter().any(|code| raw.owner.matches_code(code)),
        };
        if !owner_exists || raw.ports.is_empty() || !seen_owners.insert(raw.owner.clone()) {
            continue;
        }
        for port in &raw.ports {
            port_owners.insert(port.id.clone(), raw.owner.clone());
        }
        sets.push(raw);
    }
    file.frame_ports = sets;

    let mut seen_links = HashSet::new();
    let mut bindings = Vec::new();
    for mut binding in std::mem::take(&mut file.port_bindings) {
        if !seen_links.insert(binding.link_id.clone()) {
            continue;
        }
        let Some((region_id, code)) = links.get(&binding.link_id) else {
            continue;
        };
        if binding.paper_port.as_ref().is_some_and(|port_id| {
            !port_owners.get(port_id).is_some_and(|owner| {
                matches!(
                    owner,
                    FrameOwner::Region { id } if region_id.as_deref() == Some(id.as_str())
                )
            })
        }) {
            binding.paper_port = None;
        }
        if binding.code_port.as_ref().is_some_and(|port_id| {
            !port_owners
                .get(port_id)
                .is_some_and(|owner| owner.matches_code(code))
        }) {
            binding.code_port = None;
        }
        if binding.paper_port.is_some() || binding.code_port.is_some() {
            bindings.push(binding);
        }
    }
    file.port_bindings = bindings;
    let mut seen_pairs = HashSet::new();
    let mut frame_links = Vec::new();
    for mut frame_link in std::mem::take(&mut file.frame_links) {
        if !regions.contains(&frame_link.from_region_id)
            || !regions.contains(&frame_link.to_region_id)
            || frame_link.from_region_id == frame_link.to_region_id
        {
            continue;
        }
        let pair = if frame_link.from_region_id <= frame_link.to_region_id {
            (
                frame_link.from_region_id.clone(),
                frame_link.to_region_id.clone(),
            )
        } else {
            (
                frame_link.to_region_id.clone(),
                frame_link.from_region_id.clone(),
            )
        };
        if !seen_pairs.insert(pair) {
            continue;
        }
        if frame_link.from_port.as_ref().is_some_and(|port_id| {
            !port_owners.get(port_id).is_some_and(|owner| {
                matches!(
                    owner,
                    FrameOwner::Region { id } if id == &frame_link.from_region_id
                )
            })
        }) {
            frame_link.from_port = None;
        }
        if frame_link.to_port.as_ref().is_some_and(|port_id| {
            !port_owners.get(port_id).is_some_and(|owner| {
                matches!(
                    owner,
                    FrameOwner::Region { id } if id == &frame_link.to_region_id
                )
            })
        }) {
            frame_link.to_port = None;
        }
        frame_links.push(frame_link);
    }
    file.frame_links = frame_links;
    for set in &mut file.frame_ports {
        set.ports.sort();
    }
    file.frame_ports.sort_by(compare_frame_ports);
    file.port_bindings.sort_by(compare_port_bindings);
    file.frame_links.sort_by(compare_frame_links);
}

impl ProjectSession {
    pub fn add_frame_port(
        &mut self,
        endpoint: FrameEndpoint,
        side: FrameSide,
        offset_milli: u16,
    ) -> Result<FramePortReceipt, AppError> {
        if self.lock.is_none() {
            return Err(closed());
        }
        if offset_milli > 1000 {
            return Err(AppError::Validation(
                "自定义连线点位置必须在 0..=1000。".into(),
            ));
        }
        if self.registry.file.frame_owner(&endpoint).is_none() {
            return Err(AppError::Validation("自定义连线点所属框不存在。".into()));
        }
        let port = FramePort {
            id: next_port_id(&self.registry.file),
            side,
            offset_milli,
        };
        let (state, custom) = self.database.add_frame_port(
            &self.project_key,
            self.state.registry_revision,
            &endpoint,
            &port,
        )?;
        let state = self.apply_custom_state(state, custom);
        Ok(FramePortReceipt { state, port })
    }

    pub fn move_frame_port(
        &mut self,
        endpoint: FrameEndpoint,
        port_id: &str,
        side: FrameSide,
        offset_milli: u16,
    ) -> Result<ProjectState, AppError> {
        if self.lock.is_none() {
            return Err(closed());
        }
        if offset_milli > 1000 {
            return Err(AppError::Validation(
                "自定义连线点位置必须在 0..=1000。".into(),
            ));
        }
        let (state, custom) = self.database.move_frame_port(
            &self.project_key,
            self.state.registry_revision,
            &endpoint,
            port_id,
            side,
            offset_milli,
        )?;
        Ok(self.apply_custom_state(state, custom))
    }

    pub fn remove_frame_port(
        &mut self,
        endpoint: FrameEndpoint,
        port_id: &str,
    ) -> Result<ProjectState, AppError> {
        if self.lock.is_none() {
            return Err(closed());
        }
        let (state, custom) = self.database.remove_frame_port(
            &self.project_key,
            self.state.registry_revision,
            &endpoint,
            port_id,
        )?;
        Ok(self.apply_custom_state(state, custom))
    }

    pub fn set_port_binding(
        &mut self,
        link_id: &str,
        paper_port: Option<String>,
        code_port: Option<String>,
    ) -> Result<ProjectState, AppError> {
        if self.lock.is_none() {
            return Err(closed());
        }
        let update = PortBindingUpdate {
            link_id: link_id.to_string(),
            paper_port,
            code_port,
        };
        let (state, custom) = self.database.set_port_binding(
            &self.project_key,
            self.state.registry_revision,
            &update,
        )?;
        Ok(self.apply_custom_state(state, custom))
    }

    pub fn place_frame_port_and_bind(
        &mut self,
        endpoint: FrameEndpoint,
        side: FrameSide,
        offset_milli: u16,
        link_ids: &[String],
    ) -> Result<(ProjectState, FramePort), AppError> {
        if self.lock.is_none() {
            return Err(closed());
        }
        if offset_milli > 1000 {
            return Err(AppError::Validation(
                "自定义连线点位置必须在 0..=1000。".into(),
            ));
        }
        if self.registry.file.frame_owner(&endpoint).is_none() {
            return Err(AppError::Validation("自定义连线点所属框不存在。".into()));
        }
        let candidate = next_port_id(&self.registry.file);
        let (state, custom, port) = self.database.place_frame_port_and_bind(
            &self.project_key,
            self.state.registry_revision,
            &endpoint,
            side,
            offset_milli,
            &candidate,
            link_ids,
        )?;
        let state = self.apply_custom_state(state, custom);
        Ok((state, port))
    }
}

pub(super) fn link_binding(
    file: &LinksFile,
    link: &Link,
    paper_port: Option<String>,
    code_port: Option<String>,
) -> Result<Option<heron_domain::links::PortBinding>, AppError> {
    validate_port_selection(file, link, paper_port.as_deref(), code_port.as_deref())?;
    if paper_port.is_none() && code_port.is_none() {
        return Ok(None);
    }
    Ok(Some(heron_domain::links::PortBinding {
        link_id: link.id.clone(),
        paper_port,
        code_port,
    }))
}
