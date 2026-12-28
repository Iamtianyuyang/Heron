use super::*;

const MAX_ANCHOR_BYTES: usize = 6 * source_drafts::MAX_PATH_BYTES + 512;

fn field<'row>(
    row: &'row rusqlite::Row<'_>,
    index: usize,
    limit: usize,
) -> Result<&'row str, WorkspaceError> {
    match row.get_ref(index)? {
        rusqlite::types::ValueRef::Text(bytes) if bytes.len() <= limit => {
            std::str::from_utf8(bytes).map_err(|_| invalid())
        }
        _ => Err(invalid()),
    }
}

fn read_note(row: &rusqlite::Row<'_>) -> Result<StickyNote, WorkspaceError> {
    let anchor = field(row, 2, MAX_ANCHOR_BYTES)?;
    let note = StickyNote {
        id: field(row, 0, 32)?.to_owned(),
        body: field(row, 1, MAX_BODY_BYTES)?.to_owned(),
        anchor: serde_json::from_str(anchor).map_err(|_| invalid())?,
    };
    note.validate()?;
    Ok(note)
}

fn by_id(
    connection: &Connection,
    key: &str,
    id: &str,
) -> Result<Option<StickyNote>, WorkspaceError> {
    let mut statement = connection.prepare(
        "SELECT id, body, anchor_json FROM workspace_stickies WHERE project_key = ?1 AND id = ?2",
    )?;
    let mut rows = statement.query(params![key, id])?;
    rows.next()?.map(read_note).transpose()
}

pub(in crate::workspace) fn check_replay(
    connection: &Connection,
    key: &str,
    id: &str,
    expected: Option<&str>,
) -> Result<(), WorkspaceError> {
    let expected: Option<StickyNote> = expected
        .map(serde_json::from_str)
        .transpose()
        .map_err(|_| invalid())?;
    if !lower_hex(id, 32) || by_id(connection, key, id)? != expected {
        return Err(WorkspaceError::Validation("便签与历史记录不一致。".into()));
    }
    Ok(())
}

pub(in crate::workspace) fn upsert_row(
    connection: &Connection,
    key: &str,
    note: &StickyNote,
) -> Result<(), WorkspaceError> {
    note.validate()?;
    let anchor = encode_record(&note.anchor)?;
    if anchor.len() > MAX_ANCHOR_BYTES {
        return Err(invalid());
    }
    connection.execute(
        "INSERT INTO workspace_stickies (project_key, id, body, anchor_json)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(project_key, id) DO UPDATE SET body = excluded.body,
             anchor_json = excluded.anchor_json",
        params![key, note.id, note.body, anchor],
    )?;
    Ok(())
}

impl Database {
    pub fn load_stickies(
        &self,
        key: &str,
        revision: u64,
    ) -> Result<Vec<StickyNote>, WorkspaceError> {
        let connection = self.connect().map_err(WorkspaceError::Database)?;
        let snapshot = connection.unchecked_transaction()?;
        check_revision(&require_project(&snapshot, key)?, revision)?;
        Self::read_stickies(&snapshot, key)
    }

    pub(in crate::workspace) fn read_stickies(
        snapshot: &Connection,
        key: &str,
    ) -> Result<Vec<StickyNote>, WorkspaceError> {
        let mut statement = snapshot.prepare(
            "SELECT id, body, anchor_json FROM workspace_stickies
             WHERE project_key = ?1 ORDER BY id",
        )?;
        let mut rows = statement.query(params![key])?;
        let mut notes = Vec::new();
        while let Some(row) = rows.next()? {
            notes.push(read_note(row)?);
        }
        Ok(notes)
    }

    pub fn write_sticky(
        &self,
        key: &str,
        revision: u64,
        before: Option<&StickyNote>,
        change: StickyChange,
        check_live: impl FnOnce() -> Result<(), WorkspaceError>,
    ) -> Result<(ProjectState, String, Option<StickyNote>), WorkspaceError> {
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
                    "便签已变化，请重新载入。".into(),
                ));
            }
            let (label, after) = match (change, stored) {
                (StickyChange::Create { body, anchor }, None) => {
                    let note = StickyNote {
                        id: id.clone(),
                        body,
                        anchor,
                    };
                    ("create_sticky", Some(note))
                }
                (StickyChange::Edit { body, .. }, Some(note)) => {
                    ("edit_sticky", Some(StickyNote { body, ..note }))
                }
                (StickyChange::Move { anchor, .. }, Some(note)) => {
                    ("move_sticky", Some(StickyNote { anchor, ..note }))
                }
                (StickyChange::Delete { .. }, Some(_)) => ("delete_sticky", None),
                _ => return Err(invalid()),
            };
            if before == after.as_ref() {
                return Err(WorkspaceError::Validation("便签没有变化。".into()));
            }
            if let Some(note) = &after {
                upsert_row(connection, key, note)?;
            } else {
                delete_entity(connection, key, EntityKind::Sticky, &id)?;
            }
            let row = ChangeRow {
                kind: EntityKind::Sticky,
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
