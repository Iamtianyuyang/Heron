//! Local Zotero requests use a fixed sidecar origin. Keys and file paths from
//! Zotero are never accepted as general opener commands.
use super::{
    call_network, cmd,
    error::{CommandError, CommandResult},
    NetworkRequest,
};
use crate::{
    knowledge::references::{self, Original},
    state::AppState,
};
use serde::{Deserialize, Serialize};
use tauri::Manager;
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};

const INVALID: &str = "文库或条目标识无效。";

fn valid_key(s: &str) -> bool {
    s.len() == 8
        && s.bytes()
            .all(|b| b.is_ascii_digit() || b.is_ascii_uppercase())
}
fn scope(group: &str, key: &str) -> Result<String, String> {
    if !valid_key(key) {
        return Err(INVALID.into());
    }
    if group.is_empty() {
        return Ok("library".into());
    }
    if group.len() > 15 || group.starts_with('0') || !group.bytes().all(|b| b.is_ascii_digit()) {
        return Err(INVALID.into());
    }
    Ok(format!("groups/{group}"))
}
fn valid_server(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 96
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}
#[tauri::command]
#[specta::specta]
pub fn open_zotero_item(group: String, key: String, pdf: bool) -> CommandResult<()> {
    let library = cmd(scope(&group, &key))?;
    let action = if pdf { "open-pdf" } else { "select" };
    super::launch_external(&format!("zotero://{action}/{library}/items/{key}"))
}
#[derive(Deserialize, Serialize, Default)]
#[serde(deny_unknown_fields, default)]
struct Query {
    action: String,
    group: String,
    server: String,
    key: String,
    query: String,
    start: u32,
}
fn query(raw: &str) -> Result<String, String> {
    if raw.len() > 8192 {
        return Err(INVALID.into());
    }
    let input: Query = serde_json::from_str(raw).map_err(|_| INVALID)?;
    if !matches!(
        input.action.as_str(),
        "search" | "item" | "notes" | "annotations" | "attachments"
    ) {
        return Err(INVALID.into());
    }
    serde_json::to_string(&input).map_err(|_| INVALID.into())
}

#[tauri::command]
#[specta::specta]
pub async fn zotero_read(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    payload: String,
) -> CommandResult<String> {
    cmd(state.ensure_open_for_work())?;
    call_network(
        app,
        state,
        NetworkRequest::ZoteroRead(cmd(query(&payload))?),
    )
    .await
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Change {
    action: String,
    group: String,
    server: String,
    key: String,
    parent: String,
    attachment: String,
    version: u64,
    revision: u64,
    before: String,
    text: String,
}
fn confirmation(raw: &str) -> Result<(String, String), String> {
    if raw.len() > 300000 {
        return Err("内容过长。".into());
    }
    let item: Change = serde_json::from_str(raw).map_err(|_| INVALID)?;
    let library = scope(&item.group, &item.key)?;
    if !valid_server(&item.server)
        || !valid_key(&item.parent)
        || item.version == 0
        || item.text.trim().is_empty()
        || item.text.len() > 48000
        || item.before.len() > 48000
        || item.text.contains(['\0', '\r'])
    {
        return Err(INVALID.into());
    }
    let action = match item.action.as_str() {
        "tags" if item.parent == item.key => "补充标签",
        "newNote" if item.key == item.parent && item.revision > 0 && item.before.is_empty() => {
            "新建子笔记"
        }
        "note" if item.parent != item.key => "更新笔记正文",
        "annotation" if valid_key(&item.attachment) && item.attachment != item.key => {
            "更新批注评论"
        }
        _ => return Err(INVALID.into()),
    };
    let description = if library == "library" {
        "个人文库".to_owned()
    } else {
        format!("群组文库 {}，群组成员可能看到你写入的内容", item.group)
    };
    let message=format!("{action}\n{description}\n目标 {} · 版本 {}\n本次内容共 {} 个字符。\n\n请核对 Heron 中的预览。Zotero 可能将这次修改同步到其他设备。",item.key,item.version,item.text.chars().count());
    let safe = serde_json::to_string(&item).map_err(|_| INVALID)?;
    Ok((message, safe))
}

#[tauri::command]
#[specta::specta]
pub async fn zotero_change(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    payload: String,
) -> CommandResult<Option<String>> {
    cmd(state.ensure_open_for_work())?;
    let (message, safe) = cmd(confirmation(&payload))?;
    let native = app.clone();
    let confirmed = tauri::async_runtime::spawn_blocking(move || {
        native
            .dialog()
            .message(message)
            .title("确认写入 Zotero")
            .buttons(MessageDialogButtons::OkCancelCustom(
                "继续到 Zotero".into(),
                "取消".into(),
            ))
            .blocking_show()
    })
    .await
    .map_err(|e| CommandError::from(e.to_string()))?;
    if !confirmed {
        return Ok(None);
    }
    cmd(state.ensure_open_for_work())?;
    call_network(app, state, NetworkRequest::ZoteroChange(safe))
        .await
        .map(Some)
}

fn attachment(raw: &str) -> Result<std::path::PathBuf, String> {
    let value: serde_json::Value = serde_json::from_str(raw).map_err(|_| INVALID)?;
    let address = value["file"].as_str().ok_or(INVALID)?;
    let url = tauri::Url::parse(address).map_err(|_| INVALID)?;
    if !address.starts_with("file:///")
        || url.host().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(INVALID.into());
    }
    let path = url.to_file_path().map_err(|_| INVALID)?;
    if !path.is_absolute()
        || !path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
        || path.to_string_lossy().chars().any(char::is_control)
    {
        return Err(INVALID.into());
    }
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        if !matches!(path.components().next(),Some(Component::Prefix(p))if matches!(p.kind(),Prefix::Disk(_)))
            || path.to_string_lossy().matches(':').count() != 1
        {
            return Err(INVALID.into());
        }
    }
    Ok(path)
}

#[tauri::command]
#[specta::specta]
pub async fn select_zotero_pdf(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    group: String,
    server: String,
    key: String,
    parent: String,
) -> CommandResult<Option<Original>> {
    cmd(state.ensure_open_for_work())?;
    cmd(scope(&group, &key))?;
    if !valid_key(&parent) || !server.is_empty() && !valid_server(&server) {
        return Err(CommandError::from(INVALID.to_owned()));
    }
    let req = serde_json::json!({"action":"file","group":group,"server":server,"key":key,"parent":parent});
    let target = call_network(
        app.clone(),
        state,
        NetworkRequest::ZoteroRead(req.to_string()),
    )
    .await?;
    let path = cmd(attachment(&target))?;
    let result =
        tauri::async_runtime::spawn_blocking(move || -> Result<Option<Original>, String> {
            // Use Zotero's result only as a suggestion in a native file picker.
            // No document is read or enrolled until the user has picked that file.
            let name = path.file_name().and_then(|n| n.to_str()).ok_or(INVALID)?;
            let file = app
                .dialog()
                .file()
                .set_title("确认引用 Zotero 原始 PDF")
                .set_directory(path.parent().ok_or(INVALID)?)
                .set_file_name(name)
                .add_filter("PDF", &["pdf"])
                .blocking_pick_file();
            let Some(file) = file else { return Ok(None) };
            let chosen = file.into_path().map_err(|e| e.to_string())?;
            if chosen != path {
                return Err("请选择 Zotero 指向的原附件。其他 PDF 可从论文库单独导入。".into());
            }
            let state = app.state::<AppState>();
            state.ensure_open_for_work()?;
            references::enroll(&state.data_dir, &chosen, None).map(Some)
        })
        .await
        .map_err(|e| CommandError::from(e.to_string()))?;
    cmd(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restricts_dispatch_and_paths() {
        assert_eq!(scope("42", "ABCD2345").unwrap(), "groups/42");
        assert!(scope("../2", "ABCD2345").is_err());
        assert!(scope("", "/example").is_err());
        for uri in [
            "https://a/x.pdf",
            "file://host/p.pdf",
            "file:///a.txt",
            "file:///a.pdf?file",
        ] {
            assert!(attachment(&serde_json::json!({"file":uri}).to_string()).is_err());
        }
        #[cfg(windows)]
        assert_eq!(
            attachment(&serde_json::json!({"file":"file:///C:/papers/a%20doc.pdf"}).to_string())
                .unwrap(),
            std::path::Path::new("C:/papers/a doc.pdf")
        );
        for action in ["file", "newNote", "tags", "change", "note", "delete"] {
            assert!(query(&serde_json::json!({"action":action}).to_string()).is_err());
        }
        assert!(query(&serde_json::json!({"action":"notes","Action":"file"}).to_string()).is_err());
        assert!(query(&serde_json::json!({"action":"item","key":"ABCD2345"}).to_string()).is_ok());
    }
    #[test]
    fn requires_native_preview_for_one_concrete_target() {
        let mut item = serde_json::json!({"action":"note","key":"NOTE1234","parent":"ARTICLE1","attachment":"",
    "server":"db1","group":"42","version":1,"revision":1,"text":"private content","before":""});
        let (prompt, body) = confirmation(&item.to_string()).unwrap();
        assert!(
            prompt.contains("群组文库 42")
                && prompt.contains("NOTE1234")
                && !prompt.contains("private content")
        );
        assert!(body.contains("private content"));
        for (field, value) in [
            ("text", ""),
            ("group", "00"),
            ("key", "injected"),
            ("server", ""),
            ("action", "delete"),
            ("extra", "x"),
        ] {
            item[field] = serde_json::json!(value);
            assert!(confirmation(&item.to_string()).is_err());
            item = serde_json::from_str(&body).unwrap();
        }
    }
}
