//! `Database` 的这一组方法：从 `workspace.rs` 原样切出，只是换了位置。

use super::super::*;
use rusqlite::params;

impl Database {
    pub fn upsert_code_block(
        &self,
        project_key: &str,
        expected_revision: u64,
        block: &CodeBlock,
    ) -> Result<ProjectState, WorkspaceError> {
        block.validate().map_err(WorkspaceError::Validation)?;
        self.run_write(|connection| {
            let state = require_project(connection, project_key)?;
            check_revision(&state, expected_revision)?;
            let before_custom = ports::read_custom_ports(connection, project_key)?;
            if row_exists(connection, "workspace_links", project_key, &block.id)? {
                return Err(WorkspaceError::Validation(format!(
                    "conflicting code block and link id `{}`",
                    block.id
                )));
            }
            let before = load_code_block_by_id(connection, project_key, &block.id)?;
            upsert_code_block_row(connection, project_key, block)?;
            let mut rows = vec![ChangeRow {
                kind: EntityKind::CodeBlock,
                id: block.id.clone(),
                before: before.as_ref().map(encode_record).transpose()?,
                after: Some(encode_record(block)?),
            }];
            ports::reconcile_and_commit_custom_ports(
                connection,
                project_key,
                &before_custom,
                &mut rows,
            )?;
            finish_change(connection, project_key, "upsert_code_block", rows)
        })
    }

    pub fn remove_code_block(
        &self,
        project_key: &str,
        expected_revision: u64,
        id: &str,
    ) -> Result<ProjectState, WorkspaceError> {
        self.run_write(|connection| {
            let state = require_project(connection, project_key)?;
            check_revision(&state, expected_revision)?;
            let before_custom = ports::read_custom_ports(connection, project_key)?;
            let block = load_code_block_by_id(connection, project_key, id)?
                .ok_or_else(|| WorkspaceError::NotFound(format!("code block `{id}`")))?;
            let code = &block.code;
            let linked: bool = connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM workspace_links
                 WHERE project_key=?1 AND code_path=?2 AND code_start=?3 AND code_end=?4
                 AND code_start_column IS ?5 AND code_end_column IS ?6 AND code_hash=?7)",
                params![
                    project_key,
                    code.path,
                    code.start,
                    code.end,
                    code.start_column,
                    code.end_column,
                    code.hash
                ],
                |row| row.get(0),
            )?;
            if linked {
                return Err(WorkspaceError::Validation(
                    "此代码块仍有关联，请先断开连线或解除参数配对。".into(),
                ));
            }
            delete_entity(connection, project_key, EntityKind::CodeBlock, id)?;
            let mut rows = vec![ChangeRow {
                kind: EntityKind::CodeBlock,
                id: id.to_string(),
                before: Some(encode_record(&block)?),
                after: None,
            }];
            ports::reconcile_and_commit_custom_ports(
                connection,
                project_key,
                &before_custom,
                &mut rows,
            )?;
            finish_change(connection, project_key, "remove_code_block", rows)
        })
    }

    pub fn upsert_link(
        &self,
        project_key: &str,
        expected_revision: u64,
        link: &Link,
    ) -> Result<ProjectState, WorkspaceError> {
        link.validate().map_err(WorkspaceError::Validation)?;
        self.run_write(|connection| {
            let state = require_project(connection, project_key)?;
            check_revision(&state, expected_revision)?;
            let before_custom = ports::read_custom_ports(connection, project_key)?;
            if row_exists(connection, "workspace_code_blocks", project_key, &link.id)? {
                return Err(WorkspaceError::Validation(format!(
                    "conflicting code block and link id `{}`",
                    link.id
                )));
            }
            if let Some(region_id) = &link.region_id {
                if !row_exists(connection, "workspace_regions", project_key, region_id)? {
                    return Err(WorkspaceError::Validation(format!(
                        "link `{}` references missing region `{region_id}`",
                        link.id
                    )));
                }
            }
            let association = association_identity(link);
            let existing: Option<String> = connection
                .query_row(
                    "SELECT id FROM workspace_links
                     WHERE project_key = ?1 AND association_key = ?2 AND id <> ?3 LIMIT 1",
                    params![project_key, association, link.id],
                    |row| row.get(0),
                )
                .optional()?;
            if let Some(existing_id) = existing {
                return Err(WorkspaceError::Validation(format!(
                    "duplicate association `{existing_id}`"
                )));
            }
            let before = load_link_by_id(connection, project_key, &link.id)?;
            upsert_link_row(connection, project_key, link)?;
            let mut rows = vec![ChangeRow {
                kind: EntityKind::Link,
                id: link.id.clone(),
                before: before.as_ref().map(encode_record).transpose()?,
                after: Some(encode_record(link)?),
            }];
            ports::reconcile_and_commit_custom_ports(
                connection,
                project_key,
                &before_custom,
                &mut rows,
            )?;
            finish_change(connection, project_key, "upsert_link", rows)
        })
    }

    pub fn upsert_frame_link(
        &self,
        project_key: &str,
        expected_revision: u64,
        frame_link: &FrameLink,
    ) -> Result<ProjectState, WorkspaceError> {
        self.run_write(|connection| {
            let state = require_project(connection, project_key)?;
            check_revision(&state, expected_revision)?;
            validate_frame_link(connection, project_key, frame_link)?;
            let duplicate: Option<String> = connection
                .query_row(
                    "SELECT id FROM workspace_frame_links
                     WHERE project_key = ?1 AND id <> ?2
                       AND ((from_region_id = ?3 AND to_region_id = ?4)
                         OR (from_region_id = ?4 AND to_region_id = ?3))
                     LIMIT 1",
                    params![
                        project_key,
                        frame_link.id,
                        frame_link.from_region_id,
                        frame_link.to_region_id
                    ],
                    |row| row.get(0),
                )
                .optional()?;
            if let Some(existing) = duplicate {
                return Err(WorkspaceError::Validation(format!(
                    "duplicate frame link `{existing}`"
                )));
            }
            let before = load_frame_link_by_id(connection, project_key, &frame_link.id)?;
            upsert_frame_link_row(connection, project_key, frame_link)?;
            let rows = vec![ChangeRow {
                kind: EntityKind::FrameLink,
                id: frame_link.id.clone(),
                before: before.as_ref().map(encode_record).transpose()?,
                after: Some(encode_record(frame_link)?),
            }];
            finish_change(connection, project_key, "upsert_frame_link", rows)
        })
    }

    pub fn remove_frame_link(
        &self,
        project_key: &str,
        expected_revision: u64,
        id: &str,
    ) -> Result<ProjectState, WorkspaceError> {
        self.run_write(|connection| {
            let state = require_project(connection, project_key)?;
            check_revision(&state, expected_revision)?;
            let frame_link = load_frame_link_by_id(connection, project_key, id)?
                .ok_or_else(|| WorkspaceError::NotFound(format!("frame link `{id}`")))?;
            delete_entity(connection, project_key, EntityKind::FrameLink, id)?;
            let rows = vec![ChangeRow {
                kind: EntityKind::FrameLink,
                id: id.to_string(),
                before: Some(encode_record(&frame_link)?),
                after: None,
            }];
            finish_change(connection, project_key, "remove_frame_link", rows)
        })
    }

    /// Replace an existing link and optionally retain its old code anchor as a
    /// standalone block in the same undo group.
    pub fn rewire_link(
        &self,
        project_key: &str,
        expected_revision: u64,
        link: &Link,
        detached_code_block: Option<&CodeBlock>,
    ) -> Result<ProjectState, WorkspaceError> {
        self.rewire_link_with_state(project_key, expected_revision, link, detached_code_block)
            .map(|(state, _)| state)
    }

    pub fn rewire_link_with_state(
        &self,
        project_key: &str,
        expected_revision: u64,
        link: &Link,
        detached_code_block: Option<&CodeBlock>,
    ) -> Result<(ProjectState, CustomPortsState), WorkspaceError> {
        self.rewire_link_inner(
            project_key,
            expected_revision,
            link,
            detached_code_block,
            None,
            || Ok(()),
        )
    }

    // debt: 参数聚合成结构体重构前先让门禁变绿。
    #[allow(clippy::too_many_arguments)]
    pub fn rewire_link_with_ports(
        &self,
        project_key: &str,
        expected_revision: u64,
        link: &Link,
        detached_code_block: Option<&CodeBlock>,
        paper_port: Option<&str>,
        code_port: Option<&str>,
        check_files: impl FnOnce() -> Result<(), WorkspaceError>,
    ) -> Result<(ProjectState, CustomPortsState), WorkspaceError> {
        self.rewire_link_inner(
            project_key,
            expected_revision,
            link,
            detached_code_block,
            Some((paper_port, code_port)),
            check_files,
        )
    }

    fn rewire_link_inner(
        &self,
        project_key: &str,
        expected_revision: u64,
        link: &Link,
        detached_code_block: Option<&CodeBlock>,
        selection: Option<(Option<&str>, Option<&str>)>,
        check_files: impl FnOnce() -> Result<(), WorkspaceError>,
    ) -> Result<(ProjectState, CustomPortsState), WorkspaceError> {
        link.validate().map_err(WorkspaceError::Validation)?;
        if let Some(block) = detached_code_block {
            block.validate().map_err(WorkspaceError::Validation)?;
        }
        self.run_write(|connection| {
            let state = require_project(connection, project_key)?;
            check_revision(&state, expected_revision)?;
            check_files()?;
            let before_custom = ports::read_custom_ports(connection, project_key)?;
            if row_exists(connection, "workspace_code_blocks", project_key, &link.id)? {
                return Err(WorkspaceError::Validation(format!(
                    "conflicting code block and link id `{}`",
                    link.id
                )));
            }
            if let Some(region_id) = &link.region_id {
                if !row_exists(connection, "workspace_regions", project_key, region_id)? {
                    return Err(WorkspaceError::Validation(format!(
                        "link `{}` references missing region `{region_id}`",
                        link.id
                    )));
                }
            }
            let association = association_identity(link);
            let existing: Option<String> = connection
                .query_row(
                    "SELECT id FROM workspace_links
                     WHERE project_key = ?1 AND association_key = ?2 AND id <> ?3 LIMIT 1",
                    params![project_key, association, link.id],
                    |row| row.get(0),
                )
                .optional()?;
            if let Some(existing_id) = existing {
                return Err(WorkspaceError::Validation(format!(
                    "duplicate association `{existing_id}`"
                )));
            }
            let before_link = load_link_by_id(connection, project_key, &link.id)?
                .ok_or_else(|| WorkspaceError::NotFound(format!("link `{}`", link.id)))?;
            if let Some(block) = detached_code_block {
                if row_exists(connection, "workspace_links", project_key, &block.id)? {
                    return Err(WorkspaceError::Validation(format!(
                        "conflicting code block and link id `{}`",
                        block.id
                    )));
                }
                if load_code_block_by_id(connection, project_key, &block.id)?.is_some() {
                    return Err(WorkspaceError::Validation(format!(
                        "code block `{}` already exists",
                        block.id
                    )));
                }
            }
            let mut rows = Vec::with_capacity(1 + usize::from(detached_code_block.is_some()));
            upsert_link_row(connection, project_key, link)?;
            rows.push(ChangeRow {
                kind: EntityKind::Link,
                id: link.id.clone(),
                before: Some(encode_record(&before_link)?),
                after: Some(encode_record(link)?),
            });
            if let Some(block) = detached_code_block {
                upsert_code_block_row(connection, project_key, block)?;
                rows.push(ChangeRow {
                    kind: EntityKind::CodeBlock,
                    id: block.id.clone(),
                    before: None,
                    after: Some(encode_record(block)?),
                });
            }
            let after_custom = match selection {
                Some((paper_port, code_port)) => Database::apply_explicit_binding(
                    connection,
                    project_key,
                    &before_custom,
                    link,
                    paper_port,
                    code_port,
                    &mut rows,
                )?,
                None => ports::reconcile_and_commit_custom_ports(
                    connection,
                    project_key,
                    &before_custom,
                    &mut rows,
                )?,
            };
            let state = finish_change(connection, project_key, "rewire_link", rows)?;
            Ok((state, after_custom))
        })
    }
}
