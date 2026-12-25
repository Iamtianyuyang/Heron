use super::{
    file_stamp, recapture, AppError, PageArea, PdfAreaEdit, ProjectSession, ProjectState, Region,
};
use crate::session::registry_write::RegistryWrite;
use heron_domain::links::{compare_links, compare_regions, Link};
use heron_store::WorkspaceError;
use std::path::PathBuf;
use std::time::SystemTime;

#[must_use]
pub struct PdfAreaWrite {
    target: RegistryWrite,
    root: PathBuf,
    path: String,
    stamp: (u64, SystemTime),
    updates: Vec<(usize, Region, PageArea)>,
}

#[must_use]
pub struct PdfAreaReceipt {
    target: RegistryWrite,
    state: ProjectState,
    regions: Vec<(usize, Region)>,
    links: Vec<Link>,
}

impl PdfAreaWrite {
    pub fn run(
        self,
        mut capture: impl FnMut(&PageArea) -> Option<String>,
    ) -> Result<PdfAreaReceipt, AppError> {
        let mut indices = Vec::with_capacity(self.updates.len());
        let mut regions = Vec::with_capacity(self.updates.len());
        for (index, mut region, area) in self.updates {
            recapture(&mut region, area, &mut capture)?;
            indices.push(index);
            regions.push(region);
        }
        let target = self.target;
        let (state, links) = target.database.edit_checked_pdf_areas(
            &target.key,
            target.revision,
            &regions,
            || {
                target.check_live()?;
                let stamp = file_stamp(&self.root, &self.path)
                    .map_err(|error| WorkspaceError::Validation(error.to_string()))?;
                if stamp != self.stamp {
                    return Err(WorkspaceError::Validation(
                        "论文已变化，请重新打开核对。".into(),
                    ));
                }
                Ok(())
            },
        )?;
        Ok(PdfAreaReceipt {
            target,
            state,
            regions: indices.into_iter().zip(regions).collect(),
            links: links.into_values().collect(),
        })
    }
}

impl ProjectSession {
    pub(super) fn validate_pdf_area_plan(&self, plan: &PdfAreaEdit) -> Result<(), AppError> {
        self.accept_generation(plan.generation)?;
        if self.lock.is_none() || self.state.registry_revision != plan.revision {
            return Err(AppError::Validation("项目已变化，请重新选择。".into()));
        }
        Ok(())
    }

    pub fn prepare_pdf_area_write(
        &self,
        plan: &PdfAreaEdit,
        next: &PageArea,
    ) -> Result<PdfAreaWrite, AppError> {
        self.validate_pdf_area_plan(plan)?;
        let stamp = plan
            .stamp
            .ok_or_else(|| AppError::Validation("请先核对论文。".into()))?;
        let mut preview = plan.preview(next)?;
        let mut updates = Vec::with_capacity(preview.len());
        for member in &plan.family[..preview.len()] {
            let region = self
                .registry
                .file
                .regions
                .get(member.index)
                .filter(|current| {
                    current.id == member.id && current.theory.area.as_ref() == Some(&member.area)
                })
                .ok_or_else(|| AppError::Validation("框已变化，请重新选择。".into()))?;
            let area = preview
                .remove(&member.id)
                .ok_or_else(|| AppError::Validation("框已变化，请重新选择。".into()))?;
            updates.push((member.index, region.clone(), area));
        }
        Ok(PdfAreaWrite {
            target: RegistryWrite::new(self)?,
            root: plan.root.clone(),
            path: plan.path.clone(),
            stamp,
            updates,
        })
    }

    pub fn finish_pdf_area_write(
        &mut self,
        receipt: PdfAreaReceipt,
    ) -> Result<ProjectState, AppError> {
        receipt.target.check_receipt(self)?;
        let file = &mut self.registry.file;
        let mut replacements = Vec::with_capacity(receipt.links.len());
        for link in receipt.links {
            let index = file
                .links
                .binary_search_by(|item| compare_links(item, &link))
                .map_err(|_| AppError::Validation("关联已变化，请重新载入核对。".into()))?;
            replacements.push((index, link));
        }
        let mut from = file.regions.len();
        let mut to = 0;
        for (index, region) in &receipt.regions {
            let old = file
                .regions
                .get(*index)
                .filter(|item| item.id == region.id)
                .ok_or_else(|| AppError::Validation("框已变化，请重新载入核对。".into()))?;
            if !compare_regions(old, region).is_eq() {
                let position = file
                    .regions
                    .partition_point(|item| compare_regions(item, region).is_lt());
                from = from.min(*index).min(position);
                to = to.max(*index + 1).max(position);
            }
        }
        for (index, region) in receipt.regions {
            file.regions[index] = region;
        }
        if from < to {
            file.regions[from..to].sort_unstable_by(compare_regions);
        }
        for (index, link) in replacements {
            file.links[index] = link;
        }
        Ok(self.finish_mutation(receipt.state))
    }
}
