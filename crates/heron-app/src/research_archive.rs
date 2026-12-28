//! Portable research archive validation and guarded export.
//!
//! Archives are project copies plus inert `.heron-archive/records.json`
//! metadata. Opening one never installs history or grants permissions.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use heron_store::workcopy::snapshot::transfer;
use serde_json::Value;

use crate::error::AppError;
use crate::snapshots::{local_copy_parent, ProjectSnapshot, SnapshotContext};

pub const MAX_RESEARCH_RECORDS_BYTES: usize = transfer::RECORD_LIMIT;
pub const MAX_RESEARCH_ARCHIVE_SETS: usize = 1024;
pub const MAX_RESEARCH_ARCHIVE_RECORDS: usize = 20_000;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ResearchArchiveSummary {
    pub history: usize,
    pub tasks: usize,
    pub goals: usize,
}

impl ResearchArchiveSummary {
    pub fn total(self) -> usize {
        self.history + self.tasks + self.goals
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResearchArchiveReceipt {
    pub records: String,
    pub checksum: String,
    pub changed: bool,
    pub summary: ResearchArchiveSummary,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResearchArchivePlan {
    pub snapshot: ProjectSnapshot,
    pub records: String,
    pub summary: ResearchArchiveSummary,
    pub prior_checksum: Option<String>,
    pub inherited_changes: bool,
}

fn invalid_archive() -> AppError {
    AppError::Validation("无法识别这份研究记录，请检查格式和版本。".to_string())
}

fn string_field<'a>(
    object: &'a serde_json::Map<String, Value>,
    key: &str,
) -> Result<&'a str, AppError> {
    object
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(invalid_archive)
}

fn optional_string_field(
    object: &serde_json::Map<String, Value>,
    key: &str,
) -> Result<(), AppError> {
    match object.get(key) {
        None | Some(Value::Null) | Some(Value::String(_)) => Ok(()),
        Some(_) => Err(invalid_archive()),
    }
}

fn require_string_array(
    object: &serde_json::Map<String, Value>,
    key: &str,
) -> Result<(), AppError> {
    let values = object
        .get(key)
        .and_then(Value::as_array)
        .ok_or_else(invalid_archive)?;
    if values.iter().all(Value::is_string) {
        Ok(())
    } else {
        Err(invalid_archive())
    }
}

fn valid_snapshot_stamp(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn validate_history_row(row: &Value) -> Result<(), AppError> {
    let row = row.as_object().ok_or_else(invalid_archive)?;
    for key in ["id", "date", "path", "before", "after", "kind", "paper"] {
        string_field(row, key)?;
    }
    if string_field(row, "id")?.is_empty()
        || row.get("status").and_then(Value::as_str) != Some("saved")
    {
        return Err(invalid_archive());
    }
    for key in ["reason", "next", "conclusion"] {
        optional_string_field(row, key)?;
    }
    if let Some(group) = row.get("group") {
        if !group.is_null() {
            let group = group.as_object().ok_or_else(invalid_archive)?;
            if group.get("agent").is_some_and(|agent| !agent.is_null()) {
                return Err(invalid_archive());
            }
        }
    }
    Ok(())
}

fn validate_task_row(row: &Value) -> Result<(), AppError> {
    let row = row.as_object().ok_or_else(invalid_archive)?;
    for key in [
        "id",
        "title",
        "paper",
        "purpose",
        "theory",
        "notes",
        "conclusion",
        "next",
        "updated",
    ] {
        string_field(row, key)?;
    }
    require_string_array(row, "rows")
}

fn validate_goal_row(row: &Value) -> Result<(), AppError> {
    let row = row.as_object().ok_or_else(invalid_archive)?;
    for key in ["id", "title", "paper", "criteria", "next", "conclusion"] {
        string_field(row, key)?;
    }
    let steps = row
        .get("steps")
        .and_then(Value::as_array)
        .ok_or_else(invalid_archive)?;
    for step in steps {
        let step = step.as_object().ok_or_else(invalid_archive)?;
        for key in ["title", "detail", "evidence"] {
            string_field(step, key)?;
        }
    }
    Ok(())
}

fn parsed_archive_sets(records: &str) -> Result<Vec<Value>, AppError> {
    let value: Value = serde_json::from_str(records).map_err(|_| invalid_archive())?;
    let object = value.as_object().ok_or_else(invalid_archive)?;
    let version_matches = object
        .get("version")
        .and_then(Value::as_f64)
        .is_some_and(|version| version == 1.0);
    if !version_matches {
        return Err(invalid_archive());
    }
    object
        .get("sets")
        .and_then(Value::as_array)
        .cloned()
        .ok_or_else(invalid_archive)
}

/// Validates the portable record envelope without granting it any authority.
/// Pending history, malformed records and exported Agent grants are rejected.
pub fn validate_research_archive(records: &str) -> Result<ResearchArchiveSummary, AppError> {
    if records.len() > MAX_RESEARCH_RECORDS_BYTES {
        return Err(AppError::Validation(
            "研究记录超过 16 MiB，无法打包。".to_string(),
        ));
    }
    let sets = parsed_archive_sets(records)?;
    if sets.len() > MAX_RESEARCH_ARCHIVE_SETS {
        return Err(invalid_archive());
    }
    let mut summary = ResearchArchiveSummary::default();
    for set in &sets {
        let set = set.as_object().ok_or_else(invalid_archive)?;
        if !valid_snapshot_stamp(string_field(set, "snapshot")?) {
            return Err(invalid_archive());
        }
        let history = set
            .get("history")
            .and_then(Value::as_array)
            .ok_or_else(invalid_archive)?;
        let tasks = set
            .get("tasks")
            .and_then(Value::as_array)
            .ok_or_else(invalid_archive)?;
        let goals = set
            .get("goals")
            .and_then(Value::as_array)
            .ok_or_else(invalid_archive)?;
        let total = history
            .len()
            .checked_add(tasks.len())
            .and_then(|count| count.checked_add(goals.len()))
            .ok_or_else(invalid_archive)?;
        if summary
            .total()
            .checked_add(total)
            .is_none_or(|count| count > MAX_RESEARCH_ARCHIVE_RECORDS)
        {
            return Err(invalid_archive());
        }
        for row in history {
            validate_history_row(row)?;
        }
        for row in tasks {
            validate_task_row(row)?;
        }
        for row in goals {
            validate_goal_row(row)?;
        }
        summary.history += history.len();
        summary.tasks += tasks.len();
        summary.goals += goals.len();
    }
    Ok(summary)
}

impl SnapshotContext {
    fn current_root_for_archive(&self) -> Result<PathBuf, AppError> {
        let root = fs::canonicalize(self.root())
            .map_err(|error| AppError::Io(format!("无法解析项目目录：{error}")))?;
        if root != self.root() || !root.is_dir() {
            return Err(AppError::Validation(
                "项目目录已发生变化，请重新打开项目。".to_string(),
            ));
        }
        Ok(root)
    }

    fn archive_parent(&self, parent: Option<&Path>) -> Result<PathBuf, AppError> {
        match parent {
            Some(parent) => fs::canonicalize(parent)
                .map_err(|error| AppError::Io(format!("无法解析导出父目录：{error}"))),
            None => local_copy_parent(self.data_dir()),
        }
    }

    fn validated_archive(&self, root: &Path) -> Result<Option<ResearchArchiveReceipt>, AppError> {
        let Some(receipt) = transfer::read(root).map_err(AppError::Validation)? else {
            return Ok(None);
        };
        let summary = validate_research_archive(&receipt.records)?;
        Ok(Some(ResearchArchiveReceipt {
            records: receipt.records,
            checksum: receipt.checksum,
            changed: receipt.changed,
            summary,
        }))
    }

    /// Validates an attached archive and reports whether project files changed.
    pub fn inspect_archive(
        &self,
        current_generation: u64,
    ) -> Result<Option<ResearchArchiveReceipt>, AppError> {
        self.accept_generation(current_generation)?;
        let root = self.current_root_for_archive()?;
        self.validated_archive(&root)
    }

    /// Previews a complete portable export without writing any file.
    /// `blocked_drafts` contains project-relative paths with unsaved content.
    pub fn preview_archive(
        &self,
        current_generation: u64,
        records: &str,
        blocked_drafts: &[String],
    ) -> Result<ResearchArchivePlan, AppError> {
        self.accept_generation(current_generation)?;
        let root = self.current_root_for_archive()?;
        let summary = validate_research_archive(records)?;
        let snapshot = crate::snapshots::project_snapshot(
            heron_store::workcopy::snapshot::inventory(&root).map_err(AppError::Validation)?,
            heron_store::project_git_state(&root),
        );
        let blocked = blocked_drafts
            .iter()
            .map(|path| path.to_lowercase())
            .collect::<BTreeSet<_>>();
        if let Some(path) = snapshot
            .files
            .keys()
            .find(|path| blocked.contains(&path.to_lowercase()))
        {
            return Err(AppError::Validation(format!("{path} 还有未保存的草稿。")));
        }
        let prior = self.validated_archive(&root)?;
        let (prior_checksum, inherited_changes) = match prior {
            Some(receipt) => (Some(receipt.checksum), receipt.changed),
            None => (None, false),
        };
        Ok(ResearchArchivePlan {
            snapshot,
            records: records.to_string(),
            summary,
            prior_checksum,
            inherited_changes,
        })
    }

    /// Exports the previewed project and validated records atomically.
    /// Existing archive sets must stay at the front of the exported records.
    pub fn export_archive(
        &self,
        current_generation: u64,
        snapshot_id: &str,
        name: &str,
        parent: Option<&Path>,
        previous_checksum: Option<&str>,
        records: &str,
    ) -> Result<PathBuf, AppError> {
        self.accept_generation(current_generation)?;
        let root = self.current_root_for_archive()?;
        validate_research_archive(records)?;
        let prior = self.validated_archive(&root)?;
        let prior_checksum = prior.as_ref().map(|receipt| receipt.checksum.as_str());
        if prior_checksum != previous_checksum {
            return Err(AppError::Validation(
                "旧研究记录有变化，请重新预览。".to_string(),
            ));
        }
        if let Some(prior) = prior {
            let prior_sets = parsed_archive_sets(&prior.records)?;
            let next_sets = parsed_archive_sets(records)?;
            if next_sets.len() < prior_sets.len()
                || !prior_sets
                    .iter()
                    .zip(next_sets.iter())
                    .all(|(old, new)| old == new)
            {
                return Err(AppError::Validation(
                    "研究记录有变化，请重新预览。".to_string(),
                ));
            }
        }
        let parent = self.archive_parent(parent)?;
        transfer::export(
            &root,
            &parent,
            name.trim(),
            snapshot_id,
            previous_checksum,
            records.to_string(),
        )
        .map_err(AppError::Validation)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    use tempfile::tempdir;

    fn archive_set(stamp: &str) -> Value {
        json!({
            "snapshot": stamp,
            "history": [{
                "id": "h1", "date": "2026-12-17", "path": "code/a.py",
                "before": "a", "after": "b", "kind": "save", "status": "saved",
                "paper": "theory/note.md", "reason": "why"
            }],
            "tasks": [{
                "id": "t1", "title": "Task", "paper": "theory/note.md",
                "purpose": "p", "theory": "t", "notes": "n", "conclusion": "c",
                "next": "n", "rows": ["h1"], "updated": "2026-12-17"
            }],
            "goals": [{
                "id": "g1", "title": "Goal", "paper": "theory/note.md",
                "criteria": "c", "next": "n", "conclusion": "c",
                "steps": [{"title": "s", "detail": "d", "evidence": "e"}]
            }]
        })
    }

    fn archive_with_sets(stamps: &[&str]) -> String {
        serde_json::to_string(&json!({
            "version": 1,
            "sets": stamps.iter().map(|stamp| archive_set(stamp)).collect::<Vec<_>>()
        }))
        .unwrap()
    }

    fn archive(stamp: &str) -> String {
        archive_with_sets(&[stamp])
    }

    fn setup() -> (tempfile::TempDir, PathBuf, PathBuf, SnapshotContext) {
        let temp = tempdir().unwrap();
        let root = temp.path().join("project");
        let data = temp.path().join("data");
        fs::create_dir_all(root.join("code")).unwrap();
        fs::create_dir_all(root.join("theory")).unwrap();
        fs::create_dir_all(root.join("papers")).unwrap();
        fs::create_dir_all(&data).unwrap();
        fs::write(
            root.join("project.yaml"),
            "schema_version: \"0.1\"\nname: Archive fixture\n",
        )
        .unwrap();
        fs::write(root.join("code/a.py"), "print('alpha')\n").unwrap();
        fs::write(root.join("theory/note.md"), "# Note\n").unwrap();
        fs::write(root.join("papers/paper.pdf"), b"%PDF-1.4\n").unwrap();
        fs::write(root.join(".env"), "secret").unwrap();
        let context = SnapshotContext::new(&root, &data, 7).unwrap();
        (temp, root, data, context)
    }

    #[test]
    fn archive_validation_accepts_v1_and_rejects_pending_or_granted_records() {
        let stamp = "a".repeat(64);
        let valid = archive(&stamp);
        assert_eq!(
            validate_research_archive(&valid).unwrap(),
            ResearchArchiveSummary {
                history: 1,
                tasks: 1,
                goals: 1,
            }
        );
        assert_eq!(validate_research_archive(&valid).unwrap().total(), 3);
        for invalid in [
            "".to_string(),
            r#"{"version":0,"sets":[]}"#.to_string(),
            r#"{"version":1,"sets":{}}"#.to_string(),
            archive(&stamp).replace("\"status\":\"saved\"", "\"status\":\"pending\""),
            archive(&stamp).replace("\"evidence\":\"e\"", "\"evidence\":1"),
            archive(&stamp).replace(
                "\"reason\":\"why\"",
                "\"reason\":\"why\",\"group\":{\"id\":\"g\",\"agent\":{\"grantId\":\"private-grant\"}}",
            ),
        ] {
            assert!(validate_research_archive(&invalid).is_err());
        }
        let too_many_sets = serde_json::to_string(&json!({
            "version": 1,
            "sets": vec![json!({}); MAX_RESEARCH_ARCHIVE_SETS + 1]
        }))
        .unwrap();
        assert!(validate_research_archive(&too_many_sets).is_err());
        let too_large = " ".repeat(MAX_RESEARCH_RECORDS_BYTES + 1);
        assert!(validate_research_archive(&too_large).is_err());
    }

    #[test]
    fn archive_preview_export_inspect_and_change_detection() {
        let (temp, root, data, context) = setup();
        let preview = heron_store::workcopy::snapshot::inventory(context.root()).unwrap();
        let records = archive(&preview.id);
        assert!(context
            .preview_archive(7, &records, &["code/a.py".to_string()])
            .unwrap_err()
            .to_string()
            .contains("草稿"));
        let plan = context.preview_archive(7, &records, &[]).unwrap();
        assert_eq!(plan.snapshot.id, preview.id);
        assert_eq!(plan.summary.total(), 3);
        assert_eq!(plan.prior_checksum, None);
        assert!(!plan.inherited_changes);

        let copy = context
            .export_archive(7, &plan.snapshot.id, "摘录归档", None, None, &plan.records)
            .unwrap();
        assert_eq!(
            copy,
            fs::canonicalize(data.join("research-copies/摘录归档")).unwrap()
        );
        assert_eq!(
            fs::read_to_string(copy.join(".heron-archive/records.json")).unwrap(),
            records
        );
        assert!(copy.join(".heron-archive/manifest.txt").is_file());
        assert_eq!(
            fs::read_to_string(root.join("code/a.py")).unwrap(),
            "print('alpha')\n"
        );
        assert!(!copy.join(".env").exists());
        assert_eq!(
            fs::read(copy.join("papers/paper.pdf")).unwrap(),
            fs::read(root.join("papers/paper.pdf")).unwrap()
        );

        let copy_context = SnapshotContext::new(&copy, &data, 21).unwrap();
        let receipt = copy_context.inspect_archive(21).unwrap().unwrap();
        assert!(!receipt.changed);
        assert_eq!(receipt.summary.total(), 3);
        assert_eq!(
            receipt.checksum,
            heron_store::sha256_hex(records.as_bytes())
        );
        assert!(copy_context.inspect_archive(22).is_err());

        fs::write(copy.join("code/a.py"), "print('changed')\n").unwrap();
        assert!(copy_context.inspect_archive(21).unwrap().unwrap().changed);
        let next_preview = heron_store::workcopy::snapshot::inventory(copy_context.root()).unwrap();
        let out_parent = temp.path().join("out");
        fs::create_dir_all(&out_parent).unwrap();
        let wrong = "0".repeat(64);
        assert!(copy_context
            .export_archive(
                21,
                &next_preview.id,
                "第二轮",
                Some(&out_parent),
                Some(&wrong),
                &archive_with_sets(&[&preview.id, &next_preview.id]),
            )
            .is_err());
        assert!(!out_parent.join("第二轮").exists());

        assert!(copy_context
            .export_archive(
                21,
                &next_preview.id,
                "第二轮",
                Some(&out_parent),
                Some(&receipt.checksum),
                &archive(&next_preview.id),
            )
            .is_err());
        let next_records = archive_with_sets(&[&preview.id, &next_preview.id]);
        let recopy = copy_context
            .export_archive(
                21,
                &next_preview.id,
                "第二轮",
                Some(&out_parent),
                Some(&receipt.checksum),
                &next_records,
            )
            .unwrap();
        assert_eq!(
            fs::read_to_string(recopy.join(".heron-archive/records.json")).unwrap(),
            next_records
        );
        assert!(
            !SnapshotContext::new(&recopy, &data, 30)
                .unwrap()
                .inspect_archive(30)
                .unwrap()
                .unwrap()
                .changed
        );

        fs::write(copy.join(".heron-archive/records.json"), "{}").unwrap();
        assert!(copy_context.inspect_archive(21).is_err());
    }

    #[test]
    fn archive_export_rejects_stale_snapshot_without_creating_destination() {
        let (_temp, root, data, context) = setup();
        let preview = heron_store::workcopy::snapshot::inventory(context.root()).unwrap();
        let records = archive(&preview.id);
        let plan = context.preview_archive(7, &records, &[]).unwrap();
        fs::write(root.join("code/a.py"), "print('new')\n").unwrap();
        assert!(context
            .export_archive(7, &plan.snapshot.id, "陈旧", None, None, &records)
            .is_err());
        assert!(!data.join("research-copies/陈旧").exists());
        assert_eq!(
            fs::read_to_string(root.join("code/a.py")).unwrap(),
            "print('new')\n"
        );
    }
}
