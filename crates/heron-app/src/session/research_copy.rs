use super::{AppError, Database, ProjectSession, ProjectState, ReadingState};
use crate::snapshots::{
    load_project_manifest, local_copy_parent, project_snapshot, ProjectSnapshot, SnapshotContext,
    LOCAL_COPY_DIR,
};
use heron_exec::is_link_or_reparse;
use heron_store::workcopy::snapshot::{self, research_copy};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};
use std::time::{SystemTime, UNIX_EPOCH};

pub mod checkpoint;

#[derive(Clone)]
pub struct ResearchCopyContext {
    snapshot: SnapshotContext,
    database: Database,
    source: ProjectState,
    session: Weak<()>,
    checkpoint_revision: Arc<Mutex<u64>>,
}

#[derive(Clone, Debug)]
pub struct ResearchCopyPlan {
    snapshot: SnapshotContext,
    source: ProjectState,
    reading: ReadingState,
    destination: PathBuf,
    id: String,
    file_count: usize,
    bytes: u64,
}

impl ResearchCopyPlan {
    pub fn destination(&self) -> &Path {
        &self.destination
    }

    pub fn file_count(&self) -> usize {
        self.file_count
    }

    pub fn bytes(&self) -> u64 {
        self.bytes
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResearchCopyReceipt {
    pub root: PathBuf,
    pub baseline_id: String,
}

impl ProjectSession {
    pub fn research_copy_context(&self) -> Result<ResearchCopyContext, AppError> {
        let (_, lifetime) = self.lock.as_ref().ok_or_else(closed)?;
        let snapshot = SnapshotContext::from_session(self)?;
        if snapshot.root() != self.root()
            || is_link_or_reparse(&self.data_dir().symlink_metadata()?)
        {
            return Err(AppError::Validation("项目或数据目录已被重定向。".into()));
        }
        Ok(ResearchCopyContext {
            snapshot,
            database: self.database.clone(),
            source: self.state.clone(),
            session: Arc::downgrade(lifetime),
            checkpoint_revision: self.checkpoint_revision.clone(),
        })
    }

    pub fn research_copy_baseline(&self) -> Result<Option<String>, AppError> {
        let context = self.research_copy_context()?;
        context.check_session()?;
        research_copy::baseline_id(self.root(), context.snapshot.data_dir())
            .map_err(AppError::Validation)
    }
}

fn closed() -> AppError {
    AppError::Validation("原项目已关闭，请重新预览。".into())
}

impl ResearchCopyContext {
    fn check_session(&self) -> Result<(), AppError> {
        if self.session.strong_count() == 0 {
            return Err(closed());
        }
        let db = self.database.path();
        if db.canonicalize()? != self.snapshot.data_dir().join("heron.db")
            || is_link_or_reparse(&db.symlink_metadata()?)
        {
            return Err(AppError::Validation(
                "数据目录已变化，请重新打开项目。".into(),
            ));
        }
        Ok(())
    }

    fn checked_parent(&self) -> Result<PathBuf, AppError> {
        self.check_session()?;
        let root = self.snapshot.current_root()?;
        let parent = self.snapshot.data_dir().join(LOCAL_COPY_DIR);
        if parent.starts_with(&root) {
            return Err(AppError::Validation("副本目录不能嵌套在原项目中。".into()));
        }
        match fs::symlink_metadata(&parent) {
            Ok(metadata)
                if metadata.is_dir()
                    && !is_link_or_reparse(&metadata)
                    && parent.canonicalize()? == parent => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            _ => return Err(AppError::Validation("本机副本目录不可用。".into())),
        }
        load_project_manifest(&root)?;
        if self.database.project_state_by_root(&root)?.as_ref() != Some(&self.source) {
            return Err(AppError::Validation("项目关联已变化，请重新预览。".into()));
        }
        Ok(parent)
    }

    pub fn preview(&self) -> Result<ResearchCopyPlan, AppError> {
        let parent = self.checked_parent()?;
        let stored = snapshot::project_inventory(self.snapshot.root(), self.snapshot.data_dir())
            .map_err(AppError::Validation)?;
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let destination = parent.join(format!("copy-{stamp}-{}", self.snapshot.generation()));
        let reading = self.database.reading_state(&self.source.project_key)?;
        Ok(ResearchCopyPlan {
            snapshot: self.snapshot.clone(),
            source: self.source.clone(),
            reading,
            destination,
            id: stored.id,
            file_count: stored.files.len(),
            bytes: stored.total,
        })
    }

    pub fn create(&self, plan: &ResearchCopyPlan) -> Result<ResearchCopyReceipt, AppError> {
        self.snapshot
            .accept_generation(plan.snapshot.generation())?;
        if self.snapshot != plan.snapshot
            || self.source != plan.source
            || Some(self.checked_parent()?.as_path()) != plan.destination.parent()
            || self.database.reading_state(&self.source.project_key)? != plan.reading
        {
            return Err(AppError::Validation(
                "预览后阅读现场已变化，请重新核对。".into(),
            ));
        }
        local_copy_parent(self.snapshot.data_dir())?;
        research_copy::create(
            self.snapshot.root(),
            self.snapshot.data_dir(),
            &plan.destination,
            &plan.id,
            |publish| {
                self.check_session().map_err(|error| error.to_string())?;
                self.database
                    .seed_research_copy(&self.source, &plan.reading, &plan.destination, publish)
                    .map_err(|error| error.to_string())
            },
        )
        .map_err(AppError::Validation)?;
        Ok(ResearchCopyReceipt {
            root: plan.destination.clone(),
            baseline_id: plan.id.clone(),
        })
    }

    pub fn baseline(&self) -> Result<Option<ProjectSnapshot>, AppError> {
        self.check_session()?;
        research_copy::baseline(&self.snapshot.current_root()?, self.snapshot.data_dir())
            .map(|result| result.map(|stored| project_snapshot(stored, None)))
            .map_err(AppError::Validation)
    }
}
