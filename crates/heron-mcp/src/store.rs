use std::path::{Path, PathBuf};

use heron_domain::links::{Link, Region, Review, Role};
use heron_store::{Database, LoadedRegistry, ProjectState, WorkspaceError};

pub struct SnapshotStore {
    root: PathBuf,
    data_dir: PathBuf,
    database: Database,
    allow_write: bool,
}

#[derive(Debug)]
pub enum SnapshotError {
    WriteDisabled,
    NotRegistered,
    NotLoaded,
    NotFound,
    Invalid(String),
    Unavailable,
    Conflict { expected: u64, actual: u64 },
}

#[derive(Debug, Default)]
pub struct LinkPatch {
    pub note: Option<String>,
    pub review: Option<Review>,
    pub muted: Option<bool>,
    pub role: Option<Role>,
}

#[derive(Debug, Default)]
pub struct RegionPatch {
    pub label: Option<String>,
    pub summary: Option<String>,
    pub review: Option<Review>,
    pub muted: Option<bool>,
    pub color: Option<u8>,
}

pub enum UpdatedRecord {
    Link(Link),
    Region(Region),
}

pub struct WriteOutcome {
    pub project_key: String,
    pub state: ProjectState,
    pub record: UpdatedRecord,
}

impl SnapshotStore {
    pub fn new(root: PathBuf, data_dir: &Path, allow_write: bool) -> Result<Self, SnapshotError> {
        let database = Database::open_read_only(data_dir.join("heron.db"))
            .map_err(|_| SnapshotError::Unavailable)?;
        Ok(Self {
            root,
            data_dir: data_dir.to_path_buf(),
            database,
            allow_write,
        })
    }

    pub fn write_enabled(&self) -> bool {
        self.allow_write
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn snapshot(&self) -> Result<LoadedRegistry, SnapshotError> {
        load_snapshot(&self.database, &self.root)
    }

    pub fn update_link(
        &self,
        id: &str,
        expected_revision: u64,
        patch: LinkPatch,
    ) -> Result<WriteOutcome, SnapshotError> {
        let database = self.writable_database()?;
        let (state, mut file) = load_writable(&database, &self.root)?;
        require_revision(&state, expected_revision)?;
        let link = file
            .links
            .iter_mut()
            .find(|link| link.id == id)
            .ok_or(SnapshotError::NotFound)?;
        if let Some(note) = patch.note {
            link.note = note;
        }
        if let Some(review) = patch.review {
            link.review = review;
        }
        if let Some(muted) = patch.muted {
            link.muted = muted;
        }
        if let Some(role) = patch.role {
            link.role = role;
        }
        link.validate().map_err(SnapshotError::Invalid)?;
        let updated = link.clone();
        let new_state = database
            .upsert_link(&state.project_key, expected_revision, &updated)
            .map_err(map_workspace_error)?;
        Ok(WriteOutcome {
            project_key: state.project_key,
            state: new_state,
            record: UpdatedRecord::Link(updated),
        })
    }

    pub fn update_region(
        &self,
        id: &str,
        expected_revision: u64,
        patch: RegionPatch,
    ) -> Result<WriteOutcome, SnapshotError> {
        let database = self.writable_database()?;
        let (state, mut file) = load_writable(&database, &self.root)?;
        require_revision(&state, expected_revision)?;
        let region = file
            .regions
            .iter_mut()
            .find(|region| region.id == id)
            .ok_or(SnapshotError::NotFound)?;
        if let Some(label) = patch.label {
            region.label = label;
        }
        if let Some(summary) = patch.summary {
            region.summary = summary;
        }
        if let Some(review) = patch.review {
            region.review = review;
        }
        if let Some(muted) = patch.muted {
            region.muted = muted;
        }
        if let Some(color) = patch.color {
            region.color = Some(color);
        }
        region.validate().map_err(SnapshotError::Invalid)?;
        let updated = region.clone();
        let new_state = database
            .upsert_region(&state.project_key, expected_revision, &updated)
            .map_err(map_workspace_error)?;
        Ok(WriteOutcome {
            project_key: state.project_key,
            state: new_state,
            record: UpdatedRecord::Region(updated),
        })
    }

    fn writable_database(&self) -> Result<Database, SnapshotError> {
        if !self.allow_write {
            return Err(SnapshotError::WriteDisabled);
        }
        let path = self.data_dir.join("heron.db");
        if !path.is_file() {
            return Err(SnapshotError::Unavailable);
        }
        Database::open(path).map_err(|_| SnapshotError::Unavailable)
    }
}

fn load_snapshot(database: &Database, root: &Path) -> Result<LoadedRegistry, SnapshotError> {
    let state = database
        .project_state_by_root(root)
        .map_err(|_| SnapshotError::Unavailable)?
        .ok_or(SnapshotError::NotRegistered)?;
    if !state.loaded {
        return Err(SnapshotError::NotLoaded);
    }
    let loaded = database
        .load_registry(&state.project_key)
        .map_err(|_| SnapshotError::Unavailable)?;
    loaded.file.validate().map_err(SnapshotError::Invalid)?;
    Ok(loaded)
}

fn load_writable(
    database: &Database,
    root: &Path,
) -> Result<(ProjectState, heron_domain::links::LinksFile), SnapshotError> {
    let state = database
        .project_state_by_root(root)
        .map_err(|_| SnapshotError::Unavailable)?
        .ok_or(SnapshotError::NotRegistered)?;
    if !state.loaded {
        return Err(SnapshotError::NotLoaded);
    }
    let loaded = database
        .load_registry(&state.project_key)
        .map_err(|_| SnapshotError::Unavailable)?;
    loaded.file.validate().map_err(SnapshotError::Invalid)?;
    Ok((state, loaded.file))
}

fn require_revision(state: &ProjectState, expected: u64) -> Result<(), SnapshotError> {
    if state.registry_revision == expected {
        Ok(())
    } else {
        Err(SnapshotError::Conflict {
            expected,
            actual: state.registry_revision,
        })
    }
}

fn map_workspace_error(error: WorkspaceError) -> SnapshotError {
    match error {
        WorkspaceError::StaleRevision { expected, actual } => {
            SnapshotError::Conflict { expected, actual }
        }
        WorkspaceError::NotFound(_) => SnapshotError::NotFound,
        WorkspaceError::Validation(message) => SnapshotError::Invalid(message),
        WorkspaceError::Conflict(conflict) => SnapshotError::Invalid(conflict.message),
        WorkspaceError::Io(_) | WorkspaceError::Database(_) => SnapshotError::Unavailable,
    }
}
