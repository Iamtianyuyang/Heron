//! `app.rs` 拆出的项目加载与文档打开。

use super::*;

impl HeronApp {
    pub(crate) fn load_project(&mut self, root: PathBuf, cx: &mut Context<Self>) {
        if self.guard_tex(cx) {
            return;
        }
        if self.research_copy_open()
            || self.guard_project_buffers(cx)
            || self.guard_preference_write(cx)
        {
            return;
        }
        if self.guard_dirty_writing("切换项目") {
            cx.notify();
            return;
        }
        if self.guard_dirty_inspector("打开其他项目") {
            cx.notify();
            return;
        }
        if self.guard_dirty_canvas_note("打开其他项目") {
            cx.notify();
            return;
        }
        let same_project = std::fs::canonicalize(&root).ok().is_some_and(|canonical| {
            self.session
                .as_ref()
                .is_some_and(|session| session.root() == canonical)
        });
        if same_project {
            self.status = Status {
                tone: Tone::Info,
                message: "该项目已经打开".to_string(),
            };
            cx.notify();
            return;
        }
        let next_session = match open_project(&root, &self.data_dir) {
            Ok(session) => session,
            Err(error) => {
                let message = error.to_string();
                self.open_error = Some(message.clone());
                // The welcome surface places the error next to its retry action.
                self.status = if self.session.is_none() && self.center_view != CenterView::Settings
                {
                    Status::no_project()
                } else {
                    Status {
                        tone: Tone::Error,
                        message,
                    }
                };
                cx.notify();
                return;
            }
        };
        if let Some(session) = self.session.as_mut() {
            if let Err(error) = session.close() {
                drop(next_session);
                self.status = Status {
                    tone: Tone::Error,
                    message: format!("无法关闭当前项目：{error}"),
                };
                cx.notify();
                return;
            }
        }
        self.discard_inspector_edit();
        self.canvas.reset_for_project();
        self.canvas_positions.clear();
        self.reset_paper_index();
        self.pdf_generation = self.pdf_generation.wrapping_add(1);
        self.pdf_highlight_request = self.pdf_highlight_request.wrapping_add(1);
        self.search_generation = self.search_generation.wrapping_add(1);
        self.reading_generation = self.reading_generation.wrapping_add(1);
        self.reset_algorithms_for_project();
        self.reset_snapshots_for_project();
        self.reset_mcp_for_project();
        self.reset_writing_for_project();
        self.center_view = CenterView::Document;
        self.search_open = false;
        self.search_results.clear();
        self.search_diagnostics = 0;
        self.editing = false;
        self.editor = None;
        self.editor_error = None;
        self.editor_reload = None;
        self.editor_anchor = None;
        self.editor_marked_range = None;
        self.editor_last_bounds = None;
        self.editor_scroll_offset = px(0.);
        self.editor_selecting = false;
        self.editor_typing_group = false;
        self.editor_visible_layouts.clear();
        self.editor_wrap = editor::WrapMap::default();
        self.editor_syntax = editor::Syntax::default();
        self.component = None;
        self.reading_positions.clear();
        self.reading_writes = reading_progress::Writes::default();
        self.pending_reading_selection = None;
        self.restoring_reading = true;
        self.stickies = reading_pair::StickyState::default();
        self.tex = tex::Desk::default();
        self.session = None;
        self.open_error = None;
        self.document = None;
        self.reading_pair = None;
        self.desk = reading_pair::Desk::default();
        self.shell_menu = None;
        self.selected_region = None;
        self.selected_link = None;
        self.selected_frame_link = None;
        self.highlight = None;
        self.excerpt = None;
        self.last_markdown_save = None;
        self.markdown_list.reset(0);
        self.warnings = next_session.warnings().to_vec();
        self.skipped_records = next_session.skipped_records();
        if let Ok(reading) = next_session.reading_state() {
            self.reading_positions = reading.positions;
            self.pending_reading_selection = reading.selection;
        }
        self.pending_draft_pdf = None;
        self.source_drafts = reading_pair::Drafts::default();
        self.source_recovery = reading_pair::SourceRecovery::open(&next_session);
        self.session = Some(next_session);
        self.load_research_copy_identity();
        self.prepare_code_memory_for_project(cx);
        self.sync_canvas_positions();
        self.refresh_tree(cx);
        self.auto_open_document(cx);
        self.on_project_loaded_writing(cx);
        self.restore_reading_selection(cx);
        self.open_initial_pair(cx);
        self.restoring_reading = false;
        let name = self
            .session
            .as_ref()
            .and_then(|session| session.root().file_name())
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_else(|| "项目".to_string());
        let warning = if self.skipped_records > 0 {
            format!("，已跳过 {} 条损坏记录", self.skipped_records)
        } else {
            String::new()
        };
        self.status = Status {
            tone: if self.skipped_records > 0 {
                Tone::Warn
            } else {
                Tone::Success
            },
            message: format!("已打开 {name} · 从 SQLite 载入{}", warning),
        };
    }

    pub(crate) fn open_project_action(&mut self, cx: &mut Context<Self>) {
        if self.project_prompt_open {
            return;
        }
        if self.guard_project_buffers(cx)
            || self.guard_dirty_writing("切换项目")
            || self.guard_dirty_inspector("打开其他项目")
            || self.guard_dirty_canvas_note("打开其他项目")
        {
            cx.notify();
            return;
        }
        self.project_prompt_open = true;
        self.status = Status {
            tone: Tone::Info,
            message: "正在选择 Heron 项目目录…".to_string(),
        };
        let receiver = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("选择 Heron 项目目录".into()),
        });
        cx.spawn(async move |this, cx| {
            let response = receiver.await;
            let _ = this.update(cx, |app, cx| {
                app.project_prompt_open = false;
                match response {
                    Ok(Ok(Some(paths))) => {
                        if let Some(root) = paths.into_iter().next() {
                            app.load_project(root, cx);
                        }
                    }
                    Ok(Ok(None)) | Err(_) => {
                        app.status = Status {
                            tone: Tone::Info,
                            message: "已取消选择项目目录".to_string(),
                        };
                    }
                    Ok(Err(error)) => {
                        app.status = Status {
                            tone: Tone::Error,
                            message: format!("无法打开项目目录选择器：{error}"),
                        };
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn auto_open_document(&mut self, cx: &mut Context<Self>) {
        let Some(session) = &self.session else {
            return;
        };
        let candidate = self
            .initial_document
            .take()
            .or_else(|| match &self.pending_reading_selection {
                Some(selection) => selection
                    .document_path
                    .clone()
                    .filter(|path| !path.trim().is_empty()),
                None => reading_progress::recent_document(session, &self.reading_positions),
            })
            .or_else(|| paper_pdf(session))
            .or_else(|| theory_markdown(session));
        if let Some(path) = candidate {
            self.open_document(&path, cx);
        } else {
            self.tree.await_initial_document = true;
        }
    }

    pub(crate) fn restore_reading_selection(&mut self, cx: &mut Context<Self>) {
        let pending = self.pending_reading_selection.clone();
        let valid_region = pending.as_ref().and_then(|selection| {
            selection.region_id.as_ref().filter(|id| {
                self.session.as_ref().is_some_and(|session| {
                    session
                        .registry()
                        .file
                        .regions
                        .iter()
                        .any(|region| &region.id == *id)
                })
            })
        });
        let valid_link = pending.as_ref().and_then(|selection| {
            selection.link_id.as_ref().filter(|id| {
                self.session.as_ref().is_some_and(|session| {
                    session
                        .registry()
                        .file
                        .links
                        .iter()
                        .any(|link| &link.id == *id)
                })
            })
        });
        match (valid_region, valid_link) {
            (Some(region_id), Some(link_id)) => {
                self.set_selected_source_code_link(None);
                self.selected_region = Some(region_id.clone());
                self.selected_link = Some(link_id.clone());
                self.refresh_highlight();
                self.refresh_excerpt();
                self.sync_pdf_selection(cx);
            }
            (Some(region_id), None) => self.select_region(region_id, cx),
            (None, Some(link_id)) => self.select_link(link_id, cx),
            (None, None) => self.select_first_region(cx),
        }
    }

    pub(crate) fn select_first_region(&mut self, cx: &mut Context<Self>) {
        let first = self.session.as_ref().and_then(|session| {
            session
                .registry()
                .file
                .regions
                .first()
                .map(|r| r.id.clone())
        });
        self.set_selected_source_code_link(None);
        self.selected_region = first;
        self.selected_link = None;
        self.refresh_highlight();
        self.refresh_excerpt();
        self.sync_pdf_selection(cx);
    }

    pub(crate) fn open_document(&mut self, path: &str, cx: &mut Context<Self>) {
        if self.tex.editing_insert() {
            self.sticky_error("请先保存或取消推导", cx);
            return;
        }
        if self.request_tex_file(path, cx) {
            return;
        }
        if self.route_draft_paper(path, cx).is_some() {
            return;
        }
        self.open_document_without_draft_switch(path, cx);
    }

    pub(crate) fn open_document_without_draft_switch(
        &mut self,
        path: &str,
        cx: &mut Context<Self>,
    ) {
        if self.guard_file_composition(cx) || self.guard_source_draft(cx) {
            return;
        }
        if self.has_parked_source_draft(path) {
            self.status = Status {
                tone: Tone::Warn,
                message: format!("请从「草稿」切回 {path}，核对文件状态"),
            };
            cx.notify();
            return;
        }
        if self.center_view == CenterView::Writing
            && (self.editor_marked_range.is_some() || self.writing_marked_text_range().is_some())
        {
            self.status = Status {
                tone: Tone::Warn,
                message: "请先完成输入法选字，或按 Esc 取消选字".into(),
            };
            cx.notify();
            return;
        }
        if self.guard_dirty_writing("切换文件") {
            cx.notify();
            return;
        }
        if self.guard_dirty_inspector("切换文件") {
            cx.notify();
            return;
        }
        if self.guard_dirty_canvas_note("切换文件") {
            cx.notify();
            return;
        }
        if self.center_view == CenterView::Writing {
            self.leave_writing_view();
            self.center_view = CenterView::Document;
            self.algorithm_ui.clear_input_focus();
            if !self.reload_document_on_return
                && self.reading_pair.is_none()
                && self.document.as_ref().is_some_and(|doc| doc.path == path)
            {
                cx.notify();
                return;
            }
        }
        self.snapshot_ui.clear_input_focus();
        if self.standalone_conflict()
            || (self.editing && self.editor.as_ref().is_some_and(|editor| editor.dirty()))
        {
            if self
                .document
                .as_ref()
                .is_some_and(|document| normalize_path(&document.path) == normalize_path(path))
            {
                self.center_view = CenterView::Document;
                self.algorithm_ui.clear_input_focus();
                cx.notify();
                return;
            }
            self.status = Status {
                tone: Tone::Warn,
                message: "当前文件有未保存修改，请先保存（Ctrl+S）再切换文件".to_string(),
            };
            cx.notify();
            return;
        }
        if self.session.is_none() {
            return;
        }
        self.reload_document_on_return = false;
        self.reset_document_view(path);
        self.load_document_content(path, None, cx);
    }

    pub(crate) fn reset_document_view(&mut self, path: &str) {
        self.cancel_association_pdf();
        self.pending_draft_pdf = None;
        self.clear_code_outline_for_document();
        self.pending_pdf_choice = None;
        self.prepare_desk_for_file(path);
        self.reading_pair = None;
        self.canvas.active = false;
        self.canvas.return_pair = None;
        self.canvas.menu = None;
        self.canvas.pending_rewire = None;
        self.center_view = CenterView::Document;
        self.algorithm_ui.clear_input_focus();
        self.discard_inspector_edit();
        self.canvas.drag = None;
        self.canvas.hover = None;
        self.canvas.scroll_y = 0.0;
        self.canvas.scene.borrow_mut().take();
        self.reset_paper_index();
        self.pdf_generation = self.pdf_generation.wrapping_add(1);
        self.pdf_highlight_request = self.pdf_highlight_request.wrapping_add(1);
        self.editing = false;
        self.reset_shared_editor_state();
        self.last_markdown_save = None;
    }

    pub(crate) fn load_document_content(
        &mut self,
        path: &str,
        prepared: Option<PreparedText>,
        cx: &mut Context<Self>,
    ) {
        let Some(session) = &self.session else {
            return;
        };
        if path.to_ascii_lowercase().ends_with(".pdf") {
            self.begin_pdf_view(path, cx);
            self.open_pdf(path.to_string(), cx);
            cx.notify();
            return;
        }
        let reading = self.saved_reading_position(path).cloned();
        let target = prepared.map_or_else(
            || {
                editor::open_file(session, path)
                    .map(|(path, editor)| PreparedText::new(path, editor))
            },
            Ok,
        );
        match target {
            Ok(PreparedText {
                path: relative,
                mut editor,
                lines,
                markdown,
            }) => {
                self.source_recovery.prefer(&relative);
                let saved_line = reading
                    .map(|position| position.line.max(1) as usize)
                    .unwrap_or(1)
                    .min(lines.len().max(1));
                self.document_scroll
                    .scroll_to_item(saved_line.saturating_sub(1), gpui::ScrollStrategy::Top);
                let _ = editor.set_selection(TextRange::cursor(Position {
                    line: saved_line.saturating_sub(1),
                    column: 0,
                }));
                self.editor_crlf = editor.contains_crlf();
                let target_top =
                    ((saved_line.saturating_sub(1) as f32) * self.editor_wrap.row_height() - 40.)
                        .max(0.);
                self.editor_scroll
                    .set_offset(point(px(0.), px(-target_top)));
                self.document = Some(DocumentState::text(
                    relative,
                    lines,
                    &editor,
                    saved_line as u32,
                ));
                self.editor = Some(editor);
                if markdown.is_some() {
                    self.install_markdown_model(markdown);
                } else {
                    self.refresh_markdown_model();
                }
                if self
                    .document
                    .as_ref()
                    .is_some_and(|document| document.markdown.is_some())
                {
                    self.scroll_markdown_to_line(saved_line as u32);
                }
                self.reload_code_outline(cx);
            }
            Err(error) => {
                self.document = Some(DocumentState::error(path, error.to_string()));
                self.refresh_markdown_model();
                self.status = Status {
                    tone: Tone::Error,
                    message: error.to_string(),
                };
            }
        }
        self.refresh_highlight();
        if self
            .document
            .as_ref()
            .is_some_and(|document| !document.is_pdf && document.error.is_none())
        {
            self.save_current_reading_position(true, cx);
        }
        if self
            .document
            .as_ref()
            .is_some_and(|document| document.error.is_none())
        {
            self.save_current_reading_selection();
            self.reveal_current_file(cx);
        }
    }
}
