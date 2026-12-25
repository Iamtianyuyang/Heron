use super::*;

#[derive(Clone)]
pub(in crate::app) struct StickyContext {
    id: String,
    anchor: StickyAnchor,
    version: Rc<Version>,
    viewport: Bounds<Pixels>,
}

impl PartialEq for StickyContext {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
            && self.anchor == other.anchor
            && self.viewport == other.viewport
            && self.version.stamp == other.version.stamp
            && self.version.source == other.version.source
            && self.version.editor == other.version.editor
            && self.version.document == other.version.document
            && self.version.page == other.version.page
    }
}

impl StickyContext {
    pub(in crate::app) fn viewport(&self) -> Bounds<Pixels> {
        self.viewport
    }

    pub(in crate::app) fn paper(&self) -> bool {
        matches!(self.anchor, StickyAnchor::Paper { .. })
    }

    fn current(&self, app: &HeronApp) -> bool {
        self.version.current(app)
            && app.sticky_matches(&self.anchor)
            && app
                .session
                .as_ref()
                .and_then(|session| session.sticky(&self.id))
                .is_some_and(|note| note.anchor == self.anchor)
    }

    pub(in crate::app) fn edit(
        &self,
        app: &mut HeronApp,
        window: &mut Window,
        cx: &mut Context<HeronApp>,
    ) {
        if !self.current(app) || !app.sticky_actions_allowed() {
            app.sticky_error("便签已变化，请重新选择", cx);
            return;
        }
        if app.sticky_blocked(cx) || app.guard_sticky_write(cx) {
            return;
        }
        app.open_sticky(
            self.version.clone(),
            Some(self.id.clone()),
            self.anchor.clone(),
            window,
            cx,
        );
    }

    pub(in crate::app) fn delete(
        &self,
        app: &mut HeronApp,
        window: &mut Window,
        cx: &mut Context<HeronApp>,
    ) {
        if !self.current(app) || !app.sticky_actions_allowed() {
            app.sticky_error("便签已变化，请重新选择", cx);
            return;
        }
        if app.sticky_blocked(cx) || app.guard_sticky_write(cx) {
            return;
        }
        app.change_sticky(
            self.version.clone(),
            StickyChange::Delete {
                id: self.id.clone(),
            },
            window,
            cx,
        );
    }
}

impl HeronApp {
    fn sticky_actions_allowed(&self) -> bool {
        self.sticky_surface()
            && self.center_view == CenterView::Document
            && !self.search_open
            && !self.research_copy_open()
            && !self.pair_menu_open()
            && !self.choosing_stroke()
            && !self.confirming_file_reload()
            && !self.editing_paper_note()
            && !self.paper_box_active()
            && !self.sticky_hit_needed()
            && self.stickies.pending.is_none()
            && !self.panel_gesture_active()
            && !self.inspector_has_unsaved_changes()
            && self.canvas.note_marked_range.is_none()
            && self.canvas.note_edit.is_none()
            && self.stickies.edit.is_none()
    }

    pub(in crate::app) fn sticky_context(&self, id: &str) -> Option<StickyContext> {
        if !self.sticky_actions_allowed() {
            return None;
        }
        let version = Version::read(self)?;
        if !version.current(self) {
            return None;
        }
        let note = self.session.as_ref()?.sticky(id)?;
        if !self.sticky_matches(&note.anchor) {
            return None;
        }
        let viewport = self.sticky_action_viewport(&note.anchor)?;
        Some(StickyContext {
            id: id.to_owned(),
            anchor: note.anchor.clone(),
            version,
            viewport,
        })
    }

    pub(in crate::app) fn selected_sticky_context(&self) -> Option<StickyContext> {
        let id = self.stickies.selected.as_deref()?;
        self.sticky_context(id)
    }

    pub(in crate::app) fn prepare_sticky_context(&mut self, id: &str) -> bool {
        if self.sticky_context(id).is_none() {
            return false;
        }
        self.stickies.selected = Some(id.to_owned());
        true
    }
}
