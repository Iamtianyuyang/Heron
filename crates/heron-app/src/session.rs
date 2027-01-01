use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use heron_domain::{
    compare_code_blocks, compare_evidence, compare_frame_links, compare_links, compare_regions,
    CodeBlock, Evidence, FrameLink, Link, Region,
};
pub use heron_store::{
    AnnotationChange, AnnotationColor, AnnotationPoint, AnnotationRect, AnnotationShape,
    PdfAnnotation, PdfAnnotationDraft, ANNOTATION_PPM,
};
use heron_store::{
    Database, HistoryEntry, LoadedRegistry, MarginPosition, ProjectState, ReadingPosition,
    ReadingSelection, ReadingState, StrokeMode, WorkspaceError, YamlExportResult, YamlImportResult,
};

use crate::files::{self, DirectoryListing, TextDocument};
use crate::project_lock::ProjectLock;
use crate::writing::WritingContext;
use heron_domain::AppError;

mod annotations;
pub mod associations;
pub use annotations::{AnnotationReceipt, AnnotationStamp, AnnotationWrite};
mod blocks;
pub use blocks::selection::{is_identifier_continue, is_identifier_start};
pub use blocks::{
    same_code_block, BlockEdit, BlockTarget, CodeFrameEdit, CodeFramePreview, CodeFrameRange,
    FramePortReceipt, PaperBlockReceipt, PaperBlockWrite,
};
mod history;
mod margin;
pub use margin::{MarginChange, MarginPositionReceipt, MarginPositionWrite};
mod pdf_area;
pub use pdf_area::{PdfAreaEdit, PdfAreaReceipt, PdfAreaWrite};
mod preferences;
pub use preferences::{PreferenceResult, PreferenceWrite};
mod reading_position;
pub use reading_position::{ReadingPositionResult, ReadingPositionWrite, ReadingSelectionWrite};
mod region_link;
mod registry_write;
pub mod research_copy;
mod source_drafts;
pub use heron_store::SourceDraft;
pub use source_drafts::SourceDraftWrite;
mod stickies;
pub use heron_store::{StickyAnchor, StickyChange, StickyNote};
pub use stickies::{StickyReceipt, StickyStamp, StickyWrite};

static NEXT_GENERATION: AtomicU64 = AtomicU64::new(1);

pub fn default_data_dir() -> PathBuf {
    if let Some(path) = std::env::var_os("HERON_DATA_DIR") {
        return PathBuf::from(path);
    }
    #[cfg(windows)]
    if let Some(appdata) = std::env::var_os("APPDATA") {
        return PathBuf::from(appdata).join("dev.heron.desktop");
    }
    if let Some(xdg) = std::env::var_os("XDG_DATA_HOME") {
        return PathBuf::from(xdg).join("dev.heron.desktop");
    }
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home)
            .join(".local")
            .join("share")
            .join("dev.heron.desktop");
    }
    PathBuf::from(".heron-data")
}

pub struct ProjectSession {
    root: PathBuf,
    data_dir: PathBuf,
    database: Database,
    project_key: String,
    generation: u64,
    lock: Option<(Arc<ProjectLock>, Arc<()>)>,
    draft_writes: source_drafts::DraftWrites,
    checkpoint_revision: Arc<Mutex<u64>>,
    state: ProjectState,
    registry: LoadedRegistry,
    margin_positions: Vec<MarginPosition>,
    stickies: Vec<StickyNote>,
    annotations: Vec<PdfAnnotation>,
    preferences: preferences::Preferences,
    reading: reading_position::Queue,
    warnings: Vec<String>,
    skipped_records: u32,
}

pub fn open_project(root: &Path, data_dir: &Path) -> Result<ProjectSession, AppError> {
    let canonical = fs::canonicalize(root)
        .map_err(|error| AppError::Io(format!("cannot resolve project root: {error}")))?;
    if !canonical.is_dir() {
        return Err(AppError::Validation(format!(
            "项目路径不是目录：{}",
            canonical.display()
        )));
    }
    let lock = ProjectLock::acquire(&canonical)?;
    let database = Database::open(data_dir.join("heron.db")).map_err(WorkspaceError::Database)?;
    let initial = database.ensure_project(&canonical)?;
    let mut warnings = Vec::new();
    let mut skipped_records = 0;
    if !initial.loaded {
        let imported = database.import_links_yaml(&initial.project_key, None)?;
        warnings = imported.warnings;
        skipped_records = imported.skipped_records;
    }
    let registry = database.load_registry(&initial.project_key)?;
    // 打开已存在的项目不会重新导入 YAML，读侧修数（如越界连线色回退）
    // 的 warning 只能从 registry 带上来，和导入警告共用同一个通道。
    warnings.extend(registry.warnings.iter().cloned());
    let margin_positions = database.load_margin_positions(&initial.project_key)?;
    let stickies =
        database.load_stickies(&initial.project_key, registry.state.registry_revision)?;
    let annotations =
        database.load_annotations(&initial.project_key, registry.state.registry_revision)?;
    let preferences = database.reading_preferences(&initial.project_key)?;
    let pairs = database.reading_pairs(&initial.project_key)?;
    let layouts = database.wire_layouts(&initial.project_key)?;
    let state = registry.state.clone();
    let generation = NEXT_GENERATION.fetch_add(1, Ordering::SeqCst);
    Ok(ProjectSession {
        root: canonical,
        data_dir: data_dir.to_path_buf(),
        database,
        project_key: initial.project_key,
        generation,
        lock: Some((Arc::new(lock), Arc::new(()))),
        draft_writes: source_drafts::DraftWrites::default(),
        checkpoint_revision: Arc::new(Mutex::new(0)),
        state,
        registry,
        margin_positions,
        stickies,
        annotations,
        preferences: preferences::Preferences::new(preferences, pairs, layouts),
        reading: reading_position::Queue::default(),
        warnings,
        skipped_records,
    })
}

impl ProjectSession {
    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub fn project_key(&self) -> &str {
        &self.project_key
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn state(&self) -> &ProjectState {
        &self.state
    }

    pub fn registry(&self) -> &LoadedRegistry {
        &self.registry
    }

    pub fn margin_positions(&self) -> &[MarginPosition] {
        &self.margin_positions
    }

    pub fn margin_position(&self, document_path: &str, note_key: &str) -> Option<&MarginPosition> {
        let index =
            history::position_index(&self.margin_positions, document_path, note_key).ok()?;
        self.margin_positions.get(index)
    }

    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    pub fn skipped_records(&self) -> u32 {
        self.skipped_records
    }

    pub fn accept_generation(&self, generation: u64) -> Result<(), AppError> {
        if generation == self.generation {
            Ok(())
        } else {
            Err(AppError::StaleGeneration {
                expected: generation,
                current: self.generation,
            })
        }
    }

    pub fn list_directory(&self, relative: &str) -> Result<DirectoryListing, AppError> {
        files::list_directory(&self.root, relative)
    }

    pub fn directory_context(&self) -> files::DirectoryContext {
        files::DirectoryContext {
            root: self.root.clone(),
            generation: self.generation,
            session: self
                .lock
                .as_ref()
                .map(|(_, owner)| Arc::downgrade(owner))
                .unwrap_or_default(),
        }
    }

    pub fn read_text_file(&self, relative: &str) -> Result<TextDocument, AppError> {
        files::read_text_file(&self.root, relative)
    }

    pub fn reading_state(&self) -> Result<ReadingState, AppError> {
        Ok(self.database.reading_state(&self.project_key)?)
    }

    pub fn save_reading_position(
        &self,
        document_path: &str,
        line: u32,
        pdf_page: Option<u32>,
    ) -> Result<ReadingPosition, AppError> {
        self.require_reading_idle()?;
        Ok(self
            .database
            .save_reading_position(&self.project_key, document_path, line, pdf_page)?)
    }

    pub fn save_reading_selection(
        &self,
        document_path: Option<&str>,
        region_id: Option<&str>,
        link_id: Option<&str>,
    ) -> Result<ReadingSelection, AppError> {
        self.require_reading_idle()?;
        Ok(self.database.save_reading_selection(
            &self.project_key,
            document_path,
            region_id,
            link_id,
        )?)
    }

    pub fn search_project(
        &self,
        query: &str,
        limit: Option<usize>,
    ) -> Result<Vec<crate::search::SearchHit>, AppError> {
        crate::search::search_project(&self.root, query, limit)
    }

    pub fn search_project_paths(
        &self,
        query: &str,
        directory: Option<&str>,
        limit: Option<usize>,
    ) -> Result<crate::search::PathSearchResult, AppError> {
        crate::search::search_project_paths(&self.root, query, directory, limit)
    }

    pub fn search_project_symbols(
        &self,
        query: &str,
        limit: Option<usize>,
    ) -> Result<crate::search_symbols::SymbolSearchResult, AppError> {
        crate::search_symbols::search_project_symbols(&self.root, query, limit)
    }

    pub fn search_project_regions(
        &self,
        query: &str,
        limit: Option<usize>,
    ) -> Result<Vec<crate::search_symbols::RegionSearchHit>, AppError> {
        crate::search_symbols::search_regions(&self.registry.file.regions, query, limit)
    }

    pub fn reload(&mut self) -> Result<(), AppError> {
        let loaded = self.database.load_registry(&self.project_key)?;
        let margin_positions = self.database.load_margin_positions(&self.project_key)?;
        let stickies = self
            .database
            .load_stickies(&self.project_key, loaded.state.registry_revision)?;
        let annotations = self
            .database
            .load_annotations(&self.project_key, loaded.state.registry_revision)?;
        for warning in &loaded.warnings {
            if !self.warnings.contains(warning) {
                self.warnings.push(warning.clone());
            }
        }
        self.state = loaded.state.clone();
        self.registry = loaded;
        self.margin_positions = margin_positions;
        self.stickies = stickies;
        self.annotations = annotations;
        Ok(())
    }

    pub fn upsert_margin_position(
        &mut self,
        position: MarginPosition,
    ) -> Result<ProjectState, AppError> {
        let receipt = self.prepare_margin_position_write(position)?.run()?;
        self.finish_margin_position_write(receipt)
    }

    pub fn remove_margin_position(
        &mut self,
        document_path: &str,
        note_key: &str,
    ) -> Result<ProjectState, AppError> {
        let state = self.database.remove_margin_position(
            &self.project_key,
            self.state.registry_revision,
            document_path,
            note_key,
        )?;
        self.refresh_margin_positions()?;
        Ok(self.finish_mutation(state))
    }

    // Keep legacy values during unrelated edits without allowing new assignments.
    fn check_region_kind(&self, region: &Region) -> Result<(), AppError> {
        if region.kind == heron_domain::RegionKind::Experiment
            && !self
                .registry
                .file
                .regions
                .iter()
                .any(|old| old.id == region.id && old.kind == region.kind)
        {
            return Err(AppError::Validation("该区域类型仅兼容旧项目。".into()));
        }
        Ok(())
    }

    pub fn upsert_region(&mut self, region: Region) -> Result<ProjectState, AppError> {
        self.check_region_kind(&region)?;
        let state = self.database.upsert_region(
            &self.project_key,
            self.state.registry_revision,
            &region,
        )?;
        upsert_sorted(
            &mut self.registry.file.regions,
            region,
            |item| &item.id,
            compare_regions,
        );
        Ok(self.finish_mutation(state))
    }

    pub fn upsert_region_with_margin_position(
        &mut self,
        region: Region,
        position: MarginPosition,
    ) -> Result<ProjectState, AppError> {
        self.check_region_kind(&region)?;
        let state = self.database.upsert_region_with_margin_position(
            &self.project_key,
            self.state.registry_revision,
            &region,
            &position,
        )?;
        upsert_sorted(
            &mut self.registry.file.regions,
            region,
            |item| &item.id,
            compare_regions,
        );
        self.refresh_margin_positions()?;
        Ok(self.finish_mutation(state))
    }

    pub fn upsert_canvas_layout(
        &mut self,
        region: Option<Region>,
        positions: Vec<MarginPosition>,
    ) -> Result<ProjectState, AppError> {
        if let Some(region) = &region {
            self.check_region_kind(region)?;
        }
        let state = self.database.upsert_canvas_layout(
            &self.project_key,
            self.state.registry_revision,
            region.as_ref(),
            &positions,
        )?;
        if let Some(region) = region {
            upsert_sorted(
                &mut self.registry.file.regions,
                region,
                |item| &item.id,
                compare_regions,
            );
        }
        self.refresh_margin_positions()?;
        Ok(self.finish_mutation(state))
    }

    pub fn remove_region(&mut self, id: &str) -> Result<ProjectState, AppError> {
        let state =
            self.database
                .remove_region(&self.project_key, self.state.registry_revision, id)?;
        self.registry.file.regions.retain(|item| item.id != id);
        for region in &mut self.registry.file.regions {
            if region.parent_id.as_deref() == Some(id) {
                region.parent_id = None;
            }
        }
        for link in &mut self.registry.file.links {
            if link.region_id.as_deref() == Some(id) {
                link.region_id = None;
            }
        }
        for evidence in &mut self.registry.file.evidence {
            if evidence.region_id.as_deref() == Some(id) {
                evidence.region_id = None;
            }
        }
        self.registry
            .file
            .frame_links
            .retain(|frame_link| frame_link.from_region_id != id && frame_link.to_region_id != id);
        blocks::prune_file_ports(&mut self.registry.file);
        Ok(self.finish_mutation(state))
    }

    pub fn upsert_frame_link(&mut self, frame_link: FrameLink) -> Result<ProjectState, AppError> {
        let state = self.database.upsert_frame_link(
            &self.project_key,
            self.state.registry_revision,
            &frame_link,
        )?;
        upsert_sorted(
            &mut self.registry.file.frame_links,
            frame_link,
            |item| &item.id,
            compare_frame_links,
        );
        Ok(self.finish_mutation(state))
    }

    pub fn remove_frame_link(&mut self, id: &str) -> Result<ProjectState, AppError> {
        let state =
            self.database
                .remove_frame_link(&self.project_key, self.state.registry_revision, id)?;
        self.registry.file.frame_links.retain(|item| item.id != id);
        Ok(self.finish_mutation(state))
    }

    pub fn upsert_code_block(&mut self, block: CodeBlock) -> Result<ProjectState, AppError> {
        let state = self.database.upsert_code_block(
            &self.project_key,
            self.state.registry_revision,
            &block,
        )?;
        upsert_sorted(
            &mut self.registry.file.code_blocks,
            block,
            |item| &item.id,
            compare_code_blocks,
        );
        blocks::prune_file_ports(&mut self.registry.file);
        Ok(self.finish_mutation(state))
    }

    pub fn remove_code_block(&mut self, id: &str) -> Result<ProjectState, AppError> {
        let state =
            self.database
                .remove_code_block(&self.project_key, self.state.registry_revision, id)?;
        self.registry.file.code_blocks.retain(|item| item.id != id);
        blocks::prune_file_ports(&mut self.registry.file);
        Ok(self.finish_mutation(state))
    }

    pub fn upsert_link(&mut self, link: Link) -> Result<ProjectState, AppError> {
        let state =
            self.database
                .upsert_link(&self.project_key, self.state.registry_revision, &link)?;
        upsert_sorted(
            &mut self.registry.file.links,
            link,
            |item| &item.id,
            compare_links,
        );
        blocks::prune_file_ports(&mut self.registry.file);
        Ok(self.finish_mutation(state))
    }

    pub fn rewire_link(
        &mut self,
        link: Link,
        detached_code_block: Option<CodeBlock>,
    ) -> Result<ProjectState, AppError> {
        let (state, custom) = self.database.rewire_link_with_state(
            &self.project_key,
            self.state.registry_revision,
            &link,
            detached_code_block.as_ref(),
        )?;
        upsert_sorted(
            &mut self.registry.file.links,
            link,
            |item| &item.id,
            compare_links,
        );
        if let Some(block) = detached_code_block {
            upsert_sorted(
                &mut self.registry.file.code_blocks,
                block,
                |item| &item.id,
                compare_code_blocks,
            );
        }
        self.registry.file.frame_ports = custom.frame_ports;
        self.registry.file.port_bindings = custom.port_bindings;
        Ok(self.finish_mutation(state))
    }

    pub fn remove_link(&mut self, id: &str) -> Result<ProjectState, AppError> {
        let state =
            self.database
                .remove_link(&self.project_key, self.state.registry_revision, id)?;
        self.registry.file.links.retain(|item| item.id != id);
        for evidence in &mut self.registry.file.evidence {
            if evidence.link_id.as_deref() == Some(id) {
                evidence.link_id = None;
            }
        }
        blocks::prune_file_ports(&mut self.registry.file);
        Ok(self.finish_mutation(state))
    }

    pub fn upsert_evidence(&mut self, evidence: Evidence) -> Result<ProjectState, AppError> {
        let state = self.database.upsert_evidence(
            &self.project_key,
            self.state.registry_revision,
            &evidence,
        )?;
        upsert_sorted(
            &mut self.registry.file.evidence,
            evidence,
            |item| &item.id,
            compare_evidence,
        );
        Ok(self.finish_mutation(state))
    }

    pub fn remove_evidence(&mut self, id: &str) -> Result<ProjectState, AppError> {
        let state =
            self.database
                .remove_evidence(&self.project_key, self.state.registry_revision, id)?;
        self.registry.file.evidence.retain(|item| item.id != id);
        Ok(self.finish_mutation(state))
    }

    pub fn undo(&mut self) -> Result<ProjectState, AppError> {
        self.undo_with_history().map(|entry| entry.state)
    }

    pub fn undo_with_history(&mut self) -> Result<HistoryEntry, AppError> {
        let (entry, changes) = self
            .database
            .undo_with_changes(&self.project_key, self.state.registry_revision)?;
        Ok(self.apply_history(entry, changes))
    }

    pub fn redo(&mut self) -> Result<ProjectState, AppError> {
        self.redo_with_history().map(|entry| entry.state)
    }

    pub fn redo_with_history(&mut self) -> Result<HistoryEntry, AppError> {
        let (entry, changes) = self
            .database
            .redo_with_changes(&self.project_key, self.state.registry_revision)?;
        Ok(self.apply_history(entry, changes))
    }

    pub fn import_yaml(&mut self) -> Result<YamlImportResult, AppError> {
        let result = self
            .database
            .import_links_yaml(&self.project_key, Some(self.state.registry_revision))?;
        let loaded = self.database.load_registry(&self.project_key)?;
        let margin_positions = self.database.load_margin_positions(&self.project_key)?;
        let stickies = self
            .database
            .load_stickies(&self.project_key, loaded.state.registry_revision)?;
        let annotations = self
            .database
            .load_annotations(&self.project_key, loaded.state.registry_revision)?;
        self.warnings = result
            .warnings
            .iter()
            .chain(loaded.warnings.iter())
            .cloned()
            .collect();
        self.state = loaded.state.clone();
        self.registry = loaded;
        self.margin_positions = margin_positions;
        self.stickies = stickies;
        self.annotations = annotations;
        self.skipped_records = result.skipped_records;
        Ok(result)
    }

    pub fn export_yaml(&mut self) -> Result<YamlExportResult, AppError> {
        let result = self
            .database
            .export_links_yaml(&self.project_key, Some(self.state.registry_revision))?;
        self.state = result.state.clone();
        self.registry.state = result.state.clone();
        Ok(result)
    }

    pub fn close(&mut self) -> Result<(), AppError> {
        if self.lock.is_some() {
            self.require_reading_idle()?;
        }
        if self.preferences_pending() {
            return Err(AppError::Validation(
                "正在保存阅读显示设置，请稍后重试。".into(),
            ));
        }
        if let Some((lock, lifetime)) = self.lock.take() {
            match Arc::try_unwrap(lock) {
                Ok(lock) => lock.release()?,
                Err(lock) => {
                    self.lock = Some((lock, lifetime));
                    return Err(AppError::Validation("仍有后台操作正在保存。".into()));
                }
            }
        }
        Ok(())
    }

    fn finish_mutation(&mut self, state: ProjectState) -> ProjectState {
        self.registry.file.schema = state.registry_schema;
        self.state = state.clone();
        self.registry.state = state.clone();
        state
    }

    fn refresh_margin_positions(&mut self) -> Result<(), AppError> {
        self.margin_positions = self.database.load_margin_positions(&self.project_key)?;
        Ok(())
    }
}

fn upsert_sorted<T, Id, Compare>(items: &mut Vec<T>, value: T, id_of: Id, compare: Compare)
where
    Id: for<'a> Fn(&'a T) -> &'a str,
    Compare: FnMut(&T, &T) -> std::cmp::Ordering,
{
    let id = id_of(&value);
    if let Some(index) = items.iter().position(|item| id_of(item) == id) {
        items.remove(index);
    }
    insert_sorted(items, value, compare);
}

fn insert_sorted<T>(
    items: &mut Vec<T>,
    value: T,
    mut compare: impl FnMut(&T, &T) -> std::cmp::Ordering,
) {
    let index = items
        .binary_search_by(|item| compare(item, &value))
        .unwrap_or_else(|index| index);
    items.insert(index, value);
}

impl WritingContext {
    /// 用当前会话的项目根与代次建一个写作上下文。
    pub fn from_session(session: &ProjectSession) -> Result<Self, AppError> {
        Self::new(session.root(), session.generation())
    }
}

#[cfg(test)]
mod tests;
