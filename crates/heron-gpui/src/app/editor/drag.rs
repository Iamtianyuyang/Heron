#[cfg(test)]
use std::cell::Cell;
use std::rc::Rc;

use super::*;
use gpui::{FontId, StyleRefinement, TextStyle, WeakEntity};

#[cfg(debug_assertions)]
mod probe;

#[cfg_attr(not(debug_assertions), derive(Default))]
pub(in crate::app) struct Cache {
    current: RefCell<Option<(Key, Entity<Layer>)>>,
    #[cfg(debug_assertions)]
    probe: Option<Rc<probe::Counts>>,
}

#[cfg(debug_assertions)]
impl Default for Cache {
    fn default() -> Self {
        Self {
            current: RefCell::default(),
            probe: probe::Counts::start(),
        }
    }
}

#[derive(PartialEq)]
struct Key {
    path: PathBuf,
    hash: String,
    revision: u64,
    selection: TextRange,
    anchor: Option<Position>,
    viewport: Bounds<Pixels>,
    scroll: Pixels,
    font: FontId,
    size: Pixels,
    scale: f32,
    styles: Range<usize>,
}

impl Key {
    fn ready(app: &HeronApp, window: &Window, size: Pixels) -> Option<Self> {
        let editor = app.editor.as_ref()?;
        let viewport = app.editor_scroll.bounds();
        let scroll = -app.editor_scroll.offset().y;
        if viewport.is_empty()
            || app.editor_last_bounds != Some(viewport)
            || app.editor_scroll_offset != scroll
            || app.editor_marked_range.is_some()
            || app.editor_selecting
            || app.editor_typing_group
            || app.editor_focus.is_focused(window)
            || app.editor_error.is_some()
            || editor.dirty()
        {
            return None;
        }
        let styles = app.editor_syntax.ready_range(editor)?;
        let (first, _) = app.editor_visible_layouts.first()?;
        let (last, layout) = app.editor_visible_layouts.last()?;
        if *last >= app.editor_wrap.row_count(editor.len_lines()) {
            return None;
        }
        let snapshot = editor.snapshot();
        let start = |index| {
            let row = app.editor_wrap.row(index);
            snapshot.line_to_byte(row.start.line) + row.start_byte
        };
        if styles.start > start(*first) || styles.end < start(*last) + layout.text.len() {
            return None;
        }
        Some(Self {
            path: editor.path()?.to_owned(),
            hash: editor.file_hash().to_owned(),
            revision: editor.revision(),
            selection: editor.selection(),
            anchor: app.editor_anchor,
            viewport,
            scroll,
            font: window
                .text_system()
                .resolve_font(&window.text_style().font()),
            size,
            scale: window.scale_factor(),
            styles,
        })
    }
}

impl Cache {
    pub(in crate::app) fn layer(
        &self,
        app: &HeronApp,
        window: &Window,
        size: Pixels,
        cx: &mut Context<HeronApp>,
    ) -> Option<AnyElement> {
        let mut current = self.current.borrow_mut();
        let Some(key) = Key::ready(app, window, size) else {
            #[cfg(debug_assertions)]
            if let Some(probe) = &self.probe {
                probe.live.inc();
            }
            *current = None;
            return None;
        };
        let rebuild = current.as_ref().is_none_or(|(prior, _)| prior != &key);
        #[cfg(debug_assertions)]
        if let Some(probe) = &self.probe {
            if rebuild {
                probe.new_layer.inc();
            } else {
                probe.same_layer.inc();
            }
        }
        if rebuild {
            let owner = cx.weak_entity();
            let layer = cx.new(|_| Layer {
                owner,
                rows: Rc::new(Rows {
                    #[cfg(debug_assertions)]
                    probe: self.probe.clone(),
                    ..Rows::default()
                }),
                #[cfg(test)]
                renders: 0,
            });
            *current = Some((key, layer));
        }
        let (_, layer) = current.as_ref()?;
        let cached = layer.clone().cached(StyleRefinement::default().size_full());
        #[cfg(debug_assertions)]
        if let Some(probe) = &self.probe {
            return Some(probe::Measured(cached, probe.clone()).into_any_element());
        }
        Some(cached.into_any_element())
    }

    #[cfg(test)]
    pub(in crate::app) fn stats(&self, cx: &gpui::App) -> Option<(gpui::EntityId, usize)> {
        let current = self.current.borrow();
        let (_, layer) = current.as_ref()?;
        Some((layer.entity_id(), layer.read(cx).renders))
    }

    #[cfg(test)]
    pub(in crate::app) fn line_counts(&self, cx: &gpui::App) -> Option<(usize, usize)> {
        let current = self.current.borrow();
        let (_, layer) = current.as_ref()?;
        let rows = &layer.read(cx).rows;
        Some((rows.preparations.get(), rows.paints.get()))
    }
}

struct Prepared {
    bounds: Bounds<Pixels>,
    style: TextStyle,
    prepaint: EditorTextPrepaint,
}

#[derive(Default)]
struct Rows {
    prepared: RefCell<Option<Rc<Prepared>>>,
    #[cfg(debug_assertions)]
    probe: Option<Rc<probe::Counts>>,
    #[cfg(test)]
    preparations: Cell<usize>,
    #[cfg(test)]
    paints: Cell<usize>,
}

impl Rows {
    fn prepare(
        &self,
        entity: &Entity<HeronApp>,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut gpui::App,
    ) -> Rc<Prepared> {
        let style = window.text_style();
        if let Some(prior) = self
            .prepared
            .borrow()
            .as_ref()
            .filter(|prior| prior.bounds == bounds && prior.style == style)
        {
            #[cfg(debug_assertions)]
            if let Some(probe) = &self.probe {
                probe.row_hits.inc();
            }
            return prior.clone();
        }
        let prepared = Rc::new(Prepared {
            bounds,
            style,
            prepaint: EditorTextElement::prepare_lines(entity, bounds, window, cx),
        });
        #[cfg(test)]
        self.preparations.set(self.preparations.get() + 1);
        #[cfg(debug_assertions)]
        if let Some(probe) = &self.probe {
            probe.row_builds.inc();
        }
        *self.prepared.borrow_mut() = Some(prepared.clone());
        prepared
    }
}

struct Layer {
    owner: WeakEntity<HeronApp>,
    rows: Rc<Rows>,
    #[cfg(test)]
    renders: usize,
}

impl Render for Layer {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        #[cfg(debug_assertions)]
        if let Some(probe) = &self.rows.probe {
            probe.layer_renders.inc();
        }
        #[cfg(test)]
        {
            self.renders += 1;
        }
        let owner = self.owner.clone();
        let rows = self.rows.clone();
        #[cfg(debug_assertions)]
        let probe = self.rows.probe.clone();
        #[cfg(test)]
        let painted = self.rows.clone();
        gpui::canvas(
            move |bounds, window, cx| {
                let entity = owner.upgrade()?;
                let prepared = rows.prepare(&entity, bounds, window, cx);
                Some((entity, prepared))
            },
            move |bounds, frame, window, cx| {
                if let Some((entity, prepared)) = frame {
                    EditorTextElement::paint_lines(&entity, bounds, &prepared.prepaint, window, cx);
                    #[cfg(debug_assertions)]
                    if let Some(probe) = &probe {
                        probe.row_paints.inc();
                    }
                    #[cfg(test)]
                    if !prepared.prepaint.lines.is_empty() {
                        painted.paints.set(painted.paints.get() + 1);
                    }
                }
            },
        )
        .size_full()
    }
}
