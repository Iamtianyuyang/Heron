use std::cell::{Ref, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    div, fill, img, list, point, prelude::*, px, relative, rgb, rgba, size, uniform_list,
    AnyElement, Bounds, Context, Element, ElementId, ElementInputHandler, Entity,
    EntityInputHandler, FocusHandle, Focusable, GlobalElementId, InspectorElementId, IntoElement,
    LayoutId, ListAlignment, ListState, PaintQuad, Pixels, Render, RenderImage, ScrollHandle,
    ShapedLine, SharedString, Style, TextRun, UTF16Selection, UniformListScrollHandle, Window,
};
use heron_app::{
    code_language_label, code_symbol_kind_label, open_project, CodeMemory, CodeSymbolKind,
    PathSearchEntry, ProjectSession, RegionSearchHit, SearchHit,
};
use heron_domain::links::{Link, RegionKind};
use heron_editor::{EditorDocument, Position, TextRange};
use heron_markdown::MarkdownModel;
use heron_pdf::{NormalizedRect, PageText, PdfDocument, RenderOptions, RenderedPage};
use heron_store::{Database, HistoryEntityKind, HistoryEntry, ReadingPosition, ReadingSelection};

mod algorithms;
mod canvas;
mod canvas_input;
mod canvas_ui;
mod chrome;
mod code_outline;
mod design;
mod editor;
mod experiments;
mod explorer;
mod inspector_edit;
mod mcp;
mod mcp_selection;
mod pdf;
mod reading_pair;
mod reading_progress;
mod settings_page;
mod sidebar;
mod snapshots;
mod widgets;
mod window_close;
mod writing;

use algorithms::AlgorithmUiState;
use canvas::{CanvasSavedPosition, CanvasState};
use code_outline::{OutlineUiState, SidebarMode};
use design::tokens;
use experiments::ExperimentUiState;
use inspector_edit::{inspector_danger_button, inspector_secondary_button, InspectorEdit};
use mcp::McpUiState;
use snapshots::SnapshotUiState;
use writing::{SavedDocumentEditor, WritingUiState};

// S0：旧色板降级为 `design::tokens` 的别名（唯一定义点在 tokens.rs）。
// `BORDER`（旧实色 0xDDE2E8）与 `PALETTE` 按规格保留原定义（p4-slice-plan.md §4 S0）。
const BG: u32 = tokens::BG;
const PANEL: u32 = tokens::PANEL;
const SIDEBAR: u32 = tokens::SIDEBAR;
const BORDER: u32 = 0xDDE2E8;
const TEXT: u32 = tokens::TEXT;
const MUTED: u32 = tokens::MUTED;
const FAINT: u32 = tokens::DISABLED;
const ACCENT: u32 = tokens::ACCENT;
const ACCENT_SOFT: u32 = tokens::ACCENT_SOFT;
const HIGHLIGHT: u32 = tokens::ACCENT_SOFT;
const ERROR: u32 = tokens::DANGER;
const WARN: u32 = tokens::WARN;
const OK: u32 = tokens::OK;
const PDF_CACHE_LIMIT: usize = 3;
// S1：编辑器行几何 / 当前行不再持有页面局部数值定义，全部指向 `tokens`。
// 名称保留为别名，因为 editor/、阅读台命中测试、粘纸几何与写作页共 80 处引用
// （p4-slice-plan.md §4 S0「被外部引用时保留别名而非删引用」）。
const EDITOR_CURRENT_LINE: u32 = tokens::CURRENT_LINE;
const EDITOR_LINE_HEIGHT: f32 = tokens::CODE_LINE;
const EDITOR_GUTTER_WIDTH: f32 = tokens::CODE_GUTTER;
const EDITOR_TOP_PADDING: f32 = tokens::CODE_TOP_PAD;
const EDITOR_BOTTOM_PADDING: f32 = tokens::CODE_BOTTOM_PAD;
const SIDEBAR_WIDTH: f32 = tokens::SIDEBAR_WIDTH;
const INSPECTOR_WIDTH: f32 = tokens::INSPECTOR_WIDTH;
const PALETTE: [u32; 8] = [
    0x2563EB, 0x0D9488, 0x7C3AED, 0xC026D3, 0xEA580C, 0xCA8A04, 0x16A34A, 0xDC2626,
];

fn ui_font() -> &'static str {
    if cfg!(windows) {
        "Microsoft YaHei UI"
    } else {
        "Noto Sans CJK SC"
    }
}

fn code_font() -> &'static str {
    if cfg!(windows) {
        "Cascadia Mono"
    } else {
        "DejaVu Sans Mono"
    }
}

#[derive(Clone, PartialEq, Eq)]
enum Tone {
    Info,
    PaperCancelled,
    Warn,
    CloseDraft(Arc<reading_pair::CloseDraft>),
    Error,
    Success,
    EditorSaved,
}

impl Tone {
    fn color(&self) -> u32 {
        match self {
            Self::Info | Self::PaperCancelled => MUTED,
            Self::Warn | Self::CloseDraft(_) => WARN,
            Self::Error => ERROR,
            Self::Success | Self::EditorSaved => OK,
        }
    }
}

struct Status {
    tone: Tone,
    message: String,
}

impl Status {
    fn ready() -> Self {
        Self {
            tone: Tone::Info,
            message: "就绪".into(),
        }
    }

    fn clear_paper_cancellation(&mut self) {
        if self.tone == Tone::PaperCancelled {
            *self = Self::ready();
        }
    }
}

struct DocumentState {
    path: String,
    lines: Vec<String>,
    markdown: Option<Arc<MarkdownModel>>,
    markdown_line_ranges: Vec<(usize, usize)>,
    encoding: String,
    bytes: u64,
    is_pdf: bool,
    pdf: Option<PdfViewerState>,
    pdf_digest: Option<String>,
    line: u32,
    pending_pdf_page: Option<usize>,
    error: Option<String>,
}

struct PreparedText {
    path: String,
    editor: EditorDocument,
    lines: Vec<String>,
    markdown: Option<MarkdownModel>,
}

impl PreparedText {
    fn new(path: String, editor: EditorDocument) -> Self {
        let lines = editor::document_lines(&editor);
        Self {
            path,
            editor,
            lines,
            markdown: None,
        }
    }
}

struct PdfViewerState {
    document: PdfDocument,
    scroll: ScrollHandle,
    first_page: usize,
    current_page: usize,
    scroll_direction: i8,
    schedule: pdf::Schedule,
    pages: HashMap<usize, Arc<RenderImage>>,
    page_lru: VecDeque<usize>,
    raster_width: Option<u32>,
    rendering: Option<pdf::Request>,
    texts: HashMap<usize, Arc<PageText>>,
    text_request: Option<pdf::selection::TextRequest>,
    text_lru: VecDeque<usize>,
    highlights: Vec<NormalizedRect>,
    linked_page: Option<usize>,
    highlight_loading: bool,
    highlight_error: Option<String>,
    error: Option<String>,
}

impl PdfViewerState {
    fn new(document: PdfDocument) -> Self {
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

    fn insert_text(&mut self, page: usize, text: Arc<PageText>) {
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

enum PdfSelection {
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
enum SearchMode {
    QuickOpen,
    Content,
    Associations,
    Symbols,
}

const SEARCH_MODES: [(SearchMode, &str, &str); 4] = [
    (SearchMode::QuickOpen, "快速打开", "search-mode-open"),
    (SearchMode::Content, "项目搜索", "search-mode-content"),
    (SearchMode::Associations, "关联", "search-mode-associations"),
    (SearchMode::Symbols, "符号", "search-mode-symbols"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum InputTarget {
    Search,
    Outline,
    Editor,
    Algorithm,
    Snapshot,
    Inspector,
    CanvasNote,
    Experiment,
    Writing,
    Mcp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CenterView {
    Document,
    Algorithms,
    Snapshots,
    Experiments,
    Writing,
    Settings,
}

#[derive(Clone, Debug)]
enum SearchResult {
    Association(heron_app::session::associations::Hit),
    Path(PathSearchEntry),
    Region(RegionSearchHit),
    Content(SearchHit),
    Symbol(OutlineSearchHit),
}

#[derive(Clone, Debug)]
struct OutlineSearchHit {
    path: String,
    qualified_name: String,
    kind: CodeSymbolKind,
    line: u32,
    #[allow(dead_code)]
    language: String,
    detail: String,
}

struct SearchOutcome {
    results: Vec<SearchResult>,
    scanned: u32,
    truncated: bool,
    diagnostics: u32,
    error: Option<String>,
}

impl DocumentState {
    fn text(path: String, lines: Vec<String>, editor: &EditorDocument, line: u32) -> Self {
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

    fn pdf(path: &str, pending_pdf_page: Option<usize>) -> Self {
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

    fn error(path: &str, message: String) -> Self {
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

struct CodeExcerpt {
    checked_link: Option<String>,
    path: String,
    start: u32,
    end: u32,
    lines: Vec<(usize, String)>,
    error: Option<String>,
}

struct InspectorLinkCache {
    generation: u64,
    revision: u64,
    paper_path: Option<String>,
    paper_link: Option<String>,
    paper_source: Option<String>,
    region_count: usize,
    link_count: usize,
    selected_region: Option<String>,
    links: Vec<Link>,
    total: usize,
}

struct FileReload {
    generation: u64,
    path: PathBuf,
    revision: u64,
}

pub struct HeronApp {
    data_dir: PathBuf,
    session: Option<ProjectSession>,
    project_prompt_open: bool,
    initial_document: Option<String>,
    open_error: Option<String>,
    tree: explorer::FileTree,
    sidebar: sidebar::Sidebar,
    document: Option<DocumentState>,
    reading_pair: Option<reading_pair::ReadingPair>,
    source_drafts: reading_pair::Drafts,
    pending_draft_pdf: Option<gpui::Task<()>>,
    source_recovery: reading_pair::SourceRecovery,
    desk: reading_pair::Desk,
    numerals: design::tokens::Numerals,
    selected_region: Option<String>,
    selected_link: Option<String>,
    selected_frame_link: Option<String>,
    highlight: Option<(usize, usize)>,
    excerpt: Option<CodeExcerpt>,
    status: Status,
    warnings: Vec<String>,
    skipped_records: u32,
    pdf_generation: u64,
    pending_pdf_choice: Option<u64>,
    pdf_render_busy: bool,
    pdf_zoom: pdf::zoom::Zoom,
    pdf_text: pdf::selection::Reader,
    pdf_highlight_request: u64,
    root_focus: FocusHandle,
    boot_focus: bool,
    actions_focus: FocusHandle,
    search_focus: FocusHandle,
    editor_focus: FocusHandle,
    editing: bool,
    editor: Option<EditorDocument>,
    editor_error: Option<String>,
    editor_reload: Option<Arc<FileReload>>,
    editor_crlf: bool,
    editor_anchor: Option<Position>,
    /// 行号栏拖选（S1 的代码侧框选唯一入口）：按下时记起始行，松手画行框。
    editor_gutter_anchor: Option<usize>,
    editor_marked_range: Option<Range<usize>>,
    editor_last_bounds: Option<Bounds<Pixels>>,
    editor_scroll: ScrollHandle,
    editor_scroll_offset: Pixels,
    editor_selecting: bool,
    editor_typing_group: bool,
    editor_focus_was_active: bool,
    editor_visible_layouts: Vec<(usize, ShapedLine)>,
    editor_wrap: editor::WrapMap,
    editor_syntax: editor::Syntax,
    component: Option<editor::Component>,
    search_open: bool,
    search_mode: SearchMode,
    search_query: String,
    search_cursor: usize,
    search_marked_range: Option<Range<usize>>,
    search_last_layout: Option<ShapedLine>,
    search_last_bounds: Option<Bounds<Pixels>>,
    search_results: Vec<SearchResult>,
    search_selected: usize,
    search_loading: bool,
    search_error: Option<String>,
    search_scanned: u32,
    search_truncated: bool,
    search_diagnostics: u32,
    search_generation: u64,
    center_view: CenterView,
    algorithm_generation: u64,
    algorithm_focus: FocusHandle,
    algorithm_ui: AlgorithmUiState,
    outline_focus: FocusHandle,
    code_outline: OutlineUiState,
    snapshot_generation: u64,
    snapshot_focus: FocusHandle,
    snapshot_ui: SnapshotUiState,
    experiment_generation: u64,
    experiment_focus: FocusHandle,
    experiment_ui: ExperimentUiState,
    mcp_generation: u64,
    mcp_focus: FocusHandle,
    mcp_ui: McpUiState,
    /// 应用级界面设置（data_dir/config.json 里的三个键），设置页读写的就是它。
    ui_settings: heron_app::settings::UiSettings,
    settings_damaged: bool,
    settings_error: Option<String>,
    settings_data_dir_error: Option<String>,
    /// 当前窗口实际使用的标题栏样式（main.rs 建窗时告诉 app），用来判断「重启后生效」。
    window_title_bar_style: heron_app::settings::TitleBarStyle,
    code_memory: Arc<CodeMemory>,
    window_close_confirming: bool,
    window_close_waiting: bool,
    window_close_error: Option<String>,
    window_close_attempt: u64,
    window_close_dialog_focus: FocusHandle,
    window_close_confirm_focus: FocusHandle,
    window_close_cancel_focus: FocusHandle,
    window_close_retry_focus: FocusHandle,
    window_close_dismiss_focus: FocusHandle,
    window_close_previous_focus: Option<FocusHandle>,
    writing_generation: u64,
    writing_focus: FocusHandle,
    writing_ui: WritingUiState,
    writing_preview_list: ListState,
    saved_document_editor: Option<SavedDocumentEditor>,
    reload_document_on_return: bool,
    inspector_focus: FocusHandle,
    inspector_edit: Option<InspectorEdit>,
    inspector_cursor: usize,
    inspector_anchor: Option<usize>,
    inspector_marked_range: Option<Range<usize>>,
    inspector_last_layout: Option<ShapedLine>,
    inspector_last_bounds: Option<Bounds<Pixels>>,
    inspector_links: RefCell<InspectorLinkCache>,
    canvas: CanvasState,
    stickies: reading_pair::StickyState,
    pdf_annotations: reading_pair::annotate::State,
    canvas_focus: FocusHandle,
    canvas_positions: Vec<CanvasSavedPosition>,
    document_scroll: UniformListScrollHandle,
    markdown_list: ListState,
    last_markdown_save: Option<Instant>,
    reading_positions: Vec<ReadingPosition>,
    reading_writes: reading_progress::Writes,
    pending_reading_selection: Option<ReadingSelection>,
    restoring_reading: bool,
    reading_generation: u64,
}

pub fn initial_project(data_dir: &Path) -> Option<PathBuf> {
    if let Some(argument) = std::env::args().skip(1).find(|arg| !arg.starts_with('-')) {
        return Some(PathBuf::from(argument));
    }
    if let Some(path) = std::env::var_os("HERON_PROJECT") {
        return Some(PathBuf::from(path));
    }
    let database = Database::open(data_dir.join("heron.db")).ok()?;
    database
        .recent_projects(10)
        .ok()?
        .into_iter()
        .find_map(|(_, root)| {
            let path = PathBuf::from(root);
            path.is_dir().then_some(path)
        })
}

impl HeronApp {
    pub fn root_focus(&self) -> &FocusHandle {
        &self.root_focus
    }

    pub fn new(project: Option<PathBuf>, data_dir: PathBuf, cx: &mut Context<Self>) -> Self {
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

    fn new_with_code_memory(
        project: Option<PathBuf>,
        data_dir: PathBuf,
        code_memory: Arc<CodeMemory>,
        cx: &mut Context<Self>,
    ) -> Self {
        editor::Component::initialize(cx);
        let markdown_list = ListState::new(0, ListAlignment::Top, px(720.));
        let scroll_weak = cx.weak_entity();
        markdown_list.set_scroll_handler(move |event, _window, cx| {
            let index = event.visible_range.start;
            let _ = scroll_weak.update(cx, |app, cx| app.on_markdown_scroll(index, cx));
        });
        let (ui_settings, settings_damaged, settings_error) =
            match heron_app::settings::load_ui_settings(&data_dir) {
                Ok(loaded) => (loaded.settings, loaded.damaged, None),
                Err(error) => (
                    heron_app::settings::UiSettings::default(),
                    false,
                    Some(format!("无法读取设置：{error}")),
                ),
            };
        if let Some(reduce_motion) = ui_settings.reduce_motion {
            // 显式偏好（含 false）优先于系统设置，保证「开关显示 = 实际行为 = 重启后行为」。
            cx.set_reduce_motion(reduce_motion);
        }
        let mut app = Self {
            data_dir,
            session: None,
            project_prompt_open: false,
            initial_document: std::env::var("HERON_DOCUMENT")
                .ok()
                .filter(|path| !path.trim().is_empty()),
            open_error: None,
            tree: explorer::FileTree::new(cx),
            sidebar: sidebar::Sidebar::new(cx),
            document: None,
            reading_pair: None,
            source_drafts: reading_pair::Drafts::default(),
            pending_draft_pdf: None,
            source_recovery: reading_pair::SourceRecovery::default(),
            desk: reading_pair::Desk::default(),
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
            algorithm_focus: cx.focus_handle(),
            algorithm_ui: AlgorithmUiState::default(),
            outline_focus: cx.focus_handle(),
            code_outline: OutlineUiState::default(),
            snapshot_generation: 0,
            snapshot_focus: cx.focus_handle(),
            snapshot_ui: SnapshotUiState::default(),
            experiment_generation: 0,
            experiment_focus: cx.focus_handle(),
            experiment_ui: ExperimentUiState::default(),
            mcp_generation: 0,
            mcp_focus: cx.focus_handle(),
            mcp_ui: McpUiState::default(),
            ui_settings,
            settings_damaged,
            settings_error,
            settings_data_dir_error: None,
            window_title_bar_style: heron_app::settings::TitleBarStyle::System,
            code_memory,
            window_close_confirming: false,
            window_close_waiting: false,
            window_close_error: None,
            window_close_attempt: 0,
            window_close_dialog_focus: cx.focus_handle(),
            window_close_confirm_focus: cx.focus_handle(),
            window_close_cancel_focus: cx.focus_handle(),
            window_close_retry_focus: cx.focus_handle(),
            window_close_dismiss_focus: cx.focus_handle(),
            window_close_previous_focus: None,
            writing_generation: 0,
            writing_focus: cx.focus_handle(),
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
            app.status = Status {
                tone: Tone::Info,
                message: "启动时传入项目路径，或设置 HERON_PROJECT".to_string(),
            };
        }
        app
    }

    fn on_markdown_scroll(&mut self, index: usize, cx: &mut Context<Self>) {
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

    fn refresh_markdown_model(&mut self) {
        let built = self.document.as_ref().and_then(|document| {
            if document.is_pdf || document.error.is_some() || !is_markdown_path(&document.path) {
                return None;
            }
            let source = document.lines.join("\n");
            MarkdownModel::parse_for_path(source, &document.path).ok()
        });
        self.install_markdown_model(built);
    }

    fn install_markdown_model(&mut self, model: Option<MarkdownModel>) {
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

    fn scroll_markdown_to_line(&self, line: u32) {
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

    fn load_project(&mut self, root: PathBuf, cx: &mut Context<Self>) {
        if self.research_copy_open()
            || self.guard_project_buffers(cx)
            || self.guard_preference_write(cx)
        {
            return;
        }
        if self.guard_active_experiment("切换项目") {
            cx.notify();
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
                self.open_error = Some(error.to_string());
                self.status = Status {
                    tone: Tone::Error,
                    message: error.to_string(),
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
        self.experiment_generation = self.experiment_generation.wrapping_add(1);
        self.experiment_ui = ExperimentUiState::default();
        self.reset_mcp_for_project();
        self.window_close_confirming = false;
        self.window_close_waiting = false;
        self.window_close_error = None;
        self.window_close_attempt = self.window_close_attempt.wrapping_add(1);
        self.window_close_previous_focus = None;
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
        self.session = None;
        self.open_error = None;
        self.document = None;
        self.reading_pair = None;
        self.desk = reading_pair::Desk::default();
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
        self.on_project_loaded_experiments(cx);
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

    fn open_project_action(&mut self, cx: &mut Context<Self>) {
        if self.project_prompt_open {
            return;
        }
        if self.guard_project_buffers(cx)
            || self.guard_active_experiment("切换项目")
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

    fn auto_open_document(&mut self, cx: &mut Context<Self>) {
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

    fn restore_reading_selection(&mut self, cx: &mut Context<Self>) {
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

    fn select_first_region(&mut self, cx: &mut Context<Self>) {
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

    fn open_document(&mut self, path: &str, cx: &mut Context<Self>) {
        if self.route_draft_paper(path, cx).is_some() {
            return;
        }
        self.open_document_without_draft_switch(path, cx);
    }

    fn open_document_without_draft_switch(&mut self, path: &str, cx: &mut Context<Self>) {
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
            self.writing_ui.clear_input_focus();
            self.saved_document_editor = None;
            self.reload_document_on_return = false;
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
                self.experiment_ui.clear_input_focus();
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
        self.reset_document_view(path);
        self.load_document_content(path, None, cx);
    }

    fn reset_document_view(&mut self, path: &str) {
        self.cancel_association_pdf();
        self.pending_draft_pdf = None;
        self.clear_code_outline_for_document();
        self.pending_pdf_choice = None;
        self.prepare_desk_for_file(path);
        self.reading_pair = None;
        self.center_view = CenterView::Document;
        self.experiment_ui.clear_input_focus();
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

    fn load_document_content(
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
                    ((saved_line.saturating_sub(1) as f32) * tokens::CODE_LINE - 40.).max(0.);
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

    fn begin_pdf_view(&mut self, path: &str, cx: &mut Context<Self>) {
        let reading = self.saved_reading_position(path);
        let pending_page = reading
            .and_then(|position| position.pdf_page)
            .and_then(|page| page.checked_sub(1))
            .and_then(|index| usize::try_from(index).ok());
        self.document = Some(DocumentState::pdf(path, pending_page));
        self.reveal_current_file(cx);
        self.refresh_markdown_model();
        self.refresh_highlight();
        self.save_current_reading_selection();
    }

    fn install_pdf(
        &mut self,
        path: &str,
        document: PdfDocument,
        pdf_digest: String,
        chapters: sidebar::paper::Chapters,
        cx: &mut Context<Self>,
    ) -> bool {
        let pending_page = self
            .document
            .as_ref()
            .and_then(|current| current.pending_pdf_page);
        let page_count = document.page_count();
        let paired_scroll = self.paired_pdf_scroll().cloned();
        if let Some(current) = &mut self.document {
            current.bytes = document.source_bytes().len() as u64;
            self.sidebar.paper = sidebar::paper::Index::from(chapters);
            current.pdf_digest = Some(pdf_digest);
            let mut pdf = PdfViewerState::new(document);
            if let Some(scroll) = paired_scroll {
                pdf.scroll = scroll;
            }
            pdf.current_page = pending_page.unwrap_or(0).min(page_count.saturating_sub(1));
            pdf.first_page = pdf.current_page;
            current.pdf = Some(pdf);
            current.error = None;
        }
        self.status = Status {
            tone: Tone::Success,
            message: format!("已打开 PDF · {page_count} 页 · {path}"),
        };
        let visible_page = self
            .document
            .as_ref()
            .and_then(|current| current.pdf.as_ref())
            .map(|pdf| pdf.current_page)
            .unwrap_or(0);
        self.ensure_pdf_page(visible_page, cx);
        pending_page.is_none()
    }

    fn open_pdf(&mut self, path: String, cx: &mut Context<Self>) {
        let generation = self.pdf_generation;
        let restoring = self.restoring_reading;
        let full_path = match resolve_pdf_path(self.session.as_ref(), &path) {
            Ok(resolved) => resolved,
            Err(error) => {
                if let Some(document) = &mut self.document {
                    document.error = Some(error.clone());
                }
                self.status = Status {
                    tone: Tone::Error,
                    message: error,
                };
                cx.notify();
                return;
            }
        };
        let checkpoint = self.checkpoint_for_reopen();
        let task = cx.background_executor().spawn(async move {
            let document = PdfDocument::open(full_path).map_err(|error| error.to_string())?;
            let digest = heron_store::sha256_hex(document.source_bytes());
            let chapters = sidebar::paper::Chapters::pdf(&document);
            let checkpoint =
                checkpoint.map(|context| context.and_then(|context| context.resume_checkpoint()));
            Ok::<_, String>((document, digest, chapters, checkpoint))
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if generation != this.pdf_generation
                    || this
                        .document
                        .as_ref()
                        .map(|document| document.path.as_str())
                        != Some(path.as_str())
                {
                    return;
                }
                match result {
                    Ok((document, pdf_digest, chapters, checkpoint)) => {
                        let no_saved_page =
                            this.install_pdf(&path, document, pdf_digest, chapters, cx);
                        if let Some(result) = checkpoint {
                            this.prepare_reopened_checkpoint(result);
                        }
                        let picked = this.pending_pdf_choice.take() == Some(generation);
                        if picked {
                            this.remember_pdf_choice(cx);
                        }
                        if !this.finish_association_pdf(cx) {
                            let remembered = this
                                .session
                                .as_ref()
                                .is_some_and(|session| session.has_reading_choice(&path));
                            if !picked && (restoring || remembered) {
                                this.restore_pdf_choice(cx);
                            }
                            let navigate = no_saved_page && this.reading_pair.is_none();
                            this.sync_pdf_selection_inner(cx, navigate);
                        }
                        this.save_current_reading_position(true, cx);
                    }
                    Err(error) => {
                        this.cancel_association_pdf();
                        if let Some(document) = &mut this.document {
                            document.error = Some(error.clone());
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
    }

    fn previous_pdf_page(&mut self, cx: &mut Context<Self>) {
        let page = self.document.as_ref().and_then(|document| {
            document
                .pdf
                .as_ref()
                .and_then(|pdf| pdf.current_page.checked_sub(1))
        });
        if let Some(page) = page {
            self.go_to_pdf_page(page, cx);
        }
    }

    fn next_pdf_page(&mut self, cx: &mut Context<Self>) {
        let page = self.document.as_ref().and_then(|document| {
            document.pdf.as_ref().and_then(|pdf| {
                (pdf.current_page + 1 < pdf.document.page_count()).then_some(pdf.current_page + 1)
            })
        });
        if let Some(page) = page {
            self.go_to_pdf_page(page, cx);
        }
    }

    fn guard_paper_navigation(&mut self, cx: &mut Context<Self>) -> bool {
        if self.guard_component_composition(cx) {
            return true;
        }
        let message = if self.editor_marked_range.is_some() {
            "请先完成输入法选字，再跳转"
        } else if self.guard_paper_box(cx) {
            return true;
        } else if self.editing_paper_note() {
            "请先保存批注，或点取消后再跳转"
        } else {
            return false;
        };
        self.status = Status {
            tone: Tone::Warn,
            message: message.into(),
        };
        cx.notify();
        true
    }

    fn go_to_pdf_page(&mut self, page: usize, cx: &mut Context<Self>) -> bool {
        if self.guard_paper_navigation(cx) {
            return false;
        }
        let paired_scroll = self.paired_pdf_scroll().cloned();
        let Some(document) = &mut self.document else {
            return false;
        };
        let Some(pdf) = &mut document.pdf else {
            return false;
        };
        if page >= pdf.document.page_count() {
            return false;
        }
        let scroll = paired_scroll.as_ref().unwrap_or(&pdf.scroll);
        scroll.set_offset(point(px(0.), px(0.)));
        pdf.first_page = page;
        pdf.scroll_direction = 0;
        pdf.set_pdf_neighbors(&[]);
        if pdf.current_page == page {
            self.save_scroll_position(cx);
            cx.notify();
            return true;
        }
        pdf.current_page = page;
        pdf.error = None;
        self.clear_paper_box();
        self.ensure_pdf_page(page, cx);
        self.sync_pdf_selection_inner(cx, false);
        self.track_source_on_page_jump(page);
        self.save_current_reading_position(false, cx);
        cx.notify();
        true
    }

    fn sync_pdf_selection(&mut self, cx: &mut Context<Self>) {
        if self.restoring_reading {
            self.sync_pdf_selection_inner(cx, false);
            return;
        }
        let Some(doc) = &mut self.document else {
            return;
        };
        let Some(pdf) = &doc.pdf else {
            if doc.pending_pdf_page.is_some()
                && self.session.as_ref().is_some_and(|session| {
                    session.registry().file.regions.iter().any(|region| {
                        Some(&region.id) == self.selected_region.as_ref()
                            && region.theory.area.is_some()
                            && normalize_path(&region.theory.path) == normalize_path(&doc.path)
                    })
                })
            {
                doc.pending_pdf_page = None;
            }
            return;
        };
        let previous = pdf.current_page;
        self.sync_pdf_selection_inner(cx, true);
        if self
            .document
            .as_ref()
            .and_then(|doc| doc.pdf.as_ref())
            .is_some_and(|pdf| pdf.current_page != previous)
        {
            self.save_scroll_position(cx);
        }
    }

    fn sync_pdf_selection_inner(&mut self, cx: &mut Context<Self>, navigate_to_area: bool) {
        if self
            .document
            .as_ref()
            .and_then(|document| document.pdf.as_ref())
            .is_none()
        {
            return;
        }
        self.pdf_highlight_request = self.pdf_highlight_request.wrapping_add(1);
        let request = self.pdf_highlight_request;
        let generation = self.pdf_generation;
        let path = self.document.as_ref().unwrap().path.clone();
        let selection = (|| {
            if self
                .selected_link
                .as_deref()
                .is_some_and(|id| self.snapshot_ui.checkpoint_paper_stale(id))
            {
                return None;
            }
            let session = self.session.as_ref()?;
            let document = self.document.as_ref()?;
            let pdf = document.pdf.as_ref()?;
            let region_id = self.selected_region.as_deref()?;
            let region = session
                .registry()
                .file
                .regions
                .iter()
                .find(|region| region.id == region_id)?;
            if normalize_path(&region.theory.path) != normalize_path(&document.path) {
                return None;
            }
            if let Some(area) = &region.theory.area {
                if area.page == 0
                    || (self.reading_pair.is_some()
                        && document
                            .pdf_digest
                            .as_ref()
                            .is_none_or(|digest| !area.digest.eq_ignore_ascii_case(digest)))
                {
                    return None;
                }
                return Some(PdfSelection::Area {
                    page: area.page as usize - 1,
                    rect: NormalizedRect {
                        x: area.left as f32 / 1_000_000.,
                        y: area.top as f32 / 1_000_000.,
                        width: area.right.saturating_sub(area.left) as f32 / 1_000_000.,
                        height: area.bottom.saturating_sub(area.top) as f32 / 1_000_000.,
                    },
                });
            }
            let quote = region.theory.start.text.trim();
            (!quote.is_empty()).then(|| PdfSelection::Quote {
                page: pdf.current_page,
                region_id: region.id.clone(),
                quote: quote.to_string(),
                occurrence: region.theory.start.ordinal.saturating_sub(1) as usize,
            })
        })();

        if let Some(pdf) = self
            .document
            .as_mut()
            .and_then(|document| document.pdf.as_mut())
        {
            pdf.linked_page = match &selection {
                Some(PdfSelection::Area { page, .. }) if *page < pdf.document.page_count() => {
                    Some(*page)
                }
                _ => None,
            };
        }
        match selection {
            Some(PdfSelection::Area { page, rect }) => {
                let paired_scroll = self.paired_pdf_scroll().cloned();
                let Some(pdf) = self
                    .document
                    .as_mut()
                    .and_then(|document| document.pdf.as_mut())
                else {
                    return;
                };
                if page >= pdf.document.page_count() {
                    pdf.highlights.clear();
                    pdf.highlight_loading = false;
                    pdf.highlight_error = Some(format!("选区页码 {} 超出 PDF 页数", page + 1));
                    return;
                }
                let visible_page = if navigate_to_area {
                    if page != pdf.current_page {
                        pdf.first_page = page;
                        pdf.scroll_direction = 0;
                        paired_scroll
                            .as_ref()
                            .unwrap_or(&pdf.scroll)
                            .set_offset(point(px(0.), px(0.)));
                        pdf.set_pdf_neighbors(&[]);
                        pdf.error = None;
                    }
                    pdf.current_page = page;
                    page
                } else {
                    pdf.current_page
                };
                pdf.highlight_loading = false;
                pdf.highlight_error = None;
                pdf.highlights = if visible_page == page {
                    vec![rect]
                } else {
                    Vec::new()
                };
                self.ensure_pdf_page(visible_page, cx);
            }
            Some(PdfSelection::Quote {
                page,
                region_id,
                quote,
                occurrence,
            }) => {
                let Some(pdf) = self
                    .document
                    .as_mut()
                    .and_then(|document| document.pdf.as_mut())
                else {
                    return;
                };
                pdf.highlights.clear();
                pdf.highlight_loading = true;
                pdf.highlight_error = None;
                let read_text = pdf.request_page_text(page);
                let task = cx.background_executor().spawn(async move {
                    let text = read_text()?;
                    let located = text.locate_occurrence(&quote, occurrence);
                    Ok::<_, String>((text, located))
                });
                cx.spawn(async move |this, cx| {
                    let result = task.await;
                    let _ = this.update(cx, |this, cx| {
                        let current = generation == this.pdf_generation
                            && request == this.pdf_highlight_request
                            && this.selected_region.as_deref() == Some(region_id.as_str())
                            && this.document.as_ref().is_some_and(|document| {
                                document.path == path
                                    && document
                                        .pdf
                                        .as_ref()
                                        .is_some_and(|pdf| pdf.current_page == page)
                            });
                        if !current {
                            return;
                        }
                        let Some(pdf) = this
                            .document
                            .as_mut()
                            .and_then(|document| document.pdf.as_mut())
                        else {
                            return;
                        };
                        pdf.highlight_loading = false;
                        match result {
                            Ok((text, located)) => {
                                pdf.insert_text(page, text);
                                if let Some(located) = located {
                                    pdf.highlights = located.rects;
                                    pdf.highlight_error = None;
                                } else {
                                    pdf.highlights.clear();
                                    pdf.highlight_error =
                                        Some("未在当前页定位到选区原文".to_string());
                                }
                            }
                            Err(error) => {
                                pdf.highlights.clear();
                                pdf.highlight_error = Some(format!("PDF 文本解析失败：{error}"));
                            }
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            None => {
                if let Some(pdf) = self
                    .document
                    .as_mut()
                    .and_then(|document| document.pdf.as_mut())
                {
                    pdf.highlights.clear();
                    pdf.highlight_loading = false;
                    pdf.highlight_error = None;
                }
            }
        }
    }

    fn select_region(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.select_region_in_memory(id, cx) {
            self.save_current_reading_selection();
        }
    }

    fn select_region_in_memory(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        if self.guard_paper_box(cx) {
            return false;
        }
        if self.guard_dirty_canvas_note("切换区域") {
            cx.notify();
            return false;
        }
        if self.inspector_has_unsaved_changes() {
            if self.selected_region.as_deref() == Some(id) && self.selected_link.is_none() {
                return false;
            }
            self.guard_dirty_inspector("切换区域");
            cx.notify();
            return false;
        }
        self.discard_inspector_edit();
        self.cancel_association_pdf();
        self.select_code_block(None);
        self.selected_region = Some(id.to_string());
        self.selected_link = None;
        self.selected_frame_link = None;
        self.refresh_highlight();
        self.refresh_excerpt();
        self.sync_pdf_selection(cx);
        true
    }

    fn select_frame_link_in_memory(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        if self.guard_paper_box(cx) {
            return false;
        }
        if self.guard_dirty_canvas_note("切换关联") {
            cx.notify();
            return false;
        }
        if self.inspector_has_unsaved_changes() {
            if self.selected_frame_link.as_deref() == Some(id) {
                return false;
            }
            self.guard_dirty_inspector("切换关联");
            cx.notify();
            return false;
        }
        let exists = self.session.as_ref().is_some_and(|session| {
            session
                .registry()
                .file
                .frame_links
                .iter()
                .any(|link| link.id == id)
        });
        if !exists {
            return false;
        }
        self.discard_inspector_edit();
        self.cancel_association_pdf();
        self.select_code_block(None);
        self.selected_region = None;
        self.selected_link = None;
        self.selected_frame_link = Some(id.to_string());
        self.refresh_highlight();
        self.refresh_excerpt();
        self.sync_pdf_selection(cx);
        true
    }

    fn select_link(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.select_link_in_memory(id, cx) {
            self.save_current_reading_selection();
        }
    }

    fn select_link_in_memory(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        if self.guard_paper_box(cx) {
            return false;
        }
        if self.guard_dirty_canvas_note("切换关联") {
            cx.notify();
            return false;
        }
        if self.inspector_has_unsaved_changes() {
            if self.selected_link.as_deref() == Some(id) {
                return false;
            }
            self.guard_dirty_inspector("切换关联");
            cx.notify();
            return false;
        }
        self.discard_inspector_edit();
        self.cancel_association_pdf();
        self.select_code_block(None);
        self.selected_frame_link = None;
        self.selected_link = Some(id.to_string());
        if let Some(session) = &self.session {
            if let Some(link) = session
                .registry()
                .file
                .links
                .iter()
                .find(|link| link.id == id)
            {
                if let Some(region_id) = &link.region_id {
                    self.selected_region = Some(region_id.clone());
                }
            }
        }
        self.refresh_highlight();
        self.refresh_excerpt();
        self.sync_pdf_selection(cx);
        true
    }

    fn go_to_document_line(&mut self, line: u32, cx: &mut Context<Self>) {
        if self.guard_component_composition(cx) {
            return;
        }
        if self.reading_pair.is_some() && self.center_view == CenterView::Document {
            self.jump_to_source_line(line, cx);
            return;
        }
        let editing_source = self.editing && self.standalone_source();
        let Some(document) = &mut self.document else {
            return;
        };
        if document.is_pdf {
            return;
        }
        let line_count = self
            .editor
            .as_ref()
            .filter(|_| editing_source)
            .map_or(document.lines.len(), EditorDocument::len_lines);
        let line = line.max(1).min(line_count.max(1) as u32);
        document.line = line;
        let uses_markdown = document.markdown.is_some();
        if uses_markdown {
            self.last_markdown_save = None;
            self.scroll_markdown_to_line(line);
        } else if !editing_source {
            self.document_scroll
                .scroll_to_item(line.saturating_sub(1) as usize, gpui::ScrollStrategy::Top);
        }
        self.save_current_reading_position(false, cx);
        if let Some(editor) = self.editor.as_mut() {
            let target_line =
                (line.saturating_sub(1) as usize).min(editor.len_lines().saturating_sub(1));
            if let Some(component) = &self.component {
                component.jump(target_line, cx);
            }
            let _ = editor.set_selection(TextRange::cursor(Position {
                line: target_line,
                column: 0,
            }));
            self.editor_anchor = None;
            self.editor_marked_range = None;
            if editing_source && self.component.is_none() {
                self.ensure_editor_line_visible(target_line);
            }
        }
        cx.notify();
    }

    fn editor_cursor_position(&self) -> Option<Position> {
        let editor = self.editor.as_ref()?;
        Some(cursor_position_for(editor, self.editor_anchor))
    }

    fn end_editor_typing_group(&mut self) {
        if self.editor_typing_group {
            if let Some(editor) = self.editor.as_mut() {
                if editor.is_group_active() {
                    let _ = editor.end_group();
                }
            }
            self.editor_typing_group = false;
        }
    }

    fn ensure_editor_line_visible(&self, line: usize) {
        let viewport = self.editor_scroll.bounds();
        let viewport_height = if viewport.size.height > px(0.) {
            viewport.size.height
        } else {
            px(520.)
        };
        let scroll_top = -self.editor_scroll.offset().y;
        let position = self
            .editor_cursor_position()
            .filter(|cursor| cursor.line == line)
            .unwrap_or(Position { line, column: 0 });
        let first = self.editor_wrap.row_for(Position { line, column: 0 });
        let after = self.editor_wrap.row_for(Position {
            line: line + 1,
            column: 0,
        });
        let (first, after) =
            if px((after - first) as f32 * tokens::CODE_LINE + 20.) <= viewport_height {
                (first, after)
            } else {
                let cursor = self.editor_wrap.row_for(position);
                (cursor, cursor + 1)
            };
        let target_top = px(tokens::CODE_TOP_PAD + first as f32 * tokens::CODE_LINE);
        let target_bottom = px(tokens::CODE_TOP_PAD + after as f32 * tokens::CODE_LINE);
        let mut next_top = scroll_top;
        if target_top < scroll_top + px(10.) {
            next_top = (target_top - px(10.)).max(px(0.));
        } else if target_bottom > scroll_top + viewport_height - px(10.) {
            next_top = target_bottom - viewport_height + px(10.);
        }
        if next_top != scroll_top {
            self.editor_scroll.set_offset(point(px(0.), -next_top));
        }
    }

    fn start_editing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.guard_dirty_canvas_note("进入文件编辑") {
            cx.notify();
            return;
        }
        if self.guard_dirty_inspector("进入文件编辑") {
            cx.notify();
            return;
        }
        let target_line = match self.document.as_ref() {
            Some(document) if !document.is_pdf && document.error.is_none() => {
                document.line.max(1).saturating_sub(1) as usize
            }
            _ => return,
        };
        if self.editor.is_none() {
            self.status = Status {
                tone: Tone::Error,
                message: "编辑器尚未准备好，请重新打开文件".to_string(),
            };
            cx.notify();
            return;
        }
        self.end_editor_typing_group();
        self.discard_inspector_edit();
        self.canvas.active = false;
        self.canvas.drag = None;
        let target_line = {
            let Some(editor) = self.editor.as_mut() else {
                return;
            };
            let target_line = target_line.min(editor.len_lines().saturating_sub(1));
            if self.component.is_none() {
                let _ = editor.set_selection(TextRange::cursor(Position {
                    line: target_line,
                    column: 0,
                }));
                self.editor_anchor = None;
            }
            target_line
        };
        self.editing = true;
        self.editor_typing_group = false;
        self.editor_focus_was_active = true;
        self.editor_marked_range = None;
        self.editor_selecting = false;
        if self.enter_source_editor(target_line, window, cx) {
            return;
        }
        self.ensure_editor_line_visible(target_line);
        window.focus(&self.editor_focus, cx);
        window.request_virtual_keyboard();
        window.notify_text_input_changed(&self.editor_focus);
        window.notify_text_selection_changed(&self.editor_focus);
        cx.notify();
    }

    fn stop_editing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.guard_file_composition(cx) {
            self.focus_source(window, cx);
            return;
        }
        if !self.standalone_source() && self.guard_source_draft(cx) {
            return;
        }
        if self.standalone_conflict() && !self.editor.as_ref().is_some_and(EditorDocument::dirty) {
            self.status = Status {
                tone: Tone::Warn,
                message: "文件状态待确认，请重新载入后再完成编辑".into(),
            };
            self.focus_source(window, cx);
            cx.notify();
            return;
        }
        if self.editor.as_ref().is_some_and(|editor| editor.dirty()) {
            if let Some(component) = &self.component {
                component.focus(window, cx);
            }
            self.status = Status {
                tone: Tone::Warn,
                message: "当前文件有未保存修改，请先保存（Ctrl+S）".to_string(),
            };
            cx.notify();
            return;
        }
        self.end_editor_typing_group();
        if self.reading_pair.is_some() {
            self.restore_paper_editor(cx);
            self.remember_pdf_choice(cx);
        }
        self.editing = false;
        self.editor_focus_was_active = false;
        self.editor_selecting = false;
        if self.component.is_none() {
            self.editor_anchor = None;
        }
        self.editor_marked_range = None;
        self.editor_reload = None;
        window.focus(&self.root_focus, cx);
        if matches!(
            self.status.tone,
            Tone::Info | Tone::PaperCancelled | Tone::Success | Tone::EditorSaved
        ) {
            self.status = Status::ready();
        }
        cx.notify();
    }

    fn sync_document_from_editor(&mut self, cx: &mut Context<Self>) {
        if self.reading_pair.is_some() {
            self.refresh_excerpt();
            return;
        }
        let Some(editor) = self.editor.as_ref() else {
            return;
        };
        let cursor_line = cursor_position_for(editor, self.editor_anchor).line + 1;
        if let Some(document) = &mut self.document {
            document.lines = editor::document_lines(editor);
            document.encoding = editor.encoding().name().to_owned();
            document.bytes = editor.byte_len();
            document.line = cursor_line as u32;
        }
        self.refresh_markdown_model();
        self.refresh_highlight();
        self.save_current_reading_position(false, cx);
    }

    fn save_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.guard_anchor_write(cx) {
            return;
        }
        self.editor_reload = None;
        if self.guard_file_composition(cx) {
            self.focus_source(window, cx);
            return;
        }
        if self.editor_error.is_some() && self.editor.as_ref().is_some_and(|editor| !editor.dirty())
        {
            self.status = Status {
                tone: Tone::Warn,
                message: "文件状态待确认，请重新载入后再保存".into(),
            };
            cx.notify();
            return;
        }
        let result = match self.editor.as_mut() {
            Some(editor) => editor.save(),
            None => return,
        };
        self.editor_typing_group = false;
        match result {
            Ok(_) => {
                if let Some(component) = &self.component {
                    component.checkpoint(cx);
                } else {
                    self.editor_anchor = None;
                }
                self.editor_error = None;
                self.editor_marked_range = None;
                self.remember_pdf_choice(cx);
                self.schedule_source_draft(cx);
                self.sync_document_from_editor(cx);
                self.reload_code_outline(cx);
                if self.search_open && self.search_mode == SearchMode::Symbols {
                    self.refresh_search(cx);
                }
                self.status = Status {
                    tone: Tone::EditorSaved,
                    message: match (&self.reading_pair, &self.document) {
                        (Some(pair), _) => format!("已保存 {}", pair.path),
                        (_, Some(doc)) => format!("已保存 {} · {} 字节", doc.path, doc.bytes),
                        _ => "已保存".to_string(),
                    },
                };
            }
            Err(error) => {
                let message = error.to_string();
                self.editor_error = Some(message.clone());
                self.status = Status {
                    tone: Tone::Error,
                    message,
                };
            }
        }
        cx.notify();
    }

    fn reload_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editor_reload = None;
        if self.guard_file_composition(cx) {
            self.focus_source(window, cx);
            return;
        }
        let result = match self.editor.as_mut() {
            Some(editor) => editor.reload(),
            None => return,
        };
        match result {
            Ok(()) => {
                self.editor_crlf = self
                    .editor
                    .as_ref()
                    .is_some_and(EditorDocument::contains_crlf);
                self.editor_typing_group = false;
                self.editor_error = None;
                self.editor_anchor = None;
                self.editor_marked_range = None;
                self.editor_selecting = false;
                self.editor_scroll.set_offset(point(px(0.), px(0.)));
                self.editor_syntax = editor::Syntax::default();
                if self.component.take().is_some() && !self.start_component(0, window, cx) {
                    self.focus_source(window, cx);
                }
                self.schedule_source_draft(cx);
                self.sync_document_from_editor(cx);
                self.remember_pdf_choice(cx);
                if let Some(document) = self.editable_document_mut() {
                    document.line = 1;
                }
                self.reload_code_outline(cx);
                if self.search_open && self.search_mode == SearchMode::Symbols {
                    self.refresh_search(cx);
                }
                self.status = Status {
                    tone: Tone::Info,
                    message: "已重新载入文件".to_string(),
                };
            }
            Err(error) => {
                let message = error.to_string();
                self.editor_error = Some(message.clone());
                self.status = Status {
                    tone: Tone::Error,
                    message,
                };
            }
        }
        cx.notify();
    }

    fn start_editing_action(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.standalone_source() && self.guard_source_draft(cx) {
            return;
        }
        if self.reading_pair.is_some() {
            self.restore_paper_editor(cx);
        }
        self.start_editing(window, cx);
    }

    fn stop_editing_action(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stop_editing(window, cx);
    }

    fn save_editor_action(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.save_editor(window, cx);
        if let Some(component) = &self.component {
            component.focus(window, cx);
        }
    }

    fn set_editor_cursor(
        &mut self,
        target: Position,
        extend: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.end_editor_typing_group();
        let Some(editor) = self.editor.as_ref() else {
            return;
        };
        let current = cursor_position_for(editor, self.editor_anchor);
        let anchor = if extend {
            Some(self.editor_anchor.unwrap_or(current))
        } else {
            None
        };
        let range = if let Some(anchor) = anchor {
            if anchor <= target {
                TextRange {
                    start: anchor,
                    end: target,
                }
            } else {
                TextRange {
                    start: target,
                    end: anchor,
                }
            }
        } else {
            TextRange::cursor(target)
        };
        let selected = self
            .editor
            .as_mut()
            .is_some_and(|editor| editor.set_selection(range).is_ok());
        if !selected {
            return;
        }
        self.editor_anchor = anchor;
        if let Some(document) = self.editable_document_mut() {
            document.line = target.line.saturating_add(1) as u32;
        }
        self.ensure_editor_line_visible(target.line);
        window.notify_text_selection_changed(&self.editor_focus);
        cx.notify();
    }

    fn move_editor_horizontal(
        &mut self,
        delta: isize,
        extend: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(editor) = self.editor.as_ref() else {
            return;
        };
        let selection = editor.selection();
        if !extend && selection.start != selection.end {
            let target = if delta < 0 {
                selection.start
            } else {
                selection.end
            };
            self.editor_anchor = None;
            self.set_editor_cursor(target, false, window, cx);
            return;
        }
        let cursor = cursor_position_for(editor, self.editor_anchor);
        let target = if delta < 0 {
            if cursor.column > 0 {
                Position {
                    line: cursor.line,
                    column: cursor.column - 1,
                }
            } else if cursor.line > 0 {
                Position {
                    line: cursor.line - 1,
                    column: editor_line_char_len(editor, cursor.line - 1),
                }
            } else {
                cursor
            }
        } else {
            let line_len = editor_line_char_len(editor, cursor.line);
            if cursor.column < line_len {
                Position {
                    line: cursor.line,
                    column: cursor.column + 1,
                }
            } else if cursor.line + 1 < editor.len_lines() {
                Position {
                    line: cursor.line + 1,
                    column: 0,
                }
            } else {
                cursor
            }
        };
        self.set_editor_cursor(target, extend, window, cx);
    }

    fn move_editor_word(
        &mut self,
        direction: isize,
        extend: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(editor) = self.editor.as_ref() else {
            return;
        };
        let cursor = cursor_position_for(editor, self.editor_anchor);
        let line = editor.line_text(cursor.line).unwrap_or_default();
        let chars: Vec<char> = line.chars().collect();
        let mut column = cursor.column.min(chars.len());
        let mut target = cursor;
        if direction < 0 {
            if column == 0 {
                if cursor.line > 0 {
                    target = Position {
                        line: cursor.line - 1,
                        column: editor_line_char_len(editor, cursor.line - 1),
                    };
                }
            } else {
                while column > 0 && chars[column - 1].is_whitespace() {
                    column -= 1;
                }
                while column > 0 && is_word_char(chars[column - 1]) {
                    column -= 1;
                }
                target = Position {
                    line: cursor.line,
                    column,
                };
            }
        } else if column >= chars.len() {
            if cursor.line + 1 < editor.len_lines() {
                target = Position {
                    line: cursor.line + 1,
                    column: 0,
                };
            }
        } else {
            while column < chars.len() && chars[column].is_whitespace() {
                column += 1;
            }
            while column < chars.len() && is_word_char(chars[column]) {
                column += 1;
            }
            target = Position {
                line: cursor.line,
                column,
            };
        }
        self.set_editor_cursor(target, extend, window, cx);
    }

    fn move_editor_vertical(
        &mut self,
        delta: isize,
        extend: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(editor) = self.editor.as_ref() else {
            return;
        };
        let cursor = cursor_position_for(editor, self.editor_anchor);
        let row = self.editor_wrap.row_for(cursor);
        let target = row.saturating_add_signed(delta).min(
            self.editor_wrap
                .row_count(editor.len_lines())
                .saturating_sub(1),
        );
        let start = self.editor_wrap.row(row);
        let destination = self.editor_wrap.row(target);
        let Some(text) = editor.line_text(destination.start.line) else {
            return;
        };
        let column = cursor.column.saturating_sub(start.start.column);
        let position = destination.position(column, destination.text(&text).chars().count());
        self.set_editor_cursor(position, extend, window, cx);
    }

    fn move_editor_page(
        &mut self,
        direction: isize,
        extend: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let viewport = self.editor_scroll.bounds();
        let height = if viewport.size.height > px(0.) {
            viewport.size.height
        } else {
            px(520.)
        };
        let rows = ((height / px(tokens::CODE_LINE)).floor() as isize).max(1) - 1;
        self.move_editor_vertical(rows.max(1) * direction, extend, window, cx);
    }

    fn move_editor_line_edge(
        &mut self,
        end: bool,
        document_edge: bool,
        extend: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(editor) = self.editor.as_ref() else {
            return;
        };
        let cursor = cursor_position_for(editor, self.editor_anchor);
        let target = if document_edge {
            if end {
                let line = editor.len_lines().saturating_sub(1);
                Position {
                    line,
                    column: editor_line_char_len(editor, line),
                }
            } else {
                Position::default()
            }
        } else {
            Position {
                line: cursor.line,
                column: if end {
                    editor_line_char_len(editor, cursor.line)
                } else {
                    0
                },
            }
        };
        self.set_editor_cursor(target, extend, window, cx);
    }

    fn replace_editor_utf16(
        &mut self,
        range: Range<usize>,
        replacement: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(component) = &self.component {
            let text = normalize_line_endings(replacement, false);
            component.state.update(cx, |state, cx| {
                state.replace_text_in_range(Some(range), &text, window, cx)
            });
            return;
        }
        self.end_editor_typing_group();
        let replacement = normalize_line_endings(replacement, self.editor_crlf);
        let result = match self.editor.as_mut() {
            Some(editor) => editor.replace_utf16(range, &replacement),
            None => return,
        };
        match result {
            Ok(()) => {
                let line = self
                    .editor
                    .as_ref()
                    .map(|editor| editor.selection().end.line)
                    .unwrap_or(0);
                self.editor_anchor = None;
                self.editor_marked_range = None;
                if let Some(document) = self.editable_document_mut() {
                    document.line = line.saturating_add(1) as u32;
                }
                self.source_edited(cx);
                self.ensure_editor_line_visible(line);
                window.notify_text_input_changed(&self.editor_focus);
                window.notify_text_selection_changed(&self.editor_focus);
                cx.notify();
            }
            Err(error) => {
                self.editor_error = Some(error.to_string());
                self.status = Status {
                    tone: Tone::Error,
                    message: error.to_string(),
                };
                cx.notify();
            }
        }
    }

    fn insert_editor_text(
        &mut self,
        replacement: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(range) = self
            .editor
            .as_ref()
            .and_then(|editor| editor.selection_utf16().ok())
        else {
            return;
        };
        self.replace_editor_utf16(range, replacement, window, cx);
    }

    fn insert_editor_newline(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let replacement = if self.editor_crlf { "\r\n" } else { "\n" };
        self.insert_editor_text(replacement, window, cx);
    }

    fn delete_editor_backward(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.editor.as_ref() else {
            return;
        };
        let selection = editor.selection();
        let range = if selection.start != selection.end {
            editor.selection_utf16().ok()
        } else {
            let cursor = cursor_position_for(editor, self.editor_anchor);
            let previous = if cursor.column > 0 {
                Position {
                    line: cursor.line,
                    column: cursor.column - 1,
                }
            } else if cursor.line > 0 {
                Position {
                    line: cursor.line - 1,
                    column: editor_line_char_len(editor, cursor.line - 1),
                }
            } else {
                return;
            };
            match (
                editor.utf16_offset_at(previous),
                editor.utf16_offset_at(cursor),
            ) {
                (Ok(start), Ok(end)) => Some(start..end),
                _ => None,
            }
        };
        if let Some(range) = range {
            if range.start < range.end {
                self.replace_editor_utf16(range, "", window, cx);
            }
        }
    }

    fn delete_editor_forward(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.editor.as_ref() else {
            return;
        };
        let selection = editor.selection();
        let range = if selection.start != selection.end {
            editor.selection_utf16().ok()
        } else {
            let cursor = cursor_position_for(editor, self.editor_anchor);
            let line_len = editor_line_char_len(editor, cursor.line);
            let next = if cursor.column < line_len {
                Position {
                    line: cursor.line,
                    column: cursor.column + 1,
                }
            } else if cursor.line + 1 < editor.len_lines() {
                Position {
                    line: cursor.line + 1,
                    column: 0,
                }
            } else {
                return;
            };
            match (editor.utf16_offset_at(cursor), editor.utf16_offset_at(next)) {
                (Ok(start), Ok(end)) => Some(start..end),
                _ => None,
            }
        };
        if let Some(range) = range {
            if range.start < range.end {
                self.replace_editor_utf16(range, "", window, cx);
            }
        }
    }

    fn undo_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.end_editor_typing_group();
        let result = match self.editor.as_mut() {
            Some(editor) => editor.undo(),
            None => return,
        };
        match result {
            Ok(true) => {
                let line = self
                    .editor
                    .as_ref()
                    .map(|editor| editor.selection().end.line)
                    .unwrap_or(0);
                self.editor_anchor = None;
                self.editor_marked_range = None;
                self.source_edited(cx);
                self.ensure_editor_line_visible(line);
                window.notify_text_input_changed(&self.editor_focus);
                window.notify_text_selection_changed(&self.editor_focus);
                self.status = Status {
                    tone: Tone::Info,
                    message: "已撤销编辑".to_string(),
                };
                cx.notify();
            }
            Ok(false) => {}
            Err(error) => {
                self.editor_error = Some(error.to_string());
                self.status = Status {
                    tone: Tone::Error,
                    message: error.to_string(),
                };
                cx.notify();
            }
        }
    }

    fn redo_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.end_editor_typing_group();
        let result = match self.editor.as_mut() {
            Some(editor) => editor.redo(),
            None => return,
        };
        match result {
            Ok(true) => {
                let line = self
                    .editor
                    .as_ref()
                    .map(|editor| editor.selection().end.line)
                    .unwrap_or(0);
                self.editor_anchor = None;
                self.editor_marked_range = None;
                self.source_edited(cx);
                self.ensure_editor_line_visible(line);
                window.notify_text_input_changed(&self.editor_focus);
                window.notify_text_selection_changed(&self.editor_focus);
                self.status = Status {
                    tone: Tone::Info,
                    message: "已重做编辑".to_string(),
                };
                cx.notify();
            }
            Ok(false) => {}
            Err(error) => {
                self.editor_error = Some(error.to_string());
                self.status = Status {
                    tone: Tone::Error,
                    message: error.to_string(),
                };
                cx.notify();
            }
        }
    }

    fn select_all_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.end_editor_typing_group();
        let Some(editor) = self.editor.as_ref() else {
            return;
        };
        let len = editor.len_utf16();
        let selected = self
            .editor
            .as_mut()
            .is_some_and(|editor| editor.set_selection_utf16(0..len).is_ok());
        if selected {
            self.editor_anchor = Some(Position::default());
            window.notify_text_selection_changed(&self.editor_focus);
            cx.notify();
        }
    }

    fn copy_editor(&mut self, cx: &mut Context<Self>) {
        if let Some(editor) = self.editor.as_ref() {
            if let Ok(text) = editor.selected_text() {
                if !text.is_empty() {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
                }
            }
        }
    }

    fn cut_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let selected = self
            .editor
            .as_ref()
            .and_then(|editor| editor.selected_text().ok().filter(|text| !text.is_empty()));
        if let Some(text) = selected {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
            self.delete_editor_forward(window, cx);
        }
    }

    fn paste_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            let Some(range) = self
                .editor
                .as_ref()
                .and_then(|editor| editor.selection_utf16().ok())
            else {
                return;
            };
            self.replace_editor_utf16(range, &text, window, cx);
        }
    }

    fn on_editor_key_down(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.center_view == CenterView::Writing {
            if self.writing_ui.preview_open || self.editor.is_none() {
                return;
            }
            self.writing_ui.clear_input_focus();
        } else if !self.editing || self.editor.is_none() {
            return;
        }
        if self.editor_marked_range.is_some() {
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
                    if self.center_view == CenterView::Writing {
                        self.save_writing(window, cx);
                    } else {
                        self.save_editor(window, cx);
                    }
                    cx.stop_propagation();
                    return;
                }
                "z" if modifiers.shift => {
                    self.redo_editor(window, cx);
                    cx.stop_propagation();
                    return;
                }
                "z" => {
                    self.undo_editor(window, cx);
                    cx.stop_propagation();
                    return;
                }
                "y" => {
                    self.redo_editor(window, cx);
                    cx.stop_propagation();
                    return;
                }
                "a" => {
                    self.select_all_editor(window, cx);
                    cx.stop_propagation();
                    return;
                }
                "c" => {
                    self.copy_editor(cx);
                    cx.stop_propagation();
                    return;
                }
                "x" => {
                    self.cut_editor(window, cx);
                    cx.stop_propagation();
                    return;
                }
                "v" => {
                    self.paste_editor(window, cx);
                    cx.stop_propagation();
                    return;
                }
                "left" => {
                    self.move_editor_word(-1, modifiers.shift, window, cx);
                    cx.stop_propagation();
                    return;
                }
                "right" => {
                    self.move_editor_word(1, modifiers.shift, window, cx);
                    cx.stop_propagation();
                    return;
                }
                "home" => {
                    self.move_editor_line_edge(false, true, modifiers.shift, window, cx);
                    cx.stop_propagation();
                    return;
                }
                "end" => {
                    self.move_editor_line_edge(true, true, modifiers.shift, window, cx);
                    cx.stop_propagation();
                    return;
                }
                _ => return,
            }
        }
        if modifiers.platform {
            return;
        }
        match key.as_str() {
            "escape" => {
                if self.cancel_paper_box(cx) {
                    cx.stop_propagation();
                    return;
                }
                if self.center_view == CenterView::Writing {
                    window.focus(&self.root_focus, cx);
                } else {
                    self.stop_editing(window, cx);
                }
                cx.stop_propagation();
            }
            "enter" if !modifiers.alt => {
                self.insert_editor_newline(window, cx);
                cx.stop_propagation();
            }
            "tab" => {
                self.insert_editor_text("    ", window, cx);
                cx.stop_propagation();
            }
            "backspace" => {
                self.delete_editor_backward(window, cx);
                cx.stop_propagation();
            }
            "delete" => {
                self.delete_editor_forward(window, cx);
                cx.stop_propagation();
            }
            "left" => {
                self.move_editor_horizontal(-1, modifiers.shift, window, cx);
                cx.stop_propagation();
            }
            "right" => {
                self.move_editor_horizontal(1, modifiers.shift, window, cx);
                cx.stop_propagation();
            }
            "up" => {
                self.move_editor_vertical(-1, modifiers.shift, window, cx);
                cx.stop_propagation();
            }
            "down" => {
                self.move_editor_vertical(1, modifiers.shift, window, cx);
                cx.stop_propagation();
            }
            "pageup" => {
                self.move_editor_page(-1, modifiers.shift, window, cx);
                cx.stop_propagation();
            }
            "pagedown" => {
                self.move_editor_page(1, modifiers.shift, window, cx);
                cx.stop_propagation();
            }
            "home" => {
                self.move_editor_line_edge(false, false, modifiers.shift, window, cx);
                cx.stop_propagation();
            }
            "end" => {
                self.move_editor_line_edge(true, false, modifiers.shift, window, cx);
                cx.stop_propagation();
            }
            _ => {}
        }
    }

    fn editor_position_for_window_point(&self, position: gpui::Point<Pixels>) -> Option<Position> {
        let editor = self.editor.as_ref()?;
        let viewport = if self.editor_scroll.bounds().size.height > px(0.) {
            self.editor_scroll.bounds()
        } else {
            self.editor_last_bounds?
        };
        let scroll_top = -self.editor_scroll.offset().y;
        let y = position.y - viewport.top() + scroll_top - px(tokens::CODE_TOP_PAD);
        let index = ((f32::from(y) / tokens::CODE_LINE).floor() as usize).min(
            self.editor_wrap
                .row_count(editor.len_lines())
                .saturating_sub(1),
        );
        let row = self.editor_wrap.row(index);
        let line = editor.line_text(row.start.line)?;
        let text = row.text(&line);
        let x = position.x - viewport.left() - px(tokens::CODE_GUTTER) - row.indent;
        let column = if x <= px(0.) || text.is_empty() {
            0
        } else if let Some((_, layout)) = self
            .editor_visible_layouts
            .iter()
            .find(|(visible_row, _)| *visible_row == index)
        {
            byte_index_to_column(text, layout.closest_index_for_x(x))
        } else {
            (f32::from(x) / 7.2).round().max(0.) as usize
        };
        Some(row.position(column, text.chars().count()))
    }

    fn on_editor_mouse_down(
        &mut self,
        event: &gpui::MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.editing {
            return;
        }
        if self.picking_parameter() {
            self.pick_parameter(event.position, cx);
            cx.stop_propagation();
            return;
        }
        if self.center_view == CenterView::Writing {
            self.writing_ui.clear_input_focus();
        }
        self.end_editor_typing_group();
        window.focus(&self.editor_focus, cx);
        window.request_virtual_keyboard();
        window.notify_text_input_changed(&self.editor_focus);
        let Some(position) = self.editor_position_for_window_point(event.position) else {
            return;
        };
        // 行号栏上按下 = 框代码（S1 的唯一入口：省掉「先选文字再找菜单」这一步）。
        // 单击仍然是老行为（光标落到该行 → 选中已有块），只有按住换行拖才画行框。
        if event.position.x < self.editor_scroll.bounds().left() + px(tokens::CODE_GUTTER) {
            self.editor_selecting = false;
            self.editor_anchor = None;
            self.editor_gutter_anchor = Some(position.line);
            if let Some(editor) = self.editor.as_mut() {
                let _ = editor.set_selection(TextRange::cursor(Position {
                    line: position.line,
                    column: 0,
                }));
            }
            if let Some(document) = self.editable_document_mut() {
                document.line = position.line.saturating_add(1) as u32;
            }
            window.notify_text_selection_changed(&self.editor_focus);
            cx.notify();
            return;
        }
        self.editor_selecting = true;
        if event.modifiers.shift {
            let anchor = self.editor_anchor.or_else(|| self.editor_cursor_position());
            if let Some(anchor) = anchor {
                let range = if anchor <= position {
                    TextRange {
                        start: anchor,
                        end: position,
                    }
                } else {
                    TextRange {
                        start: position,
                        end: anchor,
                    }
                };
                if let Some(editor) = self.editor.as_mut() {
                    if editor.set_selection(range).is_ok() {
                        self.editor_anchor = Some(anchor);
                    }
                }
            }
        } else {
            self.editor_anchor = None;
            if let Some(editor) = self.editor.as_mut() {
                let _ = editor.set_selection(TextRange::cursor(position));
            }
        }
        if let Some(document) = self.editable_document_mut() {
            document.line = position.line.saturating_add(1) as u32;
        }
        window.notify_text_selection_changed(&self.editor_focus);
        cx.notify();
    }

    fn on_editor_mouse_move(
        &mut self,
        event: &gpui::MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(anchor) = self.editor_gutter_anchor {
            if event.pressed_button != Some(gpui::MouseButton::Left) {
                return;
            }
            let Some(position) = self.editor_position_for_window_point(event.position) else {
                return;
            };
            // 同一行内移动不算拖选：光标留着，跨行才把整行拉成行框。
            if position.line != anchor {
                self.set_gutter_selection(anchor, position.line, window, cx);
            }
            if let Some(document) = self.editable_document_mut() {
                document.line = position.line.saturating_add(1) as u32;
            }
            cx.notify();
            return;
        }
        if !self.editor_selecting || event.pressed_button != Some(gpui::MouseButton::Left) {
            return;
        }
        self.end_editor_typing_group();
        let Some(position) = self.editor_position_for_window_point(event.position) else {
            return;
        };
        let anchor = self.editor_anchor.or_else(|| self.editor_cursor_position());
        let Some(anchor) = anchor else {
            return;
        };
        self.editor_anchor = Some(anchor);
        let range = if anchor <= position {
            TextRange {
                start: anchor,
                end: position,
            }
        } else {
            TextRange {
                start: position,
                end: anchor,
            }
        };
        if let Some(editor) = self.editor.as_mut() {
            let _ = editor.set_selection(range);
        }
        if let Some(document) = self.editable_document_mut() {
            document.line = position.line.saturating_add(1) as u32;
        }
        window.notify_text_selection_changed(&self.editor_focus);
        cx.notify();
    }

    fn on_editor_mouse_up(
        &mut self,
        event: &gpui::MouseUpEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(anchor) = self.editor_gutter_anchor.take() {
            let line = self
                .editor_position_for_window_point(event.position)
                .map_or(anchor, |position| position.line);
            if line != anchor {
                self.set_gutter_selection(anchor, line, window, cx);
            }
            // 跨行拖 = 整行行框，就地给「建代码块」；单击 = 老行为（选中已有块或清选）。
            if self.reading_pair.is_some() {
                self.finish_source_selection(event, cx);
            }
            cx.notify();
            return;
        }
        if std::mem::take(&mut self.editor_selecting) && self.reading_pair.is_some() {
            self.finish_source_selection(event, cx);
            cx.notify();
        }
    }

    /// 行号栏拖选整行：选区结束在下一行行首（`range_anchor` 按 `through_break`
    /// 解释成整行），落库就是一条行框；最后一行退到行尾。
    fn set_gutter_selection(
        &mut self,
        first: usize,
        last: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (first, last) = if first <= last {
            (first, last)
        } else {
            (last, first)
        };
        let Some(editor) = self.editor.as_mut() else {
            return;
        };
        let lines = editor.len_lines();
        if lines == 0 {
            return;
        }
        let last = last.min(lines.saturating_sub(1));
        let end = if last + 1 < lines {
            Position {
                line: last + 1,
                column: 0,
            }
        } else {
            Position {
                line: last,
                column: editor
                    .line_text(last)
                    .map(|text| text.trim_end_matches(['\r', '\n']).chars().count())
                    .unwrap_or_default(),
            }
        };
        let range = TextRange {
            start: Position {
                line: first.min(last),
                column: 0,
            },
            end,
        };
        self.editor_anchor = Some(range.start);
        if let Some(editor) = self.editor.as_mut() {
            let _ = editor.set_selection(range);
        }
        window.notify_text_selection_changed(&self.editor_focus);
        cx.notify();
    }

    fn active_input_target(&self, window: &Window) -> Option<InputTarget> {
        if self.research_copy_open() {
            return (self.editing_checkpoint()
                && self.snapshot_ui.active_field.is_some()
                && self.snapshot_focus.is_focused(window))
            .then_some(InputTarget::Snapshot);
        }
        if self.window_close_confirming
            || self.window_close_waiting
            || self.window_close_error.is_some()
        {
            return None;
        }
        if self.search_open {
            return Some(InputTarget::Search);
        }
        if self.mcp_ui.open
            && self.mcp_ui.field.active.is_some()
            && self.mcp_focus.is_focused(window)
        {
            return Some(InputTarget::Mcp);
        }
        if self.code_outline.filter_active && self.outline_focus.is_focused(window) {
            return Some(InputTarget::Outline);
        }
        match self.center_view {
            CenterView::Document => {
                if self.canvas.note_edit.is_some() && self.canvas_focus.is_focused(window) {
                    return Some(InputTarget::CanvasNote);
                }
                if self.inspector_edit.is_some() && self.inspector_focus.is_focused(window) {
                    return Some(InputTarget::Inspector);
                }
                if self.pdf_text.focus.is_focused(window) {
                    return None;
                }
                if self.editing && self.editor.is_some() && self.component.is_none() {
                    return Some(InputTarget::Editor);
                }
            }
            CenterView::Algorithms => {
                if self.algorithm_ui.search_active && self.algorithm_focus.is_focused(window) {
                    return Some(InputTarget::Algorithm);
                }
            }
            CenterView::Snapshots => {
                if self.snapshot_ui.active_field.is_some() && self.snapshot_focus.is_focused(window)
                {
                    return Some(InputTarget::Snapshot);
                }
            }
            CenterView::Experiments => {
                if self.experiment_ui.active_field.is_some()
                    && self.experiment_focus.is_focused(window)
                {
                    return Some(InputTarget::Experiment);
                }
            }
            CenterView::Writing => {
                if self.writing_ui.active_field.is_some() && self.writing_focus.is_focused(window) {
                    return Some(InputTarget::Writing);
                }
                if self.editing && self.editor.is_some() && !self.writing_ui.preview_open {
                    return Some(InputTarget::Editor);
                }
            }
            // 设置页只有开关与按钮，没有可输入的文本域。
            CenterView::Settings => {}
        }
        None
    }

    fn editor_text_for_range(
        &self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
    ) -> Option<String> {
        let editor = self.editor.as_ref()?;
        let len = editor.len_utf16();
        let start = range_utf16.start.min(len);
        let end = range_utf16.end.clamp(start, len);
        actual_range.replace(start..end);
        editor.slice_utf16(start..end).ok()
    }

    fn editor_selection_for_input(&self) -> Option<UTF16Selection> {
        let editor = self.editor.as_ref()?;
        let range = editor.selection_utf16().ok()?;
        let cursor = editor
            .utf16_offset_at(cursor_position_for(editor, self.editor_anchor))
            .ok()?;
        Some(UTF16Selection {
            reversed: cursor == range.start && range.start != range.end,
            range,
        })
    }

    fn editor_unmark(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.end_editor_typing_group();
        let had_mark = self.editor_marked_range.take().is_some();
        let ended_group = self
            .editor
            .as_mut()
            .is_some_and(|editor| editor.is_group_active() && editor.end_group().is_ok());
        if had_mark || ended_group {
            self.schedule_source_draft(cx);
            window.notify_text_input_changed(&self.editor_focus);
            cx.notify();
        }
    }

    fn editor_replace_input_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let selection_range = self
            .editor
            .as_ref()
            .and_then(|editor| editor.selection_utf16().ok());
        let was_composing = self.editor_marked_range.is_some();
        let range = if let Some(range) = range_utf16 {
            Some(range)
        } else if was_composing {
            self.editor_marked_range.take()
        } else {
            selection_range
        };
        let Some(range) = range else {
            return;
        };
        let replacement = normalize_line_endings(new_text, self.editor_crlf);
        let empty_insert = range.start == range.end && !replacement.is_empty();
        let single_line = !replacement.contains('\n');
        let whitespace_only =
            !replacement.is_empty() && replacement.chars().all(char::is_whitespace);
        let coalesce = !was_composing && empty_insert && single_line;
        if !coalesce {
            self.end_editor_typing_group();
        }
        let result = match self.editor.as_mut() {
            Some(editor) => {
                if coalesce {
                    if !self.editor_typing_group {
                        let _ = editor.begin_group();
                        self.editor_typing_group = true;
                    }
                    let result = editor.replace_utf16(range, &replacement);
                    if whitespace_only {
                        if editor.is_group_active() {
                            let _ = editor.end_group();
                        }
                        self.editor_typing_group = false;
                    }
                    result
                } else {
                    let had_active_group = editor.is_group_active();
                    if !had_active_group {
                        let _ = editor.begin_group();
                    }
                    let result = editor.replace_utf16(range, &replacement);
                    if editor.is_group_active() {
                        let _ = editor.end_group();
                    }
                    self.editor_typing_group = false;
                    result
                }
            }
            None => return,
        };
        self.editor_anchor = None;
        self.editor_marked_range = None;
        match result {
            Ok(()) => {
                let line = self
                    .editor
                    .as_ref()
                    .map(|editor| editor.selection().end.line)
                    .unwrap_or(0);
                if let Some(document) = self.editable_document_mut() {
                    document.line = line.saturating_add(1) as u32;
                }
                self.source_edited(cx);
                self.ensure_editor_line_visible(line);
                window.notify_text_input_changed(&self.editor_focus);
                window.notify_text_selection_changed(&self.editor_focus);
                cx.notify();
            }
            Err(error) => {
                if self.editor_typing_group {
                    if let Some(editor) = self.editor.as_mut() {
                        if editor.is_group_active() {
                            let _ = editor.end_group();
                        }
                    }
                    self.editor_typing_group = false;
                }
                self.editor_error = Some(error.to_string());
                self.status = Status {
                    tone: Tone::Error,
                    message: error.to_string(),
                };
                cx.notify();
            }
        }
    }

    fn editor_replace_and_mark_input_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.editor_marked_range.is_none() {
            self.end_editor_typing_group();
        }
        let selection_range = self
            .editor
            .as_ref()
            .and_then(|editor| editor.selection_utf16().ok());
        let range = if let Some(range) = range_utf16 {
            Some(range)
        } else if self.editor_marked_range.is_some() {
            self.editor_marked_range.take()
        } else {
            selection_range
        };
        let Some(range) = range else {
            return;
        };
        let replacement = normalize_line_endings(new_text, self.editor_crlf);
        let replacement_utf16 = replacement.encode_utf16().count();
        let result = match self.editor.as_mut() {
            Some(editor) => {
                if !editor.is_group_active() {
                    let _ = editor.begin_group();
                }
                editor.replace_utf16(range.clone(), &replacement)
            }
            None => return,
        };
        match result {
            Ok(()) => {
                if new_text.is_empty() {
                    self.editor_typing_group = false;
                    self.editor_marked_range = None;
                    if let Some(editor) = self.editor.as_mut() {
                        let _ = editor.end_group();
                    }
                    self.editor_anchor = None;
                } else {
                    let insertion_start = range.start;
                    self.editor_marked_range =
                        Some(insertion_start..insertion_start + replacement_utf16);
                    if let Some(selected) = new_selected_range_utf16 {
                        let start = insertion_start + selected.start.min(replacement_utf16);
                        let end = insertion_start
                            + selected
                                .end
                                .min(replacement_utf16)
                                .max(selected.start.min(replacement_utf16));
                        if let Some(editor) = self.editor.as_mut() {
                            let _ = editor.set_selection_utf16(start..end);
                        }
                    }
                    self.editor_anchor = None;
                }
                let line = self
                    .editor
                    .as_ref()
                    .map(|editor| editor.selection().end.line)
                    .unwrap_or(0);
                self.source_edited(cx);
                self.ensure_editor_line_visible(line);
                window.notify_text_input_changed(&self.editor_focus);
                window.notify_text_selection_changed(&self.editor_focus);
                cx.notify();
            }
            Err(error) => {
                if let Some(editor) = self.editor.as_mut() {
                    if editor.is_group_active() {
                        let _ = editor.end_group();
                    }
                }
                self.editor_marked_range = None;
                self.editor_error = Some(error.to_string());
                self.status = Status {
                    tone: Tone::Error,
                    message: error.to_string(),
                };
                cx.notify();
            }
        }
    }

    fn editor_bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        window: &mut Window,
    ) -> Option<Bounds<Pixels>> {
        let editor = self.editor.as_ref()?;
        let start_position = editor.position_at_utf16(range_utf16.start)?;
        let end_position = editor
            .position_at_utf16(range_utf16.end)
            .unwrap_or(start_position);
        let index = self.editor_wrap.row_for(start_position);
        let row = self.editor_wrap.row(index);
        let layout = self
            .editor_visible_layouts
            .iter()
            .find(|(visible_row, _)| *visible_row == index)
            .map(|(_, layout)| layout)?;
        let start_byte =
            byte_index_for_column(&layout.text, start_position.column - row.start.column);
        let end_byte = if end_position.line == start_position.line {
            byte_index_for_column(
                &layout.text,
                end_position.column.saturating_sub(row.start.column),
            )
        } else {
            layout.text.len()
        };
        let origin = bounds.left() + px(tokens::CODE_GUTTER) + row.indent;
        let x_start = origin + layout.x_for_index(start_byte);
        let x_end = origin + layout.x_for_index(end_byte);
        let scroll_top = -self.editor_scroll.offset().y;
        let y =
            bounds.top() + px(tokens::CODE_TOP_PAD + index as f32 * tokens::CODE_LINE) - scroll_top;
        let _ = window;
        Some(Bounds::from_corners(
            point(x_start, y),
            point(x_end.max(x_start + px(1.)), y + px(tokens::CODE_LINE - 2.)),
        ))
    }

    fn editor_character_index_for_point(
        &mut self,
        position: gpui::Point<Pixels>,
        _window: &mut Window,
    ) -> Option<usize> {
        let cursor = self.editor_position_for_window_point(position)?;
        self.editor.as_ref()?.utf16_offset_at(cursor).ok()
    }

    fn editor_set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let len = self
            .editor
            .as_ref()
            .map(|editor| editor.len_utf16())
            .unwrap_or(0);
        let start = range_utf16.start.min(len);
        let end = range_utf16.end.clamp(start, len);
        let selected = self
            .editor
            .as_mut()
            .is_some_and(|editor| editor.set_selection_utf16(start..end).is_ok());
        if selected {
            self.editor_anchor = None;
            window.notify_text_selection_changed(&self.editor_focus);
            cx.notify();
        }
    }

    fn open_search(&mut self, mode: SearchMode) -> bool {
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

    fn close_search(&mut self, window: Option<&mut Window>, cx: &mut Context<Self>) {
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
            } else if self.center_view == CenterView::Experiments
                && self.experiment_ui.active_field.is_some()
            {
                window.focus(&self.experiment_focus, cx);
                window.notify_text_input_changed(&self.experiment_focus);
                window.notify_text_selection_changed(&self.experiment_focus);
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
                window.focus(&self.writing_focus, cx);
                window.notify_text_input_changed(&self.writing_focus);
                window.notify_text_selection_changed(&self.writing_focus);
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

    fn set_search_mode(&mut self, mode: SearchMode, cx: &mut Context<Self>) {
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

    fn set_search_query(&mut self, query: String, cx: &mut Context<Self>) {
        self.search_query = query;
        self.search_cursor = self.search_cursor.min(self.search_query.len());
        while self.search_cursor > 0 && !self.search_query.is_char_boundary(self.search_cursor) {
            self.search_cursor -= 1;
        }
        self.search_marked_range = None;
        self.search_selected = 0;
        self.refresh_search(cx);
    }

    fn refresh_search(&mut self, cx: &mut Context<Self>) {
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

    fn outline_search_results(&self) -> (Vec<SearchResult>, u32, bool) {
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

    fn move_search_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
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

    fn open_search_target(&mut self, path: &str, cx: &mut Context<Self>) -> bool {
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
        if self
            .document
            .as_ref()
            .is_some_and(|document| document.path == path)
        {
            if self.center_view == CenterView::Writing {
                self.open_document(path, cx);
            } else {
                self.center_view = CenterView::Document;
                self.experiment_ui.clear_input_focus();
                self.algorithm_ui.clear_input_focus();
            }
            return true;
        }
        self.open_document(path, cx);
        self.document
            .as_ref()
            .is_some_and(|document| document.path == path)
    }

    fn activate_search_selected(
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

    fn activate_search_result(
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

    fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.search_focus, cx);
        window.request_virtual_keyboard();
        window.notify_text_input_changed(&self.search_focus);
        cx.notify();
    }

    fn open_quick_open_action(&mut self, cx: &mut Context<Self>) {
        if self.guard_component_composition(cx) {
            return;
        }
        self.open_search(SearchMode::QuickOpen);
        cx.notify();
    }

    fn open_content_search_action(&mut self, cx: &mut Context<Self>) {
        if self.guard_component_composition(cx) {
            return;
        }
        self.open_search(SearchMode::Content);
        cx.notify();
    }

    fn open_symbols_search_action(&mut self, cx: &mut Context<Self>) -> bool {
        if self.guard_component_composition(cx) {
            return false;
        }
        let opened = self.open_search(SearchMode::Symbols);
        if opened {
            self.refresh_search(cx);
        }
        cx.notify();
        opened
    }

    /// S3b：desk 层全局撤销/重做快捷键。挂在 root 的 capture 阶段（先于编辑器 KeyBinding），
    /// 与 btn-undo 按钮共用同一入口 undo_toolbar / redo_toolbar。
    /// 归属：非源码文本控件（搜索框/便签/inspector 输入等）内让渡给控件；
    /// 其余由 undo_toolbar 内部 dispatch_source_history 按「源码聚焦且 dirty」分流。
    fn on_desk_history_key_down(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = event.keystroke.key.to_ascii_lowercase();
        let modifiers = event.keystroke.modifiers;
        if key != "z" || modifiers.alt {
            return;
        }
        let secondary = if cx.platform_info().is_mac() {
            modifiers.platform
        } else {
            modifiers.control
        };
        if !secondary {
            return;
        }
        if self.center_view != CenterView::Document
            || self.search_open
            || self.project_prompt_open
            || self.pair_menu_open()
            || self.window_close_confirming
            || self.research_copy_open()
        {
            return;
        }
        // 焦点在非源码的文本控件内（便签、inspector 输入等）→ 交还控件自身撤销。
        if self
            .active_input_target(window)
            .is_some_and(|target| target != InputTarget::Editor)
            || self.canvas.note_edit.is_some()
            || self.pdf_text.focus.is_focused(window)
        {
            return;
        }
        let source_focused = self.editor_focus.is_focused(window)
            || self
                .component
                .as_ref()
                .is_some_and(|c| c.state.read(cx).focus_handle(cx).is_focused(window));
        let source_dirty = self.editor.as_ref().is_some_and(|e| e.dirty());
        if source_focused && source_dirty {
            // 让渡给源码编辑器自己的 Ctrl+Z（KeyBinding 路径撤源码文本）。
            return;
        }
        if modifiers.shift {
            self.redo_action(cx);
        } else {
            self.undo_action(cx);
        }
        cx.stop_propagation();
    }

    fn on_root_key_down(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.research_copy_open() {
            return;
        }
        let key = event.keystroke.key.to_ascii_lowercase();
        let modifiers = event.keystroke.modifiers;
        if self.window_close_confirming
            || self.window_close_waiting
            || self.window_close_error.is_some()
        {
            if matches!(key.as_str(), "tab" | "escape" | "enter" | "space") {
                self.on_window_close_key_down(event, window, cx);
            } else if modifiers.control || modifiers.platform || modifiers.alt {
                cx.stop_propagation();
            }
            return;
        }
        let note_focused = self.editing_paper_note() && self.canvas_focus.is_focused(window);
        if note_focused
            && self.canvas.note_marked_range.is_some()
            && (modifiers.control || modifiers.platform)
            && matches!(key.as_str(), "enter" | "s")
        {
            cx.stop_propagation();
            return;
        }
        if key == "tab"
            && !modifiers.control
            && !modifiers.platform
            && !modifiers.alt
            && self.center_view == CenterView::Document
            && self.reading_pair.is_some()
            && !self.inline_actions_open()
            && !self.search_open
            && !self.project_prompt_open
            && !self.pair_menu_open()
            && !self.choosing_stroke()
            && !self.editing_paper_note()
            && !self
                .active_input_target(window)
                .is_some_and(|target| target != InputTarget::Editor)
            && !self.editor_focus.is_focused(window)
            && !self.pdf_text.focus.is_focused(window)
            && !self.component.as_ref().is_some_and(|component| {
                component.state.read(cx).focus_handle(cx).is_focused(window)
            })
        {
            if modifiers.shift {
                window.focus_prev(cx);
            } else {
                window.focus_next(cx);
            }
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if key == "escape" && !note_focused && self.cancel_paper_box(cx) {
            cx.stop_propagation();
            return;
        }
        if self.handle_canvas_key_down(event, window, cx) {
            cx.stop_propagation();
            return;
        }
        if self.handle_selected_code_block_delete_key(event, window, cx) {
            return;
        }
        if key == "enter"
            && !event.is_held
            && !modifiers.modified()
            && !self.inline_actions_focused(window, cx)
            && (self.root_focus.is_focused(window) || self.canvas_focus.is_focused(window))
            && self.retain_paper_draft(window, cx)
        {
            cx.stop_propagation();
            return;
        }
        #[cfg(feature = "performance-probe")]
        if crate::performance::handle_key(event, window, cx) {
            cx.stop_propagation();
            return;
        }
        let secondary = if cx.platform_info().is_mac() {
            modifiers.platform
        } else {
            modifiers.control
        };
        if secondary
            && (matches!(key.as_str(), "p" | "k") || (key == "f" && modifiers.shift))
            && self.guard_file_composition(cx)
        {
            self.focus_source(window, cx);
            cx.stop_propagation();
            return;
        }
        if secondary && key == "p" {
            if self.open_search(SearchMode::QuickOpen) {
                self.focus_search(window, cx);
            }
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if secondary && (key == "k" || (key == "f" && modifiers.shift)) {
            if self.open_search(SearchMode::Content) {
                self.focus_search(window, cx);
            }
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if secondary && key == "t" && !modifiers.shift {
            if self.open_symbols_search_action(cx) {
                self.focus_search(window, cx);
            }
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if self.center_view == CenterView::Document && self.editing {
            if secondary && key == "s" {
                self.save_editor(window, cx);
                cx.stop_propagation();
            }
            return;
        }
        if self.center_view == CenterView::Writing && secondary && key == "s" {
            self.save_writing(window, cx);
            cx.stop_propagation();
            cx.notify();
        }
    }

    fn on_search_key_down(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = event.keystroke.key.to_ascii_lowercase();
        let modifiers = event.keystroke.modifiers;
        let secondary = if cx.platform_info().is_mac() {
            modifiers.platform
        } else {
            modifiers.control
        };
        if secondary && key == "p" {
            self.set_search_mode(SearchMode::QuickOpen, cx);
            self.focus_search(window, cx);
            cx.stop_propagation();
            return;
        }
        if secondary && (key == "k" || (key == "f" && modifiers.shift)) {
            self.set_search_mode(SearchMode::Content, cx);
            self.focus_search(window, cx);
            cx.stop_propagation();
            return;
        }
        if secondary && key == "t" && !modifiers.shift {
            self.set_search_mode(SearchMode::Symbols, cx);
            self.focus_search(window, cx);
            cx.stop_propagation();
            return;
        }
        if self.search_marked_range.is_some() {
            cx.stop_propagation();
            return;
        }
        match key.as_str() {
            "tab"
                if !secondary
                    && !modifiers.alt
                    && !self.canvas.active
                    && self.center_view == CenterView::Document =>
            {
                let count = SEARCH_MODES.len();
                let current = SEARCH_MODES
                    .iter()
                    .position(|entry| entry.0 == self.search_mode)
                    .unwrap_or(0);
                let delta = if modifiers.shift { count - 1 } else { 1 };
                self.set_search_mode(SEARCH_MODES[(current + delta) % count].0, cx);
                self.focus_search(window, cx);
                cx.stop_propagation();
            }
            "escape" => {
                self.close_search(Some(window), cx);
                cx.stop_propagation();
                cx.notify();
            }
            "enter" => {
                self.activate_search_selected(Some(window), cx);
                cx.stop_propagation();
            }
            "up" => {
                self.move_search_selection(-1, cx);
                cx.stop_propagation();
            }
            "down" => {
                self.move_search_selection(1, cx);
                cx.stop_propagation();
            }
            "left" => {
                self.search_cursor = previous_char_boundary(&self.search_query, self.search_cursor);
                window.notify_text_selection_changed(&self.search_focus);
                cx.stop_propagation();
                cx.notify();
            }
            "right" => {
                self.search_cursor = next_char_boundary(&self.search_query, self.search_cursor);
                window.notify_text_selection_changed(&self.search_focus);
                cx.stop_propagation();
                cx.notify();
            }
            "home" => {
                self.search_cursor = 0;
                window.notify_text_selection_changed(&self.search_focus);
                cx.stop_propagation();
                cx.notify();
            }
            "end" => {
                self.search_cursor = self.search_query.len();
                window.notify_text_selection_changed(&self.search_focus);
                cx.stop_propagation();
                cx.notify();
            }
            "backspace" => {
                if self.search_cursor > 0 {
                    let previous = previous_char_boundary(&self.search_query, self.search_cursor);
                    self.replace_search_range(previous, self.search_cursor, "", window, cx);
                }
                cx.stop_propagation();
            }
            "delete" => {
                if self.search_cursor < self.search_query.len() {
                    let next = next_char_boundary(&self.search_query, self.search_cursor);
                    self.replace_search_range(self.search_cursor, next, "", window, cx);
                }
                cx.stop_propagation();
            }
            "v" if secondary => {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    let text = text.replace(['\r', '\n'], " ");
                    let cursor = self.search_cursor;
                    self.replace_search_range(cursor, cursor, &text, window, cx);
                }
                cx.stop_propagation();
            }
            "c" if secondary => {
                if !self.search_query.is_empty() {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                        self.search_query.clone(),
                    ));
                }
                cx.stop_propagation();
            }
            _ => {}
        }
    }

    fn replace_search_range(
        &mut self,
        start: usize,
        end: usize,
        replacement: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let start = start.min(self.search_query.len());
        let end = end.min(self.search_query.len()).max(start);
        let mut query = self.search_query.clone();
        if !query.is_char_boundary(start) || !query.is_char_boundary(end) {
            return;
        }
        query.replace_range(start..end, replacement);
        self.search_cursor = start + replacement.len();
        window.notify_text_input_changed(&self.search_focus);
        self.set_search_query(query, cx);
    }

    fn refresh_highlight(&mut self) {
        self.highlight = None;
        let (Some(session), Some(document)) = (&self.session, &self.document) else {
            return;
        };
        if document.is_pdf {
            return;
        }
        let Some(region_id) = &self.selected_region else {
            return;
        };
        let Some(region) = session
            .registry()
            .file
            .regions
            .iter()
            .find(|region| &region.id == region_id)
        else {
            return;
        };
        if normalize_path(&region.theory.path) != normalize_path(&document.path) {
            return;
        }
        let needle = region.theory.start.text.trim();
        if needle.is_empty() {
            return;
        }
        let start = document
            .lines
            .iter()
            .position(|line| line.contains(needle))
            .map(|index| index + 1);
        let end = if region.theory.end.text.trim().is_empty() {
            None
        } else {
            document
                .lines
                .iter()
                .position(|line| line.contains(region.theory.end.text.trim()))
                .map(|index| index + 1)
        };
        if let Some(start) = start {
            self.highlight = Some((start, end.unwrap_or(start).max(start)));
        }
    }

    fn excerpt_link(&self) -> Option<&Link> {
        self.excerpt_link_for(
            self.selected_link.as_deref(),
            self.selected_region.as_deref(),
        )
    }

    fn excerpt_link_for(&self, link_id: Option<&str>, region_id: Option<&str>) -> Option<&Link> {
        let links = &self.session.as_ref()?.registry().file.links;
        if let Some(id) = link_id {
            return links.iter().find(|link| link.id == id);
        }
        let region = region_id?;
        links
            .iter()
            .find(|link| link.region_id.as_deref() == Some(region))
    }

    fn refresh_excerpt(&mut self) {
        self.excerpt = None;
        let (Some(session), Some(link)) = (&self.session, self.excerpt_link()) else {
            return;
        };
        let file = &session.registry().file;
        if self.snapshot_ui.checkpoint_blocks(&link.id) {
            return;
        }
        let region = link
            .region_id
            .as_ref()
            .and_then(|id| file.regions.iter().find(|item| &item.id == id));
        if self.check_pdf_excerpt(link, region) {
            self.excerpt = Some(self.pdf_excerpt(session, link));
            return;
        }
        let (start, end) = self.snapshot_ui.checkpoint_lines(link);
        let start = start.max(1);
        let end = end.max(start);
        match session.read_text_file(&link.code.path) {
            Ok(document) => {
                let lines = document
                    .text
                    .split('\n')
                    .enumerate()
                    .filter(|(index, _)| {
                        let number = index + 1;
                        number >= start as usize && number <= end as usize
                    })
                    .map(|(index, line)| {
                        (
                            index + 1,
                            line.strip_suffix('\r').unwrap_or(line).to_string(),
                        )
                    })
                    .collect();
                self.excerpt = Some(CodeExcerpt {
                    checked_link: None,
                    path: link.code.path.clone(),
                    start,
                    end,
                    lines,
                    error: None,
                });
            }
            Err(error) => {
                self.excerpt = Some(CodeExcerpt {
                    checked_link: None,
                    path: link.code.path.clone(),
                    start,
                    end,
                    lines: Vec::new(),
                    error: Some(error.to_string()),
                });
            }
        }
    }

    fn sanitize_selection(&mut self, cx: &mut Context<Self>) {
        self.set_selected_source_code_link(None);
        if let Some(session) = &self.session {
            let file = &session.registry().file;
            if let Some(id) = &self.selected_region {
                if !file.regions.iter().any(|region| &region.id == id) {
                    self.selected_region = None;
                }
            }
            if let Some(id) = &self.selected_link {
                if !file.links.iter().any(|link| &link.id == id) {
                    self.selected_link = None;
                }
            }
            if let Some(id) = &self.selected_frame_link {
                if !file.frame_links.iter().any(|link| &link.id == id) {
                    self.selected_frame_link = None;
                }
            }
        }
        self.refresh_highlight();
        self.refresh_excerpt();
        self.sync_pdf_selection_inner(cx, false);
    }

    fn restore_selection_after_history(&mut self, history: &HistoryEntry, cx: &mut Context<Self>) {
        if let Some(sticky) = history
            .entities
            .iter()
            .find(|item| item.kind == HistoryEntityKind::Sticky)
        {
            self.refresh_sticky_history(&sticky.id);
            if history
                .entities
                .iter()
                .all(|item| item.kind == HistoryEntityKind::Sticky)
            {
                cx.notify();
                return;
            }
        }
        self.sanitize_selection(cx);
        if history.label == "edit_pdf_area" && self.reading_pair.is_some() {
            return;
        }
        let mut link_ids = Vec::new();
        let mut region_ids = Vec::new();
        let mut frame_link_ids = Vec::new();
        let mut code_id = None;
        {
            let Some(session) = &self.session else {
                return;
            };
            let file = &session.registry().file;
            for entity in &history.entities {
                match entity.kind {
                    HistoryEntityKind::Link => {
                        if file.links.iter().any(|link| link.id == entity.id)
                            && !link_ids.contains(&entity.id)
                        {
                            link_ids.push(entity.id.clone());
                        }
                    }
                    HistoryEntityKind::Region => {
                        if file.regions.iter().any(|region| region.id == entity.id)
                            && !region_ids.contains(&entity.id)
                        {
                            region_ids.push(entity.id.clone());
                        }
                    }
                    HistoryEntityKind::Evidence => {
                        if let Some(evidence) = file
                            .evidence
                            .iter()
                            .find(|evidence| evidence.id == entity.id)
                        {
                            if let Some(link_id) = &evidence.link_id {
                                if file.links.iter().any(|link| &link.id == link_id)
                                    && !link_ids.contains(link_id)
                                {
                                    link_ids.push(link_id.clone());
                                }
                            }
                            if let Some(region_id) = &evidence.region_id {
                                if file.regions.iter().any(|region| &region.id == region_id)
                                    && !region_ids.contains(region_id)
                                {
                                    region_ids.push(region_id.clone());
                                }
                            }
                        }
                    }
                    HistoryEntityKind::MarginPosition => {
                        let position = serde_json::from_str::<(String, String)>(&entity.id).ok();
                        let note_key = position
                            .as_ref()
                            .map_or(entity.id.as_str(), |(_, key)| key.as_str());
                        if let Some(link_id) = note_key
                            .strip_prefix("link-note:")
                            .or_else(|| note_key.strip_prefix("pdf-link-note:"))
                        {
                            if file.links.iter().any(|link| link.id == link_id)
                                && !link_ids.iter().any(|id| id == link_id)
                            {
                                link_ids.push(link_id.to_string());
                            }
                        } else {
                            let region_id = note_key
                                .strip_prefix("pdf-region-note:")
                                .unwrap_or(note_key);
                            if file.regions.iter().any(|region| region.id == region_id)
                                && !region_ids.iter().any(|id| id == region_id)
                            {
                                region_ids.push(region_id.to_owned());
                            }
                        }
                    }
                    HistoryEntityKind::Sticky => {}
                    HistoryEntityKind::FrameLink => {
                        if let Some(frame_link) = file
                            .frame_links
                            .iter()
                            .find(|frame_link| frame_link.id == entity.id)
                        {
                            if !frame_link_ids.contains(&entity.id) {
                                frame_link_ids.push(entity.id.clone());
                            }
                            for region_id in [&frame_link.from_region_id, &frame_link.to_region_id]
                            {
                                if file.regions.iter().any(|region| &region.id == region_id)
                                    && !region_ids.contains(region_id)
                                {
                                    region_ids.push(region_id.clone());
                                }
                            }
                        }
                    }
                    HistoryEntityKind::CodeBlock => {
                        if file.code_blocks.iter().any(|block| block.id == entity.id) {
                            code_id = Some(entity.id.clone());
                        }
                    }
                }
            }
        }
        self.select_code_block(code_id);
        if history.label == "create_pdf_block" {
            if let Some(region) = region_ids.first() {
                self.select_region(region, cx);
            } else {
                self.save_current_reading_selection();
            }
            return;
        }
        if let Some(frame_link_id) = frame_link_ids.first() {
            self.select_code_block(None);
            self.selected_region = None;
            self.selected_link = None;
            self.selected_frame_link = Some(frame_link_id.clone());
            self.refresh_highlight();
            self.refresh_excerpt();
            self.sync_pdf_selection(cx);
            return;
        }
        if matches!(
            history.label.as_str(),
            "create_region_link" | "connect_blocks" | "disconnect_blocks" | "rewire_link"
        ) {
            if let Some(link_id) = link_ids.first() {
                self.select_link(link_id, cx);
            } else if let Some(region) = region_ids
                .first()
                .filter(|_| history.label == "disconnect_blocks")
            {
                self.select_region(region, cx);
            } else {
                self.save_current_reading_selection();
            }
            return;
        }
        let region_centric =
            history.label.contains("region") || history.label.contains("canvas_layout");
        if region_centric {
            if let Some(region_id) = region_ids.first() {
                self.selected_region = Some(region_id.clone());
                self.selected_link = None;
                self.selected_frame_link = None;
                self.refresh_highlight();
                self.refresh_excerpt();
            }
            return;
        }
        if let Some(link_id) = link_ids.first() {
            let link_region = self.session.as_ref().and_then(|session| {
                session
                    .registry()
                    .file
                    .links
                    .iter()
                    .find(|link| &link.id == link_id)
                    .and_then(|link| link.region_id.clone())
            });
            self.selected_link = Some(link_id.clone());
            self.selected_frame_link = None;
            if let Some(region_id) = link_region {
                self.selected_region = Some(region_id);
            }
            self.refresh_highlight();
            self.refresh_excerpt();
            return;
        }
        if let Some(region_id) = region_ids.first() {
            self.selected_region = Some(region_id.clone());
            self.selected_link = None;
            self.selected_frame_link = None;
            self.refresh_highlight();
            self.refresh_excerpt();
        }
    }

    fn undo_action(&mut self, cx: &mut Context<Self>) {
        if self.guard_paper_queue(cx) {
            return;
        }
        if self.guard_dirty_canvas_note("撤销") {
            cx.notify();
            return;
        }
        if self.guard_dirty_inspector("撤销") {
            cx.notify();
            return;
        }
        self.discard_inspector_edit();
        let result = self
            .session
            .as_mut()
            .map(|session| session.undo_with_history());
        match result {
            Some(Ok(history)) => {
                let revision = history.state.registry_revision;
                self.sync_history_positions(&history);
                self.sync_session_warnings();
                self.skipped_records = self
                    .session
                    .as_ref()
                    .map(|session| session.skipped_records())
                    .unwrap_or_default();
                self.status = Status {
                    tone: Tone::Success,
                    message: format!("已撤销 · revision {revision}"),
                };
                // 撤销断线：同方向从端口把线拉出来（design/s3 §四.3）。
                self.replay_dropped_wire(true, cx);
                self.restore_selection_after_history(&history, cx);
            }
            Some(Err(error)) => {
                self.status = Status {
                    tone: Tone::Warn,
                    message: error.to_string(),
                };
            }
            None => {}
        }
        cx.notify();
    }

    fn redo_action(&mut self, cx: &mut Context<Self>) {
        if self.guard_paper_queue(cx) {
            return;
        }
        if self.guard_dirty_canvas_note("重做") {
            cx.notify();
            return;
        }
        if self.guard_dirty_inspector("重做") {
            cx.notify();
            return;
        }
        self.discard_inspector_edit();
        let result = self
            .session
            .as_mut()
            .map(|session| session.redo_with_history());
        match result {
            Some(Ok(history)) => {
                let revision = history.state.registry_revision;
                self.sync_history_positions(&history);
                self.status = Status {
                    tone: Tone::Success,
                    message: format!("已重做 · revision {revision}"),
                };
                self.replay_dropped_wire(false, cx);
                self.restore_selection_after_history(&history, cx);
            }
            Some(Err(error)) => {
                self.status = Status {
                    tone: Tone::Warn,
                    message: error.to_string(),
                };
            }
            None => {}
        }
        cx.notify();
    }

    /// 断线动画的撤销/重做方向：撤销把刚断开的那条线从端口拉出来，重做再缩回去。
    /// 线不在（被别的操作改过）就什么都不做，动画永远跟着真实数据走。
    fn replay_dropped_wire(&mut self, undo: bool, cx: &mut Context<Self>) {
        if cx.reduce_motion() {
            return;
        }
        let Some((id, was_present)) = self.dropped_wire() else {
            return;
        };
        // 以 registry 为准：page_links 还带页面/框可见性过滤，撤回来的线可能暂时不满足。
        let present = self.session.as_ref().is_some_and(|session| {
            let file = &session.registry().file;
            file.links.iter().any(|link| link.id == id)
                || file.frame_links.iter().any(|link| link.id == id)
        });
        // 只有「这条线在不在」真的翻转了才播，别的撤销不借用它做动画。
        if present == was_present {
            return;
        }
        self.mark_dropped_wire_visible(present);
        match (undo, present) {
            (true, true) => self.begin_dropped_wire_retract_out(&id, cx),
            (false, false) => self.begin_wire_retract(&id, cx),
            _ => {}
        }
    }

    fn import_action(&mut self, cx: &mut Context<Self>) {
        if self.guard_paper_queue(cx) {
            return;
        }
        if self.guard_dirty_canvas_note("导入 YAML") {
            cx.notify();
            return;
        }
        if self.guard_dirty_inspector("导入 YAML") {
            cx.notify();
            return;
        }
        self.discard_inspector_edit();
        let result = self.session.as_mut().map(|session| session.import_yaml());
        match result {
            Some(Ok(result)) => {
                self.sync_canvas_positions();
                // `session.import_yaml` 已经把导入警告和读侧修数警告合到一起，
                // 这里只取 `result.warnings` 会把 color=9 那类读侧警告丢掉。
                self.sync_session_warnings();
                self.skipped_records = result.skipped_records;
                self.status = Status {
                    tone: if result.skipped_records > 0 {
                        Tone::Warn
                    } else {
                        Tone::Success
                    },
                    message: format!(
                        "已从 theory/links.yaml 导入 · revision {}{}",
                        result.state.registry_revision,
                        if result.skipped_records > 0 {
                            format!(" · 跳过 {} 条", result.skipped_records)
                        } else {
                            String::new()
                        }
                    ),
                };
                self.sanitize_selection(cx);
            }
            Some(Err(error)) => {
                self.status = Status {
                    tone: Tone::Error,
                    message: error.to_string(),
                };
            }
            None => {}
        }
        cx.notify();
    }

    fn export_action(&mut self, cx: &mut Context<Self>) {
        if self.guard_paper_queue(cx) {
            return;
        }
        let result = self.session.as_mut().map(|session| session.export_yaml());
        match result {
            Some(Ok(result)) => {
                self.status = Status {
                    tone: Tone::Success,
                    message: format!("已导出 theory/links.yaml · {} 字节", result.bytes_written),
                };
            }
            Some(Err(error)) => {
                self.status = Status {
                    tone: Tone::Error,
                    message: error.to_string(),
                };
            }
            None => {}
        }
        cx.notify();
    }

    /// 把 session 侧的警告重新拉进视图。任何重建/重载 registry 的路径都要过这一步，
    /// 否则状态栏徽标会停留在上一次的列表上（导入、重新载入以前就会丢）。
    fn sync_session_warnings(&mut self) {
        self.warnings = self
            .session
            .as_ref()
            .map(|session| session.warnings().to_vec())
            .unwrap_or_default();
    }

    fn reload_action(&mut self, cx: &mut Context<Self>) {
        if self.guard_paper_queue(cx) || self.guard_preference_write(cx) {
            return;
        }
        if self.guard_active_experiment("重新载入") {
            cx.notify();
            return;
        }
        if self.guard_dirty_writing("重新载入") {
            cx.notify();
            return;
        }
        if self.guard_dirty_inspector("重新载入") {
            cx.notify();
            return;
        }
        if self.guard_dirty_canvas_note("重新载入") {
            cx.notify();
            return;
        }
        self.discard_inspector_edit();
        let result = self.session.as_mut().map(|session| session.reload());
        match result {
            Some(Ok(())) => {
                self.sync_canvas_positions();
                self.sync_session_warnings();
                self.experiment_generation = self.experiment_generation.wrapping_add(1);
                self.experiment_ui = ExperimentUiState::default();
                self.refresh_experiment_config(cx);
                self.refresh_experiment_runs(cx);
                self.status = Status {
                    tone: Tone::Info,
                    message: "已从 SQLite 重新载入".to_string(),
                };
                self.sanitize_selection(cx);
                self.refresh_tree(cx);
            }
            Some(Err(error)) => {
                self.status = Status {
                    tone: Tone::Error,
                    message: error.to_string(),
                };
            }
            None => {}
        }
        cx.notify();
    }

    fn delete_region_action(&mut self, cx: &mut Context<Self>) {
        if self.guard_paper_queue(cx) {
            return;
        }
        if self.guard_dirty_canvas_note("删除区域") {
            cx.notify();
            return;
        }
        if self.guard_dirty_inspector("删除区域") {
            cx.notify();
            return;
        }
        self.discard_inspector_edit();
        let Some(region_id) = self.selected_region.clone() else {
            return;
        };
        let result = self
            .session
            .as_mut()
            .map(|session| session.remove_region(&region_id));
        match result {
            Some(Ok(state)) => {
                self.selected_region = None;
                self.selected_link = None;
                self.selected_frame_link = None;
                self.status = Status {
                    tone: Tone::Success,
                    message: format!("已删除区域（可撤销）· revision {}", state.registry_revision),
                };
                self.sanitize_selection(cx);
            }
            Some(Err(error)) => {
                self.status = Status {
                    tone: Tone::Error,
                    message: error.to_string(),
                };
            }
            None => {}
        }
        cx.notify();
    }

    fn disconnect_link_action(&mut self, id: String, cx: &mut Context<Self>) {
        if self.guard_paper_queue(cx) {
            return;
        }
        if self.guard_dirty_canvas_note("断开关联") {
            cx.notify();
            return;
        }
        if self.guard_dirty_inspector("断开关联") {
            cx.notify();
            return;
        }
        self.discard_inspector_edit();
        let result = self
            .session
            .as_mut()
            .map(|session| session.remove_link(&id));
        match result {
            Some(Ok(state)) => {
                if self.selected_link.as_deref() == Some(id.as_str()) {
                    self.selected_link = None;
                }
                self.status = Status {
                    tone: Tone::Success,
                    message: format!("已断开关联（可撤销）· revision {}", state.registry_revision),
                };
                self.sanitize_selection(cx);
            }
            Some(Err(error)) => {
                self.status = Status {
                    tone: Tone::Error,
                    message: error.to_string(),
                };
            }
            None => {}
        }
        cx.notify();
    }

    fn render_top_bar(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        if self.uses_desk_bar() {
            if let Some(pair) = &self.reading_pair {
                return self.render_pair_bar(pair, window.viewport_size().width, cx);
            }
            return self.render_desk_bar(window.viewport_size().width, cx);
        }
        let project_name = self
            .session
            .as_ref()
            .and_then(|session| session.root().file_name())
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_else(|| "Heron".to_string());
        div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .h(px(46.))
            .w_full()
            .flex_none()
            .px_4()
            .bg(rgb(PANEL))
            .border_b_1()
            .border_color(rgba(design::tokens::BORDER_RGBA))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .min_w(px(0.))
                    .overflow_hidden()
                    .child(
                        div()
                            .text_size(px(design::tokens::TITLE))
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(rgb(TEXT))
                            .child(self.research_project_title()),
                    )
                    .child(
                        div()
                            .min_w(px(0.))
                            .truncate()
                            .text_size(px(design::tokens::CAPTION))
                            .text_color(rgb(MUTED))
                            .child(project_name),
                    ),
            )
            .when(self.custom_title_bar(), |bar| {
                bar.child(chrome::drag_region("window-drag"))
            })
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_1()
                    .flex_none()
                    .when(self.center_view == CenterView::Document, |bar| {
                        bar.children(self.render_draft_switch(cx))
                    })
                    .child(toolbar_button(
                        "项目",
                        "btn-open-project",
                        Self::open_project_action,
                        cx,
                    ))
                    .child(view_tab_button(
                        "文档",
                        "btn-view-document",
                        CenterView::Document,
                        self.center_view,
                        cx,
                    ))
                    .child(view_tab_button(
                        "算法",
                        "btn-view-algorithms",
                        CenterView::Algorithms,
                        self.center_view,
                        cx,
                    ))
                    .child(view_tab_button(
                        "快照",
                        "btn-view-snapshots",
                        CenterView::Snapshots,
                        self.center_view,
                        cx,
                    ))
                    .child(view_tab_button(
                        "写作",
                        "btn-view-writing",
                        CenterView::Writing,
                        self.center_view,
                        cx,
                    ))
                    .child(view_tab_button(
                        "实验",
                        "btn-view-experiments",
                        CenterView::Experiments,
                        self.center_view,
                        cx,
                    ))
                    .child(toolbar_button("MCP", "btn-mcp", Self::toggle_mcp_dock, cx))
                    .child(view_tab_button(
                        "设置",
                        "btn-view-settings",
                        CenterView::Settings,
                        self.center_view,
                        cx,
                    ))
                    .child(toolbar_button(
                        "打开",
                        "btn-quick-open",
                        Self::open_quick_open_action,
                        cx,
                    ))
                    .child(toolbar_button(
                        "搜索",
                        "btn-search",
                        Self::open_content_search_action,
                        cx,
                    ))
                    .child(window_toolbar_button(
                        "撤销",
                        "btn-undo",
                        Self::undo_toolbar,
                        cx,
                    ))
                    .child(window_toolbar_button(
                        "重做",
                        "btn-redo",
                        Self::redo_toolbar,
                        cx,
                    ))
                    .child(toolbar_button(
                        "导入 YAML",
                        "btn-import",
                        Self::import_action,
                        cx,
                    ))
                    .child(toolbar_button(
                        "导出 YAML",
                        "btn-export",
                        Self::export_action,
                        cx,
                    ))
                    .child(toolbar_button(
                        "刷新",
                        "btn-reload",
                        Self::reload_action,
                        cx,
                    )),
            )
            .when(self.custom_title_bar(), |bar| {
                bar.child(chrome::window_controls())
            })
            .into_any_element()
    }

    fn region_context_focus(&mut self, id: &str, cx: &mut Context<Self>) -> FocusHandle {
        if let Some((current, focus)) = &self.sidebar.selected_region_focus {
            if current == id {
                return focus.clone();
            }
        }
        let focus = cx.focus_handle().tab_stop(true);
        self.sidebar.selected_region_focus = Some((id.to_owned(), focus.clone()));
        focus
    }

    fn region_context_items(&self, id: &str) -> Vec<sidebar::ContextMenuItem> {
        let Some(region) = self.session.as_ref().and_then(|session| {
            session
                .registry()
                .file
                .regions
                .iter()
                .find(|region| region.id == id)
        }) else {
            return Vec::new();
        };
        let label = if region.label.trim().is_empty() {
            region.id.clone()
        } else {
            region.label.clone()
        };
        let edit_id = id.to_owned();
        let select_id = id.to_owned();
        let duplicate_id = id.to_owned();
        let delete_id = id.to_owned();
        let copy_id = id.to_owned();
        let copy_label = label.clone();
        vec![
            sidebar::ContextMenuItem::action("编辑区域信息", move |app, window, cx| {
                let exists = app.session.as_ref().is_some_and(|session| {
                    session
                        .registry()
                        .file
                        .regions
                        .iter()
                        .any(|region| region.id == edit_id)
                });
                if !exists {
                    return;
                }
                if app.selected_region.as_deref() != Some(edit_id.as_str())
                    && !app.select_region_in_memory(&edit_id, cx)
                {
                    return;
                }
                if app
                    .reading_pair
                    .as_ref()
                    .is_some_and(|pair| !pair.inspector_visible())
                {
                    app.toggle_pair_inspector(window, cx);
                }
                if !app
                    .reading_pair
                    .as_ref()
                    .is_some_and(|pair| pair.inspector_visible())
                {
                    return;
                }
                app.start_region_edit(edit_id.clone(), window, cx);
            }),
            sidebar::ContextMenuItem::action("选择区域", move |app, _, cx| {
                let exists = app.session.as_ref().is_some_and(|session| {
                    session
                        .registry()
                        .file
                        .regions
                        .iter()
                        .any(|region| region.id == select_id)
                });
                if !exists {
                    return;
                }
                if app.select_region_in_memory(&select_id, cx) {
                    cx.notify();
                }
            }),
            sidebar::ContextMenuItem::action("新增区域副本", move |app, _, cx| {
                let exists = app.session.as_ref().is_some_and(|session| {
                    session
                        .registry()
                        .file
                        .regions
                        .iter()
                        .any(|region| region.id == duplicate_id)
                });
                if exists {
                    app.duplicate_region_action(duplicate_id.clone(), cx);
                }
            }),
            sidebar::ContextMenuItem::action("复制区域名称", move |app, _, cx| {
                let exists = app.session.as_ref().is_some_and(|session| {
                    session
                        .registry()
                        .file
                        .regions
                        .iter()
                        .any(|region| region.id == copy_id)
                });
                if !exists {
                    return;
                }
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy_label.clone()));
                app.status = Status {
                    tone: Tone::Success,
                    message: format!("已复制区域名称 · {copy_label}"),
                };
                cx.notify();
            }),
            sidebar::ContextMenuItem::dangerous("删除区域", move |app, window, cx| {
                let exists = app.session.as_ref().is_some_and(|session| {
                    session
                        .registry()
                        .file
                        .regions
                        .iter()
                        .any(|region| region.id == delete_id)
                });
                if !exists {
                    return;
                }
                if app.selected_region.as_deref() == Some(delete_id.as_str()) {
                    app.delete_region_action(cx);
                    window.focus(&app.root_focus, cx);
                }
            }),
        ]
    }

    fn render_sidebar(&self, width: Pixels, cx: &mut Context<Self>) -> AnyElement {
        let region_count = self
            .session
            .as_ref()
            .map(|session| session.registry().file.regions.len())
            .unwrap_or(0);
        let region_processor = cx.processor(|this, range: Range<usize>, _window, cx| {
            let mut items: Vec<AnyElement> = Vec::new();
            let Some(regions) = this
                .session
                .as_ref()
                .map(|session| session.registry().file.regions.as_slice())
            else {
                return items;
            };
            for index in range {
                let Some(region) = regions.get(index) else {
                    continue;
                };
                let selected = this.selected_region.as_deref() == Some(region.id.as_str());
                let selected_focus = this
                    .sidebar
                    .selected_region_focus
                    .as_ref()
                    .filter(|(current, _)| current == &region.id)
                    .map(|(_, focus)| focus.clone());
                let id = region.id.clone();
                let click_id = id.clone();
                let selector_id = id.clone();
                let listener = cx.listener(move |this, _: &gpui::ClickEvent, _, cx| {
                    this.select_region(&click_id, cx);
                    if this.selected_region.as_deref() == Some(click_id.as_str()) {
                        this.region_context_focus(&click_id, cx);
                    }
                    cx.notify();
                });
                let context_id = id.clone();
                let tone = region.color.unwrap_or(0) as usize % PALETTE.len();
                let row = div()
                    .id(("region-row", index))
                    .debug_selector(move || format!("region-{selector_id}"))
                    .role(gpui::Role::Button)
                    .aria_label(region.label.clone())
                    .aria_selected(selected)
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .h(px(design::tokens::ROW))
                    .w_full()
                    .px_2()
                    .cursor_pointer()
                    .bg(rgb(if selected { ACCENT_SOFT } else { SIDEBAR }))
                    .hover(|style| style.bg(rgba(design::tokens::HOVER_RGBA)))
                    .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                        window.prevent_default()
                    })
                    .on_mouse_down(
                        gpui::MouseButton::Right,
                        cx.listener(move |app, event: &gpui::MouseDownEvent, window, cx| {
                            let valid = app
                                .session
                                .as_ref()
                                .and_then(|session| session.registry().file.regions.get(index))
                                .is_some_and(|region| region.id == context_id);
                            if !valid {
                                return;
                            }
                            window.prevent_default();
                            cx.stop_propagation();
                            let same = app.selected_region.as_deref() == Some(context_id.as_str())
                                && app.selected_link.is_none();
                            if !same && !app.select_region_in_memory(&context_id, cx) {
                                return;
                            }
                            let focus = app.region_context_focus(&context_id, cx);
                            let items = app.region_context_items(&context_id);
                            app.open_sidebar_context_menu(event.position, focus, items, window, cx);
                        }),
                    )
                    .child(
                        div()
                            .w(px(8.))
                            .h(px(8.))
                            .flex_none()
                            .rounded_full()
                            .bg(rgb(PALETTE[tone])),
                    )
                    .child(
                        div()
                            .flex_1()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .truncate()
                            .text_size(px(design::tokens::BODY))
                            .when(selected, |label| {
                                label.font_weight(gpui::FontWeight::SEMIBOLD)
                            })
                            .text_color(rgb(if selected { ACCENT } else { TEXT }))
                            .child(region.label.clone()),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(design::tokens::CAPTION))
                            .text_color(rgb(design::tokens::MUTED))
                            .child(kind_label(region.kind)),
                    );
                let mut action = design::controls::press_button(row, listener);
                if selected {
                    if let Some(focus) = selected_focus {
                        action = action
                            .with_focus_handle(focus)
                            .with_press_key(("region-row-press", index).into());
                    }
                }
                items.push(action.into_any_element());
            }
            items
        });

        let active_mode = self.code_outline.sidebar_mode;
        let paper_label = self.paper_index_label();
        let compact = paper_label.is_some() && width < px(248.);
        let meta = || {
            if active_mode == SidebarMode::Outline {
                self.code_outline
                    .effective_report()
                    .map(|report| format!("{} 个声明", report.symbols.len()))
                    .unwrap_or_else(|| {
                        if self.code_outline.loading {
                            "索引中".to_string()
                        } else {
                            String::new()
                        }
                    })
            } else {
                self.tree.meta()
            }
        };
        let mut sidebar = div()
            .debug_selector(|| "sidebar".into())
            .relative()
            .w(width)
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .bg(rgb(SIDEBAR))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(design::tokens::GRID))
                    .h(px(design::tokens::ROW))
                    .px(px(design::tokens::GRID))
                    .flex_none()
                    .border_b_1()
                    .border_color(rgba(design::tokens::BORDER_RGBA))
                    .child(sidebar_mode_button(
                        "文件",
                        "btn-sidebar-files",
                        SidebarMode::Files,
                        active_mode,
                        compact,
                        cx,
                    ))
                    .child(sidebar_mode_button(
                        "代码结构",
                        "btn-sidebar-outline",
                        SidebarMode::Outline,
                        active_mode,
                        compact,
                        cx,
                    ))
                    .when_some(paper_label, |bar, label| {
                        bar.child(sidebar_mode_button(
                            label,
                            "btn-sidebar-paper",
                            SidebarMode::Paper,
                            active_mode,
                            compact,
                            cx,
                        ))
                    })
                    .when(active_mode != SidebarMode::Paper && !compact, |bar| {
                        bar.child(
                            div()
                                .ml_auto()
                                .min_w(px(0.))
                                .truncate()
                                .text_size(px(design::tokens::CAPTION))
                                .font_features(self.numerals.features())
                                .text_color(rgb(design::tokens::MUTED))
                                .child(meta()),
                        )
                    })
                    .when(active_mode == SidebarMode::Files, |bar| {
                        bar.child(
                            div()
                                .flex_none()
                                .when(compact, |item| item.ml_auto())
                                .child(self.tree_refresh_button(cx)),
                        )
                    }),
            );
        if active_mode == SidebarMode::Paper {
            sidebar = sidebar.child(self.render_paper_index(cx));
        } else if active_mode == SidebarMode::Outline {
            sidebar = sidebar.child(self.render_code_outline(cx));
        } else if !self.show_desk_context() {
            sidebar = sidebar.child(self.render_file_tree(cx));
        } else {
            sidebar = sidebar
                .child(
                    div()
                        .relative()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_h(px(sidebar::TREE_MIN))
                        .child(self.render_file_tree(cx))
                        .child(self.sidebar_handle(sidebar::Edge::Regions, cx)),
                )
                .child(
                    div()
                        .flex_none()
                        .h(px(design::tokens::ROW))
                        .px(px(design::tokens::SECTION_GAP))
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .border_b_1()
                        .border_color(rgba(design::tokens::BORDER_RGBA))
                        .text_size(px(design::tokens::CAPTION))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(rgb(design::tokens::MUTED))
                        .child("区域")
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_2()
                                .child(
                                    design::controls::press_button(
                                        div()
                                            .id("btn-canvas-mode")
                                            .debug_selector(|| "btn-canvas-mode".to_string())
                                            .role(gpui::Role::Button)
                                            .aria_label("切换画布")
                                            .aria_selected(self.canvas.active)
                                            .px_2()
                                            .h(px(design::tokens::ROW_COMPACT))
                                            .flex()
                                            .items_center()
                                            .rounded(px(design::tokens::CONTROL_RADIUS))
                                            .bg(rgb(if self.canvas.active {
                                                ACCENT
                                            } else {
                                                ACCENT_SOFT
                                            }))
                                            .text_color(rgb(if self.canvas.active {
                                                PANEL
                                            } else {
                                                ACCENT
                                            }))
                                            .cursor_pointer()
                                            .hover(|style| style.opacity(0.86))
                                            .on_mouse_down(
                                                gpui::MouseButton::Left,
                                                |_, window, _| window.prevent_default(),
                                            )
                                            .child("画布"),
                                        cx.listener(|this, _: &gpui::ClickEvent, _, cx| {
                                            this.toggle_canvas_mode_action(cx);
                                        }),
                                    )
                                    .into_any_element(),
                                )
                                .child(
                                    div()
                                        .font_features(self.numerals.features())
                                        .child(format!("{region_count} 个")),
                                ),
                        ),
                )
                .child(
                    div()
                        .debug_selector(|| "sidebar-regions".into())
                        .min_h(px(sidebar::REGIONS_MIN))
                        .h(self.sidebar_regions_height())
                        .w_full()
                        .children({
                            let mut items: Vec<AnyElement> = Vec::new();
                            if region_count == 0 {
                                items.push(design::controls::empty_state(
                                    "region-empty",
                                    "还没有区域",
                                    Some("在论文或源码上拖框，松手后选「保留为块」"),
                                ));
                            } else {
                                items.push(
                                    uniform_list("region-list", region_count, region_processor)
                                        .size_full()
                                        .into_any_element(),
                                );
                            }
                            items
                        }),
                );
        }
        sidebar
            .child(self.sidebar_handle(sidebar::Edge::Width, cx))
            .child(self.sidebar_capture(cx))
            .into_any_element()
    }

    fn render_center(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(document) = &self.document else {
            return div()
                .flex_1()
                .min_w(px(0.))
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(rgb(PANEL))
                .text_size(px(13.))
                .text_color(rgb(MUTED))
                .child(if self.session.is_some() {
                    "从左侧选择一个文件开始阅读"
                } else {
                    "打开一个 Heron 项目以开始阅读"
                })
                .into_any_element();
        };
        let paired = self.reading_pair.is_some();
        let editing = self.editing && self.editor.is_some() && !paired;
        let show_header = !paired && !self.standalone_pdf();
        let header_meta = if !show_header {
            String::new()
        } else if editing {
            let editor = self.editor.as_ref().unwrap();
            let cursor = cursor_position_for(editor, self.editor_anchor);
            format!(
                "第 {} 行，第 {} 列{} · {} · {}{}",
                cursor.line + 1,
                cursor.column + 1,
                self.component_selection_chars()
                    .map(|count| format!(" · 已选 {count} 字"))
                    .unwrap_or_default(),
                editor.encoding().name(),
                if editor.dirty() {
                    "未保存"
                } else if self.editor_error.is_some() {
                    "待核对"
                } else {
                    "已保存"
                },
                if editor.is_group_active() {
                    " · 输入中"
                } else {
                    ""
                }
            )
        } else if document.is_pdf {
            if let Some(pdf) = &document.pdf {
                format!(
                    "PDF · 第 {} / {} 页 · {} 字节",
                    pdf.current_page + 1,
                    pdf.document.page_count(),
                    document.bytes
                )
            } else {
                "PDF".to_string()
            }
        } else if document.error.is_some() {
            "无法打开".to_string()
        } else {
            document.reading_meta()
        };
        let body: AnyElement = if self.canvas.active && !editing && document.error.is_none() {
            self.render_canvas(window, cx)
        } else if document.is_pdf {
            self.render_pdf_document(cx)
        } else if let Some(error) = &document.error {
            div()
                .flex_1()
                .w_full()
                .flex()
                .items_center()
                .justify_center()
                .p_6()
                .text_size(px(12.))
                .text_color(rgb(ERROR))
                .child(error.clone())
                .into_any_element()
        } else if editing {
            self.render_editor(cx)
        } else if document.markdown.is_some() {
            self.render_markdown_document()
        } else {
            let count = document.lines.len();
            let processor = cx.processor(|this, range: Range<usize>, _window, _cx| {
                let mut items: Vec<AnyElement> = Vec::new();
                let Some(document) = &this.document else {
                    return items;
                };
                for index in range {
                    let number = index + 1;
                    let line = document.lines.get(index).cloned().unwrap_or_default();
                    items.push(
                        div()
                            .id(("doc-line", index))
                            .flex()
                            .flex_row()
                            .items_center()
                            .h(px(tokens::CODE_LINE))
                            .w_full()
                            .bg(rgb(this.preview_line_color(number)))
                            .child(
                                div()
                                    .w(px(52.))
                                    .h_full()
                                    .flex_none()
                                    .flex()
                                    .items_center()
                                    .justify_end()
                                    .pr_3()
                                    .text_size(px(design::tokens::CAPTION))
                                    .font_features(this.numerals.features())
                                    .text_color(rgb(design::tokens::MUTED))
                                    .child(number.to_string()),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .pr_4()
                                    .font_family(code_font())
                                    .text_size(px(tokens::CODE))
                                    .text_color(rgb(TEXT))
                                    .child(line),
                            )
                            .into_any_element(),
                    );
                }
                items
            });
            div()
                .flex_1()
                .min_h(px(0.))
                .w_full()
                .border_t_1()
                .border_color(rgba(design::tokens::BORDER_RGBA))
                .child(
                    uniform_list("doc-lines", count, processor)
                        .track_scroll(&self.document_scroll)
                        .size_full(),
                )
                .into_any_element()
        };
        div()
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .flex()
            .flex_col()
            .bg(rgb(PANEL))
            .children(show_header.then(|| {
                div()
                    .flex_none()
                    .h(px(36.))
                    .px_4()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .border_b_1()
                    .border_color(rgba(design::tokens::BORDER_RGBA))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .truncate()
                            .text_size(px(12.))
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(rgb(TEXT))
                            .child(document.path.clone()),
                    )
                    .children(self.render_close_draft(cx))
                    .child(if !document.is_pdf && document.error.is_none() {
                        let mut controls =
                            div().min_w(px(0.)).flex().flex_row().items_center().gap_1();
                        if editing {
                            let revert = self.render_file_revert(cx);
                            let width = if revert.is_some() { 140. } else { 96. };
                            let actions = div()
                                .flex()
                                .flex_none()
                                .gap_1()
                                .children(revert)
                                .child(window_toolbar_button(
                                    "保存",
                                    "btn-save",
                                    Self::save_editor_action,
                                    cx,
                                ))
                                .child(window_toolbar_button(
                                    "完成",
                                    "btn-stop-edit",
                                    Self::stop_editing_action,
                                    cx,
                                ));
                            controls = controls.min_w(px(width)).child(actions);
                        } else {
                            controls = controls.min_w(px(44.));
                            controls = controls.child(div().flex().flex_none().child(
                                window_toolbar_button(
                                    "编辑",
                                    "btn-edit",
                                    Self::start_editing_action,
                                    cx,
                                ),
                            ));
                        }
                        controls = controls.child(
                            div()
                                .debug_selector(|| "document-meta".to_string())
                                .min_w(px(0.))
                                .truncate()
                                .text_size(px(design::tokens::CAPTION))
                                .font_features(self.numerals.features())
                                .text_color(rgb(MUTED))
                                .child(header_meta),
                        );
                        controls.into_any_element()
                    } else {
                        div()
                            .min_w(px(0.))
                            .truncate()
                            .text_size(px(design::tokens::CAPTION))
                            .font_features(self.numerals.features())
                            .text_color(rgb(MUTED))
                            .child(header_meta)
                            .into_any_element()
                    })
            }))
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.))
                    .w_full()
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .child(body),
            )
            .into_any_element()
    }

    fn render_markdown_document(&self) -> AnyElement {
        let Some(document) = &self.document else {
            return div().into_any_element();
        };
        let Some(model) = document.markdown.as_ref().map(Arc::clone) else {
            return div().into_any_element();
        };
        let line_ranges = document.markdown_line_ranges.clone();
        let highlight = self.highlight;
        let list_state = self.markdown_list.clone();
        let items = list(list_state, move |index, window, _cx| {
            let Some(block) = model.blocks().get(index) else {
                return div().into_any_element();
            };
            let (start_line, end_line) = line_ranges.get(index).copied().unwrap_or((0, 0));
            let highlighted =
                highlight.is_some_and(|(start, end)| start_line <= end && end_line >= start);
            crate::markdown_view::render_block(block, index, highlighted, window)
        });
        div()
            .debug_selector(|| "markdown-view".to_string())
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .border_t_1()
            .border_color(rgba(design::tokens::BORDER_RGBA))
            .child(items.size_full())
            .into_any_element()
    }

    fn render_editor(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(editor) = self.editor.as_ref() else {
            return div()
                .flex_1()
                .w_full()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(tokens::CAPTION))
                .text_color(rgb(tokens::DANGER))
                .child("编辑器尚未初始化")
                .into_any_element();
        };
        let line_count = editor.len_lines().max(1);
        let scroll_entity = cx.entity();
        let mut container = div()
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .flex()
            .flex_col()
            .bg(rgb(PANEL));
        if self.editor_error.is_some() || self.confirming_file_reload() {
            let (selector, message, background, border, color) = match &self.editor_error {
                Some(error) => ("editor-error", error.clone(), 0xFFF7F7, 0xF0D0D0, ERROR),
                None => (
                    "editor-revert",
                    "放弃当前文件的修改，重新载入磁盘内容？".to_string(),
                    BG,
                    BORDER,
                    TEXT,
                ),
            };
            container = container.child(
                div()
                    .flex_none()
                    .px_3()
                    .py_2()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .bg(rgb(background))
                    .border_b_1()
                    .border_color(rgb(border))
                    .child(
                        div()
                            .debug_selector(move || selector.to_string())
                            .flex_1()
                            .min_w(px(0.))
                            .truncate()
                            .text_size(px(design::tokens::CAPTION))
                            .text_color(rgb(color))
                            .child(message),
                    )
                    .child(self.file_reload_controls(cx)),
            );
        }
        if let Some(component) = &self.component {
            return container.child(component.view(cx)).into_any_element();
        }
        container
            .child(
                div()
                    .id("editor-scroll")
                    .debug_selector(|| "editor-scroll".to_string())
                    .flex_1()
                    .min_h(px(0.))
                    .w_full()
                    .track_focus(&self.editor_focus)
                    .track_scroll(&self.editor_scroll)
                    .overflow_y_scroll()
                    .cursor(gpui::CursorStyle::IBeam)
                    .font_family(code_font())
                    .text_size(px(tokens::CODE))
                    .text_color(rgb(TEXT))
                    .line_height(px(tokens::CODE_LINE))
                    .on_key_down(cx.listener(Self::on_editor_key_down))
                    .on_scroll(move |_, _, app| {
                        scroll_entity.update(app, |this, cx| {
                            this.editor_scroll_offset = -this.editor_scroll.offset().y;
                            cx.notify();
                        });
                    })
                    .on_mouse_down(
                        gpui::MouseButton::Left,
                        cx.listener(Self::on_editor_mouse_down),
                    )
                    .on_mouse_down(
                        gpui::MouseButton::Right,
                        cx.listener(Self::source_context_actions),
                    )
                    .on_mouse_move(cx.listener(Self::on_editor_mouse_move))
                    .on_mouse_up(
                        gpui::MouseButton::Left,
                        cx.listener(Self::on_editor_mouse_up),
                    )
                    .on_mouse_up_out(
                        gpui::MouseButton::Left,
                        cx.listener(Self::on_editor_mouse_up),
                    )
                    .child(EditorTextElement {
                        app: cx.entity(),
                        line_count,
                    }),
            )
            .into_any_element()
    }

    fn render_pdf_document(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(document) = &self.document else {
            return div().into_any_element();
        };
        if let Some(error) = &document.error {
            return self.render_pdf_error(error, None, cx);
        }
        let Some(pdf) = &document.pdf else {
            return div()
                .flex_1()
                .w_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(rgb(design::tokens::BG))
                .child(Self::pdf_loading("正在后台解析 PDF…"))
                .into_any_element();
        };
        let current_page = pdf.current_page;
        let page_content = if let Some(image) = pdf.pages.get(&current_page) {
            let framed = pdf.linked_page == Some(current_page)
                && self
                    .page_frames()
                    .any(|(_, id, _)| self.selected_region.as_deref() == Some(id));
            let highlights = pdf
                .highlights
                .iter()
                .filter(|_| !framed)
                .enumerate()
                .map(|(index, rect)| {
                    let x = rect.x.clamp(0., 0.999);
                    let y = rect.y.clamp(0., 0.999);
                    let width = rect.width.max(0.001).min(1. - x);
                    let height = rect.height.max(0.001).min(1. - y);
                    div()
                        .absolute()
                        .left(relative(x))
                        .top(relative(y))
                        .w(relative(width))
                        .h(relative(height))
                        .bg(rgba(0xF59E0B55))
                        .border_1()
                        .border_color(rgb(0xD97706))
                        .debug_selector(move || format!("pdf-highlight-{index}"))
                        .into_any_element()
                })
                .collect::<Vec<_>>();
            let dimensions = pdf.document.pages()[current_page];
            let page = div()
                .relative()
                .flex_none()
                .w_full()
                .aspect_ratio(dimensions.width / dimensions.height)
                .bg(rgb(PANEL))
                .debug_selector(|| "pdf-page".to_string())
                .child(
                    img(image.clone())
                        .absolute()
                        .left(px(0.))
                        .top(px(0.))
                        .size_full()
                        .object_fit(gpui::ObjectFit::Fill),
                )
                .children(highlights)
                .child(self.pdf_annotation_layer(cx))
                .when(self.reading_pair.is_none(), |page| {
                    page.child(self.paper_sticky_probe(cx))
                });
            let page = self.interactive_paper_page(page, cx);
            self.selectable_pdf_page(page, cx).into_any_element()
        } else {
            let dimensions = pdf.document.pages()[current_page];
            div()
                .debug_selector(|| "pdf-page-placeholder".into())
                .flex_none()
                .w_full()
                .aspect_ratio(dimensions.width / dimensions.height)
                .into_any_element()
        };
        div()
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .flex()
            .flex_col()
            .bg(rgb(0xF8FAFC))
            .children(
                pdf.error
                    .as_deref()
                    .zip(pdf.failed_page_request())
                    .map(|(error, request)| self.render_pdf_error(error, Some(request), cx)),
            )
            .child(self.reading_pdf_viewport(pdf, page_content, cx))
            .into_any_element()
    }

    fn pdf_excerpt_available(&self) -> bool {
        self.excerpt.as_ref().is_some_and(|excerpt| {
            self.inspector_links().paper_source.as_ref() == Some(&excerpt.path)
        })
    }

    fn inspector_links(&self) -> Ref<'_, InspectorLinkCache> {
        let paper = self
            .document
            .as_ref()
            .filter(|_| self.standalone_pdf())
            .map(|doc| doc.path.as_str());
        let paper_link = paper.and(self.selected_link.as_deref());
        let (generation, revision) = self
            .session
            .as_ref()
            .map(|session| (session.generation(), session.state().registry_revision))
            .unwrap_or((0, 0));
        {
            let cache = self.inspector_links.borrow();
            if cache.generation == generation
                && cache.revision == revision
                && cache.paper_path.as_deref() == paper
                && cache.paper_link.as_deref() == paper_link
                && cache.selected_region == self.selected_region
            {
                return cache;
            }
        }
        let mut cache = self.inspector_links.borrow_mut();
        cache.generation = generation;
        cache.revision = revision;
        cache.selected_region = self.selected_region.clone();
        cache.paper_path = paper.map(str::to_owned);
        cache.paper_link = paper_link.map(str::to_owned);
        cache.paper_source = paper.and_then(|path| {
            self.excerpt_link()
                .filter(|link| link.theory.path == path)
                .map(|link| link.code.path.clone())
        });
        cache.region_count = 0;
        cache.link_count = 0;
        cache.links.clear();
        cache.total = 0;
        if let Some(session) = &self.session {
            let file = &session.registry().file;
            let mut selected = self.selected_region.as_ref();
            if let Some(path) = paper {
                selected = None;
                for region in file
                    .regions
                    .iter()
                    .filter(|region| region.theory.path == path)
                {
                    cache.region_count += 1;
                    if self.selected_region.as_ref() == Some(&region.id) {
                        selected = Some(&region.id);
                    }
                }
            } else {
                cache.region_count = file.regions.len();
            }
            if selected.is_none() && paper.is_none() {
                cache.link_count = file.links.len();
                cache.total = file.links.len();
                cache.links.extend(file.links.iter().take(30).cloned());
            } else {
                for link in &file.links {
                    if paper.is_some_and(|path| link.theory.path != path) {
                        continue;
                    }
                    cache.link_count += 1;
                    if selected.is_some_and(|id| link.region_id.as_ref() != Some(id)) {
                        continue;
                    }
                    cache.total += 1;
                    if cache.links.len() < 30 {
                        cache.links.push(link.clone());
                    }
                }
            }
        }
        drop(cache);
        self.inspector_links.borrow()
    }

    fn document_inspector_width(&self) -> Pixels {
        px(if self.standalone_pdf() {
            design::tokens::INSPECTOR_WIDTH
        } else {
            INSPECTOR_WIDTH
        })
    }

    fn show_document_inspector(&self, viewport: Pixels) -> bool {
        if self.standalone_pdf() {
            return self.pdf_context_visible(viewport);
        }
        self.show_desk_context() && (!self.mcp_ui.open || viewport >= px(1280.))
    }

    fn render_inspector(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(session) = &self.session else {
            return div().into_any_element();
        };
        let file = &session.registry().file;
        let inspector_links = self.inspector_links();
        let links = inspector_links.links.as_slice();
        let visible_link_total = inspector_links.total;
        let selected_region = self
            .selected_region
            .as_ref()
            .and_then(|id| file.regions.iter().find(|region| &region.id == id))
            .filter(|region| {
                inspector_links
                    .paper_path
                    .as_ref()
                    .is_none_or(|path| &region.theory.path == path)
            });
        let total_links = inspector_links.link_count;
        let mut children: Vec<AnyElement> = Vec::new();
        children.push(
            div()
                .flex_none()
                .h(px(36.))
                .px_4()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .border_b_1()
                .border_color(rgba(design::tokens::BORDER_RGBA))
                .child(
                    div()
                        .text_size(px(design::tokens::BODY))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(rgb(TEXT))
                        .child("对照"),
                )
                .when(
                    !self.standalone_pdf() && self.can_pair_source() && self.excerpt.is_some(),
                    |header| {
                        header.child(window_toolbar_button(
                            "并排编辑",
                            "desk-edit-source",
                            Self::edit_linked_source,
                            cx,
                        ))
                    },
                )
                .child(
                    div()
                        .min_w(px(0.))
                        .truncate()
                        .text_size(px(design::tokens::CAPTION))
                        .font_features(self.numerals.features())
                        .text_color(rgb(design::tokens::MUTED))
                        .child(format!(
                            "{} 区域 · {} 关联",
                            inspector_links.region_count, total_links
                        )),
                )
                .into_any_element(),
        );

        if let Some(region) = selected_region {
            if self.inspector_region_is_editing(&region.id) {
                children.push(self.render_region_edit(region, cx));
            } else {
                let tone = region.color.unwrap_or(0) as usize % PALETTE.len();
                let edit_id = region.id.clone();
                let duplicate_id = region.id.clone();
                children.push(
                    div()
                        .flex_none()
                        .p_3()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .border_b_1()
                        .border_color(rgba(design::tokens::BORDER_RGBA))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .w(px(8.))
                                        .h(px(8.))
                                        .rounded_full()
                                        .bg(rgb(PALETTE[tone])),
                                )
                                .child(
                                    div()
                                        .debug_selector(|| "region-label".to_string())
                                        .min_w(px(0.))
                                        .truncate()
                                        .text_size(px(design::tokens::BODY))
                                        .font_weight(gpui::FontWeight::BOLD)
                                        .text_color(rgb(TEXT))
                                        .child(region.label.clone()),
                                )
                                .child(
                                    div()
                                        .flex_none()
                                        .px(px(design::tokens::GRID))
                                        .rounded(px(design::tokens::CONTROL_RADIUS))
                                        .bg(rgb(0xF1F5F9))
                                        .text_size(px(design::tokens::CAPTION))
                                        .line_height(px(20.))
                                        .text_color(rgb(MUTED))
                                        .child(kind_label(region.kind)),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(design::tokens::CAPTION))
                                .text_color(rgb(MUTED))
                                .child(format!("理论：{}", region.theory.path)),
                        )
                        .child(
                            div()
                                .p_2()
                                .rounded(px(design::tokens::CONTROL_RADIUS))
                                .bg(rgb(0xF8FAFC))
                                .border_1()
                                .border_color(rgba(design::tokens::BORDER_RGBA))
                                .text_size(px(11.5))
                                .text_color(rgb(0x374151))
                                .child(format!(
                                    "{} … {}",
                                    truncate_text(&region.theory.start.text, 96),
                                    truncate_text(&region.theory.end.text, 64)
                                )),
                        )
                        .child(if region.summary.is_empty() {
                            div()
                                .text_size(px(design::tokens::CAPTION))
                                .text_color(rgb(design::tokens::MUTED))
                                .child("暂无摘要")
                                .into_any_element()
                        } else {
                            div()
                                .text_size(px(11.5))
                                .text_color(rgb(MUTED))
                                .child(region.summary.clone())
                                .into_any_element()
                        })
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(0.))
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .truncate()
                                        .text_size(px(design::tokens::CAPTION))
                                        .text_color(rgb(design::tokens::MUTED))
                                        .child(format!(
                                            "来源 {} · {}",
                                            source_label(region.source),
                                            review_label(region.review)
                                        )),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .flex_none()
                                        .gap_1()
                                        .child(inspector_secondary_button(
                                            "编辑",
                                            "region-edit",
                                            move |this, window, cx| {
                                                this.start_region_edit(edit_id.clone(), window, cx);
                                            },
                                            cx,
                                        ))
                                        .child(inspector_secondary_button(
                                            "复制",
                                            "region-duplicate",
                                            move |this, _, cx| {
                                                this.duplicate_region_action(
                                                    duplicate_id.clone(),
                                                    cx,
                                                );
                                            },
                                            cx,
                                        ))
                                        .child(inspector_danger_button(
                                            "删除",
                                            "region-delete",
                                            move |this, _, cx| {
                                                this.delete_region_action(cx);
                                            },
                                            cx,
                                        )),
                                ),
                        )
                        .into_any_element(),
                );
            }
        } else {
            children.push(
                div()
                    .flex_none()
                    .p_3()
                    .text_size(px(12.))
                    .text_color(rgb(MUTED))
                    .child("从左侧选择一个区域查看理论片段、源码对照与批注。")
                    .into_any_element(),
            );
        }

        children.push(
            div()
                .flex_none()
                .px_3()
                .py_2()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .border_t_1()
                .border_b_1()
                .border_color(rgba(design::tokens::BORDER_RGBA))
                .text_size(px(design::tokens::CAPTION))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(rgb(design::tokens::MUTED))
                .child("关联与源码")
                .child(
                    div()
                        .font_features(self.numerals.features())
                        .child(format!("{visible_link_total} 条")),
                )
                .into_any_element(),
        );
        for link in links.iter() {
            let selected = self.selected_link.as_deref() == Some(link.id.as_str());
            let link_id = link.id.clone();
            let edit_id = link.id.clone();
            let edit_selector = link.id.clone();
            let disconnect_id = link.id.clone();
            let selector_id = link.id.clone();
            let disconnect_selector = link.id.clone();
            children.push(
                div()
                    .id(format!("link-row-{}", link.id))
                    .debug_selector(move || format!("link-{selector_id}"))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .p_2()
                    .mx_2()
                    .my_1()
                    .rounded(px(design::tokens::CARD_RADIUS))
                    .border_1()
                    .border_color(rgba(design::tokens::BORDER_RGBA))
                    .when(selected, |card| card.border_color(rgb(0xB9CDF7)))
                    .bg(rgb(if selected { ACCENT_SOFT } else { PANEL }))
                    .cursor_pointer()
                    .hover(|style| style.bg(rgb(0xF4F7FC)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.select_link(&link_id, cx);
                        cx.notify();
                    }))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .truncate()
                                    .text_size(px(design::tokens::CAPTION))
                                    .font_features(self.numerals.features())
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(rgb(TEXT))
                                    .child(self.inspector_link_title(link, selected_region)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .flex_none()
                                    .gap_1()
                                    .child(
                                        div()
                                            .id(format!("link-edit-{}", link.id))
                                            .debug_selector(move || {
                                                format!("link-edit-{edit_selector}")
                                            })
                                            .px_2()
                                            .line_height(px(24.))
                                            .rounded(px(design::tokens::CONTROL_RADIUS))
                                            .text_size(px(design::tokens::CAPTION))
                                            .text_color(rgb(ACCENT))
                                            .cursor_pointer()
                                            .hover(|style| style.bg(rgb(ACCENT_SOFT)))
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                cx.stop_propagation();
                                                this.start_link_edit(edit_id.clone(), window, cx);
                                            }))
                                            .child("编辑"),
                                    )
                                    .child(
                                        div()
                                            .id(format!("link-disconnect-{}", link.id))
                                            .debug_selector(move || {
                                                format!("link-disconnect-{disconnect_selector}")
                                            })
                                            .px_2()
                                            .line_height(px(24.))
                                            .rounded(px(design::tokens::CONTROL_RADIUS))
                                            .text_size(px(design::tokens::CAPTION))
                                            .text_color(rgb(ERROR))
                                            .cursor_pointer()
                                            .hover(|style| style.bg(rgb(0xFEE2E2)))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                cx.stop_propagation();
                                                this.disconnect_link_action(
                                                    disconnect_id.clone(),
                                                    cx,
                                                );
                                            }))
                                            .child("断开"),
                                    ),
                            ),
                    )
                    .child(if self.inspector_link_is_editing(&link.id) {
                        self.render_link_edit(link, cx)
                    } else {
                        div()
                            .text_size(px(11.))
                            .text_color(rgb(MUTED))
                            .child(if link.note.is_empty() {
                                truncate_text(&link.theory.quote.text, 110)
                            } else {
                                format!(
                                    "{} · {}",
                                    truncate_text(&link.note, 60),
                                    truncate_text(&link.theory.quote.text, 60)
                                )
                            })
                            .into_any_element()
                    })
                    .into_any_element(),
            );
        }
        if visible_link_total > 30 {
            children.push(
                div()
                    .flex_none()
                    .px_3()
                    .py_1()
                    .text_size(px(design::tokens::CAPTION))
                    .font_features(self.numerals.features())
                    .text_color(rgb(design::tokens::MUTED))
                    .child(format!("还有 {} 条未显示", visible_link_total - 30))
                    .into_any_element(),
            );
        }
        children.push(
            div()
                .flex_none()
                .px_3()
                .py_2()
                .border_t_1()
                .border_color(rgba(design::tokens::BORDER_RGBA))
                .text_size(px(design::tokens::CAPTION))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(rgb(design::tokens::MUTED))
                .child("源码片段")
                .into_any_element(),
        );
        if let Some(excerpt) = self
            .excerpt
            .as_ref()
            .filter(|_| !self.standalone_pdf() || self.pdf_excerpt_available())
        {
            let mut excerpt_children: Vec<AnyElement> = Vec::new();
            excerpt_children.push(
                div()
                    .px_3()
                    .pb_1()
                    .text_size(px(design::tokens::CAPTION))
                    .font_features(self.numerals.features())
                    .text_color(rgb(design::tokens::MUTED))
                    .child(
                        if excerpt.checked_link.is_some() && excerpt.error.is_some() {
                            excerpt.path.clone()
                        } else {
                            format!("{}:{}-{}", excerpt.path, excerpt.start, excerpt.end)
                        },
                    )
                    .into_any_element(),
            );
            if let Some(error) = &excerpt.error {
                excerpt_children.push(
                    div()
                        .debug_selector(|| "excerpt-review".to_string())
                        .px_3()
                        .py_1()
                        .text_size(px(design::tokens::CAPTION))
                        .text_color(rgb(ERROR))
                        .child(error.clone())
                        .into_any_element(),
                );
            }
            for (number, line) in &excerpt.lines {
                excerpt_children.push(
                    div()
                        .when(*number == excerpt.start as usize, |line| {
                            line.debug_selector(|| "excerpt-lines".to_string())
                        })
                        .flex()
                        .flex_row()
                        .items_center()
                        .min_h(px(19.))
                        .child(
                            div()
                                .w(px(42.))
                                .flex_none()
                                .text_size(px(design::tokens::CAPTION))
                                .font_features(self.numerals.features())
                                .text_color(rgb(design::tokens::MUTED))
                                .child(number.to_string()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .font_family(code_font())
                                .text_size(px(11.5))
                                .text_color(rgb(TEXT))
                                .child(line.clone()),
                        )
                        .into_any_element(),
                );
            }
            children.push(
                div()
                    .id("code-excerpt")
                    .flex_1()
                    .min_h(px(80.))
                    .overflow_y_scroll()
                    .bg(rgb(0xF8FAFC))
                    .children(excerpt_children)
                    .into_any_element(),
            );
        } else {
            children.push(
                div()
                    .flex_1()
                    .min_h(px(80.))
                    .p_3()
                    .text_size(px(design::tokens::CAPTION))
                    .text_color(rgb(design::tokens::MUTED))
                    .child("选择一条关联查看对应源码片段。")
                    .into_any_element(),
            );
        }

        div()
            .debug_selector(|| "document-inspector".into())
            .w(self.document_inspector_width())
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .bg(rgb(PANEL))
            .border_l_1()
            .border_color(rgba(design::tokens::BORDER_RGBA))
            .children(children)
            .into_any_element()
    }

    fn render_search_overlay(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.search_open {
            return None;
        }
        let mut mode_buttons: Vec<AnyElement> = Vec::new();
        for (mode, label, selector) in SEARCH_MODES {
            if mode == SearchMode::Associations
                && (self.canvas.active || self.center_view != CenterView::Document)
            {
                continue;
            }
            let selected = self.search_mode == mode;
            let listener = cx.listener(move |this, _, window, cx| {
                this.set_search_mode(mode, cx);
                this.focus_search(window, cx);
                cx.notify();
            });
            mode_buttons.push(
                div()
                    .id(selector)
                    .debug_selector(move || selector.to_string())
                    .px_2()
                    .py(px(design::tokens::GRID))
                    .rounded(px(design::tokens::CONTROL_RADIUS))
                    .cursor_pointer()
                    .bg(rgb(if selected { ACCENT_SOFT } else { PANEL }))
                    .text_size(px(design::tokens::CAPTION))
                    .text_color(rgb(if selected { ACCENT } else { MUTED }))
                    .on_click(listener)
                    .child(label)
                    .into_any_element(),
            );
        }
        let mut result_rows: Vec<AnyElement> = Vec::new();
        for (index, result) in self.search_results.iter().enumerate() {
            let selected = index == self.search_selected;
            let (tag, title, location, detail) = match result {
                SearchResult::Association(_) => break,
                SearchResult::Path(entry) => ("文件", entry.name.clone(), None, entry.path.clone()),
                SearchResult::Region(hit) => {
                    let context = if hit.summary.trim().is_empty() {
                        truncate_text(&hit.quote, 96)
                    } else {
                        truncate_text(&hit.summary, 96)
                    };
                    let detail = if context.is_empty() {
                        hit.path.clone()
                    } else {
                        format!("{} · {}", hit.path, context)
                    };
                    ("区域", hit.label.clone(), None, detail)
                }
                SearchResult::Content(hit) => (
                    "内容",
                    format!("{}:{}", hit.path, hit.line),
                    None,
                    hit.text.clone(),
                ),
                SearchResult::Symbol(hit) => (
                    code_symbol_kind_label(hit.kind),
                    hit.qualified_name.clone(),
                    Some(format!("{}:{} ·", hit.path, hit.line)),
                    hit.detail.clone(),
                ),
            };
            let tag_width =
                (tag.chars().count() as f32 * design::tokens::CAPTION + 8.).clamp(24., 56.);
            let listener = cx.listener(move |this, _, window, cx| {
                this.activate_search_result(index, window, cx);
            });
            result_rows.push(
                div()
                    .id(("search-result", index))
                    .debug_selector(move || format!("search-result-{index}"))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py(px(design::tokens::GRID))
                    .rounded(px(design::tokens::CONTROL_RADIUS))
                    .cursor_pointer()
                    .bg(rgb(if selected { ACCENT_SOFT } else { PANEL }))
                    .hover(|style| style.bg(rgb(0xF1F5F9)))
                    .on_click(listener)
                    .child(
                        div()
                            .w(px(tag_width))
                            .flex_none()
                            .text_size(px(design::tokens::CAPTION))
                            .text_color(rgb(if selected { ACCENT } else { FAINT }))
                            .child(tag),
                    )
                    .child(
                        div()
                            .w(px(160.))
                            .flex_none()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .truncate()
                            .text_size(px(design::tokens::CAPTION))
                            .when(matches!(result, SearchResult::Content(_)), |item| {
                                item.font_features(self.numerals.features())
                            })
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(rgb(if selected { ACCENT } else { TEXT }))
                            .child(title),
                    )
                    .when_some(location, |row, location| {
                        row.child(
                            div()
                                .flex_none()
                                .max_w(relative(0.4))
                                .truncate()
                                .text_size(px(design::tokens::CAPTION))
                                .font_features(self.numerals.features())
                                .text_color(rgb(MUTED))
                                .child(location),
                        )
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .truncate()
                            .text_size(px(11.))
                            .text_color(rgb(MUTED))
                            .child(detail),
                    )
                    .into_any_element(),
            );
        }
        let footer = if self.search_loading {
            div()
                .text_size(px(design::tokens::CAPTION))
                .text_color(rgb(MUTED))
                .child("正在后台搜索…")
                .into_any_element()
        } else if let Some(error) = &self.search_error {
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap_2()
                .w_full()
                .child(
                    div()
                        .debug_selector(|| "search-error".to_string())
                        .flex_1()
                        .min_w(px(0.))
                        .overflow_hidden()
                        .truncate()
                        .text_size(px(design::tokens::CAPTION))
                        .text_color(rgb(ERROR))
                        .child(error.clone()),
                )
                .child(
                    div()
                        .id("search-retry")
                        .px_2()
                        .py(px(design::tokens::GRID))
                        .rounded(px(design::tokens::CONTROL_RADIUS))
                        .border_1()
                        .border_color(rgba(design::tokens::BORDER_RGBA))
                        .cursor_pointer()
                        .text_size(px(design::tokens::CAPTION))
                        .text_color(rgb(ACCENT))
                        .on_click(cx.listener(|this, _, _, cx| this.refresh_search(cx)))
                        .child("重试"),
                )
                .into_any_element()
        } else if self.search_mode == SearchMode::Associations {
            let count = self.search_results.len();
            let message = if count == 0 {
                "没有匹配的关联".to_string()
            } else {
                format!(
                    "{} / {count} 条关联 · ↑ ↓ 选择 · Enter 定位 · Esc 关闭",
                    self.search_selected + 1
                )
            };
            div()
                .when(count == 0, |footer| {
                    footer.debug_selector(|| "search-empty".into())
                })
                .font_features(self.numerals.features())
                .text_size(px(design::tokens::CAPTION))
                .text_color(rgb(design::tokens::MUTED))
                .child(message)
                .into_any_element()
        } else if self.search_mode == SearchMode::Symbols {
            if self.search_results.is_empty() {
                div()
                    .debug_selector(|| "search-empty".to_string())
                    .text_size(px(design::tokens::CAPTION))
                    .text_color(rgb(MUTED))
                    .child(if self.search_query.trim().is_empty() {
                        "当前源码没有可列出的函数、类或方法。"
                    } else {
                        "当前文件没有匹配的函数、类或方法。"
                    })
                    .into_any_element()
            } else {
                div()
                    .w_full()
                    .flex()
                    .justify_between()
                    .text_size(px(design::tokens::CAPTION))
                    .font_features(self.numerals.features())
                    .text_color(rgb(MUTED))
                    .child(format!(
                        "{} 个声明{}",
                        self.search_results.len(),
                        if self.search_truncated {
                            " · 已截断"
                        } else {
                            ""
                        }
                    ))
                    .child("Ctrl+T · 当前文件")
                    .into_any_element()
            }
        } else if self.search_query.trim().is_empty() {
            div()
                .text_size(px(design::tokens::CAPTION))
                .text_color(rgb(FAINT))
                .child(
                    "↑ ↓ 选择 · Enter 打开 · Esc 关闭 · Ctrl+P 快速打开 · Ctrl+Shift+F 项目搜索 · Ctrl+T 符号",
                )
                .into_any_element()
        } else if self.search_results.is_empty() {
            let message = if self.search_diagnostics > 0 {
                format!("没有匹配结果 · 跳过 {} 个文件", self.search_diagnostics)
            } else {
                "没有匹配结果".to_string()
            };
            div()
                .text_size(px(design::tokens::CAPTION))
                .font_features(self.numerals.features())
                .text_color(rgb(MUTED))
                .child(message)
                .into_any_element()
        } else {
            div()
                .w_full()
                .flex()
                .justify_between()
                .text_size(px(design::tokens::CAPTION))
                .font_features(self.numerals.features())
                .text_color(rgb(MUTED))
                .child(format!("{} 条结果", self.search_results.len()))
                .child(format!(
                    "{} {} 项{}{}",
                    "扫描",
                    self.search_scanned,
                    if self.search_truncated {
                        " · 已截断"
                    } else {
                        ""
                    },
                    if self.search_diagnostics > 0 {
                        format!(" · 跳过 {} 个文件", self.search_diagnostics)
                    } else {
                        String::new()
                    }
                ))
                .into_any_element()
        };
        let input_listener = cx.listener(|this, _, window, cx| {
            this.focus_search(window, cx);
        });
        Some(
            div()
                .id("search-overlay")
                .debug_selector(|| "search-overlay".to_string())
                .absolute()
                .top(px(design::tokens::TOPBAR_HEIGHT + design::tokens::GRID))
                .left(px(0.))
                .right(px(0.))
                .flex()
                .justify_center()
                .occlude()
                .on_key_down(cx.listener(Self::on_search_key_down))
                .child(
                    design::tokens::overlay()
                        .w(px(680.))
                        .max_w(relative(0.9))
                        .flex()
                        .flex_col()
                        .gap_1()
                        .p_2()
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .px_1()
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap_1()
                                        .children(mode_buttons),
                                )
                                .child(
                                    div()
                                        .id("search-close")
                                        .px_2()
                                        .py(px(design::tokens::GRID))
                                        .rounded(px(design::tokens::CONTROL_RADIUS))
                                        .cursor_pointer()
                                        .text_size(px(design::tokens::CAPTION))
                                        .text_color(rgb(MUTED))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.close_search(Some(window), cx);
                                            cx.notify();
                                        }))
                                        .child("Esc"),
                                ),
                        )
                        .child(
                            div()
                                .id("search-input")
                                .debug_selector(|| "search-input".to_string())
                                .track_focus(&self.search_focus)
                                .cursor(gpui::CursorStyle::IBeam)
                                .on_mouse_down(gpui::MouseButton::Left, input_listener)
                                .h(px(30.))
                                .px_2()
                                .flex()
                                .items_center()
                                .rounded(px(design::tokens::CONTROL_RADIUS))
                                .border_1()
                                .border_color(rgb(ACCENT))
                                .bg(rgb(0xFAFBFD))
                                .text_size(px(12.5))
                                .text_color(rgb(TEXT))
                                .child(SearchInputElement { app: cx.entity() }),
                        )
                        .children(self.association_results(cx))
                        .when(!result_rows.is_empty(), |this| {
                            this.child(
                                div()
                                    .id("search-results")
                                    .max_h(px(340.))
                                    .overflow_y_scroll()
                                    .children(result_rows),
                            )
                        })
                        .child(div().px_2().py_1().child(footer)),
                )
                .into_any_element(),
        )
    }

    fn render_status_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let (revision, regions, links) = self
            .session
            .as_ref()
            .map(|session| {
                let file = &session.registry().file;
                (
                    session.state().registry_revision,
                    file.regions.len(),
                    file.links.len(),
                )
            })
            .unwrap_or((0, 0, 0));
        let warning_badge = status_warning_badge(self.warnings.len(), self.skipped_records);
        div()
            .flex_none()
            .h(px(26.))
            .w_full()
            .px_3()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .bg(rgb(SIDEBAR))
            .border_t_1()
            .border_color(rgba(design::tokens::BORDER_RGBA))
            .gap(px(2. * design::tokens::GRID))
            .child(
                div()
                    .debug_selector(|| "status-message".to_string())
                    .min_w(px(0.))
                    .truncate()
                    .text_size(px(design::tokens::CAPTION))
                    .font_features(self.numerals.features())
                    .text_color(rgb(self.status.tone.color()))
                    .child(self.status.message.clone()),
            )
            // 右侧摘要与本地草稿状态各占一个子元素：以前草稿状态一出现就把
            // 整块摘要（含「警告 N」徽标）顶掉，同一份库有时看不到警告。
            .child(
                div()
                    .debug_selector(|| "status-summary".to_string())
                    .flex_none()
                    .flex()
                    .items_center()
                    .text_size(px(design::tokens::CAPTION))
                    .font_features(self.numerals.features())
                    .text_color(rgb(design::tokens::MUTED))
                    .child(format!(
                        "SQLite · rev {revision} · {regions} 区域 · {links} 关联"
                    ))
                    .when(!warning_badge.is_empty(), |row| {
                        row.child(
                            div()
                                .debug_selector(|| "status-warning".to_string())
                                .text_color(rgb(WARN))
                                .child(warning_badge.clone()),
                        )
                    }),
            )
            .child(
                self.source_recovery_status(cx)
                    .unwrap_or_else(|| div().into_any_element()),
            )
            .into_any_element()
    }

    fn render_welcome(&self) -> AnyElement {
        let detail = self.open_error.clone().unwrap_or_else(|| {
            "点击上方“项目”选择目录，或启动时传入：heron-gpui <项目目录>。".to_string()
        });
        div()
            .flex_1()
            .w_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(BG))
            .child(
                design::tokens::surface()
                    .w(px(520.))
                    .p_6()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .text_size(px(18.))
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(rgb(TEXT))
                            .child("Heron · Rust + GPUI + SQLite"),
                    )
                    .child(
                        div()
                            .text_size(px(12.5))
                            .text_color(rgb(if self.open_error.is_some() {
                                ERROR
                            } else {
                                MUTED
                            }))
                            .child(detail),
                    ),
            )
            .into_any_element()
    }
}

impl EntityInputHandler for HeronApp {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        match self.active_input_target(window) {
            Some(InputTarget::Editor) => {
                return self.editor_text_for_range(range_utf16, actual_range);
            }
            Some(InputTarget::Algorithm) => {
                return self.algorithm_text_for_range(range_utf16, actual_range);
            }
            Some(InputTarget::Snapshot) => {
                return self.snapshot_text_for_range(range_utf16, actual_range);
            }
            Some(InputTarget::Inspector) => {
                return self.inspector_text_for_range(range_utf16, actual_range);
            }
            Some(InputTarget::CanvasNote) => {
                return self.canvas_note_text_for_range(range_utf16, actual_range);
            }
            Some(InputTarget::Experiment) => {
                return self.experiment_text_for_range(range_utf16, actual_range);
            }
            Some(InputTarget::Writing) => {
                return self.writing_text_for_range(range_utf16, actual_range);
            }
            Some(InputTarget::Mcp) => {
                return self.mcp_text_for_range(range_utf16, actual_range);
            }
            Some(InputTarget::Outline) => {
                return self.outline_text_for_range(range_utf16, actual_range);
            }
            Some(InputTarget::Search) => {}
            None => return None,
        }
        let start = offset_from_utf16(&self.search_query, range_utf16.start);
        let end = offset_from_utf16(&self.search_query, range_utf16.end).max(start);
        actual_range.replace(
            offset_to_utf16(&self.search_query, start)..offset_to_utf16(&self.search_query, end),
        );
        self.search_query.get(start..end).map(str::to_string)
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        match self.active_input_target(window) {
            Some(InputTarget::Editor) => return self.editor_selection_for_input(),
            Some(InputTarget::Algorithm) => return self.algorithm_selection_for_input(),
            Some(InputTarget::Snapshot) => return self.snapshot_selection_for_input(),
            Some(InputTarget::Inspector) => return self.inspector_selection_for_input(),
            Some(InputTarget::CanvasNote) => return self.canvas_note_selection_for_input(),
            Some(InputTarget::Experiment) => return self.experiment_selection_for_input(),
            Some(InputTarget::Writing) => return self.writing_selection_for_input(),
            Some(InputTarget::Mcp) => return self.mcp_selection_for_input(),
            Some(InputTarget::Outline) => return self.outline_selection_for_input(),
            Some(InputTarget::Search) => {}
            None => return None,
        }
        self.search_open.then(|| {
            let cursor = offset_to_utf16(&self.search_query, self.search_cursor);
            UTF16Selection {
                range: cursor..cursor,
                reversed: false,
            }
        })
    }

    fn marked_text_range(
        &self,
        window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        match self.active_input_target(window) {
            Some(InputTarget::Editor) => return self.editor_marked_range.clone(),
            Some(InputTarget::Algorithm) => return self.algorithm_marked_text_range(),
            Some(InputTarget::Snapshot) => return self.snapshot_marked_text_range(),
            Some(InputTarget::Inspector) => return self.inspector_marked_text_range(),
            Some(InputTarget::CanvasNote) => return self.canvas_note_marked_text_range(),
            Some(InputTarget::Experiment) => return self.experiment_marked_text_range(),
            Some(InputTarget::Writing) => return self.writing_marked_text_range(),
            Some(InputTarget::Mcp) => return self.mcp_marked_text_range(),
            Some(InputTarget::Outline) => return self.outline_marked_text_range(),
            Some(InputTarget::Search) => {}
            None => return None,
        }
        if !self.search_open {
            return None;
        }
        self.search_marked_range.as_ref().map(|range| {
            offset_to_utf16(&self.search_query, range.start)
                ..offset_to_utf16(&self.search_query, range.end)
        })
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.active_input_target(window) == Some(InputTarget::Editor) {
            self.editor_unmark(window, cx);
            return;
        }
        if self.active_input_target(window) == Some(InputTarget::Algorithm) {
            self.algorithm_unmark_text(window, cx);
            return;
        }
        if self.active_input_target(window) == Some(InputTarget::Snapshot) {
            self.snapshot_unmark_text(window, cx);
            return;
        }
        if self.active_input_target(window) == Some(InputTarget::Inspector) {
            self.inspector_unmark_text(window, cx);
            return;
        }
        if self.active_input_target(window) == Some(InputTarget::CanvasNote) {
            self.canvas_note_unmark_text(window, cx);
            return;
        }
        if self.active_input_target(window) == Some(InputTarget::Experiment) {
            self.experiment_unmark_text(window, cx);
            return;
        }
        if self.active_input_target(window) == Some(InputTarget::Writing) {
            self.writing_unmark_text(window, cx);
            return;
        }
        if self.active_input_target(window) == Some(InputTarget::Mcp) {
            self.mcp_unmark_text(window, cx);
            return;
        }
        if self.active_input_target(window) == Some(InputTarget::Outline) {
            self.outline_unmark_text(window, cx);
            return;
        }
        if self.search_marked_range.take().is_some() {
            window.notify_text_input_changed(&self.search_focus);
            cx.notify();
        }
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.active_input_target(window) == Some(InputTarget::Editor) {
            self.editor_replace_input_range(range_utf16, new_text, window, cx);
            return;
        }
        if self.active_input_target(window) == Some(InputTarget::Algorithm) {
            self.algorithm_replace_input_range(range_utf16, new_text, window, cx);
            return;
        }
        if self.active_input_target(window) == Some(InputTarget::Snapshot) {
            self.snapshot_replace_input_range(range_utf16, new_text, window, cx);
            return;
        }
        if self.active_input_target(window) == Some(InputTarget::Inspector) {
            self.inspector_replace_input_range(range_utf16, new_text, window, cx);
            return;
        }
        if self.active_input_target(window) == Some(InputTarget::CanvasNote) {
            self.canvas_note_replace_input_range(range_utf16, new_text, window, cx);
            return;
        }
        if self.active_input_target(window) == Some(InputTarget::Experiment) {
            self.experiment_replace_input_range(range_utf16, new_text, window, cx);
            return;
        }
        if self.active_input_target(window) == Some(InputTarget::Writing) {
            self.writing_replace_input_range(range_utf16, new_text, window, cx);
            return;
        }
        if self.active_input_target(window) == Some(InputTarget::Mcp) {
            self.mcp_replace_input_range(range_utf16, new_text, window, cx);
            return;
        }
        if self.active_input_target(window) == Some(InputTarget::Outline) {
            self.outline_replace_input_range(range_utf16, new_text, window, cx);
            return;
        }
        if !self.search_open {
            return;
        }
        let (start, end) = if let Some(range) = range_utf16 {
            let start = offset_from_utf16(&self.search_query, range.start);
            let end = offset_from_utf16(&self.search_query, range.end).max(start);
            (start, end)
        } else if let Some(marked) = self.search_marked_range.take() {
            (marked.start, marked.end)
        } else {
            (self.search_cursor, self.search_cursor)
        };
        self.replace_search_range(start, end, new_text, window, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.active_input_target(window) == Some(InputTarget::Editor) {
            self.editor_replace_and_mark_input_range(
                range_utf16,
                new_text,
                new_selected_range_utf16,
                window,
                cx,
            );
            return;
        }
        if self.active_input_target(window) == Some(InputTarget::Algorithm) {
            self.algorithm_replace_and_mark_input_range(
                range_utf16,
                new_text,
                new_selected_range_utf16,
                window,
                cx,
            );
            return;
        }
        if self.active_input_target(window) == Some(InputTarget::Snapshot) {
            self.snapshot_replace_and_mark_input_range(
                range_utf16,
                new_text,
                new_selected_range_utf16,
                window,
                cx,
            );
            return;
        }
        if self.active_input_target(window) == Some(InputTarget::Inspector) {
            self.inspector_replace_and_mark_input_range(
                range_utf16,
                new_text,
                new_selected_range_utf16,
                window,
                cx,
            );
            return;
        }
        if self.active_input_target(window) == Some(InputTarget::CanvasNote) {
            if self.editing_paper_note() {
                self.canvas.note_follow_cursor = true;
            }
            self.canvas_note_replace_and_mark_input_range(
                range_utf16,
                new_text,
                new_selected_range_utf16,
                window,
                cx,
            );
            return;
        }
        if self.active_input_target(window) == Some(InputTarget::Experiment) {
            self.experiment_replace_and_mark_input_range(
                range_utf16,
                new_text,
                new_selected_range_utf16,
                window,
                cx,
            );
            return;
        }
        if self.active_input_target(window) == Some(InputTarget::Writing) {
            self.writing_replace_and_mark_input_range(
                range_utf16,
                new_text,
                new_selected_range_utf16,
                window,
                cx,
            );
            return;
        }
        if self.active_input_target(window) == Some(InputTarget::Mcp) {
            self.mcp_replace_and_mark_input_range(
                range_utf16,
                new_text,
                new_selected_range_utf16,
                window,
                cx,
            );
            return;
        }
        if self.active_input_target(window) == Some(InputTarget::Outline) {
            self.outline_replace_and_mark_input_range(
                range_utf16,
                new_text,
                new_selected_range_utf16,
                window,
                cx,
            );
            return;
        }
        if !self.search_open {
            return;
        }
        let (start, end) = if let Some(range) = range_utf16 {
            let start = offset_from_utf16(&self.search_query, range.start);
            let end = offset_from_utf16(&self.search_query, range.end).max(start);
            (start, end)
        } else if let Some(marked) = self.search_marked_range.take() {
            (marked.start, marked.end)
        } else {
            (self.search_cursor, self.search_cursor)
        };
        self.replace_search_range(start, end, new_text, window, cx);
        if !new_text.is_empty() {
            let insertion_start = self
                .search_marked_range
                .as_ref()
                .map_or(start, |range| range.start);
            self.search_marked_range = Some(insertion_start..insertion_start + new_text.len());
            if let Some(selected) = new_selected_range_utf16 {
                let relative_start = offset_from_utf16(new_text, selected.start);
                let relative_end = offset_from_utf16(new_text, selected.end).max(relative_start);
                self.search_cursor = insertion_start + relative_end;
            }
            window.notify_text_input_changed(&self.search_focus);
            cx.notify();
        }
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        if self.active_input_target(window) == Some(InputTarget::Editor) {
            return self.editor_bounds_for_range(range_utf16, bounds, window);
        }
        if self.active_input_target(window) == Some(InputTarget::Algorithm) {
            return self.algorithm_bounds_for_range(range_utf16, bounds);
        }
        if self.active_input_target(window) == Some(InputTarget::Snapshot) {
            return self.snapshot_bounds_for_range(range_utf16, bounds);
        }
        if self.active_input_target(window) == Some(InputTarget::Inspector) {
            return self.inspector_bounds_for_range(range_utf16, bounds);
        }
        if self.active_input_target(window) == Some(InputTarget::CanvasNote) {
            return self.canvas_note_bounds_for_range(range_utf16, bounds);
        }
        if self.active_input_target(window) == Some(InputTarget::Experiment) {
            return self.experiment_bounds_for_range(range_utf16, bounds);
        }
        if self.active_input_target(window) == Some(InputTarget::Writing) {
            return self.writing_bounds_for_range(range_utf16, bounds);
        }
        if self.active_input_target(window) == Some(InputTarget::Mcp) {
            return self.mcp_bounds_for_range(range_utf16, bounds);
        }
        if self.active_input_target(window) == Some(InputTarget::Outline) {
            return self.outline_bounds_for_range(range_utf16, bounds);
        }
        let line = self.search_last_layout.as_ref()?;
        if line.text.as_ref() != self.search_query {
            return None;
        }
        let start = offset_from_utf16(&self.search_query, range_utf16.start);
        let end = offset_from_utf16(&self.search_query, range_utf16.end);
        Some(Bounds::from_corners(
            point(bounds.left() + line.x_for_index(start), bounds.top()),
            point(bounds.left() + line.x_for_index(end), bounds.bottom()),
        ))
    }

    fn character_index_for_point(
        &mut self,
        point: gpui::Point<Pixels>,
        window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        if self.active_input_target(window) == Some(InputTarget::Editor) {
            return self.editor_character_index_for_point(point, window);
        }
        if self.active_input_target(window) == Some(InputTarget::Algorithm) {
            return self.algorithm_character_index_for_point(point);
        }
        if self.active_input_target(window) == Some(InputTarget::Snapshot) {
            return self.snapshot_character_index_for_point(point);
        }
        if self.active_input_target(window) == Some(InputTarget::Inspector) {
            return self.inspector_character_index_for_point(point);
        }
        if self.active_input_target(window) == Some(InputTarget::CanvasNote) {
            return self.canvas_note_character_index_for_point(point);
        }
        if self.active_input_target(window) == Some(InputTarget::Experiment) {
            return self.experiment_character_index_for_point(point);
        }
        if self.active_input_target(window) == Some(InputTarget::Writing) {
            return self.writing_character_index_for_point(point);
        }
        if self.active_input_target(window) == Some(InputTarget::Mcp) {
            return self.mcp_character_index_for_point(point);
        }
        if self.active_input_target(window) == Some(InputTarget::Outline) {
            return self.outline_character_index_for_point(point);
        }
        let line = self.search_last_layout.as_ref()?;
        let bounds = self.search_last_bounds?;
        let point = bounds.localize(&point)?;
        if line.text.as_ref() != self.search_query {
            return None;
        }
        let utf8_index = line.closest_index_for_x(point.x);
        Some(offset_to_utf16(&self.search_query, utf8_index))
    }

    fn text_length_utf16(&mut self, window: &mut Window, _cx: &mut Context<Self>) -> Option<usize> {
        match self.active_input_target(window) {
            Some(InputTarget::Editor) => {
                return self.editor.as_ref().map(|editor| editor.len_utf16());
            }
            Some(InputTarget::Algorithm) => {
                return Some(self.algorithm_text_length_utf16());
            }
            Some(InputTarget::Snapshot) => {
                return Some(self.snapshot_text_length_utf16());
            }
            Some(InputTarget::Inspector) => {
                return Some(self.inspector_text_length_utf16());
            }
            Some(InputTarget::CanvasNote) => {
                return Some(self.canvas_note_text_length_utf16());
            }
            Some(InputTarget::Experiment) => {
                return Some(self.experiment_text_length_utf16());
            }
            Some(InputTarget::Writing) => {
                return Some(self.writing_text_length_utf16());
            }
            Some(InputTarget::Mcp) => {
                return Some(self.mcp_text_length_utf16());
            }
            Some(InputTarget::Outline) => {
                return Some(self.outline_text_length_utf16());
            }
            Some(InputTarget::Search) => {}
            None => return None,
        }
        self.search_open
            .then(|| self.search_query.encode_utf16().count())
    }

    fn set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.active_input_target(window) == Some(InputTarget::Editor) {
            self.editor_set_selected_text_range(range_utf16, window, cx);
            return;
        }
        if self.active_input_target(window) == Some(InputTarget::Algorithm) {
            self.algorithm_set_selected_text_range(range_utf16, window, cx);
            return;
        }
        if self.active_input_target(window) == Some(InputTarget::Snapshot) {
            self.snapshot_set_selected_text_range(range_utf16, window, cx);
            return;
        }
        if self.active_input_target(window) == Some(InputTarget::Inspector) {
            self.inspector_set_selected_text_range(range_utf16, window, cx);
            return;
        }
        if self.active_input_target(window) == Some(InputTarget::CanvasNote) {
            self.canvas_note_set_selected_text_range(range_utf16, window, cx);
            return;
        }
        if self.active_input_target(window) == Some(InputTarget::Experiment) {
            self.experiment_set_selected_text_range(range_utf16, window, cx);
            return;
        }
        if self.active_input_target(window) == Some(InputTarget::Writing) {
            self.writing_set_selected_text_range(range_utf16, window, cx);
            return;
        }
        if self.active_input_target(window) == Some(InputTarget::Mcp) {
            self.mcp_set_selected_text_range(range_utf16, window, cx);
            return;
        }
        if self.active_input_target(window) == Some(InputTarget::Outline) {
            self.outline_set_selected_text_range(range_utf16, window, cx);
            return;
        }
        if !self.search_open {
            return;
        }
        self.search_cursor = offset_from_utf16(&self.search_query, range_utf16.end);
        window.notify_text_selection_changed(&self.search_focus);
        cx.notify();
    }

    fn accepts_text_input(&self, window: &mut Window, _cx: &mut Context<Self>) -> bool {
        match self.active_input_target(window) {
            Some(InputTarget::Editor) => self.editor.is_some(),
            Some(InputTarget::Search) => self.search_open,
            Some(InputTarget::Algorithm) => self.algorithm_accepts_text_input(),
            Some(InputTarget::Snapshot) => self.snapshot_accepts_text_input(),
            Some(InputTarget::Inspector) => self.inspector_accepts_text_input(),
            Some(InputTarget::CanvasNote) => self.canvas_note_accepts_text_input(),
            Some(InputTarget::Experiment) => self.experiment_accepts_text_input(),
            Some(InputTarget::Writing) => self.writing_accepts_text_input(),
            Some(InputTarget::Mcp) => self.mcp_accepts_text_input(),
            Some(InputTarget::Outline) => self.outline_accepts_text_input(),
            None => false,
        }
    }
}

struct SearchInputElement {
    app: gpui::Entity<HeronApp>,
}

struct SearchInputPrepaint {
    line: ShapedLine,
    cursor: PaintQuad,
}

impl Element for SearchInputElement {
    type RequestLayoutState = ();
    type PrepaintState = SearchInputPrepaint;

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
        style.size.height = window.line_height().max(px(24.)).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut gpui::App,
    ) -> Self::PrepaintState {
        let app = self.app.read(cx);
        let style = window.text_style();
        let display_text: SharedString = if app.search_query.is_empty() {
            match app.search_mode {
                SearchMode::QuickOpen => "输入文件名，快速打开…".into(),
                SearchMode::Content => "搜索区域、笔记和文件内容（内容至少 2 个字符）…".into(),
                SearchMode::Associations => "按原文、源码路径、符号、行号或批注查找关联…".into(),
                SearchMode::Symbols => "搜索当前文件的类、函数、方法…".into(),
            }
        } else {
            app.search_query.clone().into()
        };
        let color = if app.search_query.is_empty() {
            rgb(FAINT).into()
        } else {
            style.color
        };
        let run = TextRun {
            len: display_text.len(),
            font: style.font(),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let font_pixels = style.font_size.to_pixels(window.rem_size());
        let line = window
            .text_system()
            .shape_line(display_text, font_pixels, &[run], None);
        let cursor_index = if app.search_query.is_empty() {
            0
        } else {
            app.search_cursor.min(app.search_query.len())
        };
        let cursor_x = line.x_for_index(cursor_index);
        let cursor = fill(
            Bounds::new(
                point(bounds.left() + cursor_x, bounds.top() + px(2.)),
                size(px(1.5), bounds.size.height - px(4.)),
            ),
            rgb(ACCENT),
        );
        SearchInputPrepaint { line, cursor }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut gpui::App,
    ) {
        let focus_handle = self.app.read(cx).search_focus.clone();
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.app.clone()),
            cx,
        );
        prepaint
            .line
            .paint(
                bounds.origin,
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
            app.search_last_layout = Some(line);
            app.search_last_bounds = Some(bounds);
        });
    }
}

struct EditorTextElement {
    app: Entity<HeronApp>,
    line_count: usize,
}

struct EditorLinePaint {
    index: usize,
    top: Pixels,
    indent: Pixels,
    number: ShapedLine,
    layout: ShapedLine,
    row_background: Option<PaintQuad>,
    selection: Option<PaintQuad>,
    guides: editor::Guides,
}

struct EditorTextPrepaint {
    lines: Vec<EditorLinePaint>,
    cursor: Option<PaintQuad>,
    input_bounds: Option<Bounds<Pixels>>,
}

enum EditorFrame {
    Live(EditorTextPrepaint),
    Cached(AnyElement),
}

impl Element for EditorTextElement {
    type RequestLayoutState = ();
    type PrepaintState = EditorFrame;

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
        let rows = self.app.read(cx).editor_wrap.row_count(self.line_count);
        style.size.height =
            px(tokens::CODE_TOP_PAD + rows as f32 * tokens::CODE_LINE + tokens::CODE_BOTTOM_PAD)
                .into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut gpui::App,
    ) -> Self::PrepaintState {
        let style = window.text_style();
        let font_size = style.font_size.to_pixels(window.rem_size());
        let layer = self.app.update(cx, |app, cx| {
            app.refresh_editor_wrap(bounds.size.width, style.font(), font_size, cx);
            app.frame_editor_cache()?.layer(app, window, font_size, cx)
        });
        if let Some(mut layer) = layer {
            layer.prepaint_as_root(bounds.origin, bounds.size.into(), window, cx);
            self.app.read(cx).record_sticky_source(bounds, window);
            EditorFrame::Cached(layer)
        } else {
            EditorFrame::Live(Self::prepare_lines(&self.app, bounds, window, cx))
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut gpui::App,
    ) {
        let app = self.app.read(cx);
        let focus_handle = app.editor_focus.clone();
        let input_bounds = match prepaint {
            EditorFrame::Live(lines) => lines.input_bounds,
            EditorFrame::Cached(_) => Some(app.editor_scroll.bounds()),
        };
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(input_bounds.unwrap_or(bounds), self.app.clone()),
            cx,
        );
        let focused = focus_handle.is_focused(window);
        match prepaint {
            EditorFrame::Cached(layer) => layer.paint(window, cx),
            EditorFrame::Live(lines) => {
                Self::paint_lines(&self.app, bounds, lines, window, cx);
                if focused {
                    if let Some(cursor) = lines.cursor.take() {
                        window.paint_quad(cursor);
                    }
                }
            }
        }
        self.app.update(cx, |app, _| {
            if app.editor_focus_was_active && !focused && app.editor_typing_group {
                app.end_editor_typing_group();
            }
            app.editor_focus_was_active = focused;
            if let Some(input_bounds) = input_bounds {
                app.editor_last_bounds = Some(input_bounds);
            }
        });
    }
}

impl EditorTextElement {
    fn prepare_lines(
        entity: &Entity<HeronApp>,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut gpui::App,
    ) -> EditorTextPrepaint {
        let style = window.text_style();
        let font_size = style.font_size.to_pixels(window.rem_size());
        let app = entity.read(cx);
        let Some(editor) = app.editor.as_ref() else {
            return EditorTextPrepaint {
                lines: Vec::new(),
                cursor: None,
                input_bounds: None,
            };
        };
        let line_count = app.editor_wrap.row_count(editor.len_lines());
        let scroll_top = -app.editor_scroll.offset().y;
        let viewport = app.editor_scroll.bounds();
        let viewport_height = if viewport.size.height > px(0.) {
            viewport.size.height
        } else {
            px(520.)
        };
        let first = (((f32::from(scroll_top) - tokens::CODE_TOP_PAD) / tokens::CODE_LINE).floor())
            .max(0.) as usize;
        let visible_count =
            ((f32::from(viewport_height) / tokens::CODE_LINE).ceil() as usize).saturating_add(2);
        let end = first.saturating_add(visible_count).min(line_count);
        let text_color = style.color;
        let cursor_position = cursor_position_for(editor, app.editor_anchor);
        let cursor_row = app.editor_wrap.row_for(cursor_position);
        let first_line = app
            .editor_wrap
            .row(first)
            .start
            .line
            .min(editor.len_lines());
        let end_line =
            (app.editor_wrap.row(end.saturating_sub(1)).start.line + 1).min(editor.len_lines());
        let guides = editor::Guides::visible(editor, first_line..end_line, cursor_position.line);
        let snapshot = editor.snapshot();
        let mut visible = 0..0;
        let selection = editor.selection();
        let selection_non_empty = selection.start != selection.end;
        let focused = app.editor_focus.is_focused(window);
        let mut lines = Vec::with_capacity(end.saturating_sub(first));
        let number_font = app.numerals.gutter(style.font());
        let mut cursor = None;
        let mut source = String::new();

        let content_top = if viewport.size.height > px(0.) {
            viewport.top() - scroll_top
        } else {
            bounds.top()
        };
        for index in first..end {
            let line_top =
                content_top + px(tokens::CODE_TOP_PAD + index as f32 * tokens::CODE_LINE);
            let row = app.editor_wrap.row(index);
            let code_x = bounds.left() + px(tokens::CODE_GUTTER) + row.indent;
            if index == first || row.start_byte == 0 {
                source = editor.line_text(row.start.line).unwrap_or_default();
            }
            let line_text = row.text(&source);
            let shared_text: SharedString = line_text.to_string().into();
            let run = TextRun {
                len: shared_text.len(),
                font: style.font(),
                color: text_color,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let start = snapshot.line_to_byte(row.start.line) + row.start_byte;
            if index == first {
                visible.start = start;
            }
            visible.end = start + shared_text.len();
            let runs = app.editor_syntax.runs(editor.revision(), start, run);
            let layout = window
                .text_system()
                .shape_line(shared_text, font_size, &runs, None);
            let number_text: SharedString = if row.start_byte == 0 {
                format!("{:>4}", row.start.line + 1).into()
            } else {
                "".into()
            };
            let number_run = TextRun {
                len: number_text.len(),
                font: number_font.clone(),
                color: rgb(FAINT).into(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let number =
                window
                    .text_system()
                    .shape_line(number_text, font_size, &[number_run], None);
            let row_background = (focused && cursor_row == index).then(|| {
                fill(
                    Bounds::new(
                        point(bounds.left(), line_top),
                        size(bounds.size.width, px(tokens::CODE_LINE)),
                    ),
                    rgb(tokens::CURRENT_LINE),
                )
            });
            let row_end = Position {
                line: row.start.line,
                column: row.start.column + line_text.chars().count(),
            };
            let selection = if selection_non_empty
                && selection.end > row.start
                && (selection.start < row_end
                    || (selection.start == row_end && row.end_byte.is_none()))
            {
                let start_column = selection.start.max(row.start).column - row.start.column;
                let end_column = selection.end.min(row_end).column - row.start.column;
                let start_byte = byte_index_for_column(line_text, start_column);
                let end_byte = byte_index_for_column(line_text, end_column);
                let start_x = code_x + layout.x_for_index(start_byte);
                let mut end_x = code_x + layout.x_for_index(end_byte);
                if end_x <= start_x {
                    end_x = start_x + px(6.);
                }
                Some(fill(
                    Bounds::from_corners(
                        point(start_x, line_top + px(2.)),
                        point(end_x, line_top + px(tokens::CODE_LINE - 2.)),
                    ),
                    rgba(0x2563EB33),
                ))
            } else {
                None
            };
            if focused && index == cursor_row {
                let byte =
                    byte_index_for_column(line_text, cursor_position.column - row.start.column);
                let x = code_x + layout.x_for_index(byte);
                cursor = Some(fill(
                    Bounds::new(
                        point(x, line_top + px(2.)),
                        size(px(1.5), px(tokens::CODE_LINE - 4.)),
                    ),
                    rgb(ACCENT),
                ));
            }
            lines.push(EditorLinePaint {
                index,
                top: line_top,
                indent: row.indent,
                number,
                layout,
                row_background,
                selection,
                guides: guides
                    .get(row.start.line - first_line)
                    .copied()
                    .unwrap_or_default(),
            });
        }
        let input_bounds = if viewport.size.height > px(0.) {
            Some(viewport)
        } else {
            None
        };
        let layouts = lines
            .iter()
            .map(|line| (line.index, line.layout.clone()))
            .collect();
        entity.update(cx, |app, cx| {
            app.editor_visible_layouts = layouts;
            app.editor_scroll_offset = scroll_top;
            app.record_sticky_source(bounds, window);
            if let Some(editor) = &app.editor {
                app.editor_syntax.request(editor, visible, cx);
            }
        });
        EditorTextPrepaint {
            lines,
            cursor,
            input_bounds,
        }
    }

    fn paint_lines(
        _entity: &Entity<HeronApp>,
        bounds: Bounds<Pixels>,
        prepaint: &EditorTextPrepaint,
        window: &mut Window,
        cx: &mut gpui::App,
    ) {
        let code_x = bounds.left() + px(tokens::CODE_GUTTER);
        let gutter_width = px(tokens::CODE_GUTTER - 10.);
        let style = window.text_style();
        let font = window.text_system().resolve_font(&style.font());
        let space = window.text_system().layout_width(
            font,
            style.font_size.to_pixels(window.rem_size()),
            ' ',
        );
        for line in &prepaint.lines {
            let line_top = line.top;
            #[cfg(test)]
            if let Some(input_bounds) = prepaint.input_bounds {
                let expected = input_bounds.top()
                    + _entity.read(cx).editor_scroll.offset().y
                    + px(tokens::CODE_TOP_PAD + line.index as f32 * tokens::CODE_LINE);
                assert!(
                    (line_top - expected).abs() < px(1.),
                    "glyph row {} painted at {line_top:?} instead of {expected:?}",
                    line.index
                );
            }
            if let Some(background) = &line.row_background {
                window.paint_quad(background.clone());
            }
            line.guides.paint(point(code_x, line_top), space, window);
            if let Some(selection) = &line.selection {
                window.paint_quad(selection.clone());
            }
            let number_x = bounds.left() + gutter_width - line.number.width();
            line.number
                .paint(
                    point(number_x, line_top),
                    px(tokens::CODE_LINE),
                    gpui::TextAlign::Left,
                    None,
                    window,
                    cx,
                )
                .ok();
            line.layout
                .paint(
                    point(code_x + line.indent, line_top),
                    px(tokens::CODE_LINE),
                    gpui::TextAlign::Left,
                    None,
                    window,
                    cx,
                )
                .ok();
        }
    }
}

impl Render for HeronApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(debug_assertions)]
        if let Some(probe) = self.drag_cache_probe() {
            probe.roots.inc();
            if window.is_window_hovered() {
                probe.roots_hovered.inc();
            }
        }
        self.expire_close_draft(cx);
        self.expire_sticky_gesture(cx);
        self.refresh_changed_associations(cx);
        if !self.boot_focus {
            self.boot_focus = true;
            if window.focused(cx).is_none() {
                window.focus(&self.root_focus, cx);
            }
        }
        self.numerals.inherit(window.text_style().font_features);
        self.prepare_pair_motion(window, cx);
        self.prepare_pdf_selection(window, cx);
        self.prepare_paper_index();
        let content: AnyElement = if self.center_view == CenterView::Settings {
            // 设置页不依赖项目：没有 session 也能进。
            self.render_settings(cx)
        } else if self.session.is_some() {
            let mut main = div()
                .relative()
                .flex()
                .flex_row()
                .flex_1()
                .min_h(px(0.))
                .w_full()
                .overflow_hidden();
            let paired = self.center_view == CenterView::Document && self.reading_pair.is_some();
            let single_pdf = self.standalone_pdf();
            let sidebar = if single_pdf {
                self.pdf_sidebar_visible(window.viewport_size().width)
            } else {
                self.desk_sidebar_visible()
            };
            if !paired && sidebar {
                let default_width = if single_pdf {
                    design::tokens::SIDEBAR_WIDTH
                } else {
                    SIDEBAR_WIDTH
                };
                let width = self.sidebar_width(window).unwrap_or(px(default_width));
                main = main.child(self.render_sidebar(width, cx));
            }
            if self.center_view == CenterView::Algorithms {
                main = main.child(self.render_algorithms(cx));
            } else if self.center_view == CenterView::Snapshots {
                main = main.child(self.render_snapshots(cx));
            } else if self.center_view == CenterView::Experiments {
                main = main.child(self.render_experiments(cx));
            } else if self.center_view == CenterView::Writing {
                main = main.child(self.render_writing(cx));
            } else {
                self.prepare_paper_anchors();
                self.prepare_pair_route(cx);
                if paired {
                    main = main.child(self.render_split_workspace(window, cx));
                } else {
                    main = main.child(self.render_center(window, cx));
                    if self.show_document_inspector(window.viewport_size().width) {
                        main = main.child(self.render_inspector(cx));
                    }
                }
            }
            if self.mcp_ui.open {
                main = main.child(self.render_mcp_dock(cx));
            }
            main.into_any_element()
        } else {
            self.render_welcome()
        };
        div()
            .id("heron-root")
            .debug_selector(|| "heron-root".to_string())
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .bg(rgb(BG))
            .text_color(rgb(TEXT))
            .font_family(ui_font())
            .track_focus(&self.root_focus)
            .capture_any_mouse_down(cx.listener(|app, _, _, cx| app.interrupt_pair_motion(cx)))
            .when(self.sidebar_context_menu_open(), |root| {
                root.capture_key_down(cx.listener(Self::on_sidebar_context_menu_key))
            })
            .capture_key_down(cx.listener(|app, _, _, cx| app.interrupt_pair_motion(cx)))
            .capture_key_down(cx.listener(Self::inline_actions_key))
            .capture_key_down(cx.listener(Self::on_desk_history_key_down))
            .capture_key_down(cx.listener(Self::on_sticky_key))
            .capture_key_down(cx.listener(Self::on_sidebar_drag_key))
            .capture_key_down(cx.listener(Self::on_split_key))
            .when(self.confirming_file_reload(), |root| {
                root.capture_key_down(cx.listener(|app, event: &gpui::KeyDownEvent, window, cx| {
                    if event.keystroke.key == "escape"
                        && !app.search_open
                        && !app.pair_menu_open()
                        && !app.choosing_stroke()
                        && app.center_view == CenterView::Document
                        && app.confirming_file_reload()
                        && !app.guard_file_composition(cx)
                    {
                        app.cancel_file_reload(window, cx);
                        cx.stop_propagation();
                    }
                }))
            })
            .capture_key_down(|event, window, cx| {
                if event.keystroke.key == "f11" && !event.keystroke.modifiers.modified() {
                    cx.stop_propagation();
                    if !event.is_held {
                        window.toggle_fullscreen();
                    }
                }
            })
            .when(self.research_copy_open(), |root| {
                root.capture_key_down(cx.listener(Self::on_research_copy_key))
            })
            .when(self.pair_menu_open(), |root| {
                root.capture_key_down(cx.listener(Self::on_pair_menu_key))
            })
            .when(self.choosing_stroke(), |root| {
                root.capture_key_down(cx.listener(|app, event: &gpui::KeyDownEvent, _, cx| {
                    if event.keystroke.key == "escape" {
                        app.close_stroke_menu(cx);
                        cx.stop_propagation();
                    }
                }))
            })
            .capture_key_down(cx.listener(|app, event: &gpui::KeyDownEvent, window, cx| {
                if app.handle_pdf_annotation_key(event, window, cx) {
                    cx.stop_propagation();
                }
            }))
            .on_key_down(cx.listener(Self::on_root_key_down))
            .child(self.render_top_bar(window, cx))
            .child(content)
            .children(self.render_checkpoint_summary(cx))
            .child(self.render_status_bar(cx))
            .children(chrome::window_resize_handles(
                window,
                self.custom_title_bar(),
            ))
            .children(self.render_inline_actions(window, cx))
            .children(self.render_pair_menu(window.viewport_size().width, cx))
            .children(self.render_sidebar_context_menu(window, cx))
            .children(self.render_search_overlay(cx))
            .children(self.render_research_copy_dialog(cx))
            .children(self.render_window_close_overlay(cx))
    }
}

impl Drop for HeronApp {
    fn drop(&mut self) {
        self.code_memory.stop();
        self.shutdown_mcp();
        let Some(mut session) = self.session.take() else {
            return;
        };
        let experiments = session.experiment_context();
        experiments.shutdown();
        let deadline =
            Instant::now() + heron_exec::CANCEL_CLEANUP_WORST_CASE + Duration::from_secs(2);
        loop {
            let experiments_error = experiments.ensure_can_close().err();
            if experiments_error.is_none() {
                break;
            }
            if !experiments.has_active_run() {
                break;
            }
            if Instant::now() >= deadline {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        if experiments.ensure_can_close().is_ok() {
            let _ = session.close();
        } else {
            std::mem::forget(session);
        }
    }
}

fn toolbar_button(
    label: &'static str,
    selector: &'static str,
    action: impl Fn(&mut HeronApp, &mut Context<HeronApp>) + 'static,
    cx: &mut Context<HeronApp>,
) -> AnyElement {
    design::controls::press_button(
        div()
            .id(selector)
            .debug_selector(move || selector.to_string())
            .role(gpui::Role::Button)
            .aria_label(label)
            .px_2()
            .py(px(4.))
            .rounded(px(design::tokens::CONTROL_RADIUS))
            .border_1()
            .border_color(rgba(design::tokens::BORDER_RGBA))
            .bg(rgb(PANEL))
            .hover(|style| style.bg(rgba(design::tokens::HOVER_RGBA)))
            .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                window.prevent_default()
            })
            .cursor_pointer()
            .text_size(px(design::tokens::CAPTION))
            .text_color(rgb(0x374151))
            .child(label),
        cx.listener(move |this, _: &gpui::ClickEvent, _, cx| action(this, cx)),
    )
    .into_any_element()
}

fn sidebar_mode_button(
    label: &'static str,
    selector: &'static str,
    mode: SidebarMode,
    active_mode: SidebarMode,
    compact: bool,
    cx: &mut Context<HeronApp>,
) -> AnyElement {
    let active = mode == active_mode;
    let inset = if compact {
        design::tokens::GRID
    } else {
        2. * design::tokens::GRID
    };
    let button = div()
        .id(selector)
        .debug_selector(move || selector.to_string())
        .role(gpui::Role::Button)
        .aria_label(label)
        .flex_none()
        .min_w(px(24.))
        .h(px(7. * design::tokens::GRID))
        .flex()
        .items_center()
        .justify_center()
        .px(px(inset))
        .rounded(px(design::tokens::CONTROL_RADIUS))
        .border_1()
        .border_color(rgba(design::tokens::BORDER_RGBA))
        .when(active, |button| button.border_color(rgb(ACCENT)))
        .bg(rgb(if active { ACCENT_SOFT } else { PANEL }))
        .hover(|style| style.bg(rgba(design::tokens::HOVER_RGBA)))
        .cursor_pointer()
        .text_size(px(design::tokens::CAPTION))
        .line_height(px(17.))
        .font_weight(if active {
            gpui::FontWeight::SEMIBOLD
        } else {
            gpui::FontWeight::NORMAL
        })
        .text_color(rgb(if active { ACCENT } else { MUTED }))
        .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
            window.prevent_default()
        })
        .child(label);
    design::controls::press_button(
        button,
        cx.listener(move |this, _: &gpui::ClickEvent, window, cx| {
            this.set_sidebar_mode(mode, cx);
            if mode == SidebarMode::Files {
                this.focus_file_tree(window, cx);
            } else if this.file_tree_focused(window) {
                window.focus(&this.root_focus, cx);
            }
        }),
    )
    .into_any_element()
}

fn view_tab_button(
    label: &'static str,
    selector: &'static str,
    view: CenterView,
    current: CenterView,
    cx: &mut Context<HeronApp>,
) -> AnyElement {
    let active = view == current;
    design::controls::press_button(
        div()
            .id(selector)
            .debug_selector(move || selector.to_string())
            .role(gpui::Role::Button)
            .aria_label(label)
            .aria_selected(active)
            .px_2()
            .py(px(4.))
            .rounded(px(design::tokens::CONTROL_RADIUS))
            .border_1()
            .border_color(rgba(design::tokens::BORDER_RGBA))
            .when(active, |button| button.border_color(rgb(ACCENT)))
            .bg(rgb(if active { ACCENT_SOFT } else { PANEL }))
            .hover(|style| style.bg(rgba(design::tokens::HOVER_RGBA)))
            .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                window.prevent_default()
            })
            .cursor_pointer()
            .text_size(px(design::tokens::CAPTION))
            .font_weight(if active {
                gpui::FontWeight::SEMIBOLD
            } else {
                gpui::FontWeight::NORMAL
            })
            .text_color(rgb(if active { ACCENT } else { 0x374151 }))
            .child(label),
        cx.listener(move |this, _: &gpui::ClickEvent, window, cx| {
            this.switch_center_view(view, window, cx);
        }),
    )
    .into_any_element()
}

fn window_toolbar_button(
    label: &'static str,
    selector: &'static str,
    action: impl Fn(&mut HeronApp, &mut Window, &mut Context<HeronApp>) + 'static,
    cx: &mut Context<HeronApp>,
) -> AnyElement {
    design::controls::press_button(
        div()
            .id(selector)
            .debug_selector(move || selector.to_string())
            .role(gpui::Role::Button)
            .aria_label(label)
            .px_2()
            .py(px(design::tokens::GRID))
            .rounded(px(design::tokens::CONTROL_RADIUS))
            .border_1()
            .border_color(rgba(design::tokens::BORDER_RGBA))
            .bg(rgb(PANEL))
            .hover(|style| style.bg(rgba(design::tokens::HOVER_RGBA)))
            .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                window.prevent_default()
            })
            .cursor_pointer()
            .text_size(px(design::tokens::CAPTION))
            .text_color(rgb(0x374151))
            .child(label),
        cx.listener(move |this, _: &gpui::ClickEvent, window, cx| action(this, window, cx)),
    )
    .into_any_element()
}

fn rendered_page_image(rendered: RenderedPage) -> Result<Arc<RenderImage>, String> {
    let mut buffer = image::RgbaImage::from_raw(rendered.width, rendered.height, rendered.rgba)
        .filter(|image| {
            image.as_raw().len() == image.width() as usize * image.height() as usize * 4
        })
        .ok_or_else(|| "PDF 渲染器返回了无效的 RGBA 缓冲区".to_string())?;
    for pixel in buffer.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Ok(Arc::new(RenderImage::new([image::Frame::new(buffer)])))
}

fn resolve_pdf_path(session: Option<&ProjectSession>, path: &str) -> Result<PathBuf, String> {
    let session = session.ok_or_else(|| "项目尚未打开".to_string())?;
    let full_path = std::fs::canonicalize(session.root().join(path))
        .map_err(|error| format!("无法打开 PDF {path}：{error}"))?;
    if !full_path.starts_with(session.root()) || !full_path.is_file() {
        return Err(format!("PDF 路径不在当前项目内：{path}"));
    }
    Ok(full_path)
}

/// 启动首屏优先打开的论文：`papers/` 下第一份存在的 PDF。
/// `theory/links.yaml` 里已有区域的那份优先（说明它是被用过的论文），其余按文件名排序。
fn paper_pdf(session: &ProjectSession) -> Option<String> {
    let listing = session.list_directory("papers").ok()?;
    if listing.truncated {
        return None;
    }
    let mut papers: Vec<String> = listing
        .entries
        .into_iter()
        .filter(|entry| {
            !entry.is_dir
                && entry.name.to_ascii_lowercase().ends_with(".pdf")
                && session.root().join(&entry.path).is_file()
        })
        .map(|entry| entry.path)
        .collect();
    papers.sort();
    let regions = &session.registry().file.regions;
    papers
        .iter()
        .find(|path| {
            regions
                .iter()
                .any(|region| !region.muted && &region.theory.path == *path)
        })
        .or_else(|| papers.first())
        .cloned()
}

fn theory_markdown(session: &ProjectSession) -> Option<String> {
    let listing = session.list_directory("theory").ok()?;
    listing
        .entries
        .into_iter()
        .find(|entry| !entry.is_dir && entry.name.to_ascii_lowercase().ends_with(".md"))
        .map(|entry| entry.path)
}

fn truncate_text(text: &str, limit: usize) -> String {
    let trimmed = text.trim();
    let mut chars = trimmed.chars();
    let collected: String = chars.by_ref().take(limit).collect();
    if chars.next().is_some() {
        format!("{collected}…")
    } else {
        collected
    }
}

fn normalize_path(path: &str) -> String {
    path.replace('\\', "/").to_ascii_lowercase()
}

fn cursor_position_for(editor: &EditorDocument, anchor: Option<Position>) -> Position {
    let selection = editor.selection();
    if selection.start == selection.end {
        return selection.end;
    }
    match anchor {
        Some(anchor) if anchor == selection.start => selection.end,
        Some(anchor) if anchor == selection.end => selection.start,
        _ => selection.end,
    }
}

fn editor_line_char_len(editor: &EditorDocument, line: usize) -> usize {
    editor
        .line_text(line)
        .map(|text| text.chars().count())
        .unwrap_or(0)
}

fn is_word_char(character: char) -> bool {
    character.is_alphanumeric() || character == '_'
}

fn normalize_line_endings(text: &str, crlf: bool) -> String {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    if crlf {
        normalized.replace('\n', "\r\n")
    } else {
        normalized
    }
}

fn byte_index_for_column(line_text: &str, column: usize) -> usize {
    if column == 0 {
        return 0;
    }
    line_text
        .char_indices()
        .nth(column)
        .map(|(index, _)| index)
        .unwrap_or(line_text.len())
}

fn byte_index_to_column(line_text: &str, byte_index: usize) -> usize {
    let byte_index = byte_index.min(line_text.len());
    line_text
        .get(..byte_index)
        .map(|prefix| prefix.chars().count())
        .unwrap_or_else(|| {
            line_text
                .char_indices()
                .take_while(|(index, _)| *index < byte_index)
                .count()
        })
}

fn previous_char_boundary(text: &str, offset: usize) -> usize {
    text.char_indices()
        .rev()
        .find_map(|(index, _)| (index < offset).then_some(index))
        .unwrap_or(0)
}

fn next_char_boundary(text: &str, offset: usize) -> usize {
    text.char_indices()
        .find_map(|(index, character)| (index >= offset).then_some(index + character.len_utf8()))
        .unwrap_or(text.len())
}

fn offset_from_utf16(text: &str, offset: usize) -> usize {
    let mut utf8_offset = 0;
    let mut utf16_count = 0;
    for character in text.chars() {
        if utf16_count >= offset {
            break;
        }
        utf16_count += character.len_utf16();
        utf8_offset += character.len_utf8();
    }
    utf8_offset
}

fn offset_to_utf16(text: &str, offset: usize) -> usize {
    let mut utf16_offset = 0;
    let mut utf8_count = 0;
    for character in text.chars() {
        if utf8_count >= offset {
            break;
        }
        utf8_count += character.len_utf8();
        utf16_offset += character.len_utf16();
    }
    utf16_offset
}

fn is_markdown_path(path: &str) -> bool {
    let lowercase = path.to_ascii_lowercase();
    lowercase.ends_with(".md") || lowercase.ends_with(".markdown")
}

fn kind_label(kind: RegionKind) -> &'static str {
    match kind {
        RegionKind::Assumption => "假设",
        RegionKind::Definition => "定义",
        RegionKind::Derivation => "推导",
        RegionKind::Objective => "目标",
        RegionKind::Algorithm => "算法",
        RegionKind::Experiment => "实验",
        RegionKind::Caveat => "注意事项",
        RegionKind::Other => "其他",
    }
}

fn role_label(role: heron_domain::Role) -> &'static str {
    match role {
        heron_domain::Role::Implements => "实现",
        heron_domain::Role::Assumes => "假设",
        heron_domain::Role::Validates => "验证",
        heron_domain::Role::Caveat => "注意",
        heron_domain::Role::Reference => "引用",
    }
}

fn source_label(source: heron_domain::Source) -> &'static str {
    match source {
        heron_domain::Source::User => "用户",
        heron_domain::Source::Agent => "Agent",
        heron_domain::Source::Import => "导入",
    }
}

/// 状态栏警告徽标：只要存在 warning 就显示，跳过条数仅在确实跳过了记录时附带。
/// 读侧修数（如越界连线色回退）不会跳过记录，但它必须可见。
fn status_warning_badge(warnings: usize, skipped: u32) -> String {
    if warnings == 0 && skipped == 0 {
        return String::new();
    }
    if skipped > 0 {
        format!(" · 警告 {}（跳过 {} 条）", warnings, skipped)
    } else {
        format!(" · 警告 {warnings}")
    }
}

fn review_label(review: heron_domain::Review) -> &'static str {
    match review {
        heron_domain::Review::Draft => "草稿",
        heron_domain::Review::Confirmed => "已确认",
    }
}

#[cfg(test)]
mod snapshot_tests;
#[cfg(test)]
mod tests;
