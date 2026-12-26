use super::*;

// The ordinary PDF loader validates the document generation. A choice can also
// become obsolete without changing the file (another search, link or revision).
pub(super) struct Pending {
    hit: Hit,
    search: u64,
    paper: u64,
    selection: (Option<String>, Option<String>),
    source: Option<(String, u64, TextRange)>,
}

impl HeronApp {
    fn association_source_position(&self) -> Option<(String, u64, TextRange)> {
        let pair = self.reading_pair.as_ref()?;
        let editor = self.editor.as_ref()?;
        Some((pair.path.clone(), editor.revision(), editor.selection()))
    }

    pub(in crate::app) fn cancel_association_pdf(&mut self) {
        self.desk.associations.pending = None;
    }

    fn association_blocked(&mut self, cx: &mut Context<Self>) -> bool {
        if self.center_view != CenterView::Document
            || self.canvas.active
            || self.pending_draft_pdf.is_some()
            || self.research_copy_open()
            || self.guard_panel_toggle(cx)
        {
            self.status = Status {
                tone: Tone::Warn,
                message: "请先完成当前操作，再定位关联".into(),
            };
            return true;
        }
        if self.guard_paper_navigation(cx)
            || self.guard_dirty_inspector("定位关联")
            || self.guard_dirty_canvas_note("定位关联")
            || self.guard_dirty_writing("定位关联")
            || self.guard_project_buffers(cx)
        {
            return true;
        }
        if self.editor_error.is_some() || self.has_parked_source_drafts() {
            self.status = Status {
                tone: Tone::Warn,
                message: "请先核对源码冲突或本地草稿，再定位关联".into(),
            };
            return true;
        }
        false
    }

    pub(in crate::app) fn choose_association(
        &mut self,
        hit: Hit,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        if !self.search_open
            || self.search_mode != SearchMode::Associations
            || self.search_loading
            || self.search_marked_range.is_some()
        {
            return;
        }
        self.navigate_association(hit, window, cx);
    }

    pub(in crate::app) fn navigate_association(
        &mut self,
        hit: Hit,
        mut window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        let Some((link, region)) = self
            .session
            .as_ref()
            .and_then(|session| hit.resolve(session))
        else {
            if self.search_open {
                self.refresh_search(cx);
            }
            return;
        };
        let paper = region.theory.path.clone();
        let source = link.code.path.clone();
        if self.association_blocked(cx) {
            if self.search_open {
                self.search_error = Some(self.status.message.clone());
            }
            cx.notify();
            return;
        }
        if same_source(&paper, &source) || self.source_recovery.available(&source) {
            let message = "请先核对目标源码路径或恢复该文件的本地草稿".to_string();
            if self.search_open {
                self.search_error = Some(message);
            } else {
                self.status = Status {
                    tone: Tone::Warn,
                    message,
                };
            }
            cx.notify();
            return;
        }
        if self.search_open {
            self.close_search(window.as_deref_mut(), cx);
        }
        cx.notify();
        let current =
            self.can_pair_source() && self.document.as_ref().is_some_and(|doc| doc.path == paper);
        if !current {
            // All drafts were checked above. A clean standalone source can still
            // carry a draft origin and would otherwise start a second PDF route.
            self.open_document_without_draft_switch(&paper, cx);
        }
        let Some(doc) = &self.document else { return };
        if doc.path != paper || doc.error.is_some() {
            return;
        }
        if doc.is_pdf && doc.pdf.is_none() {
            self.desk.associations.pending = Some(Pending {
                hit,
                search: self.search_generation,
                paper: self.pdf_generation,
                selection: (self.selected_region.clone(), self.selected_link.clone()),
                source: self.association_source_position(),
            });
            if let Some(window) = window {
                window.focus(&self.root_focus, cx);
            }
            return;
        }
        if self.locate_association(&hit, cx) {
            if let Some(window) = window {
                self.focus_source(window, cx);
            }
        }
    }

    pub(in crate::app) fn finish_association_pdf(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(pending) = self.desk.associations.pending.take() else {
            return false;
        };
        if pending.search != self.search_generation
            || pending.paper != self.pdf_generation
            || self.selected_region != pending.selection.0
            || self.selected_link != pending.selection.1
            || self.search_open
            || self.association_source_position() != pending.source
            || self.association_blocked(cx)
        {
            return false;
        }
        // This choice owns the reveal even when verification fails. The normal
        // unpaired reader can otherwise highlight an earlier unverified area.
        self.locate_association(&pending.hit, cx);
        true
    }

    fn locate_association(&mut self, hit: &Hit, cx: &mut Context<Self>) -> bool {
        let Some((link, region)) = self
            .session
            .as_ref()
            .and_then(|session| hit.resolve(session))
        else {
            return false;
        };
        let Some(doc) = &self.document else {
            return false;
        };
        if doc.path != region.theory.path || !self.can_pair_source() {
            return false;
        }
        if let Some(pdf) = &doc.pdf {
            if !region.theory.area.as_ref().is_some_and(|area| {
                (1..=pdf.document.page_count()).contains(&(area.page as usize))
                    && doc
                        .pdf_digest
                        .as_ref()
                        .is_some_and(|digest| area.digest.eq_ignore_ascii_case(digest))
            }) {
                self.status = Status {
                    tone: Tone::Warn,
                    message: "原文位置待核对，请重新选择关联".into(),
                };
                return false;
            }
        }
        let id = link.id.clone();
        let path = link.code.path.clone();
        if !self.load_paired_source(&path, None, cx)
            || self.editor_error.is_some()
            || self.editor.as_ref().is_none_or(EditorDocument::dirty)
            || self
                .reading_pair
                .as_ref()
                .is_none_or(|pair| pair.path != path)
            || !self.select_link_in_memory(&id, cx)
        {
            return false;
        }
        self.queue_current_reading_selection(cx);
        self.dismiss_pair_drawer(cx);
        self.reveal_pair_side(false, cx);
        self.reveal_pair_side(true, cx);
        self.restore_tree_target(cx);
        if self.located_wire(&id) {
            if let Some((line, _)) = self.highlight {
                self.scroll_markdown_to_line(line as u32);
            }
        } else {
            self.status = Status {
                tone: Tone::Warn,
                message: "关联位置待核对".into(),
            };
        }
        true
    }
}
