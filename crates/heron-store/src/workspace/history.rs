use std::collections::HashMap;

use super::*;

#[derive(Default)]
pub struct HistoryChanges {
    pub regions: HashMap<String, Option<Region>>,
    pub code_blocks: HashMap<String, Option<CodeBlock>>,
    pub links: HashMap<String, Option<Link>>,
    pub evidence: HashMap<String, Option<Evidence>>,
    pub frame_links: HashMap<String, Option<FrameLink>>,
    pub positions: HashMap<(String, String), Option<MarginPosition>>,
    pub stickies: HashMap<String, Option<StickyNote>>,
    pub annotations: HashMap<String, Option<PdfAnnotation>>,
    pub custom_ports: Option<CustomPortsState>,
}

enum Direction {
    Undo,
    Redo,
}

impl Database {
    pub fn undo_with_changes(
        &self,
        project_key: &str,
        expected_revision: u64,
    ) -> Result<(HistoryEntry, HistoryChanges), WorkspaceError> {
        self.replay(project_key, expected_revision, Direction::Undo)
    }

    pub fn redo_with_changes(
        &self,
        project_key: &str,
        expected_revision: u64,
    ) -> Result<(HistoryEntry, HistoryChanges), WorkspaceError> {
        self.replay(project_key, expected_revision, Direction::Redo)
    }

    fn replay(
        &self,
        project_key: &str,
        expected_revision: u64,
        direction: Direction,
    ) -> Result<(HistoryEntry, HistoryChanges), WorkspaceError> {
        let (find_change, read_rows, missing, applied) = match direction {
            Direction::Undo => (
                "SELECT change_id, label FROM workspace_changes
                 WHERE project_key = ?1 AND applied = 1 ORDER BY change_id DESC LIMIT 1",
                "SELECT entity_kind, entity_id, before_json,
                        CASE WHEN entity_kind IN ('sticky', 'pdf_annotation') THEN after_json END
                 FROM workspace_change_rows
                 WHERE change_id = ?1 ORDER BY seq DESC",
                "nothing to undo",
                false,
            ),
            Direction::Redo => (
                "SELECT change_id, label FROM workspace_changes
                 WHERE project_key = ?1 AND applied = 0 ORDER BY change_id ASC LIMIT 1",
                "SELECT entity_kind, entity_id, after_json,
                        CASE WHEN entity_kind IN ('sticky', 'pdf_annotation') THEN before_json END
                 FROM workspace_change_rows
                 WHERE change_id = ?1 ORDER BY seq ASC",
                "nothing to redo",
                true,
            ),
        };
        self.run_write(|connection| {
            check_revision(
                &require_project(connection, project_key)?,
                expected_revision,
            )?;
            let (change_id, label): (i64, String) = connection
                .query_row(find_change, params![project_key], |row| {
                    Ok((row.get(0)?, row.get(1)?))
                })
                .optional()?
                .ok_or_else(|| WorkspaceError::NotFound(missing.into()))?;
            let mut statement = connection.prepare(read_rows)?;
            let rows = statement.query_map(params![change_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, Option<String>>(3)?,
                ))
            })?;
            let mut changes = HistoryChanges::default();
            let mut entities = Vec::new();
            for row in rows {
                let (kind, id, payload, expected) = row?;
                let kind = EntityKind::from_str(&kind)?;
                match kind {
                    EntityKind::Sticky => {
                        stickies::check_replay(connection, project_key, &id, expected.as_deref())?;
                    }
                    EntityKind::PdfAnnotation => {
                        annotations::check_replay(
                            connection,
                            project_key,
                            &id,
                            expected.as_deref(),
                        )?;
                    }
                    _ => {}
                }
                let stored = StoredRow {
                    connection,
                    project_key,
                    kind,
                    id: &id,
                    payload: payload.as_deref(),
                };
                stored.apply(&mut changes)?;
                if let Some(kind) = kind.history_kind() {
                    entities.push(HistoryEntity { kind, id });
                }
            }
            connection.execute(
                "UPDATE workspace_changes SET applied = ?1 WHERE change_id = ?2",
                params![applied, change_id],
            )?;
            let entry = HistoryEntry {
                state: bump_revision(connection, project_key)?,
                label,
                entities,
            };
            Ok((entry, changes))
        })
    }
}

struct StoredRow<'row> {
    connection: &'row Connection,
    project_key: &'row str,
    kind: EntityKind,
    id: &'row str,
    payload: Option<&'row str>,
}

impl StoredRow<'_> {
    fn decode<T: serde::de::DeserializeOwned>(&self) -> Result<Option<T>, WorkspaceError> {
        self.payload
            .map(serde_json::from_str)
            .transpose()
            .map_err(|error| {
                WorkspaceError::Database(format!(
                    "cannot decode journal {}: {error}",
                    self.kind.as_str()
                ))
            })
    }

    fn mismatch(&self) -> WorkspaceError {
        WorkspaceError::Database(format!(
            "journal {} key does not match payload",
            self.kind.as_str()
        ))
    }

    fn record<T: serde::de::DeserializeOwned>(
        &self,
        changes: &mut HashMap<String, Option<T>>,
        id: impl Fn(&T) -> &str,
        upsert: fn(&Connection, &str, &T) -> Result<(), WorkspaceError>,
    ) -> Result<(), WorkspaceError> {
        let value = self.decode()?;
        if let Some(record) = &value {
            if id(record) != self.id {
                return Err(self.mismatch());
            }
            upsert(self.connection, self.project_key, record)?;
        } else {
            delete_entity(self.connection, self.project_key, self.kind, self.id)?;
        }
        changes.insert(self.id.to_owned(), value);
        Ok(())
    }

    fn apply(&self, changes: &mut HistoryChanges) -> Result<(), WorkspaceError> {
        match self.kind {
            EntityKind::Region => {
                self.record(&mut changes.regions, |item| &item.id, upsert_region_row)
            }
            EntityKind::CodeBlock => self.record(
                &mut changes.code_blocks,
                |item| &item.id,
                upsert_code_block_row,
            ),
            EntityKind::Link => self.record(&mut changes.links, |item| &item.id, upsert_link_row),
            EntityKind::Evidence => {
                self.record(&mut changes.evidence, |item| &item.id, upsert_evidence_row)
            }
            EntityKind::FrameLink => self.record(
                &mut changes.frame_links,
                |item| &item.id,
                upsert_frame_link_row,
            ),
            EntityKind::Sticky => {
                self.record(&mut changes.stickies, |item| &item.id, stickies::upsert_row)
            }
            EntityKind::PdfAnnotation => self.record(
                &mut changes.annotations,
                |item| &item.id,
                annotations::upsert_row,
            ),
            EntityKind::MarginPosition => {
                let key = decode_margin_position_entity_id(self.id)?;
                let value = self.decode::<MarginPosition>()?;
                if let Some(position) = &value {
                    if position.document_path != key.0 || position.note_key != key.1 {
                        return Err(self.mismatch());
                    }
                    validate_margin_position(position)?;
                    upsert_margin_position_row(self.connection, self.project_key, position)?;
                } else {
                    delete_margin_position_row(self.connection, self.project_key, &key.0, &key.1)?;
                }
                changes.positions.insert(key, value);
                Ok(())
            }
            EntityKind::CustomPorts => {
                if self.id != ports::CUSTOM_PORTS_ENTITY_ID {
                    return Err(self.mismatch());
                }
                let mut state = self.decode::<CustomPortsState>()?.unwrap_or_default();
                ports::normalize_custom_ports(&mut state);
                ports::write_custom_ports(self.connection, self.project_key, &state)?;
                changes.custom_ports = Some(state);
                Ok(())
            }
        }
    }
}
