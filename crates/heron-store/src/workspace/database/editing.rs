//! `Database` 的这一组方法：从 `workspace.rs` 原样切出，只是换了位置。

use super::super::*;
use rusqlite::params;

impl Database {
    pub fn remove_link(
        &self,
        project_key: &str,
        expected_revision: u64,
        id: &str,
    ) -> Result<ProjectState, WorkspaceError> {
        self.run_write(|connection| {
            let state = require_project(connection, project_key)?;
            check_revision(&state, expected_revision)?;
            let before_custom = ports::read_custom_ports(connection, project_key)?;
            let link = load_link_by_id(connection, project_key, id)?
                .ok_or_else(|| WorkspaceError::NotFound(format!("link `{id}`")))?;
            let mut rows = Vec::new();
            let evidence = {
                let mut statement = connection.prepare(
                    "SELECT * FROM workspace_evidence
                     WHERE project_key = ?1 AND link_id = ?2 ORDER BY id",
                )?;
                let rows = statement
                    .query_map(params![project_key, id], evidence_from_row)?
                    .collect::<Result<Vec<_>, _>>()?;
                rows
            };
            for mut item in evidence {
                let before = encode_record(&item)?;
                item.link_id = None;
                upsert_evidence_row(connection, project_key, &item)?;
                rows.push(ChangeRow {
                    kind: EntityKind::Evidence,
                    id: item.id.clone(),
                    before: Some(before),
                    after: Some(encode_record(&item)?),
                });
            }
            delete_entity(connection, project_key, EntityKind::Link, id)?;
            rows.push(ChangeRow {
                kind: EntityKind::Link,
                id: id.to_string(),
                before: Some(encode_record(&link)?),
                after: None,
            });
            ports::reconcile_and_commit_custom_ports(
                connection,
                project_key,
                &before_custom,
                &mut rows,
            )?;
            finish_change(connection, project_key, "remove_link", rows)
        })
    }

    pub fn upsert_evidence(
        &self,
        project_key: &str,
        expected_revision: u64,
        evidence: &Evidence,
    ) -> Result<ProjectState, WorkspaceError> {
        evidence.validate().map_err(WorkspaceError::Validation)?;
        self.run_write(|connection| {
            let state = require_project(connection, project_key)?;
            check_revision(&state, expected_revision)?;
            if let Some(link_id) = &evidence.link_id {
                if !row_exists(connection, "workspace_links", project_key, link_id)? {
                    return Err(WorkspaceError::Validation(format!(
                        "evidence `{}` references missing link `{link_id}`",
                        evidence.id
                    )));
                }
            }
            if let Some(region_id) = &evidence.region_id {
                if !row_exists(connection, "workspace_regions", project_key, region_id)? {
                    return Err(WorkspaceError::Validation(format!(
                        "evidence `{}` references missing region `{region_id}`",
                        evidence.id
                    )));
                }
            }
            let before = load_evidence_by_id(connection, project_key, &evidence.id)?;
            upsert_evidence_row(connection, project_key, evidence)?;
            let rows = vec![ChangeRow {
                kind: EntityKind::Evidence,
                id: evidence.id.clone(),
                before: before.as_ref().map(encode_record).transpose()?,
                after: Some(encode_record(evidence)?),
            }];
            finish_change(connection, project_key, "upsert_evidence", rows)
        })
    }

    pub fn remove_evidence(
        &self,
        project_key: &str,
        expected_revision: u64,
        id: &str,
    ) -> Result<ProjectState, WorkspaceError> {
        self.run_write(|connection| {
            let state = require_project(connection, project_key)?;
            check_revision(&state, expected_revision)?;
            let item = load_evidence_by_id(connection, project_key, id)?
                .ok_or_else(|| WorkspaceError::NotFound(format!("evidence `{id}`")))?;
            delete_entity(connection, project_key, EntityKind::Evidence, id)?;
            let rows = vec![ChangeRow {
                kind: EntityKind::Evidence,
                id: id.to_string(),
                before: Some(encode_record(&item)?),
                after: None,
            }];
            finish_change(connection, project_key, "remove_evidence", rows)
        })
    }

    pub fn undo(
        &self,
        project_key: &str,
        expected_revision: u64,
    ) -> Result<ProjectState, WorkspaceError> {
        self.undo_with_history(project_key, expected_revision)
            .map(|entry| entry.state)
    }

    pub fn undo_with_history(
        &self,
        project_key: &str,
        expected_revision: u64,
    ) -> Result<HistoryEntry, WorkspaceError> {
        self.undo_with_changes(project_key, expected_revision)
            .map(|(entry, _)| entry)
    }

    pub fn redo(
        &self,
        project_key: &str,
        expected_revision: u64,
    ) -> Result<ProjectState, WorkspaceError> {
        self.redo_with_history(project_key, expected_revision)
            .map(|entry| entry.state)
    }

    pub fn redo_with_history(
        &self,
        project_key: &str,
        expected_revision: u64,
    ) -> Result<HistoryEntry, WorkspaceError> {
        self.redo_with_changes(project_key, expected_revision)
            .map(|(entry, _)| entry)
    }

    pub fn import_links_yaml(
        &self,
        project_key: &str,
        expected_revision: Option<u64>,
    ) -> Result<YamlImportResult, WorkspaceError> {
        let state = require_project(
            &self.connect().map_err(WorkspaceError::Database)?,
            project_key,
        )?;
        let root = PathBuf::from(&state.canonical_root);
        let read = read_yaml_file(&root)?;
        let file = read.file;
        self.run_write(|connection| {
            let state = require_project(connection, project_key)?;
            if let Some(expected) = expected_revision {
                check_revision(&state, expected)?;
            }
            if expected_revision.is_none() && state.loaded {
                return Err(WorkspaceError::Validation(
                    "项目已有本机关联，请确认后再导入。".into(),
                ));
            }
            // Only the first open of an uninitialized project can start from
            // an absent interchange file. Re-check inside the write transaction.
            if read.hash.is_none() && expected_revision.is_some() {
                return Err(WorkspaceError::Validation(
                    "未找到 theory/links.yaml，数据库中的关联和撤销记录已保留。".into(),
                ));
            }
            if read.hash.is_some() {
                write_all_records(connection, project_key, &file)?;
                clear_changes(connection, project_key)?;
            }
            connection.execute(
                "UPDATE workspace_projects
                 SET loaded = 1, registry_revision = ?2, registry_schema = ?3,
                     last_import_hash = ?4, last_export_hash = ?4,
                     last_imported_at = CASE WHEN ?4 IS NOT NULL THEN ?5 END, updated_at = ?5
                 WHERE project_key = ?1",
                params![
                    project_key,
                    (state.registry_revision + 1) as i64,
                    file.canonical_schema(),
                    read.hash,
                    now_ms()
                ],
            )?;
            let updated = require_project(connection, project_key)?;
            Ok(YamlImportResult {
                state: updated,
                warnings: read.warnings,
                skipped_records: read.skipped,
                imported_hash: read.hash,
            })
        })
    }

    pub fn export_links_yaml(
        &self,
        project_key: &str,
        expected_revision: Option<u64>,
    ) -> Result<YamlExportResult, WorkspaceError> {
        let loaded = self.load_registry(project_key)?;
        if let Some(expected) = expected_revision {
            check_revision(&loaded.state, expected)?;
        }
        let state = loaded.state;
        let root = PathBuf::from(&state.canonical_root);
        let target = inspect_yaml_target(&root)?;
        let expected_disk = state
            .last_export_hash
            .as_deref()
            .or(state.last_import_hash.as_deref());
        match (target.exists, expected_disk) {
            (true, Some(expected)) if target.hash.as_deref() != Some(expected) => {
                return Err(conflict(
                    "file-changed",
                    "theory/links.yaml changed outside Heron; reload before saving",
                    Some(expected.to_string()),
                    target.hash,
                ));
            }
            (true, None) => {
                return Err(conflict(
                    "file-exists",
                    "theory/links.yaml already exists; import it before saving",
                    None,
                    target.hash,
                ));
            }
            (false, Some(expected)) => {
                return Err(conflict(
                    "file-removed",
                    "theory/links.yaml was removed outside Heron",
                    Some(expected.to_string()),
                    None,
                ));
            }
            _ => {}
        }

        let mut preserve_drawing = false;
        if let Some(bytes) = &target.bytes {
            let text = std::str::from_utf8(bytes).map_err(|_| {
                WorkspaceError::Validation("theory/links.yaml 不是有效的 UTF-8 文件。".into())
            })?;
            match parse_links(text) {
                Ok(previous) => {
                    preserve_drawing = previous.schema < DRAWING_SCHEMA
                        && loaded.file.canonical_schema() == DRAWING_SCHEMA;
                }
                Err(error) => {
                    let detail = match parse_links_lenient(text) {
                        Ok((_, warnings, _)) => warnings.into_iter().next().unwrap_or(error),
                        Err(detail) => detail,
                    };
                    return Err(WorkspaceError::Validation(format!(
                        "无法保存。请修复无效记录并重新读取。{detail}"
                    )));
                }
            }
        }

        let text = links_yaml(&loaded.file).map_err(WorkspaceError::Validation)?;
        if text.len() as u64 > MAX_LINKS_BYTES {
            return Err(WorkspaceError::Validation(format!(
                "关联文件超过 1 MiB 上限（当前 {} 字节），未保存；请减少笔记或代码片段后重试。",
                text.len()
            )));
        }
        let backed_up = match &target.bytes {
            Some(bytes) => Some(backup_yaml_bytes(self.path(), project_key, bytes)?),
            None => None,
        };
        let theory = root.join("theory");
        if preserve_drawing {
            if let Some(bytes) = &target.bytes {
                preserve_before_drawing(&theory, bytes)?;
            }
        }
        let recheck = inspect_yaml_target(&root)?;
        if recheck.hash != target.hash {
            return Err(conflict(
                "file-changed",
                "theory/links.yaml changed outside Heron; reload before saving",
                target.hash,
                recheck.hash,
            ));
        }
        fs::create_dir_all(&theory)?;
        let resolved_theory = fs::canonicalize(&theory)?;
        if !resolved_theory.starts_with(&root) {
            return Err(WorkspaceError::Validation(
                "theory/ does not stay inside the project".into(),
            ));
        }
        let path = resolved_theory.join("links.yaml");
        write_atomic(&path, &text)?;
        let written = fs::read(&path)?;
        if written != text.as_bytes() {
            return Err(WorkspaceError::Io(
                "theory/links.yaml did not read back as written".into(),
            ));
        }
        let new_hash = hash_bytes(&written);
        let updated = self.run_write(|connection| {
            let current = require_project(connection, project_key)?;
            if let Some(expected) = expected_revision {
                check_revision(&current, expected)?;
            }
            connection.execute(
                "UPDATE workspace_projects
                 SET last_export_hash = ?2, last_exported_at = ?3, updated_at = ?3
                 WHERE project_key = ?1",
                params![project_key, new_hash, now_ms()],
            )?;
            require_project(connection, project_key)
        })?;
        Ok(YamlExportResult {
            state: updated,
            path,
            hash: new_hash,
            backed_up,
            bytes_written: text.len(),
        })
    }
}
