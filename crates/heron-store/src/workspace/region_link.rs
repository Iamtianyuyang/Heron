use super::{
    check_revision, encode_record, finish_change, load_region_by_id, require_project, row_exists,
    upsert_link_row, upsert_region_row, validate_region_parent, ChangeRow, Database, EntityKind,
    Link, ProjectState, Region, Source, WorkspaceError,
};

impl Database {
    pub fn create_region_link(
        &self,
        project_key: &str,
        expected_revision: u64,
        region: &Region,
        link: &Link,
    ) -> Result<ProjectState, WorkspaceError> {
        self.create_region_link_with_children(project_key, expected_revision, region, link, &[])
    }

    pub fn create_region_link_with_children(
        &self,
        project_key: &str,
        expected_revision: u64,
        region: &Region,
        link: &Link,
        children: &[&str],
    ) -> Result<ProjectState, WorkspaceError> {
        self.insert_region_with_children(
            project_key,
            expected_revision,
            region,
            Some(link),
            children,
            || Ok(()),
        )
    }

    pub fn create_pdf_block(
        &self,
        project_key: &str,
        expected_revision: u64,
        region: &Region,
        children: &[&str],
    ) -> Result<ProjectState, WorkspaceError> {
        self.create_checked_pdf_block(project_key, expected_revision, region, children, || Ok(()))
    }

    pub fn create_checked_pdf_block(
        &self,
        project_key: &str,
        expected_revision: u64,
        region: &Region,
        children: &[&str],
        check_paper: impl FnOnce() -> Result<(), WorkspaceError>,
    ) -> Result<ProjectState, WorkspaceError> {
        self.create_checked_paper_region(
            project_key,
            expected_revision,
            region,
            None,
            children,
            check_paper,
        )
    }

    pub fn create_checked_paper_region(
        &self,
        project_key: &str,
        expected_revision: u64,
        region: &Region,
        link: Option<&Link>,
        children: &[&str],
        check_files: impl FnOnce() -> Result<(), WorkspaceError>,
    ) -> Result<ProjectState, WorkspaceError> {
        if region.theory.area.is_none() {
            return Err(WorkspaceError::Validation("缺少论文框范围。".into()));
        }
        self.insert_region_with_children(
            project_key,
            expected_revision,
            region,
            link,
            children,
            check_files,
        )
    }

    fn insert_region_with_children(
        &self,
        project_key: &str,
        expected_revision: u64,
        region: &Region,
        link: Option<&Link>,
        children: &[&str],
        check_files: impl FnOnce() -> Result<(), WorkspaceError>,
    ) -> Result<ProjectState, WorkspaceError> {
        region.validate().map_err(WorkspaceError::Validation)?;
        if let Some(link) = link {
            link.validate().map_err(WorkspaceError::Validation)?;
            if link.region_id.as_deref() != Some(region.id.as_str())
                || link.theory.path != region.theory.path
            {
                return Err(WorkspaceError::Validation(format!(
                    "link `{}` must point to the new region `{}` in the same document",
                    link.id, region.id
                )));
            }
        }
        self.run_write(|connection| {
            let state = require_project(connection, project_key)?;
            check_revision(&state, expected_revision)?;
            check_files()?;
            let mut rows = Vec::new();
            add_region(connection, project_key, region, &mut rows)?;
            let label = if let Some(link) = link {
                add_link(connection, project_key, link, &mut rows)?;
                "create_region_link"
            } else {
                "create_pdf_block"
            };
            for id in children {
                let mut child = load_region_by_id(connection, project_key, id)?
                    .filter(|child| {
                        child.parent_id == region.parent_id
                            && child.source == Source::User
                            && child.theory.path == region.theory.path
                            && region
                                .theory
                                .area
                                .as_ref()
                                .zip(child.theory.area.as_ref())
                                .is_some_and(|(outer, inner)| outer.strictly_contains(inner))
                    })
                    .ok_or_else(|| WorkspaceError::Validation("内框已变化，请重新选择。".into()))?;
                let before = encode_record(&child)?;
                child.parent_id = Some(region.id.clone());
                validate_region_parent(connection, project_key, &child)?;
                upsert_region_row(connection, project_key, &child)?;
                rows.push(ChangeRow {
                    kind: EntityKind::Region,
                    id: child.id.clone(),
                    before: Some(before),
                    after: Some(encode_record(&child)?),
                });
            }
            finish_change(connection, project_key, label, rows)
        })
    }

    /// Save the reviewed step and its symbol pairs under a single revision.
    /// A previously linked step may receive only new child pairs.
    #[allow(clippy::too_many_arguments)]
    pub fn create_reviewed_links(
        &self,
        project_key: &str,
        expected_revision: u64,
        parent: &Region,
        new_parent: bool,
        main: Option<&Link>,
        pairs: &[(Region, Link)],
        check_files: impl FnOnce() -> Result<(), WorkspaceError>,
    ) -> Result<ProjectState, WorkspaceError> {
        let invalid = || WorkspaceError::Validation("关联或变量的位置已变化，请重新核对。".into());
        let area = parent.theory.area.as_ref().ok_or_else(invalid)?;
        if parent.muted || pairs.is_empty() || (new_parent && main.is_none()) {
            return Err(invalid());
        }
        self.run_write(|connection| {
            check_revision(
                &require_project(connection, project_key)?,
                expected_revision,
            )?;
            check_files()?;
            let mut rows = Vec::new();
            if new_parent {
                parent.validate().map_err(WorkspaceError::Validation)?;
                add_region(connection, project_key, parent, &mut rows)?;
            } else {
                let stored =
                    load_region_by_id(connection, project_key, &parent.id)?.ok_or_else(invalid)?;
                if stored.muted || stored.theory != parent.theory {
                    return Err(invalid());
                }
            }
            let append = |region: &Region, link: &Link, rows: &mut Vec<ChangeRow>| {
                link.validate().map_err(WorkspaceError::Validation)?;
                if link.region_id.as_ref() != Some(&region.id)
                    || link.theory.path != region.theory.path
                    || link.theory.quote != region.theory.start
                    || link.muted
                {
                    return Err(invalid());
                }
                add_link(connection, project_key, link, rows)
            };
            if let Some(link) = main {
                append(parent, link, &mut rows)?;
            }
            for (region, link) in pairs {
                region.validate().map_err(WorkspaceError::Validation)?;
                if region.parent_id.as_ref() != Some(&parent.id)
                    || region.theory.path != parent.theory.path
                    || !region
                        .theory
                        .area
                        .as_ref()
                        .is_some_and(|inner| area.strictly_contains(inner))
                {
                    return Err(invalid());
                }
                add_region(connection, project_key, region, &mut rows)?;
                append(region, link, &mut rows)?;
            }
            finish_change(connection, project_key, "create_region_link", rows)
        })
    }
}

fn add_region(
    connection: &rusqlite::Connection,
    project_key: &str,
    region: &Region,
    rows: &mut Vec<ChangeRow>,
) -> Result<(), WorkspaceError> {
    validate_region_parent(connection, project_key, region)?;
    if row_exists(connection, "workspace_regions", project_key, &region.id)?
        || row_exists(connection, "workspace_code_blocks", project_key, &region.id)?
    {
        return Err(WorkspaceError::Validation(format!(
            "region id `{}` already in use",
            region.id
        )));
    }
    upsert_region_row(connection, project_key, region)?;
    rows.push(ChangeRow {
        kind: EntityKind::Region,
        id: region.id.clone(),
        before: None,
        after: Some(encode_record(region)?),
    });
    Ok(())
}

fn add_link(
    connection: &rusqlite::Connection,
    project_key: &str,
    link: &Link,
    rows: &mut Vec<ChangeRow>,
) -> Result<(), WorkspaceError> {
    if row_exists(connection, "workspace_links", project_key, &link.id)?
        || row_exists(connection, "workspace_code_blocks", project_key, &link.id)?
    {
        return Err(WorkspaceError::Validation(format!(
            "link id `{}` already in use",
            link.id
        )));
    }
    upsert_link_row(connection, project_key, link)?;
    rows.push(ChangeRow {
        kind: EntityKind::Link,
        id: link.id.clone(),
        before: None,
        after: Some(encode_record(link)?),
    });
    Ok(())
}
