use super::pdf_area::{checked_pdf_stamp, file_stamp};
use super::{
    compare_code_blocks, compare_links, insert_sorted, upsert_sorted, AppError, CodeBlock, Link,
    ProjectSession, ProjectState, Region,
};
use crate::{snapshots::read_regular_bytes, CodeAnchor, MAX_TEXT_BYTES};
use heron_domain::links::{PageArea, PortBinding, Review, Role, Source, TheoryAnchor};
use heron_store::sha256_hex;
use std::path::PathBuf;
use std::time::SystemTime;

mod paper;
mod ports;
mod resize;
mod reviewed;
pub(super) mod selection;
mod wire;
pub use paper::{PaperBlockReceipt, PaperBlockWrite};
pub(super) use ports::prune_file_ports;
pub use ports::FramePortReceipt;
pub use resize::{CodeFrameEdit, CodeFramePreview, CodeFrameRange};
pub use wire::BlockTarget;

pub fn same_code_block(left: &CodeAnchor, right: &CodeAnchor) -> bool {
    left.start == right.start
        && left.end == right.end
        && left.start_column == right.start_column
        && left.end_column == right.end_column
        && left.path == right.path
        && left.hash == right.hash
}

#[derive(Debug)]
struct QuickLink {
    link: Link,
    file_hash: String,
}

#[derive(Debug)]
enum Action {
    Wire(Box<wire::WireEdit>),
    Paper(Region, Option<Box<QuickLink>>),
    Code(CodeBlock, String),
    Connect {
        area: PageArea,
        code_id: Option<String>,
        file_hash: String,
        link: Link,
        binding: Option<PortBinding>,
    },
}

#[derive(Debug)]
pub struct BlockEdit {
    root: PathBuf,
    generation: u64,
    revision: u64,
    action: Action,
    parameters: Vec<(Region, Link)>,
    verified: Option<Vec<(String, (u64, SystemTime))>>,
}

fn stale() -> AppError {
    AppError::Validation("项目、文件或块已变化，请重新选择。".into())
}

impl BlockEdit {
    pub fn verify(&mut self) -> Result<(), AppError> {
        self.verified = None;
        let (paper, source) = match &self.action {
            Action::Wire(edit) => (
                Some((&edit.original.theory.path, &edit.area)),
                Some((&edit.original.code, &edit.file_hash)),
            ),
            Action::Paper(region, quick) => (
                Some((
                    &region.theory.path,
                    region.theory.area.as_ref().ok_or_else(stale)?,
                )),
                quick
                    .as_ref()
                    .map(|item| (&item.link.code, &item.file_hash)),
            ),
            Action::Code(block, file_hash) => (None, Some((&block.code, file_hash))),
            Action::Connect {
                area,
                file_hash,
                link,
                ..
            } => (
                Some((&link.theory.path, area)),
                Some((&link.code, file_hash)),
            ),
        };
        let mut stamps = Vec::new();
        if let Some((path, area)) = paper {
            stamps.push((
                path.clone(),
                checked_pdf_stamp(&self.root, path, &area.digest)?,
            ));
        }
        if let Some((code, file_hash)) = source {
            let stamp = file_stamp(&self.root, &code.path)?;
            let bytes = read_regular_bytes(&self.root, &code.path, MAX_TEXT_BYTES)?;
            if file_hash.strip_prefix("sha256:") != Some(sha256_hex(&bytes).as_str()) {
                return Err(stale());
            }
            let text = selection::block_text(&bytes)?;
            if let Action::Wire(edit) = &self.action {
                edit.verify(&self.root, &text)?;
            }
            if matches!(
                &self.action,
                Action::Paper(_, Some(_)) | Action::Connect { code_id: None, .. }
            ) {
                selection::verify_quick_range(&text, code)?;
            }
            for (_, pair) in &self.parameters {
                selection::verify_quick_range(&text, &pair.code)?;
                if !selection::matches(&text, &pair.code) {
                    return Err(stale());
                }
            }
            if !selection::matches(&text, code) || file_stamp(&self.root, &code.path)? != stamp {
                return Err(stale());
            }
            stamps.push((code.path.clone(), stamp));
        }
        self.verified = Some(stamps);
        Ok(())
    }
}

impl ProjectSession {
    fn plan_block_edit(&self, action: Action) -> Result<BlockEdit, AppError> {
        if self.lock.is_none() {
            return Err(stale());
        }
        Ok(BlockEdit {
            root: self.root.clone(),
            generation: self.generation,
            revision: self.state.registry_revision,
            action,
            parameters: Vec::new(),
            verified: None,
        })
    }

    fn plan_paper(
        &self,
        region: Region,
        quick: Option<Box<QuickLink>>,
    ) -> Result<BlockEdit, AppError> {
        region.validate().map_err(AppError::Validation)?;
        let theory = &region.theory;
        let area = theory.area.as_ref().ok_or_else(stale)?;
        let bytes =
            serde_json::to_vec(area).map_err(|error| AppError::Validation(error.to_string()))?;
        if region.source != Source::User
            || region.review != Review::Confirmed
            || region.muted
            || !theory.start.text.is_empty()
            || theory.start != theory.end
            || theory.start.hash.strip_prefix("sha256:") != Some(sha256_hex(&bytes).as_str())
        {
            return Err(AppError::Validation("请重新框选原文。".into()));
        }
        if quick.is_none()
            && self.registry.file.regions.iter().any(|existing| {
                existing.theory.path == theory.path && existing.theory.area == theory.area
            })
        {
            return Err(AppError::Validation("这里已有原文框。".into()));
        }
        self.plan_block_edit(Action::Paper(region, quick))
    }

    pub fn plan_pdf_block(&self, region: Region) -> Result<BlockEdit, AppError> {
        self.plan_paper(region, None)
    }

    pub fn plan_region_link(
        &self,
        region: Region,
        link: Link,
        file_hash: &str,
    ) -> Result<BlockEdit, AppError> {
        link.validate().map_err(AppError::Validation)?;
        if link.region_id.as_deref() != Some(region.id.as_str())
            || link.theory.path != region.theory.path
            || link.theory.quote != region.theory.start
            || link.theory.heading != region.theory.heading
            || link.source != Source::User
            || link.review != Review::Confirmed
            || link.muted
        {
            return Err(stale());
        }
        self.plan_paper(
            region,
            Some(Box::new(QuickLink {
                link,
                file_hash: file_hash.to_owned(),
            })),
        )
    }

    pub fn plan_code_block(
        &self,
        block: CodeBlock,
        file_hash: &str,
    ) -> Result<BlockEdit, AppError> {
        block.validate().map_err(AppError::Validation)?;
        let file = &self.registry.file;
        if file
            .code_blocks
            .iter()
            .map(|other| &other.code)
            .chain(file.links.iter().map(|link| &link.code))
            .any(|code| same_code_block(code, &block.code))
        {
            return Err(AppError::Validation(
                "这里已有代码块，可以从边缘圆点拖出连线。".into(),
            ));
        }
        self.plan_block_edit(Action::Code(block, file_hash.to_owned()))
    }

    fn code_endpoint(&self, code_id: &str) -> Result<&CodeAnchor, AppError> {
        let file = &self.registry.file;
        file.code_blocks
            .iter()
            .find(|block| block.id == code_id)
            .map(|block| &block.code)
            .or_else(|| {
                file.links
                    .iter()
                    .find(|link| link.id == code_id && !link.muted)
                    .map(|link| &link.code)
            })
            .ok_or_else(stale)
    }

    /// Attach a locally accepted source range to an existing paper box.
    /// As with a quick link, both files and the exact excerpt must still
    /// match during verification. The original box and its notes stay intact.
    pub fn plan_source_link(&self, link: Link, file_hash: &str) -> Result<BlockEdit, AppError> {
        self.source_link_edit(link, file_hash, false)
    }

    fn source_link_edit(
        &self,
        link: Link,
        file_hash: &str,
        adding_parameters: bool,
    ) -> Result<BlockEdit, AppError> {
        link.validate().map_err(AppError::Validation)?;
        let file = &self.registry.file;
        let region = file
            .regions
            .iter()
            .find(|r| Some(&r.id) == link.region_id.as_ref() && !r.muted)
            .ok_or_else(stale)?;
        if link.theory.path != region.theory.path
            || link.theory.quote != region.theory.start
            || link.theory.heading != region.theory.heading
            || link.role != Role::Implements
            || link.source != Source::User
            || link.review != Review::Confirmed
            || link.muted
        {
            return Err(stale());
        }
        if !adding_parameters
            && file.links.iter().any(|other| {
                other.region_id == link.region_id
                && other.role == link.role
                // A manually selected function can omit indentation. An
                // identical trimmed range counts as the same full-line citation.
                && other.code.path == link.code.path
                && other.code.start == link.code.start
                && other.code.end == link.code.end
                && other.code.hash == link.code.hash
            })
        {
            return Err(AppError::Validation("这两个块已经连上了。".into()));
        }
        self.plan_block_edit(Action::Connect {
            area: region.theory.area.clone().ok_or_else(stale)?,
            code_id: None,
            file_hash: file_hash.to_owned(),
            link,
            binding: None,
        })
    }

    pub fn plan_block_link(
        &self,
        region_id: &str,
        code_id: &str,
        link_id: String,
        file_hash: &str,
    ) -> Result<BlockEdit, AppError> {
        self.plan_block_link_with_ports(region_id, code_id, link_id, None, None, file_hash)
    }

    pub fn plan_block_link_with_ports(
        &self,
        region_id: &str,
        code_id: &str,
        link_id: String,
        paper_port: Option<String>,
        code_port: Option<String>,
        file_hash: &str,
    ) -> Result<BlockEdit, AppError> {
        let file = &self.registry.file;
        let region = file
            .regions
            .iter()
            .find(|item| item.id == region_id && !item.muted)
            .ok_or_else(stale)?;
        let area = region.theory.area.as_ref().ok_or_else(stale)?;
        let code = self.code_endpoint(code_id)?;
        if file.links.iter().any(|link| {
            link.region_id.as_deref() == Some(region_id)
                && link.role == Role::Implements
                && same_code_block(&link.code, code)
        }) {
            return Err(AppError::Validation("这两个块已经连上了。".into()));
        }
        let link = Link {
            id: link_id,
            region_id: Some(region.id.clone()),
            role: Role::Implements,
            theory: TheoryAnchor {
                path: region.theory.path.clone(),
                heading: region.theory.heading.clone(),
                quote: region.theory.start.clone(),
            },
            code: code.clone(),
            note: String::new(),
            source: Source::User,
            review: Review::Confirmed,
            muted: false,
            created_at: String::new(),
            updated_at: String::new(),
        };
        link.validate().map_err(AppError::Validation)?;
        let binding = ports::link_binding(file, &link, paper_port, code_port)?;
        self.plan_block_edit(Action::Connect {
            area: area.clone(),
            code_id: Some(code_id.to_owned()),
            file_hash: file_hash.to_owned(),
            link,
            binding,
        })
    }

    pub fn commit_block_edit(&mut self, edit: BlockEdit) -> Result<ProjectState, AppError> {
        self.accept_generation(edit.generation)?;
        if self.lock.is_none() || self.state.registry_revision != edit.revision {
            return Err(stale());
        }
        if !edit.parameters.is_empty() {
            let receipt = self.prepare_pdf_block_write(edit)?.run()?;
            return self.finish_pdf_block_write(receipt);
        }
        for (path, stamp) in edit.verified.ok_or_else(stale)? {
            if file_stamp(&self.root, &path)? != stamp {
                return Err(stale());
            }
        }
        let file = &mut self.registry.file;
        let state = match edit.action {
            Action::Wire(edit) => return self.commit_wire_edit(*edit),
            Action::Paper(region, quick) => {
                return self.insert_paper_block(region, quick.map(|item| item.link));
            }
            Action::Code(block, _) => {
                let state =
                    self.database
                        .create_code_block(&self.project_key, edit.revision, &block)?;
                insert_sorted(&mut file.code_blocks, block, compare_code_blocks);
                state
            }
            Action::Connect {
                area,
                code_id,
                link,
                binding,
                ..
            } => {
                let paper_port = binding
                    .as_ref()
                    .and_then(|binding| binding.paper_port.as_deref());
                let code_port = binding
                    .as_ref()
                    .and_then(|binding| binding.code_port.as_deref());
                let (state, custom) = self.database.connect_checked_blocks_with_ports(
                    &self.project_key,
                    edit.revision,
                    &area,
                    code_id.as_deref(),
                    &link,
                    paper_port,
                    code_port,
                    || Ok(()),
                )?;
                insert_sorted(&mut file.links, link, compare_links);
                file.frame_ports = custom.frame_ports;
                file.port_bindings = custom.port_bindings;
                state
            }
        };
        Ok(self.finish_mutation(state))
    }
}
