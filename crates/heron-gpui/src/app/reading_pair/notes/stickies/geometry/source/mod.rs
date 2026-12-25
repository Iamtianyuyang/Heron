use super::*;
use gpui::EntityId;
use heron_editor::{EditorDocument, Position};

mod component;
mod native;
#[cfg(test)]
mod tests;

use component::ComponentLayout;
use native::NativeLayout;

pub(super) struct Source {
    pub(super) target: Target,
    hash: String,
    revision: u64,
    layout: Layout,
}

enum Layout {
    Native(NativeLayout),
    Component {
        entity: EntityId,
        measured: Option<ComponentLayout>,
    },
}

#[derive(Clone, Copy)]
enum Location {
    Hit(Point<Pixels>),
    Pin(Position),
}

struct Caret {
    position: Position,
    center: Point<Pixels>,
    height: Pixels,
}

fn coordinates(editor: &EditorDocument, position: Position) -> Option<(u32, u32)> {
    let first = editor
        .utf16_offset_at(Position {
            column: 0,
            ..position
        })
        .ok()?;
    let column = editor.utf16_offset_at(position).ok()?.checked_sub(first)?;
    Some((
        u32::try_from(position.line).ok()?.checked_add(1)?,
        u32::try_from(column).ok()?.checked_add(1)?,
    ))
}

fn resolve(editor: &EditorDocument, line: u32, column: u32) -> Option<Position> {
    let row = line.checked_sub(1)? as usize;
    let first = editor
        .utf16_offset_at(Position {
            line: row,
            column: 0,
        })
        .ok()?;
    let offset = first.checked_add(column.checked_sub(1)? as usize)?;
    let position = editor.position_at_utf16(offset)?;
    (position.line == row && editor.utf16_offset_at(position).ok()? == offset).then_some(position)
}

fn displaced(caret: &Caret, horizontal: i32, vertical: i32) -> Option<Point<Pixels>> {
    if !(-1_024_000..=1_024_000).contains(&horizontal)
        || !(-1024..=1024).contains(&vertical)
        || caret.height <= px(0.)
    {
        return None;
    }
    Some(
        caret.center
            + point(
                caret.height * (horizontal as f32 / 1000.),
                caret.height * (vertical as f32 / 1000.),
            ),
    )
}

fn clean_source(app: &HeronApp) -> Option<&EditorDocument> {
    let editor = app.editor.as_ref()?;
    (app.editing
        && !editor.dirty()
        && app.editor_error.is_none()
        && app.editor_reload.is_none()
        && app.editor_marked_range.is_none()
        && digest_valid(editor.file_hash().strip_prefix("sha256:")?))
    .then_some(editor)
}

impl Source {
    fn measure(
        app: &HeronApp,
        bounds: Bounds<Pixels>,
        layout: Layout,
        window: &mut Window,
        collecting: bool,
    ) -> Option<Self> {
        let editor = clean_source(app)?;
        let root = app.session.as_ref()?.root();
        let path = editor.path()?;
        if !path.starts_with(root)
            || heron_domain::paths::relative_path(root, path) != app.reading_pair.as_ref()?.path
        {
            return None;
        }
        Some(Self {
            target: Target::new(bounds, window, collecting)?,
            hash: editor.file_hash().to_owned(),
            revision: editor.revision(),
            layout,
        })
    }

    pub(super) fn finish(&mut self, app: &HeronApp, cx: &App) {
        if let Layout::Component { entity, measured } = &mut self.layout {
            if let Some(component) = app
                .component
                .as_ref()
                .filter(|component| component.state.entity_id() == *entity)
            {
                *measured = ComponentLayout::measure(component.state.read(cx));
            }
        }
    }

    pub(super) fn accepts(&self, position: Point<Pixels>) -> bool {
        self.target.visible.contains(&position)
            && match &self.layout {
                Layout::Native(native) => native.accepts(position),
                Layout::Component { measured, .. } => measured
                    .as_ref()
                    .is_some_and(|layout| layout.accepts(position)),
            }
    }

    fn caret(&self, app: &HeronApp, cx: &App, input: Location) -> Option<Caret> {
        let editor = clean_source(app)?;
        if editor.revision() != self.revision || editor.file_hash() != self.hash {
            return None;
        }
        match &self.layout {
            Layout::Native(native) if app.component.is_none() => native.caret(app, editor, input),
            Layout::Component { entity, measured } => {
                let state = &app.component.as_ref()?.state;
                if state.entity_id() != *entity {
                    return None;
                }
                measured.as_ref()?.caret(state.read(cx), editor, input)
            }
            _ => None,
        }
    }

    pub(super) fn hit(
        &self,
        app: &HeronApp,
        position: Point<Pixels>,
        cx: &App,
    ) -> Option<StickyAnchor> {
        if !self.accepts(position) {
            return None;
        }
        let caret = self.caret(app, cx, Location::Hit(position))?;
        let offset = position - caret.center;
        let dx_milli = (offset.x / caret.height * 1000.).round() as i32;
        let dy_milli = (offset.y / caret.height * 1000.).round() as i32;
        if !self.accepts(displaced(&caret, dx_milli, dy_milli)?) {
            return None;
        }
        let (line, column_utf16) = coordinates(app.editor.as_ref()?, caret.position)?;
        let anchor = StickyAnchor::Source {
            path: app.reading_pair.as_ref()?.path.clone(),
            file_hash: self.hash.clone(),
            line,
            column_utf16,
            dx_milli,
            dy_milli,
        };
        anchor.validate().ok()?;
        Some(anchor)
    }

    pub(super) fn pin(
        &self,
        app: &HeronApp,
        anchor: &StickyAnchor,
        cx: &App,
    ) -> Option<Point<Pixels>> {
        let StickyAnchor::Source {
            line,
            column_utf16,
            dx_milli,
            dy_milli,
            ..
        } = *anchor
        else {
            return None;
        };
        if !app.sticky_matches(anchor) {
            return None;
        }
        let position = resolve(app.editor.as_ref()?, line, column_utf16)?;
        let caret = self.caret(app, cx, Location::Pin(position))?;
        let pin = displaced(&caret, dx_milli, dy_milli)?;
        self.accepts(pin).then_some(pin)
    }
}

impl HeronApp {
    pub(in crate::app) fn record_sticky_source(&self, bounds: Bounds<Pixels>, window: &mut Window) {
        if self.reading_pair.is_none() || self.component.is_some() {
            return;
        }
        let mut slot = self.sticky_geometry().frame.borrow_mut();
        if let Some(frame) = slot.as_mut().filter(|frame| !frame.ready) {
            let native = NativeLayout::measure(self, bounds);
            frame.source = Source::measure(
                self,
                native.viewport,
                Layout::Native(native),
                window,
                frame.collecting,
            );
        }
    }

    pub(in crate::app) fn record_sticky_component(
        &self,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &App,
    ) {
        if self.reading_pair.is_none() {
            return;
        }
        let mut slot = self.sticky_geometry().frame.borrow_mut();
        let Some(frame) = slot.as_mut().filter(|frame| !frame.ready) else {
            return;
        };
        let Some(component) = &self.component else {
            return;
        };
        if component.state.read(cx).is_composing() {
            frame.source = None;
            return;
        }
        let layout = Layout::Component {
            entity: component.state.entity_id(),
            measured: None,
        };
        frame.source = Source::measure(self, bounds, layout, window, frame.collecting);
    }
}
