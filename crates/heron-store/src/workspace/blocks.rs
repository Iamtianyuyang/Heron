use super::{
    check_revision, encode_record, finish_change, load_code_block_by_id, load_link_by_id,
    load_region_by_id, params, ports, require_project, role_text, row_exists,
    upsert_code_block_row, upsert_link_row, ChangeRow, CodeBlock, Connection, CustomPortsState,
    Database, EntityKind, Link, PageArea, ProjectState, Review, Role, Source, WorkspaceError,
};

mod disconnect;
pub use disconnect::DisconnectResult;

fn require_new_id(
    connection: &Connection,
    project_key: &str,
    id: &str,
) -> Result<(), WorkspaceError> {
    for table in [
        "workspace_code_blocks",
        "workspace_links",
        "workspace_regions",
    ] {
        if row_exists(connection, table, project_key, id)? {
            return Err(WorkspaceError::Validation("块或关联标识已存在。".into()));
        }
    }
    Ok(())
}

impl Database {
    pub fn create_code_block(
        &self,
        project_key: &str,
        expected_revision: u64,
        block: &CodeBlock,
    ) -> Result<ProjectState, WorkspaceError> {
        block.validate().map_err(WorkspaceError::Validation)?;
        self.run_write(|connection| {
            check_revision(
                &require_project(connection, project_key)?,
                expected_revision,
            )?;
            require_new_id(connection, project_key, &block.id)?;
            let code = &block.code;
            let duplicate: bool = connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM workspace_code_blocks
                 WHERE project_key=?1 AND code_path=?2 AND start_line=?3 AND end_line=?4
                 AND start_column IS ?5 AND end_column IS ?6 AND hash=?7)",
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
            if duplicate {
                return Err(WorkspaceError::Validation("这里已有代码块。".into()));
            }
            upsert_code_block_row(connection, project_key, block)?;
            finish_change(
                connection,
                project_key,
                "create_code_block",
                vec![ChangeRow {
                    kind: EntityKind::CodeBlock,
                    id: block.id.clone(),
                    before: None,
                    after: Some(encode_record(block)?),
                }],
            )
        })
    }

    pub fn connect_blocks(
        &self,
        project_key: &str,
        expected_revision: u64,
        area: &PageArea,
        code_id: &str,
        link: &Link,
    ) -> Result<ProjectState, WorkspaceError> {
        self.connect_checked_blocks(project_key, expected_revision, area, code_id, link, || {
            Ok(())
        })
    }

    pub fn connect_checked_blocks(
        &self,
        project_key: &str,
        expected_revision: u64,
        area: &PageArea,
        code_id: &str,
        link: &Link,
        check_files: impl FnOnce() -> Result<(), WorkspaceError>,
    ) -> Result<ProjectState, WorkspaceError> {
        self.connect_checked_blocks_with_ports(
            project_key,
            expected_revision,
            area,
            Some(code_id),
            link,
            None,
            None,
            check_files,
        )
        .map(|(state, _)| state)
    }

    /// A saved endpoint must still exist verbatim. With a fresh source
    /// range, the caller verifies file identity and the exact excerpt in
    /// its checked write and no pre-existing port can be reused.
    #[allow(clippy::too_many_arguments)]
    pub fn connect_checked_blocks_with_ports(
        &self,
        project_key: &str,
        expected_revision: u64,
        area: &PageArea,
        code_id: Option<&str>,
        link: &Link,
        paper_port: Option<&str>,
        code_port: Option<&str>,
        check_files: impl FnOnce() -> Result<(), WorkspaceError>,
    ) -> Result<(ProjectState, CustomPortsState), WorkspaceError> {
        link.validate().map_err(WorkspaceError::Validation)?;
        let stale = || WorkspaceError::Validation("块已变化，请重新选择。".into());
        let region_id = link.region_id.as_deref().ok_or_else(stale)?;
        self.run_write(|connection| {
            check_revision(
                &require_project(connection, project_key)?,
                expected_revision,
            )?;
            check_files()?;
            require_new_id(connection, project_key, &link.id)?;
            let before_custom = ports::read_custom_ports(connection, project_key)?;
            let region =
                load_region_by_id(connection, project_key, region_id)?.ok_or_else(stale)?;
            if region.muted
                || region.theory.area.as_ref() != Some(area)
                || region.theory.path != link.theory.path
                || region.theory.start != link.theory.quote
                || region.theory.heading != link.theory.heading
                || link.role != Role::Implements
                || link.source != Source::User
                || link.review != Review::Confirmed
                || link.muted
            {
                return Err(stale());
            }
            let code = &link.code;
            if let Some(code_id) = code_id {
                let existing = match load_code_block_by_id(connection, project_key, code_id)? {
                    Some(block) => block.code,
                    None => {
                        load_link_by_id(connection, project_key, code_id)?
                            .filter(|existing| !existing.muted)
                            .ok_or_else(stale)?
                            .code
                    }
                };
                if &existing != code {
                    return Err(stale());
                }
            } else if paper_port.is_some() || code_port.is_some() {
                return Err(stale());
            }
            let duplicate: bool = connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM workspace_links
                 WHERE project_key=?1 AND region_id=?2 AND role=?3 AND code_path=?4
                 AND code_start=?5 AND code_end=?6 AND code_hash=?9
                 AND (?10 OR (code_start_column IS ?7 AND code_end_column IS ?8)))",
                params![
                    project_key,
                    region_id,
                    role_text(link.role),
                    code.path,
                    code.start,
                    code.end,
                    code.start_column,
                    code.end_column,
                    code.hash,
                    code_id.is_none()
                ],
                |row| row.get(0),
            )?;
            if duplicate {
                return Err(WorkspaceError::Validation("这两个块已经连上了。".into()));
            }
            upsert_link_row(connection, project_key, link)?;
            let mut rows = vec![ChangeRow {
                kind: EntityKind::Link,
                id: link.id.clone(),
                before: None,
                after: Some(encode_record(link)?),
            }];
            let after_custom = if paper_port.is_some() || code_port.is_some() {
                Database::apply_explicit_binding(
                    connection,
                    project_key,
                    &before_custom,
                    link,
                    paper_port,
                    code_port,
                    &mut rows,
                )?
            } else {
                ports::reconcile_and_commit_custom_ports(
                    connection,
                    project_key,
                    &before_custom,
                    &mut rows,
                )?
            };
            let state = finish_change(connection, project_key, "connect_blocks", rows)?;
            Ok((state, after_custom))
        })
    }
}
