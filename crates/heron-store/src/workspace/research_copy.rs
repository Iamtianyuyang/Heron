use super::{
    check_revision, now_ms, project_identity, require_project, write_all_records, Database,
    ProjectState, ReadingState, WorkspaceError,
};
use rusqlite::params;
use std::path::Path;

impl Database {
    pub fn seed_research_copy(
        &self,
        source: &ProjectState,
        reading: &ReadingState,
        destination: &Path,
        publish_manifest: impl FnOnce() -> std::io::Result<()>,
    ) -> Result<(), WorkspaceError> {
        let (key, root) = project_identity(destination)?;
        if Path::new(&root) != destination || destination.starts_with(&source.canonical_root) {
            return Err(WorkspaceError::Validation("副本路径无效。".into()));
        }
        let registry = self.load_registry(&source.project_key)?;
        check_revision(&registry.state, source.registry_revision)?;
        registry
            .file
            .validate()
            .map_err(WorkspaceError::Validation)?;
        self.run_write(|connection| {
            let state = require_project(connection, &source.project_key)?;
            check_revision(&state, source.registry_revision)?;
            if !state.loaded
                || state.canonical_root != source.canonical_root
                || Self::read_positions(connection, &source.project_key)? != *reading
            {
                return Err(WorkspaceError::Validation(
                    "阅读现场已变化，请重新预览。".into(),
                ));
            }
            connection.execute(
                "INSERT INTO workspace_projects
                    (project_key, canonical_root, registry_revision, registry_schema, loaded,
                     last_import_hash, last_export_hash, updated_at)
                 VALUES (?1, ?2, 1, ?3, 1, ?4, ?5, ?6)",
                params![
                    key,
                    root,
                    registry.file.canonical_schema(),
                    state.last_import_hash,
                    state.last_export_hash,
                    now_ms()
                ],
            )?;
            write_all_records(connection, &key, &registry.file)?;
            for (table, fields) in [
                (
                    "workspace_margin_positions",
                    "document_path, note_key, page, x, y, width, height, inline, updated_at",
                ),
                (
                    "workspace_reading_positions",
                    "document_path, line_number, pdf_page, updated_at",
                ),
                (
                    "workspace_reading_selection",
                    "document_path, region_id, link_id, updated_at",
                ),
            ] {
                connection.execute(
                    &format!(
                        "INSERT INTO {table} (project_key, {fields})
                              SELECT ?1, {fields} FROM {table} WHERE project_key = ?2"
                    ),
                    params![key, source.project_key],
                )?;
            }
            publish_manifest()?;
            Ok(())
        })
    }
}
