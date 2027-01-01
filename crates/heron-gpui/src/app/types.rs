//! `app.rs` 拆出的界面公共类型与状态。

use super::*;

pub(crate) fn ui_font() -> &'static str {
    if cfg!(windows) {
        "Microsoft YaHei UI"
    } else {
        "Noto Sans CJK SC"
    }
}

pub(crate) fn code_font() -> &'static str {
    if cfg!(windows) {
        "Cascadia Mono"
    } else {
        "DejaVu Sans Mono"
    }
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) enum Tone {
    Info,
    PaperCancelled,
    Warn,
    CloseDraft(Arc<reading_pair::CloseDraft>),
    Error,
    Success,
    EditorSaved,
}

impl Tone {
    pub(super) fn color(&self) -> u32 {
        match self {
            Self::Info | Self::PaperCancelled => MUTED,
            Self::Warn | Self::CloseDraft(_) => WARN,
            Self::Error => ERROR,
            Self::Success | Self::EditorSaved => OK,
        }
    }
}

pub(crate) struct Status {
    pub(super) tone: Tone,
    pub(super) message: String,
}

impl Status {
    pub(super) fn ready() -> Self {
        Self {
            tone: Tone::Info,
            message: "就绪".into(),
        }
    }

    pub(super) fn no_project() -> Self {
        Self {
            tone: Tone::Info,
            message: "尚未打开项目".into(),
        }
    }

    pub(super) fn clear_paper_cancellation(&mut self) {
        if self.tone == Tone::PaperCancelled {
            *self = Self::ready();
        }
    }
}

pub(crate) struct DocumentState {
    pub(super) path: String,
    pub(super) lines: Vec<String>,
    pub(super) markdown: Option<Arc<MarkdownModel>>,
    pub(super) markdown_line_ranges: Vec<(usize, usize)>,
    pub(super) encoding: String,
    pub(super) bytes: u64,
    pub(super) is_pdf: bool,
    pub(super) pdf: Option<PdfViewerState>,
    pub(super) pdf_digest: Option<String>,
    pub(super) line: u32,
    pub(super) pending_pdf_page: Option<usize>,
    pub(super) error: Option<String>,
}

pub(crate) struct PreparedText {
    pub(super) path: String,
    pub(super) editor: EditorDocument,
    pub(super) lines: Vec<String>,
    pub(super) markdown: Option<MarkdownModel>,
}

impl PreparedText {
    pub(super) fn new(path: String, editor: EditorDocument) -> Self {
        let lines = editor::document_lines(&editor);
        Self {
            path,
            editor,
            lines,
            markdown: None,
        }
    }
}

pub(crate) struct PdfViewerState {
    pub(super) document: PdfDocument,
    pub(super) scroll: ScrollHandle,
    pub(super) first_page: usize,
    pub(super) current_page: usize,
    pub(super) scroll_direction: i8,
    pub(super) schedule: pdf::Schedule,
    pub(super) pages: HashMap<usize, Arc<RenderImage>>,
    pub(super) page_lru: VecDeque<usize>,
    pub(super) raster_width: Option<u32>,
    pub(super) rendering: Option<pdf::Request>,
    pub(super) texts: HashMap<usize, Arc<PageText>>,
    pub(super) text_request: Option<pdf::selection::TextRequest>,
    pub(super) text_lru: VecDeque<usize>,
    pub(super) highlights: Vec<NormalizedRect>,
    pub(super) linked_page: Option<usize>,
    pub(super) highlight_loading: bool,
    pub(super) highlight_error: Option<String>,
    pub(super) error: Option<String>,
}

impl PdfViewerState {
    pub(super) fn new(document: PdfDocument) -> Self {
        Self {
            document,
            scroll: ScrollHandle::new(),
            first_page: 0,
            current_page: 0,
            scroll_direction: 0,
            schedule: pdf::Schedule::default(),
            pages: HashMap::new(),
            page_lru: VecDeque::new(),
            raster_width: None,
            rendering: None,
            texts: HashMap::new(),
            text_request: None,
            text_lru: VecDeque::new(),
            highlights: Vec::new(),
            linked_page: None,
            highlight_loading: false,
            highlight_error: None,
            error: None,
        }
    }

    pub(super) fn insert_text(&mut self, page: usize, text: Arc<PageText>) {
        self.text_lru.retain(|cached| *cached != page);
        self.text_lru.push_back(page);
        self.texts.insert(page, text);
        while self.text_lru.len() > PDF_CACHE_LIMIT {
            if let Some(oldest) = self.text_lru.pop_front() {
                self.texts.remove(&oldest);
            }
        }
    }
}

pub(crate) enum PdfSelection {
    Area {
        page: usize,
        rect: NormalizedRect,
    },
    Quote {
        page: usize,
        region_id: String,
        quote: String,
        occurrence: usize,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SearchMode {
    QuickOpen,
    Content,
    Associations,
    Symbols,
}

pub(crate) const SEARCH_MODES: [(SearchMode, &str, &str); 4] = [
    (SearchMode::QuickOpen, "快速打开", "search-mode-open"),
    (SearchMode::Content, "项目搜索", "search-mode-content"),
    (SearchMode::Associations, "关联", "search-mode-associations"),
    (SearchMode::Symbols, "符号", "search-mode-symbols"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum InputTarget {
    Search,
    Outline,
    Editor,
    Algorithm,
    Snapshot,
    Inspector,
    CanvasNote,
    Writing,
    Mcp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CenterView {
    Document,
    Algorithms,
    Snapshots,
    Writing,
    Settings,
}

use shell::ShellMenu;

#[derive(Clone, Debug)]
pub(crate) enum SearchResult {
    Association(heron_app::associations::Hit),
    Path(PathSearchEntry),
    Region(RegionSearchHit),
    Content(SearchHit),
    Symbol(OutlineSearchHit),
}

#[derive(Clone, Debug)]
pub(crate) struct OutlineSearchHit {
    pub(super) path: String,
    pub(super) qualified_name: String,
    pub(super) kind: CodeSymbolKind,
    pub(super) line: u32,
    #[allow(dead_code)]
    pub(super) language: String,
    pub(super) detail: String,
}

pub(crate) struct SearchOutcome {
    pub(super) results: Vec<SearchResult>,
    pub(super) scanned: u32,
    pub(super) truncated: bool,
    pub(super) diagnostics: u32,
    pub(super) error: Option<String>,
}

impl DocumentState {
    pub(super) fn text(
        path: String,
        lines: Vec<String>,
        editor: &EditorDocument,
        line: u32,
    ) -> Self {
        Self {
            path,
            lines,
            markdown: None,
            markdown_line_ranges: Vec::new(),
            encoding: editor.encoding().name().to_owned(),
            bytes: editor.byte_len(),
            is_pdf: false,
            pdf: None,
            pdf_digest: None,
            line,
            pending_pdf_page: None,
            error: None,
        }
    }

    pub(super) fn pdf(path: &str, pending_pdf_page: Option<usize>) -> Self {
        Self {
            path: path.to_string(),
            lines: Vec::new(),
            markdown: None,
            markdown_line_ranges: Vec::new(),
            encoding: "PDF".to_string(),
            bytes: 0,
            is_pdf: true,
            pdf: None,
            pdf_digest: None,
            line: 1,
            pending_pdf_page,
            error: None,
        }
    }

    pub(super) fn error(path: &str, message: String) -> Self {
        Self {
            path: path.to_string(),
            lines: Vec::new(),
            markdown: None,
            markdown_line_ranges: Vec::new(),
            encoding: String::new(),
            bytes: 0,
            is_pdf: false,
            pdf: None,
            pdf_digest: None,
            line: 1,
            pending_pdf_page: None,
            error: Some(message),
        }
    }
}

pub(crate) struct CodeExcerpt {
    pub(super) checked_link: Option<String>,
    pub(super) path: String,
    pub(super) start: u32,
    pub(super) end: u32,
    pub(super) lines: Vec<(usize, String)>,
    pub(super) error: Option<String>,
}

pub(crate) struct InspectorLinkCache {
    pub(super) generation: u64,
    pub(super) revision: u64,
    pub(super) paper_path: Option<String>,
    pub(super) paper_link: Option<String>,
    pub(super) paper_source: Option<String>,
    pub(super) region_count: usize,
    pub(super) link_count: usize,
    pub(super) selected_region: Option<String>,
    pub(super) links: Vec<Link>,
    pub(super) total: usize,
}

pub(crate) struct FileReload {
    pub(super) generation: u64,
    pub(super) path: PathBuf,
    pub(super) revision: u64,
}

pub(crate) struct HeronApp {
    pub(super) data_dir: PathBuf,
    pub(super) session: Option<ProjectSession>,
    pub(super) project_prompt_open: bool,
    pub(super) initial_document: Option<String>,
    pub(super) open_error: Option<String>,
    pub(super) tree: explorer::FileTree,
    pub(super) sidebar: sidebar::Sidebar,
    pub(super) document: Option<DocumentState>,
    pub(super) reading_pair: Option<reading_pair::ReadingPair>,
    pub(super) source_drafts: reading_pair::Drafts,
    pub(super) pending_draft_pdf: Option<gpui::Task<()>>,
    pub(super) source_recovery: reading_pair::SourceRecovery,
    pub(super) desk: reading_pair::Desk,
    /// 外壳顶栏「文件/项目 ▾」的下拉状态；None = 收着。
    pub(super) shell_menu: Option<ShellMenu>,
    pub(super) numerals: design::tokens::Numerals,
    pub(super) selected_region: Option<String>,
    pub(super) selected_link: Option<String>,
    pub(super) selected_frame_link: Option<String>,
    pub(super) highlight: Option<(usize, usize)>,
    pub(super) excerpt: Option<CodeExcerpt>,
    pub(super) status: Status,
    pub(super) warnings: Vec<String>,
    pub(super) skipped_records: u32,
    pub(super) pdf_generation: u64,
    pub(super) pending_pdf_choice: Option<u64>,
    pub(super) pdf_render_busy: bool,
    pub(super) pdf_zoom: pdf::zoom::Zoom,
    pub(super) pdf_text: pdf::selection::Reader,
    pub(super) pdf_highlight_request: u64,
    pub(super) root_focus: FocusHandle,
    pub(super) boot_focus: bool,
    pub(super) actions_focus: FocusHandle,
    pub(super) search_focus: FocusHandle,
    pub(super) editor_focus: FocusHandle,
    pub(super) editing: bool,
    pub(super) editor: Option<EditorDocument>,
    pub(super) editor_error: Option<String>,
    pub(super) editor_reload: Option<Arc<FileReload>>,
    pub(super) editor_crlf: bool,
    pub(super) editor_anchor: Option<Position>,
    /// 行号栏拖选（S1 的代码侧框选唯一入口）：按下时记起始行，松手画行框。
    pub(super) editor_gutter_anchor: Option<usize>,
    pub(super) editor_marked_range: Option<Range<usize>>,
    pub(super) editor_last_bounds: Option<Bounds<Pixels>>,
    pub(super) editor_scroll: ScrollHandle,
    pub(super) editor_scroll_offset: Pixels,
    pub(super) editor_selecting: bool,
    pub(super) editor_typing_group: bool,
    pub(super) editor_focus_was_active: bool,
    pub(super) editor_visible_layouts: Vec<(usize, ShapedLine)>,
    pub(super) editor_wrap: editor::WrapMap,
    pub(super) editor_syntax: editor::Syntax,
    pub(super) component: Option<editor::Component>,
    pub(super) search_open: bool,
    pub(super) search_mode: SearchMode,
    pub(super) search_query: String,
    pub(super) search_cursor: usize,
    pub(super) search_marked_range: Option<Range<usize>>,
    pub(super) search_last_layout: Option<ShapedLine>,
    pub(super) search_last_bounds: Option<Bounds<Pixels>>,
    pub(super) search_results: Vec<SearchResult>,
    pub(super) search_selected: usize,
    pub(super) search_loading: bool,
    pub(super) search_error: Option<String>,
    pub(super) search_scanned: u32,
    pub(super) search_truncated: bool,
    pub(super) search_diagnostics: u32,
    pub(super) search_generation: u64,
    pub(super) center_view: CenterView,
    pub(super) algorithm_generation: u64,
    pub(super) algorithm_focus: FocusHandle,
    pub(super) workspace_list_focus: FocusHandle,
    pub(super) algorithm_ui: AlgorithmUiState,
    pub(super) outline_focus: FocusHandle,
    pub(super) code_outline: OutlineUiState,
    pub(super) snapshot_generation: u64,
    pub(super) snapshot_focus: FocusHandle,
    pub(super) snapshot_ui: SnapshotUiState,
    pub(super) mcp_generation: u64,
    pub(super) mcp_focus: FocusHandle,
    pub(super) mcp_ui: McpUiState,
    /// 应用级界面设置（data_dir/config.json 里的三个键），设置页读写的就是它。
    pub(super) ui_settings: heron_app::UiSettings,
    /// 当前工具皮肤（内置或自定义图集），设置页切换的就是它。
    pub(super) tool_library: [tool_skins::library::Library; 4],
    pub(super) tool_importing: Option<usize>,
    pub(super) settings_damaged: bool,
    pub(super) settings_error: Option<String>,
    pub(super) settings_data_dir_error: Option<String>,
    pub(super) settings_section: usize,
    /// 当前窗口实际使用的标题栏样式（main.rs 建窗时告诉 app），用来判断「重启后生效」。
    pub(super) window_title_bar_style: heron_app::TitleBarStyle,
    pub(super) code_memory: Arc<CodeMemory>,
    pub(super) writing_generation: u64,
    pub(super) writing_title_focus: FocusHandle,
    pub(super) writing_export_focus: FocusHandle,
    pub(super) writing_ui: WritingUiState,
    pub(super) writing_preview_list: ListState,
    pub(super) saved_document_editor: Option<SavedDocumentEditor>,
    pub(super) reload_document_on_return: bool,
    pub(super) inspector_focus: FocusHandle,
    pub(super) inspector_edit: Option<InspectorEdit>,
    pub(super) inspector_cursor: usize,
    pub(super) inspector_anchor: Option<usize>,
    pub(super) inspector_marked_range: Option<Range<usize>>,
    pub(super) inspector_last_layout: Option<ShapedLine>,
    pub(super) inspector_last_bounds: Option<Bounds<Pixels>>,
    pub(super) inspector_links: RefCell<InspectorLinkCache>,
    pub(super) canvas: CanvasState,
    pub(super) stickies: reading_pair::StickyState,
    pub(super) tex: tex::Desk,
    pub(super) tool_effects: tool_motion::Effects,
    pub(super) nav_font: f32,
    /// 代码字号手动覆盖；None = 自动，跟随对照分栏。
    pub(super) code_font: Option<f32>,
    pub(super) pdf_annotations: reading_pair::annotate::State,
    pub(super) canvas_focus: FocusHandle,
    pub(super) canvas_positions: Vec<CanvasSavedPosition>,
    pub(super) document_scroll: UniformListScrollHandle,
    pub(super) markdown_list: ListState,
    pub(super) last_markdown_save: Option<Instant>,
    pub(super) reading_positions: Vec<ReadingPosition>,
    pub(super) reading_writes: reading_progress::Writes,
    pub(super) pending_reading_selection: Option<ReadingSelection>,
    pub(super) restoring_reading: bool,
    pub(super) reading_generation: u64,
}
