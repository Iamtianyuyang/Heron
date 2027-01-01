//! `app.rs` 拆出的搜索面板逻辑。

use super::*;

impl HeronApp {
    pub(crate) fn open_search(&mut self, mode: SearchMode) -> bool {
        if self.sticky_pending()
            || self
                .canvas
                .note_edit
                .as_ref()
                .is_some_and(|edit| matches!(edit.target, canvas::CanvasNoteTarget::Sticky { .. }))
        {
            self.status = Status {
                tone: Tone::Info,
                message: "请先完成便签编辑或等待保存完成".into(),
            };
            return false;
        }
        self.pending_draft_pdf = None;
        if self.guard_dirty_inspector("打开搜索") {
            return false;
        }
        self.reset_association_search();
        self.end_editor_typing_group();
        self.discard_inspector_edit();
        self.code_outline.clear_input_focus();
        self.search_open = true;
        self.search_mode = mode;
        self.search_query.clear();
        self.search_cursor = 0;
        self.search_marked_range = None;
        self.search_last_layout = None;
        self.search_last_bounds = None;
        self.search_results.clear();
        self.search_selected = 0;
        self.search_loading = false;
        self.search_error = None;
        self.search_scanned = 0;
        self.search_truncated = false;
        self.search_diagnostics = 0;
        self.search_generation = self.search_generation.wrapping_add(1);
        true
    }

    pub(crate) fn close_search(&mut self, window: Option<&mut Window>, cx: &mut Context<Self>) {
        if self.search_mode == SearchMode::Associations {
            self.search_results.clear();
            self.reset_association_search();
        }
        self.end_editor_typing_group();
        self.search_open = false;
        self.search_marked_range = None;
        self.search_loading = false;
        self.search_generation = self.search_generation.wrapping_add(1);
        if let Some(window) = window {
            if self.mcp_ui.open && self.mcp_ui.field.active.is_some() && self.session.is_some() {
                window.focus(&self.mcp_focus, cx);
                window.notify_text_input_changed(&self.mcp_focus);
                window.notify_text_selection_changed(&self.mcp_focus);
            } else if self.center_view == CenterView::Algorithms && self.algorithm_ui.search_active
            {
                window.focus(&self.algorithm_focus, cx);
                window.notify_text_input_changed(&self.algorithm_focus);
                window.notify_text_selection_changed(&self.algorithm_focus);
            } else if self.center_view == CenterView::Snapshots
                && self.snapshot_ui.active_field.is_some()
            {
                window.focus(&self.snapshot_focus, cx);
                window.notify_text_input_changed(&self.snapshot_focus);
                window.notify_text_selection_changed(&self.snapshot_focus);
            } else if self.center_view == CenterView::Writing
                && self.writing_ui.active_field.is_some()
            {
                window.focus(self.writing_focus(), cx);
                window.notify_text_input_changed(self.writing_focus());
                window.notify_text_selection_changed(self.writing_focus());
            } else if self.editing
                && self.editor.is_some()
                && (self.center_view == CenterView::Document
                    || (self.center_view == CenterView::Writing && !self.writing_ui.preview_open))
            {
                self.focus_source(window, cx);
            } else {
                window.focus(&self.root_focus, cx);
            }
        }
    }

    pub(crate) fn set_search_mode(&mut self, mode: SearchMode, cx: &mut Context<Self>) {
        if self.search_mode == mode || self.search_marked_range.is_some() {
            return;
        }
        if self.search_mode == SearchMode::Associations {
            self.reset_association_search();
        }
        self.search_mode = mode;
        self.search_selected = 0;
        self.refresh_search(cx);
    }

    pub(crate) fn set_search_query(&mut self, query: String, cx: &mut Context<Self>) {
        self.search_query = query;
        self.search_cursor = self.search_cursor.min(self.search_query.len());
        while self.search_cursor > 0 && !self.search_query.is_char_boundary(self.search_cursor) {
            self.search_cursor -= 1;
        }
        self.search_marked_range = None;
        self.search_selected = 0;
        self.refresh_search(cx);
    }

    pub(crate) fn refresh_search(&mut self, cx: &mut Context<Self>) {
        let mode = self.search_mode;
        if mode == SearchMode::Symbols {
            self.ensure_code_outline_current(cx);
            self.search_generation = self.search_generation.wrapping_add(1);
            self.search_loading = false;
            self.search_error = None;
            self.search_scanned = 0;
            self.search_truncated = false;
            self.search_diagnostics = 0;
            let (results, scanned, truncated) = self.outline_search_results();
            self.search_results = results;
            self.search_scanned = scanned;
            self.search_truncated = truncated;
            self.search_selected = 0;
            cx.notify();
            return;
        }
        self.search_generation = self.search_generation.wrapping_add(1);
        let generation = self.search_generation;
        let query = self.search_query.clone();
        self.search_results.clear();
        self.search_selected = 0;
        self.search_error = None;
        self.search_scanned = 0;
        self.search_truncated = false;
        self.search_diagnostics = 0;
        if mode == SearchMode::Associations {
            self.search_associations(cx);
            return;
        }
        let trimmed = query.trim();
        if trimmed.is_empty() {
            self.search_loading = false;
            cx.notify();
            return;
        }
        let Some((root, regions)) = self.session.as_ref().map(|session| {
            (
                session.root().to_path_buf(),
                session.registry().file.regions.clone(),
            )
        }) else {
            self.search_loading = false;
            self.search_error = Some("项目尚未打开".to_string());
            cx.notify();
            return;
        };
        let buffers = self.source_search_buffers(mode);
        self.search_loading = true;
        let task = cx.background_executor().spawn(async move {
            let result: Result<SearchOutcome, String> = match mode {
                SearchMode::QuickOpen => {
                    heron_app::search_project_paths(&root, &query, None, Some(30))
                        .map(|result| SearchOutcome {
                            results: result
                                .entries
                                .into_iter()
                                .map(SearchResult::Path)
                                .collect::<Vec<_>>(),
                            scanned: result.scanned,
                            truncated: result.truncated,
                            diagnostics: 0,
                            error: None,
                        })
                        .map_err(|error| error.to_string())
                }
                SearchMode::Content => {
                    let region_hits = heron_app::search_regions(&regions, &query, Some(12))
                        .map_err(|error| error.to_string())?;
                    if query.trim().chars().count() < 2 {
                        let scanned = region_hits.len().min(u32::MAX as usize) as u32;
                        Ok(SearchOutcome {
                            results: region_hits.into_iter().map(SearchResult::Region).collect(),
                            scanned,
                            truncated: false,
                            diagnostics: 0,
                            error: None,
                        })
                    } else {
                        heron_app::search_project_with_buffers(&root, &query, Some(24), buffers)
                            .map(|hits| {
                                let scanned =
                                    (region_hits.len() + hits.len()).min(u32::MAX as usize) as u32;
                                let results = region_hits
                                    .into_iter()
                                    .map(SearchResult::Region)
                                    .chain(hits.into_iter().map(SearchResult::Content))
                                    .collect();
                                SearchOutcome {
                                    results,
                                    scanned,
                                    truncated: false,
                                    diagnostics: 0,
                                    error: None,
                                }
                            })
                            .map_err(|error| error.to_string())
                    }
                }
                SearchMode::Symbols | SearchMode::Associations => {
                    unreachable!("handled by the outline and association searches")
                }
            };
            result
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if generation != this.search_generation || !this.search_open {
                    return;
                }
                this.search_loading = false;
                match result {
                    Ok(outcome) => {
                        this.search_results = outcome.results;
                        this.search_scanned = outcome.scanned;
                        this.search_truncated = outcome.truncated;
                        this.search_diagnostics = outcome.diagnostics;
                        this.search_selected = 0;
                        this.search_error = outcome.error;
                    }
                    Err(error) => {
                        this.search_results.clear();
                        this.search_error = Some(error);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn outline_search_results(&self) -> (Vec<SearchResult>, u32, bool) {
        let Some(path) = self.code_outline.source_path.clone() else {
            return (Vec::new(), 0, false);
        };
        let Some(report) = self.code_outline.effective_report() else {
            return (Vec::new(), 0, false);
        };
        let needle = self.search_query.trim().to_lowercase();
        let language = code_language_label(&path, report.language);
        let mut results = Vec::new();
        let mut truncated_by_limit = false;
        for symbol in &report.symbols {
            let label = code_symbol_kind_label(symbol.kind);
            let qualified = symbol.qualified_name();
            let matches = needle.is_empty()
                || symbol.name.to_lowercase().contains(&needle)
                || qualified.to_lowercase().contains(&needle)
                || label.to_lowercase().contains(&needle);
            if !matches {
                continue;
            }
            if results.len() >= 24 {
                truncated_by_limit = true;
                break;
            }
            results.push(SearchResult::Symbol(OutlineSearchHit {
                path: path.clone(),
                qualified_name: qualified,
                kind: symbol.kind,
                line: symbol.line,
                language: language.clone(),
                detail: symbol.detail.clone(),
            }));
        }
        let scanned = report.symbols.len().min(u32::MAX as usize) as u32;
        (results, scanned, report.truncated || truncated_by_limit)
    }

    pub(crate) fn move_search_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        if self.search_results.is_empty() {
            return;
        }
        let last = self.search_results.len().saturating_sub(1);
        let next = if delta < 0 {
            self.search_selected.saturating_sub(delta.unsigned_abs())
        } else {
            self.search_selected
                .saturating_add(delta as usize)
                .min(last)
        };
        if next != self.search_selected {
            self.search_selected = next;
            if self.search_mode == SearchMode::Associations {
                self.scroll_association(next);
            }
            cx.notify();
        }
    }

    pub(crate) fn open_search_target(&mut self, path: &str, cx: &mut Context<Self>) -> bool {
        if self.request_tex_file(path, cx) {
            return true;
        }
        if let Some(opened) = self.route_draft_paper(path, cx) {
            return opened;
        }
        if self.guard_component_composition(cx) {
            return false;
        }
        if self.guard_dirty_writing("打开搜索结果") {
            return false;
        }
        if self.center_view == CenterView::Document && self.reading_pair.is_some() {
            if self.search_mode != SearchMode::QuickOpen
                && self
                    .reading_pair
                    .as_ref()
                    .is_some_and(|pair| pair.path == path)
            {
                return true;
            }
            if self.guard_source_draft(cx) {
                return false;
            }
            self.restore_paper_editor(cx);
            self.editing = false;
        }
        if self.center_view != CenterView::Writing
            && !self.reload_document_on_return
            && self.document.as_ref().is_some_and(|doc| doc.path == path)
        {
            self.center_view = CenterView::Document;
            self.algorithm_ui.clear_input_focus();
            return true;
        }
        self.open_document(path, cx);
        self.center_view == CenterView::Document
            && self.document.as_ref().is_some_and(|doc| doc.path == path)
    }

    pub(crate) fn activate_search_selected(
        &mut self,
        mut window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        let Some(result) = self.search_results.get(self.search_selected).cloned() else {
            return;
        };
        if self.search_mode != SearchMode::Associations {
            self.close_search(window.as_deref_mut(), cx);
        }
        match result {
            SearchResult::Association(hit) => return self.choose_association(hit, window, cx),
            SearchResult::Region(hit) => {
                let exists = self.session.as_ref().is_some_and(|session| {
                    session.registry().file.regions.iter().any(|region| {
                        region.id == hit.region_id
                            && reading_pair::same_source(&region.theory.path, &hit.path)
                    })
                });
                if exists
                    && self
                        .route_draft_region(&hit, window.as_deref_mut(), cx)
                        .unwrap_or_else(|| self.open_search_target(&hit.path, cx))
                {
                    self.select_region(&hit.region_id, cx);
                    if let Some((line, _)) = self.highlight {
                        self.go_to_document_line(line as u32, cx);
                    }
                }
            }
            SearchResult::Path(entry) => {
                if let Some(window) = window.as_deref_mut() {
                    if self.search_mode == SearchMode::QuickOpen
                        && self.activate_file_with_drafts(&entry.path, window, cx)
                    {
                        return;
                    }
                }
                if self.open_search_target(&entry.path, cx) {
                    if let Some(window) = window.as_deref_mut() {
                        self.edit_selected_source(&entry.path, window, cx);
                    }
                }
            }
            SearchResult::Content(hit) => self.open_content_result(&hit, window.as_deref_mut(), cx),
            SearchResult::Symbol(hit) => {
                if self.open_search_target(&hit.path, cx) {
                    self.go_to_document_line(hit.line, cx);
                }
            }
        }
        if !self.editing || self.editor.is_none() {
            if let Some(window) = window {
                window.focus(&self.root_focus, cx);
            }
        }
        cx.notify();
    }

    pub(crate) fn activate_search_result(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if index < self.search_results.len() {
            self.search_selected = index;
            self.activate_search_selected(Some(window), cx);
        }
    }
}
