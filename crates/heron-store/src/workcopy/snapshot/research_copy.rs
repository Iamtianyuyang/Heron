use super::super::{publish_file, publish_files};
use super::{
    component, database_error, database_path, err, identity, load, open, project_tree, scan,
    sha256_hex, store_plan, valid_hash, Snapshot, LIMIT,
};
use rusqlite::{params, Connection};
use std::fs;
use std::path::Path;

pub mod checkpoint;

pub const LOCAL_COPY_DIR: &str = "research-copies";

pub fn create(
    source: &Path,
    data: &Path,
    destination: &Path,
    expected: &str,
    initialize: impl FnOnce(&dyn Fn() -> std::io::Result<()>) -> Result<(), String>,
) -> Result<(), String> {
    let parent = data.join(LOCAL_COPY_DIR);
    if source.canonicalize().map_err(err)? != source
        || parent.canonicalize().map_err(err)? != parent
        || parent.starts_with(source)
        || destination.parent() != Some(parent.as_path())
        || !destination
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(component)
    {
        return Err("本机副本目录无效。".into());
    }
    let mut plan = scan(source)?;
    let (tree, records, _) = project_tree(source, data, &plan)?;
    if identity(&tree) != expected {
        return Err("预览后项目文件已变化，请重新核对。".into());
    }
    plan.files
        .sort_by_key(|(path, _)| path == Path::new("project.yaml"));
    let (manifest, files) = plan.files.split_last().ok_or("缺少项目清单。")?;
    if parent.canonicalize().map_err(err)? != parent {
        return Err("本机副本目录已变化。".into());
    }
    publish_files(destination, &plan.dirs, files)?;
    let finish = || -> Result<(), String> {
        if destination.canonicalize().map_err(err)? != destination
            || !matches!(database_path(destination, data).symlink_metadata(), Err(error) if error.kind() == std::io::ErrorKind::NotFound)
        {
            return Err("副本路径已变化或已存在本机快照。".into());
        }
        let mut database = open(destination, data, true)?;
        let transaction = database.transaction().map_err(database_error)?;
        store_plan(&transaction, &plan, &tree, expected, &records)?;
        if load(&transaction, expected)? != tree {
            return Err("副本基线校验失败。".into());
        }
        transaction
            .execute_batch(
                "CREATE TABLE research_copy_baseline (
                 singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
                 project TEXT NOT NULL, snapshot TEXT NOT NULL, bytes INTEGER NOT NULL
             )",
            )
            .map_err(database_error)?;
        transaction
            .execute(
                "INSERT INTO research_copy_baseline VALUES (1, ?1, ?2, ?3)",
                params![
                    sha256_hex(destination.as_os_str().as_encoded_bytes()),
                    expected,
                    plan.total as i64
                ],
            )
            .map_err(database_error)?;
        transaction.commit().map_err(database_error)?;
        initialize(&|| publish_file(destination, &manifest.0, &manifest.1))
    };
    finish().map_err(|error| {
        format!(
            "副本未完成，已保留 {} 供核对：{error}",
            destination.display()
        )
    })
}

fn marker(root: &Path, data: &Path) -> Result<Option<(Connection, String, u64)>, String> {
    if root.parent() != Some(data.join(LOCAL_COPY_DIR).as_path()) {
        return Ok(None);
    }
    if root.canonicalize().map_err(err)? != root || data.canonicalize().map_err(err)? != data {
        return Err("副本目录已变化。".into());
    }
    match fs::symlink_metadata(database_path(root, data)) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(err(error)),
        Ok(_) => {}
    }
    let database = open(root, data, false)?;
    let present: bool = database.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type = 'table' AND name = 'research_copy_baseline')",
        [], |row| row.get(0),
    ).map_err(database_error)?;
    if !present {
        return Ok(None);
    }
    let (id, total) = read_marker(&database, root)?;
    Ok(Some((database, id, total)))
}

fn read_marker(database: &Connection, root: &Path) -> Result<(String, u64), String> {
    let (id, total): (String, i64) = database.query_row(
        "SELECT snapshot, bytes FROM research_copy_baseline AS baseline
         WHERE singleton = 1 AND project = ?1 AND bytes BETWEEN 0 AND ?2
           AND EXISTS (SELECT 1 FROM entries WHERE snapshot = baseline.snapshot AND path = 'project.yaml')",
        params![sha256_hex(root.as_os_str().as_encoded_bytes()), LIMIT as i64],
        |row| Ok((row.get(0)?, row.get(1)?)),
    ).map_err(database_error)?;
    if !valid_hash(&id) {
        return Err("副本基线编号无效。".into());
    }
    Ok((id, total as u64))
}

pub fn baseline_id(root: &Path, data: &Path) -> Result<Option<String>, String> {
    Ok(marker(root, data)?.map(|(_, id, _)| id))
}

pub fn baseline(root: &Path, data: &Path) -> Result<Option<Snapshot>, String> {
    let Some((database, id, total)) = marker(root, data)? else {
        return Ok(None);
    };
    let tree = load(&database, &id)?;
    let records = tree
        .get(super::RECORDS)
        .map(|hash| super::read_records(&database, hash).map(|r| r.summary(hash.clone())))
        .transpose()?;
    Ok(Some(Snapshot {
        id,
        files: super::visible_files(tree),
        total,
        records,
    }))
}

#[cfg(test)]
mod tests;
