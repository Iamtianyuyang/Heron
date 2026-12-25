use super::super::{body, capture_with, database_error, load, valid_hash};
use super::{marker, read_marker};
use rusqlite::{params, Connection};
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResearchCheckpoint {
    pub id: i64,
    pub snapshot_id: String,
    pub paper: String,
    pub page: u32,
    pub digest: String,
    pub region_id: String,
    pub link_id: String,
    pub path: String,
    pub start: u32,
    pub end: u32,
    pub reason: String,
    pub next: String,
    pub anchor_hash: String,
}

const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS research_checkpoints (
    id INTEGER PRIMARY KEY,
    baseline TEXT NOT NULL,
    snapshot_id TEXT NOT NULL,
    paper TEXT NOT NULL,
    page INTEGER NOT NULL CHECK(page > 0),
    digest TEXT NOT NULL,
    region_id TEXT NOT NULL,
    link_id TEXT NOT NULL,
    path TEXT NOT NULL,
    start_line INTEGER NOT NULL CHECK(start_line > 0),
    end_line INTEGER NOT NULL CHECK(end_line >= start_line),
    reason TEXT NOT NULL,
    next TEXT NOT NULL,
    anchor_hash TEXT NOT NULL
)";

fn present(database: &Connection) -> Result<bool, String> {
    let exists = database.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name='research_checkpoints')",
        [], |row| row.get::<_, bool>(0),
    ).map_err(database_error)?;
    if !exists {
        return Ok(false);
    }
    database
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM research_checkpoints)",
            [],
            |row| row.get(0),
        )
        .map_err(database_error)
}

pub fn has_checkpoint(root: &Path, data: &Path) -> Result<bool, String> {
    match marker(root, data)? {
        Some((database, _, _)) => present(&database),
        None => Ok(false),
    }
}

pub fn protects_link(root: &Path, data: &Path, id: &str) -> Result<bool, String> {
    let Some((database, baseline, _)) = marker(root, data)? else {
        if root.parent() == Some(data.join(super::LOCAL_COPY_DIR).as_path()) {
            return Err("无法核对研究副本的断点。".into());
        }
        return Ok(false);
    };
    if !present(&database)? {
        return Ok(false);
    }
    database
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM research_checkpoints WHERE baseline=?1 AND link_id=?2)",
            params![baseline, id],
            |row| row.get(0),
        )
        .map_err(database_error)
}

pub fn latest(
    root: &Path,
    data: &Path,
    limit: u64,
) -> Result<Option<(ResearchCheckpoint, Vec<u8>)>, String> {
    let Some((database, baseline, _)) = marker(root, data)? else {
        return Ok(None);
    };
    if !present(&database)? {
        return Ok(None);
    }
    let record = database
        .query_row(
            "SELECT id, snapshot_id, paper, page, digest, region_id, link_id, path,
                start_line, end_line, reason, next, anchor_hash
         FROM research_checkpoints WHERE id = (SELECT MAX(id) FROM research_checkpoints)
           AND baseline = ?1 AND length(CAST(reason AS BLOB)) BETWEEN 1 AND 4096
           AND length(CAST(next AS BLOB)) BETWEEN 1 AND 4096",
            [&baseline],
            |row| {
                Ok(ResearchCheckpoint {
                    id: row.get(0)?,
                    snapshot_id: row.get(1)?,
                    paper: row.get(2)?,
                    page: row.get(3)?,
                    digest: row.get(4)?,
                    region_id: row.get(5)?,
                    link_id: row.get(6)?,
                    path: row.get(7)?,
                    start: row.get(8)?,
                    end: row.get(9)?,
                    reason: row.get(10)?,
                    next: row.get(11)?,
                    anchor_hash: row.get(12)?,
                })
            },
        )
        .map_err(database_error)?;
    let tree = load(&database, &record.snapshot_id)?;
    if !valid_hash(&record.digest) || tree.get(&record.paper) != Some(&record.digest) {
        return Err("断点快照的论文校验失败。".into());
    }
    let hash = tree.get(&record.path).ok_or("断点快照缺少源码。")?;
    let bytes = body(&database, hash, limit.min(super::super::FILE_LIMIT))?;
    Ok(Some((record, bytes)))
}

pub fn save(
    root: &Path,
    data: &Path,
    mut record: ResearchCheckpoint,
    code_digest: &str,
    validate: impl FnOnce() -> Result<(), String>,
) -> Result<ResearchCheckpoint, String> {
    let baseline = super::baseline_id(root, data)?.ok_or("请先创建研究副本。")?;
    capture_with(root, data, |database, snapshot, files| {
        if read_marker(database, root)?.0 != baseline
            || files.get(&record.paper) != Some(&record.digest)
            || files.get(&record.path).map(String::as_str) != Some(code_digest)
        {
            return Err("保存期间论文或源码已变化。".into());
        }
        validate()?;
        database.execute_batch(SCHEMA).map_err(database_error)?;
        database
            .execute(
                "INSERT INTO research_checkpoints
             (baseline, snapshot_id, paper, page, digest, region_id, link_id, path,
              start_line, end_line, reason, next, anchor_hash)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
                params![
                    baseline,
                    snapshot,
                    record.paper,
                    record.page,
                    record.digest,
                    record.region_id,
                    record.link_id,
                    record.path,
                    record.start,
                    record.end,
                    record.reason,
                    record.next,
                    record.anchor_hash
                ],
            )
            .map_err(database_error)?;
        record.id = database.last_insert_rowid();
        record.snapshot_id = snapshot.to_owned();
        Ok(())
    })?;
    Ok(record)
}
