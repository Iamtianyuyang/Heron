use super::{AppError, Arc, Database, ProjectLock, ProjectSession, ReadingPosition};
use heron_domain::paths::is_safe_relative;
use std::collections::VecDeque;
use std::sync::Weak;

mod selection;
pub use selection::ReadingSelectionWrite;

const MAX_WAITING_DOCUMENTS: usize = 512;

#[derive(Default)]
pub(super) struct Queue {
    active: Option<String>,
    waiting: VecDeque<Location>,
    selection: Weak<()>,
}

struct Location {
    path: String,
    line: u32,
    pdf_page: Option<u32>,
}

struct Writer {
    lock: Weak<ProjectLock>,
    session: Weak<()>,
    database: Database,
    key: String,
}

impl Writer {
    fn acquire(&self) -> Result<Arc<ProjectLock>, AppError> {
        self.lock
            .upgrade()
            .filter(|_| self.session.strong_count() > 0)
            .ok_or_else(closed)
    }
}

#[must_use]
pub struct ReadingPositionWrite {
    writer: Writer,
    generation: u64,
    location: Location,
}

#[must_use]
pub struct ReadingPositionResult {
    generation: u64,
    result: Result<ReadingPosition, AppError>,
}

fn closed() -> AppError {
    AppError::Validation("项目已关闭，请重新打开。".into())
}

fn same_view(left: &str, right: &str) -> bool {
    if !cfg!(windows) {
        return left == right;
    }
    let normalize = |byte: u8| match byte {
        b'\\' => b'/',
        other => other.to_ascii_lowercase(),
    };
    left.bytes().map(normalize).eq(right.bytes().map(normalize))
}

impl ReadingPositionWrite {
    pub fn document_path(&self) -> &str {
        &self.location.path
    }

    pub fn run(self) -> ReadingPositionResult {
        let result = self.writer.acquire().and_then(|_lock| {
            Ok(self.writer.database.save_reading_position(
                &self.writer.key,
                &self.location.path,
                self.location.line,
                self.location.pdf_page,
            )?)
        });
        ReadingPositionResult {
            generation: self.generation,
            result,
        }
    }
}

impl ProjectSession {
    fn reading_writer(&self) -> Result<Writer, AppError> {
        let (lock, session) = self.lock.as_ref().ok_or_else(closed)?;
        Ok(Writer {
            lock: Arc::downgrade(lock),
            session: Arc::downgrade(session),
            database: self.database.clone(),
            key: self.project_key.clone(),
        })
    }

    pub(super) fn require_reading_idle(&self) -> Result<(), AppError> {
        let (lock, _) = self.lock.as_ref().ok_or_else(closed)?;
        if self.reading_position_pending()
            || self.reading.selection.strong_count() > 0
            || Arc::strong_count(lock) > 1
        {
            return Err(AppError::Validation(
                "正在保存阅读进度，请稍后重试。".into(),
            ));
        }
        Ok(())
    }

    pub fn reading_position_pending(&self) -> bool {
        self.reading.active.is_some()
    }

    pub fn reading_position_pending_for(&self, path: &str) -> bool {
        self.reading
            .active
            .as_deref()
            .is_some_and(|key| same_view(key, path))
            || self
                .reading
                .waiting
                .iter()
                .any(|item| same_view(&item.path, path))
    }

    pub fn request_reading_position(
        &mut self,
        path: &str,
        line: u32,
        pdf_page: Option<u32>,
    ) -> Result<Option<ReadingPositionWrite>, AppError> {
        if !is_safe_relative(path) || line == 0 || pdf_page == Some(0) {
            return Err(AppError::Validation("文档路径或阅读位置无效。".into()));
        }
        if self.lock.is_none() {
            return Err(closed());
        }
        let waiting = &mut self.reading.waiting;
        if let Some(index) = waiting.iter().position(|item| same_view(&item.path, path)) {
            waiting.remove(index);
        } else if waiting.len() >= MAX_WAITING_DOCUMENTS {
            return Err(AppError::Validation("待保存文档过多，请稍后重试。".into()));
        }
        waiting.push_back(Location {
            path: path.to_owned(),
            line,
            pdf_page,
        });
        Ok(self.next_position_write())
    }

    fn next_position_write(&mut self) -> Option<ReadingPositionWrite> {
        if self.reading_position_pending() || self.reading.waiting.is_empty() {
            return None;
        }
        let writer = self.reading_writer().ok()?;
        let location = self.reading.waiting.pop_front()?;
        self.reading.active = Some(location.path.clone());
        Some(ReadingPositionWrite {
            writer,
            generation: self.generation,
            location,
        })
    }

    pub fn finish_reading_position(
        &mut self,
        completed: ReadingPositionResult,
    ) -> (
        Option<ReadingPositionWrite>,
        Option<Result<ReadingPosition, AppError>>,
    ) {
        if self.generation != completed.generation
            || self.lock.is_none()
            || !self.reading_position_pending()
        {
            return (None, None);
        }
        self.reading.active = None;
        (self.next_position_write(), Some(completed.result))
    }
}
