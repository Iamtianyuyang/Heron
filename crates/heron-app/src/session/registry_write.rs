use super::*;
use std::sync::Weak;

pub(super) struct RegistryWrite {
    pub database: Database,
    pub key: String,
    pub revision: u64,
    generation: u64,
    lock: Arc<ProjectLock>,
    session: Weak<()>,
}

impl RegistryWrite {
    pub fn new(session: &ProjectSession) -> Result<Self, AppError> {
        let (lock, owner) = session
            .lock
            .as_ref()
            .ok_or_else(|| AppError::Validation("项目已关闭。".into()))?;
        Ok(Self {
            database: session.database.clone(),
            key: session.project_key.clone(),
            revision: session.state.registry_revision,
            generation: session.generation,
            lock: lock.clone(),
            session: Arc::downgrade(owner),
        })
    }

    pub fn check_live(&self) -> Result<(), WorkspaceError> {
        if self.session.strong_count() == 0 {
            return Err(WorkspaceError::Validation("项目已关闭。".into()));
        }
        Ok(())
    }

    pub fn check_receipt(&self, session: &ProjectSession) -> Result<(), AppError> {
        session.accept_generation(self.generation)?;
        if !session
            .lock
            .as_ref()
            .is_some_and(|(lock, _)| Arc::ptr_eq(lock, &self.lock))
            || session.state.registry_revision != self.revision
        {
            return Err(AppError::Validation(
                "修改已保存，项目已变化，请重新载入核对。".into(),
            ));
        }
        Ok(())
    }
}
