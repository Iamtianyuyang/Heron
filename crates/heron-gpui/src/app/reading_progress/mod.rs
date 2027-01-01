use super::*;
use heron_app::ReadingPositionWrite;

mod selection;
#[cfg(test)]
mod tests;

const SAVING: &str = "正在保存阅读进度，请稍后重试";

pub(super) fn recent_document(
    session: &ProjectSession,
    positions: &[ReadingPosition],
) -> Option<String> {
    use std::io::Read;

    let directory = session.directory_context();
    positions.iter().take(4).find_map(|position| {
        let path = &position.document_path;
        let pdf = path.to_ascii_lowercase().ends_with(".pdf");
        if pdf != position.pdf_page.is_some()
            || !(pdf
                || is_markdown_path(path)
                || path.to_ascii_lowercase().ends_with(".txt")
                || heron_app::has_cbm_source_extension(path))
        {
            return None;
        }
        let (resolved, mut file) = directory.open_editor_file(path).ok()?;
        let size = file.metadata().ok()?.len();
        if pdf {
            if size > heron_pdf::DEFAULT_MAX_FILE_BYTES
                || resolve_project_path(Some(session), path).ok()? != resolved
            {
                return None;
            }
            let mut header = [0; 5];
            file.read_exact(&mut header).ok()?;
            if &header != b"%PDF-" {
                return None;
            }
        } else if size > heron_editor::MAX_TEXT_BYTES {
            return None;
        }
        Some(path.clone())
    })
}

fn reading_key(path: &str) -> String {
    if cfg!(windows) {
        normalize_path(path)
    } else {
        path.to_owned()
    }
}

#[derive(Default)]
pub(super) struct Writes {
    positions: HashMap<String, ReadingPosition>,
    selection: Option<ReadingSelection>,
    selection_busy: bool,
}

impl HeronApp {
    pub(super) fn reading_write_pending(&self) -> bool {
        self.reading_writes.selection_busy
            || self.reading_writes.selection.is_some()
            || self
                .session
                .as_ref()
                .is_some_and(|session| session.reading_position_pending())
    }

    fn defer_reading_save(&self) -> bool {
        self.reading_write_pending()
            || self
                .session
                .as_ref()
                .is_some_and(ProjectSession::preferences_pending)
    }

    pub(super) fn guard_reading_write(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.reading_write_pending() {
            return false;
        }
        if self.status.tone != Tone::Error {
            self.status = Status {
                tone: Tone::Info,
                message: SAVING.into(),
            };
        }
        cx.notify();
        true
    }

    pub(super) fn saved_reading_position(&self, path: &str) -> Option<&ReadingPosition> {
        let key = reading_key(path);
        self.reading_writes.positions.get(&key).or_else(|| {
            self.reading_positions
                .iter()
                .find(|position| reading_key(&position.document_path) == key)
        })
    }

    fn remember_position(&mut self, position: ReadingPosition) {
        let key = reading_key(&position.document_path);
        if self.status.tone == Tone::Error
            && self
                .status
                .message
                .starts_with(&format!("阅读位置未保存（{}）", position.document_path))
        {
            self.status = Status {
                tone: Tone::Success,
                message: "阅读位置已保存".into(),
            };
        }
        self.reading_positions
            .retain(|item| reading_key(&item.document_path) != key);
        self.reading_positions.insert(0, position);
        self.reading_positions.truncate(512);
    }

    pub(super) fn save_scroll_position(&mut self, cx: &mut Context<Self>) {
        self.persist_position(false, true, cx);
    }

    pub(super) fn save_current_reading_position(&mut self, opened: bool, cx: &mut Context<Self>) {
        self.persist_position(opened, self.defer_reading_save(), cx);
    }

    fn persist_position(&mut self, opened: bool, background: bool, cx: &mut Context<Self>) {
        let Some(document) = &self.document else {
            return;
        };
        let path = document.path.clone();
        let (line, pdf_page) = if document.is_pdf {
            let Some(page) = document
                .pdf
                .as_ref()
                .and_then(|pdf| u32::try_from(pdf.current_page).ok())
                .and_then(|index| index.checked_add(1))
            else {
                return;
            };
            (document.line, Some(page))
        } else {
            (document.line.max(1), None)
        };
        if !opened
            && self
                .saved_reading_position(&path)
                .is_some_and(|item| item.line == line && item.pdf_page == pdf_page)
        {
            return;
        }
        let Some(session) = &mut self.session else {
            return;
        };
        if !background {
            match session.save_reading_position(&path, line, pdf_page) {
                Ok(saved) => self.remember_position(saved),
                Err(error) => self.position_failure(&path, error),
            }
            return;
        }
        match session.request_reading_position(&path, line, pdf_page) {
            Ok(write) => {
                self.reading_writes.positions.insert(
                    reading_key(&path),
                    ReadingPosition {
                        document_path: path,
                        line,
                        pdf_page,
                        updated_at: 0,
                    },
                );
                if let Some(write) = write {
                    self.dispatch_position(write, cx);
                }
            }
            Err(error) => self.position_failure(&path, error),
        }
    }

    fn position_failure(&mut self, path: &str, error: heron_app::AppError) {
        self.status = Status {
            tone: Tone::Error,
            message: format!("阅读位置未保存（{path}），请重新定位后重试：{error}"),
        };
    }

    fn dispatch_position(&mut self, write: ReadingPositionWrite, cx: &mut Context<Self>) {
        let path = write.document_path().to_owned();
        let task = cx.background_executor().spawn(async move { write.run() });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |app, cx| {
                let Some(session) = &mut app.session else {
                    return;
                };
                let (next, completed) = session.finish_reading_position(result);
                let Some(completed) = completed else {
                    return;
                };
                let superseded = session.reading_position_pending_for(&path);
                if !superseded {
                    app.reading_writes.positions.remove(&reading_key(&path));
                }
                match completed {
                    Ok(saved) => app.remember_position(saved),
                    Err(error) => {
                        if !superseded {
                            app.position_failure(&path, error);
                        }
                    }
                }
                if let Some(write) = next {
                    app.dispatch_position(write, cx);
                } else {
                    app.flush_selection(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }
}
