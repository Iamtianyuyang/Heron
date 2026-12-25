use super::*;

enum Target {
    Existing(usize),
    Fresh(String, Box<EditorDocument>),
}

impl HeronApp {
    pub(in crate::app) fn standalone_conflict(&self) -> bool {
        self.editor_error.is_some() && self.standalone_source()
    }

    pub(in crate::app) fn activate_file_with_drafts(
        &mut self,
        path: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.switch_file_with_drafts(path, Request::Tree, window, cx)
    }

    pub(super) fn switch_file_with_drafts(
        &mut self,
        path: &str,
        request: Request<'_>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if let Some(opened) = self.open_draft_paper(path, request, None, Some(window), cx) {
            if opened {
                window.focus(&self.root_focus, cx);
            } else if self.editing {
                self.focus_source(window, cx);
            }
            return true;
        }
        let standalone = self.standalone_source();
        if !standalone {
            if !self.can_access_source(path, request) {
                return false;
            }
            let parked = self
                .source_drafts
                .index(path)
                .map(|i| &self.source_drafts.0[i]);
            let active = self
                .reading_pair
                .as_ref()
                .is_some_and(|pair| same_source(&pair.path, path));
            if active
                || parked.is_some_and(|draft| draft.document.is_none())
                || (parked.is_none()
                    && self.has_standalone_draft()
                    && heron_app::has_cbm_source_extension(path))
            {
                if self.activate_source(path, request, window, cx) {
                    self.dismiss_pair_drawer(cx);
                }
                return true;
            }
            if parked.is_none() {
                return false;
            }
        }
        let search = matches!(request, Request::Search(_));
        if search && (is_markdown_path(path) || path.to_ascii_lowercase().ends_with(".pdf")) {
            return false;
        }
        if self.guard_file_composition(cx) {
            self.focus_source(window, cx);
            return true;
        }
        if let Some((document, editor)) = self
            .document
            .as_ref()
            .zip(self.editor.as_ref())
            .filter(|(doc, _)| standalone && same_source(&doc.path, path))
        {
            if !request.matches_editor(editor) {
                self.stale_source_search(false, cx);
                return true;
            }
            let current = document.path.clone();
            self.reveal_current_file(cx);
            if self.editing {
                self.focus_source(window, cx);
            } else {
                self.edit_selected_source(&current, window, cx);
            }
            self.finish_standalone_search(request, window, cx);
            cx.notify();
            return true;
        }
        let park = (standalone || self.reading_pair.is_some()) && self.should_park_source();
        if !search && !park && self.source_drafts.0.is_empty() {
            return false;
        }
        if self.guard_paper_navigation(cx)
            || self.guard_dirty_inspector("切换文件")
            || self.guard_dirty_canvas_note("切换文件")
        {
            cx.notify();
            return true;
        }
        match self.prepare_standalone_target(path, park) {
            Ok(target) => {
                let editor = match &target {
                    Target::Existing(index) => &self.source_drafts.0[*index].editor,
                    Target::Fresh(_, editor) => editor.as_ref(),
                };
                if !request.matches_editor(editor) {
                    self.stale_source_search(false, cx);
                    return true;
                }
                self.end_editor_typing_group();
                match target {
                    Target::Existing(index) => {
                        let draft = self.source_drafts.0.remove(index).expect("parked draft");
                        if park {
                            self.park_source();
                        }
                        self.restore_standalone_editor(draft, window, cx);
                    }
                    Target::Fresh(relative, editor) => {
                        if park {
                            self.park_source();
                        }
                        self.reset_document_view(&relative);
                        self.load_document_content(
                            &relative,
                            Some(PreparedText::new(relative.clone(), *editor)),
                            cx,
                        );
                        self.status = Status {
                            tone: Tone::Info,
                            message: if self.source_drafts.0.is_empty() {
                                format!("已打开 {relative}")
                            } else {
                                format!("已打开 {relative} · 可从「草稿」切回其他修改")
                            },
                        };
                        self.edit_selected_source(&relative, window, cx);
                        if !self.editing {
                            window.focus(&self.root_focus, cx);
                        }
                    }
                }
                self.finish_standalone_search(request, window, cx);
            }
            Err(message) => {
                self.status = Status {
                    tone: Tone::Warn,
                    message,
                };
                if self.editing {
                    self.focus_source(window, cx);
                }
            }
        }
        cx.notify();
        true
    }

    fn prepare_standalone_target(&self, path: &str, park: bool) -> Result<Target, String> {
        if let Some(index) = self.source_drafts.index(path) {
            return Ok(Target::Existing(index));
        }
        if park && self.source_drafts.0.len() >= LIMIT {
            return Err(format!(
                "已有 {LIMIT} 份其他草稿，请先保存当前文件或点「草稿」切回"
            ));
        }
        source_key(path).ok_or_else(|| format!("无效的文件路径：{path}"))?;
        let session = self.session.as_ref().ok_or("尚未打开项目")?;
        let (relative, editor) = editor::open_file(session, path)?;
        if !same_source(&relative, path) {
            return Err(format!("文件路径已变化，未切换到 {path}"));
        }
        Ok(Target::Fresh(relative, Box::new(editor)))
    }

    fn restore_standalone_editor(
        &mut self,
        mut draft: Buffer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.status = draft.check_disk(self.session.as_ref().expect("open project"));
        self.reset_document_view(&draft.path);
        let line = cursor_position_for(&draft.editor, draft.anchor).line as u32 + 1;
        self.document = Some(match draft.document {
            Some(document) => *document,
            None => DocumentState::text(draft.path, Vec::new(), &draft.editor, line),
        });
        self.component = draft.component;
        self.editor = Some(draft.editor);
        self.editor_crlf = draft.crlf;
        self.editor_error = draft.error;
        self.editor_anchor = draft.anchor;
        self.editor_wrap = draft.wrap;
        self.editor_scroll.set_offset(draft.offset);
        self.editor_scroll_offset = -draft.offset.y;
        self.editing = true;
        self.editor_focus_was_active = true;
        self.sync_document_from_editor(cx);
        self.reload_code_outline(cx);
        self.save_current_reading_position(true, cx);
        self.save_current_reading_selection();
        self.reveal_current_file(cx);
        self.focus_source(window, cx);
    }
}
