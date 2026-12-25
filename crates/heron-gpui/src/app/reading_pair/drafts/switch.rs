use super::*;

pub(in crate::app::reading_pair) enum Switched {
    Unchanged,
    Loaded,
    Restored,
}

impl HeronApp {
    pub(in crate::app) fn open_tree_source(
        &mut self,
        path: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.activate_source(path, Request::Tree, window, cx)
    }

    pub(in crate::app::reading_pair) fn activate_source(
        &mut self,
        path: &str,
        request: Request<'_>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(outcome) = self.switch_source(path, request, cx) else {
            cx.notify();
            return false;
        };
        if matches!(outcome, Switched::Loaded)
            && matches!(request, Request::Tree | Request::Linked(None))
            && self.selected_link.is_some()
        {
            self.restore_tree_target(cx);
        }
        self.reveal_pair_side(true, cx);
        self.editor_focus_was_active = true;
        self.focus_source(window, cx);
        window.request_virtual_keyboard();
        cx.notify();
        true
    }

    pub(in crate::app::reading_pair) fn switch_source(
        &mut self,
        path: &str,
        request: Request<'_>,
        cx: &mut Context<Self>,
    ) -> Option<Switched> {
        let outcome = self.switch_checked_source(path, request, None, cx)?;
        self.remember_pdf_choice(cx);
        Some(outcome)
    }

    pub(in crate::app::reading_pair) fn switch_checked_source(
        &mut self,
        path: &str,
        request: Request<'_>,
        baseline: Option<super::super::resume::Baseline<'_>>,
        cx: &mut Context<Self>,
    ) -> Option<Switched> {
        self.pending_draft_pdf = None;
        if !self.can_access_source(path, request)
            || source_key(path).is_none()
            || self.guard_dirty_inspector("并排编辑")
            || self.guard_paper_navigation(cx)
        {
            return None;
        }
        let line = match request {
            Request::Tree => None,
            Request::Search(hit) => Some(hit.line),
            Request::Linked(_) if !self.has_standalone_draft() && self.guard_source_draft(cx) => {
                return None;
            }
            Request::Linked(line) => line,
        };
        if self
            .reading_pair
            .as_ref()
            .is_some_and(|pair| same_source(&pair.path, path))
        {
            let editor = self.editor.as_ref()?;
            if !request.matches_editor(editor) {
                if self.editor_error.is_some() && !editor.dirty() {
                    self.conflicted_source_search(false, cx);
                } else {
                    self.stale_source_search(false, cx);
                }
                return None;
            }
            let preserve = matches!(request, Request::Linked(_))
                && (self.should_park_source()
                    || self.reading_pair.as_ref()?.source_document.is_some());
            if let Some(line) = line.filter(|_| !preserve) {
                self.jump_to_source_line(line, cx);
            }
            self.reveal_current_file(cx);
            return Some(Switched::Unchanged);
        }
        let session = self.session.as_ref()?;
        let paper = self.document.as_ref()?;
        let index = self.source_drafts.index(path);
        if baseline.is_some() && index.is_some() {
            return None;
        }
        let park = self.reading_pair.is_some() && self.should_park_source();
        if index.is_none() && park && self.source_drafts.0.len() >= LIMIT {
            self.status = Status {
                tone: Tone::Warn,
                message: format!("已有 {LIMIT} 份其他源码草稿，请先点「草稿」切回处理"),
            };
            return None;
        }
        let buffer = if let Some(index) = index {
            let draft = &self.source_drafts.0[index];
            if !request.matches_editor(&draft.editor) {
                if draft.clean_conflict() {
                    self.conflicted_source_search(true, cx);
                } else {
                    self.stale_source_search(false, cx);
                }
                return None;
            }
            let mut draft = self.source_drafts.0.remove(index)?;
            self.status = draft.check_disk(session);
            draft
        } else {
            match Buffer::read(session, path, &paper.path) {
                Ok(source) => source,
                Err(message) => {
                    self.status = Status {
                        tone: Tone::Error,
                        message,
                    };
                    return None;
                }
            }
        };
        let backup = if index.is_none() {
            if baseline
                .is_some_and(|expected| buffer.path != path || !expected.matches(&buffer.editor))
            {
                self.status = Status {
                    tone: Tone::Warn,
                    message: format!("上次对照的源码已变化，请重新选择 · {path}"),
                };
                cx.notify();
                return None;
            }
            if !request.matches_editor(&buffer.editor) {
                self.stale_source_search(false, cx);
                return None;
            }
            self.read_source_backup(&buffer.path, cx).ok()?
        } else {
            None
        };
        self.discard_inspector_edit();
        self.end_editor_typing_group();
        if park {
            if index.is_none() {
                let path = &self.reading_pair.as_ref()?.path;
                self.status = Status {
                    tone: Tone::Info,
                    message: if self.editor.as_ref().is_some_and(EditorDocument::dirty) {
                        format!("{path} 的未保存修改可从「草稿」切回")
                    } else {
                        format!("{path} 待核对，可从「草稿」切回")
                    },
                };
            }
            self.park_source();
        }
        if let Some(pair) = &mut self.reading_pair {
            pair.path = buffer.path;
            pair.source_document = buffer.document;
            pair.split.reset_gesture();
            let scroll = std::mem::take(&mut pair.anchors.scroll);
            pair.anchors = anchors::PageAnchors::default();
            pair.anchors.scroll = scroll;
            pair.navigator = Default::default();
            pair.margins = Default::default();
        } else {
            let mut anchors = anchors::PageAnchors::default();
            if let Some(pdf) = self.document.as_ref().and_then(|paper| paper.pdf.as_ref()) {
                anchors.scroll = pdf.scroll.clone();
            }
            self.reading_pair = Some(ReadingPair {
                path: buffer.path,
                sidebar_open: !self.restoring_reading,
                tool: PdfTool::Box,
                wire_return: None,
                split: split::Split::new(cx),
                paper_editor: self.editor.take(),
                paper_crlf: self.editor_crlf,
                source_document: buffer.document,
                anchors,
                navigator: Default::default(),
                margins: Default::default(),
            });
        }
        self.reset_shared_editor_state();
        self.component = buffer.component;
        self.editor = Some(buffer.editor);
        self.editor_crlf = buffer.crlf;
        self.editing = true;
        let outcome = if index.is_some() {
            self.editor_anchor = buffer.anchor;
            self.editor_error = buffer.error;
            self.editor_wrap = buffer.wrap;
            self.editor_scroll.set_offset(buffer.offset);
            self.editor_scroll_offset = -buffer.offset.y;
            if let Request::Search(hit) = request {
                self.jump_to_source_line(hit.line, cx);
            }
            Switched::Restored
        } else {
            let restored = backup.is_some();
            if let Some(draft) = backup {
                self.apply_source_backup(path, draft, None, cx);
            }
            if restored && self.should_park_source() {
                if !request.matches_editor(self.editor.as_ref()?) {
                    self.stale_source_search(true, cx);
                } else if let Request::Search(hit) = request {
                    self.jump_to_source_line(hit.line, cx);
                }
                Switched::Restored
            } else {
                self.jump_to_source_line(line.unwrap_or(1), cx);
                Switched::Loaded
            }
        };
        self.reveal_current_file(cx);
        self.clear_code_outline_for_document();
        self.reload_code_outline(cx);
        Some(outcome)
    }
}
