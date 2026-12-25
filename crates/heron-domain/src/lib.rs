pub mod discovery;
pub mod exclusions;
pub mod experiment;
pub mod links;
pub mod manifest;
pub mod parameters;
pub mod paths;
pub mod project;
pub mod protocol;
pub mod selection;

pub mod yaml_guard;

pub use discovery::{discover_plugins, DiscoveredPlugin, DiscoveryReport, PluginLoadError};
pub use exclusions::{is_index_excluded_dir, is_runtime_dir, INDEX_ONLY_DIRS, RUNTIME_DIRS};
pub use experiment::{project_manifest_id, ProjectExperimentManifest, EXPERIMENT_PATH};
pub use links::{
    links_yaml, parse_links, parse_links_lenient, CodeAnchor, FrameEndpoint, FrameOwner, FramePort,
    FramePortSet, FrameSide, Link, LinksFile, PortBinding, QuoteAnchor, Region, RegionKind, Review,
    Role, Source, TheoryAnchor, TheoryRange, CUSTOM_PORTS_SCHEMA, LINKS_PATH, LINKS_SCHEMA,
    MAX_FRAME_PORTS, MAX_FRAME_PORTS_PER_OWNER,
};
pub use manifest::{
    CheckOp, CheckSpec, OutputSpec, PluginManifest, Runner, Science, ValidationIssue,
    ValidationSpec, DEFAULT_TIMEOUT_SECONDS, MAX_PLUGIN_ID_CHARS, MAX_TIMEOUT_SECONDS,
    SUPPORTED_SCHEMA_VERSION,
};
pub use parameters::{BooleanSpec, EnumSpec, FileSpec, NumericSpec, ParameterSpec, StringSpec};
pub use paths::{
    decode_relative_path, encode_component, is_safe_relative, is_safe_relative_path, relative_path,
};
pub use project::{parse_project_manifest, ProjectManifest, PROJECT_DIRS, PROJECT_SCHEMA_VERSION};
pub use protocol::{
    validate_event_sequence, ArtifactRef, EventLine, EventType, ResultManifest, RunConfig,
    PROTOCOL_SCHEMA_VERSION,
};
pub use selection::{
    code_anchor_label, encode_selection_material, link_pair_label, snapshot_title,
    theory_item_label, CodeAnchorView, CodeOrigin, CodeRangeItem, CurrentSelectionSnapshot,
    FrameLinkItem, LinkItem, LinkOrigin, QuoteView, SelectionCodeRef, SelectionPairing,
    SelectionPaperRef, TheoryAnchorView, TheoryOrigin, TheoryRangeItem, MAX_SELECTION_TEXT,
    SELECTION_FORMAT,
};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
