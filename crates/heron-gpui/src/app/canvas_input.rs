use std::ops::Range;
use std::time::{SystemTime, UNIX_EPOCH};

use gpui::{
    point, px, Bounds, ClipboardItem, Context, Focusable, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ScrollEvent, UTF16Selection, Window,
};
use heron_domain::{
    CodeAnchor, CodeBlock, Link, LinksFile, Region, Review, Role, Source, TheoryAnchor,
};
use heron_store::MarginPosition;

use super::canvas::{
    align_move_followers, clamp_card_rect, code_key, nearest_glyph_position, rect_contains_rect,
    saved_position_from_rect, updated_move_rect, updated_resize_rect, updated_rewire_drag,
    CanvasActionMenu, CanvasBounds, CanvasDrag, CanvasHit, CanvasMenuSubject, CanvasMovedRegion,
    CanvasNoteEdit, CanvasNoteTarget, CanvasPoint, CanvasRect, CanvasSavedPosition, CanvasTarget,
    CanvasViewport, CanvasWireEnd,
};
use super::{
    next_char_boundary, offset_from_utf16, offset_to_utf16, previous_char_boundary, CenterView,
    HeronApp, Status, Tone,
};

#[cfg(test)]
mod tests;

impl From<&MarginPosition> for CanvasSavedPosition {
    fn from(position: &MarginPosition) -> Self {
        Self {
            document_path: position.document_path.clone(),
            note_key: position.note_key.clone(),
            page: position.page,
            x: position.x,
            y: position.y,
            width: position.width,
            height: position.height,
            inline: position.inline,
        }
    }
}

const CANVAS_NOTE_HISTORY_LIMIT: usize = 200;
const MAX_CANVAS_SUMMARY_BYTES: usize = 2_000;
const MAX_CANVAS_LINK_NOTE_BYTES: usize = 4_096;
const CANVAS_WIRE_ENDPOINT_GRAB_RADIUS: f32 = 24.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SelectedBlockDeleteKey {
    Backspace,
    Delete,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct SelectedBlockDeleteState {
    composing: bool,
    text_focused: bool,
    overlay_open: bool,
    gesture_active: bool,
    pending_write: bool,
    parked_drafts: bool,
    eligible_block: bool,
}

fn selected_block_delete_key(
    key: &str,
    modifiers: gpui::Modifiers,
    held: bool,
) -> Option<SelectedBlockDeleteKey> {
    if held || modifiers.modified() {
        return None;
    }
    match key.to_ascii_lowercase().as_str() {
        "backspace" => Some(SelectedBlockDeleteKey::Backspace),
        "delete" => Some(SelectedBlockDeleteKey::Delete),
        _ => None,
    }
}

fn selected_block_delete_input_allowed(
    key: Option<SelectedBlockDeleteKey>,
    state: SelectedBlockDeleteState,
) -> bool {
    key.is_some()
        && !state.composing
        && !state.text_focused
        && !state.overlay_open
        && !state.gesture_active
        && !state.pending_write
}

fn selected_block_delete_allowed(
    key: Option<SelectedBlockDeleteKey>,
    state: SelectedBlockDeleteState,
) -> bool {
    selected_block_delete_input_allowed(key, state) && !state.parked_drafts && state.eligible_block
}

fn apply_selected_block_delete_warning(status: &mut Status, message: String) -> bool {
    if status.tone == Tone::Warn && status.message == message {
        return false;
    }
    *status = Status {
        tone: Tone::Warn,
        message,
    };
    true
}

fn clamp_canvas_byte(text: &str, mut index: usize) -> usize {
    index = index.min(text.len());
    while index > 0 && !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}

fn normalize_canvas_text(text: &str) -> String {
    if text.contains('\r') {
        text.replace("\r\n", "\n").replace('\r', "\n")
    } else {
        text.to_string()
    }
}

fn canvas_note_limit(target: &CanvasNoteTarget) -> usize {
    match target {
        CanvasNoteTarget::RegionSummary { .. } => MAX_CANVAS_SUMMARY_BYTES,
        CanvasNoteTarget::Sticky { .. } | CanvasNoteTarget::LinkNote { .. } => {
            MAX_CANVAS_LINK_NOTE_BYTES
        }
    }
}

fn canvas_note_limit_error(target: &CanvasNoteTarget, text: &str) -> Option<String> {
    let limit = canvas_note_limit(target);
    if text.len() <= limit {
        return None;
    }
    let label = match target {
        CanvasNoteTarget::RegionSummary { .. } => "摘要",
        CanvasNoteTarget::LinkNote { .. } => "备注",
        CanvasNoteTarget::Sticky { .. } => "便签",
    };
    Some(format!("{label}超过 {limit} 字节，请缩短后保存。"))
}

fn canvas_note_target_for_target(target: &CanvasTarget) -> Option<CanvasNoteTarget> {
    match target {
        CanvasTarget::Region { id } => Some(CanvasNoteTarget::RegionSummary {
            region_id: id.clone(),
        }),
        CanvasTarget::LinkNote { link_id } => Some(CanvasNoteTarget::LinkNote {
            link_id: link_id.clone(),
        }),
    }
}

fn generate_canvas_link_id(existing: &[Link]) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let mut counter = 0u32;
    loop {
        let id = format!("lnk_gpui_{nanos:x}_{counter}");
        if existing.iter().all(|link| link.id != id) {
            return id;
        }
        counter = counter.saturating_add(1);
    }
}

fn generate_canvas_code_id(file: &LinksFile) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let mut counter = 0u32;
    loop {
        let id = format!("code_gpui_{nanos:x}_{counter}");
        if file.links.iter().all(|link| link.id != id)
            && file.code_blocks.iter().all(|block| block.id != id)
            && file.regions.iter().all(|region| region.id != id)
        {
            return id;
        }
        counter = counter.saturating_add(1);
    }
}

fn canvas_region_tone(region: &Region) -> u8 {
    if let Some(color) = region.color.filter(|color| *color < 8) {
        return color;
    }
    let mut hash = 0i32;
    for unit in region.id.encode_utf16() {
        hash = hash.wrapping_mul(31).wrapping_add(unit as i32);
    }
    (hash.unsigned_abs() % 8) as u8
}

fn canvas_rewire_rejection_message(reason: &str) -> &'static str {
    match reason {
        "current" => "这已经是当前端点，请选择另一个块，原连线保持不变",
        "duplicate" => "目标已有关联，原连线保持不变",
        "note" => "请先处理备注，再改接连线；原连线保持不变",
        "evidence" => "请先处理证据，再改接连线；原连线保持不变",
        "stale" => "PDF 指纹已变化，不能改接到旧框，原连线保持不变",
        _ => "原连线或目标已变化，原连线保持不变",
    }
}

mod commit;
mod delete;
mod drag;
mod links;
mod menu;
mod notes;
mod viewport;
