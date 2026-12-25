use std::path::Path;

use heron_domain::exclusions::is_runtime_dir;
use heron_domain::paths::{decode_relative_path, relative_path};
use rusqlite::{params, types::ValueRef, Row};

use super::{now_ms, require_project, Database, WorkspaceError};

#[cfg(test)]
mod tests;

pub(super) const MAX_PATH_BYTES: usize = 32 * 1024;
const MAX_DRAFT_BYTES: usize = 32 * 1024 * 1024;
const MAX_PROJECT_BYTES: usize = 64 * 1024 * 1024;
const MAX_DRAFTS: usize = 32;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceDraft {
    pub base_hash: String,
    pub encoding: String,
    pub text: String,
}

impl SourceDraft {
    fn validate(&self) -> Result<(), WorkspaceError> {
        if !self.base_hash.strip_prefix("sha256:").is_some_and(|hash| {
            hash.len() == 64
                && hash
                    .bytes()
                    .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
        }) || !matches!(
            self.encoding.as_str(),
            "utf-8" | "utf-8-bom" | "gbk" | "utf-16le" | "utf-16be"
        ) {
            return Err(invalid_draft());
        }
        check_quota(0, 0, self.text.len())
    }
}

pub struct SourceDraftPath {
    document_path: String,
    key: String,
}

impl SourceDraftPath {
    pub fn parse(path: &str) -> Result<Self, WorkspaceError> {
        if path.len() > MAX_PATH_BYTES {
            return Err(invalid_draft());
        }
        let decoded = decode_relative_path(&path.replace('\\', "/")).ok_or_else(invalid_draft)?;
        for part in &decoded {
            let name = part.to_string_lossy().to_ascii_lowercase();
            if is_runtime_dir(part)
                || name.contains('\0')
                || matches!(name.as_str(), ".heron" | ".heron-ref" | ".heron.lock")
                || name.starts_with(".heron-apply-")
                || (cfg!(windows) && (name.contains(':') || name.ends_with(['.', ' '])))
            {
                return Err(invalid_draft());
            }
        }
        let document_path = relative_path(Path::new(""), &decoded);
        let key = if cfg!(windows) {
            document_path.to_lowercase()
        } else {
            document_path.clone()
        };
        if document_path.len() > MAX_PATH_BYTES || key.len() > MAX_PATH_BYTES {
            return Err(invalid_draft());
        }
        Ok(Self { document_path, key })
    }

    pub fn key(&self) -> &str {
        &self.key
    }

    pub(super) fn document_path(&self) -> &str {
        &self.document_path
    }

    fn from_row(row: &Row<'_>) -> Result<Self, WorkspaceError> {
        let document_path = bounded_text(row, 0, MAX_PATH_BYTES)?;
        let path = Self::parse(document_path)?;
        if path.document_path != document_path || path.key != bounded_text(row, 1, MAX_PATH_BYTES)?
        {
            return Err(invalid_draft());
        }
        Ok(path)
    }
}

fn invalid_draft() -> WorkspaceError {
    WorkspaceError::Validation("源码草稿的路径、内容或文件信息无效。".into())
}

fn bounded_text<'row>(
    row: &'row Row<'_>,
    index: usize,
    limit: usize,
) -> Result<&'row str, WorkspaceError> {
    match row.get_ref(index)? {
        ValueRef::Text(bytes) if bytes.len() <= limit => {
            std::str::from_utf8(bytes).map_err(|_| invalid_draft())
        }
        _ => Err(invalid_draft()),
    }
}

fn check_quota(count: usize, used: usize, bytes: usize) -> Result<(), WorkspaceError> {
    if count >= MAX_DRAFTS
        || bytes > MAX_DRAFT_BYTES
        || used.saturating_add(bytes) > MAX_PROJECT_BYTES
    {
        return Err(WorkspaceError::Validation(
            "源码草稿超出上限（单份 32 MiB，每个项目 32 份、共 64 MiB），请先保存文件。".into(),
        ));
    }
    Ok(())
}

impl Database {
    pub fn source_draft_paths(&self, project_key: &str) -> Result<Vec<String>, WorkspaceError> {
        let connection = self.connect().map_err(WorkspaceError::Database)?;
        require_project(&connection, project_key)?;
        let mut statement = connection.prepare(
            "SELECT document_path, path_key FROM workspace_source_drafts
             WHERE project_key = ?1 ORDER BY updated_at DESC, path_key LIMIT ?2",
        )?;
        let limit = i64::try_from(MAX_DRAFTS + 1).map_err(|_| invalid_draft())?;
        let mut rows = statement.query(params![project_key, limit])?;
        let mut paths = Vec::new();
        while let Some(row) = rows.next()? {
            check_quota(paths.len(), 0, 0)?;
            paths.push(SourceDraftPath::from_row(row)?.document_path);
        }
        Ok(paths)
    }

    pub fn source_draft(
        &self,
        project_key: &str,
        path: &SourceDraftPath,
    ) -> Result<Option<SourceDraft>, WorkspaceError> {
        let connection = self.connect().map_err(WorkspaceError::Database)?;
        require_project(&connection, project_key)?;
        let mut statement = connection.prepare(
            "SELECT document_path, path_key, base_hash, encoding,
                    CASE WHEN octet_length(text) <= ?3 THEN text END
             FROM workspace_source_drafts WHERE project_key = ?1 AND path_key = ?2",
        )?;
        let limit = i64::try_from(MAX_DRAFT_BYTES).map_err(|_| invalid_draft())?;
        let mut rows = statement.query(params![project_key, path.key, limit])?;
        let Some(row) = rows.next()? else {
            return Ok(None);
        };
        SourceDraftPath::from_row(row)?;
        let draft = SourceDraft {
            base_hash: bounded_text(row, 2, 71)?.to_owned(),
            encoding: bounded_text(row, 3, 9)?.to_owned(),
            text: bounded_text(row, 4, MAX_DRAFT_BYTES)?.to_owned(),
        };
        draft.validate()?;
        Ok(Some(draft))
    }

    pub fn set_source_draft(
        &self,
        project_key: &str,
        path: &SourceDraftPath,
        draft: Option<&SourceDraft>,
        guard: impl FnOnce() -> Result<(), WorkspaceError>,
    ) -> Result<(), WorkspaceError> {
        if let Some(draft) = draft {
            draft.validate()?;
        }
        self.run_write(|connection| {
            require_project(connection, project_key)?;
            if let Some(draft) = draft {
                let (count, used): (i64, i64) = connection.query_row(
                    "SELECT COUNT(*), COALESCE(SUM(octet_length(text)), 0)
                     FROM workspace_source_drafts WHERE project_key = ?1 AND path_key <> ?2",
                    params![project_key, path.key],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )?;
                check_quota(
                    usize::try_from(count).map_err(|_| invalid_draft())?,
                    usize::try_from(used).map_err(|_| invalid_draft())?,
                    draft.text.len(),
                )?;
                connection.execute(
                    "INSERT INTO workspace_source_drafts
                        (project_key, path_key, document_path, base_hash, encoding, updated_at, text)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                     ON CONFLICT(project_key, path_key) DO UPDATE SET
                        document_path = excluded.document_path, base_hash = excluded.base_hash,
                        encoding = excluded.encoding, updated_at = excluded.updated_at, text = excluded.text",
                    params![project_key, path.key, path.document_path, draft.base_hash, draft.encoding, now_ms(), draft.text],
                )?;
            } else {
                connection.execute(
                    "DELETE FROM workspace_source_drafts WHERE project_key = ?1 AND path_key = ?2",
                    params![project_key, path.key],
                )?;
            }
            guard()
        })
    }
}
