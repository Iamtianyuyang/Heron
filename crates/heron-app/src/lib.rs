pub mod agent;
pub mod algorithms;
pub mod code_memory;
pub mod code_symbols;
pub mod error;
pub mod experiments;
pub mod files;
pub mod project_lock;
pub mod research_archive;
pub mod search;
pub mod search_symbols;
pub mod session;
pub mod settings;
pub mod snapshots;
pub mod writing;

pub use agent::{
    apply_agent_change, detect_local_agents, normalize_change_path, runtime_def, AgentContext,
    AgentEvent, AgentRunRequest, AgentRunToken, AppliedAgentChange, LocalAgent, PermissionPolicy,
    Runtime, RuntimeDef, SessionConfigSelection, AGENT_FINISHED_EVENT, AGENT_STARTED_EVENT,
    MAX_AGENT_TEXT_FILE_BYTES, RUNTIME_DEFS,
};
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
pub use error::AppError;
pub use experiments::{
    ExperimentArtifactData, ExperimentArtifactView, ExperimentConfigView, ExperimentContext,
    ExperimentEventView, ExperimentFailureView, ExperimentInputSelection, ExperimentMetricView,
    ExperimentOutputView, ExperimentParameterView, ExperimentRunView, MAX_ARTIFACT_BYTES,
    MAX_EXPERIMENT_BYTES, MAX_INPUT_FILE_BYTES, MAX_LOG_BYTES,
};
pub use files::{
    list_directory, read_text_file, DirectoryContext, DirectoryCursor, DirectoryListing,
    DirectoryPage, TextDocument, TreeEntry, MAX_TEXT_BYTES,
};
pub use heron_domain::links::{
    CodeAnchor, FrameEndpoint, FrameOwner, FramePort, FramePortSet, FrameSide, PortBinding,
};
pub use heron_store::{
    CollapsedPane, ReadingPairPreference, SidebarLayout, SplitLayout, StrokeMode,
};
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
pub use session::research_copy::checkpoint::{
    CheckpointInput, CheckpointLocation, CheckpointResume, ResearchCheckpoint,
};
pub use session::research_copy::{ResearchCopyContext, ResearchCopyPlan, ResearchCopyReceipt};
pub use session::{
    default_data_dir, open_project, same_code_block, AnnotationChange, AnnotationColor,
    AnnotationPoint, AnnotationRect, AnnotationShape, BlockEdit, BlockTarget, CodeFrameEdit,
    CodeFramePreview, CodeFrameRange, FramePortReceipt, PdfAnnotation, PdfAnnotationDraft,
    PdfAreaEdit, PreferenceResult, PreferenceWrite, ProjectSession, ReadingPositionResult,
    ReadingPositionWrite, ReadingSelectionWrite, SourceDraft, SourceDraftWrite, StickyAnchor,
    StickyChange, StickyNote, StickyReceipt, StickyStamp, StickyWrite, ANNOTATION_PPM,
};
pub use settings::{python_setting, set_python_interpreter, stored_python_path};
pub use snapshots::{
    ProjectSnapshot, SnapshotChange, SnapshotChangeKind, SnapshotContext, SnapshotDiff,
    SnapshotPair, SnapshotRestore, LOCAL_COPY_DIR, MAX_PROJECT_MANIFEST_BYTES,
    MAX_SNAPSHOT_RESTORE_BYTES,
};
pub use writing::{
    clean_markdown, draft_path, validate_draft_title, DraftDocument, DraftEntry, DraftListing,
    WritingContext, DRAFT_CONFLICT_MESSAGE, DRAFT_EXISTS_MESSAGE, INVALID_DRAFT_TITLE_MESSAGE,
    MAX_DRAFTS, MAX_DRAFT_TITLE_BYTES, MAX_WRITING_BYTES, WRITING_DIR, WRITING_TOO_LARGE_MESSAGE,
};
