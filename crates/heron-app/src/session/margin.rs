use super::registry_write::RegistryWrite;
use super::*;

#[derive(Clone)]
pub enum MarginChange {
    Place(MarginPosition),
    Reset(MarginPosition),
}

impl MarginChange {
    pub fn target(&self) -> &MarginPosition {
        match self {
            Self::Place(position) | Self::Reset(position) => position,
        }
    }

    pub fn placement(&self) -> Option<&MarginPosition> {
        match self {
            Self::Place(position) => Some(position),
            Self::Reset(_) => None,
        }
    }
}

#[must_use]
pub struct MarginPositionWrite {
    target: RegistryWrite,
    change: MarginChange,
}

#[must_use]
pub struct MarginPositionReceipt {
    target: RegistryWrite,
    state: ProjectState,
    change: MarginChange,
}

impl MarginPositionWrite {
    pub fn run(self) -> Result<MarginPositionReceipt, AppError> {
        let Self { target, change } = self;
        let (state, change) = match change {
            MarginChange::Place(position) => {
                let (state, saved) = target.database.upsert_checked_margin_position(
                    &target.key,
                    target.revision,
                    position,
                    || target.check_live(),
                )?;
                (state, MarginChange::Place(saved))
            }
            MarginChange::Reset(ref position) => {
                let state = target.database.remove_checked_margin_position(
                    &target.key,
                    target.revision,
                    &position.document_path,
                    &position.note_key,
                    || target.check_live(),
                )?;
                (state, change)
            }
        };
        Ok(MarginPositionReceipt {
            target,
            state,
            change,
        })
    }
}

impl ProjectSession {
    pub fn prepare_margin_position_write(
        &self,
        position: MarginPosition,
    ) -> Result<MarginPositionWrite, AppError> {
        self.prepare_margin_change(MarginChange::Place(position))
    }

    pub fn prepare_margin_change(
        &self,
        change: MarginChange,
    ) -> Result<MarginPositionWrite, AppError> {
        if let MarginChange::Reset(position) = &change {
            let saved = self.margin_position(&position.document_path, &position.note_key);
            if !saved.is_some_and(|item| item.inline && item.page == position.page) {
                return Err(AppError::Validation("批注位置已变化，请重新核对。".into()));
            }
        }
        Ok(MarginPositionWrite {
            target: RegistryWrite::new(self)?,
            change,
        })
    }

    pub fn finish_margin_position_write(
        &mut self,
        receipt: MarginPositionReceipt,
    ) -> Result<ProjectState, AppError> {
        receipt.target.check_receipt(self)?;
        match receipt.change {
            MarginChange::Place(position) => {
                history::upsert_position(&mut self.margin_positions, position);
            }
            MarginChange::Reset(position) => {
                if let Ok(index) = history::position_index(
                    &self.margin_positions,
                    &position.document_path,
                    &position.note_key,
                ) {
                    self.margin_positions.remove(index);
                }
            }
        }
        Ok(self.finish_mutation(receipt.state))
    }
}
