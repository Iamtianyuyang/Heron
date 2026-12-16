//! Only native selection can enroll a location. All other calls use local
//! identifiers and compare the current file or catalogue digest.
use super::{
    cmd,
    error::{CommandError, CommandResult},
    library::choose_folder,
};
use crate::knowledge::{
    references::{self, Original},
    Library, LibraryIndex,
};
use crate::state::AppState;
use base64::{engine::general_purpose::STANDARD, Engine};
use tauri::Manager;

#[tauri::command]
#[specta::specta]
pub async fn exchange_mcp_channel(
    app: tauri::AppHandle,
    expected: String,
    address: String,
    reply: Option<String>,
) -> CommandResult<String> {
    blocking(move || {
        let state = app.state::<AppState>();
        let _guard = state.project_transition.lock().map_err(|_| "项目繁忙。")?;
        state.ensure_open_for_work()?;
        let root = state
            .project_root()
            .filter(|path| crate::state::display_path(path) == expected)
            .ok_or("请重新连接当前项目。")?;
        crate::knowledge::channel::exchange(&root, &address, reply.as_deref())
    })
    .await
}

pub(super) async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> CommandResult<T> {
    cmd(tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| CommandError::from(e.to_string()))?)
}

fn with_library<T>(
    app: &tauri::AppHandle,
    id: String,
    f: impl FnOnce(&Library, &AppState) -> Result<T, String>,
) -> Result<T, String> {
    let state = app.state::<AppState>();
    let _guard = state
        .project_transition
        .lock()
        .map_err(|_| "知识库繁忙。")?;
    state.ensure_open_for_work()?;
    let library = Library::connect(&state.data_dir, state.project_root().as_deref(), id)?;
    f(&library, &state)
}

#[tauri::command]
#[specta::specta]
pub async fn select_knowledge_library(
    app: tauri::AppHandle,
    action: String,
    name: String,
) -> CommandResult<Option<LibraryIndex>> {
    blocking(move || {
        let state = app.state::<AppState>();
        state.ensure_open_for_work()?;
        let chosen = match action.as_str() {
            "local" => Some(state.data_dir.clone()),
            "create" => choose_folder(&app, "选择新知识库的上级目录")?,
            "open" => choose_folder(&app, "选择包含 heron-library.json 的知识库")?,
            _ => return Err("无效的知识库操作。".into()),
        };
        let Some(path) = chosen else { return Ok(None) };
        let _guard = state
            .project_transition
            .lock()
            .map_err(|_| "知识库繁忙。")?;
        state.ensure_open_for_work()?;
        Library::enroll(
            &state.data_dir,
            state.project_root().as_deref(),
            &path,
            (action != "open").then_some(name.as_str()),
        )
        .map(Some)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn read_knowledge_library(
    app: tauri::AppHandle,
    id: String,
) -> CommandResult<LibraryIndex> {
    blocking(move || with_library(&app, id, |l, _| l.index())).await
}

#[tauri::command]
#[specta::specta]
pub async fn write_knowledge_library(
    app: tauri::AppHandle,
    id: String,
    expected: String,
    content: String,
) -> CommandResult<bool> {
    blocking(move || {
        with_library(&app, id, |l, state| {
            l.publish(&state.data_dir, &expected, &content)
        })
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn put_knowledge_pdf(
    app: tauri::AppHandle,
    id: String,
    digest: String,
    content: String,
) -> CommandResult<()> {
    blocking(move || {
        if content.len() > heron_store::paper::PDF_LIMIT.div_ceil(3) * 4 {
            return Err("论文超过 64 MiB。".into());
        }
        let bytes = STANDARD.decode(content).map_err(|_| "无法解码论文。")?;
        with_library(&app, id, |l, _| l.stage(&digest, &bytes))
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn read_knowledge_pdf(
    app: tauri::AppHandle,
    id: String,
    digest: String,
) -> CommandResult<String> {
    blocking(move || {
        with_library(&app, id, |l, _| {
            l.read_paper(&digest).map(|b| STANDARD.encode(b))
        })
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn select_original_pdf(
    app: tauri::AppHandle,
    expected: Option<String>,
) -> CommandResult<Option<Original>> {
    use tauri_plugin_dialog::DialogExt;
    blocking(move || {
        let state = app.state::<AppState>();
        state.ensure_open_for_work()?;
        let (tx, rx) = std::sync::mpsc::channel();
        app.dialog()
            .file()
            .set_title("仅引用原始 PDF 文件")
            .add_filter("PDF", &["pdf"])
            .pick_file(move |file| {
                let _ = tx.send(file);
            });
        let Some(path) = rx.recv().map_err(|e| e.to_string())? else {
            return Ok(None);
        };
        state.ensure_open_for_work()?;
        references::enroll(
            &state.data_dir,
            &path.into_path().map_err(|e| e.to_string())?,
            expected.as_deref(),
        )
        .map(Some)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn read_original_pdf(
    app: tauri::AppHandle,
    id: String,
    digest: String,
) -> CommandResult<String> {
    blocking(move || {
        let state = app.state::<AppState>();
        state.ensure_open_for_work()?;
        references::read(&state.data_dir, &id, &digest).map(|b| STANDARD.encode(b))
    })
    .await
}
