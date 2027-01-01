use std::collections::{HashMap, HashSet};

use heron_domain::{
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
mod database;
