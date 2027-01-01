pub mod algorithms;
pub mod code_memory;
pub mod code_symbols;
pub mod files;
pub mod inspector;
pub mod latex;
pub mod project_lock;
pub mod research_archive;
pub mod search;
pub mod search_symbols;
pub mod session;
pub mod settings;
pub mod snapshots;
pub mod startup;
pub mod text;
pub mod writing;

pub use algorithms::{
    build_algorithm_index_from_entries, build_project_algorithm_index,
    build_project_algorithm_index_with_options, candidate_terms, filter_modules, load_code_roots,
    memory_candidates, merge_code_candidates, module_matches, suggest_code_candidates,
    suggest_index_candidates, AlgorithmCounts, AlgorithmIndex, AlgorithmIndexOptions,
    AlgorithmInterface, AlgorithmModule, AlgorithmStatusFilter, AlgorithmTreeEntry, CodeCandidate,
    InterfaceParameter, LinkState, ModuleStatus, ParameterKind, TheoryReference, UnregisteredFile,
    ValidationReference, DEFAULT_FILE_LIMIT, MAX_REFERENCES_PER_MODULE, MAX_REFERENCES_PER_SYMBOL,
    MAX_UNREGISTERED_PREVIEW,
};
pub use code_memory::{
    discover_binary, CodeLocation, CodeMemory, Outline, OutlineSymbol, Status, BINARY_ENV,
    BINARY_STEM, CACHE_ENV,
};
pub use code_symbols::{
    code_language_label, code_symbol_kind_label, extract_code_symbols, filter_code_symbols,
    has_cbm_source_extension, outline_report_from_memory, CodeSymbol, CodeSymbolKind,
    CodeSymbolLanguage, CodeSymbolReport,
};
pub use files::{
    list_directory, read_text_file, DirectoryContext, DirectoryCursor, DirectoryListing,
    DirectoryPage, TextDocument, TreeEntry, MAX_TEXT_BYTES,
};
pub use heron_domain::AppError;
pub use heron_domain::{
    CodeAnchor, FrameEndpoint, FrameOwner, FramePort, FramePortSet, FrameSide, PortBinding,
};
pub use heron_store::{
    CollapsedPane, ReadingPairPreference, SidebarLayout, SplitLayout, StrokeMode,
};
pub use inspector::{
    clamp_char_boundary, generate_record_id, sanitize_limited, sanitize_single_line,
    single_line_display, truncate_utf8_bytes, InspectorEdit, InspectorField, MAX_LABEL_BYTES,
    MAX_NOTE_BYTES, MAX_SUMMARY_BYTES, REGION_KINDS, ROLES,
};
pub use latex::{compile, Build, Location};
pub use project_lock::ProjectLock;
pub use research_archive::{
    validate_research_archive, ResearchArchivePlan, ResearchArchiveReceipt, ResearchArchiveSummary,
    MAX_RESEARCH_ARCHIVE_RECORDS, MAX_RESEARCH_ARCHIVE_SETS, MAX_RESEARCH_RECORDS_BYTES,
};
pub use search::{
    search_project, search_project_paths, search_project_with_buffers, PathSearchEntry,
    PathSearchResult, SearchHit,
};
pub use search_symbols::{
    search_project_symbols, search_regions, RegionSearchHit, SymbolHit, SymbolSearchResult,
};
pub use session::associations;
pub use session::research_copy::checkpoint::{
    CheckpointInput, CheckpointLocation, CheckpointResume, ResearchCheckpoint,
};
pub use session::research_copy::{ResearchCopyContext, ResearchCopyPlan, ResearchCopyReceipt};
pub use session::{
    default_data_dir, is_identifier_continue, is_identifier_start, open_project, same_code_block,
    AnnotationChange, AnnotationColor, AnnotationPoint, AnnotationReceipt, AnnotationRect,
    AnnotationShape, BlockEdit, BlockTarget, CodeFrameEdit, CodeFramePreview, CodeFrameRange,
    FramePortReceipt, MarginChange, MarginPositionReceipt, PaperBlockReceipt, PaperBlockWrite,
    PdfAnnotation, PdfAnnotationDraft, PdfAreaEdit, PdfAreaReceipt, PreferenceResult,
    PreferenceWrite, ProjectSession, ReadingPositionResult, ReadingPositionWrite,
    ReadingSelectionWrite, SourceDraft, SourceDraftWrite, StickyAnchor, StickyChange, StickyNote,
    StickyReceipt, StickyStamp, StickyWrite, ANNOTATION_PPM,
};
pub use settings::{
    load_tool_style, load_ui_settings, save_code_font_size, save_nav_font, save_reading_sidebar,
    save_tool_style, save_ui_settings, TitleBarStyle, UiSettings,
};
pub use snapshots::{
    diff_rows, ProjectSnapshot, SnapshotChange, SnapshotChangeKind, SnapshotContext, SnapshotDiff,
    SnapshotDiffRow, SnapshotPair, SnapshotRestore, DIFF_LINE_LIMIT, LOCAL_COPY_DIR,
    MAX_PROJECT_MANIFEST_BYTES, MAX_SNAPSHOT_RESTORE_BYTES,
};
pub use startup::{initial_project, paper_pdf, resolve_project_path, theory_markdown};
pub use text::{normalize_path, truncate_chars};
pub use writing::{
    clean_markdown, draft_path, validate_draft_title, DraftDocument, DraftEntry, DraftListing,
    WritingContext, DRAFT_CONFLICT_MESSAGE, DRAFT_EXISTS_MESSAGE, INVALID_DRAFT_TITLE_MESSAGE,
    MAX_DRAFTS, MAX_DRAFT_TITLE_BYTES, MAX_WRITING_BYTES, WRITING_DIR, WRITING_TOO_LARGE_MESSAGE,
};
