use super::*;

impl HeronApp {
    pub(in crate::app) fn reset_code_outline_for_project(&mut self) {
        let generation = self.code_outline.generation.wrapping_add(1);
        let sidebar_mode = self.code_outline.sidebar_mode;
        self.code_outline = OutlineUiState {
            generation,
            sidebar_mode,
            ..OutlineUiState::default()
        };
    }

    pub(in crate::app) fn clear_code_outline_for_document(&mut self) {
        let request = self.code_outline.request.wrapping_add(1);
        let sidebar_mode = self.code_outline.sidebar_mode;
        let filter = std::mem::take(&mut self.code_outline.filter);
        self.code_outline = OutlineUiState {
            generation: self.code_outline.generation,
            request,
            sidebar_mode,
            filter,
            ..OutlineUiState::default()
        };
    }

    pub(in crate::app) fn capture_code_outline_source(&self) -> Option<(String, String, bool)> {
        if self.center_view == CenterView::Writing {
            return None;
        }
        if let Some(pair) = &self.reading_pair {
            let editor = self.editor.as_ref()?;
            return Some((pair.path.clone(), editor.text(), editor.dirty()));
        }
        let document = self.document.as_ref()?;
        if document.is_pdf || document.error.is_some() {
            return None;
        }
        let path = document.path.clone();
        if let Some(editor) = self.editor.as_ref() {
            Some((path, editor.text(), editor.dirty()))
        } else {
            Some((path, document.lines.join("\n"), false))
        }
    }

    pub(in crate::app) fn reload_code_outline(&mut self, cx: &mut Context<Self>) {
        let generation = self.code_outline.generation;
        let request = self.code_outline.request.wrapping_add(1);
        self.code_outline.request = request;
        let Some((path, content, dirty)) = self.capture_code_outline_source() else {
            self.code_outline.clear_source();
            cx.notify();
            return;
        };
        if self.code_outline.source_path.as_deref() != Some(path.as_str()) {
            self.code_outline.selected_row = None;
            self.code_outline.row_focus = None;
        }
        let local_report = extract_code_symbols(&path, &content);
        self.code_outline.source_path = Some(path.clone());
        self.code_outline.source_content = content;
        self.code_outline.dirty = dirty;
        self.code_outline.stale = false;
        self.code_outline.error = None;
        self.code_outline.remote = None;
        self.code_outline.memory_report = None;
        self.code_outline.local_report = Some(local_report);
        self.code_outline.recompute_visible_symbols();
        cx.notify();
        if dirty {
            self.code_outline.loading = false;
            return;
        }
        let Some(root) = self
            .session
            .as_ref()
            .map(|session| session.root().to_path_buf())
        else {
            self.code_outline.loading = false;
            return;
        };
        self.code_outline.loading = true;
        cx.notify();
        let memory = Arc::clone(&self.code_memory);
        let task_path = path.clone();
        let task = cx
            .background_executor()
            .spawn(async move { memory.outline(&root, &task_path) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if this.apply_code_outline_result(generation, request, &path, result) {
                    if this.search_open && this.search_mode == super::super::SearchMode::Symbols {
                        this.refresh_search(cx);
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(in crate::app) fn ensure_code_outline_current(&mut self, cx: &mut Context<Self>) {
        let Some((path, content, dirty)) = self.capture_code_outline_source() else {
            if self.code_outline.source_path.is_some() {
                self.clear_code_outline_for_document();
                cx.notify();
            }
            return;
        };
        let needs_refresh = self.code_outline.source_path.as_deref() != Some(path.as_str())
            || self.code_outline.stale
            || self.code_outline.local_report.is_none();
        if !needs_refresh {
            return;
        }
        if dirty {
            self.code_outline.request = self.code_outline.request.wrapping_add(1);
            if self.code_outline.source_path.as_deref() != Some(path.as_str()) {
                self.code_outline.selected_row = None;
                self.code_outline.row_focus = None;
            }
            self.code_outline.source_path = Some(path.clone());
            self.code_outline.source_content = content.clone();
            self.code_outline.dirty = true;
            self.code_outline.stale = false;
            self.code_outline.loading = false;
            self.code_outline.error = None;
            self.code_outline.remote = None;
            self.code_outline.memory_report = None;
            self.code_outline.local_report = Some(extract_code_symbols(&path, &content));
            self.code_outline.recompute_visible_symbols();
            cx.notify();
        } else {
            self.reload_code_outline(cx);
        }
    }

    pub(in crate::app) fn mark_code_outline_stale_after_edit(&mut self, cx: &mut Context<Self>) {
        let needed = self.code_outline.sidebar_mode == SidebarMode::Outline
            || (self.search_open && self.search_mode == super::super::SearchMode::Symbols);
        if !needed && self.component.is_some() {
            self.code_outline.request = self.code_outline.request.wrapping_add(1);
            self.code_outline.stale = true;
            self.code_outline.dirty = self.editor.as_ref().is_some_and(|editor| editor.dirty());
            self.code_outline.source_content.clear();
            self.code_outline.loading = false;
            self.code_outline.error = None;
            self.code_outline.remote = None;
            self.code_outline.memory_report = None;
            return;
        }
        let Some((path, content, dirty)) = self.capture_code_outline_source() else {
            return;
        };
        self.code_outline.request = self.code_outline.request.wrapping_add(1);
        self.code_outline.source_path = Some(path.clone());
        self.code_outline.source_content = content.clone();
        self.code_outline.dirty = dirty;
        self.code_outline.stale = true;
        self.code_outline.loading = false;
        self.code_outline.error = None;
        self.code_outline.remote = None;
        self.code_outline.memory_report = None;
        if dirty {
            if needed {
                self.code_outline.local_report = Some(extract_code_symbols(&path, &content));
                self.code_outline.stale = false;
                self.code_outline.recompute_visible_symbols();
                if self.search_open && self.search_mode == super::super::SearchMode::Symbols {
                    self.refresh_search(cx);
                }
                cx.notify();
            }
        } else if needed {
            self.reload_code_outline(cx);
            if self.search_open && self.search_mode == super::super::SearchMode::Symbols {
                self.refresh_search(cx);
            }
        }
    }

    pub(in crate::app) fn apply_code_outline_result(
        &mut self,
        generation: u64,
        request: u64,
        path: &str,
        result: Result<Outline, String>,
    ) -> bool {
        if generation != self.code_outline.generation
            || request != self.code_outline.request
            || self.code_outline.source_path.as_deref() != Some(path)
            || self.code_outline.dirty
            || self.code_outline.stale
        {
            return false;
        }
        self.code_outline.loading = false;
        match result {
            Ok(outline) => {
                let local_has_symbols = self
                    .code_outline
                    .local_report
                    .as_ref()
                    .is_some_and(|report| !report.symbols.is_empty());
                let local_plain_unsupported = self
                    .code_outline
                    .local_report
                    .as_ref()
                    .is_some_and(|report| report.language == CodeSymbolLanguage::Plain)
                    && !has_cbm_source_extension(path);
                let memory_report = if outline.symbols.is_empty()
                    && (local_has_symbols || local_plain_unsupported)
                {
                    None
                } else {
                    Some(outline_report_from_memory(
                        path,
                        &self.code_outline.source_content,
                        &outline,
                    ))
                };
                self.code_outline.remote = Some(outline);
                self.code_outline.memory_report = memory_report;
                self.code_outline.error = None;
            }
            Err(error) => {
                self.code_outline.remote = None;
                self.code_outline.memory_report = None;
                self.code_outline.error = Some(error);
            }
        }
        self.code_outline.recompute_visible_symbols();
        true
    }

    pub(in crate::app) fn set_sidebar_mode(&mut self, mode: SidebarMode, cx: &mut Context<Self>) {
        if self.code_outline.sidebar_mode == mode {
            if mode == SidebarMode::Outline {
                self.ensure_code_outline_current(cx);
            }
            return;
        }
        self.code_outline.sidebar_mode = mode;
        if mode == SidebarMode::Outline {
            self.ensure_code_outline_current(cx);
        } else {
            self.code_outline.clear_input_focus();
        }
        cx.notify();
    }
}
