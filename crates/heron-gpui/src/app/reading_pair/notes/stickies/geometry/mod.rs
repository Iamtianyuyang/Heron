use crate::app::{CenterView, HeronApp};
use gpui::{point, px, App, Bounds, Hitbox, HitboxBehavior, Pixels, Point, Size, Window, WindowId};
use heron_app::{SplitLayout, StickyAnchor};
use std::cell::RefCell;

mod paper;
mod source;
#[cfg(test)]
mod tests;

use paper::Paper;
use source::Source;

#[derive(Default)]
pub(super) struct Geometry {
    frame: RefCell<Option<Frame>>,
}

struct Frame {
    project: String,
    generation: u64,
    document: u64,
    paper_path: String,
    source_path: Option<String>,
    split: SplitLayout,
    paper_width: Pixels,
    sidebar: bool,
    inspector: bool,
    agent: bool,
    paper: Option<Paper>,
    source: Option<Source>,
    obstacles: Vec<Bounds<Pixels>>,
    collecting: bool,
    ready: bool,
    permit: Option<Point<Pixels>>,
}

struct Target {
    visible: Bounds<Pixels>,
    window: WindowId,
    viewport: Size<Pixels>,
    scale: f32,
    hitbox: Option<Hitbox>,
}

fn digest_valid(digest: &str) -> bool {
    digest.len() == 64
        && digest
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

impl Target {
    fn new(area: Bounds<Pixels>, window: &mut Window, collecting: bool) -> Option<Self> {
        let visible = area.intersect(&window.content_mask().bounds);
        if visible.is_empty() {
            return None;
        }
        Some(Self {
            visible,
            window: window.window_handle().window_id(),
            viewport: window.viewport_size(),
            scale: window.scale_factor(),
            hitbox: collecting.then(|| window.insert_hitbox(visible, HitboxBehavior::Normal)),
        })
    }

    fn accepts(&self, position: Point<Pixels>, window: &Window) -> bool {
        self.window == window.window_handle().window_id()
            && self.viewport == window.viewport_size()
            && self.scale == window.scale_factor()
            && self.visible.contains(&position)
            && self
                .hitbox
                .as_ref()
                .is_some_and(|hitbox| hitbox.is_hovered_at(position, window))
    }
}

impl Frame {
    fn begin(app: &HeronApp) -> Option<Self> {
        if !app.sticky_layout_needed() || app.center_view != CenterView::Document {
            return None;
        }
        let session = app.session.as_ref()?;
        let pair = app.reading_pair.as_ref();
        Some(Self {
            project: session.project_key().to_owned(),
            generation: session.generation(),
            document: app.pdf_generation,
            paper_path: app.document.as_ref()?.path.clone(),
            source_path: pair.map(|pair| pair.path.clone()),
            split: session.split_layout(),
            paper_width: pair.map(|pair| pair.split.paper_width).unwrap_or_default(),
            sidebar: pair.is_some_and(|pair| pair.sidebar_visible()),
            inspector: pair.is_some_and(|pair| pair.inspector_visible()),
            agent: app.agent_ui.open,
            collecting: app.sticky_hit_needed(),
            paper: None,
            source: None,
            obstacles: Vec::new(),
            ready: false,
            permit: None,
        })
    }

    fn current(&self, app: &HeronApp) -> bool {
        self.ready
            && app.center_view == CenterView::Document
            && !app.canvas.active
            && self.agent == app.agent_ui.open
            && self.document == app.pdf_generation
            && app
                .document
                .as_ref()
                .is_some_and(|document| document.path == self.paper_path)
            && app.session.as_ref().is_some_and(|session| {
                self.project == session.project_key()
                    && self.generation == session.generation()
                    && self.split == session.split_layout()
            })
            && app.sticky_surface()
            && app
                .reading_pair
                .as_ref()
                .map_or(self.source_path.is_none(), |pair| {
                    Some(&pair.path) == self.source_path.as_ref()
                        && pair.split.paper_width == self.paper_width
                        && pair.sidebar_visible() == self.sidebar
                        && pair.inspector_visible() == self.inspector
                })
    }

    fn allows(&self, position: Point<Pixels>, window: &Window) -> bool {
        if !self.collecting || self.obstacles.iter().any(|area| area.contains(&position)) {
            return false;
        }
        let paper = self
            .paper
            .as_ref()
            .filter(|paper| paper.target.visible.contains(&position));
        let source = self
            .source
            .as_ref()
            .filter(|source| source.target.visible.contains(&position));
        match (paper, source) {
            (Some(paper), None) => paper.target.accepts(position, window),
            (None, Some(source)) => {
                source.accepts(position) && source.target.accepts(position, window)
            }
            _ => false,
        }
    }
}

impl HeronApp {
    pub(in crate::app) fn begin_sticky_layout(&self) {
        self.sticky_geometry().frame.replace(Frame::begin(self));
    }

    pub(in crate::app) fn finish_sticky_layout(&self, cx: &App) {
        let mut slot = self.sticky_geometry().frame.borrow_mut();
        if let Some(frame) = slot.as_mut().filter(|frame| !frame.ready) {
            if let Some(source) = &mut frame.source {
                source.finish(self, cx);
            }
            frame.ready = true;
        }
    }

    pub(in crate::app::reading_pair) fn collecting_sticky_obstacles(&self) -> bool {
        self.sticky_hit_needed()
            && self
                .sticky_geometry()
                .frame
                .borrow()
                .as_ref()
                .is_some_and(|frame| frame.collecting && !frame.ready)
    }

    pub(in crate::app) fn record_sticky_obstacle(&self, bounds: Bounds<Pixels>) {
        if !bounds.is_empty() {
            let mut slot = self.sticky_geometry().frame.borrow_mut();
            if let Some(frame) = slot
                .as_mut()
                .filter(|frame| frame.collecting && !frame.ready)
            {
                frame.obstacles.push(bounds);
            }
        }
    }

    pub(in crate::app::reading_pair) fn sticky_uncovered(
        &self,
        position: Point<Pixels>,
        window: &Window,
    ) -> bool {
        let mut slot = self.sticky_geometry().frame.borrow_mut();
        let Some(frame) = slot.as_mut() else {
            return false;
        };
        let allowed = frame.current(self)
            && self.sticky_hit_needed()
            && !self.pair_menu_open()
            && !self.choosing_stroke()
            && !self.research_copy_open()
            && !self.search_open
            && !self.editing_paper_note()
            && frame.allows(position, window);
        frame.permit = allowed.then_some(position);
        allowed
    }

    pub(in crate::app::reading_pair) fn hit_sticky_anchor(
        &self,
        position: Point<Pixels>,
        cx: &App,
    ) -> Option<StickyAnchor> {
        let mut slot = self.sticky_geometry().frame.borrow_mut();
        let frame = slot.as_mut()?;
        if frame.permit.take() != Some(position)
            || !frame.current(self)
            || !self.sticky_hit_needed()
        {
            return None;
        }
        self.sticky_menu_anchor_in_frame(frame, position, cx)
    }

    pub(super) fn sticky_menu_anchor(
        &self,
        position: Point<Pixels>,
        cx: &App,
    ) -> Option<StickyAnchor> {
        let slot = self.sticky_geometry().frame.borrow();
        let frame = slot.as_ref().filter(|frame| frame.current(self))?;
        self.sticky_menu_anchor_in_frame(frame, position, cx)
    }

    fn sticky_menu_anchor_in_frame(
        &self,
        frame: &Frame,
        position: Point<Pixels>,
        cx: &App,
    ) -> Option<StickyAnchor> {
        if let Some(paper) = frame
            .paper
            .as_ref()
            .filter(|paper| paper.target.visible.contains(&position))
        {
            return paper.hit(self, position);
        }
        frame.source.as_ref()?.hit(self, position, cx)
    }

    pub(in crate::app::reading_pair) fn visible_sticky_pin(
        &self,
        anchor: &StickyAnchor,
        cx: &App,
    ) -> Option<Point<Pixels>> {
        let slot = self.sticky_geometry().frame.borrow();
        if matches!(anchor, StickyAnchor::Paper { .. }) {
            if let Some(paper) = slot
                .as_ref()
                .filter(|frame| frame.current(self))
                .and_then(|frame| frame.paper.as_ref())
            {
                return paper.pin(self, anchor);
            }
            return self.annotate_paper_pin(anchor);
        }
        let Some(frame) = slot.as_ref().filter(|frame| frame.current(self)) else {
            return None;
        };
        frame.source.as_ref()?.pin(self, anchor, cx)
    }

    pub(in crate::app) fn sticky_action_viewport(
        &self,
        anchor: &StickyAnchor,
    ) -> Option<Bounds<Pixels>> {
        let slot = self.sticky_geometry().frame.borrow();
        let frame = slot.as_ref().filter(|frame| frame.current(self))?;
        match anchor {
            StickyAnchor::Paper { .. } => frame.paper.as_ref().map(|paper| paper.target.visible),
            StickyAnchor::Source { .. } => {
                frame.source.as_ref().map(|source| source.target.visible)
            }
        }
    }
}
