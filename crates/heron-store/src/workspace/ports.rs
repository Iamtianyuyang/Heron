use std::collections::{HashMap, HashSet};

use heron_domain::links::{
    association_identity, compare_frame_ports, compare_port_bindings, FrameEndpoint, FrameOwner,
    FramePort, FramePortSet, FrameSide, PortBinding, MAX_FRAME_PORTS, MAX_FRAME_PORTS_PER_OWNER,
};
use rusqlite::params;
use serde::{Deserialize, Serialize};

use super::*;

pub(super) const CUSTOM_PORTS_ENTITY_ID: &str = "custom_ports";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CustomPortsState {
    #[serde(default)]
    pub frame_ports: Vec<FramePortSet>,
    #[serde(default)]
    pub port_bindings: Vec<PortBinding>,
}

impl CustomPortsState {
    fn is_empty(&self) -> bool {
        self.frame_ports.is_empty() && self.port_bindings.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortBindingUpdate {
    pub link_id: String,
    pub paper_port: Option<String>,
    pub code_port: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeFrameResizeResult {
    pub state: ProjectState,
    pub code_blocks: Vec<String>,
    pub links: Vec<String>,
}

fn stale(message: &str) -> WorkspaceError {
    WorkspaceError::Validation(message.to_string())
}

fn valid_port_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '_' | '-' | '.')
        })
}

pub(super) fn normalize_custom_ports(state: &mut CustomPortsState) {
    for set in &mut state.frame_ports {
        set.ports.sort();
    }
    state.frame_ports.sort_by(compare_frame_ports);
    state.port_bindings.sort_by(compare_port_bindings);
}

pub(super) fn read_custom_ports(
    connection: &Connection,
    project_key: &str,
) -> Result<CustomPortsState, WorkspaceError> {
    let (frame_ports, port_bindings): (String, String) = connection.query_row(
        "SELECT frame_ports, port_bindings FROM workspace_projects WHERE project_key = ?1",
        params![project_key],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let mut state = CustomPortsState {
        frame_ports: serde_json::from_str(&frame_ports).map_err(|error| {
            WorkspaceError::Database(format!("cannot decode custom frame ports: {error}"))
        })?,
        port_bindings: serde_json::from_str(&port_bindings).map_err(|error| {
            WorkspaceError::Database(format!("cannot decode custom port bindings: {error}"))
        })?,
    };
    normalize_custom_ports(&mut state);
    Ok(state)
}

pub(super) fn write_custom_ports(
    connection: &Connection,
    project_key: &str,
    state: &CustomPortsState,
) -> Result<(), WorkspaceError> {
    let frame_ports = serde_json::to_string(&state.frame_ports)
        .map_err(|error| WorkspaceError::Database(error.to_string()))?;
    let port_bindings = serde_json::to_string(&state.port_bindings)
        .map_err(|error| WorkspaceError::Database(error.to_string()))?;
    connection.execute(
        "UPDATE workspace_projects
         SET frame_ports = ?2, port_bindings = ?3
         WHERE project_key = ?1",
        params![project_key, frame_ports, port_bindings],
    )?;
    Ok(())
}

fn encoded_custom_ports(state: &CustomPortsState) -> Result<Option<String>, WorkspaceError> {
    if state.is_empty() {
        Ok(None)
    } else {
        encode_record(state).map(Some)
    }
}

pub(super) fn commit_custom_ports(
    connection: &Connection,
    project_key: &str,
    before: &CustomPortsState,
    after: &mut CustomPortsState,
    rows: &mut Vec<ChangeRow>,
) -> Result<(), WorkspaceError> {
    normalize_custom_ports(after);
    if before == after {
        return Ok(());
    }
    write_custom_ports(connection, project_key, after)?;
    rows.push(ChangeRow {
        kind: EntityKind::CustomPorts,
        id: CUSTOM_PORTS_ENTITY_ID.to_string(),
        before: encoded_custom_ports(before)?,
        after: encoded_custom_ports(after)?,
    });
    Ok(())
}

pub(super) fn reconcile_and_commit_custom_ports(
    connection: &Connection,
    project_key: &str,
    before: &CustomPortsState,
    rows: &mut Vec<ChangeRow>,
) -> Result<CustomPortsState, WorkspaceError> {
    let mut after = before.clone();
    reconcile_custom_ports(connection, project_key, &mut after)?;
    commit_custom_ports(connection, project_key, before, &mut after, rows)?;
    Ok(after)
}

fn load_code_anchors(
    connection: &Connection,
    project_key: &str,
) -> Result<(Vec<CodeBlock>, Vec<Link>), WorkspaceError> {
    let mut blocks_statement = connection
        .prepare("SELECT * FROM workspace_code_blocks WHERE project_key = ?1 ORDER BY id")?;
    let blocks = blocks_statement
        .query_map(params![project_key], code_block_from_row)?
        .collect::<Result<Vec<_>, _>>()?;
    let mut links_statement =
        connection.prepare("SELECT * FROM workspace_links WHERE project_key = ?1 ORDER BY id")?;
    let links = links_statement
        .query_map(params![project_key], link_from_row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok((blocks, links))
}

fn owner_exists_in(
    owner: &FrameOwner,
    region_ids: &HashSet<String>,
    blocks: &[CodeBlock],
    links: &[Link],
) -> bool {
    match owner {
        FrameOwner::Region { id } => region_ids.contains(id),
        FrameOwner::Code { .. } => blocks
            .iter()
            .map(|block| &block.code)
            .chain(links.iter().map(|link| &link.code))
            .any(|code| owner.matches_code(code)),
    }
}

fn reconcile_custom_ports(
    connection: &Connection,
    project_key: &str,
    state: &mut CustomPortsState,
) -> Result<(), WorkspaceError> {
    if state.is_empty() {
        return Ok(());
    }
    let mut region_statement = connection
        .prepare("SELECT id FROM workspace_regions WHERE project_key = ?1 ORDER BY id")?;
    let region_ids = region_statement
        .query_map(params![project_key], |row| row.get::<_, String>(0))?
        .collect::<Result<HashSet<_>, _>>()?;
    let (blocks, links) = load_code_anchors(connection, project_key)?;
    let links_by_id: HashMap<&str, &Link> =
        links.iter().map(|link| (link.id.as_str(), link)).collect();

    state.frame_ports.retain(|set| {
        !set.ports.is_empty() && owner_exists_in(&set.owner, &region_ids, &blocks, &links)
    });

    let mut seen_owners = HashSet::new();
    let mut port_owners: HashMap<&str, &FrameOwner> = HashMap::new();
    for set in &state.frame_ports {
        if !seen_owners.insert(&set.owner) {
            return Err(WorkspaceError::Database(
                "duplicate custom frame port owner".into(),
            ));
        }
        for port in &set.ports {
            if port_owners.insert(port.id.as_str(), &set.owner).is_some() {
                return Err(WorkspaceError::Database(
                    "duplicate custom frame port id".into(),
                ));
            }
        }
    }

    let mut seen_links = HashSet::new();
    let mut bindings = Vec::with_capacity(state.port_bindings.len());
    for mut binding in std::mem::take(&mut state.port_bindings) {
        if !seen_links.insert(binding.link_id.clone()) {
            return Err(WorkspaceError::Database(
                "duplicate custom port binding".into(),
            ));
        }
        let Some(link) = links_by_id.get(binding.link_id.as_str()) else {
            continue;
        };
        if let Some(port_id) = &binding.paper_port {
            let valid = port_owners.get(port_id.as_str()).is_some_and(|owner| {
                matches!(
                    owner,
                    FrameOwner::Region { id } if link.region_id.as_deref() == Some(id.as_str())
                )
            });
            if !valid {
                binding.paper_port = None;
            }
        }
        if let Some(port_id) = &binding.code_port {
            let valid = port_owners
                .get(port_id.as_str())
                .is_some_and(|owner| owner.matches_code(&link.code));
            if !valid {
                binding.code_port = None;
            }
        }
        if binding.paper_port.is_some() || binding.code_port.is_some() {
            bindings.push(binding);
        }
    }
    state.port_bindings = bindings;
    normalize_custom_ports(state);
    Ok(())
}

fn resolve_frame_owner(
    connection: &Connection,
    project_key: &str,
    endpoint: &FrameEndpoint,
) -> Result<Option<FrameOwner>, WorkspaceError> {
    match endpoint {
        FrameEndpoint::Region(id) => Ok(load_region_by_id(connection, project_key, id)?
            .map(|region| FrameOwner::region(region.id))),
        FrameEndpoint::Code(id) => {
            if let Some(block) = load_code_block_by_id(connection, project_key, id)? {
                return Ok(Some(FrameOwner::code(&block.code)));
            }
            Ok(load_link_by_id(connection, project_key, id)?
                .filter(|link| !link.muted)
                .map(|link| FrameOwner::code(&link.code)))
        }
    }
}

fn port_owner_map(state: &CustomPortsState) -> Result<HashMap<&str, &FrameOwner>, WorkspaceError> {
    let mut owners = HashMap::new();
    for set in &state.frame_ports {
        for port in &set.ports {
            if owners.insert(port.id.as_str(), &set.owner).is_some() {
                return Err(WorkspaceError::Database(
                    "duplicate custom frame port id".into(),
                ));
            }
        }
    }
    Ok(owners)
}

fn validate_selected_port(
    owners: &HashMap<&str, &FrameOwner>,
    link: &Link,
    port_id: &str,
    paper: bool,
) -> Result<(), WorkspaceError> {
    let Some(owner) = owners.get(port_id) else {
        return Err(stale(&format!("自定义连线点 `{port_id}` 不存在。")));
    };
    let valid = if paper {
        matches!(
            owner,
            FrameOwner::Region { id } if link.region_id.as_deref() == Some(id.as_str())
        )
    } else {
        owner.matches_code(&link.code)
    };
    if !valid {
        return Err(stale(&format!(
            "关联 `{}` 不能使用另一框的连线点 `{port_id}`。",
            link.id
        )));
    }
    Ok(())
}

fn validate_binding_update(
    owners: &HashMap<&str, &FrameOwner>,
    link: &Link,
    paper_port: Option<&str>,
    code_port: Option<&str>,
) -> Result<(), WorkspaceError> {
    if let Some(port_id) = paper_port {
        validate_selected_port(owners, link, port_id, true)?;
    }
    if let Some(port_id) = code_port {
        validate_selected_port(owners, link, port_id, false)?;
    }
    Ok(())
}

fn upsert_binding(
    state: &mut CustomPortsState,
    link_id: &str,
    paper_port: Option<String>,
    code_port: Option<String>,
) {
    state
        .port_bindings
        .retain(|binding| binding.link_id != link_id);
    if paper_port.is_some() || code_port.is_some() {
        state.port_bindings.push(PortBinding {
            link_id: link_id.to_string(),
            paper_port,
            code_port,
        });
    }
}

fn same_code_key(left: &CodeAnchor, right: &CodeAnchor) -> bool {
    left.path == right.path
        && left.start == right.start
        && left.end == right.end
        && left.start_column == right.start_column
        && left.end_column == right.end_column
        && left.hash == right.hash
}

impl Database {
    pub fn load_custom_ports_state(
        &self,
        project_key: &str,
    ) -> Result<CustomPortsState, WorkspaceError> {
        let connection = self.connect().map_err(WorkspaceError::Database)?;
        require_project(&connection, project_key)?;
        read_custom_ports(&connection, project_key)
    }

    pub fn add_frame_port(
        &self,
        project_key: &str,
        expected_revision: u64,
        endpoint: &FrameEndpoint,
        port: &FramePort,
    ) -> Result<(ProjectState, CustomPortsState), WorkspaceError> {
        if !valid_port_id(&port.id) {
            return Err(stale(&format!("自定义连线点标识 `{}` 无效。", port.id)));
        }
        if port.offset_milli > 1000 {
            return Err(stale("自定义连线点位置必须在 0..=1000。"));
        }
        self.run_write(|connection| {
            let state = require_project(connection, project_key)?;
            check_revision(&state, expected_revision)?;
            let owner = resolve_frame_owner(connection, project_key, endpoint)?
                .ok_or_else(|| stale("自定义连线点所属框不存在。"))?;
            let before = read_custom_ports(connection, project_key)?;
            let mut after = before.clone();
            if after
                .frame_ports
                .iter()
                .any(|set| set.ports.iter().any(|existing| existing.id == port.id))
            {
                return Err(stale(&format!("自定义连线点标识 `{}` 已存在。", port.id)));
            }
            let total: usize = after.frame_ports.iter().map(|set| set.ports.len()).sum();
            if total >= MAX_FRAME_PORTS {
                return Err(stale(&format!(
                    "自定义连线点总数不能超过 {MAX_FRAME_PORTS}。"
                )));
            }
            if let Some(set) = after.frame_ports.iter_mut().find(|set| set.owner == owner) {
                if set.ports.len() >= MAX_FRAME_PORTS_PER_OWNER {
                    return Err(stale(&format!(
                        "每个框最多只能有 {MAX_FRAME_PORTS_PER_OWNER} 个自定义连线点。"
                    )));
                }
                if set.ports.iter().any(|existing| {
                    existing.side == port.side && existing.offset_milli == port.offset_milli
                }) {
                    return Err(stale("该位置已有自定义连线点。"));
                }
                set.ports.push(port.clone());
            } else {
                after.frame_ports.push(FramePortSet {
                    owner,
                    ports: vec![port.clone()],
                });
            }
            let mut rows = Vec::new();
            commit_custom_ports(connection, project_key, &before, &mut after, &mut rows)?;
            let state = finish_change(connection, project_key, "add_frame_port", rows)?;
            Ok((state, after))
        })
    }

    pub fn move_frame_port(
        &self,
        project_key: &str,
        expected_revision: u64,
        endpoint: &FrameEndpoint,
        port_id: &str,
        side: FrameSide,
        offset_milli: u16,
    ) -> Result<(ProjectState, CustomPortsState), WorkspaceError> {
        if offset_milli > 1000 {
            return Err(stale("自定义连线点位置必须在 0..=1000。"));
        }
        self.run_write(|connection| {
            let state = require_project(connection, project_key)?;
            check_revision(&state, expected_revision)?;
            let owner = resolve_frame_owner(connection, project_key, endpoint)?
                .ok_or_else(|| stale("自定义连线点所属框不存在。"))?;
            let before = read_custom_ports(connection, project_key)?;
            let mut after = before.clone();
            let set = after
                .frame_ports
                .iter_mut()
                .find(|set| set.owner == owner)
                .ok_or_else(|| stale("该框没有自定义连线点。"))?;
            let port_index = set
                .ports
                .iter()
                .position(|port| port.id == port_id)
                .ok_or_else(|| WorkspaceError::NotFound(format!("frame port `{port_id}`")))?;
            let port = &set.ports[port_index];
            if port.side == side && port.offset_milli == offset_milli {
                return Ok((state, before));
            }
            if set.ports.iter().any(|existing| {
                existing.id != port_id
                    && existing.side == side
                    && existing.offset_milli == offset_milli
            }) {
                return Err(stale("该位置已有自定义连线点。"));
            }
            let port = &mut set.ports[port_index];
            port.side = side;
            port.offset_milli = offset_milli;
            let mut rows = Vec::new();
            commit_custom_ports(connection, project_key, &before, &mut after, &mut rows)?;
            let state = finish_change(connection, project_key, "move_frame_port", rows)?;
            Ok((state, after))
        })
    }

    pub fn remove_frame_port(
        &self,
        project_key: &str,
        expected_revision: u64,
        endpoint: &FrameEndpoint,
        port_id: &str,
    ) -> Result<(ProjectState, CustomPortsState), WorkspaceError> {
        self.run_write(|connection| {
            let state = require_project(connection, project_key)?;
            check_revision(&state, expected_revision)?;
            let owner = resolve_frame_owner(connection, project_key, endpoint)?
                .ok_or_else(|| stale("自定义连线点所属框不存在。"))?;
            let before = read_custom_ports(connection, project_key)?;
            let mut after = before.clone();
            let set_index = after
                .frame_ports
                .iter()
                .position(|set| set.owner == owner)
                .ok_or_else(|| stale("该框没有自定义连线点。"))?;
            let port_index = after.frame_ports[set_index]
                .ports
                .iter()
                .position(|port| port.id == port_id)
                .ok_or_else(|| WorkspaceError::NotFound(format!("frame port `{port_id}`")))?;
            let mut using: Vec<String> = after
                .port_bindings
                .iter()
                .filter(|binding| {
                    binding.paper_port.as_deref() == Some(port_id)
                        || binding.code_port.as_deref() == Some(port_id)
                })
                .map(|binding| binding.link_id.clone())
                .collect();
            {
                let mut statement = connection.prepare(
                    "SELECT id FROM workspace_frame_links
                     WHERE project_key = ?1 AND (from_port = ?2 OR to_port = ?2)
                     ORDER BY id",
                )?;
                let frame_ids = statement
                    .query_map(params![project_key, port_id], |row| row.get::<_, String>(0))?
                    .collect::<Result<Vec<_>, _>>()?;
                using.extend(frame_ids);
            }
            if !using.is_empty() {
                return Err(stale(&format!(
                    "自定义连线点 `{port_id}` 仍被关联 {} 使用，请先解绑。",
                    using.join("、")
                )));
            }
            after.frame_ports[set_index].ports.remove(port_index);
            if after.frame_ports[set_index].ports.is_empty() {
                after.frame_ports.remove(set_index);
            }
            let mut rows = Vec::new();
            commit_custom_ports(connection, project_key, &before, &mut after, &mut rows)?;
            let state = finish_change(connection, project_key, "remove_frame_port", rows)?;
            Ok((state, after))
        })
    }

    pub fn set_port_binding(
        &self,
        project_key: &str,
        expected_revision: u64,
        update: &PortBindingUpdate,
    ) -> Result<(ProjectState, CustomPortsState), WorkspaceError> {
        self.run_write(|connection| {
            let state = require_project(connection, project_key)?;
            check_revision(&state, expected_revision)?;
            let link = load_link_by_id(connection, project_key, &update.link_id)?
                .ok_or_else(|| WorkspaceError::NotFound(format!("link `{}`", update.link_id)))?;
            let before = read_custom_ports(connection, project_key)?;
            let current = before
                .port_bindings
                .iter()
                .find(|binding| binding.link_id == update.link_id);
            let unchanged = match current {
                Some(binding) => {
                    binding.paper_port == update.paper_port && binding.code_port == update.code_port
                }
                None => update.paper_port.is_none() && update.code_port.is_none(),
            };
            if unchanged {
                return Ok((state, before));
            }
            let mut after = before.clone();
            let owners = port_owner_map(&before)?;
            validate_binding_update(
                &owners,
                &link,
                update.paper_port.as_deref(),
                update.code_port.as_deref(),
            )?;
            upsert_binding(
                &mut after,
                &update.link_id,
                update.paper_port.clone(),
                update.code_port.clone(),
            );
            let mut rows = Vec::new();
            commit_custom_ports(connection, project_key, &before, &mut after, &mut rows)?;
            let state = finish_change(connection, project_key, "set_port_binding", rows)?;
            Ok((state, after))
        })
    }

    // debt: 参数聚合成结构体重构前先让门禁变绿。
    #[allow(clippy::too_many_arguments)]
    pub fn place_frame_port_and_bind(
        &self,
        project_key: &str,
        expected_revision: u64,
        endpoint: &FrameEndpoint,
        side: FrameSide,
        offset_milli: u16,
        candidate_id: &str,
        link_ids: &[String],
    ) -> Result<(ProjectState, CustomPortsState, FramePort), WorkspaceError> {
        if !valid_port_id(candidate_id) {
            return Err(stale(&format!("自定义连线点标识 `{candidate_id}` 无效。")));
        }
        if offset_milli > 1000 {
            return Err(stale("自定义连线点位置必须在 0..=1000。"));
        }
        self.run_write(|connection| {
            let state = require_project(connection, project_key)?;
            check_revision(&state, expected_revision)?;
            let owner = resolve_frame_owner(connection, project_key, endpoint)?
                .ok_or_else(|| stale("自定义连线点所属框不存在。"))?;
            let paper = matches!(owner, FrameOwner::Region { .. });
            let before = read_custom_ports(connection, project_key)?;
            let mut after = before.clone();
            let existing = after
                .frame_ports
                .iter()
                .find(|set| set.owner == owner)
                .and_then(|set| {
                    set.ports
                        .iter()
                        .find(|port| port.side == side && port.offset_milli == offset_milli)
                })
                .cloned();
            let chosen = match existing {
                Some(port) => port,
                None => {
                    if after
                        .frame_ports
                        .iter()
                        .any(|set| set.ports.iter().any(|port| port.id == candidate_id))
                    {
                        return Err(stale(&format!(
                            "自定义连线点标识 `{candidate_id}` 已存在。"
                        )));
                    }
                    let total: usize = after.frame_ports.iter().map(|set| set.ports.len()).sum();
                    if total >= MAX_FRAME_PORTS {
                        return Err(stale(&format!(
                            "自定义连线点总数不能超过 {MAX_FRAME_PORTS}。"
                        )));
                    }
                    let port = FramePort {
                        id: candidate_id.to_owned(),
                        side,
                        offset_milli,
                    };
                    if let Some(set) = after.frame_ports.iter_mut().find(|set| set.owner == owner) {
                        if set.ports.len() >= MAX_FRAME_PORTS_PER_OWNER {
                            return Err(stale(&format!(
                                "每个框最多只能有 {MAX_FRAME_PORTS_PER_OWNER} 个自定义连线点。"
                            )));
                        }
                        set.ports.push(port.clone());
                    } else {
                        after.frame_ports.push(FramePortSet {
                            owner: owner.clone(),
                            ports: vec![port.clone()],
                        });
                    }
                    port
                }
            };
            let owners = port_owner_map(&after)?;
            let unique_links: std::collections::BTreeSet<&str> =
                link_ids.iter().map(String::as_str).collect();
            let mut updates = Vec::new();
            for link_id in unique_links {
                let link = load_link_by_id(connection, project_key, link_id)?
                    .ok_or_else(|| WorkspaceError::NotFound(format!("link `{link_id}`")))?;
                let (current_paper, current_code) = after
                    .port_bindings
                    .iter()
                    .find(|binding| binding.link_id == link_id)
                    .map(|binding| (binding.paper_port.clone(), binding.code_port.clone()))
                    .unwrap_or((None, None));
                let (next_paper, next_code) = if paper {
                    (Some(chosen.id.clone()), current_code)
                } else {
                    (current_paper, Some(chosen.id.clone()))
                };
                validate_binding_update(
                    &owners,
                    &link,
                    next_paper.as_deref(),
                    next_code.as_deref(),
                )?;
                updates.push((link_id.to_string(), next_paper, next_code));
            }
            for (link_id, next_paper, next_code) in updates {
                upsert_binding(&mut after, &link_id, next_paper, next_code);
            }
            let mut rows = Vec::new();
            commit_custom_ports(connection, project_key, &before, &mut after, &mut rows)?;
            if rows.is_empty() {
                return Ok((state, after, chosen));
            }
            let state = finish_change(connection, project_key, "place_frame_port_and_bind", rows)?;
            Ok((state, after, chosen))
        })
    }

    pub(super) fn apply_explicit_binding(
        connection: &Connection,
        project_key: &str,
        before: &CustomPortsState,
        link: &Link,
        paper_port: Option<&str>,
        code_port: Option<&str>,
        rows: &mut Vec<ChangeRow>,
    ) -> Result<CustomPortsState, WorkspaceError> {
        let mut after = before.clone();
        reconcile_custom_ports(connection, project_key, &mut after)?;
        let owners = port_owner_map(&after)?;
        validate_binding_update(&owners, link, paper_port, code_port)?;
        upsert_binding(
            &mut after,
            &link.id,
            paper_port.map(str::to_string),
            code_port.map(str::to_string),
        );
        commit_custom_ports(connection, project_key, before, &mut after, rows)?;
        Ok(after)
    }

    pub fn edit_checked_code_frame(
        &self,
        project_key: &str,
        expected_revision: u64,
        old_code: &CodeAnchor,
        new_code: &CodeAnchor,
        check_files: impl FnOnce() -> Result<(), WorkspaceError>,
    ) -> Result<CodeFrameResizeResult, WorkspaceError> {
        if old_code.path != new_code.path {
            return Err(stale("代码框缩放不能切换到另一源文件。"));
        }
        self.run_write(|connection| {
            let state = require_project(connection, project_key)?;
            check_revision(&state, expected_revision)?;
            check_files()?;
            let (blocks, links) = load_code_anchors(connection, project_key)?;
            let matching_blocks: Vec<&CodeBlock> = blocks
                .iter()
                .filter(|block| same_code_key(&block.code, old_code))
                .collect();
            let matching_links: Vec<&Link> = links
                .iter()
                .filter(|link| same_code_key(&link.code, old_code))
                .collect();
            if matching_blocks.is_empty() && matching_links.is_empty() {
                return Err(stale("共享代码框已变化，请重新选择。"));
            }
            let draft_path = SourceDraftPath::parse(&old_code.path)
                .map_err(|_| stale("代码框路径无法用于源码草稿检查。"))?;
            let draft_exists: bool = connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM workspace_source_drafts
                 WHERE project_key = ?1 AND path_key = ?2)",
                params![project_key, draft_path.key()],
                |row| row.get(0),
            )?;
            if draft_exists {
                return Err(stale("源码有未保存草稿，不能缩放代码框。"));
            }
            for block in &blocks {
                if !same_code_key(&block.code, old_code) && block.code.overlaps(new_code) {
                    return Err(stale("目标范围与已有代码框重叠。"));
                }
            }
            for link in &links {
                if !same_code_key(&link.code, old_code) && link.code.overlaps(new_code) {
                    return Err(stale("目标范围与已有代码框重叠。"));
                }
            }

            let mut updated_blocks = Vec::with_capacity(matching_blocks.len());
            for block in &matching_blocks {
                let mut updated = (*block).clone();
                updated.code = new_code.clone();
                updated.validate().map_err(WorkspaceError::Validation)?;
                updated_blocks.push(updated);
            }
            let mut updated_links = Vec::with_capacity(matching_links.len());
            for link in &matching_links {
                let mut updated = (*link).clone();
                updated.code = new_code.clone();
                updated.validate().map_err(WorkspaceError::Validation)?;
                updated_links.push(updated);
            }
            let updated_by_id: HashMap<&str, &Link> = updated_links
                .iter()
                .map(|link| (link.id.as_str(), link))
                .collect();
            let mut associations = HashSet::new();
            for link in &links {
                let proposed = updated_by_id.get(link.id.as_str()).copied().unwrap_or(link);
                if !associations.insert(association_identity(proposed)) {
                    return Err(stale(&format!("缩放会产生重复关联 `{}`。", proposed.id)));
                }
            }

            if new_code == old_code {
                return Ok(CodeFrameResizeResult {
                    state,
                    code_blocks: updated_blocks.into_iter().map(|block| block.id).collect(),
                    links: updated_links.into_iter().map(|link| link.id).collect(),
                });
            }

            let before_custom = read_custom_ports(connection, project_key)?;
            let old_owner = FrameOwner::code(old_code);
            let new_owner = FrameOwner::code(new_code);
            if old_owner != new_owner
                && before_custom
                    .frame_ports
                    .iter()
                    .any(|set| set.owner == old_owner)
                && before_custom
                    .frame_ports
                    .iter()
                    .any(|set| set.owner == new_owner)
            {
                return Err(stale("目标代码框已有另一组自定义连线点。"));
            }
            let mut rows = Vec::new();
            for block in &updated_blocks {
                let before = matching_blocks
                    .iter()
                    .find(|item| item.id == block.id)
                    .ok_or_else(|| stale("代码块已变化。"))?;
                upsert_code_block_row(connection, project_key, block)?;
                rows.push(ChangeRow {
                    kind: EntityKind::CodeBlock,
                    id: block.id.clone(),
                    before: Some(encode_record(*before)?),
                    after: Some(encode_record(block)?),
                });
            }
            for link in &updated_links {
                let before = matching_links
                    .iter()
                    .find(|item| item.id == link.id)
                    .ok_or_else(|| stale("关联已变化。"))?;
                upsert_link_row(connection, project_key, link)?;
                rows.push(ChangeRow {
                    kind: EntityKind::Link,
                    id: link.id.clone(),
                    before: Some(encode_record(*before)?),
                    after: Some(encode_record(link)?),
                });
            }
            let mut after_custom = before_custom.clone();
            for set in &mut after_custom.frame_ports {
                if set.owner == old_owner {
                    set.owner = new_owner.clone();
                }
            }
            reconcile_custom_ports(connection, project_key, &mut after_custom)?;
            commit_custom_ports(
                connection,
                project_key,
                &before_custom,
                &mut after_custom,
                &mut rows,
            )?;
            let state = finish_change(connection, project_key, "resize_code_frame", rows)?;
            Ok(CodeFrameResizeResult {
                state,
                code_blocks: updated_blocks.into_iter().map(|block| block.id).collect(),
                links: updated_links.into_iter().map(|link| link.id).collect(),
            })
        })
    }
}
