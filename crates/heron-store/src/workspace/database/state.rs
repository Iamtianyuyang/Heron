//! `Database` 的这一组方法：从 `workspace.rs` 原样切出，只是换了位置。

use super::super::*;
use rusqlite::params;

impl Database {
    pub(crate) fn run_write<T>(
        &self,
        action: impl FnOnce(&Connection) -> Result<T, WorkspaceError>,
    ) -> Result<T, WorkspaceError> {
        let guard = self.writer_connection().map_err(WorkspaceError::Database)?;
        let connection = guard.as_ref().ok_or_else(|| {
            WorkspaceError::Database("database connection is read-only".to_string())
        })?;
        connection
            .execute_batch("BEGIN IMMEDIATE")
            .map_err(|error| WorkspaceError::Database(error.to_string()))?;
        match action(connection) {
            Ok(value) => {
                if let Err(error) = connection.execute_batch("COMMIT") {
                    let _ = connection.execute_batch("ROLLBACK");
                    return Err(WorkspaceError::Database(error.to_string()));
                }
                Ok(value)
            }
            Err(error) => {
                let _ = connection.execute_batch("ROLLBACK");
                Err(error)
            }
        }
    }

    pub fn ensure_project(&self, root: &Path) -> Result<ProjectState, WorkspaceError> {
        let (key, canonical_root) = project_identity(root)?;
        self.run_write(|connection| {
            connection.execute(
                "INSERT OR IGNORE INTO workspace_projects
                    (project_key, canonical_root, registry_revision, registry_schema, loaded, updated_at)
                 VALUES (?1, ?2, 0, ?3, 0, ?4)",
                params![key, canonical_root, LINKS_SCHEMA, now_ms()],
            )?;
            read_project_state(connection, &key)?
                .ok_or_else(|| WorkspaceError::Database("project row was not created".into()))
        })
    }

    pub fn project_state(&self, project_key: &str) -> Result<Option<ProjectState>, WorkspaceError> {
        let connection = self.connect().map_err(WorkspaceError::Database)?;
        read_project_state(&connection, project_key)
    }

    pub fn project_state_by_root(
        &self,
        root: &Path,
    ) -> Result<Option<ProjectState>, WorkspaceError> {
        let (key, _) = project_identity(root)?;
        self.project_state(&key)
    }

    pub fn recent_projects(&self, limit: usize) -> Result<Vec<(String, String)>, WorkspaceError> {
        let connection = self.connect().map_err(WorkspaceError::Database)?;
        let mut statement = connection.prepare(
            "SELECT project_key, canonical_root FROM workspace_projects
             ORDER BY updated_at DESC LIMIT ?1",
        )?;
        let rows = statement
            .query_map(params![limit as i64], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn reading_state(&self, project_key: &str) -> Result<ReadingState, WorkspaceError> {
        let connection = self.connect().map_err(WorkspaceError::Database)?;
        Self::read_positions(&connection, project_key)
    }

    pub(crate) fn read_positions(
        connection: &Connection,
        project_key: &str,
    ) -> Result<ReadingState, WorkspaceError> {
        require_project(connection, project_key)?;
        let mut statement = connection.prepare(
            "SELECT document_path, line_number, pdf_page, updated_at
             FROM workspace_reading_positions
             WHERE project_key = ?1
             ORDER BY updated_at DESC, document_path DESC
             LIMIT ?2",
        )?;
        let positions = statement
            .query_map(params![project_key, MAX_READING_POSITIONS as i64], |row| {
                Ok(ReadingPosition {
                    document_path: row.get(0)?,
                    line: row.get::<_, i64>(1)? as u32,
                    pdf_page: row.get::<_, Option<i64>>(2)?.map(|page| page as u32),
                    updated_at: row.get(3)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        let selection = connection
            .query_row(
                "SELECT document_path, region_id, link_id, updated_at
                 FROM workspace_reading_selection WHERE project_key = ?1",
                params![project_key],
                |row| {
                    Ok(ReadingSelection {
                        document_path: row.get(0)?,
                        region_id: row.get(1)?,
                        link_id: row.get(2)?,
                        updated_at: row.get(3)?,
                    })
                },
            )
            .optional()?;
        Ok(ReadingState {
            positions,
            selection,
        })
    }

    pub fn save_reading_position(
        &self,
        project_key: &str,
        document_path: &str,
        line: u32,
        pdf_page: Option<u32>,
    ) -> Result<ReadingPosition, WorkspaceError> {
        validate_reading_position(document_path, line, pdf_page)?;
        self.run_write(|connection| {
            require_project(connection, project_key)?;
            let updated_at = now_ms();
            connection.execute(
                "INSERT INTO workspace_reading_positions
                    (project_key, document_path, line_number, pdf_page, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(project_key, document_path) DO UPDATE SET
                    line_number = excluded.line_number,
                    pdf_page = excluded.pdf_page,
                    updated_at = excluded.updated_at",
                params![
                    project_key,
                    document_path,
                    line as i64,
                    pdf_page.map(|page| page as i64),
                    updated_at
                ],
            )?;
            connection.execute(
                "DELETE FROM workspace_reading_positions
                 WHERE project_key = ?1 AND document_path IN (
                     SELECT document_path FROM workspace_reading_positions
                     WHERE project_key = ?1
                     ORDER BY updated_at DESC, document_path DESC
                     LIMIT -1 OFFSET ?2
                 )",
                params![project_key, MAX_READING_POSITIONS as i64],
            )?;
            Ok(ReadingPosition {
                document_path: document_path.to_string(),
                line,
                pdf_page,
                updated_at,
            })
        })
    }

    pub fn save_reading_selection(
        &self,
        project_key: &str,
        document_path: Option<&str>,
        region_id: Option<&str>,
        link_id: Option<&str>,
    ) -> Result<ReadingSelection, WorkspaceError> {
        if let Some(path) = document_path {
            validate_reading_position(path, 1, None)?;
        }
        for id in [region_id, link_id].into_iter().flatten() {
            if id.is_empty() || id.len() > 128 {
                return Err(WorkspaceError::Validation(
                    "reading selection id is empty or too long".into(),
                ));
            }
        }
        self.run_write(|connection| {
            require_project(connection, project_key)?;
            let updated_at = now_ms();
            connection.execute(
                "INSERT INTO workspace_reading_selection
                    (project_key, document_path, region_id, link_id, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(project_key) DO UPDATE SET
                    document_path = excluded.document_path,
                    region_id = excluded.region_id,
                    link_id = excluded.link_id,
                    updated_at = excluded.updated_at",
                params![project_key, document_path, region_id, link_id, updated_at],
            )?;
            Ok(ReadingSelection {
                document_path: document_path.map(str::to_string),
                region_id: region_id.map(str::to_string),
                link_id: link_id.map(str::to_string),
                updated_at,
            })
        })
    }

    pub fn load_margin_positions(
        &self,
        project_key: &str,
    ) -> Result<Vec<MarginPosition>, WorkspaceError> {
        let connection = self.connect().map_err(WorkspaceError::Database)?;
        let snapshot = connection.unchecked_transaction()?;
        Self::read_margin_positions(&snapshot, project_key)
    }

    pub(crate) fn read_margin_positions(
        connection: &Connection,
        project_key: &str,
    ) -> Result<Vec<MarginPosition>, WorkspaceError> {
        require_project(connection, project_key)?;
        let mut statement = connection.prepare(
            "SELECT document_path, note_key, page, x, y, width, height, inline, updated_at
             FROM workspace_margin_positions
             WHERE project_key = ?1
             ORDER BY document_path, note_key",
        )?;
        let positions = statement
            .query_map(params![project_key], margin_position_from_row)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(positions)
    }

    /// Store local note geometry, assign its timestamp, and record an undoable change.
    pub fn upsert_margin_position(
        &self,
        project_key: &str,
        expected_revision: u64,
        position: &MarginPosition,
    ) -> Result<ProjectState, WorkspaceError> {
        self.upsert_checked_margin_position(
            project_key,
            expected_revision,
            position.clone(),
            || Ok(()),
        )
        .map(|(state, _)| state)
    }

    pub fn upsert_checked_margin_position(
        &self,
        project_key: &str,
        expected_revision: u64,
        mut stored: MarginPosition,
        check_session: impl FnOnce() -> Result<(), WorkspaceError>,
    ) -> Result<(ProjectState, MarginPosition), WorkspaceError> {
        validate_margin_position(&stored)?;
        self.run_write(|connection| {
            let state = require_project(connection, project_key)?;
            check_revision(&state, expected_revision)?;
            check_session()?;
            stored.updated_at = now_ms();
            let before = load_margin_position_by_key(
                connection,
                project_key,
                &stored.document_path,
                &stored.note_key,
            )?;
            upsert_margin_position_row(connection, project_key, &stored)?;
            let rows = vec![ChangeRow {
                kind: EntityKind::MarginPosition,
                id: encode_margin_position_entity_id(&stored.document_path, &stored.note_key)?,
                before: before.as_ref().map(encode_record).transpose()?,
                after: Some(encode_record(&stored)?),
            }];
            let state = finish_change(connection, project_key, "upsert_margin_position", rows)?;
            Ok((state, stored))
        })
    }

    pub fn remove_margin_position(
        &self,
        project_key: &str,
        expected_revision: u64,
        document_path: &str,
        note_key: &str,
    ) -> Result<ProjectState, WorkspaceError> {
        self.remove_checked_margin_position(
            project_key,
            expected_revision,
            document_path,
            note_key,
            || Ok(()),
        )
    }

    pub fn remove_checked_margin_position(
        &self,
        project_key: &str,
        expected_revision: u64,
        document_path: &str,
        note_key: &str,
        check_session: impl FnOnce() -> Result<(), WorkspaceError>,
    ) -> Result<ProjectState, WorkspaceError> {
        validate_margin_position_identity(document_path, note_key)?;
        self.run_write(|connection| {
            let state = require_project(connection, project_key)?;
            check_revision(&state, expected_revision)?;
            check_session()?;
            let position =
                load_margin_position_by_key(connection, project_key, document_path, note_key)?
                    .ok_or_else(|| {
                        WorkspaceError::NotFound(format!(
                            "margin position `{document_path}` / `{note_key}`"
                        ))
                    })?;
            let entity_id = encode_margin_position_entity_id(document_path, note_key)?;
            delete_entity(
                connection,
                project_key,
                EntityKind::MarginPosition,
                &entity_id,
            )?;
            let rows = vec![ChangeRow {
                kind: EntityKind::MarginPosition,
                id: entity_id,
                before: Some(encode_record(&position)?),
                after: None,
            }];
            finish_change(connection, project_key, "remove_margin_position", rows)
        })
    }
}
