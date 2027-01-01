//! `workspace.rs` 的这一组辅助函数：从原文件原样切出，只是挪到了子模块。

use super::*;
use rusqlite::params;
pub(crate) fn migrate_workspace(connection: &Connection, db_path: &Path) -> Result<(), String> {
    let version: i32 = connection
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .map_err(|error| error.to_string())?;
    if version >= WORKSPACE_SCHEMA_VERSION {
        return Ok(());
    }
    let existing_rows: i64 = connection
        .query_row(
            "SELECT (SELECT count(*) FROM runs) + (SELECT count(*) FROM artifacts)",
            [],
            |row| row.get(0),
        )
        .map_err(|error| error.to_string())?;
    let workspace_exists: i64 = connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master
                           WHERE type = 'table' AND name = 'workspace_projects')",
            [],
            |row| row.get(0),
        )
        .map_err(|error| error.to_string())?;
    let workspace_rows = if workspace_exists != 0 {
        connection
            .query_row("SELECT count(*) FROM workspace_projects", [], |row| {
                row.get::<_, i64>(0)
            })
            .map_err(|error| error.to_string())?
    } else {
        0
    };
    if existing_rows + workspace_rows > 0 {
        backup_database(connection, db_path, version)?;
    }
    connection
        .execute_batch("BEGIN IMMEDIATE")
        .map_err(|error| error.to_string())?;
    if let Err(error) = connection.execute_batch(WORKSPACE_SCHEMA) {
        let _ = connection.execute_batch("ROLLBACK");
        return Err(error.to_string());
    }
    if let Err(error) = ensure_workspace_columns(connection) {
        let _ = connection.execute_batch("ROLLBACK");
        return Err(error.to_string());
    }
    if let Err(error) = drop_retired_agent_tables(connection) {
        let _ = connection.execute_batch("ROLLBACK");
        return Err(error.to_string());
    }
    if let Err(error) = connection.pragma_update(None, "user_version", WORKSPACE_SCHEMA_VERSION) {
        let _ = connection.execute_batch("ROLLBACK");
        return Err(error.to_string());
    }
    if let Err(error) = connection.execute_batch("COMMIT") {
        let _ = connection.execute_batch("ROLLBACK");
        return Err(error.to_string());
    }
    Ok(())
}

/// The embedded agent runtime is retired: its four tables and every row in them
/// are dropped instead of migrated, and the data is not exported anywhere.
/// Children go first because they reference `agent_runs`.
pub(crate) fn drop_retired_agent_tables(connection: &Connection) -> rusqlite::Result<()> {
    connection.execute_batch(
        "DROP TABLE IF EXISTS agent_messages;
         DROP TABLE IF EXISTS agent_permission_requests;
         DROP TABLE IF EXISTS agent_file_changes;
         DROP TABLE IF EXISTS agent_runs;",
    )
}

pub(crate) fn ensure_workspace_columns(connection: &Connection) -> rusqlite::Result<()> {
    for (table, column, migration) in [
        (
            "workspace_margin_positions",
            "height",
            "ALTER TABLE workspace_margin_positions
             ADD COLUMN height INTEGER CHECK (height IS NULL OR height BETWEEN 1 AND 1000000);",
        ),
        (
            "workspace_reading_preferences",
            "split_ratio",
            "ALTER TABLE workspace_reading_preferences
             ADD COLUMN split_ratio REAL NOT NULL DEFAULT 0.5 CHECK (split_ratio BETWEEN 0.1 AND 0.9);",
        ),
        (
            "workspace_reading_preferences",
            "collapsed_pane",
            "ALTER TABLE workspace_reading_preferences
             ADD COLUMN collapsed_pane TEXT CHECK (collapsed_pane IN ('paper', 'source'));",
        ),
        (
            "workspace_reading_preferences",
            "sidebar_width",
            "ALTER TABLE workspace_reading_preferences
             ADD COLUMN sidebar_width INTEGER CHECK (sidebar_width IS NULL OR
                 (typeof(sidebar_width) = 'integer' AND sidebar_width BETWEEN 204 AND 540));",
        ),
        (
            "workspace_reading_preferences",
            "regions_height",
            "ALTER TABLE workspace_reading_preferences
             ADD COLUMN regions_height INTEGER CHECK (regions_height IS NULL OR
                 (typeof(regions_height) = 'integer' AND regions_height BETWEEN 96 AND 620));",
        ),
        (
            "workspace_projects",
            "frame_ports",
            "ALTER TABLE workspace_projects
             ADD COLUMN frame_ports TEXT NOT NULL DEFAULT '[]';",
        ),
        (
            "workspace_projects",
            "port_bindings",
            "ALTER TABLE workspace_projects
             ADD COLUMN port_bindings TEXT NOT NULL DEFAULT '[]';",
        ),
    ] {
        let exists: bool = connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info(?1) WHERE name = ?2)",
            [table, column],
            |row| row.get(0),
        )?;
        if !exists {
            connection.execute_batch(migration)?;
        }
    }
    Ok(())
}

pub(crate) fn backup_database(
    connection: &Connection,
    db_path: &Path,
    version: i32,
) -> Result<(), String> {
    let parent = db_path.parent().unwrap_or_else(|| Path::new("."));
    let file_name = db_path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("heron.db");
    let stamp = now_ms();
    let mut attempt = 0u32;
    let target = loop {
        let candidate = if attempt == 0 {
            parent.join(format!("{file_name}.pre-v{version}-{stamp}.bak"))
        } else {
            parent.join(format!("{file_name}.pre-v{version}-{stamp}-{attempt}.bak"))
        };
        if !candidate.exists() {
            break candidate;
        }
        attempt += 1;
    };
    connection
        .execute(
            "VACUUM INTO ?1",
            params![target.to_string_lossy().to_string()],
        )
        .map_err(|error| format!("cannot back up database before migration: {error}"))?;
    Ok(())
}
