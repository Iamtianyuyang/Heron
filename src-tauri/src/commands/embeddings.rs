use super::{call_network, cmd, CommandError, CommandResult, NetworkRequest};
use crate::knowledge::credentials::Access;
use crate::state::{display_path, AppState};
use tauri::Manager;

pub(super) fn project(state: &AppState, expected: &str) -> Result<std::path::PathBuf, String> {
    state.ensure_open_for_work()?;
    state
        .project_root()
        .filter(|p| display_path(p) == expected)
        .ok_or_else(|| "请选择当前项目。".to_string())
}

#[tauri::command]
#[specta::specta]
pub async fn select_embedding_key(
    app: tauri::AppHandle,
    expected: String,
    session: String,
) -> CommandResult<bool> {
    use tauri_plugin_dialog::DialogExt;
    cmd(
        tauri::async_runtime::spawn_blocking(move || -> Result<bool, String> {
            let state = app.state::<AppState>();
            project(&state, &expected)?;
            let (tx, rx) = std::sync::mpsc::channel();
            app.dialog()
                .file()
                .set_title("选择单独存放 OpenAI API 密钥的文本文件")
                .add_filter("文本", &["txt"])
                .pick_file(move |file| {
                    let _ = tx.send(file);
                });
            let Some(file) = rx.recv().map_err(|_| "取消选择")? else {
                return Ok(false);
            };
            let _transition = state.project_transition.lock().map_err(|_| "项目繁忙。")?;
            let root = project(&state, &expected)?;
            let path = file.into_path().map_err(|_| "无法读取所选文件。")?;
            app.state::<Access>().select(&root, session, &path)?;
            Ok(true)
        })
        .await
        .map_err(|_| CommandError::from("无法读取所选文件。".to_string()))?,
    )
}

#[tauri::command]
#[specta::specta]
pub fn forget_embedding_key(app: tauri::AppHandle, session: String) {
    app.state::<Access>().forget(&session);
}

#[tauri::command]
#[specta::specta]
pub async fn external_embeddings(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    expected: String,
    session: String,
    input: Vec<String>,
) -> CommandResult<String> {
    if input.is_empty()
        || input.len() > 9
        || input.iter().any(|s| s.trim().is_empty() || s.len() > 6400)
    {
        return cmd(Err("本次内容过长，请缩短检索内容。".to_string()));
    }
    cmd(project(&state, &expected))?;
    call_network(
        app,
        state,
        NetworkRequest::Embeddings {
            session,
            expected,
            input,
        },
    )
    .await
}
