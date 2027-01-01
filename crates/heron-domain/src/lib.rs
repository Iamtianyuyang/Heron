pub mod exclusions;
pub mod failure;
pub mod links;
pub mod paths;
pub mod project;
pub mod selection;

pub mod yaml_guard;

pub use exclusions::{is_index_excluded_dir, is_runtime_dir, INDEX_ONLY_DIRS, RUNTIME_DIRS};
pub use failure::{accept_generation, AppError, Conflict, Failure};
pub use links::{
    association_identity, compare_code_blocks, compare_evidence, compare_frame_links,
    compare_frame_ports, compare_links, compare_port_bindings, compare_regions, links_yaml,
    parse_links, parse_links_lenient, sanitize_frame_link_color, CodeAnchor, CodeBlock, Evidence,
    FrameEndpoint, FrameLink, FrameOwner, FramePort, FramePortSet, FrameSide, Link, LinksFile,
    PageArea, PortBinding, QuoteAnchor, Region, RegionKind, Review, Role, Source, TheoryAnchor,
    TheoryRange, CUSTOM_PORTS_SCHEMA, DRAWING_SCHEMA, FRAME_LINKS_SCHEMA, LINKS_PATH, LINKS_SCHEMA,
    MAX_FRAME_PORTS, MAX_FRAME_PORTS_PER_OWNER,
};
pub use paths::{
    decode_relative_path, encode_component, is_safe_relative, is_safe_relative_path, relative_path,
};
pub use project::{parse_project_manifest, ProjectManifest, PROJECT_DIRS, PROJECT_SCHEMA_VERSION};
pub use selection::{
    clip, code_anchor_label, encode_selection_material, link_pair_label, snapshot_title,
    theory_item_label, CodeAnchorView, CodeOrigin, CodeRangeItem, CurrentSelectionSnapshot,
    FrameLinkItem, LinkItem, LinkOrigin, QuoteView, SelectionCodeRef, SelectionPairing,
    SelectionPaperRef, TheoryAnchorView, TheoryOrigin, TheoryRangeItem, MAX_SELECTION_TEXT,
    SELECTION_FORMAT,
};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
