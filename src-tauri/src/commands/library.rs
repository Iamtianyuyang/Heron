use super::{cmd, error::CommandError, error::CommandResult};
use crate::state::{display_path, AppState};
use base64::Engine;
use heron_store::paper;
use sha2::{Digest, Sha256};
use std::io::Write;
use tauri::Manager;

#[derive(serde::Deserialize)]
struct SourcePart {
    next: usize,
    total: usize,
    data: String,
    done: bool,
}
#[derive(serde::Deserialize)]
struct SourceFiles {
    repository: String,
    commit: String,
    files: Vec<(String, String)>,
    skipped: u32,
}

#[tauri::command]
#[specta::specta]
pub async fn import_source_commit(
    app: tauri::AppHandle,
    project_root: String,
    repository: String,
    commit: String,
) -> CommandResult<(String, u32, u32, Vec<(String, String)>)> {
    if repository.len() > 140
        || repository.split('/').count() != 2
        || !repository
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-./".contains(&b))
        || commit.len() != 40
        || !commit.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err("请指定公开仓库和完整提交。".into());
    }
    let query = format!("source:{repository}@{commit}");
    let mut package = Vec::new();
    let mut expected = None;
    loop {
        let reply = super::call_network(
            app.clone(),
            app.state::<AppState>(),
            super::NetworkRequest::Research(query.clone(), package.len() as u32),
        )
        .await?;
        let chunk: SourcePart = serde_json::from_str(&reply).map_err(|_| "无法读取源码包。")?;
        let data = base64::engine::general_purpose::STANDARD
            .decode(&chunk.data)
            .map_err(|_| "源码分片损坏。")?;
        if chunk.total > 32 * 1024 * 1024
            || expected.is_some_and(|n| n != chunk.total)
            || chunk.next > chunk.total
            || data.is_empty()
            || package.len() + data.len() != chunk.next
            || chunk.done != (chunk.next == chunk.total)
            || (!chunk.done && data.len() != 768 * 1024)
        {
            return Err("源码包下载不完整，请重试。".into());
        }
        expected = Some(chunk.total);
        package.extend(data);
        if chunk.done {
            break;
        }
    }
    let result = tauri::async_runtime::spawn_blocking(move || -> Result<_, String> {
        let source: SourceFiles =
            serde_json::from_slice(&package).map_err(|_| "无法读取源码清单。")?;
        if source.repository != repository || source.commit != commit {
            return Err("下载的版本与选择不符。".into());
        }
        let name = format!("{}-{}", repository.replace('/', "--"), &commit[..12]);
        let count = source.files.len() as u32;
        let state = app.state::<AppState>();
        let _transition = state
            .project_transition
            .lock()
            .map_err(|_| "项目繁忙，请重试。")?;
        state.ensure_open_for_work()?;
        let root = state
            .project_root()
            .filter(|p| display_path(p) == project_root)
            .ok_or("项目已切换，未添加源码。")?;
        // Hash the approved bytes before writing so a subsequent edit cannot
        // accidentally become the imported baseline.
        let initial: Vec<_> = source
            .files
            .iter()
            .map(|(path, body)| {
                (
                    path.clone(),
                    format!("{:x}", Sha256::digest(body.as_bytes())),
                )
            })
            .collect();
        heron_store::workcopy::create_source(&root, &name, source.files)?;
        Ok((format!("code/{name}"), count, source.skipped, initial))
    })
    .await
    .map_err(|e| CommandError::from(e.to_string()))?;
    cmd(result)
}

pub(super) fn choose_folder(
    app: &tauri::AppHandle,
    title: &str,
) -> Result<Option<std::path::PathBuf>, String> {
    use tauri_plugin_dialog::DialogExt;
    let (sender, receiver) = std::sync::mpsc::channel();
    app.dialog()
        .file()
        .set_title(title)
        .pick_folder(move |path| {
            let _ = sender.send(path);
        });
    receiver
        .recv()
        .map_err(|e| e.to_string())?
        .map(|path| path.into_path().map_err(|e| e.to_string()))
        .transpose()
}

#[tauri::command]
#[specta::specta]
pub async fn research_copy(
    app: tauri::AppHandle,
    project_root: Option<String>,
    name: String,
    import_source: bool,
    snapshot: Option<(String, String)>,
) -> CommandResult<Option<String>> {
    let result = tauri::async_runtime::spawn_blocking(move || -> Result<Option<String>, String> {
        let external = import_source || project_root.is_none();
        let source = if external {
            let Some(path) = choose_folder(&app, "选择要复制的源码目录")? else {
                return Ok(None);
            };
            Some(path)
        } else {
            None
        };
        let parent = if !import_source {
            let Some(path) = choose_folder(&app, "选择副本的上级文件夹")? else {
                return Ok(None);
            };
            Some(path)
        } else {
            None
        };
        let state = app.state::<AppState>();
        let _transition = state
            .project_transition
            .lock()
            .map_err(|_| "项目繁忙，请重试。".to_string())?;
        state.ensure_open_for_work()?;
        let root = state.project_root();
        if root.as_deref().map(display_path) != project_root || (external && snapshot.is_some()) {
            return Err("当前项目已切换，请重新操作。".into());
        }
        let parent = match parent {
            Some(path) => path,
            None => heron_store::workcopy::source_parent(root.as_deref().ok_or("请先打开项目。")?)?,
        };
        let source = source.or(root).ok_or("源目录不可用。")?;
        let path = heron_store::workcopy::create(
            &source,
            &parent,
            name.trim(),
            !external,
            snapshot
                .as_ref()
                .map(|(p, body)| (p.as_str(), body.as_str())),
        )?;
        Ok(Some(display_path(&path)))
    })
    .await
    .map_err(|e| CommandError::from(e.to_string()))?;
    cmd(result)
}

#[tauri::command]
#[specta::specta]
pub fn create_paper_project(
    state: tauri::State<'_, AppState>,
    title: String,
    digest: String,
) -> CommandResult<super::project::ProjectView> {
    cmd(super::project::create_paper_project(
        &state, &title, &digest,
    ))
}

#[tauri::command]
#[specta::specta]
pub async fn attach_library_pdf(
    app: tauri::AppHandle,
    project_root: String,
    digest: String,
    content: String,
) -> CommandResult<String> {
    attach_bytes(app, project_root, digest, content, false).await
}

#[tauri::command]
#[specta::specta]
pub async fn attach_writing_image(
    app: tauri::AppHandle,
    project_root: String,
    digest: String,
    content: String,
) -> CommandResult<String> {
    attach_bytes(app, project_root, digest, content, true).await
}

async fn attach_bytes(
    app: tauri::AppHandle,
    project_root: String,
    digest: String,
    content: String,
    image: bool,
) -> CommandResult<String> {
    let result = tauri::async_runtime::spawn_blocking(move || -> Result<String, String> {
        let limit = if image {
            paper::IMAGE_LIMIT
        } else {
            paper::PDF_LIMIT
        };
        if content.len() > limit.div_ceil(3) * 4 {
            return Err(format!("附件超出 {} MiB 限制。", limit / (1024 * 1024)));
        }
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(content)
            .map_err(|_| "无法解码附件。".to_string())?;
        let state = app.state::<AppState>();
        let _transition = state
            .project_transition
            .lock()
            .map_err(|_| "项目繁忙，请重试。".to_string())?;
        state.ensure_open_for_work()?;
        let root = state
            .project_root()
            .filter(|p| display_path(p) == project_root)
            .ok_or_else(|| "项目已切换，未添加附件。".to_string())?;
        let (dest, path) = if image {
            paper::image_destination(&root, &digest, &bytes)?
        } else {
            paper::destination(&root, &digest, &bytes)?
        };
        if !paper::exists(&dest, &digest)? {
            let mut temp = tempfile::NamedTempFile::new_in(dest.parent().unwrap())
                .map_err(|e| e.to_string())?;
            temp.write_all(&bytes).map_err(|e| e.to_string())?;
            temp.as_file().sync_all().map_err(|e| e.to_string())?;
            temp.persist_noclobber(&dest)
                .map_err(|e| e.error.to_string())?;
        }
        Ok(path)
    })
    .await
    .map_err(|e| CommandError::from(e.to_string()))?;
    cmd(result)
}
