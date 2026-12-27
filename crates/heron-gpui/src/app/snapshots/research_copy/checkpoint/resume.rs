use super::*;

impl SnapshotUiState {
    pub(in crate::app) fn checkpoint_link_id(&self) -> Option<&str> {
        Some(&self.research.checkpoint.current.as_ref()?.link_id)
    }

    pub(in crate::app) fn checkpoint_source(
        &self,
        link_id: &str,
        path: &str,
        file_hash: &str,
    ) -> Option<((u32, u32), bool)> {
        let state = &self.research.checkpoint;
        let saved = state.current.as_ref()?;
        if saved.link_id != link_id || saved.path != path {
            return None;
        }
        Some((
            self.located_lines()?,
            state.verified_file.as_deref() == Some(file_hash),
        ))
    }

    fn located_lines(&self) -> Option<(u32, u32)> {
        let state = &self.research.checkpoint;
        let saved = state.current.as_ref()?;
        match state.location {
            Some(CheckpointLocation::Located { start, end }) => Some((start, end)),
            None => Some((saved.start, saved.end)),
            _ => None,
        }
    }

    pub(in crate::app) fn checkpoint_paper_stale(&self, link_id: &str) -> bool {
        let state = &self.research.checkpoint;
        state.location == Some(CheckpointLocation::Stale)
            && state
                .current
                .as_ref()
                .is_some_and(|saved| saved.link_id == link_id)
    }

    pub(in crate::app) fn checkpoint_blocks(&self, link_id: &str) -> bool {
        let state = &self.research.checkpoint;
        state.unverified.as_deref() == Some(link_id)
            || state
                .current
                .as_ref()
                .is_some_and(|saved| saved.link_id == link_id)
                && !matches!(
                    state.location,
                    None | Some(CheckpointLocation::Located { .. })
                )
    }

    pub(in crate::app) fn checkpoint_lines(&self, link: &Link) -> (u32, u32) {
        if self
            .research
            .checkpoint
            .current
            .as_ref()
            .is_some_and(|saved| saved.link_id == link.id && saved.path == link.code.path)
        {
            if let Some(lines) = self.located_lines() {
                return lines;
            }
        }
        (link.code.start, link.code.end)
    }
}

impl HeronApp {
    pub(in crate::app) fn checkpoint_needs_review(&self, link_id: &str) -> bool {
        self.snapshot_ui.checkpoint_blocks(link_id)
            && self.snapshot_ui.research.checkpoint.current.is_some()
            && self.checkpoint_entry().is_some()
    }

    pub(super) fn checkpoint_entry(&self) -> Option<(&'static str, &'static str)> {
        let state = &self.snapshot_ui.research.checkpoint;
        let document = self.document.as_ref()?;
        if !state.available || self.center_view != CenterView::Document || document.pdf.is_none() {
            return None;
        }
        match state.current.as_ref() {
            Some(saved) if saved.paper == document.path => {
                Some(("继续研究", "desk-checkpoint-resume"))
            }
            Some(_) => None,
            None => Some(("核对断点", "desk-checkpoint-verify")),
        }
    }

    fn remember_other_paper(&mut self, resume: &CheckpointResume) -> bool {
        if self
            .document
            .as_ref()
            .is_some_and(|document| document.path == resume.checkpoint.paper)
        {
            return false;
        }
        if self
            .excerpt_link()
            .is_some_and(|link| link.id == resume.checkpoint.link_id)
        {
            self.excerpt = None;
        }
        self.snapshot_ui.research.checkpoint = CheckpointState {
            available: true,
            current: Some(resume.checkpoint.clone()),
            location: Some(resume.location),
            verified_file: resume.file_hash.clone(),
            ..Default::default()
        };
        true
    }

    pub(in crate::app) fn checkpoint_for_reopen(
        &mut self,
    ) -> Option<Result<heron_app::ResearchCopyContext, heron_app::AppError>> {
        if !self.restoring_reading || !self.snapshot_ui.research.checkpoint.available {
            return None;
        }
        let session = self.session.as_ref()?;
        let document = self.document.as_ref()?;
        self.snapshot_ui.research.checkpoint.unverified = self
            .pending_reading_selection
            .as_ref()
            .and_then(|selection| {
                self.excerpt_link_for(selection.link_id.as_deref(), selection.region_id.as_deref())
            })
            .filter(|link| link.theory.path != document.path)
            .map(|link| link.id.clone());
        Some(session.research_copy_context())
    }

    pub(in crate::app) fn prepare_reopened_checkpoint(
        &mut self,
        result: Result<Option<CheckpointResume>, heron_app::AppError>,
    ) {
        match result {
            Ok(Some(resume)) => {
                if self.remember_other_paper(&resume) {
                    return;
                }
                self.set_visible_checkpoint(
                    resume.checkpoint,
                    Some(resume.location),
                    resume.file_hash,
                );
                self.snapshot_ui.research.checkpoint.expanded = false;
                if self
                    .selected_link
                    .as_deref()
                    .is_some_and(|id| self.snapshot_ui.checkpoint_blocks(id))
                {
                    self.status = Status {
                        tone: Tone::Warn,
                        message: self.checkpoint_location_label(),
                    };
                }
            }
            Ok(None) => self.snapshot_ui.research.checkpoint = Default::default(),
            Err(error) => {
                self.snapshot_ui.research.checkpoint.unverified =
                    self.excerpt_link().map(|link| link.id.clone());
                self.status = Status {
                    tone: Tone::Warn,
                    message: format!("无法核对断点：{error}"),
                };
            }
        }
        self.refresh_excerpt();
    }

    pub(super) fn resume_checkpoint(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.checkpoint_entry().is_none() || !self.begin_research_dialog(window, cx) {
            return;
        }
        if let Some(dialog) = &mut self.snapshot_ui.research.dialog {
            dialog.stage = Stage::CheckingCheckpoint(self.pdf_generation);
        }
        let Some(session) = &self.session else { return };
        match session.research_copy_context() {
            Ok(context) => self.run_copy_task(window, cx, move || {
                context
                    .resume_checkpoint()?
                    .map(Outcome::Resumed)
                    .ok_or_else(|| heron_app::AppError::Validation("研究断点已不存在。".into()))
            }),
            Err(error) => self.fail_research_copy(error.to_string(), cx),
        }
    }

    pub(in crate::app::snapshots::research_copy) fn finish_checkpoint_resume(
        &mut self,
        resume: CheckpointResume,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_checkpoint(window, cx);
        if self.remember_other_paper(&resume) {
            self.status = Status {
                tone: Tone::Info,
                message: format!(
                    "研究断点在 {}，请打开该论文后继续研究",
                    resume.checkpoint.paper
                ),
            };
            return;
        }
        let CheckpointResume {
            checkpoint,
            mut location,
            file_hash,
        } = resume;
        if !self.document.as_ref().is_some_and(|document| {
            document.pdf_digest.as_deref() == Some(checkpoint.digest.as_str())
        }) {
            location = CheckpointLocation::Stale;
        }
        if let CheckpointLocation::Located { start, .. } = location {
            let loaded = self.load_paired_source(&checkpoint.path, None, cx);
            if !loaded || self.editor.as_ref().is_none_or(|editor| editor.dirty()) {
                location = CheckpointLocation::Unavailable;
            } else {
                if self.editor.as_ref().map(|editor| editor.file_hash()) != file_hash.as_deref() {
                    self.reload_editor(window, cx);
                }
                if self.editor.as_ref().map(|editor| editor.file_hash()) != file_hash.as_deref() {
                    location = CheckpointLocation::Changed;
                } else {
                    self.jump_to_source_line(start, cx);
                }
            }
        }
        let page = checkpoint.page.saturating_sub(1) as usize;
        let link = checkpoint.link_id.clone();
        self.set_visible_checkpoint(checkpoint, Some(location), file_hash);
        let located = matches!(location, CheckpointLocation::Located { .. });
        if !matches!(location, CheckpointLocation::Stale) {
            self.go_to_pdf_page(page, cx);
        }
        if located {
            self.select_link(&link, cx);
            self.request_source_alignment();
        } else {
            self.refresh_excerpt();
            self.sync_pdf_selection_inner(cx, false);
            window.focus(&self.root_focus, cx);
        }
        self.status = Status {
            tone: if located { Tone::Success } else { Tone::Warn },
            message: self.checkpoint_location_label(),
        };
    }
}
