use std::collections::HashMap;
use std::sync::{Arc, Mutex, Weak};

use heron_store::SourceDraftPath;

use super::{AppError, Database, ProjectLock, ProjectSession, SourceDraft, WorkspaceError};

pub(super) type DraftWrites = Mutex<HashMap<String, Arc<()>>>;

pub struct SourceDraftWrite {
    database: Database,
    project_key: String,
    path: SourceDraftPath,
    lock: Weak<ProjectLock>,
    lifetime: Weak<()>,
    latest: Weak<()>,
}

fn closed() -> AppError {
    AppError::Validation("项目已关闭，无法访问源码草稿。".into())
}

impl ProjectSession {
    pub fn source_draft_paths(&self) -> Result<Vec<String>, AppError> {
        self.lock.as_ref().ok_or_else(closed)?;
        Ok(self.database.source_draft_paths(&self.project_key)?)
    }

    pub fn source_draft(&self, path: &str) -> Result<Option<SourceDraft>, AppError> {
        self.lock.as_ref().ok_or_else(closed)?;
        let path = SourceDraftPath::parse(path)?;
        Ok(self.database.source_draft(&self.project_key, &path)?)
    }

    pub fn prepare_source_draft(&self, path: &str) -> Result<SourceDraftWrite, AppError> {
        let (lock, lifetime) = self.lock.as_ref().ok_or_else(closed)?;
        let path = SourceDraftPath::parse(path)?;
        let mut writes = self
            .draft_writes
            .lock()
            .map_err(|_| AppError::Validation("源码草稿队列不可用。".into()))?;
        writes.retain(|_, token| Arc::weak_count(token) > 0);
        let token = Arc::new(());
        let latest = Arc::downgrade(&token);
        writes.insert(path.key().to_owned(), token);
        Ok(SourceDraftWrite {
            database: self.database.clone(),
            project_key: self.project_key.clone(),
            path,
            lock: Arc::downgrade(lock),
            lifetime: Arc::downgrade(lifetime),
            latest,
        })
    }
}

impl SourceDraftWrite {
    pub fn run(self, draft: Option<SourceDraft>) -> Result<(), AppError> {
        let _lock = self.lock.upgrade().ok_or_else(closed)?;
        self.database
            .set_source_draft(&self.project_key, &self.path, draft.as_ref(), || {
                if self.lifetime.strong_count() == 0 || self.latest.strong_count() == 0 {
                    return Err(WorkspaceError::Validation("源码草稿写入已过期。".into()));
                }
                Ok(())
            })?;
        Ok(())
    }
}
