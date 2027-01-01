//! 首屏打开什么：论文 PDF 与理论文稿的挑选规则。
//!
//! 选哪一份 PDF 是"项目里哪份算正在用的论文"这种业务判断，跟怎么画首屏无关，
//! 所以规则在应用层，界面只负责把结果放上去。

use std::path::{Path, PathBuf};

use heron_store::Database;

use crate::session::ProjectSession;

/// 启动首屏优先打开的论文：`papers/` 下第一份存在的 PDF。
///
/// 当前项目中已有区域的那份优先（说明它是被用过的论文），其余按文件名排序。
pub fn paper_pdf(session: &ProjectSession) -> Option<String> {
    let listing = session.list_directory("papers").ok()?;
    if listing.truncated {
        return None;
    }
    let mut papers: Vec<String> = listing
        .entries
        .into_iter()
        .filter(|entry| {
            !entry.is_dir
                && entry.name.to_ascii_lowercase().ends_with(".pdf")
                && session.root().join(&entry.path).is_file()
        })
        .map(|entry| entry.path)
        .collect();
    papers.sort();
    let regions = &session.registry().file.regions;
    papers
        .iter()
        .find(|path| {
            regions
                .iter()
                .any(|region| !region.muted && &region.theory.path == *path)
        })
        .or_else(|| papers.first())
        .cloned()
}

/// 首屏的理论文稿：`theory/` 下第一份 Markdown。
pub fn theory_markdown(session: &ProjectSession) -> Option<String> {
    let listing = session.list_directory("theory").ok()?;
    listing
        .entries
        .into_iter()
        .find(|entry| !entry.is_dir && entry.name.to_ascii_lowercase().ends_with(".md"))
        .map(|entry| entry.path)
}

/// 把项目内的相对路径解析成磁盘上的绝对路径，并确认它没有跑出项目根。
///
/// 打开 PDF 之前必须先做这一步：界面拿到的路径来自内容和搜索命中，
/// 不校验的话一个越界的相对路径就能让阅读器去读项目外的文件。
pub fn resolve_project_path(
    session: Option<&ProjectSession>,
    path: &str,
) -> Result<std::path::PathBuf, String> {
    let session = session.ok_or_else(|| "项目尚未打开".to_string())?;
    let full_path = std::fs::canonicalize(session.root().join(path))
        .map_err(|error| format!("无法打开 PDF {path}：{error}"))?;
    if !full_path.starts_with(session.root()) || !full_path.is_file() {
        return Err(format!("PDF 路径不在当前项目内：{path}"));
    }
    Ok(full_path)
}

/// 启动时先打开哪个项目：命令行参数优先，其次 `HERON_PROJECT`，最后是最近打开过的。
///
/// 最近项目列表里可能有过期条目，所以只认仍然存在的目录。
pub fn initial_project(data_dir: &Path) -> Option<PathBuf> {
    if let Some(argument) = std::env::args().skip(1).find(|arg| !arg.starts_with('-')) {
        return Some(PathBuf::from(argument));
    }
    if let Some(path) = std::env::var_os("HERON_PROJECT") {
        return Some(PathBuf::from(path));
    }
    let database = Database::open(data_dir.join("heron.db")).ok()?;
    database
        .recent_projects(10)
        .ok()?
        .into_iter()
        .find_map(|(_, root)| {
            let path = PathBuf::from(root);
            path.is_dir().then_some(path)
        })
}
