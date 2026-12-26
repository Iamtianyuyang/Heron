use std::ops::Range;
use std::sync::Arc;

use gpui::{
    div, fill, list, point, prelude::*, px, relative, rgb, rgba, size, AnyElement, Bounds, Context,
    CursorStyle, Element, ElementId, ElementInputHandler, Entity, GlobalElementId, Hsla,
    InspectorElementId, IntoElement, LayoutId, MouseButton, PaintQuad, SharedString, Style,
    TextRun, UTF16Selection, Window,
};
use heron_app::{
    clean_markdown, validate_draft_title, DraftDocument, DraftEntry, WritingContext,
    DRAFT_CONFLICT_MESSAGE, INVALID_DRAFT_TITLE_MESSAGE,
};
use heron_editor::{EditorDocument, Position, TextRange};
use heron_markdown::MarkdownModel;

use super::{
    code_font, next_char_boundary, offset_from_utf16, offset_to_utf16, previous_char_boundary,
    CenterView, EditorTextElement, HeronApp, Status, Tone,
};
use crate::app::design::{controls, tokens};
use crate::app::shell::{rail, toolbar, Workspace};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum WritingField {
    NewTitle,
    ExportTitle,
}

#[derive(Clone, Debug)]
pub(super) struct WritingDocumentState {
    pub(super) path: String,
    pub(super) title: String,
    pub(super) sha256: String,
    pub(super) has_bom: bool,
    pub(super) bytes: u64,
    pub(super) baseline_text: String,
    pub(super) saved: bool,
}

#[cfg(test)]
mod tests;

#[derive(Default)]
pub(super) struct WritingUiState {
    parked_editor: Option<(String, SavedDocumentEditor)>,
    pub(super) drafts: Vec<DraftEntry>,
    pub(super) drafts_loaded: bool,
    pub(super) drafts_loading: bool,
    pub(super) drafts_error: Option<String>,
    pub(super) drafts_truncated: bool,
    list_request: u64,
    pub(super) document: Option<WritingDocumentState>,
    pub(super) opening_path: Option<String>,
    pub(super) saving: bool,
    pub(super) creating: bool,
    pub(super) exporting: bool,
    pub(super) reloading: bool,
    pub(super) error: Option<String>,
    pub(super) new_title_error: Option<String>,
    pub(super) export_error: Option<String>,
    pub(super) export_notice: Option<String>,
    pub(super) preview_open: bool,
    pub(super) preview_source: String,
    pub(super) preview_model: Option<Arc<MarkdownModel>>,
    pub(super) preview_error: Option<String>,
    pub(super) active_field: Option<WritingField>,
    pub(super) new_title: String,
    pub(super) export_title: String,
    title_cursor: usize,
    title_anchor: Option<usize>,
    title_marked_range: Option<Range<usize>>,
    title_last_layout: Option<gpui::ShapedLine>,
    title_last_bounds: Option<Bounds<gpui::Pixels>>,
    doc_request: u64,
    save_request: u64,
    export_request: u64,
}

impl WritingUiState {
    pub(super) fn clear_input_focus(&mut self) {
        self.active_field = None;
        self.title_cursor = 0;
        self.title_anchor = None;
        self.title_marked_range = None;
        self.title_last_layout = None;
        self.title_last_bounds = None;
    }

    fn clear_preview(&mut self) {
        self.preview_source.clear();
        self.preview_model = None;
        self.preview_error = None;
    }
}

pub(super) struct SavedDocumentEditor {
    pub(super) editor: EditorDocument,
    error: Option<String>,
    component: Option<super::editor::Component>,
    anchor: Option<Position>,
    offset: gpui::Point<gpui::Pixels>,
    wrap: super::editor::WrapMap,
    pub(super) editing: bool,
    pub(super) crlf: bool,
}

impl HeronApp {
    fn take_page_editor(&mut self) -> Option<SavedDocumentEditor> {
        self.end_editor_typing_group();
        Some(SavedDocumentEditor {
            editor: self.editor.take()?,
            error: self.editor_error.take(),
            component: self.component.take(),
            editing: self.editing,
            crlf: self.editor_crlf,
            anchor: self.editor_anchor,
            offset: self.editor_scroll.offset(),
            wrap: std::mem::take(&mut self.editor_wrap),
        })
    }

    fn restore_page_editor(&mut self, saved: SavedDocumentEditor) {
        self.editor = Some(saved.editor);
        self.editor_error = saved.error;
        self.component = saved.component;
        self.editing = saved.editing;
        self.editor_crlf = saved.crlf;
        self.editor_anchor = saved.anchor;
        self.editor_wrap = saved.wrap;
        self.editor_scroll.set_offset(saved.offset);
        self.editor_scroll_offset = -saved.offset.y;
        self.editor_focus_was_active = false;
    }

    pub(super) fn on_project_loaded_writing(&mut self, cx: &mut Context<Self>) {
        self.refresh_writing_drafts(cx);
    }

    pub(super) fn reset_writing_for_project(&mut self) {
        self.writing_generation = self.writing_generation.wrapping_add(1);
        self.writing_ui = WritingUiState::default();
        self.writing_preview_list.reset(0);
        self.saved_document_editor = None;
        self.reload_document_on_return = false;
    }

    pub(super) fn writing_has_unsaved_changes(&self) -> bool {
        if self.center_view != CenterView::Writing || !self.editing {
            return false;
        }
        let Some(document) = self.writing_ui.document.as_ref() else {
            return false;
        };
        self.editor
            .as_ref()
            .is_some_and(|editor| editor.text() != document.baseline_text)
    }

    pub(super) fn guard_dirty_writing(&mut self, destination: &str) -> bool {
        if self.writing_ui.saving {
            self.status = Status {
                tone: Tone::Warn,
                message: format!("正在保存草稿，请稍后再{destination}。"),
            };
            return true;
        }
        if !self.writing_has_unsaved_changes() {
            return false;
        }
        self.status = Status {
            tone: Tone::Warn,
            message: format!(
                "当前草稿有未保存修改，已保留草稿；请先保存（Ctrl+S）再{destination}。"
            ),
        };
        true
    }

    pub(super) fn refresh_writing_drafts(&mut self, cx: &mut Context<Self>) {
        let Some((root, session_generation)) = self
            .session
            .as_ref()
            .map(|session| (session.root().to_path_buf(), session.generation()))
        else {
            return;
        };
        let generation = self.writing_generation;
        let request = self.writing_ui.list_request.wrapping_add(1);
        self.writing_ui.list_request = request;
        self.writing_ui.drafts_loading = true;
        self.writing_ui.drafts_error = None;
        let task = cx.background_executor().spawn(async move {
            let context = WritingContext::new(&root, session_generation)
                .map_err(|error| error.to_string())?;
            context
                .list_drafts(session_generation)
                .map_err(|error| error.to_string())
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if generation != this.writing_generation || request != this.writing_ui.list_request
                {
                    return;
                }
                this.writing_ui.drafts_loading = false;
                this.writing_ui.drafts_loaded = true;
                match result {
                    Ok(listing) => {
                        this.writing_ui.drafts = listing.entries;
                        this.writing_ui.drafts_truncated = listing.truncated;
                        this.writing_ui.drafts_error = None;
                    }
                    Err(error) => {
                        this.writing_ui.drafts_error = Some(error);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn begin_writing_view(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.guard_source_draft(cx) {
            return false;
        }
        if self.editing && self.editor.as_ref().is_some_and(|editor| editor.dirty()) {
            self.status = Status {
                tone: Tone::Warn,
                message: "当前文件有未保存修改，请先保存（Ctrl+S）再切换到写作".to_string(),
            };
            cx.notify();
            return false;
        }
        if self.guard_dirty_inspector("切换到写作") {
            cx.notify();
            return false;
        }
        self.discard_inspector_edit();
        self.saved_document_editor = self.take_page_editor();
        self.reset_shared_editor_state();
        self.center_view = CenterView::Writing;
        self.algorithm_ui.clear_input_focus();
        if let Some((_, saved)) = self.writing_ui.parked_editor.take().filter(|(path, _)| {
            self.writing_ui
                .document
                .as_ref()
                .is_some_and(|doc| &doc.path == path)
        }) {
            self.restore_page_editor(saved);
        } else if self.writing_ui.document.is_some() {
            self.restore_writing_editor_from_baseline();
        }
        if self.writing_ui.preview_open && self.editor.is_some() {
            self.refresh_writing_preview();
            window.focus(&self.root_focus, cx);
        } else if self.editing && self.editor.is_some() {
            self.focus_writing_editor(window, cx);
        } else {
            window.focus(&self.root_focus, cx);
        }
        self.refresh_writing_drafts(cx);
        cx.notify();
        true
    }

    pub(super) fn leave_writing_view(&mut self) {
        // Quick Open can leave Writing without going through the tab switcher.
        if self.status.page_result().is_some() {
            self.status = Status::ready();
        }
        // A late read or create must not replace the editor after a round trip.
        if self.writing_ui.opening_path.take().is_some()
            || self.writing_ui.creating
            || self.writing_ui.reloading
        {
            self.writing_ui.doc_request = self.writing_ui.doc_request.wrapping_add(1);
            self.writing_ui.creating = false;
            self.writing_ui.reloading = false;
        }
        let editor = self.take_page_editor();
        self.writing_ui.parked_editor = self
            .writing_ui
            .document
            .as_ref()
            .map(|doc| doc.path.clone())
            .zip(editor);
        self.reset_shared_editor_state();
        self.writing_ui.clear_input_focus();
        self.editing = false;
        self.editor_crlf = false;
        if self.reload_document_on_return {
            self.saved_document_editor = None;
        } else if let Some(saved) = self.saved_document_editor.take() {
            self.restore_page_editor(saved);
        }
    }

    pub(super) fn finish_pending_document_reload(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.reload_document_on_return {
            return false;
        }
        self.reload_document_on_return = false;
        self.saved_document_editor = None;
        let Some(path) = self.document.as_ref().map(|document| document.path.clone()) else {
            return false;
        };
        self.center_view = CenterView::Document;
        self.open_document(&path, cx);
        if !self.editing || self.editor.is_none() {
            window.focus(&self.root_focus, cx);
        }
        cx.notify();
        true
    }

    fn restore_writing_editor_from_baseline(&mut self) {
        let Some(document) = self.writing_ui.document.clone() else {
            return;
        };
        let mut bytes =
            Vec::with_capacity(document.baseline_text.len() + usize::from(document.has_bom) * 3);
        if document.has_bom {
            bytes.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
        }
        bytes.extend_from_slice(document.baseline_text.as_bytes());
        let Ok(mut editor) = EditorDocument::from_bytes(&bytes) else {
            return;
        };
        let _ = editor.set_selection(TextRange::cursor(Position::default()));
        self.editor_crlf = document.baseline_text.contains("\r\n");
        self.editor = Some(editor);
        self.editing = true;
        self.editor_focus_was_active = false;
    }

    pub(super) fn reset_shared_editor_state(&mut self) {
        if self.status.tone == Tone::EditorSaved {
            self.status = Status::ready();
        }
        self.editor = None;
        self.editor_error = None;
        self.editor_reload = None;
        self.editor_anchor = None;
        self.editor_marked_range = None;
        self.editor_last_bounds = None;
        self.editor_scroll.set_offset(point(px(0.), px(0.)));
        self.editor_scroll_offset = px(0.);
        self.editor_selecting = false;
        self.editor_typing_group = false;
        self.editor_focus_was_active = false;
        self.editor_visible_layouts.clear();
        self.editor_wrap = Default::default();
        self.editor_syntax = Default::default();
        self.component = None;
    }

    // A request number orders disk operations. The editor revision also changes
    // for typing and undo while the *same* request is still pending.
    fn writing_revision(&self) -> Option<u64> {
        self.editor.as_ref().map(EditorDocument::revision)
    }

    fn writing_input_changed(&self, revision: Option<u64>) -> bool {
        self.writing_revision() != revision
            || self.editor_marked_range.is_some()
            || self.writing_marked_text_range().is_some()
    }

    fn apply_writing_document(&mut self, document: DraftDocument) -> Result<(), String> {
        let mut editor = EditorDocument::from_bytes(&document.bytes)
            .map_err(|error| format!("无法建立编辑器：{error}"))?;
        let _ = editor.set_selection(TextRange::cursor(Position::default()));
        self.reset_shared_editor_state();
        self.editor_crlf = document.text.contains("\r\n");
        self.editor = Some(editor);
        self.editing = true;
        self.writing_ui.parked_editor = None;
        self.writing_ui.document = Some(WritingDocumentState {
            path: document.path.clone(),
            title: document.title.clone(),
            sha256: document.sha256,
            has_bom: document.has_bom,
            bytes: document.bytes.len() as u64,
            baseline_text: document.text,
            saved: false,
        });
        self.writing_ui.opening_path = None;
        self.writing_ui.error = None;
        self.writing_ui.export_error = None;
        self.writing_ui.export_notice = None;
        if self.writing_ui.preview_open {
            self.refresh_writing_preview();
        } else {
            self.writing_ui.clear_preview();
        }
        Ok(())
    }

    pub(super) fn open_writing_draft(
        &mut self,
        path: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .writing_ui
            .document
            .as_ref()
            .is_some_and(|document| document.path == path)
        {
            if self.writing_ui.preview_open {
                window.focus(&self.root_focus, cx);
            } else {
                self.focus_writing_editor(window, cx);
            }
            return;
        }
        if self.guard_dirty_writing("切换草稿") {
            cx.notify();
            return;
        }
        if self.writing_ui.saving || self.writing_ui.reloading || self.writing_ui.creating {
            self.status = Status {
                tone: Tone::Warn,
                message: "正在处理当前草稿，请稍候再切换".to_string(),
            };
            cx.notify();
            return;
        }
        let Some((root, session_generation)) = self
            .session
            .as_ref()
            .map(|session| (session.root().to_path_buf(), session.generation()))
        else {
            return;
        };
        let generation = self.writing_generation;
        let revision = self.writing_revision();
        let request = self.writing_ui.doc_request.wrapping_add(1);
        self.writing_ui.doc_request = request;
        self.writing_ui.opening_path = Some(path.clone());
        self.writing_ui.error = None;
        self.writing_ui.clear_input_focus();
        let task_path = path.clone();
        let task = cx.background_executor().spawn(async move {
            let context = WritingContext::new(&root, session_generation)
                .map_err(|error| error.to_string())?;
            context
                .read_draft(session_generation, &task_path)
                .map_err(|error| error.to_string())
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |this, window, cx| {
                if generation != this.writing_generation
                    || request != this.writing_ui.doc_request
                    || this.center_view != CenterView::Writing
                {
                    return;
                }
                this.writing_ui.opening_path = None;
                if result.is_ok() && this.writing_input_changed(revision) {
                    this.status = Status {
                        tone: Tone::Warn,
                        message: "已保留刚才的输入，仍在编辑原稿。".into(),
                    };
                    cx.notify();
                    return;
                }
                match result {
                    Ok(document) => match this.apply_writing_document(document) {
                        Ok(()) => {
                            let (path, title, bytes) = this
                                .writing_ui
                                .document
                                .as_ref()
                                .map(|document| {
                                    (
                                        document.path.clone(),
                                        document.title.clone(),
                                        document.bytes,
                                    )
                                })
                                .unwrap_or_default();
                            this.status = Status {
                                tone: Tone::Info,
                                message: format!("已打开草稿 {title} · {bytes} 字节 · {path}"),
                            };
                            if this.writing_ui.preview_open {
                                window.focus(&this.root_focus, cx);
                            } else {
                                this.focus_writing_editor(window, cx);
                            }
                        }
                        Err(error) => {
                            this.writing_ui.error = Some(error.clone());
                            this.status = Status {
                                tone: Tone::Error,
                                message: error,
                            };
                        }
                    },
                    Err(error) => {
                        this.writing_ui.error = Some(error.clone());
                        this.status = Status {
                            tone: Tone::Error,
                            message: error,
                        };
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn toggle_writing_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.writing_ui.document.is_none() || self.editor.is_none() {
            self.status = Status {
                tone: Tone::Info,
                message: "请先打开或新建一份草稿".to_string(),
            };
            cx.notify();
            return;
        }
        if self.writing_ui.preview_open {
            self.writing_ui.preview_open = false;
            self.writing_ui.preview_error = None;
            self.focus_writing_editor(window, cx);
        } else {
            self.writing_ui.preview_open = true;
            self.writing_ui.clear_input_focus();
            self.refresh_writing_preview();
            window.focus(&self.root_focus, cx);
            cx.notify();
        }
    }

    fn refresh_writing_preview(&mut self) {
        let Some(document) = self.writing_ui.document.as_ref() else {
            self.writing_ui.clear_preview();
            self.writing_preview_list.reset(0);
            return;
        };
        let path = document.path.clone();
        let source = self
            .editor
            .as_ref()
            .map(EditorDocument::text)
            .unwrap_or_else(|| document.baseline_text.clone());
        let clean = clean_markdown(&source);
        self.writing_ui.preview_source = clean.clone();
        self.writing_ui.preview_error = None;
        match MarkdownModel::parse_for_path(clean, &path) {
            Ok(model) => {
                let count = model.blocks().len();
                self.writing_ui.preview_model = Some(Arc::new(model));
                self.writing_preview_list.reset(count);
            }
            Err(error) => {
                self.writing_ui.preview_model = None;
                self.writing_ui.preview_error = Some(format!("预览解析失败：{error}"));
                self.writing_preview_list.reset(0);
            }
        }
    }

    pub(super) fn save_writing(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.center_view != CenterView::Writing {
            return;
        }
        let Some(document) = self.writing_ui.document.clone() else {
            self.status = Status {
                tone: Tone::Info,
                message: "请先打开或新建一份草稿".to_string(),
            };
            cx.notify();
            return;
        };
        if self.writing_ui.saving || self.writing_ui.creating || self.writing_ui.reloading {
            return;
        }
        self.end_editor_typing_group();
        let Some(editor) = self.editor.as_ref() else {
            return;
        };
        let text = editor.text();
        if text == document.baseline_text && self.writing_ui.error.is_none() {
            self.writing_ui.error = None;
            self.status = Status {
                tone: Tone::EditorSaved,
                message: "没有需要保存的修改".to_string(),
            };
            cx.notify();
            return;
        }
        let Some((root, session_generation)) = self
            .session
            .as_ref()
            .map(|session| (session.root().to_path_buf(), session.generation()))
        else {
            return;
        };
        let generation = self.writing_generation;
        if self.writing_ui.opening_path.take().is_some() {
            self.writing_ui.doc_request = self.writing_ui.doc_request.wrapping_add(1);
        }
        let doc_request = self.writing_ui.doc_request;
        let request = self.writing_ui.save_request.wrapping_add(1);
        self.writing_ui.save_request = request;
        self.writing_ui.saving = true;
        self.writing_ui.error = None;
        let path = document.path.clone();
        let expected_sha256 = document.sha256.clone();
        let submitted_text = text.clone();
        let task_path = path.clone();
        let task = cx.background_executor().spawn(async move {
            let context = WritingContext::new(&root, session_generation)
                .map_err(|error| error.to_string())?;
            context
                .save_draft(session_generation, &task_path, &expected_sha256, &text)
                .map_err(|error| error.to_string())
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if generation != this.writing_generation
                    || request != this.writing_ui.save_request
                    || doc_request != this.writing_ui.doc_request
                {
                    return;
                }
                if this
                    .writing_ui
                    .document
                    .as_ref()
                    .map(|document| document.path.as_str())
                    != Some(path.as_str())
                {
                    return;
                }
                this.writing_ui.saving = false;
                match result {
                    Ok(saved) => {
                        let bytes = saved.bytes.len() as u64;
                        let same_open_document = this.document.as_ref().is_some_and(|document| {
                            super::normalize_path(&document.path)
                                == super::normalize_path(&saved.path)
                        });
                        if let Some(document) = this.writing_ui.document.as_mut() {
                            document.sha256 = saved.sha256;
                            document.has_bom = saved.has_bom;
                            document.bytes = bytes;
                            document.baseline_text = submitted_text;
                            document.saved = true;
                        }
                        if same_open_document {
                            this.reload_document_on_return = true;
                            this.saved_document_editor = None;
                        }
                        this.writing_ui.error = None;
                        this.writing_ui.export_error = None;
                        this.status = if this.writing_has_unsaved_changes() {
                            Status {
                                tone: Tone::Warn,
                                message: "上次提交的内容已保存，后续修改仍需保存。".into(),
                            }
                        } else {
                            Status {
                                tone: Tone::EditorSaved,
                                message: format!("已保存 {path} · {bytes} 字节"),
                            }
                        };
                        this.refresh_writing_drafts(cx);
                    }
                    Err(error) => {
                        this.writing_ui.error = Some(error.clone());
                        this.status = Status {
                            tone: Tone::Error,
                            message: error,
                        };
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn reload_writing_from_disk(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(document) = self.writing_ui.document.as_ref() else {
            return;
        };
        if self.writing_ui.saving || self.writing_ui.reloading || self.writing_ui.creating {
            return;
        }
        let path = document.path.clone();
        let Some((root, session_generation)) = self
            .session
            .as_ref()
            .map(|session| (session.root().to_path_buf(), session.generation()))
        else {
            return;
        };
        let generation = self.writing_generation;
        let revision = self.writing_revision();
        let request = self.writing_ui.doc_request.wrapping_add(1);
        self.writing_ui.doc_request = request;
        self.writing_ui.opening_path = None;
        self.writing_ui.reloading = true;
        // Leave the recovery action available until a read actually succeeds.
        self.writing_ui.export_error = None;
        self.writing_ui.clear_input_focus();
        let task_path = path.clone();
        let task = cx.background_executor().spawn(async move {
            let context = WritingContext::new(&root, session_generation)
                .map_err(|error| error.to_string())?;
            context
                .read_draft(session_generation, &task_path)
                .map_err(|error| error.to_string())
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |this, window, cx| {
                if generation != this.writing_generation || request != this.writing_ui.doc_request {
                    return;
                }
                this.writing_ui.reloading = false;
                if this.center_view != CenterView::Writing {
                    return;
                }
                if result.is_ok() && this.writing_input_changed(revision) {
                    this.status = Status {
                        tone: Tone::Warn,
                        message: "已保留刚才的输入，未载入外部版本。".into(),
                    };
                    cx.notify();
                    return;
                }
                match result {
                    Ok(document) => match this.apply_writing_document(document) {
                        Ok(()) => {
                            this.status = Status {
                                tone: Tone::Success,
                                message: format!("已重新读取 {path}（外部版本）"),
                            };
                            if this.writing_ui.preview_open {
                                window.focus(&this.root_focus, cx);
                            } else {
                                this.focus_writing_editor(window, cx);
                            }
                        }
                        Err(error) => {
                            this.writing_ui.error = Some(error.clone());
                            this.status = Status {
                                tone: Tone::Error,
                                message: error,
                            };
                        }
                    },
                    Err(error) => {
                        this.writing_ui.error = Some(error.clone());
                        this.status = Status {
                            tone: Tone::Error,
                            message: error,
                        };
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn create_writing_draft(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.center_view != CenterView::Writing
            || self.writing_ui.creating
            || self.writing_ui.saving
            || self.writing_ui.reloading
        {
            return;
        }
        if self.guard_dirty_writing("新建草稿") {
            cx.notify();
            return;
        }
        let raw_title = self.writing_ui.new_title.clone();
        let title = match validate_draft_title(&raw_title) {
            Ok(title) => title,
            Err(error) => {
                let message = error.to_string();
                self.writing_ui.new_title_error = Some(message.clone());
                self.status = Status {
                    tone: Tone::Error,
                    message: message.clone(),
                };
                if message == INVALID_DRAFT_TITLE_MESSAGE {
                    self.writing_ui.clear_input_focus();
                }
                cx.notify();
                return;
            }
        };
        let Some((root, session_generation)) = self
            .session
            .as_ref()
            .map(|session| (session.root().to_path_buf(), session.generation()))
        else {
            return;
        };
        let generation = self.writing_generation;
        let revision = self.writing_revision();
        let request = self.writing_ui.doc_request.wrapping_add(1);
        self.writing_ui.doc_request = request;
        self.writing_ui.opening_path = None;
        self.writing_ui.creating = true;
        self.writing_ui.new_title_error = None;
        self.writing_ui.error = None;
        self.writing_ui.export_error = None;
        self.writing_ui.export_notice = None;
        let task_title = title.clone();
        let task = cx.background_executor().spawn(async move {
            let context = WritingContext::new(&root, session_generation)
                .map_err(|error| error.to_string())?;
            context
                .create_draft(session_generation, &task_title, "")
                .map_err(|error| error.to_string())
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |this, window, cx| {
                if generation != this.writing_generation {
                    return;
                }
                if request != this.writing_ui.doc_request {
                    if result.is_ok() && this.center_view == CenterView::Writing {
                        this.refresh_writing_drafts(cx);
                    }
                    return;
                }
                this.writing_ui.creating = false;
                if this.center_view != CenterView::Writing {
                    return;
                }
                match result {
                    Ok(document) => {
                        let path = document.path.clone();
                        if this.writing_input_changed(revision)
                            || this.writing_ui.new_title != raw_title
                        {
                            this.status = Status {
                                tone: Tone::Warn,
                                message: format!("已新建 {path}。为保留刚才的输入，未切换草稿。"),
                            };
                            this.refresh_writing_drafts(cx);
                            return;
                        }
                        this.writing_ui.preview_open = false;
                        match this.apply_writing_document(document) {
                            Ok(()) => {
                                this.writing_ui.new_title.clear();
                                this.writing_ui.clear_input_focus();
                                this.writing_ui.new_title_error = None;
                                this.status = Status {
                                    tone: Tone::Success,
                                    message: format!("已新建草稿 {path}"),
                                };
                                this.focus_writing_editor(window, cx);
                                this.refresh_writing_drafts(cx);
                            }
                            Err(error) => {
                                this.writing_ui.new_title_error = Some(error.clone());
                                this.writing_ui.error = Some(error.clone());
                                this.status = Status {
                                    tone: Tone::Error,
                                    message: error,
                                };
                            }
                        }
                    }
                    Err(error) => {
                        this.writing_ui.new_title_error = Some(error.clone());
                        this.status = Status {
                            tone: Tone::Error,
                            message: error,
                        };
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn export_writing_draft(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.center_view != CenterView::Writing || self.writing_ui.exporting {
            return;
        }
        let Some(document) = self.writing_ui.document.clone() else {
            self.writing_ui.export_error = Some("请先打开一份草稿".to_string());
            self.status = Status {
                tone: Tone::Warn,
                message: "请先打开一份草稿".to_string(),
            };
            cx.notify();
            return;
        };
        if self.guard_dirty_writing("导出纯 Markdown") {
            self.writing_ui.export_error =
                Some("请先保存当前草稿，再导出纯 Markdown。".to_string());
            cx.notify();
            return;
        }
        let raw_title = self.writing_ui.export_title.clone();
        let export_title = match validate_draft_title(&raw_title) {
            Ok(title) => title,
            Err(error) => {
                let message = error.to_string();
                self.writing_ui.export_error = Some(message.clone());
                self.status = Status {
                    tone: Tone::Error,
                    message,
                };
                cx.notify();
                return;
            }
        };
        let Some((root, session_generation)) = self
            .session
            .as_ref()
            .map(|session| (session.root().to_path_buf(), session.generation()))
        else {
            return;
        };
        let generation = self.writing_generation;
        let request = self.writing_ui.export_request.wrapping_add(1);
        self.writing_ui.export_request = request;
        self.writing_ui.exporting = true;
        self.writing_ui.export_error = None;
        self.writing_ui.export_notice = None;
        let source_path = document.path.clone();
        let task_path = source_path.clone();
        let task_title = export_title.clone();
        let task = cx.background_executor().spawn(async move {
            let context = WritingContext::new(&root, session_generation)
                .map_err(|error| error.to_string())?;
            context
                .export_draft(session_generation, &task_path, &task_title)
                .map_err(|error| error.to_string())
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if generation != this.writing_generation
                    || request != this.writing_ui.export_request
                {
                    return;
                }
                this.writing_ui.exporting = false;
                let still_current = this
                    .writing_ui
                    .document
                    .as_ref()
                    .is_some_and(|document| document.path == source_path);
                match result {
                    Ok(exported) => {
                        let path = exported.path.clone();
                        let bytes = exported.bytes.len() as u64;
                        if still_current {
                            this.writing_ui.export_title.clear();
                            this.writing_ui.export_error = None;
                            this.writing_ui.export_notice =
                                Some(format!("已导出 {path}（纯 Markdown）"));
                        }
                        this.status = Status {
                            tone: Tone::Success,
                            message: format!("已导出 {path} · {bytes} 字节（原稿未改）"),
                        };
                        this.refresh_writing_drafts(cx);
                    }
                    Err(error) => {
                        if still_current {
                            this.writing_ui.export_error = Some(error.clone());
                        }
                        this.status = Status {
                            tone: Tone::Error,
                            message: error,
                        };
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn focus_writing_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.writing_ui.clear_input_focus();
        if self.writing_ui.preview_open {
            window.focus(&self.root_focus, cx);
            cx.notify();
            return;
        }
        window.focus(&self.editor_focus, cx);
        window.request_virtual_keyboard();
        window.notify_text_input_changed(&self.editor_focus);
        window.notify_text_selection_changed(&self.editor_focus);
        cx.notify();
    }

    pub(super) fn focus_writing_field(
        &mut self,
        field: WritingField,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.writing_ui.active_field = Some(field);
        let text = self
            .writing_field_text(field)
            .unwrap_or_default()
            .to_string();
        self.writing_ui.title_cursor = text.len();
        self.writing_ui.title_anchor = None;
        self.writing_ui.title_marked_range = None;
        self.writing_ui.title_last_layout = None;
        self.writing_ui.title_last_bounds = None;
        window.focus(&self.writing_focus, cx);
        window.request_virtual_keyboard();
        window.notify_text_input_changed(&self.writing_focus);
        window.notify_text_selection_changed(&self.writing_focus);
        cx.notify();
    }

    fn writing_field_text(&self, field: WritingField) -> Option<&str> {
        match field {
            WritingField::NewTitle => Some(&self.writing_ui.new_title),
            WritingField::ExportTitle => Some(&self.writing_ui.export_title),
        }
    }

    fn writing_field_selection_bytes(&self, text: &str) -> Option<Range<usize>> {
        let cursor = clamp_boundary(text, self.writing_ui.title_cursor);
        let anchor = self
            .writing_ui
            .title_anchor
            .map(|anchor| clamp_boundary(text, anchor))?;
        (anchor != cursor).then(|| anchor.min(cursor)..anchor.max(cursor))
    }

    fn replace_writing_field_range(
        &mut self,
        start: usize,
        end: usize,
        replacement: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(field) = self.writing_ui.active_field else {
            return;
        };
        let current = self
            .writing_field_text(field)
            .unwrap_or_default()
            .to_string();
        let start = clamp_boundary(&current, start.min(current.len()));
        let end = clamp_boundary(&current, end.min(current.len())).max(start);
        let replacement = sanitize_title_input(replacement);
        match field {
            WritingField::NewTitle => {
                let mut next = current;
                next.replace_range(start..end, &replacement);
                self.writing_ui.new_title = next;
                self.writing_ui.new_title_error = None;
            }
            WritingField::ExportTitle => {
                let mut next = current;
                next.replace_range(start..end, &replacement);
                self.writing_ui.export_title = next;
                self.writing_ui.export_error = None;
                self.writing_ui.export_notice = None;
            }
        }
        self.writing_ui.title_cursor = start + replacement.len();
        self.writing_ui.title_anchor = None;
        self.writing_ui.title_marked_range = None;
        window.notify_text_input_changed(&self.writing_focus);
        window.notify_text_selection_changed(&self.writing_focus);
        cx.notify();
    }

    fn move_writing_title_cursor(
        &mut self,
        target: usize,
        extend_selection: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(field) = self.writing_ui.active_field else {
            return;
        };
        let Some(text) = self.writing_field_text(field).map(str::to_string) else {
            return;
        };
        let target = clamp_boundary(&text, target);
        if extend_selection {
            if self.writing_ui.title_anchor.is_none() {
                self.writing_ui.title_anchor =
                    Some(clamp_boundary(&text, self.writing_ui.title_cursor));
            }
        } else {
            self.writing_ui.title_anchor = None;
        }
        self.writing_ui.title_cursor = target;
        self.writing_ui.title_marked_range = None;
        window.notify_text_selection_changed(&self.writing_focus);
        cx.notify();
    }

    fn cycle_writing_field(
        &mut self,
        direction: isize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let fields = if self.writing_ui.document.is_some() {
            [WritingField::NewTitle, WritingField::ExportTitle]
        } else {
            [WritingField::NewTitle, WritingField::NewTitle]
        };
        let current = self
            .writing_ui
            .active_field
            .and_then(|active| fields.iter().position(|field| *field == active))
            .unwrap_or(0) as isize;
        let count = if self.writing_ui.document.is_some() {
            2
        } else {
            1
        };
        let next = (current + direction).rem_euclid(count as isize) as usize;
        self.focus_writing_field(fields[next], window, cx);
    }

    pub(super) fn on_writing_field_key_down(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.center_view != CenterView::Writing
            || self.writing_ui.active_field.is_none()
            || self.writing_ui.title_marked_range.is_some()
        {
            return;
        }
        let key = event.keystroke.key.to_ascii_lowercase();
        let modifiers = event.keystroke.modifiers;
        let secondary = if cx.platform_info().is_mac() {
            modifiers.platform
        } else {
            modifiers.control
        };
        if secondary {
            match key.as_str() {
                "s" => {
                    self.save_writing(window, cx);
                    cx.stop_propagation();
                    return;
                }
                "a" => {
                    let Some(text) = self
                        .writing_ui
                        .active_field
                        .and_then(|field| self.writing_field_text(field))
                        .map(str::to_string)
                    else {
                        return;
                    };
                    self.writing_ui.title_anchor = Some(0);
                    self.writing_ui.title_cursor = text.len();
                    self.writing_ui.title_marked_range = None;
                    window.notify_text_selection_changed(&self.writing_focus);
                    cx.stop_propagation();
                    cx.notify();
                    return;
                }
                "c" | "x" | "v" => {
                    let Some(text) = self
                        .writing_ui
                        .active_field
                        .and_then(|field| self.writing_field_text(field))
                        .map(str::to_string)
                    else {
                        return;
                    };
                    let selection = self.writing_field_selection_bytes(&text);
                    match key.as_str() {
                        "c" => {
                            if let Some(range) = selection {
                                if let Some(selected) = text.get(range) {
                                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                        selected.to_string(),
                                    ));
                                }
                            }
                        }
                        "x" => {
                            if let Some(range) = selection {
                                self.replace_writing_field_range(
                                    range.start,
                                    range.end,
                                    "",
                                    window,
                                    cx,
                                );
                            }
                        }
                        "v" => {
                            if let Some(pasted) =
                                cx.read_from_clipboard().and_then(|item| item.text())
                            {
                                let range = selection.unwrap_or_else(|| {
                                    let cursor =
                                        clamp_boundary(&text, self.writing_ui.title_cursor);
                                    cursor..cursor
                                });
                                self.replace_writing_field_range(
                                    range.start,
                                    range.end,
                                    &pasted,
                                    window,
                                    cx,
                                );
                            }
                        }
                        _ => {}
                    }
                    cx.stop_propagation();
                    return;
                }
                "left" | "right" => {
                    let Some(text) = self
                        .writing_ui
                        .active_field
                        .and_then(|field| self.writing_field_text(field))
                        .map(str::to_string)
                    else {
                        return;
                    };
                    let cursor = clamp_boundary(&text, self.writing_ui.title_cursor);
                    let target = if key == "left" {
                        previous_char_boundary(&text, cursor)
                    } else {
                        next_char_boundary(&text, cursor)
                    };
                    self.move_writing_title_cursor(target, modifiers.shift, window, cx);
                    cx.stop_propagation();
                    return;
                }
                _ => {}
            }
        }
        if modifiers.platform {
            return;
        }
        let Some(field) = self.writing_ui.active_field else {
            return;
        };
        let Some(text) = self.writing_field_text(field).map(str::to_string) else {
            return;
        };
        let cursor = clamp_boundary(&text, self.writing_ui.title_cursor);
        let selection = self.writing_field_selection_bytes(&text);
        let extend = modifiers.shift;
        match key.as_str() {
            "escape" => {
                self.writing_ui.clear_input_focus();
                window.focus(&self.root_focus, cx);
            }
            "enter" => match field {
                WritingField::NewTitle => self.create_writing_draft(window, cx),
                WritingField::ExportTitle => self.export_writing_draft(window, cx),
            },
            "tab" => self.cycle_writing_field(if modifiers.shift { -1 } else { 1 }, window, cx),
            "left" => {
                let target = selection.map_or_else(
                    || previous_char_boundary(&text, cursor),
                    |range| range.start,
                );
                self.move_writing_title_cursor(target, extend, window, cx);
            }
            "right" => {
                let target =
                    selection.map_or_else(|| next_char_boundary(&text, cursor), |range| range.end);
                self.move_writing_title_cursor(target, extend, window, cx);
            }
            "home" => self.move_writing_title_cursor(0, extend, window, cx),
            "end" => self.move_writing_title_cursor(text.len(), extend, window, cx),
            "backspace" => {
                if let Some(range) = selection {
                    self.replace_writing_field_range(range.start, range.end, "", window, cx);
                } else if cursor > 0 {
                    let previous = previous_char_boundary(&text, cursor);
                    self.replace_writing_field_range(previous, cursor, "", window, cx);
                }
            }
            "delete" => {
                if let Some(range) = selection {
                    self.replace_writing_field_range(range.start, range.end, "", window, cx);
                } else if cursor < text.len() {
                    let next = next_char_boundary(&text, cursor);
                    self.replace_writing_field_range(cursor, next, "", window, cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    pub(super) fn writing_text_for_range(
        &self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
    ) -> Option<String> {
        let field = self.writing_ui.active_field?;
        let text = self.writing_field_text(field)?;
        let start = offset_from_utf16(text, range_utf16.start).min(text.len());
        let end = offset_from_utf16(text, range_utf16.end)
            .max(start)
            .min(text.len());
        let start = clamp_boundary(text, start);
        let end = clamp_boundary(text, end).max(start);
        actual_range.replace(offset_to_utf16(text, start)..offset_to_utf16(text, end));
        text.get(start..end).map(str::to_string)
    }

    pub(super) fn writing_selection_for_input(&self) -> Option<UTF16Selection> {
        let field = self.writing_ui.active_field?;
        let text = self.writing_field_text(field)?;
        let cursor = clamp_boundary(text, self.writing_ui.title_cursor);
        let anchor = self
            .writing_ui
            .title_anchor
            .map(|anchor| clamp_boundary(text, anchor))
            .unwrap_or(cursor);
        let (start, end, reversed) = if anchor <= cursor {
            (anchor, cursor, false)
        } else {
            (cursor, anchor, true)
        };
        Some(UTF16Selection {
            range: offset_to_utf16(text, start)..offset_to_utf16(text, end),
            reversed,
        })
    }

    pub(super) fn writing_marked_text_range(&self) -> Option<Range<usize>> {
        let field = self.writing_ui.active_field?;
        let text = self.writing_field_text(field)?;
        self.writing_ui.title_marked_range.as_ref().map(|range| {
            let start = clamp_boundary(text, range.start);
            let end = clamp_boundary(text, range.end).max(start);
            offset_to_utf16(text, start)..offset_to_utf16(text, end)
        })
    }

    pub(super) fn writing_unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.writing_ui.title_marked_range.take().is_some() {
            window.notify_text_input_changed(&self.writing_focus);
            cx.notify();
        }
    }

    pub(super) fn writing_replace_input_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(field) = self.writing_ui.active_field else {
            return;
        };
        let Some(text) = self.writing_field_text(field).map(str::to_string) else {
            return;
        };
        let (start, end) = if let Some(range) = range_utf16 {
            (
                clamp_boundary(&text, offset_from_utf16(&text, range.start)),
                clamp_boundary(&text, offset_from_utf16(&text, range.end)),
            )
        } else if let Some(marked) = self.writing_ui.title_marked_range.take() {
            (
                clamp_boundary(&text, marked.start),
                clamp_boundary(&text, marked.end),
            )
        } else if let Some(selection) = self.writing_field_selection_bytes(&text) {
            (selection.start, selection.end)
        } else {
            let cursor = clamp_boundary(&text, self.writing_ui.title_cursor);
            (cursor, cursor)
        };
        self.replace_writing_field_range(start, end.max(start), new_text, window, cx);
    }

    pub(super) fn writing_replace_and_mark_input_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(field) = self.writing_ui.active_field else {
            return;
        };
        let Some(text) = self.writing_field_text(field).map(str::to_string) else {
            return;
        };
        let (start, end) = if let Some(range) = range_utf16 {
            (
                clamp_boundary(&text, offset_from_utf16(&text, range.start)),
                clamp_boundary(&text, offset_from_utf16(&text, range.end)),
            )
        } else if let Some(marked) = self.writing_ui.title_marked_range.take() {
            (
                clamp_boundary(&text, marked.start),
                clamp_boundary(&text, marked.end),
            )
        } else if let Some(selection) = self.writing_field_selection_bytes(&text) {
            (selection.start, selection.end)
        } else {
            let cursor = clamp_boundary(&text, self.writing_ui.title_cursor);
            (cursor, cursor)
        };
        let sanitized = sanitize_title_input(new_text);
        self.replace_writing_field_range(start, end.max(start), &sanitized, window, cx);
        if !sanitized.is_empty() {
            let insertion_start = start;
            self.writing_ui.title_marked_range =
                Some(insertion_start..insertion_start + sanitized.len());
            if let Some(selected) = new_selected_range_utf16 {
                let relative_start = offset_from_utf16(&sanitized, selected.start);
                let relative_end = offset_from_utf16(&sanitized, selected.end).max(relative_start);
                self.writing_ui.title_anchor = Some(insertion_start + relative_start);
                self.writing_ui.title_cursor = insertion_start + relative_end;
            }
            window.notify_text_input_changed(&self.writing_focus);
            window.notify_text_selection_changed(&self.writing_focus);
            cx.notify();
        }
    }

    pub(super) fn writing_bounds_for_range(
        &self,
        range_utf16: Range<usize>,
        bounds: Bounds<gpui::Pixels>,
    ) -> Option<Bounds<gpui::Pixels>> {
        let field = self.writing_ui.active_field?;
        let text = self.writing_field_text(field)?;
        let line = self.writing_ui.title_last_layout.as_ref()?;
        if line.text.as_ref() != text {
            return None;
        }
        let start = clamp_boundary(text, offset_from_utf16(text, range_utf16.start));
        let end = clamp_boundary(text, offset_from_utf16(text, range_utf16.end));
        Some(Bounds::from_corners(
            point(bounds.left() + line.x_for_index(start), bounds.top()),
            point(bounds.left() + line.x_for_index(end), bounds.bottom()),
        ))
    }

    pub(super) fn writing_character_index_for_point(
        &self,
        point: gpui::Point<gpui::Pixels>,
    ) -> Option<usize> {
        let field = self.writing_ui.active_field?;
        let text = self.writing_field_text(field)?;
        let line = self.writing_ui.title_last_layout.as_ref()?;
        let bounds = self.writing_ui.title_last_bounds?;
        let point = bounds.localize(&point)?;
        if line.text.as_ref() != text {
            return None;
        }
        let utf8_index = clamp_boundary(text, line.closest_index_for_x(point.x));
        Some(offset_to_utf16(text, utf8_index))
    }

    pub(super) fn writing_text_length_utf16(&self) -> usize {
        self.writing_ui
            .active_field
            .and_then(|field| self.writing_field_text(field))
            .map_or(0, |text| text.encode_utf16().count())
    }

    pub(super) fn writing_set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(field) = self.writing_ui.active_field else {
            return;
        };
        let Some(text) = self.writing_field_text(field).map(str::to_string) else {
            return;
        };
        let start = clamp_boundary(&text, offset_from_utf16(&text, range_utf16.start));
        let end = clamp_boundary(&text, offset_from_utf16(&text, range_utf16.end));
        self.writing_ui.title_cursor = end;
        self.writing_ui.title_anchor = (start != end).then_some(start);
        window.notify_text_selection_changed(&self.writing_focus);
        cx.notify();
    }

    pub(super) fn writing_accepts_text_input(&self) -> bool {
        self.writing_ui.active_field.is_some()
    }

    pub(super) fn render_writing(&self, cx: &mut Context<Self>) -> Workspace {
        let ui = &self.writing_ui;
        let dirty = self.writing_has_unsaved_changes();
        let has_document = ui.document.is_some();
        let busy = ui.saving || ui.creating || ui.exporting || ui.reloading;
        let save_enabled = has_document && !ui.saving && !ui.creating && !ui.reloading;
        let create_enabled = !busy;
        let export_enabled = has_document && !busy;
        let reload_enabled = has_document && !ui.reloading && !ui.saving && !ui.creating;
        let save_label = if ui.saving { "保存中…" } else { "保存" };
        let preview_label = if ui.preview_open { "源码" } else { "预览" };
        let reload_label = if ui.reloading {
            "读取中…"
        } else {
            "重新读取"
        };

        let meta_text = match &ui.document {
            Some(document) => {
                let encoding = if document.has_bom {
                    "UTF-8 BOM"
                } else {
                    "UTF-8"
                };
                let line_endings = if document.baseline_text.contains("\r\n") {
                    "CRLF"
                } else {
                    "LF"
                };
                format!(
                    "{} · {encoding} · {line_endings} · {} 字节",
                    document.path, document.bytes
                )
            }
            None if ui.opening_path.is_some() => "正在打开草稿…".to_string(),
            None => "纯 Markdown 草稿 · 正文保存到 theory/*.md".to_string(),
        };

        let heading_row = ui.document.as_ref().map(|document| {
            let heading_cell = div()
                .debug_selector(|| "writing-document-title".to_string())
                .min_w(px(0.))
                .overflow_hidden()
                .whitespace_nowrap()
                .truncate()
                .text_size(px(tokens::TITLE))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(rgb(tokens::TEXT))
                .child(document.title.clone());
            let badge = div()
                .debug_selector(|| "writing-dirty-badge".to_string())
                .flex_none()
                .px(px(tokens::GRID))
                .rounded(px(tokens::GRID))
                .text_size(px(tokens::CAPTION));
            div()
                .min_w(px(0.))
                .max_w(relative(0.6))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(2. * tokens::GRID))
                .child(heading_cell)
                .child(
                    if dirty {
                        badge
                            .bg(rgba(tokens::WARN_SOFT))
                            .text_color(rgb(tokens::WARN))
                    } else {
                        badge.text_color(rgb(tokens::MUTED))
                    }
                    .child(if dirty { "未保存" } else { "已保存" }),
                )
        });

        let meta_cell = div()
            .min_w(px(0.))
            .overflow_hidden()
            .whitespace_nowrap()
            .truncate()
            .child(meta_text);
        let meta_row = div()
            .debug_selector(|| "writing-document-meta".to_string())
            .flex_1()
            .min_w(px(0.))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(tokens::GRID))
            .text_size(px(tokens::CAPTION))
            .text_color(rgb(tokens::MUTED))
            .child(if has_document {
                meta_cell.debug_selector(|| "writing-document-info".to_string())
            } else {
                meta_cell
            });

        let mut actions = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(tokens::GRID))
            .flex_none();
        if ui.reloading {
            actions = actions.child(
                div()
                    .flex_none()
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(tokens::MUTED))
                    .child("正在读取外部版本…"),
            );
        }
        actions = actions
            .child(header_action(
                preview_label,
                "writing-preview-toggle",
                has_document,
                tokens::TEXT,
                Self::toggle_writing_preview,
                cx,
            ))
            .child(header_action(
                save_label,
                "writing-save",
                save_enabled,
                if save_enabled {
                    tokens::ACCENT
                } else {
                    tokens::DISABLED
                },
                Self::save_writing,
                cx,
            ));

        let header = toolbar()
            .debug_selector(|| "writing-header".to_string())
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(tokens::SECTION_GAP))
                    .children(heading_row)
                    .child(meta_row),
            )
            .child(actions);

        let numerals = self.numerals.features();
        let entries = ui.drafts.clone();
        let draft_count = entries.len();
        let current_path = ui.document.as_ref().map(|document| document.path.clone());
        let rows = entries
            .into_iter()
            .enumerate()
            .map(|(index, entry)| {
                let active = current_path.as_deref() == Some(entry.path.as_str());
                let click_path = entry.path.clone();
                div()
                    .id(("writing-draft-row", index))
                    .debug_selector(move || format!("writing-draft-{index}"))
                    .flex_none()
                    .w_full()
                    .h(px(tokens::ROW))
                    .px(px(2. * tokens::GRID))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(2. * tokens::GRID))
                    .cursor_pointer()
                    .bg(rgb(if active {
                        tokens::ACCENT_SOFT
                    } else {
                        tokens::SIDEBAR
                    }))
                    .border_l_2()
                    .border_color(rgb(if active {
                        tokens::ACCENT
                    } else {
                        tokens::SIDEBAR
                    }))
                    .hover(|style| style.bg(rgba(tokens::HOVER_RGBA)))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.open_writing_draft(click_path.clone(), window, cx);
                    }))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .truncate()
                            .text_size(px(tokens::BODY))
                            .font_weight(if active {
                                gpui::FontWeight::SEMIBOLD
                            } else {
                                gpui::FontWeight::NORMAL
                            })
                            .text_color(rgb(if active { tokens::ACCENT } else { tokens::TEXT }))
                            .child(entry.title),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(tokens::CAPTION))
                            .text_color(rgb(tokens::MUTED))
                            .font_features(numerals.clone())
                            .child(format!("{} 字节", entry.bytes)),
                    )
            })
            .collect::<Vec<_>>();

        let count_label = if ui.drafts_loading {
            "正在读取…".to_string()
        } else {
            format!("{draft_count} 份")
        };
        let list_header = div()
            .flex_none()
            .w_full()
            .h(px(tokens::BAR))
            .px(px(2. * tokens::GRID))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .text_size(px(tokens::CAPTION))
            .text_color(rgb(tokens::MUTED))
            .child(
                div()
                    .text_color(rgb(tokens::TEXT))
                    .text_size(px(tokens::BODY))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child("写作草稿"),
            )
            .child(div().font_features(numerals.clone()).child(count_label));

        let create_button = div()
            .id("writing-create")
            .debug_selector(|| "writing-create".to_string())
            .flex_none()
            .w_full()
            .h(px(controls::INPUT_HEIGHT))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(tokens::CONTROL_RADIUS))
            .text_size(px(tokens::BODY))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .bg(rgb(if create_enabled {
                tokens::ACCENT
            } else {
                tokens::BG
            }))
            .text_color(rgb(if create_enabled {
                tokens::PANEL
            } else {
                tokens::DISABLED
            }))
            .child(if ui.creating {
                "新建中…"
            } else {
                "新建草稿"
            });
        let create_cell: AnyElement = if create_enabled {
            controls::press_button(
                create_button.cursor_pointer(),
                cx.listener(move |this, _: &gpui::ClickEvent, window, cx| {
                    cx.stop_propagation();
                    Self::create_writing_draft(this, window, cx);
                }),
            )
            .on_accent()
            .into_any_element()
        } else {
            create_button.into_any_element()
        };

        let new_area = div()
            .flex_none()
            .w_full()
            .p(px(2. * tokens::GRID))
            .flex()
            .flex_col()
            .gap(px(2. * tokens::GRID))
            .border_b_1()
            .border_color(rgba(tokens::BORDER_RGBA))
            .child(self.render_writing_input(WritingField::NewTitle, "writing-new-title", cx))
            .child(create_cell)
            .children(ui.new_title_error.as_ref().map(|error| {
                div()
                    .debug_selector(|| "writing-new-error".to_string())
                    .w_full()
                    .whitespace_normal()
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(tokens::DANGER))
                    .child(error.clone())
            }));

        let drafts_list = div()
            .id("writing-drafts-list-scroll")
            .debug_selector(|| "writing-drafts-list".to_string())
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .overflow_y_scroll()
            .when(ui.drafts_error.is_some(), |this| {
                this.child(
                    div()
                        .debug_selector(|| "writing-drafts-error".to_string())
                        .px(px(2. * tokens::GRID))
                        .py(px(2. * tokens::GRID))
                        .text_size(px(tokens::CAPTION))
                        .text_color(rgb(tokens::DANGER))
                        .child(ui.drafts_error.clone().unwrap_or_default()),
                )
            })
            .when(
                ui.drafts_loading && draft_count == 0 && ui.drafts_error.is_none(),
                |list| {
                    list.child(controls::loading_rows(
                        "writing-drafts-loading",
                        "正在读取草稿…",
                    ))
                },
            )
            .children(rows)
            .when(ui.drafts_truncated, |this| {
                this.child(
                    div()
                        .px(px(2. * tokens::GRID))
                        .py(px(2. * tokens::GRID))
                        .text_size(px(tokens::CAPTION))
                        .text_color(rgb(tokens::WARN))
                        .child("草稿过多，列表已截断"),
                )
            });

        let draft_pane = rail()
            .debug_selector(|| "writing-drafts-pane".to_string())
            .child(list_header)
            .child(new_area)
            .child(drafts_list);

        let mut banners: Vec<AnyElement> = Vec::new();
        if let Some(path) = &ui.opening_path {
            banners.push(
                div()
                    .debug_selector(|| "writing-opening".to_string())
                    .flex_none()
                    .w_full()
                    .px(px(3. * tokens::GRID))
                    .py(px(tokens::GRID))
                    .bg(rgb(tokens::ACCENT_SOFT))
                    .border_b_1()
                    .border_color(rgba(tokens::BORDER_RGBA))
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(tokens::ACCENT))
                    .child(format!("正在打开 {path}…"))
                    .into_any_element(),
            );
        }
        if let Some(error) = &ui.error {
            let error_selector = if error == DRAFT_CONFLICT_MESSAGE {
                "writing-conflict"
            } else {
                "writing-error"
            };
            let mut banner = div()
                .debug_selector(move || error_selector.to_string())
                .flex_none()
                .w_full()
                .px(px(3. * tokens::GRID))
                .py(px(tokens::GRID))
                .bg(rgb(tokens::DANGER).opacity(0.08))
                .border_b_1()
                .border_color(rgba(tokens::BORDER_RGBA))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(2. * tokens::GRID))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .text_size(px(tokens::CAPTION))
                        .text_color(rgb(tokens::DANGER))
                        .child(error.clone()),
                );
            if has_document {
                banner = banner.child(header_action(
                    reload_label,
                    "writing-reload-external",
                    reload_enabled,
                    if reload_enabled {
                        tokens::TEXT
                    } else {
                        tokens::DISABLED
                    },
                    Self::reload_writing_from_disk,
                    cx,
                ));
            }
            banners.push(banner.into_any_element());
        }

        let document_panel: AnyElement =
            if ui.document.is_some() {
                let content: AnyElement = if ui.preview_open {
                    self.render_writing_preview()
                } else if self.editing && self.editor.is_some() {
                    self.render_writing_editor(cx)
                } else {
                    div()
                        .debug_selector(|| "writing-empty".to_string())
                        .flex_1()
                        .min_h(px(0.))
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(tokens::CAPTION))
                        .text_color(rgb(tokens::MUTED))
                        .child("正在准备编辑器…")
                        .into_any_element()
                };

                let panel = div()
                    .flex_1()
                    .min_w(px(0.))
                    .min_h(px(0.))
                    .w_full()
                    .flex()
                    .flex_col()
                    .bg(rgb(tokens::PANEL));

                let mut strip =
                    div()
                        .debug_selector(|| "writing-export-panel".to_string())
                        .flex_none()
                        .w_full()
                        .px(px(3. * tokens::GRID))
                        .min_h(px(tokens::BAR))
                        .py(px(tokens::GRID))
                        .justify_center()
                        .flex()
                        .flex_col()
                        .gap(px(tokens::GRID))
                        .bg(rgb(tokens::PANEL))
                        .border_t_1()
                        .border_color(rgba(tokens::BORDER_RGBA))
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(2. * tokens::GRID))
                                .child(div().flex_1().min_w(px(0.)).child(
                                    self.render_writing_input(
                                        WritingField::ExportTitle,
                                        "writing-export-title",
                                        cx,
                                    ),
                                ))
                                .child(header_action(
                                    if ui.exporting {
                                        "导出中…"
                                    } else {
                                        "导出 Markdown"
                                    },
                                    "writing-export",
                                    export_enabled,
                                    if export_enabled {
                                        tokens::TEXT
                                    } else {
                                        tokens::DISABLED
                                    },
                                    Self::export_writing_draft,
                                    cx,
                                )),
                        );
                if let Some(error) = &ui.export_error {
                    strip = strip.child(
                        div()
                            .debug_selector(|| "writing-export-error".to_string())
                            .w_full()
                            .whitespace_normal()
                            .text_size(px(tokens::CAPTION))
                            .text_color(rgb(tokens::DANGER))
                            .child(error.clone()),
                    );
                } else if let Some(notice) = &ui.export_notice {
                    strip = strip.child(
                        div()
                            .debug_selector(|| "writing-export-notice".to_string())
                            .w_full()
                            .whitespace_normal()
                            .text_size(px(tokens::CAPTION))
                            .text_color(rgb(tokens::OK))
                            .child(notice.clone()),
                    );
                }
                panel.child(content).child(strip).into_any_element()
            } else {
                div()
                    .flex_1()
                    .min_h(px(0.))
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(rgb(tokens::PANEL))
                    .when(
                        ui.drafts_loaded && ui.drafts_error.is_none() && draft_count == 0,
                        |panel| panel.debug_selector(|| "writing-drafts-empty".into()),
                    )
                    .child(controls::empty_state(
                        "writing-empty",
                        if draft_count == 0 {
                            "新建第一篇草稿"
                        } else {
                            "选择一篇草稿"
                        },
                        Some(if draft_count == 0 {
                            "在左侧输入标题。草稿以 Markdown 格式保存在 theory 目录。"
                        } else {
                            "从左侧打开草稿，继续编辑或预览。"
                        }),
                    ))
                    .into_any_element()
            };

        let page = Workspace::new(document_panel)
            .selector("writing-panel")
            .rail(draft_pane);
        if !has_document && banners.is_empty() {
            return page;
        }
        let tools = div()
            .flex_none()
            .w_full()
            .flex()
            .flex_col()
            .when(has_document, |row| row.child(header))
            .when(!banners.is_empty(), |panel| {
                panel.child(
                    div()
                        .id("writing-notices")
                        .flex_none()
                        .max_h(px(tokens::ROW * 3.))
                        .overflow_y_scroll()
                        .children(banners),
                )
            });
        page.tools(tools)
    }

    fn render_writing_input(
        &self,
        field: WritingField,
        selector: &'static str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let active = self.writing_ui.active_field == Some(field);
        let value = self
            .writing_field_text(field)
            .unwrap_or_default()
            .to_string();
        let listener = cx.listener(move |this, _, window, cx| {
            cx.stop_propagation();
            this.focus_writing_field(field, window, cx);
        });
        let mut input =
            controls::input(selector, active).on_mouse_down(MouseButton::Left, listener);
        if active {
            input = input
                .track_focus(&self.writing_focus)
                .on_key_down(cx.listener(Self::on_writing_field_key_down))
                .child(WritingInputElement {
                    app: cx.entity(),
                    field,
                });
        } else if value.is_empty() {
            input = input.child(controls::placeholder(writing_field_placeholder(field)));
        } else {
            input = input.child(controls::value(value));
        }
        input.into_any_element()
    }

    fn render_writing_editor(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(editor) = self.editor.as_ref() else {
            return div().into_any_element();
        };
        let line_count = editor.len_lines().max(1);
        let scroll_entity = cx.entity();
        div()
            .debug_selector(|| "writing-editor".to_string())
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .flex()
            .flex_col()
            .bg(rgb(tokens::PANEL))
            .child(
                div()
                    .id("writing-editor-scroll")
                    .debug_selector(|| "writing-editor-scroll".to_string())
                    .flex_1()
                    .min_h(px(0.))
                    .w_full()
                    .track_focus(&self.editor_focus)
                    .track_scroll(&self.editor_scroll)
                    .overflow_y_scroll()
                    .cursor(CursorStyle::IBeam)
                    .font_family(code_font())
                    .text_size(px(tokens::CODE))
                    .text_color(rgb(tokens::TEXT))
                    .line_height(px(tokens::CODE_LINE))
                    .on_key_down(cx.listener(Self::on_editor_key_down))
                    .on_scroll(move |_, _, app| {
                        scroll_entity.update(app, |this, cx| {
                            this.editor_scroll_offset = -this.editor_scroll.offset().y;
                            cx.notify();
                        });
                    })
                    .on_mouse_down(MouseButton::Left, cx.listener(Self::on_editor_mouse_down))
                    .on_mouse_move(cx.listener(Self::on_editor_mouse_move))
                    .on_mouse_up(MouseButton::Left, cx.listener(Self::on_editor_mouse_up))
                    .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_editor_mouse_up))
                    .child(EditorTextElement {
                        app: cx.entity(),
                        line_count,
                    }),
            )
            .into_any_element()
    }

    fn render_writing_preview(&self) -> AnyElement {
        if let Some(error) = &self.writing_ui.preview_error {
            return div()
                .debug_selector(|| "writing-preview-error".to_string())
                .flex_1()
                .w_full()
                .flex()
                .items_center()
                .justify_center()
                .p_5()
                .text_size(px(tokens::CAPTION))
                .text_color(rgb(tokens::DANGER))
                .child(error.clone())
                .into_any_element();
        }
        let list_state = self.writing_preview_list.clone();
        let Some(model) = self
            .writing_ui
            .preview_model
            .as_ref()
            .filter(|model| !model.blocks().is_empty())
            .map(Arc::clone)
        else {
            return div()
                .flex_1()
                .min_h(px(0.))
                .w_full()
                .flex()
                .items_center()
                .justify_center()
                .child(controls::empty_state(
                    "writing-preview",
                    "还没有正文",
                    Some("切换到源码，输入正文后再预览。"),
                ))
                .into_any_element();
        };
        let items = list(list_state, move |index, window, _cx| {
            let Some(block) = model.blocks().get(index) else {
                return div().into_any_element();
            };
            crate::markdown_view::render_block(block, index, false, window)
        });
        div()
            .debug_selector(|| "writing-preview".to_string())
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .overflow_hidden()
            .bg(rgb(tokens::PANEL))
            .child(items.size_full())
            .into_any_element()
    }
}

/// 页头 / 横幅里的文字按钮：高 28、左右 padding 8，按下缩放与键盘可达走共享控件。
fn header_action(
    label: impl Into<SharedString>,
    selector: &'static str,
    enabled: bool,
    color: u32,
    action: fn(&mut HeronApp, &mut Window, &mut Context<HeronApp>),
    cx: &mut Context<HeronApp>,
) -> AnyElement {
    let label = label.into();
    let frame = div()
        .id(selector)
        .debug_selector(move || selector.to_string())
        .flex_none()
        .h(px(controls::INPUT_HEIGHT))
        .px(px(2. * tokens::GRID))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(tokens::CONTROL_RADIUS))
        .text_size(px(tokens::BODY))
        .text_color(rgb(if enabled { color } else { tokens::DISABLED }))
        .child(label);
    if !enabled {
        return frame.into_any_element();
    }
    controls::press_button(
        frame
            .cursor_pointer()
            .hover(|style| style.bg(rgba(tokens::HOVER_RGBA))),
        cx.listener(move |this, _: &gpui::ClickEvent, window, cx| {
            cx.stop_propagation();
            action(this, window, cx);
        }),
    )
    .into_any_element()
}

fn writing_field_placeholder(field: WritingField) -> &'static str {
    match field {
        WritingField::NewTitle => "新草稿标题",
        WritingField::ExportTitle => "导出标题（纯 Markdown）",
    }
}

struct WritingInputElement {
    app: Entity<HeronApp>,
    field: WritingField,
}

struct WritingInputPrepaint {
    line: gpui::ShapedLine,
    selection: Option<PaintQuad>,
    cursor: PaintQuad,
    scroll_x: gpui::Pixels,
}

impl Element for WritingInputElement {
    type RequestLayoutState = ();
    type PrepaintState = WritingInputPrepaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut gpui::App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = window.line_height().max(px(22.)).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<gpui::Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut gpui::App,
    ) -> Self::PrepaintState {
        let app = self.app.read(cx);
        let style = window.text_style();
        let text = app
            .writing_field_text(self.field)
            .unwrap_or_default()
            .to_string();
        let placeholder = writing_field_placeholder(self.field);
        let display_text: SharedString = if text.is_empty() {
            placeholder.into()
        } else {
            text.clone().into()
        };
        let display_color = if text.is_empty() {
            rgb(tokens::DISABLED).into()
        } else {
            style.color
        };
        let run = TextRun {
            len: display_text.len(),
            font: style.font(),
            color: display_color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let font_pixels = style.font_size.to_pixels(window.rem_size());
        let line = window
            .text_system()
            .shape_line(display_text, font_pixels, &[run], None);
        let cursor_index = if text.is_empty() {
            0
        } else {
            clamp_boundary(&text, app.writing_ui.title_cursor)
        };
        let cursor_x = line.x_for_index(cursor_index);
        let max_visible_x = (bounds.size.width - px(12.)).max(px(0.));
        let scroll_x = if cursor_x > max_visible_x {
            cursor_x - max_visible_x
        } else {
            px(0.)
        };
        let visible_cursor_x = (cursor_x - scroll_x).max(px(0.));
        let cursor = fill(
            Bounds::new(
                point(bounds.left() + visible_cursor_x, bounds.top() + px(2.)),
                size(px(1.5), bounds.size.height - px(4.)),
            ),
            rgb(tokens::ACCENT),
        );
        let selection = if text.is_empty() {
            None
        } else {
            app.writing_field_selection_bytes(&text)
                .filter(|range| range.end > range.start)
                .and_then(|range| {
                    let start_x = (line.x_for_index(range.start) - scroll_x).max(px(0.));
                    let end_x = (line.x_for_index(range.end) - scroll_x).max(start_x);
                    (end_x > start_x).then(|| {
                        fill(
                            Bounds::from_corners(
                                point(bounds.left() + start_x, bounds.top() + px(2.)),
                                point(bounds.left() + end_x, bounds.bottom() - px(2.)),
                            ),
                            Hsla::from(rgb(tokens::ACCENT)).opacity(0.2),
                        )
                    })
                })
        };
        WritingInputPrepaint {
            line,
            selection,
            cursor,
            scroll_x,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<gpui::Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut gpui::App,
    ) {
        let focus_handle = self.app.read(cx).writing_focus.clone();
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.app.clone()),
            cx,
        );
        if let Some(selection) = &prepaint.selection {
            window.paint_quad(selection.clone());
        }
        prepaint
            .line
            .paint(
                point(bounds.left() - prepaint.scroll_x, bounds.top()),
                bounds.size.height,
                gpui::TextAlign::Left,
                None,
                window,
                cx,
            )
            .ok();
        if focus_handle.is_focused(window) {
            window.paint_quad(prepaint.cursor.clone());
        }
        let line = prepaint.line.clone();
        self.app.update(cx, |app, _| {
            app.writing_ui.title_last_layout = Some(line);
            app.writing_ui.title_last_bounds = Some(bounds);
        });
    }
}

fn sanitize_title_input(text: &str) -> String {
    text.chars()
        .map(|character| match character {
            '\r' | '\n' | '\t' => ' ',
            other => other,
        })
        .collect()
}

fn clamp_boundary(text: &str, mut index: usize) -> usize {
    index = index.min(text.len());
    while index > 0 && !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}
