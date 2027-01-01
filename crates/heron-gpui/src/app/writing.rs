use std::ops::Range;
use std::sync::Arc;

use gpui::{
    div, fill, list, point, prelude::*, px, relative, rgb, rgba, size, AnyElement, Bounds, Context,
    CursorStyle, Element, ElementId, ElementInputHandler, Entity, GlobalElementId, Hsla,
    InspectorElementId, IntoElement, LayoutId, MouseButton, PaintQuad, SharedString, Style,
    TextRun, UTF16Selection, Window,
};
use heron_app::{
    clamp_char_boundary as clamp_boundary, sanitize_single_line as sanitize_title_input,
};
use heron_app::{
    clean_markdown, validate_draft_title, DraftDocument, DraftEntry, WritingContext,
    DRAFT_CONFLICT_MESSAGE, INVALID_DRAFT_TITLE_MESSAGE,
};
use heron_editor::{EditorDocument, Position, TextRange};
use heron_markdown::MarkdownModel;

use super::{
    code_font, next_char_boundary, offset_from_utf16, offset_to_utf16, previous_char_boundary,
    CenterView, EditorTextElement, HeronApp, Status, Tone,
};
use crate::app::design::{controls, tokens};
use crate::app::shell::{rail, rail_heading, rail_item, start_view, toolbar, Workspace};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum WritingField {
    NewTitle,
    ExportTitle,
}

#[derive(Clone, Debug)]
pub(super) struct WritingDocumentState {
    pub(super) path: String,
    pub(super) title: String,
    pub(super) sha256: String,
    pub(super) has_bom: bool,
    pub(super) bytes: u64,
    pub(super) baseline_text: String,
    pub(super) saved: bool,
}

#[cfg(test)]
mod tests;

#[derive(Default)]
pub(super) struct WritingUiState {
    parked_editor: Option<(String, SavedDocumentEditor)>,
    draft_list: super::shell::RailCursor,
    pub(super) drafts: Vec<DraftEntry>,
    pub(super) drafts_loaded: bool,
    pub(super) drafts_loading: bool,
    pub(super) drafts_error: Option<String>,
    pub(super) drafts_truncated: bool,
    list_request: u64,
    pub(super) document: Option<WritingDocumentState>,
    pub(super) opening_path: Option<String>,
    pub(super) saving: bool,
    pub(super) creating: bool,
    pub(super) exporting: bool,
    pub(super) reloading: bool,
    pub(super) error: Option<String>,
    pub(super) new_title_error: Option<String>,
    pub(super) export_error: Option<String>,
    pub(super) export_notice: Option<String>,
    pub(super) preview_open: bool,
    pub(super) preview_source: String,
    pub(super) preview_model: Option<Arc<MarkdownModel>>,
    pub(super) preview_error: Option<String>,
    pub(super) active_field: Option<WritingField>,
    pub(super) new_title: String,
    pub(super) export_title: String,
    title_cursor: usize,
    title_anchor: Option<usize>,
    title_marked_range: Option<Range<usize>>,
    title_last_layout: Option<gpui::ShapedLine>,
    title_last_bounds: Option<Bounds<gpui::Pixels>>,
    doc_request: u64,
    save_request: u64,
    export_request: u64,
}

impl WritingUiState {
    pub(super) fn clear_input_focus(&mut self) {
        self.active_field = None;
        self.title_cursor = 0;
        self.title_anchor = None;
        self.title_marked_range = None;
        self.title_last_layout = None;
        self.title_last_bounds = None;
    }

    fn clear_preview(&mut self) {
        self.preview_source.clear();
        self.preview_model = None;
        self.preview_error = None;
    }
}

pub(super) struct SavedDocumentEditor {
    pub(super) editor: EditorDocument,
    error: Option<String>,
    component: Option<super::editor::Component>,
    anchor: Option<Position>,
    offset: gpui::Point<gpui::Pixels>,
    // The saved wrap and scroll position use this viewport. The document
    // can be resized while the shared editor is displaying a draft.
    bounds: Option<Bounds<gpui::Pixels>>,
    wrap: super::editor::WrapMap,
    pub(super) editing: bool,
    pub(super) crlf: bool,
}

mod element;
mod input;
mod preview;
mod render;
mod session;
