use super::*;

const SELECTION_FAILURE: &str = "阅读选择未保存：";

impl HeronApp {
    fn selection_saved(&self, target: &ReadingSelection) -> bool {
        self.pending_reading_selection
            .as_ref()
            .is_some_and(|saved| {
                saved.document_path == target.document_path
                    && saved.region_id == target.region_id
                    && saved.link_id == target.link_id
            })
    }

    fn current_reading_selection(&self) -> ReadingSelection {
        ReadingSelection {
            document_path: self.document.as_ref().map(|document| document.path.clone()),
            region_id: self.selected_region.clone(),
            link_id: self.selected_link.clone(),
            updated_at: 0,
        }
    }

    pub(in crate::app) fn queue_current_reading_selection(&mut self, cx: &mut Context<Self>) {
        if !self.restoring_reading && self.session.is_some() {
            self.reading_writes.selection = Some(self.current_reading_selection());
            self.flush_selection(cx);
        }
    }

    pub(in crate::app) fn save_current_reading_selection(&mut self) {
        if self.restoring_reading {
            return;
        }
        let Some(session) = &self.session else {
            return;
        };
        let selection = self.current_reading_selection();
        if !self.reading_writes.selection_busy && self.selection_saved(&selection) {
            self.reading_writes.selection = None;
            return;
        }
        if self.defer_reading_save() {
            self.reading_writes.selection = Some(selection);
            return;
        }
        match session.save_reading_selection(
            selection.document_path.as_deref(),
            selection.region_id.as_deref(),
            selection.link_id.as_deref(),
        ) {
            Ok(saved) => self.remember_selection(saved),
            Err(error) => self.selection_failure(error),
        }
    }

    fn remember_selection(&mut self, saved: ReadingSelection) {
        self.pending_reading_selection = Some(saved);
        if self.status.tone == Tone::Error && self.status.message.starts_with(SELECTION_FAILURE) {
            self.status = Status {
                tone: Tone::Success,
                message: "阅读选择已保存".into(),
            };
        }
    }

    fn selection_failure(&mut self, error: heron_app::AppError) {
        self.status = Status {
            tone: Tone::Error,
            message: format!("{SELECTION_FAILURE}{error}"),
        };
    }

    pub(in crate::app) fn flush_selection(&mut self, cx: &mut Context<Self>) {
        if self.reading_writes.selection_busy
            || self.session.as_ref().is_none_or(|session| {
                session.reading_position_pending() || session.preferences_pending()
            })
        {
            return;
        }
        let target = self.reading_writes.selection.take();
        let Some(target) = target.filter(|target| !self.selection_saved(target)) else {
            if self.status.message == SAVING {
                self.status = Status {
                    tone: Tone::Success,
                    message: "阅读进度已保存".into(),
                };
            }
            return;
        };
        let Some(session) = &mut self.session else {
            return;
        };
        let write = match session.prepare_reading_selection(
            target.document_path.as_deref(),
            target.region_id.as_deref(),
            target.link_id.as_deref(),
        ) {
            Ok(write) => write,
            Err(error) => {
                self.selection_failure(error);
                return;
            }
        };
        let generation = session.generation();
        self.reading_writes.selection_busy = true;
        let task = cx.background_executor().spawn(async move { write.run() });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |app, cx| {
                if app.session.as_ref().map(|session| session.generation()) != Some(generation) {
                    return;
                }
                app.reading_writes.selection_busy = false;
                match result {
                    Ok(saved) => app.remember_selection(saved),
                    Err(error) => app.selection_failure(error),
                }
                app.flush_selection(cx);
                cx.notify();
            });
        })
        .detach();
    }
}
