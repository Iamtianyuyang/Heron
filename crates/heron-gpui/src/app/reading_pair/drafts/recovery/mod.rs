use super::*;
use heron_app::SourceDraft;

mod queue;
mod restore;
mod view;

#[derive(Default)]
pub(in crate::app) struct SourceRecovery {
    available: VecDeque<String>,
    stored: HashSet<String>,
    restored: HashSet<String>,
    index_error: Option<String>,
    read_error: Option<(String, String)>,
    checked_without_index: HashSet<String>,
    writes: queue::Writes,
}

impl SourceRecovery {
    pub(in crate::app) fn open(session: &ProjectSession) -> Self {
        let mut state = Self::default();
        state.load_index(session);
        state
    }

    fn load_index(&mut self, session: &ProjectSession) {
        match session.source_draft_paths() {
            Ok(paths) => {
                for path in paths {
                    if let Some(key) = source_key(&path) {
                        if !self.checked_without_index.contains(&key) && self.stored.insert(key) {
                            self.available.push_back(path);
                        }
                    }
                }
                self.index_error = None;
                self.checked_without_index.clear();
            }
            Err(error) => self.index_error = Some(error.to_string()),
        }
    }

    pub(in crate::app) fn available(&self, path: &str) -> bool {
        self.available.iter().any(|item| same_source(item, path))
    }

    pub(in crate::app) fn prefer(&mut self, path: &str) {
        if let Some(index) = self
            .available
            .iter()
            .position(|item| same_source(item, path))
        {
            self.available.rotate_left(index);
        }
    }
}

impl HeronApp {
    pub(super) fn recovery_path(&self) -> Option<&str> {
        if !self.uses_desk_bar() {
            return None;
        }
        if let Some(pair) = &self.reading_pair {
            Some(&pair.path)
        } else {
            Some(&self.document.as_ref()?.path)
        }
    }

    pub(in crate::app) fn source_edited(&mut self, cx: &mut Context<Self>) {
        self.pending_draft_pdf = None;
        self.mark_code_outline_stale_after_edit(cx);
        self.schedule_source_draft(cx);
    }
}
