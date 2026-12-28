use super::*;

const MAX_ANNOTATION_JSON_BYTES: usize = 512 * 1024;

fn read_annotation(row: &rusqlite::Row<'_>) -> Result<PdfAnnotation, WorkspaceError> {
    let id = match row.get_ref(0)? {
        rusqlite::types::ValueRef::Text(bytes) if bytes.len() == 32 => {
            std::str::from_utf8(bytes).map_err(|_| invalid())?
        }
        _ => return Err(invalid()),
    };
    let json = match row.get_ref(1)? {
        rusqlite::types::ValueRef::Text(bytes) if bytes.len() <= MAX_ANNOTATION_JSON_BYTES => {
            std::str::from_utf8(bytes).map_err(|_| invalid())?
        }
        _ => return Err(invalid()),
    };
    let note: PdfAnnotation = serde_json::from_str(json).map_err(|_| invalid())?;
    if note.id != id {
        return Err(invalid());
    }
    note.validate()?;
    Ok(note)
}

fn by_id(
    connection: &Connection,
    key: &str,
    id: &str,
) -> Result<Option<PdfAnnotation>, WorkspaceError> {
    let mut statement = connection.prepare(
        "SELECT id, data_json FROM workspace_pdf_annotations
         WHERE project_key = ?1 AND id = ?2",
    )?;
    let mut rows = statement.query(params![key, id])?;
    rows.next()?.map(read_annotation).transpose()
}

pub(in crate::workspace) fn check_replay(
    connection: &Connection,
    key: &str,
    id: &str,
    expected: Option<&str>,
) -> Result<(), WorkspaceError> {
    let expected: Option<PdfAnnotation> = expected
        .map(serde_json::from_str)
        .transpose()
        .map_err(|_| invalid())?;
    if !lower_hex(id, 32) || by_id(connection, key, id)? != expected {
        return Err(WorkspaceError::Validation(
            "PDF 标注与历史记录不一致。".into(),
        ));
    }
    Ok(())
}

pub(in crate::workspace) fn upsert_row(
    connection: &Connection,
    key: &str,
    note: &PdfAnnotation,
) -> Result<(), WorkspaceError> {
    note.validate()?;
    let json = encode_record(note)?;
    if json.len() > MAX_ANNOTATION_JSON_BYTES {
        return Err(invalid());
    }
    connection.execute(
        "INSERT INTO workspace_pdf_annotations (project_key, id, data_json)
         VALUES (?1, ?2, ?3)
         ON CONFLICT(project_key, id) DO UPDATE SET data_json = excluded.data_json",
        params![key, note.id, json],
    )?;
    Ok(())
}

impl Database {
    pub fn load_annotations(
        &self,
        key: &str,
        revision: u64,
    ) -> Result<Vec<PdfAnnotation>, WorkspaceError> {
        let connection = self.connect().map_err(WorkspaceError::Database)?;
        let snapshot = connection.unchecked_transaction()?;
        check_revision(&require_project(&snapshot, key)?, revision)?;
        Self::read_annotations(&snapshot, key)
    }

    pub(in crate::workspace) fn read_annotations(
        snapshot: &Connection,
        key: &str,
    ) -> Result<Vec<PdfAnnotation>, WorkspaceError> {
        let mut statement = snapshot.prepare(
            "SELECT id, data_json FROM workspace_pdf_annotations
             WHERE project_key = ?1 ORDER BY id",
        )?;
        let mut rows = statement.query(params![key])?;
        let mut notes = Vec::new();
        while let Some(row) = rows.next()? {
            notes.push(read_annotation(row)?);
        }
        Ok(notes)
    }

    pub fn write_annotation(
        &self,
        key: &str,
        revision: u64,
        before: Option<&PdfAnnotation>,
        change: AnnotationChange,
        check_live: impl FnOnce() -> Result<(), WorkspaceError>,
    ) -> Result<(ProjectState, String, Option<PdfAnnotation>), WorkspaceError> {
        change.validate()?;
        if before.map(|note| note.id.as_str()) != change.id() {
            return Err(invalid());
        }
        self.run_write(|connection| {
            check_revision(&require_project(connection, key)?, revision)?;
            let id = match change.id() {
                Some(id) => id.to_owned(),
                None => connection
                    .query_row("SELECT lower(hex(randomblob(16)))", [], |row| row.get(0))?,
            };
            let stored = by_id(connection, key, &id)?;
            if stored.as_ref() != before {
                return Err(WorkspaceError::Validation(
                    "PDF 标注已变化，请重新载入。".into(),
                ));
            }
            let (label, after) = match (change, stored) {
                (AnnotationChange::Create { draft }, None) => {
                    let note = PdfAnnotation {
                        id: id.clone(),
                        path: draft.path,
                        digest: draft.digest,
                        page: draft.page,
                        page_count: draft.page_count,
                        color: draft.color,
                        shape: draft.shape,
                        thickness_ppm: draft.thickness_ppm,
                        excerpt: draft.excerpt,
                    };
                    note.validate()?;
                    ("create_pdf_annotation", Some(note))
                }
                (AnnotationChange::Recolor { color, .. }, Some(note)) => (
                    "recolor_pdf_annotation",
                    Some(PdfAnnotation { color, ..note }),
                ),
                (AnnotationChange::Delete { .. }, Some(_)) => ("delete_pdf_annotation", None),
                _ => return Err(invalid()),
            };
            if before == after.as_ref() {
                return Err(WorkspaceError::Validation("PDF 标注没有变化。".into()));
            }
            if let Some(note) = &after {
                upsert_row(connection, key, note)?;
            } else {
                delete_entity(connection, key, EntityKind::PdfAnnotation, &id)?;
            }
            let row = ChangeRow {
                kind: EntityKind::PdfAnnotation,
                id: id.clone(),
                before: before.map(encode_record).transpose()?,
                after: after.as_ref().map(encode_record).transpose()?,
            };
            let state = finish_change(connection, key, label, vec![row])?;
            check_live()?;
            Ok((state, id, after))
        })
    }
}
