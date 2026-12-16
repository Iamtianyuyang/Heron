//! The webview selects an opaque preview and a commit. Both filesystem roots
//! come from native pickers. Nothing in a repository can choose a destination.
use super::{
    cmd,
    error::{CommandError, CommandResult},
    library::choose_folder,
    project::{import_at, ProjectView},
};
use crate::state::{display_path, AppState};
use heron_store::workcopy::checkout::{self, Origin};
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};
use tauri::Manager;
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};

#[derive(Default)]
pub(crate) struct Selections(Mutex<Selection>);
#[derive(Default)]
struct Selection {
    generation: u32,
    last: Option<(Origin, Instant)>,
}
impl Selection {
    fn remember(&mut self, source: Origin) -> u32 {
        self.generation = self.generation.wrapping_add(1);
        self.last = Some((source, Instant::now()));
        self.generation
    }
    fn get(&self, id: u32) -> Result<Origin, String> {
        self.last
            .as_ref()
            .filter(|(_, stamp)| {
                id == self.generation && stamp.elapsed() < Duration::from_secs(1200)
            })
            .map(|(source, _)| source.clone())
            .ok_or_else(|| "仓库预览已过期，请重新选择。".into())
    }
}

#[derive(serde::Serialize, specta::Type)]
pub struct WorktreePreview {
    id: u32,
    root: String,
    branch: Option<String>,
    head: String,
    changed: bool,
    untracked: bool,
    recent: Vec<(String, String)>,
}
fn git_info(origin: &Origin) -> String {
    let branch = origin.branch.as_deref().unwrap_or("独立提交");
    let changes = match (origin.changed, origin.untracked) {
        (true, true) => "有未提交修改和未跟踪文件",
        (true, false) => "有未提交修改",
        (false, true) => "有未跟踪文件",
        _ => "当前工作区干净",
    };
    format!("{branch} · {} · {changes}", &origin.head[..12])
}

pub(super) fn import_directory(app: tauri::AppHandle) -> Result<Option<ProjectView>, String> {
    let Some(path) = choose_folder(&app, "导入已有的代码仓库或文档文件夹")? else {
        return Ok(None);
    };
    let root = path.canonicalize().map_err(|_| "所选位置无法打开。")?;
    let info = match checkout::import_origin(&root) {
        Ok(Some(source)) => git_info(&source),
        Ok(None) => "当前目录没有独立的 Git 记录".to_owned(),
        Err(_) => "无法确认 Git 状态，请自行检查未提交的修改".to_owned(),
    };
    let message=format!("保存源码将直接写入\n{}\n\n{info}\n\n缺少 project.yaml 时将在这里创建。想从历史提交另建工作树，可取消并选「从 Git 提交开始」。",display_path(&root));
    if !app
        .dialog()
        .message(message)
        .title("导入原目录")
        .buttons(MessageDialogButtons::OkCancelCustom(
            "导入原目录".into(),
            "取消".into(),
        ))
        .blocking_show()
    {
        return Ok(None);
    }
    if path.canonicalize().ok().as_ref() != Some(&root) {
        return Err("目录位置已改变，请重新选择。".into());
    }
    let state = app.state::<AppState>();
    state.ensure_open_for_work()?;
    import_at(&state, &root).map(Some)
}

#[tauri::command]
#[specta::specta]
pub async fn preview_checkout(app: tauri::AppHandle) -> CommandResult<Option<WorktreePreview>> {
    cmd(
        tauri::async_runtime::spawn_blocking(move || -> Result<Option<WorktreePreview>, String> {
            let Some(path) = choose_folder(&app, "选择本地 Git 主仓库")? else {
                return Ok(None);
            };
            let state = app.state::<AppState>();
            state.ensure_open_for_work()?;
            if state.project_root().is_some() {
                return Err("请先关闭当前项目。".into());
            }
            let preview = checkout::inspect(&path)?;
            let origin = preview.origin;
            let id = app
                .state::<Selections>()
                .0
                .lock()
                .map_err(|_| "请重新选择仓库。")?
                .remember(origin.clone());
            Ok(Some(WorktreePreview {
                id,
                root: display_path(&origin.root),
                branch: origin.branch,
                head: origin.head,
                changed: origin.changed,
                untracked: origin.untracked,
                recent: preview.recent,
            }))
        })
        .await
        .map_err(|e| CommandError::from(e.to_string()))?,
    )
}

#[tauri::command]
#[specta::specta]
pub async fn create_checkout(
    app: tauri::AppHandle,
    id: u32,
    name: String,
    commit: String,
) -> CommandResult<Option<ProjectView>> {
    cmd(tauri::async_runtime::spawn_blocking(move || ->Result<Option<ProjectView>,String>{
        let selection=app.state::<Selections>();
        let selected=||selection.0.lock().map_err(|_|"请重新选择仓库。")?.get(id);
        let origin=selected()?;
        let Some(parent)=choose_folder(&app,"选择 Git 工作树的上级目录")? else {return Ok(None)};
        let plan=checkout::prepare(&origin,&parent,&name,&commit)?;
        let message=format!("在主仓库新增分支 {}\n{}\n{}\n\n从提交 {} 检出 {} 个文件（{} KiB）\n{}\n\n保存将写入新目录。若缺少 project.yaml，将在新目录创建。主仓库未提交的内容不会带入。",plan.branch,display_path(&origin.root),git_info(&origin),plan.commit,plan.files,plan.bytes.div_ceil(1024),display_path(&plan.folder));
        if !app.dialog().message(message).title("新建 Git 工作树")
            .buttons(MessageDialogButtons::OkCancelCustom("建工作树并打开".into(),"取消".into())).blocking_show(){
            return Ok(None);
        }
        let state=app.state::<AppState>();
        let root={
            let _guard=state.project_transition.lock().map_err(|_|"当前项目正在切换。")?;
            state.ensure_open_for_work()?;
            if state.project_root().is_some() || selected()?!=origin {return Err("请关闭当前项目并重新选择仓库。".into());}
            let root=plan.create()?;
            if let Ok(mut cache)=selection.0.lock(){
                if cache.generation==id {cache.last=None;}
            }
            root
        };
        import_at(&state,&root).map(Some).map_err(|e|format!("工作树已建在 {}，项目未能打开。{e}",display_path(&root)))
    }).await.map_err(|e|CommandError::from(e.to_string()))?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stale_native_source_selection_cannot_be_reused() {
        let mut cache = Selection::default();
        let info = Origin {
            root: "local".into(),
            branch: Some("main".to_string()),
            head: "a".repeat(40),
            changed: true,
            untracked: true,
        };
        let first = cache.remember(info.clone());
        assert!(git_info(&cache.get(first).unwrap()).contains("未跟踪"));
        let next = cache.remember(info);
        assert!(cache.get(first).is_err());
        cache.last.as_mut().unwrap().1 = Instant::now() - Duration::from_secs(1210);
        assert!(cache.get(next).is_err());
    }
}
