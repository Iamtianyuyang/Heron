use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use heron_domain::links::{association_identity, FrameOwner};
use heron_store::workcopy::snapshot::research_copy::checkpoint;
use heron_store::{sha256_hex, SourceDraftPath, WorkspaceError};

use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CodeFrameRange {
    pub start: u32,
    pub end: u32,
    pub start_column: Option<u32>,
    pub end_column: Option<u32>,
}

impl CodeFrameRange {
    pub fn lines(start: u32, end: u32) -> Self {
        Self {
            start,
            end,
            start_column: None,
            end_column: None,
        }
    }

    pub fn columns(start: u32, end: u32, start_column: u32, end_column: u32) -> Self {
        Self {
            start,
            end,
            start_column: Some(start_column),
            end_column: Some(end_column),
        }
    }

    pub fn preserve_columns(anchor: &CodeAnchor, start: u32, end: u32) -> Self {
        let (start_column, end_column) = match (anchor.start_column, anchor.end_column) {
            (Some(start_column), Some(end_column)) => (Some(start_column), Some(end_column)),
            _ => (None, None),
        };
        Self {
            start,
            end,
            start_column,
            end_column,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeFramePreview {
    pub code: CodeAnchor,
    pub code_blocks: Vec<String>,
    pub links: Vec<String>,
}

#[derive(Debug)]
pub struct CodeFrameEdit {
    root: PathBuf,
    data_dir: PathBuf,
    generation: u64,
    revision: u64,
    checkpoint_revision: u64,
    old_code: CodeAnchor,
    new_code: CodeAnchor,
    range: CodeFrameRange,
    file_hash: String,
    code_blocks: Vec<CodeBlock>,
    links: Vec<Link>,
    verified: Option<Vec<(String, (u64, SystemTime))>>,
}

struct ResizePlan {
    old_code: CodeAnchor,
    new_code: CodeAnchor,
    code_blocks: Vec<CodeBlock>,
    links: Vec<Link>,
    stamp: (u64, SystemTime),
    checkpoint_revision: u64,
}

fn source_changed() -> AppError {
    AppError::Validation("源码或文件已变化，请重新核对代码框。".into())
}

fn build_code_frame(
    old: &CodeAnchor,
    text: &str,
    range: &CodeFrameRange,
) -> Result<CodeAnchor, AppError> {
    if range.start_column.is_some() != range.end_column.is_some() {
        return Err(AppError::Validation(
            "代码框列范围必须同时提供起止列。".into(),
        ));
    }
    if selection::lines(text, range.start, range.end).is_none() {
        return Err(AppError::Validation("代码框行范围超出源码。".into()));
    }
    let mut code = CodeAnchor {
        path: old.path.clone(),
        symbol: old.symbol.clone(),
        language: old.language.clone(),
        start: range.start,
        end: range.end,
        start_column: range.start_column,
        end_column: range.end_column,
        snippet: String::new(),
        hash: String::new(),
    };
    let actual = selection::selected(text, &code)
        .ok_or_else(|| AppError::Validation("代码框列范围超出所选行。".into()))?;
    if actual.trim().is_empty() {
        return Err(AppError::Validation("代码框不能选择空白内容。".into()));
    }
    code.snippet = actual[..actual.floor_char_boundary(4000)].to_string();
    code.hash = format!("sha256:{}", sha256_hex(actual.trim().as_bytes()));
    if !selection::matches(text, &code) {
        return Err(AppError::Validation("无法核对新的代码选区。".into()));
    }
    Ok(code)
}

fn read_source(
    root: &Path,
    old_code: &CodeAnchor,
    file_hash: &str,
) -> Result<(String, (u64, SystemTime)), AppError> {
    let stamp = file_stamp(root, &old_code.path)?;
    let bytes = read_regular_bytes(root, &old_code.path, MAX_TEXT_BYTES)?;
    if file_stamp(root, &old_code.path)? != stamp
        || file_hash.strip_prefix("sha256:") != Some(sha256_hex(&bytes).as_str())
    {
        return Err(source_changed());
    }
    let text = selection::block_text(&bytes)?;
    if !selection::matches(&text, old_code) {
        return Err(source_changed());
    }
    Ok((text, stamp))
}

fn same_code_record_code(left: &CodeAnchor, right: &CodeAnchor) -> bool {
    same_code_block(left, right)
}

fn is_inline_parameter_shape(code: &CodeAnchor, text: &str) -> bool {
    if code.start != code.end || code.start_column.is_none() || code.end_column.is_none() {
        return false;
    }
    let Some(line) = selection::lines(text, code.start, code.end) else {
        return false;
    };
    code.is_inline_anchor(line.encode_utf16().count())
        && selection::verify_parameter_range(text, code).is_ok()
}

fn checkpoint_dir(data_dir: &Path) -> Result<PathBuf, AppError> {
    fs::canonicalize(data_dir).map_err(|error| {
        AppError::Io(format!(
            "cannot resolve project data directory {}: {error}",
            data_dir.display()
        ))
    })
}

fn checkpoint_protects(root: &Path, data_dir: &Path, links: &[Link]) -> Result<bool, AppError> {
    let data = checkpoint_dir(data_dir)?;
    for link in links {
        if checkpoint::protects_link(root, &data, &link.id).map_err(AppError::Validation)? {
            return Ok(true);
        }
    }
    Ok(false)
}

impl CodeFrameEdit {
    pub fn verify(&mut self) -> Result<(), AppError> {
        self.verified = None;
        let (text, stamp) = read_source(&self.root, &self.old_code, &self.file_hash)?;
        let rebuilt = build_code_frame(&self.old_code, &text, &self.range)?;
        if rebuilt != self.new_code {
            return Err(source_changed());
        }
        if checkpoint_protects(&self.root, &self.data_dir, &self.links)? {
            return Err(AppError::Validation(
                "研究断点仍引用这些关联，不能缩放代码框。".into(),
            ));
        }
        self.verified = Some(vec![(self.old_code.path.clone(), stamp)]);
        Ok(())
    }
}

impl ProjectSession {
    fn prepare_code_frame_resize(
        &self,
        endpoint_id: &str,
        range: CodeFrameRange,
        file_hash: &str,
    ) -> Result<ResizePlan, AppError> {
        if self.lock.is_none() {
            return Err(stale());
        }
        let old_code = self.code_endpoint(endpoint_id)?.clone();
        let file = &self.registry.file;
        let matching_blocks: Vec<CodeBlock> = file
            .code_blocks
            .iter()
            .filter(|block| same_code_record_code(&block.code, &old_code))
            .cloned()
            .collect();
        let matching_links: Vec<Link> = file
            .links
            .iter()
            .filter(|link| same_code_record_code(&link.code, &old_code))
            .cloned()
            .collect();
        if matching_blocks.is_empty() && matching_links.is_empty() {
            return Err(stale());
        }
        let draft_path = SourceDraftPath::parse(&old_code.path)?;
        if self
            .database
            .source_draft(&self.project_key, &draft_path)?
            .is_some()
        {
            return Err(AppError::Validation(
                "源码有未保存草稿，不能缩放代码框。".into(),
            ));
        }
        let checkpoints = self.checkpoint_revision.try_lock().map_err(|_| stale())?;
        let checkpoint_revision = *checkpoints;
        if checkpoint_protects(&self.root, &self.data_dir, &matching_links)? {
            return Err(AppError::Validation(
                "研究断点仍引用这些关联，不能缩放代码框。".into(),
            ));
        }
        drop(checkpoints);

        let (text, stamp) = read_source(&self.root, &old_code, file_hash)?;
        let parameter_protected = matching_blocks.iter().any(|block| {
            block.code.symbol.is_some() && is_inline_parameter_shape(&block.code, &text)
        }) || matching_links.iter().any(|link| {
            is_inline_parameter_shape(&link.code, &text)
                && (link.code.symbol.is_some()
                    || link.id.starts_with("lnk_gpui_")
                    || matching_blocks.is_empty())
        });
        if parameter_protected {
            return Err(AppError::Validation(
                "参数配对框不能通过拖拽改变大小。".into(),
            ));
        }
        let new_code = build_code_frame(&old_code, &text, &range)?;
        let new_parameter_protected = is_inline_parameter_shape(&new_code, &text)
            && (new_code.symbol.is_some()
                || matching_links
                    .iter()
                    .any(|link| link.id.starts_with("lnk_gpui_"))
                || (!matching_links.is_empty() && matching_blocks.is_empty()));
        if new_parameter_protected {
            return Err(AppError::Validation(
                "参数配对框不能通过拖拽改变大小。".into(),
            ));
        }

        for block in &file.code_blocks {
            if !same_code_record_code(&block.code, &old_code) && block.code.overlaps(&new_code) {
                return Err(AppError::Validation("目标范围与已有代码框重叠。".into()));
            }
        }
        for link in &file.links {
            if !same_code_record_code(&link.code, &old_code) && link.code.overlaps(&new_code) {
                return Err(AppError::Validation("目标范围与已有代码框重叠。".into()));
            }
        }

        let mut updated_blocks = Vec::with_capacity(matching_blocks.len());
        for mut block in matching_blocks {
            block.code = new_code.clone();
            block.validate().map_err(AppError::Validation)?;
            updated_blocks.push(block);
        }
        let mut updated_links = Vec::with_capacity(matching_links.len());
        for mut link in matching_links {
            link.code = new_code.clone();
            link.validate().map_err(AppError::Validation)?;
            updated_links.push(link);
        }
        let updated_by_id: HashMap<&str, &Link> = updated_links
            .iter()
            .map(|link| (link.id.as_str(), link))
            .collect();
        let mut associations = HashSet::new();
        for link in &file.links {
            let proposed = updated_by_id.get(link.id.as_str()).copied().unwrap_or(link);
            if !associations.insert(association_identity(proposed)) {
                return Err(AppError::Validation(format!(
                    "缩放会产生重复关联 `{}`。",
                    proposed.id
                )));
            }
        }
        Ok(ResizePlan {
            old_code,
            new_code,
            code_blocks: updated_blocks,
            links: updated_links,
            stamp,
            checkpoint_revision,
        })
    }

    pub fn preview_code_frame_resize(
        &self,
        endpoint_id: &str,
        range: CodeFrameRange,
        file_hash: &str,
    ) -> Result<CodeFramePreview, AppError> {
        let plan = self.prepare_code_frame_resize(endpoint_id, range, file_hash)?;
        Ok(CodeFramePreview {
            code: plan.new_code,
            code_blocks: plan.code_blocks.into_iter().map(|block| block.id).collect(),
            links: plan.links.into_iter().map(|link| link.id).collect(),
        })
    }

    pub fn plan_code_frame_resize(
        &self,
        endpoint_id: &str,
        range: CodeFrameRange,
        file_hash: &str,
    ) -> Result<CodeFrameEdit, AppError> {
        let plan = self.prepare_code_frame_resize(endpoint_id, range, file_hash)?;
        Ok(CodeFrameEdit {
            root: self.root.clone(),
            data_dir: self.data_dir.clone(),
            generation: self.generation,
            revision: self.state.registry_revision,
            checkpoint_revision: plan.checkpoint_revision,
            old_code: plan.old_code.clone(),
            new_code: plan.new_code,
            range,
            file_hash: file_hash.to_string(),
            code_blocks: plan.code_blocks,
            links: plan.links,
            verified: Some(vec![(plan.old_code.path, plan.stamp)]),
        })
    }

    pub fn commit_code_frame_resize(
        &mut self,
        mut edit: CodeFrameEdit,
    ) -> Result<ProjectState, AppError> {
        self.accept_generation(edit.generation)?;
        if self.lock.is_none() || self.state.registry_revision != edit.revision {
            return Err(stale());
        }
        let checkpoints = self.checkpoint_revision.clone();
        let guard = checkpoints.try_lock().map_err(|_| stale())?;
        if *guard != edit.checkpoint_revision {
            return Err(stale());
        }
        edit.verify()?;
        let draft_path = SourceDraftPath::parse(&edit.old_code.path)?;
        if self
            .database
            .source_draft(&self.project_key, &draft_path)?
            .is_some()
        {
            return Err(AppError::Validation(
                "源码有未保存草稿，不能缩放代码框。".into(),
            ));
        }
        let expected_stamp = edit
            .verified
            .as_ref()
            .and_then(|stamps| stamps.first())
            .map(|(_, stamp)| *stamp)
            .ok_or_else(stale)?;
        let old_code = edit.old_code.clone();
        let new_code = edit.new_code.clone();
        let range = edit.range;
        let file_hash = edit.file_hash.clone();
        let root = edit.root.clone();
        let result = self.database.edit_checked_code_frame(
            &self.project_key,
            edit.revision,
            &old_code,
            &new_code,
            || {
                let stamp = file_stamp(&root, &old_code.path)
                    .map_err(|error| WorkspaceError::Validation(error.to_string()))?;
                if stamp != expected_stamp {
                    return Err(WorkspaceError::Validation(
                        "源码或文件已变化，请重新核对代码框。".into(),
                    ));
                }
                let bytes = read_regular_bytes(&root, &old_code.path, MAX_TEXT_BYTES)
                    .map_err(|error| WorkspaceError::Validation(error.to_string()))?;
                if file_hash.strip_prefix("sha256:") != Some(sha256_hex(&bytes).as_str()) {
                    return Err(WorkspaceError::Validation(
                        "源码或文件已变化，请重新核对代码框。".into(),
                    ));
                }
                let text = selection::block_text(&bytes)
                    .map_err(|error| WorkspaceError::Validation(error.to_string()))?;
                if !selection::matches(&text, &old_code) || !selection::matches(&text, &new_code) {
                    return Err(WorkspaceError::Validation(
                        "源码或选区已变化，请重新核对代码框。".into(),
                    ));
                }
                if build_code_frame(&old_code, &text, &range)
                    .map_err(|error| WorkspaceError::Validation(error.to_string()))?
                    != new_code
                {
                    return Err(WorkspaceError::Validation(
                        "源码或选区已变化，请重新核对代码框。".into(),
                    ));
                }
                Ok(())
            },
        )?;

        let file = &mut self.registry.file;
        for block in edit.code_blocks {
            if let Some(slot) = file.code_blocks.iter_mut().find(|item| item.id == block.id) {
                *slot = block;
            }
        }
        file.code_blocks.sort_by(compare_code_blocks);
        for link in edit.links {
            if let Some(slot) = file.links.iter_mut().find(|item| item.id == link.id) {
                *slot = link;
            }
        }
        file.links.sort_by(compare_links);
        let old_owner = FrameOwner::code(&old_code);
        let new_owner = FrameOwner::code(&new_code);
        if old_owner != new_owner {
            for set in &mut file.frame_ports {
                if set.owner == old_owner {
                    set.owner = new_owner.clone();
                }
            }
        }
        super::ports::prune_file_ports(file);
        drop(guard);
        Ok(self.finish_mutation(result.state))
    }
}
