use super::*;
use heron_store::workcopy::snapshot::research_copy::checkpoint;
use std::path::Path;

pub enum BlockTarget<'a> {
    Paper(&'a str),
    Code(&'a str),
}

enum WireAction<'a> {
    Disconnect,
    Unpair,
    Rewire(BlockTarget<'a>),
}

#[derive(Debug)]
enum OriginalAnchor {
    ExplicitBlock,
    Wire,
    Parameter,
}

#[derive(Debug)]
pub(super) struct WireEdit {
    pub(super) original: Link,
    pub(super) area: PageArea,
    pub(super) file_hash: String,
    data: PathBuf,
    checkpoint_revision: u64,
    replacement: Option<Link>,
    detached: Option<CodeBlock>,
    binding: Option<PortBinding>,
    keep_on_paper: bool,
    anchor: OriginalAnchor,
    check_target: bool,
}

fn region_tone(region: &Region) -> u8 {
    region.color.unwrap_or_else(|| {
        let hash = region.id.encode_utf16().fold(0i32, |hash, unit| {
            hash.wrapping_mul(31).wrapping_add(unit as i32)
        });
        (hash.unsigned_abs() % 8) as u8
    })
}

fn check_parameter(text: &str, code: &CodeAnchor) -> Result<(), AppError> {
    if code.start == code.end && code.start_column.is_some() {
        let line = selection::lines(text, code.start, code.end).ok_or_else(stale)?;
        if code.is_inline_anchor(line.encode_utf16().count()) {
            return Err(AppError::Validation("参数配对不能通过块连线修改。".into()));
        }
    }
    Ok(())
}

impl WireEdit {
    pub(super) fn verify(&self, root: &Path, text: &str) -> Result<(), AppError> {
        match self.anchor {
            OriginalAnchor::ExplicitBlock => {}
            OriginalAnchor::Wire => check_parameter(text, &self.original.code)?,
            OriginalAnchor::Parameter => {
                selection::verify_parameter_range(text, &self.original.code)?
            }
        }
        if let Some(link) = &self.replacement {
            if !selection::matches(text, &link.code) {
                return Err(stale());
            }
            if self.check_target {
                check_parameter(text, &link.code)?;
            }
        }
        if checkpoint::protects_link(root, &self.data.canonicalize()?, &self.original.id)
            .map_err(AppError::Validation)?
        {
            return Err(AppError::Validation(
                "研究断点仍引用这条关联，已保留原连线。".into(),
            ));
        }
        Ok(())
    }
}

impl ProjectSession {
    pub fn plan_disconnect(
        &self,
        link_id: &str,
        detached_id: String,
        keep_on_paper: bool,
        file_hash: &str,
    ) -> Result<BlockEdit, AppError> {
        self.plan_wire_edit(
            link_id,
            WireAction::Disconnect,
            detached_id,
            keep_on_paper,
            None,
            file_hash,
        )
    }

    pub fn plan_unpair(
        &self,
        link_id: &str,
        detached_id: String,
        keep_on_paper: bool,
        file_hash: &str,
    ) -> Result<BlockEdit, AppError> {
        self.plan_wire_edit(
            link_id,
            WireAction::Unpair,
            detached_id,
            keep_on_paper,
            None,
            file_hash,
        )
    }

    pub fn plan_rewire(
        &self,
        link_id: &str,
        target: BlockTarget<'_>,
        detached_id: String,
        file_hash: &str,
    ) -> Result<BlockEdit, AppError> {
        self.plan_wire_edit(
            link_id,
            WireAction::Rewire(target),
            detached_id,
            false,
            None,
            file_hash,
        )
    }

    pub fn plan_rewire_with_ports(
        &self,
        link_id: &str,
        target: BlockTarget<'_>,
        detached_id: String,
        paper_port: Option<String>,
        code_port: Option<String>,
        file_hash: &str,
    ) -> Result<BlockEdit, AppError> {
        self.plan_wire_edit(
            link_id,
            WireAction::Rewire(target),
            detached_id,
            false,
            Some(PortBinding {
                link_id: link_id.to_string(),
                paper_port,
                code_port,
            }),
            file_hash,
        )
    }

    fn wire_region(&self, id: &str) -> Result<&Region, AppError> {
        self.registry
            .file
            .regions
            .iter()
            .find(|region| region.id == id && !region.muted && region.review == Review::Confirmed)
            .ok_or_else(stale)
    }

    fn replacement_link(
        &self,
        original: &Link,
        area: &PageArea,
        target: BlockTarget<'_>,
    ) -> Result<Link, AppError> {
        let mut link = original.clone();
        match target {
            BlockTarget::Paper(id) => {
                let region = self.wire_region(id)?;
                let other = region.theory.area.as_ref().ok_or_else(stale)?;
                if region.theory.path != original.theory.path
                    || area.page != other.page
                    || area.digest != other.digest
                {
                    return Err(stale());
                }
                link.region_id = Some(id.to_owned());
                link.theory.heading.clone_from(&region.theory.heading);
                link.theory.quote.clone_from(&region.theory.start);
            }
            BlockTarget::Code(id) => {
                let code = self.code_endpoint(id)?;
                if code.path != original.code.path {
                    return Err(stale());
                }
                link.code = code.clone();
            }
        }
        if self.registry.file.links.iter().any(|item| {
            item.role == Role::Implements
                && item.region_id == link.region_id
                && same_code_block(&item.code, &link.code)
        }) {
            return Err(AppError::Validation("这两个块已经连上了。".into()));
        }
        link.source = Source::User;
        link.validate().map_err(AppError::Validation)?;
        Ok(link)
    }

    fn plan_wire_edit(
        &self,
        link_id: &str,
        action: WireAction<'_>,
        detached_id: String,
        keep_on_paper: bool,
        binding: Option<PortBinding>,
        file_hash: &str,
    ) -> Result<BlockEdit, AppError> {
        let file = &self.registry.file;
        let original = file
            .links
            .iter()
            .find(|link| {
                link.id == link_id
                    && !link.muted
                    && link.review == Review::Confirmed
                    && link.role == Role::Implements
            })
            .ok_or_else(stale)?;
        let region = self.wire_region(original.region_id.as_deref().ok_or_else(stale)?)?;
        let area = region.theory.area.as_ref().ok_or_else(stale)?;
        if region.theory.path != original.theory.path
            || region.theory.start != original.theory.quote
            || region.theory.heading != original.theory.heading
        {
            return Err(stale());
        }
        let keys = [
            format!("pdf-link-note:{link_id}"),
            format!("link-note:{link_id}"),
        ];
        let mut protected = !original.note.is_empty()
            || file
                .evidence
                .iter()
                .any(|item| item.link_id.as_deref() == Some(link_id));
        for position in &self.margin_positions {
            if keys.contains(&position.note_key) {
                if position.document_path != original.theory.path {
                    return Err(stale());
                }
                protected = true;
            }
        }
        if protected && !keep_on_paper {
            return Err(AppError::Validation(
                "关联有批注、位置或证据，请先选择保留在原文。".into(),
            ));
        }
        let independent = |code: &CodeAnchor| {
            file.code_blocks
                .iter()
                .any(|block| same_code_block(&block.code, code))
        };
        let has_block = independent(&original.code);
        let possible_parameter = |link: &Link, independent: bool| {
            link.code.symbol.is_some() || link.id.starts_with("lnk_gpui_") || !independent
        };
        let anchor = match (
            matches!(action, WireAction::Unpair),
            possible_parameter(original, has_block),
        ) {
            (true, true) => OriginalAnchor::Parameter,
            (true, false) => return Err(stale()),
            (false, true) => OriginalAnchor::Wire,
            (false, false) => OriginalAnchor::ExplicitBlock,
        };
        let moves_code = !matches!(action, WireAction::Rewire(BlockTarget::Paper(_)));
        let replacement = match action {
            WireAction::Rewire(target) => Some(self.replacement_link(original, area, target)?),
            WireAction::Disconnect | WireAction::Unpair => None,
        };
        if let Some(binding) = &binding {
            let link = replacement.as_ref().ok_or_else(stale)?;
            ports::validate_port_selection(
                file,
                link,
                binding.paper_port.as_deref(),
                binding.code_port.as_deref(),
            )?;
        }
        let detached = if moves_code
            && !has_block
            && !file
                .links
                .iter()
                .any(|link| link.id != link_id && same_code_block(&link.code, &original.code))
        {
            if file.code_blocks.iter().any(|block| block.id == detached_id)
                || file.links.iter().any(|link| link.id == detached_id)
                || file.regions.iter().any(|region| region.id == detached_id)
            {
                return Err(AppError::Validation("代码块标识已存在。".into()));
            }
            let block = CodeBlock {
                id: detached_id,
                code: original.code.clone(),
                color: region_tone(region),
            };
            block.validate().map_err(AppError::Validation)?;
            Some(block)
        } else {
            None
        };
        self.plan_block_edit(Action::Wire(Box::new(WireEdit {
            original: original.clone(),
            area: area.clone(),
            file_hash: file_hash.to_owned(),
            data: self.data_dir.clone(),
            checkpoint_revision: *self.checkpoint_revision.try_lock().map_err(|_| stale())?,
            anchor,
            check_target: moves_code
                && replacement
                    .as_ref()
                    .is_some_and(|link| possible_parameter(link, independent(&link.code))),
            replacement,
            detached,
            binding,
            keep_on_paper,
        })))
    }

    pub(super) fn commit_wire_edit(&mut self, edit: WireEdit) -> Result<ProjectState, AppError> {
        let checkpoints = self.checkpoint_revision.clone();
        let guard = checkpoints.try_lock().map_err(|_| stale())?;
        if *guard != edit.checkpoint_revision {
            return Err(stale());
        }
        if let Some(replacement) = edit.replacement {
            if let Some(binding) = edit.binding {
                let (state, custom) = self.database.rewire_link_with_ports(
                    &self.project_key,
                    self.state.registry_revision,
                    &replacement,
                    edit.detached.as_ref(),
                    binding.paper_port.as_deref(),
                    binding.code_port.as_deref(),
                    || Ok(()),
                )?;
                let file = &mut self.registry.file;
                upsert_sorted(&mut file.links, replacement, |item| &item.id, compare_links);
                if let Some(block) = edit.detached {
                    upsert_sorted(
                        &mut file.code_blocks,
                        block,
                        |item| &item.id,
                        compare_code_blocks,
                    );
                }
                file.frame_ports = custom.frame_ports;
                file.port_bindings = custom.port_bindings;
                return Ok(self.finish_mutation(state));
            }
            return self.rewire_link(replacement, edit.detached);
        }
        let result = self.database.disconnect_blocks(
            &self.project_key,
            self.state.registry_revision,
            &edit.original,
            edit.detached.as_ref(),
            edit.keep_on_paper,
        )?;
        let file = &mut self.registry.file;
        file.links.retain(|link| link.id != edit.original.id);
        if let Some(block) = edit.detached {
            insert_sorted(&mut file.code_blocks, block, compare_code_blocks);
        }
        if let Some(region) = file
            .regions
            .iter_mut()
            .find(|region| region.id == result.region.id)
        {
            *region = result.region;
        }
        if !result.evidence.is_empty() {
            let mut changed: std::collections::HashMap<_, _> = result
                .evidence
                .into_iter()
                .map(|item| (item.id.clone(), item))
                .collect();
            for item in &mut file.evidence {
                if let Some(updated) = changed.remove(&item.id) {
                    *item = updated;
                }
            }
        }
        if !result.renamed.is_empty() {
            for (old, new) in result.renamed {
                if let Some(position) = self.margin_positions.iter_mut().find(|position| {
                    position.document_path == new.document_path && position.note_key == old
                }) {
                    *position = new;
                }
            }
            self.margin_positions.sort_by(|left, right| {
                left.document_path
                    .cmp(&right.document_path)
                    .then_with(|| left.note_key.cmp(&right.note_key))
            });
        }
        file.frame_ports = result.custom_ports.frame_ports;
        file.port_bindings = result.custom_ports.port_bindings;
        Ok(self.finish_mutation(result.state))
    }
}
