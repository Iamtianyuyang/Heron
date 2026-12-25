use super::{AppError, ProjectSession, ProjectState, Region};
use crate::snapshots::{read_regular_bytes, resolve_regular_file};
use heron_domain::links::{PageArea, QuoteAnchor};
use heron_store::sha256_hex;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

mod geometry;
mod write;
pub use write::{PdfAreaReceipt, PdfAreaWrite};

#[derive(Clone, Debug)]
pub struct PdfAreaEdit {
    generation: u64,
    revision: u64,
    root: PathBuf,
    path: String,
    stamp: Option<(u64, SystemTime)>,
    parent: Option<PageArea>,
    direct_count: usize,
    family: Vec<geometry::Member>,
}

pub(super) fn file_stamp(root: &Path, path: &str) -> Result<(u64, SystemTime), AppError> {
    let (_, metadata) = resolve_regular_file(root, path)?;
    let modified = metadata
        .modified()
        .map_err(|error| AppError::Io(error.to_string()))?;
    Ok((metadata.len(), modified))
}

pub(super) fn checked_pdf_stamp(
    root: &Path,
    path: &str,
    digest: &str,
) -> Result<(u64, SystemTime), AppError> {
    let stamp = file_stamp(root, path)?;
    let bytes = read_regular_bytes(root, path, 128 * 1024 * 1024)?;
    if !sha256_hex(&bytes).eq_ignore_ascii_case(digest) || file_stamp(root, path)? != stamp {
        return Err(AppError::Validation("论文已更换，请重新打开核对。".into()));
    }
    Ok(stamp)
}

impl PdfAreaEdit {
    fn checked_stamp(&self) -> Result<(u64, SystemTime), AppError> {
        checked_pdf_stamp(&self.root, &self.path, &self.family[0].area.digest)
    }

    pub fn verify_pdf(&mut self) -> Result<(), AppError> {
        self.stamp = None;
        self.stamp = Some(self.checked_stamp()?);
        Ok(())
    }
}

fn recapture(
    region: &mut Region,
    area: PageArea,
    capture: &mut impl FnMut(&PageArea) -> Option<String>,
) -> Result<(), AppError> {
    let theory = &mut region.theory;
    let quote = |text: String, hash: String| QuoteAnchor {
        text,
        hash: format!("sha256:{hash}"),
        prefix: String::new(),
        suffix: String::new(),
        ordinal: 1,
    };
    if theory.start.text.is_empty() && theory.end.text.is_empty() {
        let bytes =
            serde_json::to_vec(&area).map_err(|error| AppError::Validation(error.to_string()))?;
        theory.start = quote(String::new(), sha256_hex(&bytes));
        theory.end = theory.start.clone();
    } else {
        let selected = capture(&area)
            .filter(|text| !text.trim().is_empty() && !text.contains('\0'))
            .ok_or_else(|| {
                AppError::Validation("无法可靠读取新框内的文字，已保留原选文。".into())
            })?;
        let selected = selected.trim().replace("\r\n", "\n").replace('\r', "\n");
        let edge = |text: String| quote(text.clone(), sha256_hex(text.trim().as_bytes()));
        theory.start = edge(selected.chars().take(60).collect());
        theory.end = edge(
            selected
                .chars()
                .skip(selected.chars().count().saturating_sub(60))
                .collect(),
        );
    }
    theory.area = Some(area);
    Ok(())
}

impl ProjectSession {
    pub fn commit_pdf_area_edit(
        &mut self,
        plan: &PdfAreaEdit,
        next: &PageArea,
    ) -> Result<ProjectState, AppError> {
        self.commit_pdf_area_edit_with_text(plan, next, |_| None)
    }

    pub fn commit_pdf_area_edit_with_text(
        &mut self,
        plan: &PdfAreaEdit,
        next: &PageArea,
        capture: impl FnMut(&PageArea) -> Option<String>,
    ) -> Result<ProjectState, AppError> {
        if *next == plan.family[0].area {
            self.validate_pdf_area_plan(plan)?;
            return Ok(self.state.clone());
        }
        let mut verified;
        let plan = if plan.stamp.is_some() {
            plan
        } else {
            self.validate_pdf_area_plan(plan)?;
            verified = plan.clone();
            verified.verify_pdf()?;
            &verified
        };
        let receipt = self.prepare_pdf_area_write(plan, next)?.run(capture)?;
        self.finish_pdf_area_write(receipt)
    }
}
