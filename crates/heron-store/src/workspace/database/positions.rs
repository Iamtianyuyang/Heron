//! `Database` 的这一组方法：从 `workspace.rs` 原样切出，只是换了位置。

use super::super::*;
use rusqlite::params;

impl Database {
    pub fn load_registry(&self, project_key: &str) -> Result<LoadedRegistry, WorkspaceError> {
        let connection = self.connect().map_err(WorkspaceError::Database)?;
        let snapshot = connection.unchecked_transaction()?;
        Self::read_registry(&snapshot, project_key)
    }

    pub(crate) fn read_registry(
        connection: &Connection,
        project_key: &str,
    ) -> Result<LoadedRegistry, WorkspaceError> {
        let state = require_project(connection, project_key)?;
        if !state.loaded {
            let mut file = LinksFile::default();
            file.schema = state.registry_schema;
            file.schema = file.canonical_schema();
            return Ok(LoadedRegistry {
                state,
                file,
                warnings: Vec::new(),
            });
        }
        let mut statement = connection
            .prepare("SELECT * FROM workspace_regions WHERE project_key = ?1 ORDER BY id")?;
        let regions = statement
            .query_map(params![project_key], region_from_row)?
            .collect::<Result<Vec<_>, _>>()?;
        let mut statement = connection
            .prepare("SELECT * FROM workspace_code_blocks WHERE project_key = ?1 ORDER BY id")?;
        let code_blocks = statement
            .query_map(params![project_key], code_block_from_row)?
            .collect::<Result<Vec<_>, _>>()?;
        let mut statement = connection
            .prepare("SELECT * FROM workspace_links WHERE project_key = ?1 ORDER BY id")?;
        let links = statement
            .query_map(params![project_key], link_from_row)?
            .collect::<Result<Vec<_>, _>>()?;
        let mut statement = connection
            .prepare("SELECT * FROM workspace_evidence WHERE project_key = ?1 ORDER BY id")?;
        let evidence = statement
            .query_map(params![project_key], evidence_from_row)?
            .collect::<Result<Vec<_>, _>>()?;
        let mut statement = connection
            .prepare("SELECT * FROM workspace_frame_links WHERE project_key = ?1 ORDER BY id")?;
        let mut frame_links = statement
            .query_map(params![project_key], frame_link_from_row)?
            .collect::<Result<Vec<_>, _>>()?;
        let mut warnings = Vec::new();
        for frame_link in &mut frame_links {
            if sanitize_frame_link_color(frame_link) {
                warnings.push(format!(
                    "框间关联 `{}` 的颜色档超出 0–7，已回退为默认色。",
                    frame_link.id
                ));
            }
        }
        let custom_ports = ports::read_custom_ports(connection, project_key)?;
        let mut file = LinksFile {
            schema: state.registry_schema,
            regions,
            code_blocks,
            links,
            evidence,
            frame_ports: custom_ports.frame_ports,
            port_bindings: custom_ports.port_bindings,
            frame_links,
        };
        file.schema = file.canonical_schema();
        file.sort();
        Ok(LoadedRegistry {
            state,
            file,
            warnings,
        })
    }

    pub fn initialize_registry(
        &self,
        project_key: &str,
        file: &LinksFile,
    ) -> Result<ProjectState, WorkspaceError> {
        file.validate().map_err(WorkspaceError::Validation)?;
        self.run_write(|connection| {
            let state = require_project(connection, project_key)?;
            if state.loaded {
                return Err(WorkspaceError::StaleRevision {
                    expected: 0,
                    actual: state.registry_revision,
                });
            }
            write_all_records(connection, project_key, file)?;
            clear_changes(connection, project_key)?;
            connection.execute(
                "UPDATE workspace_projects
                 SET loaded = 1, registry_schema = ?2, registry_revision = ?3, updated_at = ?4
                 WHERE project_key = ?1",
                params![
                    project_key,
                    file.canonical_schema(),
                    (state.registry_revision + 1) as i64,
                    now_ms()
                ],
            )?;
            require_project(connection, project_key)
        })
    }

    pub fn replace_registry(
        &self,
        project_key: &str,
        expected_revision: u64,
        file: &LinksFile,
    ) -> Result<ProjectState, WorkspaceError> {
        file.validate().map_err(WorkspaceError::Validation)?;
        self.run_write(|connection| {
            let state = require_project(connection, project_key)?;
            check_revision(&state, expected_revision)?;
            write_all_records(connection, project_key, file)?;
            clear_changes(connection, project_key)?;
            connection.execute(
                "UPDATE workspace_projects
                 SET loaded = 1, registry_schema = ?2, registry_revision = ?3, updated_at = ?4
                 WHERE project_key = ?1",
                params![
                    project_key,
                    file.canonical_schema(),
                    (state.registry_revision + 1) as i64,
                    now_ms()
                ],
            )?;
            require_project(connection, project_key)
        })
    }

    pub fn upsert_region(
        &self,
        project_key: &str,
        expected_revision: u64,
        region: &Region,
    ) -> Result<ProjectState, WorkspaceError> {
        region.validate().map_err(WorkspaceError::Validation)?;
        self.run_write(|connection| {
            let state = require_project(connection, project_key)?;
            check_revision(&state, expected_revision)?;
            validate_region_parent(connection, project_key, region)?;
            if row_exists(connection, "workspace_code_blocks", project_key, &region.id)? {
                return Err(WorkspaceError::Validation(format!(
                    "conflicting code block and region id `{}`",
                    region.id
                )));
            }
            let before = load_region_by_id(connection, project_key, &region.id)?;
            upsert_region_row(connection, project_key, region)?;
            let rows = vec![ChangeRow {
                kind: EntityKind::Region,
                id: region.id.clone(),
                before: before.as_ref().map(encode_record).transpose()?,
                after: Some(encode_record(region)?),
            }];
            finish_change(connection, project_key, "upsert_region", rows)
        })
    }

    /// Persist a nested canvas move (parent change plus geometry) as one revision.
    pub fn upsert_region_with_margin_position(
        &self,
        project_key: &str,
        expected_revision: u64,
        region: &Region,
        position: &MarginPosition,
    ) -> Result<ProjectState, WorkspaceError> {
        region.validate().map_err(WorkspaceError::Validation)?;
        validate_margin_position(position)?;
        self.run_write(|connection| {
            let state = require_project(connection, project_key)?;
            check_revision(&state, expected_revision)?;
            validate_region_parent(connection, project_key, region)?;
            if row_exists(connection, "workspace_code_blocks", project_key, &region.id)? {
                return Err(WorkspaceError::Validation(format!(
                    "conflicting code block and region id `{}`",
                    region.id
                )));
            }
            let region_before = load_region_by_id(connection, project_key, &region.id)?;
            upsert_region_row(connection, project_key, region)?;
            let stored = MarginPosition {
                updated_at: now_ms(),
                ..position.clone()
            };
            let position_before = load_margin_position_by_key(
                connection,
                project_key,
                &stored.document_path,
                &stored.note_key,
            )?;
            upsert_margin_position_row(connection, project_key, &stored)?;
            let rows = vec![
                ChangeRow {
                    kind: EntityKind::Region,
                    id: region.id.clone(),
                    before: region_before.as_ref().map(encode_record).transpose()?,
                    after: Some(encode_record(region)?),
                },
                ChangeRow {
                    kind: EntityKind::MarginPosition,
                    id: encode_margin_position_entity_id(&stored.document_path, &stored.note_key)?,
                    before: position_before.as_ref().map(encode_record).transpose()?,
                    after: Some(encode_record(&stored)?),
                },
            ];
            finish_change(
                connection,
                project_key,
                "upsert_region_with_margin_position",
                rows,
            )
        })
    }

    /// Persist an optional region update and multiple card positions in one undo group.
    pub fn upsert_canvas_layout(
        &self,
        project_key: &str,
        expected_revision: u64,
        region: Option<&Region>,
        positions: &[MarginPosition],
    ) -> Result<ProjectState, WorkspaceError> {
        if region.is_none() && positions.is_empty() {
            return Err(WorkspaceError::Validation(
                "canvas layout has no changes to persist".to_string(),
            ));
        }
        if let Some(region) = region {
            region.validate().map_err(WorkspaceError::Validation)?;
        }
        for (index, position) in positions.iter().enumerate() {
            validate_margin_position(position)?;
            if positions[..index].iter().any(|existing| {
                existing.document_path == position.document_path
                    && existing.note_key == position.note_key
            }) {
                return Err(WorkspaceError::Validation(format!(
                    "duplicate canvas position `{}` / `{}`",
                    position.document_path, position.note_key
                )));
            }
        }
        self.run_write(|connection| {
            let state = require_project(connection, project_key)?;
            check_revision(&state, expected_revision)?;
            let mut rows = Vec::with_capacity(positions.len() + usize::from(region.is_some()));
            if let Some(region) = region {
                validate_region_parent(connection, project_key, region)?;
                if row_exists(connection, "workspace_code_blocks", project_key, &region.id)? {
                    return Err(WorkspaceError::Validation(format!(
                        "conflicting code block and region id `{}`",
                        region.id
                    )));
                }
                let before = load_region_by_id(connection, project_key, &region.id)?;
                upsert_region_row(connection, project_key, region)?;
                rows.push(ChangeRow {
                    kind: EntityKind::Region,
                    id: region.id.clone(),
                    before: before.as_ref().map(encode_record).transpose()?,
                    after: Some(encode_record(region)?),
                });
            }
            let timestamp = now_ms();
            for position in positions {
                let stored = MarginPosition {
                    updated_at: timestamp,
                    ..position.clone()
                };
                let before = load_margin_position_by_key(
                    connection,
                    project_key,
                    &stored.document_path,
                    &stored.note_key,
                )?;
                upsert_margin_position_row(connection, project_key, &stored)?;
                rows.push(ChangeRow {
                    kind: EntityKind::MarginPosition,
                    id: encode_margin_position_entity_id(&stored.document_path, &stored.note_key)?,
                    before: before.as_ref().map(encode_record).transpose()?,
                    after: Some(encode_record(&stored)?),
                });
            }
            finish_change(connection, project_key, "upsert_canvas_layout", rows)
        })
    }

    pub fn remove_region(
        &self,
        project_key: &str,
        expected_revision: u64,
        id: &str,
    ) -> Result<ProjectState, WorkspaceError> {
        self.run_write(|connection| {
            let state = require_project(connection, project_key)?;
            check_revision(&state, expected_revision)?;
            let before_custom = ports::read_custom_ports(connection, project_key)?;
            let region = load_region_by_id(connection, project_key, id)?
                .ok_or_else(|| WorkspaceError::NotFound(format!("region `{id}`")))?;
            let mut rows = Vec::new();

            let children = {
                let mut statement = connection.prepare(
                    "SELECT * FROM workspace_regions
                     WHERE project_key = ?1 AND parent_id = ?2 ORDER BY id",
                )?;
                let rows = statement
                    .query_map(params![project_key, id], region_from_row)?
                    .collect::<Result<Vec<_>, _>>()?;
                rows
            };
            for mut child in children {
                let before = encode_record(&child)?;
                child.parent_id = None;
                upsert_region_row(connection, project_key, &child)?;
                rows.push(ChangeRow {
                    kind: EntityKind::Region,
                    id: child.id.clone(),
                    before: Some(before),
                    after: Some(encode_record(&child)?),
                });
            }

            let links = {
                let mut statement = connection.prepare(
                    "SELECT * FROM workspace_links
                     WHERE project_key = ?1 AND region_id = ?2 ORDER BY id",
                )?;
                let rows = statement
                    .query_map(params![project_key, id], link_from_row)?
                    .collect::<Result<Vec<_>, _>>()?;
                rows
            };
            for mut link in links {
                let before = encode_record(&link)?;
                link.region_id = None;
                upsert_link_row(connection, project_key, &link)?;
                rows.push(ChangeRow {
                    kind: EntityKind::Link,
                    id: link.id.clone(),
                    before: Some(before),
                    after: Some(encode_record(&link)?),
                });
            }

            let evidence = {
                let mut statement = connection.prepare(
                    "SELECT * FROM workspace_evidence
                     WHERE project_key = ?1 AND region_id = ?2 ORDER BY id",
                )?;
                let rows = statement
                    .query_map(params![project_key, id], evidence_from_row)?
                    .collect::<Result<Vec<_>, _>>()?;
                rows
            };
            for mut item in evidence {
                let before = encode_record(&item)?;
                item.region_id = None;
                upsert_evidence_row(connection, project_key, &item)?;
                rows.push(ChangeRow {
                    kind: EntityKind::Evidence,
                    id: item.id.clone(),
                    before: Some(before),
                    after: Some(encode_record(&item)?),
                });
            }

            let frame_links = {
                let mut statement = connection.prepare(
                    "SELECT * FROM workspace_frame_links
                     WHERE project_key = ?1 AND (from_region_id = ?2 OR to_region_id = ?2)
                     ORDER BY id",
                )?;
                let rows = statement
                    .query_map(params![project_key, id], frame_link_from_row)?
                    .collect::<Result<Vec<_>, _>>()?;
                rows
            };
            for frame_link in frame_links {
                delete_entity(
                    connection,
                    project_key,
                    EntityKind::FrameLink,
                    &frame_link.id,
                )?;
                rows.push(ChangeRow {
                    kind: EntityKind::FrameLink,
                    id: frame_link.id.clone(),
                    before: Some(encode_record(&frame_link)?),
                    after: None,
                });
            }

            delete_entity(connection, project_key, EntityKind::Region, id)?;
            rows.push(ChangeRow {
                kind: EntityKind::Region,
                id: id.to_string(),
                before: Some(encode_record(&region)?),
                after: None,
            });
            ports::reconcile_and_commit_custom_ports(
                connection,
                project_key,
                &before_custom,
                &mut rows,
            )?;
            finish_change(connection, project_key, "remove_region", rows)
        })
    }
}
