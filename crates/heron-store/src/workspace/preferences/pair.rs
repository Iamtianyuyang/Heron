use super::{params, require_project, Database, WorkspaceError};
use crate::workspace::SourceDraftPath;
use rusqlite::Connection;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadingPairPreference {
    pub document_path: String,
    pub pdf_digest: String,
    pub source: Option<(String, String)>,
}

fn invalid() -> WorkspaceError {
    WorkspaceError::Validation("上次阅读的文档或对照源码标识无效。".into())
}

fn digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

fn canonical(path: &str) -> Result<SourceDraftPath, WorkspaceError> {
    let parsed = SourceDraftPath::parse(path).map_err(|_| invalid())?;
    if parsed.document_path() != path || path.contains(':') {
        return Err(invalid());
    }
    Ok(parsed)
}

impl ReadingPairPreference {
    pub fn validate(&self) -> Result<(), WorkspaceError> {
        let document = canonical(&self.document_path)?;
        if !digest(&self.pdf_digest) || !self.document_path.to_ascii_lowercase().ends_with(".pdf") {
            return Err(invalid());
        }
        if let Some((path, hash)) = &self.source {
            if document.key() == canonical(path)?.key()
                || !hash.strip_prefix("sha256:").is_some_and(digest)
            {
                return Err(invalid());
            }
        }
        Ok(())
    }

    pub(super) fn save(
        &self,
        connection: &Connection,
        project_key: &str,
    ) -> Result<(), WorkspaceError> {
        let (path, hash) = self
            .source
            .as_ref()
            .map(|(path, hash)| (path, hash))
            .unzip();
        connection.execute(
            "INSERT INTO workspace_reading_pairs (project_key, document_path, pdf_digest, source_path, source_hash)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(project_key, document_path) DO UPDATE SET
                 pdf_digest = excluded.pdf_digest, source_path = excluded.source_path,
                 source_hash = excluded.source_hash",
            params![project_key, self.document_path, self.pdf_digest, path, hash],
        )?;
        Ok(())
    }
}

impl Database {
    pub fn reading_pairs(
        &self,
        project_key: &str,
    ) -> Result<Vec<(String, Option<ReadingPairPreference>)>, WorkspaceError> {
        let connection = self.connect().map_err(WorkspaceError::Database)?;
        require_project(&connection, project_key)?;
        let mut statement = connection.prepare(
            "SELECT document_path, pdf_digest, source_path, source_hash
             FROM workspace_reading_pairs WHERE project_key = ?1 ORDER BY document_path",
        )?;
        let mut rows = statement.query([project_key])?;
        let mut choices = Vec::new();
        while let Some(row) = rows.next()? {
            let Ok(document_path) = row.get::<_, String>(0) else {
                continue;
            };
            if canonical(&document_path).is_err() {
                continue;
            }
            let choice = decode(row, document_path.clone());
            choices.push((document_path, choice));
        }
        Ok(choices)
    }
}

fn decode(row: &rusqlite::Row<'_>, document_path: String) -> Option<ReadingPairPreference> {
    let source = match (row.get(2).ok()?, row.get(3).ok()?) {
        (Some(path), Some(hash)) => Some((path, hash)),
        (None, None) => None,
        _ => return None,
    };
    let choice = ReadingPairPreference {
        document_path,
        pdf_digest: row.get(1).ok()?,
        source,
    };
    choice.validate().ok()?;
    Some(choice)
}
