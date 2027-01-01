//! `app.rs` 拆出的构造与文档模型安装。

use super::*;

impl HeronApp {
    pub(crate) fn root_focus(&self) -> &FocusHandle {
        &self.root_focus
    }

    /// 代码编辑器实际字号：手动设置优先，「自动」沿用对照分栏的阶梯。
    /// 只作用于两个代码编辑器；TeX 与 PDF 版式仍用各自的字号。
    pub(crate) fn code_font_size(&self) -> f32 {
        self.code_font.unwrap_or_else(|| self.paired_code_size())
    }

    pub(crate) fn new(project: Option<PathBuf>, data_dir: PathBuf, cx: &mut Context<Self>) -> Self {
        let code_memory = if cfg!(test) {
            Arc::new(CodeMemory::with_launch(
                std::env::temp_dir().join("heron-missing-code-memory-test-bin"),
                Vec::new(),
                Vec::new(),
            ))
        } else {
            Arc::new(CodeMemory::new())
        };
        Self::new_with_code_memory(project, data_dir, code_memory, cx)
    }

    pub(crate) fn new_with_code_memory(
        project: Option<PathBuf>,
        data_dir: PathBuf,
        code_memory: Arc<CodeMemory>,
        cx: &mut Context<Self>,
    ) -> Self {
        #[cfg(test)]
        tests::fixtures::track_app(&data_dir, cx);
        editor::Component::initialize(cx);
        let markdown_list = ListState::new(0, ListAlignment::Top, px(720.));
        let scroll_weak = cx.weak_entity();
        markdown_list.set_scroll_handler(move |event, _window, cx| {
            let index = event.visible_range.start;
            let _ = scroll_weak.update(cx, |app, cx| app.on_markdown_scroll(index, cx));
        });
        let (ui_settings, sidebar_open, settings_damaged, settings_error, nav_font, code_font) =
            match heron_app::load_ui_settings(&data_dir) {
                Ok(loaded) => (
                    loaded.settings,
                    loaded.reading_sidebar_open,
                    loaded.damaged,
                    None,
                    loaded.nav_font as f32,
                    loaded.code_font.map(f32::from),
                ),
                Err(error) => (
                    heron_app::UiSettings::default(),
                    None,
                    false,
                    Some(format!("无法读取设置：{error}")),
                    12.,
                    None,
                ),
            };
        if let Some(reduce_motion) = ui_settings.reduce_motion {
            // 显式偏好（含 false）优先于系统设置，保证「开关显示 = 实际行为 = 重启后行为」。
            cx.set_reduce_motion(reduce_motion);
        }
        let tool_library =
            std::array::from_fn(|index| tool_skins::library::Library::load(&data_dir, index));
        let mut app = Self {
            nav_font,
            code_font,
            data_dir,
            session: None,
            project_prompt_open: false,
            initial_document: std::env::var("HERON_DOCUMENT")
                .ok()
                .filter(|path| !path.trim().is_empty()),
            open_error: None,
            tree: explorer::FileTree::new(cx),
            sidebar: sidebar::Sidebar::new(sidebar_open, cx),
            document: None,
            reading_pair: None,
            source_drafts: reading_pair::Drafts::default(),
            pending_draft_pdf: None,
            source_recovery: reading_pair::SourceRecovery::default(),
            desk: reading_pair::Desk::default(),
            shell_menu: None,
            numerals: design::tokens::Numerals::new(gpui::FontFeatures::default()),
            selected_region: None,
            selected_link: None,
            selected_frame_link: None,
            highlight: None,
            excerpt: None,
            status: Status {
                tone: Tone::Info,
                message: "等待打开项目".to_string(),
            },
            warnings: Vec::new(),
            skipped_records: 0,
            pdf_generation: 0,
            pending_pdf_choice: None,
            pdf_render_busy: false,
            pdf_zoom: pdf::zoom::Zoom::default(),
            pdf_text: pdf::selection::Reader::new(cx),
            pdf_highlight_request: 0,
            root_focus: cx.focus_handle(),
            boot_focus: false,
            actions_focus: cx.focus_handle(),
            search_focus: cx.focus_handle(),
            editor_focus: cx.focus_handle(),
            editing: false,
            editor: None,
            editor_error: None,
            editor_reload: None,
            editor_crlf: false,
            editor_anchor: None,
            editor_gutter_anchor: None,
            editor_marked_range: None,
            editor_last_bounds: None,
            editor_scroll: ScrollHandle::new(),
            editor_scroll_offset: px(0.),
            editor_selecting: false,
            editor_typing_group: false,
            editor_focus_was_active: false,
            editor_visible_layouts: Vec::new(),
            editor_wrap: editor::WrapMap::default(),
            editor_syntax: editor::Syntax::default(),
            component: None,
            search_open: false,
            search_mode: SearchMode::QuickOpen,
            search_query: String::new(),
            search_cursor: 0,
            search_marked_range: None,
            search_last_layout: None,
            search_last_bounds: None,
            search_results: Vec::new(),
            search_selected: 0,
            search_loading: false,
            search_error: None,
            search_scanned: 0,
            search_truncated: false,
            search_diagnostics: 0,
            search_generation: 0,
            center_view: CenterView::Document,
            algorithm_generation: 0,
            algorithm_focus: cx.focus_handle().tab_stop(true),
            workspace_list_focus: cx.focus_handle().tab_stop(true),
            algorithm_ui: AlgorithmUiState::default(),
            outline_focus: cx.focus_handle(),
            code_outline: OutlineUiState::default(),
            snapshot_generation: 0,
            snapshot_focus: cx.focus_handle(),
            snapshot_ui: SnapshotUiState::default(),
            mcp_generation: 0,
            mcp_focus: cx.focus_handle(),
            mcp_ui: McpUiState::default(),
            ui_settings,
            tool_library,
            tool_importing: None,
            settings_damaged,
            settings_error,
            settings_data_dir_error: None,
            settings_section: 0,
            window_title_bar_style: heron_app::TitleBarStyle::System,
            code_memory,
            writing_generation: 0,
            writing_title_focus: cx.focus_handle().tab_stop(true),
            writing_export_focus: cx.focus_handle().tab_stop(true),
            writing_ui: WritingUiState::default(),
            writing_preview_list: ListState::new(0, ListAlignment::Top, px(720.)),
            saved_document_editor: None,
            reload_document_on_return: false,
            inspector_focus: cx.focus_handle(),
            inspector_edit: None,
            inspector_cursor: 0,
            inspector_anchor: None,
            inspector_marked_range: None,
            inspector_last_layout: None,
            inspector_last_bounds: None,
            inspector_links: RefCell::new(InspectorLinkCache {
                generation: 0,
                revision: 0,
                paper_path: None,
                paper_link: None,
                paper_source: None,
                region_count: 0,
                link_count: 0,
                selected_region: None,
                links: Vec::new(),
                total: 0,
            }),
            canvas: CanvasState::default(),
            stickies: reading_pair::StickyState::default(),
            tex: tex::Desk::default(),
            tool_effects: tool_motion::Effects::default(),
            pdf_annotations: reading_pair::annotate::State::default(),
            canvas_focus: cx.focus_handle(),
            canvas_positions: Vec::new(),
            document_scroll: UniformListScrollHandle::new(),
            markdown_list,
            last_markdown_save: None,
            reading_positions: Vec::new(),
            reading_writes: reading_progress::Writes::default(),
            pending_reading_selection: None,
            restoring_reading: false,
            reading_generation: 0,
        };
        if let Some(root) = project {
            app.load_project(root, cx);
        } else {
            app.status = Status::no_project();
        }
        app
    }

    pub(crate) fn on_markdown_scroll(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some((line, _)) = self
            .document
            .as_ref()
            .and_then(|document| document.markdown_line_ranges.get(index))
            .copied()
        else {
            return;
        };
        let changed = self.document.as_mut().is_some_and(|document| {
            let line = line as u32;
            if document.line == line {
                false
            } else {
                document.line = line;
                true
            }
        });
        if !changed {
            return;
        }
        if self.code_outline.sidebar_mode == SidebarMode::Paper {
            cx.notify();
        }
        let now = Instant::now();
        let should_save = self
            .last_markdown_save
            .is_none_or(|last| now.duration_since(last) >= Duration::from_millis(250));
        if should_save {
            self.last_markdown_save = Some(now);
            self.save_current_reading_position(false, cx);
        }
    }

    pub(crate) fn refresh_markdown_model(&mut self) {
        let built = self.document.as_ref().and_then(|document| {
            if document.is_pdf || document.error.is_some() || !is_markdown_path(&document.path) {
                return None;
            }
            let source = document.lines.join("\n");
            MarkdownModel::parse_for_path(source, &document.path).ok()
        });
        self.install_markdown_model(built);
    }

    pub(crate) fn install_markdown_model(&mut self, model: Option<MarkdownModel>) {
        let count = match model {
            Some(model) => {
                let ranges = crate::markdown_view::block_line_ranges(&model);
                let count = model.blocks().len();
                self.sidebar.paper = sidebar::paper::Index::markdown(&model, &ranges);
                if let Some(document) = &mut self.document {
                    document.markdown = Some(Arc::new(model));
                    document.markdown_line_ranges = ranges;
                }
                count
            }
            None => {
                if let Some(document) = &mut self.document {
                    document.markdown = None;
                    document.markdown_line_ranges.clear();
                }
                0
            }
        };
        self.markdown_list.reset(count);
    }

    pub(crate) fn scroll_markdown_to_line(&self, line: u32) {
        let Some(index) = self
            .document
            .as_ref()
            .and_then(|document| {
                crate::markdown_view::block_index_for_line(
                    &document.markdown_line_ranges,
                    line as usize,
                )
            })
            .filter(|index| *index < self.markdown_list.item_count())
        else {
            return;
        };
        self.markdown_list.scroll_to(gpui::ListOffset {
            item_ix: index,
            offset_in_item: px(0.),
        });
    }
}
