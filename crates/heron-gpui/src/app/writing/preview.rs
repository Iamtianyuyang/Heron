use super::*;

impl HeronApp {
    pub(in crate::app) fn refresh_writing_preview(&mut self) {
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

    pub(in crate::app) fn save_writing(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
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
                            super::super::normalize_path(&document.path)
                                == super::super::normalize_path(&saved.path)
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

    pub(in crate::app) fn reload_writing_from_disk(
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

    pub(in crate::app) fn create_writing_draft(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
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
                    // 标题为空时把光标留在标题框里，让用户接着补字，而不是清掉焦点让他重来一次。
                    self.focus_writing_field(WritingField::NewTitle, window, cx);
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

    pub(in crate::app) fn export_writing_draft(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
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
}
