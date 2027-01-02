use super::*;

impl HeronApp {
    pub(in crate::app) fn take_page_editor(&mut self) -> Option<SavedDocumentEditor> {
        self.end_editor_typing_group();
        Some(SavedDocumentEditor {
            editor: self.editor.take()?,
            error: self.editor_error.take(),
            component: self.component.take(),
            editing: self.editing,
            crlf: self.editor_crlf,
            anchor: self.editor_anchor,
            offset: self.editor_scroll.offset(),
            bounds: self.editor_last_bounds,
            wrap: std::mem::take(&mut self.editor_wrap),
        })
    }

    pub(in crate::app) fn restore_page_editor(&mut self, saved: SavedDocumentEditor) {
        self.editor = Some(saved.editor);
        self.editor_error = saved.error;
        self.component = saved.component;
        self.editing = saved.editing;
        self.editor_crlf = saved.crlf;
        self.editor_anchor = saved.anchor;
        self.editor_wrap = saved.wrap;
        self.editor_last_bounds = saved.bounds;
        self.editor_scroll.set_offset(saved.offset);
        self.editor_scroll_offset = -saved.offset.y;
        self.editor_focus_was_active = false;
    }

    pub(in crate::app) fn on_project_loaded_writing(&mut self, cx: &mut Context<Self>) {
        self.refresh_writing_drafts(cx);
    }

    pub(in crate::app) fn reset_writing_for_project(&mut self) {
        self.writing_generation = self.writing_generation.wrapping_add(1);
        self.writing_ui = WritingUiState::default();
        self.writing_preview_list.reset(0);
        self.saved_document_editor = None;
        self.reload_document_on_return = false;
    }

    pub(in crate::app) fn writing_has_unsaved_changes(&self) -> bool {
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

    pub(in crate::app) fn guard_dirty_writing(&mut self, destination: &str) -> bool {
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

    pub(in crate::app) fn refresh_writing_drafts(&mut self, cx: &mut Context<Self>) {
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

    pub(in crate::app) fn begin_writing_view(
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
        } else if self.writing_ui.document.is_none() {
            // 空白写作页没有正文可编辑：把输入焦点放在新建标题上，用户直接
            // 打字就能看到，而不是把按键丢给没有焦点的画布。
            self.focus_writing_field(WritingField::NewTitle, window, cx);
        } else {
            window.focus(&self.root_focus, cx);
        }
        self.refresh_writing_drafts(cx);
        cx.notify();
        true
    }

    pub(in crate::app) fn leave_writing_view(&mut self) {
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

    pub(in crate::app) fn finish_pending_document_reload(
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

    pub(in crate::app) fn restore_writing_editor_from_baseline(&mut self) {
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

    pub(in crate::app) fn reset_shared_editor_state(&mut self) {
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
    pub(in crate::app) fn writing_revision(&self) -> Option<u64> {
        self.editor.as_ref().map(EditorDocument::revision)
    }

    pub(in crate::app) fn writing_input_changed(&self, revision: Option<u64>) -> bool {
        self.writing_revision() != revision
            || self.editor_marked_range.is_some()
            || self.writing_marked_text_range().is_some()
    }

    pub(in crate::app) fn apply_writing_document(
        &mut self,
        document: DraftDocument,
    ) -> Result<(), String> {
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

    pub(in crate::app) fn open_writing_draft(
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

    pub(in crate::app) fn toggle_writing_preview(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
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
}
