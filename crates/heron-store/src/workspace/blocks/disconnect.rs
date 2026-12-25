use super::super::{
    delete_entity, encode_margin_position_entity_id, evidence_from_row,
    load_margin_position_by_key, ports, upsert_evidence_row, upsert_margin_position_row,
    upsert_region_row, CustomPortsState, Evidence, MarginPosition, Region,
};
use super::*;

pub struct DisconnectResult {
    pub state: ProjectState,
    pub region: Region,
    pub evidence: Vec<Evidence>,
    pub renamed: Vec<(String, MarginPosition)>,
    pub custom_ports: CustomPortsState,
}

fn protected() -> WorkspaceError {
    WorkspaceError::Validation("关联有批注、位置或证据，请先选择保留在原文。".into())
}

fn move_positions(
    connection: &Connection,
    project_key: &str,
    link: &Link,
    region: &Region,
    transfer: bool,
    rows: &mut Vec<ChangeRow>,
) -> Result<Vec<(String, MarginPosition)>, WorkspaceError> {
    let mut renamed = Vec::new();
    let document = &region.theory.path;
    for (old, new) in [
        (
            format!("pdf-link-note:{}", link.id),
            format!("pdf-region-note:{}", region.id),
        ),
        (format!("link-note:{}", link.id), region.id.clone()),
    ] {
        let Some(mut position) =
            load_margin_position_by_key(connection, project_key, document, &old)?
        else {
            continue;
        };
        if !transfer {
            return Err(protected());
        }
        if link.note.trim().is_empty()
            || (old.starts_with("pdf-link-note:") && (!position.inline || position.page == 0))
            || (position.page != 0
                && Some(position.page) != region.theory.area.as_ref().map(|area| area.page))
            || load_margin_position_by_key(connection, project_key, document, &new)?.is_some()
        {
            return Err(WorkspaceError::Validation(
                "批注位置冲突，已保留原关联。".into(),
            ));
        }
        let id = encode_margin_position_entity_id(document, &old)?;
        delete_entity(connection, project_key, EntityKind::MarginPosition, &id)?;
        rows.push(ChangeRow {
            kind: EntityKind::MarginPosition,
            id,
            before: Some(encode_record(&position)?),
            after: None,
        });
        position.note_key = new;
        upsert_margin_position_row(connection, project_key, &position)?;
        rows.push(ChangeRow {
            kind: EntityKind::MarginPosition,
            id: encode_margin_position_entity_id(document, &position.note_key)?,
            before: None,
            after: Some(encode_record(&position)?),
        });
        renamed.push((old, position));
    }
    Ok(renamed)
}

impl Database {
    pub fn disconnect_blocks(
        &self,
        project_key: &str,
        expected_revision: u64,
        link: &Link,
        detached: Option<&CodeBlock>,
        keep_on_paper: bool,
    ) -> Result<DisconnectResult, WorkspaceError> {
        let stale = || WorkspaceError::Validation("关联已变化，请重新选择。".into());
        let region_id = link.region_id.as_deref().ok_or_else(stale)?;
        self.run_write(|connection| {
            check_revision(&require_project(connection, project_key)?, expected_revision)?;
            let before_custom = ports::read_custom_ports(connection, project_key)?;
            let mut region = load_region_by_id(connection, project_key, region_id)?.ok_or_else(stale)?;
            if load_link_by_id(connection, project_key, &link.id)?.as_ref() != Some(link)
                || link.muted || link.review != Review::Confirmed || link.role != Role::Implements
                || region.muted || region.theory.area.is_none() || region.theory.path != link.theory.path
                || region.theory.start != link.theory.quote
            {
                return Err(stale());
            }
            let mut rows = Vec::new();
            if let Some(block) = detached {
                block.validate().map_err(WorkspaceError::Validation)?;
                if block.code != link.code {
                    return Err(stale());
                }
                require_new_id(connection, project_key, &block.id)?;
                upsert_code_block_row(connection, project_key, block)?;
                rows.push(ChangeRow {
                    kind: EntityKind::CodeBlock,
                    id: block.id.clone(),
                    before: None,
                    after: Some(encode_record(block)?),
                });
            }
            if !link.note.is_empty() {
                if !keep_on_paper {
                    return Err(protected());
                }
                if region.summary != link.note {
                    let before = encode_record(&region)?;
                    if !region.summary.is_empty() {
                        region.summary.push_str("\n\n");
                    }
                    region.summary.push_str(&link.note);
                    region.validate().map_err(WorkspaceError::Validation)?;
                    upsert_region_row(connection, project_key, &region)?;
                    rows.push(ChangeRow {
                        kind: EntityKind::Region,
                        id: region.id.clone(),
                        before: Some(before),
                        after: Some(encode_record(&region)?),
                    });
                }
            }
            let mut evidence = connection.prepare(
                "SELECT * FROM workspace_evidence WHERE project_key=?1 AND link_id=?2 ORDER BY id"
            )?.query_map(params![project_key, link.id], evidence_from_row)?.collect::<Result<Vec<_>, _>>()?;
            for item in &mut evidence {
                if !keep_on_paper {
                    return Err(protected());
                }
                if item.region_id.as_ref().is_some_and(|id| id != region_id) {
                    return Err(WorkspaceError::Validation("证据属于另一原文块，已保留原关联。".into()));
                }
                let before = encode_record(item)?;
                item.link_id = None;
                item.region_id = Some(region.id.clone());
                item.validate().map_err(WorkspaceError::Validation)?;
                upsert_evidence_row(connection, project_key, item)?;
                rows.push(ChangeRow {
                    kind: EntityKind::Evidence,
                    id: item.id.clone(),
                    before: Some(before),
                    after: Some(encode_record(item)?),
                });
            }
            let renamed = move_positions(connection, project_key, link, &region, keep_on_paper, &mut rows)?;
            delete_entity(connection, project_key, EntityKind::Link, &link.id)?;
            rows.push(ChangeRow {
                kind: EntityKind::Link,
                id: link.id.clone(),
                before: Some(encode_record(link)?),
                after: None,
            });
            let custom_ports = ports::reconcile_and_commit_custom_ports(
                connection,
                project_key,
                &before_custom,
                &mut rows,
            )?;
            let state = finish_change(connection, project_key, "disconnect_blocks", rows)?;
            Ok(DisconnectResult {
                state,
                region,
                evidence,
                renamed,
                custom_ports,
            })
        })
    }
}
