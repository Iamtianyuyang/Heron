//! Restore data is always loaded from an immutable, project-scoped snapshot.
//! The renderer may select an id and a name but cannot supply a destination path.
use super::{
    cmd,
    error::{CommandError, CommandResult},
    library::choose_folder,
};
use crate::state::{display_path, AppState};
use heron_store::workcopy::snapshot;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use tauri::Manager;

#[derive(serde::Serialize, specta::Type)]
pub struct ProjectSnapshot {
    pub id: String,
    pub files: BTreeMap<String, String>,
    pub bytes: u32,
    pub branch: Option<String>,
    pub revision: Option<String>,
    pub dirty: bool,
}

fn in_project<T>(
    app: &tauri::AppHandle,
    expected: &str,
    action: impl FnOnce(&Path, &Path) -> Result<T, String>,
) -> Result<T, String> {
    let state = app.state::<AppState>();
    let _guard = state
        .project_transition
        .lock()
        .map_err(|_| "项目繁忙，请重试。")?;
    state.ensure_open_for_work()?;
    let root = state
        .project_root()
        .filter(|p| display_path(p) == expected)
        .ok_or("项目已切换，请重新打开快照。")?;
    action(&root, &state.data_dir)
}

#[tauri::command]
#[specta::specta]
pub async fn capture_project_snapshot(
    app: tauri::AppHandle,
    project_root: String,
    preview: bool,
) -> CommandResult<ProjectSnapshot> {
    let result = tauri::async_runtime::spawn_blocking(move || {
        in_project(&app, &project_root, |root, data| {
            let before = heron_store::project_git_state(root);
            let stored = if preview {
                snapshot::inventory(root)?
            } else {
                snapshot::capture(root, data)?
            };
            if before != heron_store::project_git_state(root) {
                return Err("保存过程中 Git 状态已变化，请重新核对。".into());
            }
            let (branch, revision, dirty) = before
                .map(|g| (g.branch, g.revision, g.dirty))
                .unwrap_or_default();
            Ok(ProjectSnapshot {
                id: stored.id,
                files: stored.files,
                bytes: stored.total as u32,
                branch,
                revision,
                dirty,
            })
        })
    })
    .await
    .map_err(|e| CommandError::from(e.to_string()))?;
    cmd(result)
}

#[tauri::command]
#[specta::specta]
pub async fn read_snapshot_text(
    app: tauri::AppHandle,
    project_root: String,
    id: String,
    path: String,
) -> CommandResult<String> {
    let result = tauri::async_runtime::spawn_blocking(move || {
        in_project(&app, &project_root, |root, data| {
            snapshot::read_text(root, data, &id, &path)
        })
    })
    .await
    .map_err(|e| CommandError::from(e.to_string()))?;
    cmd(result)
}

fn local_parent(data: &Path) -> Result<PathBuf, String> {
    let parent = data
        .canonicalize()
        .map_err(|e| e.to_string())?
        .join("research-copies");
    if let Err(e) = std::fs::create_dir(&parent) {
        if e.kind() != std::io::ErrorKind::AlreadyExists {
            return Err(e.to_string());
        }
    }
    if !parent.symlink_metadata().is_ok_and(|m| m.is_dir())
        || parent.canonicalize().ok().as_ref() != Some(&parent)
    {
        return Err("本机副本目录不可用，请手动选择位置。".into());
    }
    Ok(parent)
}

#[tauri::command]
#[specta::specta]
pub async fn fork_project_snapshot(
    app: tauri::AppHandle,
    project_root: String,
    id: String,
    name: String,
    local: bool,
) -> CommandResult<Option<String>> {
    let result = tauri::async_runtime::spawn_blocking(move || {
        let chosen = if local {
            None
        } else {
            let Some(path) = choose_folder(&app, "选择新研究项目的上级文件夹")? else {
                return Ok(None);
            };
            Some(path)
        };
        in_project(&app, &project_root, |root, data| {
            let parent = match chosen {
                Some(p) => p,
                None => local_parent(data)?,
            };
            let path = snapshot::fork(root, data, &id, &parent, name.trim())?;
            // Allow an explicit "open copy" action through the normal recent-project gate.
            // A failed preference write must not cause an already created copy to be retried.
            let _ = app
                .state::<AppState>()
                .record_recent_or_warn(&path, name.trim());
            Ok(Some(display_path(&path)))
        })
    })
    .await
    .map_err(|e| CommandError::from(e.to_string()))?;
    cmd(result)
}

#[derive(serde::Serialize, specta::Type)]
pub struct ArchiveRecords {
    pub records: String,
    pub changed: bool,
    pub checksum: String,
}

#[tauri::command]
#[specta::specta]
pub async fn read_archive_records(
    app: tauri::AppHandle,
    project_root: String,
) -> CommandResult<Option<ArchiveRecords>> {
    let result = tauri::async_runtime::spawn_blocking(move || {
        in_project(&app, &project_root, |root, _| {
            Ok(
                snapshot::transfer::read(root)?.map(|receipt| ArchiveRecords {
                    records: receipt.records,
                    changed: receipt.changed,
                    checksum: receipt.checksum,
                }),
            )
        })
    })
    .await
    .map_err(|e| CommandError::from(e.to_string()))?;
    cmd(result)
}

#[tauri::command]
#[specta::specta]
pub async fn export_project_archive(
    app: tauri::AppHandle,
    project_root: String,
    id: String,
    name: String,
    local: bool,
    previous: Option<String>,
    records: String,
) -> CommandResult<Option<String>> {
    let result = tauri::async_runtime::spawn_blocking(move || {
        if records.len() > snapshot::transfer::RECORD_LIMIT
            || !serde_json::from_str::<serde_json::Value>(&records)
                .is_ok_and(|v| v["version"] == 1 && v["sets"].is_array())
        {
            return Err("研究记录的格式或大小不符合要求。".into());
        }
        let chosen = if local {
            None
        } else {
            let Some(path) = choose_folder(&app, "选择导出研究项目的上级文件夹")?
            else {
                return Ok(None);
            };
            Some(path)
        };
        in_project(&app, &project_root, |root, data| {
            let parent = match chosen {
                Some(p) => p,
                None => local_parent(data)?,
            };
            let path = snapshot::transfer::export(
                root,
                &parent,
                name.trim(),
                &id,
                previous.as_deref(),
                records,
            )?;
            let _ = app
                .state::<AppState>()
                .record_recent_or_warn(&path, name.trim());
            Ok(Some(display_path(&path)))
        })
    })
    .await
    .map_err(|e| CommandError::from(e.to_string()))?;
    cmd(result)
}

/// A user-selected reference, never a grant to read the external file.
#[tauri::command]
#[specta::specta]
pub async fn pick_research_evidence(app: tauri::AppHandle) -> CommandResult<Option<String>> {
    use tauri_plugin_dialog::DialogExt;
    let result = tauri::async_runtime::spawn_blocking(move || -> Result<Option<String>, String> {
        let (sender, receiver) = std::sync::mpsc::channel();
        app.dialog()
            .file()
            .set_title("引用验证材料 · 仅保存路径")
            .pick_file(move |p| {
                let _ = sender.send(p);
            });
        let Some(file) = receiver.recv().map_err(|e| e.to_string())? else {
            return Ok(None);
        };
        Ok(Some(display_path(
            &file.into_path().map_err(|e| e.to_string())?,
        )))
    })
    .await
    .map_err(|e| CommandError::from(e.to_string()))?;
    cmd(result)
}
