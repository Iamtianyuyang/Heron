use super::selection::{Details, Selection};
use super::*;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Action {
    Paper,
    Source,
    Note,
    Replace,
    Disconnect,
    Retry,
    Copy,
}

impl Action {
    pub(super) fn is_command(self) -> bool {
        matches!(self, Self::Note | Self::Replace | Self::Disconnect)
    }
}

#[derive(PartialEq)]
struct Stamp {
    selection: Selection,
    inspector_visible: bool,
    inspector_docked: bool,
    paper: u64,
    page: Option<usize>,
    failed_page: Option<pdf::Request>,
    highlight: u64,
    loading: bool,
    failure: bool,
    source: String,
    revision: u64,
    hash: String,
    dirty: bool,
}

pub(super) struct Event {
    stamp: Stamp,
    route: Option<Arc<route::Key>>,
    scope: Arc<()>,
}

impl Event {
    fn matches(&self, current: &Self) -> bool {
        Arc::ptr_eq(&self.scope, &current.scope)
            && self.stamp == current.stamp
            && match (&self.route, &current.route) {
                (None, None) => true,
                (Some(old), Some(new)) => Arc::ptr_eq(old, new),
                _ => false,
            }
    }
}

impl HeronApp {
    pub(in crate::app) fn inspector_failure(&self) -> Option<&str> {
        if let Some(error) = self.pdf_open_error() {
            return Some(error);
        }
        let pdf = self.document.as_ref()?.pdf.as_ref()?;
        pdf.error.as_deref().or_else(|| {
            if self.selected_code_id().is_none() {
                pdf.highlight_error.as_deref()
            } else {
                None
            }
        })
    }

    pub(super) fn inspector_loading(&self) -> bool {
        if self.inspector_failure().is_some() {
            return false;
        }
        self.document.as_ref().is_some_and(|paper| {
            paper.is_pdf
                && paper.pdf.as_ref().is_none_or(|pdf| {
                    !pdf.pages.contains_key(&pdf.current_page)
                        || (pdf.highlight_loading && self.selected_code_id().is_none())
                })
        })
    }

    pub(super) fn inspector_event(&self) -> Option<Event> {
        let pair = self.reading_pair.as_ref()?;
        let editor = self.editor.as_ref()?;
        let pdf = self.document.as_ref()?.pdf.as_ref();
        Some(Event {
            scope: pair.navigator.inspector.scope.clone(),
            stamp: Stamp {
                selection: self.inspector_selection()?,
                inspector_visible: pair.inspector_visible(),
                inspector_docked: pair.inspector_docked(),
                paper: self.pdf_generation,
                page: pdf.map(|pdf| pdf.current_page),
                failed_page: pdf.and_then(PdfViewerState::failed_page_request),
                highlight: self.pdf_highlight_request,
                loading: self.inspector_loading(),
                failure: self.inspector_failure().is_some(),
                source: pair.path.clone(),
                revision: editor.revision(),
                hash: editor.file_hash().to_owned(),
                dirty: editor.dirty(),
            },
            route: pair
                .navigator
                .current
                .as_ref()
                .map(|current| current.key.clone()),
        })
    }

    pub(super) fn rendered_inspector_event(&self) -> Option<Arc<Event>> {
        let cache = &self.reading_pair.as_ref()?.navigator.inspector;
        let event = self.inspector_event()?;
        let mut rendered = cache.rendered.borrow_mut();
        if let Some(old) = rendered.as_ref() {
            if old.matches(&event) {
                return Some(old.clone());
            }
        }
        let event = Arc::new(event);
        *rendered = Some(event.clone());
        Some(event)
    }

    pub(in crate::app) fn paper_action_guard(&self, cx: &Context<Self>) -> Option<&'static str> {
        if self.editing_paper_note() {
            Some("请在原文旁保存或取消批注")
        } else if self.editor_marked_range.is_some()
            || self.canvas.note_marked_range.is_some()
            || self.outline_marked_text_range().is_some()
            || self.mcp_ui.field.marked_range.is_some()
            || self
                .component
                .as_ref()
                .is_some_and(|component| component.state.read(cx).is_composing())
        {
            Some("请先完成输入法选字")
        } else if self.paper_box_active()
            || self.panel_gesture_active()
            || self.pending_draft_pdf.is_some()
            || self.confirming_file_reload()
            || self.window_close_confirming
            || self.window_close_waiting
            || self.window_close_error.is_some()
        {
            Some("请先完成当前操作")
        } else if self.inspector_has_unsaved_changes()
            || self.research_copy_open()
            || self.pair_menu_open()
            || self.search_open
            || self.canvas.active
            || self.center_view != CenterView::Document
        {
            Some("请先返回对照阅读")
        } else {
            None
        }
    }

    pub(super) fn inspector_guard(&self, cx: &Context<Self>) -> Option<&'static str> {
        if self.choosing_stroke() || self.sticky_hit_needed() {
            return Some("请先完成当前操作");
        }
        let guard = self.paper_action_guard(cx);
        if guard.is_some() || self.inspector_failure().is_some() {
            return guard;
        }
        if self.editor_error.is_some() {
            Some("请先在源码区处理文件冲突")
        } else if self.editor.as_ref().is_some_and(EditorDocument::dirty) {
            Some("请先保存源码，再定位或修改关联")
        } else {
            None
        }
    }

    pub(super) fn inspector_allowed(&self, action: Action, details: Option<&Details<'_>>) -> bool {
        let pdf = self.document.as_ref().and_then(|paper| paper.pdf.as_ref());
        if action == Action::Copy {
            return details.is_some_and(|details| !details.note.is_empty());
        }
        if action == Action::Retry {
            return !self.inspector_loading() && !pdf.is_some_and(|pdf| pdf.highlight_loading);
        }
        let Some(details) = details else {
            return false;
        };
        if self.inspector_failure().is_some() || self.inspector_loading() {
            return false;
        }
        let Some(region) = details.region else {
            return action == Action::Source
                && details
                    .code
                    .is_some_and(|code| self.cached_code_match(details.id, code));
        };
        let Some(link) = details.link else {
            let digest = self
                .document
                .as_ref()
                .and_then(|paper| paper.pdf_digest.as_ref());
            return action == Action::Note
                && region.theory.area.as_ref().is_some_and(|area| {
                    pdf.is_some_and(|pdf| area.page as usize == pdf.current_page + 1)
                        && digest.is_some_and(|digest| area.digest.eq_ignore_ascii_case(digest))
                });
        };
        match self.inspector_route() {
            Some(Route::OffPage { page, .. }) => {
                action == Action::Paper && pdf.is_some_and(|pdf| pdf.linked_page == Some(*page))
            }
            Some(Route::Located { .. }) => match action {
                Action::Paper | Action::Source => true,
                Action::Note => {
                    pdf.is_some()
                        && self.located_wire(&link.id)
                        && !self.snapshot_ui.checkpoint_paper_stale(&link.id)
                }
                Action::Replace | Action::Disconnect => {
                    pdf.is_some()
                        && !self.has_parked_source_drafts()
                        && !self.snapshot_ui.checkpoint_paper_stale(&link.id)
                        && self.editable_wire(link)
                }
                _ => false,
            },
            _ => false,
        }
    }

    pub(super) fn inspector_event_current(&self, event: &Event) -> bool {
        self.reading_pair
            .as_ref()
            .is_some_and(ReadingPair::inspector_visible)
            && self.paper_action_current(event)
    }

    fn paper_action_current(&self, event: &Event) -> bool {
        self.center_view == CenterView::Document
            && !self.canvas.active
            && self
                .inspector_event()
                .is_some_and(|now| event.matches(&now))
    }

    pub(super) fn run_toolbar_action(
        &mut self,
        event: &Event,
        action: Action,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.pdf_text_mode()
            && self.paper_action_current(event)
            && !self.inspector_owns_actions()
        {
            self.apply_paper_action(event, action, window, cx);
        }
    }

    pub(super) fn run_inspector_action(
        &mut self,
        event: &Event,
        action: Action,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.inspector_event_current(event)
            || (action.is_command() && !self.pdf_text_mode() && !self.inspector_owns_actions())
        {
            return;
        }
        self.apply_paper_action(event, action, window, cx);
    }

    fn apply_paper_action(
        &mut self,
        event: &Event,
        action: Action,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if action == Action::Retry && self.pdf_open_error().is_some() {
            self.retry_pdf(event.stamp.paper, None, cx);
            return;
        }
        if action != Action::Copy {
            if self.inspector_guard(cx).is_some()
                || self.guard_panel_toggle(cx)
                || self.guard_paper_navigation(cx)
                || self.guard_dirty_inspector("操作关联")
            {
                return;
            }
            self.prepare_paper_anchors();
            self.prepare_pair_route(cx);
            if !self.paper_action_current(event) {
                return;
            }
        }
        let details = self.inspector_details();
        if !self.inspector_allowed(action, details.as_ref()) {
            return;
        }
        match action {
            Action::Copy => {
                if let Some(details) = details {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(details.note.to_owned()));
                }
            }
            Action::Retry => self.retry_inspector(&event.stamp, cx),
            Action::Note => {
                self.edit_selected_paper_note(window, cx);
                if self.editing_paper_note() {
                    self.reveal_pair_side(false, cx);
                }
            }
            Action::Replace | Action::Disconnect => {
                self.choose_wire_command(action == Action::Replace, window, cx);
            }
            Action::Source if self.selected_code_id().is_some() => {
                let Some(code) = details.and_then(|item| item.code) else {
                    return;
                };
                if !self.matches_code_anchor(code) {
                    return;
                }
                let line = code.start;
                self.reveal_pair_side(true, cx);
                self.jump_to_source_line(line, cx);
                self.request_source_alignment();
                self.focus_source(window, cx);
            }
            Action::Paper | Action::Source => {
                if let Some(key) = &event.route {
                    self.locate_pair_side(key, action == Action::Source, window, cx);
                    if action == Action::Source && self.component.is_some() {
                        self.focus_source(window, cx);
                    }
                }
            }
        }
    }

    fn retry_inspector(&mut self, stamp: &Stamp, cx: &mut Context<Self>) {
        if let Some(request) = stamp.failed_page {
            self.retry_pdf(stamp.paper, Some(request), cx);
        }
        let pdf = self.document.as_ref().and_then(|paper| paper.pdf.as_ref());
        if self.selected_code_id().is_none() && pdf.is_some_and(|pdf| pdf.highlight_error.is_some())
        {
            self.sync_pdf_selection_inner(cx, false);
        }
        if let Some(pair) = &mut self.reading_pair {
            pair.navigator.current = None;
            pair.navigator.inspector.scope = Arc::default();
        }
        self.prepare_pair_route(cx);
        cx.notify();
    }
}
