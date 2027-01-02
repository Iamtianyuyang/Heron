use super::base_scene::*;
use super::*;

impl CanvasDrag {}

pub(in crate::app) struct CanvasState {
    pub active: bool,
    pub return_pair: Option<Box<super::super::reading_pair::CanvasPair>>,
    pub scroll_y: f32,
    pub drag: Option<CanvasDrag>,
    pub hover: Option<CanvasHit>,
    pub menu: Option<CanvasActionMenu>,
    pub pending_rewire: Option<String>,
    pub bounds: Rc<Cell<CanvasBounds>>,
    pub scene: RefCell<Option<CanvasSceneCache>>,
    pub note_edit: Option<CanvasNoteEdit>,
    pub note_cursor: usize,
    pub note_anchor: Option<usize>,
    pub note_marked_range: Option<Range<usize>>,
    pub note_selecting: bool,
    pub note_last_bounds: Option<Bounds<gpui::Pixels>>,
    pub note_layout: Vec<CanvasNoteGlyphPosition>,
    pub note_scroll_y: f32,
    pub note_max_scroll: f32,
    pub note_follow_cursor: bool,
    pub note_history: Vec<String>,
    pub note_history_index: usize,
    pub note_typing_group: bool,
    pub note_feedback: Option<String>,
}

impl Default for CanvasState {
    fn default() -> Self {
        Self {
            active: false,
            return_pair: None,
            scroll_y: 0.0,
            drag: None,
            hover: None,
            menu: None,
            pending_rewire: None,
            bounds: Rc::new(Cell::new(CanvasBounds::default())),
            scene: RefCell::new(None),
            note_edit: None,
            note_cursor: 0,
            note_anchor: None,
            note_marked_range: None,
            note_selecting: false,
            note_last_bounds: None,
            note_layout: Vec::new(),
            note_scroll_y: 0.0,
            note_max_scroll: 0.0,
            note_follow_cursor: false,
            note_history: Vec::new(),
            note_history_index: 0,
            note_typing_group: false,
            note_feedback: None,
        }
    }
}

impl CanvasState {
    pub fn reset_for_project(&mut self) {
        self.active = false;
        self.return_pair = None;
        self.scroll_y = 0.0;
        self.drag = None;
        self.hover = None;
        self.menu = None;
        self.pending_rewire = None;
        self.note_edit = None;
        self.note_cursor = 0;
        self.note_anchor = None;
        self.note_marked_range = None;
        self.note_selecting = false;
        self.note_last_bounds = None;
        self.note_layout.clear();
        self.note_scroll_y = 0.0;
        self.note_max_scroll = 0.0;
        self.note_follow_cursor = false;
        self.note_history.clear();
        self.note_history_index = 0;
        self.note_typing_group = false;
        self.note_feedback = None;
        self.scene.borrow_mut().take();
    }

    pub fn scene_for(
        &self,
        key: SceneCacheKey,
        build: impl FnOnce() -> CanvasBaseScene,
    ) -> Arc<CanvasBaseScene> {
        if let Some(scene) = self.cached_scene(&key) {
            return scene;
        }
        let scene = Arc::new(build());
        *self.scene.borrow_mut() = Some(CanvasSceneCache {
            key,
            scene: scene.clone(),
        });
        scene
    }

    pub fn cached_scene(&self, key: &SceneCacheKey) -> Option<Arc<CanvasBaseScene>> {
        let cache = self.scene.borrow();
        cache
            .as_ref()
            .filter(|cache| cache.key == *key)
            .map(|cache| cache.scene.clone())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(in crate::app) struct CanvasActionMenu {
    pub subject: CanvasMenuSubject,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::app) struct SceneCacheKey {
    pub generation: u64,
    pub revision: u64,
    pub document: String,
    pub pdf_page: Option<usize>,
    pub pdf_digest: Option<String>,
    pub viewport: CanvasViewport,
}

pub(in crate::app) struct CanvasSceneCache {
    key: SceneCacheKey,
    scene: Arc<CanvasBaseScene>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::app) enum CanvasNoteTarget {
    Sticky { id: Option<String>, serial: u64 },
    RegionSummary { region_id: String },
    LinkNote { link_id: String },
}

#[derive(Clone, Debug)]
pub(in crate::app) struct CanvasNoteEdit {
    pub target: CanvasNoteTarget,
    pub text: String,
    pub original: String,
    pub error: Option<String>,
    /// 非空便签按 Esc 时先确认一次，避免一次按键直接丢掉刚写的内容。
    pub confirm_cancel: bool,
}

impl CanvasNoteEdit {
    pub fn target(&self) -> &CanvasNoteTarget {
        &self.target
    }

    pub fn is_dirty(&self) -> bool {
        self.text != self.original
    }
}

#[derive(Clone, Copy, Debug)]
pub(in crate::app) struct CanvasNoteGlyphPosition {
    pub byte: usize,
    pub x: f32,
    pub y: f32,
    pub line_height: f32,
}

pub(in crate::app) fn code_key(anchor: &CodeAnchor) -> String {
    format!(
        "{}:{}:{}:{}:{}:{}",
        anchor.path,
        anchor.start,
        anchor.end,
        anchor
            .start_column
            .map_or_else(|| "none".to_string(), |value| value.to_string()),
        anchor
            .end_column
            .map_or_else(|| "none".to_string(), |value| value.to_string()),
        anchor.hash
    )
}
