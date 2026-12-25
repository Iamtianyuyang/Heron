use super::registry_write::RegistryWrite;
use super::*;

mod verify;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StickyStamp {
    key: String,
    generation: u64,
    revision: u64,
}

#[must_use]
pub struct StickyWrite {
    target: RegistryWrite,
    directory: files::DirectoryContext,
    before: Option<StickyNote>,
    change: StickyChange,
}

#[must_use]
pub struct StickyReceipt {
    target: RegistryWrite,
    state: ProjectState,
    id: String,
    after: Option<StickyNote>,
}

impl ProjectSession {
    pub fn stickies(&self) -> &[StickyNote] {
        &self.stickies
    }

    pub fn sticky(&self, id: &str) -> Option<&StickyNote> {
        let index = self
            .stickies
            .binary_search_by(|note| note.id.as_str().cmp(id))
            .ok()?;
        self.stickies.get(index)
    }

    pub fn sticky_stamp(&self) -> StickyStamp {
        StickyStamp {
            key: self.project_key.clone(),
            generation: self.generation,
            revision: self.state.registry_revision,
        }
    }

    pub fn prepare_sticky_change(
        &self,
        stamp: &StickyStamp,
        change: StickyChange,
    ) -> Result<StickyWrite, AppError> {
        self.accept_generation(stamp.generation)?;
        if stamp.key != self.project_key || stamp.revision != self.state.registry_revision {
            return Err(AppError::Validation(
                "项目或便签已变化，请重新选择。".into(),
            ));
        }
        change.validate()?;
        let before = change
            .id()
            .map(|id| {
                self.sticky(id)
                    .cloned()
                    .ok_or_else(|| AppError::Validation("便签已不存在。".into()))
            })
            .transpose()?;
        Ok(StickyWrite {
            target: RegistryWrite::new(self)?,
            directory: self.directory_context(),
            before,
            change,
        })
    }

    pub fn finish_sticky_write(&mut self, receipt: StickyReceipt) -> Result<String, AppError> {
        receipt.target.check_receipt(self)?;
        if let Some(note) = receipt.after {
            upsert_sorted(
                &mut self.stickies,
                note,
                |item| &item.id,
                |left, right| left.id.cmp(&right.id),
            );
        } else {
            self.stickies.retain(|item| item.id != receipt.id);
        }
        self.finish_mutation(receipt.state);
        Ok(receipt.id)
    }
}

impl StickyWrite {
    pub fn run(self) -> Result<StickyReceipt, AppError> {
        let target = self.target;
        target.check_live()?;
        let verified = verify::endpoints(
            &self.directory,
            self.before.as_ref().map(|note| &note.anchor),
            self.change.destination(),
        )?;
        let (state, id, after) = target.database.write_sticky(
            &target.key,
            target.revision,
            self.before.as_ref(),
            self.change,
            || {
                for endpoint in &verified {
                    endpoint
                        .recheck(&self.directory)
                        .map_err(|error| WorkspaceError::Validation(error.to_string()))?;
                }
                target.check_live()
            },
        )?;
        Ok(StickyReceipt {
            target,
            state,
            id,
            after,
        })
    }
}
