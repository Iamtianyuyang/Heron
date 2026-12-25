use super::{
    check_revision, encode_record, finish_change, link_from_row, load_region_by_id, params,
    require_project, upsert_link_row, upsert_region_row, ChangeRow, Database, EntityKind, Link,
    PageArea, ProjectState, Region, WorkspaceError,
};
use std::collections::HashMap;

pub(super) const ATTACHED_LINKS: &str =
    "SELECT * FROM workspace_links WHERE project_key = ?1 AND region_id = ?2";

fn stale() -> WorkspaceError {
    WorkspaceError::Validation("原文框或关联已变化，请重新核对。".into())
}

impl Database {
    pub fn edit_pdf_areas(
        &self,
        project_key: &str,
        expected_revision: u64,
        regions: &[Region],
    ) -> Result<(ProjectState, HashMap<String, Link>), WorkspaceError> {
        self.edit_checked_pdf_areas(project_key, expected_revision, regions, || Ok(()))
    }

    pub fn edit_checked_pdf_areas(
        &self,
        project_key: &str,
        expected_revision: u64,
        regions: &[Region],
        check_files: impl FnOnce() -> Result<(), WorkspaceError>,
    ) -> Result<(ProjectState, HashMap<String, Link>), WorkspaceError> {
        let root = regions.first().ok_or_else(stale)?;
        let page = root.theory.area.as_ref().ok_or_else(stale)?;
        self.run_write(|connection| {
            check_revision(
                &require_project(connection, project_key)?,
                expected_revision,
            )?;
            check_files()?;
            let mut rows = Vec::new();
            let mut links = HashMap::new();
            let mut statement = connection.prepare(ATTACHED_LINKS)?;
            for region in regions {
                region.validate().map_err(WorkspaceError::Validation)?;
                let mut existing =
                    load_region_by_id(connection, project_key, &region.id)?.ok_or_else(stale)?;
                let before = encode_record(&existing)?;
                let original = existing.theory.area.as_ref().ok_or_else(stale)?;
                let next = region.theory.area.as_ref().ok_or_else(stale)?;
                if region.theory.path != root.theory.path
                    || page.page != original.page
                    || page.page != next.page
                    || page.digest != original.digest
                    || page.digest != next.digest
                    || original == next
                {
                    return Err(stale());
                }
                let old_quote =
                    std::mem::replace(&mut existing.theory.start, region.theory.start.clone());
                existing.theory.end = region.theory.end.clone();
                existing.theory.area = Some(next.clone());
                if &existing != region {
                    return Err(stale());
                }
                upsert_region_row(connection, project_key, region)?;
                rows.push(ChangeRow {
                    kind: EntityKind::Region,
                    id: region.id.clone(),
                    before: Some(before),
                    after: Some(encode_record(region)?),
                });
                let mut attached = statement
                    .query_map(params![project_key, region.id], link_from_row)?
                    .collect::<Result<Vec<_>, _>>()?;
                attached.sort_unstable_by(|left, right| left.id.cmp(&right.id));
                for mut link in attached {
                    if link.theory.path != region.theory.path || link.theory.quote != old_quote {
                        return Err(WorkspaceError::Validation(
                            "关联有独立选文，无法安全调整此框。".into(),
                        ));
                    }
                    let before = encode_record(&link)?;
                    link.theory.quote = region.theory.start.clone();
                    upsert_link_row(connection, project_key, &link)?;
                    rows.push(ChangeRow {
                        kind: EntityKind::Link,
                        id: link.id.clone(),
                        before: Some(before),
                        after: Some(encode_record(&link)?),
                    });
                    links.insert(link.id.clone(), link);
                }
            }
            let state = finish_change(connection, project_key, "edit_pdf_area", rows)?;
            Ok((state, links))
        })
    }

    pub fn matches_prior_pdf_area(
        &self,
        project_key: &str,
        region_id: &str,
        paper: &str,
        current: &PageArea,
        matches: impl Fn(&PageArea) -> bool,
    ) -> Result<bool, WorkspaceError> {
        let connection = self.connect().map_err(WorkspaceError::Database)?;
        let mut statement = connection.prepare(
            "SELECT c.label, r.before_json, r.after_json FROM workspace_changes c
             JOIN workspace_change_rows r ON r.change_id = c.change_id
             WHERE c.project_key = ?1 AND c.applied = 1 AND r.entity_kind = 'region'
             AND r.entity_id = ?2 ORDER BY c.change_id DESC",
        )?;
        let mut rows = statement.query(params![project_key, region_id])?;
        let mut cursor = current.clone();
        while let Some(row) = rows.next()? {
            let area = |column| -> Result<Option<PageArea>, WorkspaceError> {
                let Some(json) = row.get::<_, Option<String>>(column)? else {
                    return Ok(None);
                };
                let region: Region = serde_json::from_str(&json).map_err(|_| stale())?;
                if region.id != region_id || region.theory.path != paper {
                    return Ok(None);
                }
                Ok(region.theory.area)
            };
            let Some(before) = area(1)? else { break };
            if area(2)?.as_ref() != Some(&cursor)
                || before.page != current.page
                || before.digest != current.digest
            {
                break;
            }
            if before != cursor {
                if row.get::<_, String>(0)? != "edit_pdf_area" {
                    break;
                }
                if matches(&before) {
                    return Ok(true);
                }
                cursor = before;
            }
        }
        Ok(false)
    }
}
