//! External source roots are authorized only by a native user choice.
//! Reading a project or receiving an MCP grant does not confer this access.
use super::{error::CommandResult, knowledge::blocking, library::choose_folder};
use crate::{
    knowledge::source_roots::{Catalogue, SourceFolder, SourceListing, SourceText},
    state::{display_path, AppState},
};
use tauri::Manager;
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};

fn current<T>(
    app: &tauri::AppHandle,
    expected: &str,
    f: impl FnOnce(Catalogue) -> Result<T, String>,
) -> Result<T, String> {
    let state = app.state::<AppState>();
    let _guard = state.project_transition.lock().map_err(|_| "项目繁忙。")?;
    state.ensure_open_for_work()?;
    let project = state
        .project_root()
        .filter(|p| display_path(p) == expected)
        .ok_or("请重新打开项目后再选择外部目录。")?;
    f(Catalogue::load(&state.data_dir, &project)?)
}

#[tauri::command]
#[specta::specta]
pub async fn list_source_folders(
    app: tauri::AppHandle,
    project: String,
) -> CommandResult<Vec<SourceFolder>> {
    blocking(move || current(&app, &project, |c| Ok(c.list()))).await
}

#[tauri::command]
#[specta::specta]
pub async fn choose_source_folder(
    app: tauri::AppHandle,
    project: String,
) -> CommandResult<Option<SourceFolder>> {
    blocking(move || {
        current(&app, &project, |_| Ok(()))?;
        let Some(chosen) = choose_folder(&app, "选择只读的外部源码目录")? else {
            return Ok(None);
        };
        // Do not hold the project lock across either native dialog.
        let view = current(&app, &project, |c| c.preview(&chosen))?;
        let message = format!(
            "当前项目\n{project}\n\n外部目录\n{}\n\nHeron 可浏览这个目录下的源码和 Markdown。原文件只读。框选或连线会将所选摘录和相对路径保存到项目的 theory/links.yaml。\n\n目录授权只保存在本机。移除引用不会删除原文件或项目里已保存的摘录。",
            view.path
        );
        if !app.dialog().message(message).title("关联外部源码目录")
            .buttons(MessageDialogButtons::OkCancelCustom("只读关联".into(), "取消".into()))
            .blocking_show()
        {
            return Ok(None);
        }
        current(&app, &project, |c| c.enroll(&chosen, &view.id)).map(Some)
    }).await
}

#[tauri::command]
#[specta::specta]
pub async fn forget_source_folder(
    app: tauri::AppHandle,
    project: String,
    id: String,
) -> CommandResult<()> {
    blocking(move || current(&app, &project, |c| c.forget(&id))).await
}

#[tauri::command]
#[specta::specta]
pub async fn browse_source_folder(
    app: tauri::AppHandle,
    project: String,
    id: String,
    path: String,
) -> CommandResult<SourceListing> {
    blocking(move || current(&app, &project, |c| c.browse(&id, &path))).await
}

#[tauri::command]
#[specta::specta]
pub async fn read_source_reference(
    app: tauri::AppHandle,
    project: String,
    id: String,
    path: String,
    known: Option<String>,
) -> CommandResult<SourceText> {
    blocking(move || current(&app, &project, |c| c.read(&id, &path, known.as_deref()))).await
}
