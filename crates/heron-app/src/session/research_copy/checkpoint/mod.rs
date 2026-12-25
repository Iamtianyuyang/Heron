use super::{snapshot, AppError, ProjectSession, ResearchCopyContext};
use crate::files::MAX_TEXT_BYTES;
use crate::session::blocks::selection::block_text;
use crate::snapshots::read_regular_bytes;
pub use checkpoint::ResearchCheckpoint;
use heron_domain::links::{CodeAnchor, LinksFile, PageArea, Review};
use heron_store::sha256_hex;
use heron_store::workcopy::snapshot::research_copy::checkpoint;

mod range;

const MAX_PAPER_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct CheckpointInput {
    pub paper: String,
    pub page: u32,
    pub link_id: String,
    pub path: String,
    pub file_hash: String,
    pub reason: String,
    pub next: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckpointLocation {
    Located { start: u32, end: u32 },
    Ambiguous,
    Changed,
    Unavailable,
    Stale,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckpointResume {
    pub checkpoint: ResearchCheckpoint,
    pub location: CheckpointLocation,
    pub file_hash: Option<String>,
}

impl ProjectSession {
    pub fn has_research_checkpoint(&self) -> Result<bool, AppError> {
        let context = self.research_copy_context()?;
        context.check_session()?;
        checkpoint::has_checkpoint(self.root(), context.snapshot.data_dir())
            .map_err(AppError::Validation)
    }
}

fn field(value: &str) -> Result<String, AppError> {
    let text = value.trim();
    if text.is_empty() || text.len() > 4096 || text.contains('\0') {
        return Err(AppError::Validation(
            "理由和下一步不能为空，各限 4096 字节。".into(),
        ));
    }
    Ok(text.to_owned())
}

struct Target<'a> {
    link_id: &'a str,
    paper: &'a str,
    region_id: &'a str,
    area: &'a PageArea,
    code: &'a CodeAnchor,
}

impl<'a> Target<'a> {
    fn find(
        file: &'a LinksFile,
        link_id: &str,
        paper: &str,
        page: u32,
        path: &str,
    ) -> Option<Self> {
        let link = file.links.iter().find(|link| {
            link.id == link_id
                && !link.muted
                && link.review == Review::Confirmed
                && link.theory.path == paper
                && link.code.path == path
        })?;
        let region_id = link.region_id.as_deref()?;
        let region = file.regions.iter().find(|region| {
            region.id == region_id
                && !region.muted
                && region.review == Review::Confirmed
                && region.theory.path == paper
        })?;
        let area = region
            .theory
            .area
            .as_ref()
            .filter(|area| area.page == page)?;
        Some(Self {
            link_id: &link.id,
            paper: &region.theory.path,
            region_id,
            area,
            code: &link.code,
        })
    }

    fn fingerprint(&self, start: u32, end: u32) -> Result<String, AppError> {
        let bytes = serde_json::to_vec(&(
            self.link_id,
            self.region_id,
            self.paper,
            self.area.page,
            &self.area.digest,
            self.code,
            start,
            end,
        ))
        .map_err(|error| AppError::Validation(error.to_string()))?;
        Ok(format!("v2:{}", sha256_hex(&bytes)))
    }

    fn matches(&self, record: &ResearchCheckpoint, context: &ResearchCopyContext) -> bool {
        if self.link_id != record.link_id
            || self.region_id != record.region_id
            || self.paper != record.paper
            || self.area.page != record.page
            || !self.area.digest.eq_ignore_ascii_case(&record.digest)
            || self.code.path != record.path
        {
            return false;
        }
        if record.anchor_hash.starts_with("v2:") {
            return self
                .fingerprint(record.start, record.end)
                .is_ok_and(|hash| hash == record.anchor_hash);
        }
        let legacy = |area: &PageArea| {
            serde_json::to_vec(&(self.region_id, area, self.code, record.start, record.end))
                .is_ok_and(|bytes| sha256_hex(&bytes) == record.anchor_hash)
        };
        legacy(self.area)
            || context
                .database
                .matches_prior_pdf_area(
                    &context.source.project_key,
                    self.region_id,
                    self.paper,
                    self.area,
                    legacy,
                )
                .unwrap_or(false)
    }
}

impl ResearchCopyContext {
    fn live_registry(&self) -> Result<LinksFile, AppError> {
        self.checked_parent()?;
        let registry = self.database.load_registry(&self.source.project_key)?;
        if registry.state != self.source {
            return Err(AppError::Validation("项目关联已变化，请重新选择。".into()));
        }
        Ok(registry.file)
    }

    fn checkpoint_range(&self, target: &Target<'_>, current: &str) -> Result<(u32, u32), AppError> {
        let root = self.snapshot.root();
        let data = self.snapshot.data_dir();
        if let Some((last, bytes)) =
            checkpoint::latest(root, data, MAX_TEXT_BYTES).map_err(AppError::Validation)?
        {
            if target.matches(&last, self) {
                return range::saved_range(&block_text(&bytes)?, current, last.start, last.end);
            }
        }
        let baseline = self
            .baseline()?
            .ok_or_else(|| AppError::Validation("请先创建研究副本。".into()))?;
        let code = target.code;
        if baseline.files.contains_key(&code.path) {
            let bytes =
                snapshot::read_file_bytes(root, data, &baseline.id, &code.path, MAX_TEXT_BYTES)
                    .map_err(AppError::Validation)?;
            let before = block_text(&bytes)?;
            if range::anchor_matches(&before, code) {
                return range::saved_range(&before, current, code.start, code.end);
            }
        }
        if range::anchor_matches(current, code) {
            return Ok((code.start, code.end));
        }
        Err(AppError::Validation(
            "原关联已失效，请核对源码后再保存。".into(),
        ))
    }

    fn checked_range(
        &self,
        target: &Target<'_>,
        file_hash: &str,
    ) -> Result<(u32, u32, String, String), AppError> {
        let root = self.snapshot.root();
        let bytes = read_regular_bytes(root, &target.code.path, MAX_TEXT_BYTES)?;
        let code_digest = sha256_hex(&bytes);
        if file_hash != format!("sha256:{code_digest}") {
            return Err(AppError::Validation(
                "磁盘源码与编辑器不一致，请重新打开。".into(),
            ));
        }
        let current = block_text(&bytes)?;
        let (start, end) = self.checkpoint_range(target, &current)?;
        let digest = sha256_hex(&read_regular_bytes(root, target.paper, MAX_PAPER_BYTES)?);
        if !target.area.digest.eq_ignore_ascii_case(&digest) {
            return Err(AppError::Validation(
                "当前论文已更换，无法保存旧关联。".into(),
            ));
        }
        self.check_session()?;
        Ok((start, end, digest, code_digest))
    }

    pub fn preview_checkpoint_range(
        &self,
        paper: &str,
        page: u32,
        link_id: &str,
        path: &str,
        file_hash: &str,
    ) -> Result<(u32, u32), AppError> {
        let registry = self.live_registry()?;
        let target = Target::find(&registry, link_id, paper, page, path)
            .ok_or_else(|| AppError::Validation("请选择当前论文页与源码的有效关联。".into()))?;
        let (start, end, _, _) = self.checked_range(&target, file_hash)?;
        Ok((start, end))
    }

    pub fn save_checkpoint(&self, input: CheckpointInput) -> Result<ResearchCheckpoint, AppError> {
        let reason = field(&input.reason)?;
        let next = field(&input.next)?;
        let registry = self.live_registry()?;
        let target = Target::find(
            &registry,
            &input.link_id,
            &input.paper,
            input.page,
            &input.path,
        )
        .ok_or_else(|| AppError::Validation("请选择当前论文页与源码的有效关联。".into()))?;
        let root = self.snapshot.root();
        let (start, end, digest, code_digest) = self.checked_range(&target, &input.file_hash)?;
        let record = ResearchCheckpoint {
            id: 0,
            snapshot_id: String::new(),
            paper: input.paper,
            page: input.page,
            digest,
            region_id: target.region_id.to_owned(),
            link_id: input.link_id,
            path: input.path,
            start,
            end,
            reason,
            next,
            anchor_hash: target.fingerprint(start, end)?,
        };
        let mut revision = self
            .checkpoint_revision
            .try_lock()
            .map_err(|_| AppError::Validation("正在更新关联或断点，请稍后重试。".into()))?;
        let saved = checkpoint::save(root, self.snapshot.data_dir(), record, &code_digest, || {
            self.checked_parent()
                .map(|_| ())
                .map_err(|error| error.to_string())
        })
        .map_err(AppError::Validation)?;
        *revision += 1;
        Ok(saved)
    }

    pub fn resume_checkpoint(&self) -> Result<Option<CheckpointResume>, AppError> {
        self.check_session()?;
        let root = self.snapshot.current_root()?;
        let Some((record, saved)) =
            checkpoint::latest(&root, self.snapshot.data_dir(), MAX_TEXT_BYTES)
                .map_err(AppError::Validation)?
        else {
            return Ok(None);
        };
        let registry = self.live_registry()?;
        let mut location = CheckpointLocation::Stale;
        let mut file_hash = None;
        if Target::find(
            &registry,
            &record.link_id,
            &record.paper,
            record.page,
            &record.path,
        )
        .is_some_and(|target| target.matches(&record, self))
            && read_regular_bytes(&root, &record.paper, MAX_PAPER_BYTES)
                .is_ok_and(|paper| sha256_hex(&paper) == record.digest)
        {
            location = match read_regular_bytes(&root, &record.path, MAX_TEXT_BYTES) {
                Ok(bytes) => {
                    let resolved = match block_text(&bytes) {
                        Ok(current) => range::resume_range(
                            &block_text(&saved)?,
                            &current,
                            record.start,
                            record.end,
                            saved == bytes,
                        ),
                        Err(_) => CheckpointLocation::Unavailable,
                    };
                    if matches!(resolved, CheckpointLocation::Located { .. }) {
                        file_hash = Some(format!("sha256:{}", sha256_hex(&bytes)));
                    }
                    resolved
                }
                Err(_) => CheckpointLocation::Unavailable,
            };
        }
        self.check_session()?;
        Ok(Some(CheckpointResume {
            checkpoint: record,
            location,
            file_hash,
        }))
    }
}
