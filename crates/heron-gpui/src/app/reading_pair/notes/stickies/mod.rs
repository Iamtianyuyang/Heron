use super::*;
use gpui::{App, MouseButton, Point};
use heron_app::{StickyAnchor, StickyChange, StickyNote, StickyStamp};
use std::rc::Rc;

mod geometry;
mod gesture;
mod inspector;
mod menu;
mod paper;
mod pins;
#[cfg(test)]
mod tests;
mod writer;

pub(in crate::app) use menu::StickyContext;

#[derive(Default)]
pub(in crate::app) struct State {
    geometry: geometry::Geometry,
    ready: RefCell<Option<Rc<Version>>>,
    armed: Option<Rc<Version>>,
    press: Option<gesture::Press>,
    pub(super) optimistic: Option<(String, StickyAnchor)>,
    edit: Option<Draft>,
    pending: Option<Rc<writer::Pending>>,
    selected: Option<String>,
    serial: u64,
}

struct Draft {
    version: Rc<Version>,
    anchor: StickyAnchor,
}

struct Version {
    stamp: StickyStamp,
    source: Option<String>,
    editor: Option<u64>,
    document: u64,
    page: Option<usize>,
}

impl Version {
    fn read(app: &HeronApp) -> Option<Rc<Self>> {
        if !app.sticky_surface() {
            return None;
        }
        Some(Rc::new(Self {
            stamp: app.session.as_ref()?.sticky_stamp(),
            source: app.reading_pair.as_ref().map(|pair| pair.path.clone()),
            editor: app.editor.as_ref().map(EditorDocument::revision),
            document: app.pdf_generation,
            page: app
                .document
                .as_ref()?
                .pdf
                .as_ref()
                .map(|pdf| pdf.current_page),
        }))
    }

    fn current(&self, app: &HeronApp) -> bool {
        self.same_view(app)
            && app
                .session
                .as_ref()
                .is_some_and(|session| session.sticky_stamp() == self.stamp)
    }

    fn same_view(&self, app: &HeronApp) -> bool {
        app.center_view == CenterView::Document
            && app.pdf_generation == self.document
            && app
                .document
                .as_ref()
                .and_then(|doc| doc.pdf.as_ref())
                .map(|pdf| pdf.current_page)
                == self.page
            && app.sticky_surface()
            && app.reading_pair.as_ref().map(|pair| pair.path.as_str()) == self.source.as_deref()
            && app.editor.as_ref().map(EditorDocument::revision) == self.editor
    }
}

impl HeronApp {
    fn sticky_geometry(&self) -> &geometry::Geometry {
        &self.stickies.geometry
    }

    fn sticky_surface(&self) -> bool {
        self.reading_pair.is_some()
            || (!self.editing
                && !self.canvas.active
                && self
                    .document
                    .as_ref()
                    .is_some_and(|document| document.is_pdf && document.pdf.is_some()))
    }

    fn sticky_layout_needed(&self) -> bool {
        self.sticky_surface()
            && (self.inline_actions_open()
                || self.sticky_hit_needed()
                || self.stickies.edit.is_some()
                || self
                    .session
                    .as_ref()
                    .is_some_and(|session| !session.stickies().is_empty()))
    }

    pub(in crate::app) fn sticky_hit_needed(&self) -> bool {
        self.stickies.armed.is_some() || self.sticky_pressed()
    }

    pub(in crate::app::reading_pair) fn sticky_pressed(&self) -> bool {
        self.stickies.press.is_some()
    }

    pub(in crate::app) fn sticky_matches(&self, anchor: &StickyAnchor) -> bool {
        match anchor {
            StickyAnchor::Paper { page, .. } => self.document.as_ref().is_some_and(|document| {
                let verified = document.pdf_digest.as_deref().zip(
                    document
                        .pdf
                        .as_ref()
                        .filter(|_| document.is_pdf && document.error.is_none())
                        .and_then(|pdf| u32::try_from(pdf.document.page_count()).ok()),
                );
                anchor.matches_paper(&document.path, verified, *page)
            }),
            StickyAnchor::Source { .. } => self.reading_pair.as_ref().is_some_and(|pair| {
                let verified = self
                    .editor
                    .as_ref()
                    .filter(|editor| {
                        self.editing
                            && self.editor_error.is_none()
                            && self.editor_reload.is_none()
                            && self.editor_marked_range.is_none()
                            && !editor.dirty()
                    })
                    .and_then(|editor| {
                        let path = editor.path()?;
                        let root = self.session.as_ref()?.root();
                        (path.starts_with(root)
                            && heron_domain::relative_path(root, path) == pair.path)
                            .then(|| editor.file_hash())
                    });
                anchor.matches_source(&pair.path, verified)
            }),
        }
    }

    pub(in crate::app) fn clear_sticky_edit(&mut self) {
        self.stickies.edit = None;
    }

    pub(in crate::app) fn refresh_sticky_history(&mut self, id: &str) {
        self.stickies.armed = None;
        self.stickies.press = None;
        self.stickies.selected = self
            .session
            .as_ref()
            .and_then(|session| session.sticky(id))
            .map(|note| note.id.clone());
        self.tool_effects.clip = self
            .stickies
            .selected
            .clone()
            .map(|id| (id, std::time::Instant::now()));
    }

    pub(in crate::app::reading_pair) fn open_sticky_at(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(version) = Version::read(self) else {
            return;
        };
        let Some(anchor) = self
            .sticky_menu_anchor(position, cx)
            .or_else(|| self.annotate_paper_sticky_anchor(position))
        else {
            return self.sticky_error("请先保存源码，或在已加载的页面上重新选择便签位置", cx);
        };
        self.open_sticky(version, None, anchor, window, cx);
    }

    pub(in crate::app::reading_pair) fn open_paper_sticky_anchor(
        &mut self,
        anchor: StickyAnchor,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(version) = Version::read(self) else {
            return;
        };
        self.open_sticky(version, None, anchor, window, cx);
    }

    pub(in crate::app::reading_pair) fn cancel_sticky_placement(&mut self, cx: &mut Context<Self>) {
        if self.stickies.armed.is_some() || self.stickies.press.is_some() {
            self.stickies.armed = None;
            self.stickies.press = None;
            cx.notify();
        }
    }

    fn open_sticky(
        &mut self,
        version: Rc<Version>,
        id: Option<String>,
        anchor: StickyAnchor,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !version.current(self) || !self.sticky_matches(&anchor) {
            return self.sticky_error("位置已变化，请核对后重选", cx);
        }
        if self.sticky_blocked(cx) {
            return;
        }
        self.stickies.armed = None;
        self.stickies.serial = self.stickies.serial.wrapping_add(1);
        let target = CanvasNoteTarget::Sticky {
            id: id.clone(),
            serial: self.stickies.serial,
        };
        self.start_canvas_note_edit(target.clone(), window, cx);
        if self
            .canvas
            .note_edit
            .as_ref()
            .is_some_and(|edit| edit.target == target)
        {
            self.stickies.edit = Some(Draft { version, anchor });
            self.stickies.selected = id;
            self.status = Status {
                tone: Tone::Info,
                message: "编辑便签 · Ctrl+S 或 Ctrl+Enter 保存，Esc 取消".into(),
            };
        }
    }

    pub(in crate::app::reading_pair) fn editing_source_sticky(&self) -> bool {
        self.stickies
            .edit
            .as_ref()
            .is_some_and(|draft| matches!(draft.anchor, StickyAnchor::Source { .. }))
    }

    pub(super) fn sticky_fallback(&self) -> &'static str {
        if self
            .stickies
            .edit
            .as_ref()
            .is_some_and(|draft| self.sticky_matches(&draft.anchor))
        {
            "便签位置暂不可见"
        } else {
            "文件已变化，位置待核"
        }
    }

    pub(super) fn sticky_edit_anchor(&self, cx: &App) -> Option<Bounds<Pixels>> {
        let draft = self.stickies.edit.as_ref()?;
        let pin = self.visible_sticky_pin(&draft.anchor, cx)?;
        let origin = self.sticky_card_origin_for(&draft.anchor, pin);
        Some(Bounds::new(origin, size(px(1.), px(1.))))
    }
}
