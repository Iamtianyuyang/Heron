use std::ops::Range;
use std::time::{SystemTime, UNIX_EPOCH};

use gpui::{
    point, px, Bounds, ClipboardItem, Context, Focusable, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ScrollEvent, UTF16Selection, Window,
};
use heron_domain::links::{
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

impl HeronApp {
    pub(in crate::app) fn handle_selected_code_block_delete_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(key) = selected_block_delete_key(
            &event.keystroke.key,
            event.keystroke.modifiers,
            event.is_held,
        ) else {
            return false;
        };
        let composing = self.editor_marked_range.is_some()
            || self.search_marked_range.is_some()
            || self.inspector_marked_range.is_some()
            || self.canvas.note_marked_range.is_some()
            || self
                .component
                .as_ref()
                .is_some_and(|component| component.state.read(cx).is_composing());
        let component_focused = self
            .component
            .as_ref()
            .is_some_and(|component| component.state.read(cx).focus_handle(cx).is_focused(window));
        let text_focused = self
            .active_input_target(window)
            .is_some_and(|target| target != super::InputTarget::Editor)
            || self.editor_focus.is_focused(window)
            || component_focused
            || self.pdf_text.focus.is_focused(window)
            || self
                .editor
                .as_ref()
                .is_some_and(|editor| editor.selection().start != editor.selection().end)
            || self.canvas.note_edit.is_some()
            || self.inspector_edit.is_some();
        let overlay_open = self.center_view != CenterView::Document
            || self.search_open
            || self.project_prompt_open
            || self.editor_error.is_some()
            || self.shell_menu_open()
            || self.research_copy_open()
            || self.pair_menu_open()
            || self.choosing_stroke()
            || self.confirming_file_reload()
            || self.picking_parameter()
            || self.editing_paper_note()
            || self.inspector_edit.is_some()
            || self.inline_actions_open()
            || self.canvas.menu.is_some();
        let gesture_active = self.paper_gesture_active()
            || self.paper_box_active()
            || self.canvas.note_edit.is_some()
            || self.canvas.drag.is_some()
            || self.canvas.pending_rewire.is_some();
        let pending_write =
            self.paper_box_active() || self.sticky_pending() || self.pdf_render_busy;
        let selected_id = self.selected_code_id().map(str::to_owned);
        let source_link_id = if selected_id.is_none() {
            self.selected_source_code_link_id().map(str::to_owned)
        } else {
            None
        };
        let refusal = if let Some(id) = selected_id.as_deref() {
            self.selected_code_block_delete_refusal(id)
        } else {
            source_link_id
                .as_deref()
                .and_then(|id| self.selected_source_link_delete_refusal(id))
        };
        let state = SelectedBlockDeleteState {
            composing,
            text_focused,
            overlay_open,
            gesture_active,
            pending_write,
            parked_drafts: self.has_parked_source_drafts(),
            eligible_block: selected_id.is_some() && refusal.is_none(),
        };
        if !selected_block_delete_input_allowed(Some(key), state) {
            return false;
        }
        // 选中的是连线时先断线：线留着框、框留着线，两个动词不许混。
        // 只有「在画布上选中了这条线」才走断线：源码里选中的行、选中的代码块
        // 都还是走各自的删除路径，删键不许改语义。
        let handled = if selected_id.is_none() && source_link_id.is_none() {
            self.delete_selected_wire(cx)
        } else {
            None
        };
        if let Some(handled) = handled {
            if handled {
                cx.stop_propagation();
            }
            return handled;
        }
        let Some(id) = selected_id else {
            if let Some(message) = refusal {
                if apply_selected_block_delete_warning(&mut self.status, message) {
                    cx.notify();
                }
            }
            return false;
        };
        if !selected_block_delete_allowed(Some(key), state) {
            if let Some(message) = refusal {
                if apply_selected_block_delete_warning(&mut self.status, message) {
                    cx.notify();
                }
            }
            return false;
        }
        self.remove_desk_code_block(&id, cx);
        cx.stop_propagation();
        true
    }

    fn canvas_viewport(&self) -> (CanvasBounds, CanvasViewport) {
        let captured = self.canvas.bounds.get();
        let width = if captured.width > 1.0 {
            captured.width
        } else {
            804.0
        };
        let height = if captured.height > 1.0 {
            captured.height
        } else {
            700.0
        };
        (
            captured,
            CanvasViewport {
                width: width.round().max(1.0) as u32,
                height: height.round().max(1.0) as u32,
            },
        )
    }

    pub(super) fn sync_canvas_positions(&mut self) {
        self.canvas_positions = self
            .session
            .as_ref()
            .map(|session| {
                session
                    .margin_positions()
                    .iter()
                    .map(CanvasSavedPosition::from)
                    .collect()
            })
            .unwrap_or_default();
        self.canvas.scene.borrow_mut().take();
    }

    pub(super) fn sync_canvas_position(&mut self, path: &str, note: &str) {
        let current = self
            .session
            .as_ref()
            .and_then(|session| session.margin_position(path, note));
        let index = self.canvas_positions.binary_search_by(|item| {
            (item.document_path.as_str(), item.note_key.as_str()).cmp(&(path, note))
        });
        match (index, current) {
            (Ok(index), Some(position)) => self.canvas_positions[index] = position.into(),
            (Err(index), Some(position)) => self.canvas_positions.insert(index, position.into()),
            (Ok(index), None) => {
                self.canvas_positions.remove(index);
            }
            (Err(_), None) => {}
        }
        self.canvas.scene.borrow_mut().take();
    }

    pub(super) fn sync_history_positions(&mut self, history: &heron_store::HistoryEntry) {
        for entity in &history.entities {
            if entity.kind != heron_store::HistoryEntityKind::MarginPosition {
                continue;
            }
            let Ok((path, note)) = serde_json::from_str::<(String, String)>(&entity.id) else {
                self.sync_canvas_positions();
                return;
            };
            self.sync_canvas_position(&path, &note);
        }
    }

    fn canvas_select_region_in_memory(&mut self, id: &str) -> bool {
        if self.inspector_has_unsaved_changes()
            && (self.selected_region.as_deref() != Some(id) || self.selected_link.is_some())
        {
            self.guard_dirty_inspector("切换区域");
            return false;
        }
        self.discard_inspector_edit();
        self.set_selected_source_code_link(None);
        self.selected_region = Some(id.to_string());
        self.selected_link = None;
        self.refresh_highlight();
        self.refresh_excerpt();
        true
    }

    fn canvas_select_link_in_memory(&mut self, id: &str) -> bool {
        if self.inspector_has_unsaved_changes() && self.selected_link.as_deref() != Some(id) {
            self.guard_dirty_inspector("切换关联");
            return false;
        }
        self.discard_inspector_edit();
        self.set_selected_source_code_link(None);
        self.selected_link = Some(id.to_string());
        if let Some(session) = &self.session {
            if let Some(link) = session
                .registry()
                .file
                .links
                .iter()
                .find(|link| link.id == id)
            {
                if let Some(region_id) = &link.region_id {
                    self.selected_region = Some(region_id.clone());
                }
            }
        }
        self.refresh_highlight();
        self.refresh_excerpt();
        true
    }

    fn selected_canvas_target(&self) -> Option<CanvasTarget> {
        if let Some(link_id) = &self.selected_link {
            return Some(CanvasTarget::LinkNote {
                link_id: link_id.clone(),
            });
        }
        self.selected_region
            .as_ref()
            .map(|id| CanvasTarget::Region { id: id.clone() })
    }

    fn selected_canvas_menu_subject(&self) -> Option<CanvasMenuSubject> {
        if let Some(link_id) = &self.selected_link {
            return Some(CanvasMenuSubject::Link {
                link_id: link_id.clone(),
            });
        }
        self.selected_region
            .as_ref()
            .map(|id| CanvasMenuSubject::Target(CanvasTarget::Region { id: id.clone() }))
    }

    pub(super) fn canvas_link_is_rewirable(&self, link_id: &str) -> bool {
        self.session
            .as_ref()
            .and_then(|session| {
                session
                    .registry()
                    .file
                    .links
                    .iter()
                    .find(|link| link.id == link_id)
            })
            .is_some_and(|link| {
                link.region_id.is_some()
                    && link.review == Review::Confirmed
                    && link.role == Role::Implements
                    && !link.muted
            })
    }

    pub(super) fn guard_dirty_canvas_note(&mut self, destination: &str) -> bool {
        if self.sticky_pending() {
            self.status = Status {
                tone: Tone::Info,
                message: "正在保存便签，请稍候".into(),
            };
            return true;
        }
        let Some(edit) = self.canvas.note_edit.as_ref() else {
            return false;
        };
        if edit.is_dirty()
            || (matches!(edit.target, CanvasNoteTarget::Sticky { .. })
                && (edit.error.is_some() || self.canvas.note_marked_range.is_some()))
        {
            self.status = Status {
                tone: Tone::Warn,
                message: format!(
                    "批注有未保存修改，已保留草稿；请先保存或取消编辑，再{destination}。"
                ),
            };
            return true;
        }
        self.discard_canvas_note_edit();
        false
    }

    pub(super) fn discard_canvas_note_edit(&mut self) {
        self.clear_sticky_edit();
        self.canvas.note_edit = None;
        self.canvas.note_cursor = 0;
        self.canvas.note_anchor = None;
        self.canvas.note_marked_range = None;
        self.canvas.note_selecting = false;
        self.canvas.note_last_bounds = None;
        self.canvas.note_layout.clear();
        self.canvas.note_scroll_y = 0.0;
        self.canvas.note_max_scroll = 0.0;
        self.canvas.note_follow_cursor = false;
        self.canvas.note_history.clear();
        self.canvas.note_history_index = 0;
        self.canvas.note_typing_group = false;
    }

    pub(super) fn finish_canvas_note_edit(
        &mut self,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        self.discard_canvas_note_edit();
        if let Some(window) = window {
            if self.canvas.active {
                window.focus(&self.root_focus, cx);
            } else if self.editing && self.editor.is_some() {
                window.focus(&self.editor_focus, cx);
            } else {
                window.focus(&self.root_focus, cx);
            }
        }
        cx.notify();
    }

    pub(super) fn start_canvas_note_edit(
        &mut self,
        target: CanvasNoteTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let same_target = self
            .canvas
            .note_edit
            .as_ref()
            .is_some_and(|edit| edit.target() == &target);
        if same_target {
            window.focus(&self.canvas_focus, cx);
            window.request_virtual_keyboard();
            cx.notify();
            return;
        }
        if self.guard_dirty_canvas_note("编辑其他批注") {
            cx.notify();
            return;
        }
        if self.guard_dirty_inspector("编辑画布批注") {
            cx.notify();
            return;
        }
        let original = match &target {
            CanvasNoteTarget::Sticky { id: None, .. } => Some(String::new()),
            CanvasNoteTarget::Sticky { id: Some(id), .. } => self
                .session
                .as_ref()
                .and_then(|session| session.sticky(id))
                .map(|note| note.body.clone()),
            CanvasNoteTarget::RegionSummary { region_id } => {
                self.session.as_ref().and_then(|session| {
                    session
                        .registry()
                        .file
                        .regions
                        .iter()
                        .find(|region| &region.id == region_id)
                        .map(|region| region.summary.clone())
                })
            }
            CanvasNoteTarget::LinkNote { link_id } => self.session.as_ref().and_then(|session| {
                session
                    .registry()
                    .file
                    .links
                    .iter()
                    .find(|link| &link.id == link_id)
                    .map(|link| link.note.clone())
            }),
        };
        let Some(original) = original else {
            self.status = Status {
                tone: Tone::Error,
                message: "批注对象已不存在，请重新选择".to_string(),
            };
            cx.notify();
            return;
        };
        match &target {
            CanvasNoteTarget::Sticky { .. } => {}
            CanvasNoteTarget::RegionSummary { region_id } => {
                self.canvas_select_region_in_memory(region_id);
            }
            CanvasNoteTarget::LinkNote { link_id } => {
                self.canvas_select_link_in_memory(link_id);
            }
        }
        self.end_editor_typing_group();
        let error = canvas_note_limit_error(&target, &original);
        self.canvas.note_edit = Some(CanvasNoteEdit {
            target: target.clone(),
            text: original.clone(),
            original: original.clone(),
            error,
        });
        self.canvas.note_cursor = original.len();
        self.canvas.note_anchor = None;
        self.canvas.note_marked_range = None;
        self.canvas.note_selecting = false;
        self.canvas.note_layout.clear();
        self.canvas.note_last_bounds = None;
        self.canvas.note_scroll_y = 0.0;
        self.canvas.note_max_scroll = 0.0;
        self.canvas.note_follow_cursor = true;
        self.canvas.note_history = vec![original];
        self.canvas.note_history_index = 0;
        self.canvas.note_typing_group = false;
        self.canvas.note_feedback = None;
        window.focus(&self.canvas_focus, cx);
        window.request_virtual_keyboard();
        window.notify_text_input_changed(&self.canvas_focus);
        window.notify_text_selection_changed(&self.canvas_focus);
        cx.notify();
    }

    pub(super) fn cancel_canvas_note_edit(
        &mut self,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        if self.canvas.note_edit.is_none() || self.guard_sticky_write(cx) {
            return;
        }
        self.status = Status {
            tone: Tone::Info,
            message: "已取消编辑，未写入 SQLite".to_string(),
        };
        self.finish_canvas_note_edit(window, cx);
    }

    pub(super) fn commit_canvas_note_edit(
        &mut self,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        let Some(edit) = self.canvas.note_edit.clone() else {
            return;
        };
        if let Some(message) = canvas_note_limit_error(&edit.target, &edit.text) {
            if let Some(current) = self.canvas.note_edit.as_mut() {
                current.error = Some(message.clone());
            }
            self.status = Status {
                tone: Tone::Error,
                message,
            };
            cx.notify();
            return;
        }
        let trimmed = edit.text.trim().to_string();
        match &edit.target {
            CanvasNoteTarget::Sticky { .. } => {
                if let Some(window) = window {
                    self.save_sticky(window, cx);
                } else {
                    self.sticky_error("请从当前编辑卡保存便签", cx);
                }
            }
            CanvasNoteTarget::RegionSummary { region_id } => {
                let Some(original) = self.session.as_ref().and_then(|session| {
                    session
                        .registry()
                        .file
                        .regions
                        .iter()
                        .find(|region| &region.id == region_id)
                        .cloned()
                }) else {
                    let message = "区域已不存在，请重新选择。".to_string();
                    if let Some(current) = self.canvas.note_edit.as_mut() {
                        current.error = Some(message.clone());
                    }
                    self.status = Status {
                        tone: Tone::Error,
                        message,
                    };
                    cx.notify();
                    return;
                };
                if trimmed == original.summary {
                    self.status = Status {
                        tone: Tone::Info,
                        message: "没有修改".to_string(),
                    };
                    self.canvas.note_feedback = None;
                    self.finish_canvas_note_edit(window, cx);
                    return;
                }
                let mut updated = original;
                updated.summary = trimmed;
                let result = self
                    .session
                    .as_mut()
                    .map(|session| session.upsert_region(updated));
                match result {
                    Some(Ok(state)) => {
                        let revision = state.registry_revision;
                        self.canvas.note_feedback =
                            Some(format!("已保存摘要 · revision {revision}"));
                        self.status = Status {
                            tone: Tone::Success,
                            message: format!("已更新区域摘要（可撤销）· revision {revision}"),
                        };
                        self.finish_canvas_note_edit(window, cx);
                    }
                    Some(Err(error)) => {
                        let message = error.to_string();
                        if let Some(current) = self.canvas.note_edit.as_mut() {
                            current.error = Some(message.clone());
                        }
                        self.status = Status {
                            tone: Tone::Error,
                            message,
                        };
                        cx.notify();
                    }
                    None => {
                        let message = "项目尚未打开".to_string();
                        if let Some(current) = self.canvas.note_edit.as_mut() {
                            current.error = Some(message.clone());
                        }
                        self.status = Status {
                            tone: Tone::Error,
                            message,
                        };
                        cx.notify();
                    }
                }
            }
            CanvasNoteTarget::LinkNote { link_id } => {
                let Some(original) = self.session.as_ref().and_then(|session| {
                    session
                        .registry()
                        .file
                        .links
                        .iter()
                        .find(|link| &link.id == link_id)
                        .cloned()
                }) else {
                    let message = "关联已不存在，请重新选择。".to_string();
                    if let Some(current) = self.canvas.note_edit.as_mut() {
                        current.error = Some(message.clone());
                    }
                    self.status = Status {
                        tone: Tone::Error,
                        message,
                    };
                    cx.notify();
                    return;
                };
                if trimmed == original.note {
                    self.status = Status {
                        tone: Tone::Info,
                        message: "没有修改".to_string(),
                    };
                    self.finish_canvas_note_edit(window, cx);
                    return;
                }
                let mut updated = original;
                updated.note = trimmed;
                let result = self
                    .session
                    .as_mut()
                    .map(|session| session.upsert_link(updated));
                match result {
                    Some(Ok(state)) => {
                        let revision = state.registry_revision;
                        self.canvas.note_feedback =
                            Some(format!("已保存批注 · revision {revision}"));
                        self.status = Status {
                            tone: Tone::Success,
                            message: format!("已更新关联批注（可撤销）· revision {revision}"),
                        };
                        self.finish_canvas_note_edit(window, cx);
                    }
                    Some(Err(error)) => {
                        let message = error.to_string();
                        if let Some(current) = self.canvas.note_edit.as_mut() {
                            current.error = Some(message.clone());
                        }
                        self.status = Status {
                            tone: Tone::Error,
                            message,
                        };
                        cx.notify();
                    }
                    None => {
                        let message = "项目尚未打开".to_string();
                        if let Some(current) = self.canvas.note_edit.as_mut() {
                            current.error = Some(message.clone());
                        }
                        self.status = Status {
                            tone: Tone::Error,
                            message,
                        };
                        cx.notify();
                    }
                }
            }
        }
    }

    fn open_canvas_menu(&mut self, subject: CanvasMenuSubject, cx: &mut Context<Self>) {
        self.canvas.pending_rewire = None;
        self.canvas.menu = Some(CanvasActionMenu { subject });
        cx.notify();
    }

    fn reset_canvas_target_position(&mut self, target: &CanvasTarget, cx: &mut Context<Self>) {
        let Some(note_key) = target.note_key() else {
            return;
        };
        let Some(document_path) = self.document.as_ref().map(|document| document.path.clone())
        else {
            return;
        };
        let normalized_document = super::normalize_path(&document_path);
        let page = self
            .document
            .as_ref()
            .and_then(|document| document.pdf.as_ref())
            .map(|pdf| pdf.current_page as u32 + 1)
            .unwrap_or(0);
        let existing = self.canvas_positions.iter().find(|position| {
            super::normalize_path(&position.document_path) == normalized_document
                && position.note_key == note_key
                && position.page == page
        });
        let Some(existing_path) = existing.map(|position| position.document_path.clone()) else {
            self.status = Status {
                tone: Tone::Info,
                message: "当前位置已经是默认布局".to_string(),
            };
            cx.notify();
            return;
        };
        let result = self
            .session
            .as_mut()
            .map(|session| session.remove_margin_position(&existing_path, &note_key));
        match result {
            Some(Ok(state)) => {
                self.sync_canvas_positions();
                self.status = Status {
                    tone: Tone::Success,
                    message: format!("已复位位置（可撤销）· revision {}", state.registry_revision),
                };
                self.canvas.hover = None;
            }
            Some(Err(error)) => {
                self.status = Status {
                    tone: Tone::Error,
                    message: error.to_string(),
                };
            }
            None => {}
        }
        cx.notify();
    }

    pub(super) fn canvas_menu_edit_action(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.canvas.menu.take() else {
            return;
        };
        let target = match &menu.subject {
            CanvasMenuSubject::Target(target) => canvas_note_target_for_target(target),
            CanvasMenuSubject::Link { link_id } => Some(CanvasNoteTarget::LinkNote {
                link_id: link_id.clone(),
            }),
        };
        if let Some(target) = target {
            self.start_canvas_note_edit(target, window, cx);
        } else {
            cx.notify();
        }
    }

    pub(super) fn canvas_menu_reset_action(&mut self, cx: &mut Context<Self>) {
        let Some(menu) = self.canvas.menu.take() else {
            return;
        };
        let target = match menu.subject {
            CanvasMenuSubject::Target(target) => Some(target),
            CanvasMenuSubject::Link { link_id } => Some(CanvasTarget::LinkNote { link_id }),
        };
        if let Some(target) = target {
            self.reset_canvas_target_position(&target, cx);
        } else {
            cx.notify();
        }
    }

    pub(super) fn canvas_menu_rewire_action(&mut self, cx: &mut Context<Self>) {
        let Some(menu) = self.canvas.menu.take() else {
            return;
        };
        let CanvasMenuSubject::Link { link_id } = menu.subject else {
            cx.notify();
            return;
        };
        if !self.canvas_link_is_rewirable(&link_id) {
            self.status = Status {
                tone: Tone::Warn,
                message: "只能改接已确认的实现连线".to_string(),
            };
            cx.notify();
            return;
        }
        self.canvas.drag = None;
        self.canvas.hover = None;
        self.canvas.pending_rewire = Some(link_id);
        self.status = Status {
            tone: Tone::Info,
            message: "改接：请单击新的原文区域或代码块（Esc 取消）".to_string(),
        };
        cx.notify();
    }

    pub(super) fn canvas_menu_disconnect_action(&mut self, cx: &mut Context<Self>) {
        let Some(menu) = self.canvas.menu.take() else {
            return;
        };
        let CanvasMenuSubject::Link { link_id } = menu.subject else {
            cx.notify();
            return;
        };
        self.canvas.pending_rewire = None;
        self.disconnect_link_action(link_id, cx);
    }

    pub(super) fn on_canvas_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.canvas.active {
            return;
        }
        if self.canvas.note_edit.is_some() {
            window.focus(&self.canvas_focus, cx);
            window.prevent_default();
            window.request_virtual_keyboard();
            cx.stop_propagation();
            return;
        }
        let (bounds, viewport) = self.canvas_viewport();
        let scene = self.canvas_scene(viewport);
        let scroll_y = self.canvas.scroll_y.clamp(0.0, scene.max_scroll());
        let pointer = bounds.local_point(f32::from(event.position.x), f32::from(event.position.y));
        let hit = scene.hit_test(pointer, scroll_y);
        if let Some(link_id) = self.canvas.pending_rewire.clone() {
            self.canvas.hover = Some(hit.clone());
            self.canvas.menu = None;
            self.canvas.note_feedback = None;
            let target = match &hit {
                CanvasHit::Region { id } | CanvasHit::Port { region_id: id } => {
                    Some(CanvasWireEnd::Region(id.clone()))
                }
                CanvasHit::CodeCard { key } | CanvasHit::CodePort { key } => {
                    Some(CanvasWireEnd::Code(key.clone()))
                }
                _ => None,
            };
            match target {
                Some(target_end) => {
                    let endpoint = target_end.clone();
                    if self.rewire_canvas_link(&link_id, &endpoint, &target_end, &scene, cx) {
                        self.canvas.pending_rewire = None;
                    }
                }
                None if matches!(hit, CanvasHit::Empty | CanvasHit::Wire { .. }) => {
                    self.status = Status {
                        tone: Tone::Info,
                        message: "改接：请单击新的原文区域或代码块（Esc 取消）".to_string(),
                    };
                }
                None => {
                    self.status = Status {
                        tone: Tone::Warn,
                        message: "请单击新的原文区域或代码块完成改接（Esc 取消）".to_string(),
                    };
                }
            }
            window.prevent_default();
            cx.stop_propagation();
            cx.notify();
            return;
        }
        self.canvas.hover = Some(hit.clone());
        self.canvas.menu = None;
        self.canvas.note_feedback = None;
        match hit {
            CanvasHit::EditButton { target } => {
                if let Some(note_target) = canvas_note_target_for_target(&target) {
                    self.start_canvas_note_edit(note_target, window, cx);
                    window.prevent_default();
                    cx.stop_propagation();
                }
            }
            CanvasHit::Port { region_id } => {
                self.canvas_select_region_in_memory(&region_id);
                let Some(region) = scene.region(&region_id) else {
                    return;
                };
                if region.stale {
                    self.status = Status {
                        tone: Tone::Warn,
                        message: "PDF 指纹已变化，不能从旧框连线".to_string(),
                    };
                    cx.notify();
                    return;
                }
                self.canvas.drag = Some(CanvasDrag::Wire {
                    origin: CanvasWireEnd::Region(region_id),
                    start: region.output_port,
                    current: region.output_port,
                    target: None,
                    existing_link: None,
                    rejected: None,
                });
                cx.notify();
            }
            CanvasHit::CodePort { key } => {
                let Some(code) = scene.code(&key) else {
                    return;
                };
                self.canvas.drag = Some(CanvasDrag::Wire {
                    origin: CanvasWireEnd::Code(key),
                    start: code.input_port,
                    current: code.input_port,
                    target: None,
                    existing_link: None,
                    rejected: None,
                });
                cx.notify();
            }
            CanvasHit::ResizeHandle { target, corner } => {
                match &target {
                    CanvasTarget::Region { id } => {
                        if scene.region(id).is_some_and(|region| region.stale) {
                            self.status = Status {
                                tone: Tone::Warn,
                                message: "PDF 指纹已变化，不能缩放旧框".to_string(),
                            };
                            cx.notify();
                            return;
                        }
                        self.canvas_select_region_in_memory(id);
                    }
                    CanvasTarget::LinkNote { link_id } => {
                        self.canvas_select_link_in_memory(link_id);
                    }
                }
                let Some(original_rect) = scene.rect_for_target(&target) else {
                    return;
                };
                self.canvas.drag = Some(CanvasDrag::Resize {
                    target,
                    corner,
                    start_pointer: pointer,
                    original_rect,
                    preview_rect: original_rect,
                    moved: false,
                });
                cx.notify();
            }
            CanvasHit::Region { id } => {
                if scene.region(&id).is_some_and(|region| region.stale) {
                    self.canvas_select_region_in_memory(&id);
                    self.status = Status {
                        tone: Tone::Warn,
                        message: "PDF 指纹已变化，不能移动旧框".to_string(),
                    };
                    cx.notify();
                    return;
                }
                self.canvas_select_region_in_memory(&id);
                let Some(original_rect) =
                    scene.rect_for_target(&CanvasTarget::Region { id: id.clone() })
                else {
                    return;
                };
                let followers = scene
                    .descendant_regions(&id)
                    .into_iter()
                    .map(|(id, rect)| CanvasMovedRegion {
                        id,
                        original_rect: rect,
                        preview_rect: rect,
                    })
                    .collect();
                self.canvas.drag = Some(CanvasDrag::Move {
                    target: CanvasTarget::Region { id },
                    start_pointer: pointer,
                    original_rect,
                    preview_rect: original_rect,
                    moved: false,
                    nest_mode: true,
                    drop_parent: None,
                    followers,
                });
                cx.notify();
            }
            CanvasHit::LinkNote { link_id } => {
                self.canvas_select_link_in_memory(&link_id);
                if scene
                    .note(&format!("link-note:{link_id}"))
                    .is_some_and(|note| note.stale)
                {
                    self.status = Status {
                        tone: Tone::Warn,
                        message: "PDF 指纹已变化，不能移动旧批注".to_string(),
                    };
                    cx.notify();
                    return;
                }
                let target = CanvasTarget::LinkNote {
                    link_id: link_id.clone(),
                };
                let Some(original_rect) = scene.rect_for_target(&target) else {
                    return;
                };
                self.canvas.drag = Some(CanvasDrag::Move {
                    target,
                    start_pointer: pointer,
                    original_rect,
                    preview_rect: original_rect,
                    moved: false,
                    nest_mode: false,
                    drop_parent: None,
                    followers: Vec::new(),
                });
                cx.notify();
            }
            CanvasHit::Wire { link_id } => {
                if !self.canvas_select_link_in_memory(&link_id) {
                    cx.notify();
                    return;
                }
                let eligible = self
                    .session
                    .as_ref()
                    .and_then(|session| {
                        session
                            .registry()
                            .file
                            .links
                            .iter()
                            .find(|link| link.id == link_id)
                    })
                    .is_some_and(|link| {
                        link.region_id.is_some()
                            && link.review == Review::Confirmed
                            && link.role == Role::Implements
                            && !link.muted
                    });
                if eligible {
                    if let Some(wire) = scene.wires.iter().find(|wire| wire.link_id == link_id) {
                        let content_pointer = pointer.shifted(0.0, scroll_y);
                        let endpoint = if content_pointer.distance(wire.from)
                            <= content_pointer.distance(wire.to)
                        {
                            CanvasWireEnd::Region(wire.region_id.clone())
                        } else {
                            CanvasWireEnd::Code(wire.code_key.clone())
                        };
                        self.canvas.drag = Some(CanvasDrag::Rewire {
                            link_id,
                            endpoint,
                            original_from: wire.from,
                            original_to: wire.to,
                            start_pointer: content_pointer,
                            current: content_pointer,
                            moved: false,
                            target: None,
                            rejected: None,
                        });
                    }
                }
                cx.notify();
            }
            CanvasHit::CodeCard { .. } => {
                self.save_current_reading_selection();
                cx.notify();
            }
            CanvasHit::Empty => {
                self.set_selected_source_code_link(None);
                self.selected_region = None;
                self.selected_link = None;
                self.refresh_highlight();
                self.refresh_excerpt();
                self.save_current_reading_selection();
                cx.notify();
            }
        }
    }

    pub(super) fn on_canvas_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.canvas.active || self.canvas.note_edit.is_some() {
            return;
        }
        let (bounds, viewport) = self.canvas_viewport();
        let scene = self.canvas_scene(viewport);
        let scroll_y = self.canvas.scroll_y.clamp(0.0, scene.max_scroll());
        let pointer = bounds.local_point(f32::from(event.position.x), f32::from(event.position.y));
        let mut changed = false;
        if self.canvas.drag.is_none()
            && !(pointer.x >= 0.0
                && pointer.y >= 0.0
                && pointer.x <= bounds.width
                && pointer.y <= bounds.height)
        {
            if self.canvas.hover.take().is_some() {
                cx.notify();
            }
            return;
        }

        if self.canvas.drag.is_some() {
            if let Some(drag) = self.canvas.drag.as_mut() {
                match drag {
                    CanvasDrag::Move { .. } => updated_move_rect(drag, pointer),
                    CanvasDrag::Resize { .. } => {
                        updated_resize_rect(drag, pointer, bounds.width, bounds.height)
                    }
                    CanvasDrag::Rewire { .. } => {
                        updated_rewire_drag(drag, pointer.shifted(0.0, scroll_y))
                    }
                    CanvasDrag::Wire {
                        origin,
                        current,
                        target,
                        existing_link,
                        rejected,
                        ..
                    } => {
                        *current = pointer.shifted(0.0, scroll_y);
                        *target = match origin {
                            CanvasWireEnd::Region(_) => scene
                                .hit_code_card(pointer, scroll_y)
                                .map(CanvasWireEnd::Code),
                            CanvasWireEnd::Code(_) => scene
                                .hit_region_endpoint(pointer, scroll_y)
                                .map(CanvasWireEnd::Region),
                        };
                        *existing_link = None;
                        *rejected = None;
                    }
                }
            }
            if let Some(CanvasDrag::Move {
                preview_rect,
                moved: true,
                ..
            }) = self.canvas.drag.as_mut()
            {
                clamp_card_rect(preview_rect, bounds.width, bounds.height);
            }
            if let Some(drag) = self.canvas.drag.as_mut() {
                align_move_followers(drag);
            }
            changed = true;
        }

        if let Some(CanvasDrag::Move {
            target: CanvasTarget::Region { id },
            preview_rect,
            moved: true,
            nest_mode: true,
            drop_parent,
            ..
        }) = self.canvas.drag.as_mut()
        {
            *drop_parent = scene.drop_parent_for(id, *preview_rect, scroll_y, pointer);
        }

        if let Some(CanvasDrag::Wire {
            origin,
            target: Some(target_end),
            existing_link,
            rejected,
            ..
        }) = self.canvas.drag.as_mut()
        {
            let pair = match (origin, target_end) {
                (CanvasWireEnd::Region(region), CanvasWireEnd::Code(code)) => {
                    Some((region.as_str(), code.as_str()))
                }
                (CanvasWireEnd::Code(code), CanvasWireEnd::Region(region)) => {
                    Some((region.as_str(), code.as_str()))
                }
                _ => None,
            };
            if let Some((region_id, code)) = pair {
                if scene.region(region_id).is_some_and(|region| region.stale) {
                    *rejected = Some("stale".to_string());
                } else {
                    let duplicate = self.session.as_ref().and_then(|session| {
                        session
                            .registry()
                            .file
                            .links
                            .iter()
                            .find(|link| {
                                link.region_id.as_deref() == Some(region_id)
                                    && code_key(&link.code) == code
                                    && link.role == Role::Implements
                            })
                            .map(|link| link.id.clone())
                    });
                    if let Some(link_id) = duplicate {
                        *existing_link = Some(link_id);
                        *rejected = Some("duplicate".to_string());
                    }
                }
            }
        }

        if let Some(CanvasDrag::Rewire {
            link_id,
            endpoint,
            original_from,
            original_to,
            start_pointer,
            target,
            rejected,
            ..
        }) = self.canvas.drag.as_mut()
        {
            let original = self.session.as_ref().and_then(|session| {
                session
                    .registry()
                    .file
                    .links
                    .iter()
                    .find(|link| &link.id == link_id)
                    .cloned()
            });
            if let Some(original) = original {
                // Even on a short, nearly straight wire, leave the middle
                // fifth available for dragging either end to a new card.
                let grab_radius = CANVAS_WIRE_ENDPOINT_GRAB_RADIUS
                    .min(original_from.distance(*original_to) * 0.4);
                let body_grab = start_pointer.distance(*original_from) > grab_radius
                    && start_pointer.distance(*original_to) > grab_radius;
                let region_hit = scene
                    .hit_region_endpoint(pointer, scroll_y)
                    .map(CanvasWireEnd::Region);
                let code_hit = scene
                    .hit_code_card(pointer, scroll_y)
                    .map(CanvasWireEnd::Code);
                if body_grab {
                    match (&region_hit, &code_hit) {
                        (Some(CanvasWireEnd::Region(_)), None) => {
                            if let Some(region_id) = original.region_id.clone() {
                                *endpoint = CanvasWireEnd::Region(region_id);
                            }
                        }
                        (None, Some(CanvasWireEnd::Code(_))) => {
                            *endpoint = CanvasWireEnd::Code(code_key(&original.code));
                        }
                        _ => {}
                    }
                }
                *target = match &*endpoint {
                    CanvasWireEnd::Region(_) => region_hit,
                    CanvasWireEnd::Code(_) => code_hit,
                };
                *rejected = None;
                if let Some(target_endpoint) = target.as_ref() {
                    if *target_endpoint == *endpoint {
                        *rejected = Some("current".to_string());
                    } else {
                        let (target_region_id, target_code_key) =
                            match (&*endpoint, target_endpoint) {
                                (CanvasWireEnd::Region(_), CanvasWireEnd::Region(region_id)) => {
                                    (region_id.as_str(), code_key(&original.code))
                                }
                                (CanvasWireEnd::Code(_), CanvasWireEnd::Code(code_key_string)) => (
                                    original.region_id.as_deref().unwrap_or(""),
                                    code_key_string.clone(),
                                ),
                                _ => ("", String::new()),
                            };
                        if target_region_id.is_empty() {
                            *rejected = Some("missing".to_string());
                        } else if scene
                            .region(target_region_id)
                            .is_none_or(|region| region.stale)
                        {
                            *rejected = Some("stale".to_string());
                        } else if self.session.as_ref().is_some_and(|session| {
                            session.registry().file.links.iter().any(|link| {
                                link.id != original.id
                                    && link.role == Role::Implements
                                    && link.region_id.as_deref() == Some(target_region_id)
                                    && code_key(&link.code) == target_code_key
                            })
                        }) {
                            *rejected = Some("duplicate".to_string());
                        } else if !original.note.trim().is_empty() {
                            *rejected = Some("note".to_string());
                        } else if self.session.as_ref().is_some_and(|session| {
                            session.registry().file.evidence.iter().any(|evidence| {
                                evidence.link_id.as_deref() == Some(original.id.as_str())
                            })
                        }) {
                            *rejected = Some("evidence".to_string());
                        }
                    }
                }
            } else {
                *target = None;
                *rejected = Some("missing".to_string());
            }
        }

        let hit = scene.hit_test(pointer, scroll_y);
        if self.canvas.hover.as_ref() != Some(&hit) {
            self.canvas.hover = Some(hit);
            changed = true;
        }
        if changed {
            cx.notify();
        }
    }

    pub(super) fn on_canvas_mouse_up(
        &mut self,
        event: &MouseUpEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.canvas.active {
            return;
        }
        self.canvas.note_selecting = false;
        let Some(drag) = self.canvas.drag.take() else {
            return;
        };
        let (bounds, viewport) = self.canvas_viewport();
        let scene = self.canvas_scene(viewport);
        let scroll_y = self.canvas.scroll_y.clamp(0.0, scene.max_scroll());
        let pointer = bounds.local_point(f32::from(event.position.x), f32::from(event.position.y));
        match drag {
            CanvasDrag::Wire {
                origin,
                target,
                existing_link,
                rejected,
                ..
            } => {
                if let Some(link_id) = existing_link {
                    self.canvas_select_link_in_memory(&link_id);
                    self.save_current_reading_selection();
                    self.status = Status {
                        tone: Tone::Info,
                        message: "该区域与代码块已有关联，已选中已有连线".to_string(),
                    };
                    cx.notify();
                    return;
                }
                if let Some(reason) = rejected {
                    let message = if reason == "stale" {
                        "PDF 指纹已变化，不能连接到旧框".to_string()
                    } else {
                        format!("无法建立此连线（{reason}）")
                    };
                    self.status = Status {
                        tone: Tone::Warn,
                        message,
                    };
                    cx.notify();
                    return;
                }
                let pair = match (origin, target) {
                    (CanvasWireEnd::Region(region), Some(CanvasWireEnd::Code(code)))
                    | (CanvasWireEnd::Code(code), Some(CanvasWireEnd::Region(region))) => {
                        Some((region, code))
                    }
                    _ => None,
                };
                let Some((region_id, code_key_string)) = pair else {
                    self.status = Status {
                        tone: Tone::Info,
                        message: "未落在可连接的卡片上，已取消连线（未写入）".to_string(),
                    };
                    cx.notify();
                    return;
                };
                self.create_canvas_link(&region_id, &code_key_string, cx);
                cx.notify();
            }
            CanvasDrag::Move {
                target,
                preview_rect,
                moved,
                drop_parent,
                followers,
                ..
            } => {
                if !moved {
                    self.save_current_reading_selection();
                    cx.notify();
                    return;
                }
                self.finish_canvas_drag_commit(
                    &target,
                    preview_rect,
                    drop_parent,
                    &followers,
                    false,
                    &scene,
                    bounds,
                    viewport,
                    scroll_y,
                    pointer,
                    cx,
                );
                let _ = window;
                cx.notify();
            }
            CanvasDrag::Resize {
                target,
                preview_rect,
                moved,
                ..
            } => {
                if !moved {
                    cx.notify();
                    return;
                }
                self.finish_canvas_drag_commit(
                    &target,
                    preview_rect,
                    None,
                    &[],
                    true,
                    &scene,
                    bounds,
                    viewport,
                    scroll_y,
                    pointer,
                    cx,
                );
                cx.notify();
            }
            CanvasDrag::Rewire {
                link_id,
                endpoint,
                moved,
                target,
                rejected,
                ..
            } => {
                if !moved {
                    self.save_current_reading_selection();
                    cx.notify();
                    return;
                }
                if let Some(reason) = rejected {
                    self.canvas_select_link_in_memory(&link_id);
                    self.save_current_reading_selection();
                    self.status = Status {
                        tone: Tone::Warn,
                        message: canvas_rewire_rejection_message(&reason).to_string(),
                    };
                    cx.notify();
                    return;
                }
                let Some(target_endpoint) = target else {
                    self.status = Status {
                        tone: Tone::Info,
                        message: "未落在其他块上，已保留原连线（未写入）".to_string(),
                    };
                    cx.notify();
                    return;
                };
                self.rewire_canvas_link(&link_id, &endpoint, &target_endpoint, &scene, cx);
                cx.notify();
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn finish_canvas_drag_commit(
        &mut self,
        target: &CanvasTarget,
        mut preview: CanvasRect,
        drop_parent: Option<String>,
        followers: &[CanvasMovedRegion],
        resized: bool,
        scene: &super::canvas::CanvasBaseScene,
        bounds: CanvasBounds,
        viewport: CanvasViewport,
        _scroll_y: f32,
        _pointer: CanvasPoint,
        cx: &mut Context<Self>,
    ) {
        clamp_card_rect(&mut preview, bounds.width, bounds.height);
        let mut region_update: Option<Region> = None;
        if let CanvasTarget::Region { id } = target {
            if scene.region(id).is_some_and(|region| region.stale) {
                self.status = Status {
                    tone: Tone::Warn,
                    message: "PDF 指纹已变化，不能移动或缩放旧框".to_string(),
                };
                return;
            }
            if resized {
                let contains_children = scene
                    .regions
                    .iter()
                    .filter(|child| child.parent_id.as_deref() == Some(id.as_str()))
                    .all(|child| rect_contains_rect(preview, child.rect));
                if !contains_children {
                    self.status = Status {
                        tone: Tone::Warn,
                        message: "外框需要包含所有子区域，已保留原位置".to_string(),
                    };
                    return;
                }
                if let Some(parent_id) = scene
                    .region(id)
                    .and_then(|region| region.parent_id.as_deref())
                {
                    if scene
                        .region(parent_id)
                        .is_some_and(|parent| !rect_contains_rect(parent.rect, preview))
                    {
                        self.status = Status {
                            tone: Tone::Warn,
                            message: "子区域需要留在父区域内，已保留原位置".to_string(),
                        };
                        return;
                    }
                }
            }
            if !followers.is_empty()
                && !followers
                    .iter()
                    .all(|follower| rect_contains_rect(preview, follower.preview_rect))
            {
                self.status = Status {
                    tone: Tone::Warn,
                    message: "外框需要包含所有子区域，已保留原位置".to_string(),
                };
                return;
            }
            let parent_changed = scene
                .region(id)
                .is_some_and(|region| region.parent_id != drop_parent);
            if parent_changed {
                let Some(mut region) = self.session.as_ref().and_then(|session| {
                    session
                        .registry()
                        .file
                        .regions
                        .iter()
                        .find(|region| &region.id == id)
                        .cloned()
                }) else {
                    self.status = Status {
                        tone: Tone::Error,
                        message: "区域已不存在".to_string(),
                    };
                    return;
                };
                region.parent_id = drop_parent.clone();
                region_update = Some(region);
            }
        }
        let Some(document_path) = self.document.as_ref().map(|document| document.path.clone())
        else {
            return;
        };
        let page = self
            .document
            .as_ref()
            .and_then(|document| document.pdf.as_ref())
            .map(|pdf| pdf.current_page as u32 + 1)
            .unwrap_or(0);
        let normalized_document = super::normalize_path(&document_path);
        let mut targets = Vec::with_capacity(followers.len() + 1);
        targets.push((target.clone(), preview));
        targets.extend(followers.iter().map(|follower| {
            (
                CanvasTarget::Region {
                    id: follower.id.clone(),
                },
                follower.preview_rect,
            )
        }));
        let mut positions = Vec::new();
        for (position_target, rect) in targets {
            let Some(auto_rect) = scene.auto_rect_for_target(&position_target) else {
                return;
            };
            let Some(saved) = saved_position_from_rect(
                &document_path,
                &position_target,
                rect,
                auto_rect,
                viewport,
                page,
                false,
            ) else {
                return;
            };
            let unchanged = self.canvas_positions.iter().any(|position| {
                super::normalize_path(&position.document_path) == normalized_document
                    && position.note_key == saved.note_key
                    && position.page == saved.page
                    && position.x == saved.x
                    && position.y == saved.y
                    && position.width == saved.width
                    && position.height == saved.height
                    && position.inline == saved.inline
            });
            if unchanged {
                continue;
            }
            positions.push(MarginPosition {
                document_path: saved.document_path,
                note_key: saved.note_key,
                page: saved.page,
                x: saved.x,
                y: saved.y,
                width: saved.width,
                height: saved.height,
                inline: saved.inline,
                updated_at: 0,
            });
        }
        if positions.is_empty() && region_update.is_none() {
            return;
        }
        let result = self.session.as_mut().map(|session| match region_update {
            Some(region) if positions.is_empty() => session.upsert_region(region),
            region => session.upsert_canvas_layout(region, positions),
        });
        match result {
            Some(Ok(state)) => {
                self.sync_canvas_positions();
                self.canvas.hover = None;
                self.status = Status {
                    tone: Tone::Success,
                    message: format!("已保存布局（可撤销）· revision {}", state.registry_revision),
                };
                cx.notify();
            }
            Some(Err(error)) => {
                self.status = Status {
                    tone: Tone::Error,
                    message: error.to_string(),
                };
            }
            None => {}
        }
    }

    fn code_anchor_for_key(&self, key: &str) -> Option<CodeAnchor> {
        let session = self.session.as_ref()?;
        let file = &session.registry().file;
        file.links
            .iter()
            .map(|link| &link.code)
            .chain(file.code_blocks.iter().map(|block| &block.code))
            .find(|anchor| code_key(anchor) == key)
            .cloned()
    }

    fn create_canvas_link(
        &mut self,
        region_id: &str,
        code_key_string: &str,
        cx: &mut Context<Self>,
    ) {
        let Some(region) = self.session.as_ref().and_then(|session| {
            session
                .registry()
                .file
                .regions
                .iter()
                .find(|region| region.id == region_id)
                .cloned()
        }) else {
            self.status = Status {
                tone: Tone::Error,
                message: "区域已不存在".to_string(),
            };
            return;
        };
        if region.muted {
            self.status = Status {
                tone: Tone::Warn,
                message: "区域已静音，不能建立新关联".to_string(),
            };
            return;
        }
        let Some(code) = self.code_anchor_for_key(code_key_string) else {
            self.status = Status {
                tone: Tone::Error,
                message: "目标代码块已不存在".to_string(),
            };
            return;
        };
        let Some(links) = self
            .session
            .as_ref()
            .map(|session| session.registry().file.links.clone())
        else {
            return;
        };
        if links.iter().any(|link| {
            link.region_id.as_deref() == Some(region.id.as_str())
                && code_key(&link.code) == code_key_string
                && link.role == Role::Implements
        }) {
            if let Some(existing) = links.iter().find(|link| {
                link.region_id.as_deref() == Some(region.id.as_str())
                    && code_key(&link.code) == code_key_string
                    && link.role == Role::Implements
            }) {
                let existing_id = existing.id.clone();
                self.canvas_select_link_in_memory(&existing_id);
                self.save_current_reading_selection();
                self.status = Status {
                    tone: Tone::Info,
                    message: "该区域与代码块已有关联，已选中已有连线".to_string(),
                };
            }
            return;
        }
        let id = generate_canvas_link_id(&links);
        let link = Link {
            id: id.clone(),
            region_id: Some(region.id.clone()),
            role: Role::Implements,
            theory: TheoryAnchor {
                path: region.theory.path.clone(),
                heading: region.theory.heading.clone(),
                quote: region.theory.start.clone(),
            },
            code,
            note: String::new(),
            source: Source::User,
            review: Review::Confirmed,
            muted: false,
            created_at: String::new(),
            updated_at: String::new(),
        };
        let result = self
            .session
            .as_mut()
            .map(|session| session.upsert_link(link));
        match result {
            Some(Ok(state)) => {
                self.set_selected_source_code_link(None);
                self.selected_link = Some(id.clone());
                self.selected_region = Some(region.id.clone());
                self.refresh_highlight();
                self.refresh_excerpt();
                self.canvas.hover = None;
                self.canvas.note_feedback =
                    Some(format!("已建立关联 · revision {}", state.registry_revision));
                self.status = Status {
                    tone: Tone::Success,
                    message: format!(
                        "已建立区域与代码块的关联（可撤销）· revision {}",
                        state.registry_revision
                    ),
                };
                self.save_current_reading_selection();
            }
            Some(Err(error)) => {
                self.status = Status {
                    tone: Tone::Error,
                    message: error.to_string(),
                };
            }
            None => {}
        }
        cx.notify();
    }

    fn reject_canvas_rewire(&mut self, message: &str, cx: &mut Context<Self>) {
        self.status = Status {
            tone: Tone::Warn,
            message: message.to_string(),
        };
        cx.notify();
    }

    fn rewire_canvas_link(
        &mut self,
        link_id: &str,
        endpoint: &CanvasWireEnd,
        target: &CanvasWireEnd,
        scene: &super::canvas::CanvasBaseScene,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(mut link) = self.session.as_ref().and_then(|session| {
            session
                .registry()
                .file
                .links
                .iter()
                .find(|link| link.id == link_id)
                .cloned()
        }) else {
            self.reject_canvas_rewire("关联已不存在，请重新选择", cx);
            return false;
        };
        if link.region_id.is_none()
            || link.review != Review::Confirmed
            || link.role != Role::Implements
            || link.muted
        {
            self.reject_canvas_rewire("只能改接已确认的实现连线", cx);
            return false;
        }
        let Some(file) = self
            .session
            .as_ref()
            .map(|session| session.registry().file.clone())
        else {
            return false;
        };
        let Some(current_region_id) = link.region_id.clone() else {
            self.reject_canvas_rewire("关联缺少原文区域，无法改接", cx);
            return false;
        };
        let original_code_key = code_key(&link.code);
        let (target_region_id, target_code_key, same_endpoint) = match (endpoint, target) {
            (CanvasWireEnd::Region(_), CanvasWireEnd::Region(target_region_id)) => (
                target_region_id.clone(),
                original_code_key.clone(),
                target_region_id == &current_region_id,
            ),
            (CanvasWireEnd::Code(_), CanvasWireEnd::Code(target_code_key)) => (
                current_region_id.clone(),
                target_code_key.clone(),
                target_code_key == &original_code_key,
            ),
            _ => {
                self.reject_canvas_rewire("请改接到另一侧的同类块，原连线保持不变", cx);
                return false;
            }
        };
        if same_endpoint {
            self.reject_canvas_rewire(canvas_rewire_rejection_message("current"), cx);
            return false;
        }
        match scene.region(&target_region_id) {
            None => {
                self.reject_canvas_rewire("目标区域已变化，原连线保持不变", cx);
                return false;
            }
            Some(region) if region.stale => {
                self.reject_canvas_rewire(canvas_rewire_rejection_message("stale"), cx);
                return false;
            }
            Some(_) => {}
        }
        if file.links.iter().any(|other| {
            other.id != link.id
                && other.role == Role::Implements
                && other.region_id.as_deref() == Some(target_region_id.as_str())
                && code_key(&other.code) == target_code_key
        }) {
            self.reject_canvas_rewire(canvas_rewire_rejection_message("duplicate"), cx);
            return false;
        }
        match file
            .regions
            .iter()
            .find(|region| region.id == target_region_id)
        {
            None => {
                self.reject_canvas_rewire("目标区域已不存在，原连线保持不变", cx);
                return false;
            }
            Some(region) if region.muted => {
                self.reject_canvas_rewire("区域已静音，不能改接到这里", cx);
                return false;
            }
            Some(_) => {}
        }
        if !link.note.trim().is_empty() {
            self.reject_canvas_rewire(canvas_rewire_rejection_message("note"), cx);
            return false;
        }
        if file
            .evidence
            .iter()
            .any(|evidence| evidence.link_id.as_deref() == Some(link.id.as_str()))
        {
            self.reject_canvas_rewire(canvas_rewire_rejection_message("evidence"), cx);
            return false;
        }
        let mut detached = None;
        match endpoint {
            CanvasWireEnd::Region(_) => {
                let Some(region) = file
                    .regions
                    .iter()
                    .find(|region| region.id == target_region_id)
                    .cloned()
                else {
                    self.reject_canvas_rewire("目标区域已不存在，原连线保持不变", cx);
                    return false;
                };
                link.region_id = Some(region.id.clone());
                link.theory = TheoryAnchor {
                    path: region.theory.path,
                    heading: region.theory.heading,
                    quote: region.theory.start,
                };
            }
            CanvasWireEnd::Code(_) => {
                let Some(code) = self.code_anchor_for_key(&target_code_key) else {
                    self.reject_canvas_rewire("目标代码块已变化，原连线保持不变", cx);
                    return false;
                };
                let old_code_still_used =
                    file.links.iter().any(|other| {
                        other.id != link.id && code_key(&other.code) == original_code_key
                    }) || file
                        .code_blocks
                        .iter()
                        .any(|block| code_key(&block.code) == original_code_key);
                if !old_code_still_used {
                    let color = file
                        .regions
                        .iter()
                        .find(|region| Some(region.id.as_str()) == link.region_id.as_deref())
                        .map_or(0, canvas_region_tone);
                    detached = Some(CodeBlock {
                        id: generate_canvas_code_id(&file),
                        color,
                        code: link.code.clone(),
                    });
                }
                link.code = code;
            }
        }
        link.source = Source::User;
        let link_id = link.id.clone();
        let selected_region = link.region_id.clone();
        let detached_old_code = detached.is_some();
        let result = self
            .session
            .as_mut()
            .map(|session| session.rewire_link(link, detached));
        match result {
            Some(Ok(state)) => {
                self.set_selected_source_code_link(None);
                self.selected_link = Some(link_id);
                self.selected_region = selected_region;
                self.refresh_highlight();
                self.refresh_excerpt();
                self.canvas.hover = None;
                self.canvas.note_feedback =
                    Some(format!("已改接关联 · revision {}", state.registry_revision));
                self.status = Status {
                    tone: Tone::Success,
                    message: if detached_old_code {
                        format!(
                            "已改接连线，原代码块已保留（可撤销）· revision {}",
                            state.registry_revision
                        )
                    } else {
                        format!("已改接连线（可撤销）· revision {}", state.registry_revision)
                    },
                };
                self.save_current_reading_selection();
                true
            }
            Some(Err(error)) => {
                self.status = Status {
                    tone: Tone::Error,
                    message: error.to_string(),
                };
                false
            }
            None => false,
        }
    }

    pub(super) fn on_canvas_scroll(
        &mut self,
        event: &ScrollEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.canvas.active || self.canvas.note_edit.is_some() {
            return;
        }
        let (_, viewport) = self.canvas_viewport();
        let scene = self.canvas_scene(viewport);
        let delta = event.delta.pixel_delta(px(24.0));
        let dy = -f32::from(delta.y);
        let next = (self.canvas.scroll_y + dy).clamp(0.0, scene.max_scroll());
        if (next - self.canvas.scroll_y).abs() > f32::EPSILON {
            self.canvas.scroll_y = next;
            self.canvas.hover = None;
            self.canvas.menu = None;
            cx.notify();
        }
    }

    pub(super) fn on_canvas_note_scroll(
        &mut self,
        event: &ScrollEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.canvas.note_edit.is_none() {
            return;
        }
        cx.stop_propagation();
        self.canvas.note_follow_cursor = false;
        let delta = event.delta.pixel_delta(px(24.0));
        let dy = -f32::from(delta.y);
        let next = (self.canvas.note_scroll_y + dy).clamp(0.0, self.canvas.note_max_scroll);
        if (next - self.canvas.note_scroll_y).abs() > f32::EPSILON {
            self.canvas.note_scroll_y = next;
            cx.notify();
        }
    }

    pub(super) fn handle_canvas_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.center_view == CenterView::Document
            && self.editing_paper_note()
            && self.canvas_focus.is_focused(window)
        {
            return self.on_canvas_note_key_down(event, window, cx);
        }
        if !self.canvas.active || self.center_view != CenterView::Document {
            return false;
        }
        let key = event.keystroke.key.to_ascii_lowercase();
        let modifiers = event.keystroke.modifiers;
        if self.canvas.note_edit.is_some() {
            return self.on_canvas_note_key_down(event, window, cx);
        }
        // Tab can move from the cards to a toolbar button. Its Enter must
        // activate that control, even if a card remains selected.
        if key != "escape"
            && !self.root_focus.is_focused(window)
            && !self.canvas_focus.is_focused(window)
        {
            return false;
        }
        match key.as_str() {
            "escape" => {
                if self.canvas.drag.take().is_some() {
                    self.status = Status {
                        tone: Tone::Info,
                        message: "已取消操作，未写入 SQLite".to_string(),
                    };
                    cx.notify();
                    return true;
                }
                if self.canvas.pending_rewire.take().is_some() {
                    self.status = Status {
                        tone: Tone::Info,
                        message: "已取消改接，原连线保持不变".to_string(),
                    };
                    cx.notify();
                    return true;
                }
                if self.canvas.menu.take().is_some() {
                    cx.notify();
                    return true;
                }
                if modifiers.control || modifiers.platform || modifiers.alt || modifiers.shift {
                    return false;
                }
                if !self.canvas_kept_pair_selection()
                    && (self.selected_region.is_some() || self.selected_link.is_some())
                {
                    self.set_selected_source_code_link(None);
                    self.selected_region = None;
                    self.selected_link = None;
                    self.refresh_highlight();
                    self.refresh_excerpt();
                    cx.notify();
                    return true;
                }
                self.toggle_canvas_from_control(window, cx);
                true
            }
            "home" => {
                if let Some(target) = self.selected_canvas_target() {
                    self.reset_canvas_target_position(&target, cx);
                } else {
                    self.canvas.scroll_y = 0.0;
                    cx.notify();
                }
                true
            }
            "f10" if modifiers.shift => {
                if let Some(subject) = self.selected_canvas_menu_subject() {
                    self.open_canvas_menu(subject, cx);
                }
                true
            }
            "enter" => {
                let Some(target) = self.selected_canvas_target() else {
                    return false;
                };
                if let Some(note_target) = canvas_note_target_for_target(&target) {
                    self.start_canvas_note_edit(note_target, window, cx);
                    true
                } else {
                    false
                }
            }
            _ => false,
        }
    }

    fn canvas_note_selection_bytes(&self, text: &str) -> Option<Range<usize>> {
        let cursor = clamp_canvas_byte(text, self.canvas.note_cursor);
        let anchor = self
            .canvas
            .note_anchor
            .map(|anchor| clamp_canvas_byte(text, anchor))?;
        (anchor != cursor).then(|| anchor.min(cursor)..anchor.max(cursor))
    }

    fn push_canvas_note_history(&mut self, typing: bool) {
        let Some(text) = self.canvas.note_edit.as_ref().map(|edit| edit.text.clone()) else {
            return;
        };
        let index = self
            .canvas
            .note_history_index
            .min(self.canvas.note_history.len().saturating_sub(1));
        if self.canvas.note_history.get(index) == Some(&text) {
            return;
        }
        if typing && self.canvas.note_typing_group {
            if let Some(slot) = self.canvas.note_history.get_mut(index) {
                *slot = text;
                self.canvas.note_history.truncate(index + 1);
                self.canvas.note_history_index = index;
                return;
            }
        }
        self.canvas.note_history.truncate(index + 1);
        self.canvas.note_history.push(text);
        if self.canvas.note_history.len() > CANVAS_NOTE_HISTORY_LIMIT {
            let excess = self.canvas.note_history.len() - CANVAS_NOTE_HISTORY_LIMIT;
            self.canvas.note_history.drain(0..excess);
        }
        self.canvas.note_history_index = self.canvas.note_history.len().saturating_sub(1);
        self.canvas.note_typing_group = typing;
    }

    fn set_canvas_note_text(
        &mut self,
        text: String,
        cursor: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let target = self
            .canvas
            .note_edit
            .as_ref()
            .map(|edit| edit.target.clone());
        let Some(target) = target else {
            return;
        };
        let error = canvas_note_limit_error(&target, &text);
        if let Some(edit) = self.canvas.note_edit.as_mut() {
            edit.text = text;
            edit.error = error;
        }
        self.canvas.note_cursor = cursor;
        self.canvas.note_anchor = None;
        self.canvas.note_marked_range = None;
        self.canvas.note_follow_cursor = true;
        window.notify_text_input_changed(&self.canvas_focus);
        window.notify_text_selection_changed(&self.canvas_focus);
        cx.notify();
    }

    #[allow(clippy::too_many_arguments)] // debt: 参数聚合后再去掉
    fn apply_canvas_note_range(
        &mut self,
        start: usize,
        end: usize,
        replacement: &str,
        record_history: bool,
        typing: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (usize, usize) {
        let Some(current) = self.canvas.note_edit.as_ref().map(|edit| edit.text.clone()) else {
            return (0, 0);
        };
        let start = clamp_canvas_byte(&current, start);
        let end = clamp_canvas_byte(&current, end).max(start);
        let replacement = normalize_canvas_text(replacement);
        let mut next = current;
        next.replace_range(start..end, &replacement);
        let inserted_end = start + replacement.len();
        self.set_canvas_note_text(next, inserted_end, window, cx);
        if record_history {
            self.push_canvas_note_history(typing);
        }
        (start, inserted_end)
    }

    fn canvas_note_undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.canvas.note_edit.is_none() || self.canvas.note_history_index == 0 {
            return;
        }
        self.canvas.note_history_index -= 1;
        self.canvas.note_typing_group = false;
        let Some(text) = self
            .canvas
            .note_history
            .get(self.canvas.note_history_index)
            .cloned()
        else {
            return;
        };
        let cursor = text.len();
        self.set_canvas_note_text(text, cursor, window, cx);
    }

    fn canvas_note_redo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.canvas.note_edit.is_none()
            || self.canvas.note_history_index + 1 >= self.canvas.note_history.len()
        {
            return;
        }
        self.canvas.note_history_index += 1;
        self.canvas.note_typing_group = false;
        let Some(text) = self
            .canvas
            .note_history
            .get(self.canvas.note_history_index)
            .cloned()
        else {
            return;
        };
        let cursor = text.len();
        self.set_canvas_note_text(text, cursor, window, cx);
    }

    fn move_canvas_note_cursor(
        &mut self,
        target: usize,
        extend: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(text) = self.canvas.note_edit.as_ref().map(|edit| edit.text.clone()) else {
            return;
        };
        let new_cursor = clamp_canvas_byte(&text, target);
        if extend {
            if self.canvas.note_anchor.is_none() {
                self.canvas.note_anchor = Some(clamp_canvas_byte(&text, self.canvas.note_cursor));
            }
        } else {
            self.canvas.note_anchor = None;
        }
        self.canvas.note_cursor = new_cursor;
        self.canvas.note_marked_range = None;
        self.canvas.note_typing_group = false;
        self.canvas.note_follow_cursor = true;
        window.notify_text_selection_changed(&self.canvas_focus);
        cx.notify();
    }

    fn move_canvas_note_vertical(
        &mut self,
        down: bool,
        extend: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(text) = self.canvas.note_edit.as_ref().map(|edit| edit.text.clone()) else {
            return;
        };
        let cursor = clamp_canvas_byte(&text, self.canvas.note_cursor);
        let layout = &self.canvas.note_layout;
        let target = if layout.is_empty() {
            if down {
                text.len()
            } else {
                0
            }
        } else {
            let current = layout
                .iter()
                .min_by(|left, right| {
                    let left_delta = (left.byte as isize - cursor as isize).abs();
                    let right_delta = (right.byte as isize - cursor as isize).abs();
                    left_delta
                        .cmp(&right_delta)
                        .then_with(|| left.x.total_cmp(&right.x))
                })
                .copied();
            let Some(current) = current else {
                return;
            };
            let target_y = current.y
                + if down {
                    current.line_height
                } else {
                    -current.line_height
                };
            let candidates: Vec<_> = layout
                .iter()
                .filter(|position| (position.y - target_y).abs() < current.line_height * 0.55)
                .collect();
            if candidates.is_empty() {
                if down {
                    text.len()
                } else {
                    0
                }
            } else {
                candidates
                    .iter()
                    .min_by(|left, right| {
                        let left_distance =
                            (left.x - current.x).abs() + (left.y - target_y).abs() * 0.25;
                        let right_distance =
                            (right.x - current.x).abs() + (right.y - target_y).abs() * 0.25;
                        left_distance.total_cmp(&right_distance)
                    })
                    .map_or(cursor, |position| position.byte)
            }
        };
        self.move_canvas_note_cursor(target, extend, window, cx);
    }

    fn on_canvas_note_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.canvas.note_edit.is_none() {
            return false;
        }
        let key = event.keystroke.key.to_ascii_lowercase();
        let modifiers = event.keystroke.modifiers;
        if self.canvas.note_marked_range.is_some() && !matches!(key.as_str(), "escape" | "enter") {
            return false;
        }
        let secondary = if cx.platform_info().is_mac() {
            modifiers.platform
        } else {
            modifiers.control
        };
        if secondary && key == "enter" {
            self.commit_canvas_note_edit(Some(window), cx);
            return true;
        }
        if secondary && key == "s" {
            self.commit_canvas_note_edit(Some(window), cx);
            return true;
        }
        if key == "escape" {
            self.cancel_canvas_note_edit(Some(window), cx);
            return true;
        }
        if secondary && key == "a" {
            let Some(text) = self.canvas.note_edit.as_ref().map(|edit| edit.text.clone()) else {
                return false;
            };
            self.canvas.note_anchor = Some(0);
            self.canvas.note_cursor = text.len();
            self.canvas.note_marked_range = None;
            self.canvas.note_typing_group = false;
            self.canvas.note_follow_cursor = true;
            window.notify_text_selection_changed(&self.canvas_focus);
            cx.notify();
            return true;
        }
        if secondary && matches!(key.as_str(), "c" | "x" | "v") {
            let Some(text) = self.canvas.note_edit.as_ref().map(|edit| edit.text.clone()) else {
                return false;
            };
            let selection = self.canvas_note_selection_bytes(&text);
            match key.as_str() {
                "c" => {
                    if let Some(range) = selection {
                        if let Some(selected) = text.get(range) {
                            cx.write_to_clipboard(ClipboardItem::new_string(selected.to_string()));
                        }
                    }
                }
                "x" => {
                    if let Some(range) = selection {
                        self.apply_canvas_note_range(
                            range.start,
                            range.end,
                            "",
                            true,
                            false,
                            window,
                            cx,
                        );
                    }
                }
                "v" => {
                    if let Some(pasted) = cx.read_from_clipboard().and_then(|item| item.text()) {
                        let (start, end) = selection.map_or_else(
                            || {
                                let cursor = clamp_canvas_byte(&text, self.canvas.note_cursor);
                                (cursor, cursor)
                            },
                            |range| (range.start, range.end),
                        );
                        self.apply_canvas_note_range(start, end, &pasted, true, false, window, cx);
                    }
                }
                _ => {}
            }
            return true;
        }
        if secondary && key == "z" {
            if modifiers.shift {
                self.canvas_note_redo(window, cx);
            } else {
                self.canvas_note_undo(window, cx);
            }
            return true;
        }
        if secondary && key == "y" {
            self.canvas_note_redo(window, cx);
            return true;
        }
        let Some(text) = self.canvas.note_edit.as_ref().map(|edit| edit.text.clone()) else {
            return false;
        };
        let cursor = clamp_canvas_byte(&text, self.canvas.note_cursor);
        let selection = self.canvas_note_selection_bytes(&text);
        let extend = modifiers.shift;
        match key.as_str() {
            "left" => {
                let target = selection.map_or_else(
                    || previous_char_boundary(&text, cursor),
                    |range| range.start,
                );
                self.move_canvas_note_cursor(target, extend, window, cx);
                true
            }
            "right" => {
                let target =
                    selection.map_or_else(|| next_char_boundary(&text, cursor), |range| range.end);
                self.move_canvas_note_cursor(target, extend, window, cx);
                true
            }
            "up" => {
                self.move_canvas_note_vertical(false, extend, window, cx);
                true
            }
            "down" => {
                self.move_canvas_note_vertical(true, extend, window, cx);
                true
            }
            "home" => {
                let target = text[..cursor].rfind('\n').map_or(0, |index| index + 1);
                self.move_canvas_note_cursor(target, extend, window, cx);
                true
            }
            "end" => {
                let target = text[cursor..]
                    .find('\n')
                    .map_or(text.len(), |index| cursor + index);
                self.move_canvas_note_cursor(target, extend, window, cx);
                true
            }
            "enter" => {
                let (start, end) =
                    selection.map_or((cursor, cursor), |range| (range.start, range.end));
                self.apply_canvas_note_range(start, end, "\n", true, false, window, cx);
                true
            }
            "backspace" => {
                if let Some(range) = selection {
                    self.apply_canvas_note_range(
                        range.start,
                        range.end,
                        "",
                        true,
                        false,
                        window,
                        cx,
                    );
                } else if cursor > 0 {
                    let previous = previous_char_boundary(&text, cursor);
                    self.apply_canvas_note_range(previous, cursor, "", true, false, window, cx);
                }
                true
            }
            "delete" => {
                if let Some(range) = selection {
                    self.apply_canvas_note_range(
                        range.start,
                        range.end,
                        "",
                        true,
                        false,
                        window,
                        cx,
                    );
                } else if cursor < text.len() {
                    let next = next_char_boundary(&text, cursor);
                    self.apply_canvas_note_range(cursor, next, "", true, false, window, cx);
                }
                true
            }
            "tab" => {
                let (start, end) =
                    selection.map_or((cursor, cursor), |range| (range.start, range.end));
                self.apply_canvas_note_range(start, end, "  ", true, false, window, cx);
                true
            }
            _ => modifiers.control || modifiers.platform || modifiers.alt,
        }
    }

    fn canvas_note_byte_for_window_point(&self, point: gpui::Point<gpui::Pixels>) -> Option<usize> {
        let text = self.canvas.note_edit.as_ref()?.text.as_str();
        let bounds = self.canvas.note_last_bounds?;
        let local = bounds.localize(&point)?;
        let byte = nearest_glyph_position(
            &self.canvas.note_layout,
            CanvasPoint::new(
                f32::from(local.x),
                f32::from(local.y) + self.canvas.note_scroll_y,
            ),
        );
        Some(clamp_canvas_byte(text, byte))
    }

    pub(super) fn on_canvas_note_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.canvas.note_edit.is_none() {
            return;
        }
        cx.stop_propagation();
        self.canvas.note_typing_group = false;
        window.focus(&self.canvas_focus, cx);
        window.request_virtual_keyboard();
        if let Some(byte) = self.canvas_note_byte_for_window_point(event.position) {
            if event.modifiers.shift {
                let anchor = self.canvas.note_anchor.or(Some(clamp_canvas_byte(
                    self.canvas
                        .note_edit
                        .as_ref()
                        .map(|edit| edit.text.as_str())
                        .unwrap_or(""),
                    self.canvas.note_cursor,
                )));
                self.canvas.note_anchor = anchor;
                self.canvas.note_cursor = byte;
            } else {
                self.canvas.note_anchor = Some(byte);
                self.canvas.note_cursor = byte;
            }
            self.canvas.note_selecting = true;
            self.canvas.note_marked_range = None;
            self.canvas.note_follow_cursor = true;
            window.notify_text_selection_changed(&self.canvas_focus);
            cx.notify();
        }
    }

    pub(super) fn on_canvas_note_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.canvas.note_selecting
            || event.pressed_button != Some(MouseButton::Left)
            || self.canvas.note_edit.is_none()
        {
            return;
        }
        if let Some(byte) = self.canvas_note_byte_for_window_point(event.position) {
            if self.canvas.note_cursor != byte {
                self.canvas.note_cursor = byte;
                self.canvas.note_marked_range = None;
                self.canvas.note_follow_cursor = true;
                window.notify_text_selection_changed(&self.canvas_focus);
                cx.notify();
            }
        }
    }

    pub(super) fn on_canvas_note_mouse_up(
        &mut self,
        _event: &MouseUpEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.canvas.note_selecting {
            return;
        }
        self.canvas.note_selecting = false;
        let text = self
            .canvas
            .note_edit
            .as_ref()
            .map(|edit| edit.text.as_str())
            .unwrap_or("");
        let cursor = clamp_canvas_byte(text, self.canvas.note_cursor);
        if self.canvas.note_anchor == Some(cursor) {
            self.canvas.note_anchor = None;
        }
        window.notify_text_selection_changed(&self.canvas_focus);
        cx.notify();
    }

    pub(super) fn canvas_note_text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
    ) -> Option<String> {
        let text = self.canvas.note_edit.as_ref()?.text.as_str();
        let start = clamp_canvas_byte(text, offset_from_utf16(text, range_utf16.start));
        let end = clamp_canvas_byte(text, offset_from_utf16(text, range_utf16.end).max(start));
        actual_range.replace(offset_to_utf16(text, start)..offset_to_utf16(text, end));
        text.get(start..end).map(str::to_string)
    }

    pub(super) fn canvas_note_selection_for_input(&self) -> Option<UTF16Selection> {
        let text = self.canvas.note_edit.as_ref()?.text.as_str();
        let cursor = clamp_canvas_byte(text, self.canvas.note_cursor);
        let anchor = self
            .canvas
            .note_anchor
            .map(|anchor| clamp_canvas_byte(text, anchor))
            .unwrap_or(cursor);
        let (start, end, reversed) = if anchor <= cursor {
            (anchor, cursor, false)
        } else {
            (cursor, anchor, true)
        };
        Some(UTF16Selection {
            range: offset_to_utf16(text, start)..offset_to_utf16(text, end),
            reversed,
        })
    }

    pub(super) fn canvas_note_marked_text_range(&self) -> Option<Range<usize>> {
        let text = self.canvas.note_edit.as_ref()?.text.as_str();
        self.canvas.note_marked_range.as_ref().map(|range| {
            let start = clamp_canvas_byte(text, range.start);
            let end = clamp_canvas_byte(text, range.end).max(start);
            offset_to_utf16(text, start)..offset_to_utf16(text, end)
        })
    }

    pub(super) fn canvas_note_unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.canvas.note_marked_range.take().is_some() {
            self.push_canvas_note_history(true);
            window.notify_text_input_changed(&self.canvas_focus);
            cx.notify();
        }
    }

    pub(super) fn canvas_note_replace_input_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(text) = self.canvas.note_edit.as_ref().map(|edit| edit.text.clone()) else {
            return;
        };
        let (start, end) = if let Some(range) = range_utf16 {
            (
                clamp_canvas_byte(&text, offset_from_utf16(&text, range.start)),
                clamp_canvas_byte(&text, offset_from_utf16(&text, range.end)),
            )
        } else if let Some(marked) = self.canvas.note_marked_range.take() {
            (
                clamp_canvas_byte(&text, marked.start),
                clamp_canvas_byte(&text, marked.end),
            )
        } else if let Some(selection) = self.canvas_note_selection_bytes(&text) {
            (selection.start, selection.end)
        } else {
            let cursor = clamp_canvas_byte(&text, self.canvas.note_cursor);
            (cursor, cursor)
        };
        let typing = !new_text.is_empty() && !new_text.contains(['\n', '\r']);
        self.apply_canvas_note_range(start, end.max(start), new_text, true, typing, window, cx);
    }

    pub(super) fn canvas_note_replace_and_mark_input_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(text) = self.canvas.note_edit.as_ref().map(|edit| edit.text.clone()) else {
            return;
        };
        let (start, end) = if let Some(range) = range_utf16 {
            (
                clamp_canvas_byte(&text, offset_from_utf16(&text, range.start)),
                clamp_canvas_byte(&text, offset_from_utf16(&text, range.end)),
            )
        } else if let Some(marked) = self.canvas.note_marked_range.take() {
            (
                clamp_canvas_byte(&text, marked.start),
                clamp_canvas_byte(&text, marked.end),
            )
        } else if let Some(selection) = self.canvas_note_selection_bytes(&text) {
            (selection.start, selection.end)
        } else {
            let cursor = clamp_canvas_byte(&text, self.canvas.note_cursor);
            (cursor, cursor)
        };
        let replacement = normalize_canvas_text(new_text);
        let mut next = text;
        next.replace_range(start..end.max(start), &replacement);
        let insertion_end = start + replacement.len();
        if let Some(selected) = new_selected_range_utf16 {
            let relative_start = clamp_canvas_byte(
                &replacement,
                offset_from_utf16(&replacement, selected.start),
            );
            let relative_end = clamp_canvas_byte(
                &replacement,
                offset_from_utf16(&replacement, selected.end).max(relative_start),
            );
            if let Some(edit) = self.canvas.note_edit.as_mut() {
                edit.text = next;
                edit.error = canvas_note_limit_error(&edit.target, &edit.text);
            }
            self.canvas.note_anchor =
                (relative_start != relative_end).then_some(start + relative_start);
            self.canvas.note_cursor = start + relative_end;
        } else if let Some(edit) = self.canvas.note_edit.as_mut() {
            edit.text = next;
            edit.error = canvas_note_limit_error(&edit.target, &edit.text);
            self.canvas.note_cursor = insertion_end;
            self.canvas.note_anchor = None;
        } else {
            return;
        }
        self.canvas.note_marked_range = if replacement.is_empty() {
            None
        } else {
            Some(start..insertion_end)
        };
        window.notify_text_input_changed(&self.canvas_focus);
        window.notify_text_selection_changed(&self.canvas_focus);
        cx.notify();
    }

    pub(super) fn canvas_note_bounds_for_range(
        &self,
        range_utf16: Range<usize>,
        bounds: Bounds<gpui::Pixels>,
    ) -> Option<Bounds<gpui::Pixels>> {
        let text = self.canvas.note_edit.as_ref()?.text.as_str();
        let layout = &self.canvas.note_layout;
        if layout.is_empty() {
            return None;
        }
        let start_byte = clamp_canvas_byte(text, offset_from_utf16(text, range_utf16.start));
        let end_byte = clamp_canvas_byte(
            text,
            offset_from_utf16(text, range_utf16.end).max(start_byte),
        );
        let start = layout
            .iter()
            .find(|position| position.byte >= start_byte)
            .or_else(|| layout.last())?;
        let end = layout
            .iter()
            .rev()
            .find(|position| position.byte <= end_byte)
            .or_else(|| layout.first())?;
        let scroll_y = self.canvas.note_scroll_y;
        let top = bounds.top() + px(start.y - scroll_y);
        let bottom = bounds.top() + px(start.y.max(end.y) + start.line_height - scroll_y);
        let left = bounds.left() + px(start.x.min(end.x));
        let right = bounds.left() + px(start.x.max(end.x));
        Some(Bounds::from_corners(point(left, top), point(right, bottom)))
    }

    pub(super) fn canvas_note_character_index_for_point(
        &self,
        point: gpui::Point<gpui::Pixels>,
    ) -> Option<usize> {
        let text = self.canvas.note_edit.as_ref()?.text.as_str();
        let bounds = self.canvas.note_last_bounds?;
        let local = bounds.localize(&point)?;
        let byte = nearest_glyph_position(
            &self.canvas.note_layout,
            CanvasPoint::new(
                f32::from(local.x),
                f32::from(local.y) + self.canvas.note_scroll_y,
            ),
        );
        Some(offset_to_utf16(text, clamp_canvas_byte(text, byte)))
    }

    pub(super) fn canvas_note_text_length_utf16(&self) -> usize {
        self.canvas
            .note_edit
            .as_ref()
            .map_or(0, |edit| edit.text.encode_utf16().count())
    }

    pub(super) fn canvas_note_set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(text) = self.canvas.note_edit.as_ref().map(|edit| edit.text.clone()) else {
            return;
        };
        let start = clamp_canvas_byte(&text, offset_from_utf16(&text, range_utf16.start));
        let end = clamp_canvas_byte(&text, offset_from_utf16(&text, range_utf16.end).max(start));
        self.canvas.note_cursor = end;
        self.canvas.note_anchor = (start != end).then_some(start);
        window.notify_text_selection_changed(&self.canvas_focus);
        cx.notify();
    }

    pub(super) fn canvas_note_accepts_text_input(&self) -> bool {
        self.canvas.note_edit.is_some()
    }
}
