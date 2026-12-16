//! Desktop commands for codebase-memory-mcp code structure and location lookup.

use super::{
    cmd,
    error::{CommandError, CommandResult},
};
use crate::code_memory::{CodeLocation, Outline, Status};
use crate::state::AppState;
use serde::Serialize;

#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct CodeMemoryStatusView {
    pub available: bool,
    pub binary: Option<String>,
    pub version: Option<String>,
    pub indexed: bool,
    pub indexing: bool,
    pub project: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct CodeOutlineSymbolView {
    pub name: String,
    pub kind: String,
    pub line: u32,
    pub end_line: u32,
    pub depth: u32,
    pub parent: Option<String>,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct CodeMemoryOutlineView {
    pub symbols: Vec<CodeOutlineSymbolView>,
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct CodeLocationView {
    pub path: String,
    pub start_line: u32,
    pub end_line: u32,
    pub symbol: String,
    pub kind: String,
    pub reason: String,
    pub score: f64,
}

fn status_view(status: Status) -> CodeMemoryStatusView {
    CodeMemoryStatusView {
        available: status.available,
        binary: status.binary,
        version: status.version,
        indexed: status.indexed,
        indexing: status.indexing,
        project: status.project,
        error: status.error,
    }
}

fn outline_view(outline: Outline) -> CodeMemoryOutlineView {
    CodeMemoryOutlineView {
        symbols: outline
            .symbols
            .into_iter()
            .map(|symbol| CodeOutlineSymbolView {
                name: symbol.name,
                kind: symbol.kind,
                line: symbol.line,
                end_line: symbol.end_line,
                depth: symbol.depth,
                parent: symbol.parent,
            })
            .collect(),
        truncated: outline.truncated,
    }
}

fn location_view(location: CodeLocation) -> CodeLocationView {
    CodeLocationView {
        path: location.path,
        start_line: location.start_line,
        end_line: location.end_line,
        symbol: location.symbol,
        kind: location.kind,
        reason: location.reason,
        score: location.score,
    }
}

#[tauri::command]
#[specta::specta]
pub async fn code_memory_prepare(
    state: tauri::State<'_, AppState>,
) -> CommandResult<CodeMemoryStatusView> {
    let root = state.project_root();
    let memory = state.code_memory.clone();
    let result = tauri::async_runtime::spawn_blocking(move || memory.prepare(root.as_deref()))
        .await
        .map_err(|_| CommandError::from("未能准备代码结构索引".to_string()))?;
    Ok(status_view(result))
}

#[tauri::command]
#[specta::specta]
pub async fn code_memory_refresh(
    state: tauri::State<'_, AppState>,
) -> CommandResult<CodeMemoryStatusView> {
    let root = state
        .project_root()
        .ok_or_else(|| CommandError::from("请先打开一个项目".to_string()))?;
    let memory = state.code_memory.clone();
    let result = tauri::async_runtime::spawn_blocking(move || memory.refresh(&root))
        .await
        .map_err(|_| CommandError::from("未能刷新代码结构索引".to_string()))?;
    Ok(status_view(result))
}

#[tauri::command]
#[specta::specta]
pub async fn code_memory_outline(
    state: tauri::State<'_, AppState>,
    path: String,
) -> CommandResult<CodeMemoryOutlineView> {
    let root = state
        .project_root()
        .ok_or_else(|| CommandError::from("请先打开一个项目".to_string()))?;
    let memory = state.code_memory.clone();
    let result = tauri::async_runtime::spawn_blocking(move || memory.outline(&root, &path))
        .await
        .map_err(|_| CommandError::from("未能读取代码结构".to_string()))?;
    cmd(result.map(outline_view))
}

#[tauri::command]
#[specta::specta]
pub async fn code_memory_locate(
    state: tauri::State<'_, AppState>,
    query: String,
    limit: Option<u32>,
) -> CommandResult<Vec<CodeLocationView>> {
    let root = state
        .project_root()
        .ok_or_else(|| CommandError::from("请先打开一个项目".to_string()))?;
    let memory = state.code_memory.clone();
    let result = tauri::async_runtime::spawn_blocking(move || memory.locate(&root, &query, limit))
        .await
        .map_err(|_| CommandError::from("未能查询代码位置".to_string()))?;
    cmd(result.map(|locations| locations.into_iter().map(location_view).collect()))
}
