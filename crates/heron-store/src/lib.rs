pub mod db;
pub mod paper;
pub mod workcopy;
pub mod workspace;

pub use db::Database;
pub use workcopy::snapshot;
pub use workcopy::snapshot::Snapshot;
pub use workspace::{
    AnnotationChange, AnnotationColor, AnnotationPoint, AnnotationRect, AnnotationShape,
    CollapsedPane, CustomPortsState, HistoryChanges, HistoryEntity, HistoryEntityKind,
    HistoryEntry, LoadedRegistry, MarginPosition, PdfAnnotation, PdfAnnotationDraft,
    PortBindingUpdate, ProjectState, ReadingPairPreference, ReadingPosition, ReadingPreferences,
    ReadingSelection, ReadingState, SidebarLayout, SourceDraft, SourceDraftPath, SplitLayout,
    StickyAnchor, StickyChange, StickyNote, StrokeMode, WorkspaceConflict, WorkspaceError,
    YamlExportResult, YamlImportResult, ANNOTATION_PPM, WORKSPACE_SCHEMA_VERSION,
};

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

// The walk skips runtime and build directories with the same rule the symbol
// index uses (`heron_domain::exclusions`), so a revision and the index keyed
// by it always read the same tree.

/// Runtime lock file held in an open project root while Heron uses it.
///
/// It is not project content: it changes every session, and on Windows its
/// mandatory byte-range lock makes it unreadable while the project is open.
/// The content hash and the Git dirty flag both exclude it.
pub const PROJECT_LOCK_FILE: &str = ".heron.lock";

mod git_state;
mod hash;
mod limits;
mod revision;

pub use git_state::{discover_repo, project_git_state, ProjectGitState};
pub(crate) use hash::content_hash_with;
pub use hash::{content_hash, sha256_hex};
pub use revision::{project_revision, revision, Revision, RevisionKind};

#[cfg(test)]
mod tests;
