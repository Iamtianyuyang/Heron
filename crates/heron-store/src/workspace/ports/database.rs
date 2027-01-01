use super::*;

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

    pub(in crate::workspace) fn apply_explicit_binding(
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
