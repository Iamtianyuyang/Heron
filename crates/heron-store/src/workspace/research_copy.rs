use super::*;
use crate::workcopy::snapshot::RecordSummary;

/// Only project content belongs in a frozen copy. File exchange hashes, undo
/// journals, drafts and window preferences belong to the original workspace.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ProjectRecords {
    registry: LinksFile,
    margins: Vec<MarginPosition>,
    stickies: Vec<StickyNote>,
    annotations: Vec<PdfAnnotation>,
}

impl ProjectRecords {
    fn read(connection: &Connection, key: &str) -> Result<Self, WorkspaceError> {
        let loaded = Database::read_registry(connection, key)?;
        if !loaded.state.loaded {
            return Err(WorkspaceError::Validation("项目关联尚未初始化。".into()));
        }
        Ok(Self {
            registry: loaded.file,
            margins: Database::read_margin_positions(connection, key)?,
            stickies: Database::read_stickies(connection, key)?,
            annotations: Database::read_annotations(connection, key)?,
        })
    }

    pub(crate) fn snapshot(root: &Path, data: &Path) -> Result<Self, WorkspaceError> {
        let database =
            Database::open_read_only(data.join("heron.db")).map_err(WorkspaceError::Database)?;
        let connection = database.connect().map_err(WorkspaceError::Database)?;
        let tx = connection.unchecked_transaction()?;
        let (key, _) = project_identity(root)?;
        Self::read(&tx, &key)
    }

    pub(crate) fn summary(&self, digest: String) -> RecordSummary {
        RecordSummary {
            digest,
            links: self.registry.links.len() + self.registry.frame_links.len(),
            regions: self.registry.regions.len(),
            annotations: self.annotations.len(),
            stickies: self.stickies.len(),
        }
    }

    fn insert(&self, connection: &Connection, key: &str, root: &str) -> Result<(), WorkspaceError> {
        self.registry
            .validate()
            .map_err(WorkspaceError::Validation)?;
        // An old registration for a reused directory must never be replaced.
        connection.execute(
            "INSERT INTO workspace_projects
                (project_key, canonical_root, registry_revision, registry_schema, loaded, updated_at)
             VALUES (?1, ?2, 1, ?3, 1, ?4)",
            params![key, root, self.registry.canonical_schema(), now_ms()],
        )?;
        write_all_records(connection, key, &self.registry)?;
        for position in &self.margins {
            validate_margin_position(position)?;
            upsert_margin_position_row(connection, key, position)?;
        }
        for note in &self.stickies {
            stickies::upsert_row(connection, key, note)?;
        }
        for annotation in &self.annotations {
            annotations::upsert_row(connection, key, annotation)?;
        }
        Ok(())
    }

    pub(crate) fn restore(
        &self,
        data: &Path,
        destination: &Path,
        publish: impl FnOnce() -> std::io::Result<()>,
    ) -> Result<(), WorkspaceError> {
        let (key, root) = project_identity(destination)?;
        if Path::new(&root) != destination {
            return Err(WorkspaceError::Validation("副本路径已变化。".into()));
        }
        let database = Database::open(data.join("heron.db")).map_err(WorkspaceError::Database)?;
        database.run_write(|connection| {
            self.insert(connection, &key, &root)?;
            publish()?;
            Ok(())
        })
    }
}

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
            ProjectRecords::read(connection, &source.project_key)?
                .insert(connection, &key, &root)?;
            for (table, fields) in [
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
