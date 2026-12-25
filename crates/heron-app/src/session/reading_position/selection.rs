use super::{AppError, Arc, ProjectSession, Writer};
use heron_store::ReadingSelection;

#[must_use]
pub struct ReadingSelectionWrite {
    writer: Writer,
    selection: ReadingSelection,
    _active: Arc<()>,
}

impl ReadingSelectionWrite {
    pub fn run(self) -> Result<ReadingSelection, AppError> {
        let _lock = self.writer.acquire()?;
        Ok(self.writer.database.save_reading_selection(
            &self.writer.key,
            self.selection.document_path.as_deref(),
            self.selection.region_id.as_deref(),
            self.selection.link_id.as_deref(),
        )?)
    }
}

impl ProjectSession {
    pub fn prepare_reading_selection(
        &mut self,
        document_path: Option<&str>,
        region_id: Option<&str>,
        link_id: Option<&str>,
    ) -> Result<ReadingSelectionWrite, AppError> {
        self.require_reading_idle()?;
        let active = Arc::new(());
        self.reading.selection = Arc::downgrade(&active);
        Ok(ReadingSelectionWrite {
            writer: self.reading_writer()?,
            selection: ReadingSelection {
                document_path: document_path.map(str::to_owned),
                region_id: region_id.map(str::to_owned),
                link_id: link_id.map(str::to_owned),
                updated_at: 0,
            },
            _active: active,
        })
    }
}
