mod anchors;
mod component;
pub(in crate::app) mod drag;
mod preview;
mod recovery;
mod syntax;
#[cfg(test)]
mod tests;
mod wrap;

pub(in crate::app) use anchors::buffer_selection_anchor;
pub(super) use component::Component;
pub(super) use syntax::{Guides, Syntax};
pub(super) use wrap::WrapMap;

use super::*;

pub(super) fn open_file(
    session: &ProjectSession,
    path: &str,
) -> Result<(String, EditorDocument), String> {
    let editor = EditorDocument::open_project(session, path).map_err(|error| error.to_string())?;
    let resolved = editor
        .path()
        .ok_or_else(|| format!("无效的文件路径：{path}"))?;
    Ok((
        heron_domain::paths::relative_path(session.root(), resolved),
        editor,
    ))
}

pub(super) fn document_lines(editor: &EditorDocument) -> Vec<String> {
    let mut lines = Vec::with_capacity(editor.len_lines());
    editor.visit_lines(0..editor.len_lines(), |_, text| {
        lines.push(text.to_string())
    });
    lines
}

impl HeronApp {
    pub(super) fn refresh_editor_wrap(
        &mut self,
        width: Pixels,
        font: gpui::Font,
        size: Pixels,
        cx: &mut Context<Self>,
    ) {
        let Some(editor) = &self.editor else { return };
        let available = (width - px(EDITOR_GUTTER_WIDTH + 12.)).max(px(40.));
        let old_count = self.editor_wrap.row_count(editor.len_lines());
        let old_scroll = self.editor_scroll.offset();
        let cursor = cursor_position_for(editor, self.editor_anchor);
        let old_pitch = self.editor_wrap.row_height();
        let old_row = self.editor_wrap.row_for(cursor);
        let viewport = self.editor_scroll.bounds();
        let old_height = self.editor_last_bounds.unwrap_or(viewport).size.height;
        let first = ((f32::from(-old_scroll.y) - EDITOR_TOP_PADDING) / old_pitch).floor() as usize;
        let anchor = self.editor_wrap.row(first).start;
        let cursor_top = old_scroll.y + px(EDITOR_TOP_PADDING + old_row as f32 * old_pitch);
        let visible = cursor_top < old_height && cursor_top + px(old_pitch) > px(0.);
        let rewrapped = self
            .editor_wrap
            .refresh(editor, cx.text_system(), font, size, available);
        // A paired type-size change moves every row without changing the row
        // count, so the pitch participates in both the anchor shift below and
        // the repaint decision.
        let new_pitch = self.editor_wrap.row_height();
        // A parked reading pair must never reposition the writing editor.
        if self.center_view != CenterView::Document
            || !self.align_source_after_layout(cursor, visible)
        {
            if !rewrapped && old_height == viewport.size.height && old_pitch == new_pitch {
                return;
            }
            if visible
                || (self.editor_visible_layouts.is_empty()
                    && (old_scroll.y == px(0.)
                        || (self.center_view != CenterView::Writing
                            && self.reading_pair.is_none())))
            {
                // Keep a manually positioned source line at the same screen
                // height as panels change the number of wrapped rows above it.
                // Explicit link navigation and a deliberate scroll away from
                // the cursor have their own anchors.
                if visible
                    && rewrapped
                    && old_scroll.y < px(0.)
                    && self.center_view == CenterView::Document
                    && self.reading_pair.is_some()
                    && self
                        .editor_last_bounds
                        .is_some_and(|old| old.size.width != width)
                {
                    let new_row = self.editor_wrap.row_for(cursor);
                    let shift = new_row as f32 * new_pitch - old_row as f32 * old_pitch;
                    self.editor_scroll
                        .set_offset(point(px(0.), (old_scroll.y - px(shift)).min(px(0.))));
                }
                self.ensure_editor_line_visible(cursor.line);
            } else {
                let new_first = self.editor_wrap.row_for(anchor);
                let shift = new_first as f32 * new_pitch - first as f32 * old_pitch;
                self.editor_scroll
                    .set_offset(point(px(0.), (old_scroll.y - px(shift)).min(px(0.))));
            }
        }
        if old_count != self.editor_wrap.row_count(editor.len_lines())
            || old_scroll != self.editor_scroll.offset()
            || old_pitch != new_pitch
        {
            cx.notify();
        }
    }
}
