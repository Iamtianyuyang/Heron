use super::*;
use gpui::{MouseButton, Point};
use heron_app::{CollapsedPane, SplitLayout};

mod gesture;
mod keyboard;
mod layout;
#[cfg(test)]
mod tests;
mod view;

use gesture::Press;
use layout::{Geometry, Inspector};

pub(super) struct Split {
    focus: FocusHandle,
    geometry: Geometry,
    inspector_preference: Option<bool>,
    inspector: Inspector,
    inspector_focus: FocusHandle,
    press: Option<Press>,
    pub(super) paper_width: Pixels,
    pub(super) wire_gap: Pixels,
    /// Manual connection-strip width for this session; `None` keeps it automatic.
    pub(super) gap_width: Option<Pixels>,
    fallback: Option<CollapsedPane>,
    pub(super) compact: bool,
    pub(super) drawer: bool,
}

impl Split {
    pub(super) fn new(cx: &Context<HeronApp>) -> Self {
        Self {
            focus: cx.focus_handle(),
            geometry: Geometry::default(),
            inspector_preference: None,
            inspector: Inspector::Hidden,
            inspector_focus: cx.focus_handle(),
            press: None,
            paper_width: px(0.),
            wire_gap: px(0.),
            gap_width: None,
            fallback: None,
            compact: false,
            drawer: false,
        }
    }

    pub(super) fn reset_gesture(&mut self) {
        self.press = None;
    }
}

impl ReadingPair {
    pub(in crate::app) fn inspector_visible(&self) -> bool {
        self.split.inspector != Inspector::Hidden
    }

    pub(super) fn inspector_docked(&self) -> bool {
        self.split.inspector == Inspector::Docked
    }

    pub(in crate::app) fn sidebar_visible(&self) -> bool {
        if self.split.compact {
            self.split.drawer
        } else {
            self.sidebar_open
        }
    }
}

impl HeronApp {
    pub(in crate::app) fn panel_gesture_active(&self) -> bool {
        self.tex.dragging_columns()
            || self.sticky_pressed()
            || self.paper_gesture_active()
            || self.pressing_split()
            || self.sidebar.resizing()
            || self.editor_selecting
    }

    pub(in crate::app) fn guard_panel_toggle(&mut self, cx: &mut Context<Self>) -> bool {
        self.panel_gesture_active()
            || self.canvas.note_marked_range.is_some()
            || self.outline_marked_text_range().is_some()
            || self.mcp_ui.field.marked_range.is_some()
            || self.guard_file_composition(cx)
    }

    pub(in crate::app) fn toggle_pair_inspector(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.guard_panel_toggle(cx) {
            return;
        }
        if self
            .reading_pair
            .as_ref()
            .is_some_and(|pair| pair.inspector_visible())
            && (self.guard_dirty_inspector("收起检视器") || self.inspector_edit.is_some())
        {
            cx.notify();
            return;
        }
        if self.mcp_ui.open && layout::shared_aux(window.viewport_size().width) {
            self.toggle_mcp_dock(cx);
        }
        let Some(pair) = self.reading_pair.as_mut() else {
            return;
        };
        pair.split.inspector_preference = Some(!pair.inspector_visible());
        if std::mem::take(&mut pair.split.drawer) {
            self.code_outline.clear_input_focus();
            if self.outline_focus.is_focused(window) {
                self.restore_pair_edit_focus(window, cx);
            }
        }
        cx.notify();
    }

    pub(in crate::app) fn hidden_pair_pane(&self) -> Option<CollapsedPane> {
        self.reading_pair
            .as_ref()
            .and_then(|pair| pair.split.fallback)
            .or_else(|| self.session.as_ref()?.split_layout().collapsed)
    }

    fn restore_pair_edit_focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        let hidden = self.hidden_pair_pane();
        if self.editing_paper_note() && hidden != Some(CollapsedPane::Paper) {
            window.focus(&self.canvas_focus, cx);
        } else if self.editing && self.editor.is_some() && hidden != Some(CollapsedPane::Source) {
            self.focus_source(window, cx);
        } else {
            window.focus(&self.root_focus, cx);
        }
    }

    pub(in crate::app) fn dismiss_pair_drawer(&mut self, cx: &mut Context<Self>) -> bool {
        if let Some(pair) = &mut self.reading_pair {
            if std::mem::take(&mut pair.split.drawer) {
                self.code_outline.clear_input_focus();
                cx.notify();
                return true;
            }
        }
        false
    }

    pub(in crate::app) fn reveal_pair_side(&mut self, source: bool, cx: &mut Context<Self>) {
        let (Some(pair), Some(session)) = (&mut self.reading_pair, &self.session) else {
            return;
        };
        if pair.split.geometry.single() {
            pair.split.fallback = Some(if source {
                CollapsedPane::Paper
            } else {
                CollapsedPane::Source
            });
            cx.notify();
            return;
        }
        let layout = session.split_layout();
        if matches!(
            (source, layout.collapsed),
            (true, Some(CollapsedPane::Source)) | (false, Some(CollapsedPane::Paper))
        ) {
            self.save_split(
                SplitLayout {
                    collapsed: None,
                    ..layout
                },
                cx,
            );
        }
    }
}
