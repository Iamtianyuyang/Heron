use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use gpui::{
    div, fill, point, prelude::*, px, relative, rgb, rgba, size, AnyElement, App, Bounds, Context,
    CursorStyle, Element, ElementId, ElementInputHandler, Entity, GlobalElementId,
    InspectorElementId, IntoElement, LayoutId, MouseButton, PaintQuad, ShapedLine, SharedString,
    Style, TextRun, UTF16Selection, Window,
};
use heron_domain::links::{Link, Region, RegionKind, Role};

use super::design::tokens::{
    self, ACCENT, ACCENT_SOFT, DANGER as ERROR, DISABLED as FAINT, MUTED, PANEL, TEXT,
};
use super::{
    kind_label, next_char_boundary, offset_from_utf16, offset_to_utf16, previous_char_boundary,
    role_label, HeronApp, Tone, PALETTE,
};

const MAX_LABEL_BYTES: usize = 200;
const MAX_SUMMARY_BYTES: usize = 2_000;
const MAX_NOTE_BYTES: usize = 4_096;

// 保留其余类型的选择器编号，旧记录的类型仅在用户主动选择时更新。
const REGION_KINDS: [(usize, RegionKind); 7] = [
    (0, RegionKind::Assumption),
    (1, RegionKind::Definition),
    (2, RegionKind::Derivation),
    (3, RegionKind::Objective),
    (4, RegionKind::Algorithm),
    (6, RegionKind::Caveat),
    (7, RegionKind::Other),
];

const ROLES: [Role; 5] = [
    Role::Implements,
    Role::Assumes,
    Role::Validates,
    Role::Caveat,
    Role::Reference,
];

static NEXT_RECORD_SEQUENCE: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum InspectorField {
    RegionLabel,
    RegionSummary,
    LinkNote,
}

#[derive(Clone, Debug)]
pub(super) enum InspectorEdit {
    Region {
        region_id: String,
        label: String,
        summary: String,
        kind: RegionKind,
        original_label: String,
        original_summary: String,
        original_kind: RegionKind,
        original_color: Option<u8>,
        color: Option<u8>,
        field: InspectorField,
        error: Option<String>,
    },
    Link {
        link_id: String,
        note: String,
        role: Role,
        original_note: String,
        original_role: Role,
        error: Option<String>,
    },
}

impl InspectorEdit {
    fn is_dirty(&self) -> bool {
        match self {
            Self::Region {
                label,
                summary,
                kind,
                original_label,
                original_summary,
                original_kind,
                original_color,
                color,
                ..
            } => {
                label != original_label
                    || summary != original_summary
                    || kind != original_kind
                    || color != original_color
            }
            Self::Link {
                note,
                role,
                original_note,
                original_role,
                ..
            } => note != original_note || role != original_role,
        }
    }

    fn field(&self) -> InspectorField {
        match self {
            Self::Region { field, .. } => *field,
            Self::Link { .. } => InspectorField::LinkNote,
        }
    }

    fn text(&self) -> &str {
        match self {
            Self::Region {
                field: InspectorField::RegionLabel,
                label,
                ..
            } => label,
            Self::Region {
                field: InspectorField::RegionSummary,
                summary,
                ..
            } => summary,
            Self::Region { label, .. } => label,
            Self::Link { note, .. } => note,
        }
    }

    fn text_mut(&mut self) -> &mut String {
        match self {
            Self::Region {
                field: InspectorField::RegionSummary,
                summary,
                ..
            } => summary,
            Self::Region { label, .. } => label,
            Self::Link { note, .. } => note,
        }
    }

    fn set_error(&mut self, message: Option<String>) {
        match self {
            Self::Region { error, .. } | Self::Link { error, .. } => *error = message,
        }
    }
}

fn generate_record_id(prefix: &str) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos());
    let sequence = NEXT_RECORD_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    format!("{prefix}_{nanos:x}_{sequence:x}")
}

fn truncate_utf8_bytes(text: &str, limit: usize) -> String {
    if text.len() <= limit {
        return text.to_string();
    }
    let mut end = limit;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_string()
}

fn clamp_char_boundary(text: &str, mut index: usize) -> usize {
    index = index.min(text.len());
    while index > 0 && !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}

fn sanitize_single_line(text: &str) -> String {
    single_line_display(text)
}

fn single_line_display(text: &str) -> String {
    text.chars()
        .map(|character| {
            if matches!(character, '\r' | '\n' | '\t') {
                ' '
            } else {
                character
            }
        })
        .collect()
}

fn unused_region_tone(regions: &[Region]) -> u8 {
    for tone in 0..PALETTE.len() as u8 {
        if !regions.iter().any(|region| region.color == Some(tone)) {
            return tone;
        }
    }
    (regions.len() % PALETTE.len()) as u8
}

impl HeronApp {
    pub(super) fn discard_inspector_edit(&mut self) {
        self.inspector_edit = None;
        self.inspector_cursor = 0;
        self.inspector_anchor = None;
        self.inspector_marked_range = None;
        self.inspector_last_layout = None;
        self.inspector_last_bounds = None;
    }

    pub(super) fn inspector_has_unsaved_changes(&self) -> bool {
        self.inspector_edit
            .as_ref()
            .is_some_and(InspectorEdit::is_dirty)
    }

    pub(super) fn guard_dirty_inspector(&mut self, destination: &str) -> bool {
        if !self.inspector_has_unsaved_changes() {
            return false;
        }
        self.status = super::Status {
            tone: Tone::Warn,
            message: format!(
                "检查器有未保存修改，已保留草稿；请先保存或取消编辑，再{destination}。"
            ),
        };
        true
    }

    pub(super) fn inspector_region_is_editing(&self, region_id: &str) -> bool {
        matches!(
            &self.inspector_edit,
            Some(InspectorEdit::Region { region_id: editing, .. }) if editing == region_id
        )
    }

    pub(super) fn inspector_link_is_editing(&self, link_id: &str) -> bool {
        matches!(
            &self.inspector_edit,
            Some(InspectorEdit::Link { link_id: editing, .. }) if editing == link_id
        )
    }

    pub(super) fn start_region_edit(
        &mut self,
        region_id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.inspector_region_is_editing(&region_id) {
            window.focus(&self.inspector_focus, cx);
            window.request_virtual_keyboard();
            cx.notify();
            return;
        }
        if self.guard_dirty_inspector("编辑其他区域") {
            cx.notify();
            return;
        }
        if self.selected_region.as_deref() != Some(region_id.as_str())
            || self.selected_link.is_some()
        {
            self.select_region(&region_id, cx);
        } else {
            self.discard_inspector_edit();
        }
        let Some(region) = self.session.as_ref().and_then(|session| {
            session
                .registry()
                .file
                .regions
                .iter()
                .find(|region| region.id == region_id)
                .cloned()
        }) else {
            self.status = super::Status {
                tone: Tone::Error,
                message: "区域已不存在，请重新选择".to_string(),
            };
            cx.notify();
            return;
        };
        self.end_editor_typing_group();
        self.inspector_cursor = region.label.len();
        self.inspector_anchor = None;
        self.inspector_marked_range = None;
        self.inspector_last_layout = None;
        self.inspector_last_bounds = None;
        self.inspector_edit = Some(InspectorEdit::Region {
            region_id: region.id,
            original_label: region.label.clone(),
            original_summary: region.summary.clone(),
            original_kind: region.kind,
            original_color: region.color,
            label: region.label,
            summary: region.summary,
            kind: region.kind,
            color: region.color,
            field: InspectorField::RegionLabel,
            error: None,
        });
        window.focus(&self.inspector_focus, cx);
        window.request_virtual_keyboard();
        window.notify_text_input_changed(&self.inspector_focus);
        window.notify_text_selection_changed(&self.inspector_focus);
        cx.notify();
    }

    pub(super) fn start_link_edit(
        &mut self,
        link_id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.inspector_link_is_editing(&link_id) {
            window.focus(&self.inspector_focus, cx);
            window.request_virtual_keyboard();
            cx.notify();
            return;
        }
        if self.guard_dirty_inspector("编辑其他关联") {
            cx.notify();
            return;
        }
        if self.selected_link.as_deref() != Some(link_id.as_str()) {
            self.select_link(&link_id, cx);
        } else {
            self.discard_inspector_edit();
        }
        let Some(link) = self.session.as_ref().and_then(|session| {
            session
                .registry()
                .file
                .links
                .iter()
                .find(|link| link.id == link_id)
                .cloned()
        }) else {
            self.status = super::Status {
                tone: Tone::Error,
                message: "关联已不存在，请重新选择".to_string(),
            };
            cx.notify();
            return;
        };
        self.end_editor_typing_group();
        self.inspector_cursor = link.note.len();
        self.inspector_anchor = None;
        self.inspector_marked_range = None;
        self.inspector_last_layout = None;
        self.inspector_last_bounds = None;
        self.inspector_edit = Some(InspectorEdit::Link {
            link_id: link.id,
            original_role: link.role,
            original_note: link.note.clone(),
            note: link.note,
            role: link.role,
            error: None,
        });
        window.focus(&self.inspector_focus, cx);
        window.request_virtual_keyboard();
        window.notify_text_input_changed(&self.inspector_focus);
        window.notify_text_selection_changed(&self.inspector_focus);
        cx.notify();
    }

    pub(super) fn focus_inspector_field(
        &mut self,
        field: InspectorField,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(edit) = self.inspector_edit.as_mut() else {
            return;
        };
        let same_field = edit.field() == field;
        match edit {
            InspectorEdit::Region { field: current, .. }
                if matches!(
                    field,
                    InspectorField::RegionLabel | InspectorField::RegionSummary
                ) =>
            {
                *current = field;
            }
            InspectorEdit::Link { .. } if field == InspectorField::LinkNote => {}
            _ => return,
        }
        if !same_field {
            self.inspector_cursor = edit.text().len();
            self.inspector_anchor = None;
            self.inspector_marked_range = None;
            self.inspector_last_layout = None;
            self.inspector_last_bounds = None;
        }
        window.focus(&self.inspector_focus, cx);
        window.request_virtual_keyboard();
        window.notify_text_input_changed(&self.inspector_focus);
        window.notify_text_selection_changed(&self.inspector_focus);
        cx.notify();
    }

    fn finish_inspector_edit(&mut self, window: Option<&mut Window>, cx: &mut Context<Self>) {
        self.discard_inspector_edit();
        if let Some(window) = window {
            if self.editing && self.editor.is_some() {
                self.focus_source(window, cx);
            } else {
                window.focus(&self.root_focus, cx);
            }
        }
        cx.notify();
    }

    pub(super) fn cancel_inspector_edit(
        &mut self,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        if self.inspector_edit.is_none() {
            return;
        }
        self.status = super::Status {
            tone: Tone::Info,
            message: "已取消编辑，未写入 SQLite".to_string(),
        };
        self.finish_inspector_edit(window, cx);
    }

    fn set_inspector_error(&mut self, message: String, cx: &mut Context<Self>) {
        if let Some(edit) = self.inspector_edit.as_mut() {
            edit.set_error(Some(message.clone()));
        }
        self.status = super::Status {
            tone: Tone::Error,
            message,
        };
        cx.notify();
    }

    pub(super) fn commit_inspector_edit(
        &mut self,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        let Some(edit) = self.inspector_edit.clone() else {
            return;
        };
        match edit {
            InspectorEdit::Region {
                region_id,
                label,
                summary,
                kind,
                original_color,
                color,
                ..
            } => {
                let label = label.trim().to_string();
                let summary = summary.trim().to_string();
                if label.is_empty() {
                    self.set_inspector_error("请填写区域名称。".to_string(), cx);
                    return;
                }
                if label.len() > MAX_LABEL_BYTES {
                    self.set_inspector_error(
                        format!("名称超过 {MAX_LABEL_BYTES} 字节（约 66 个汉字），请缩短后保存。"),
                        cx,
                    );
                    return;
                }
                if summary.len() > MAX_SUMMARY_BYTES {
                    self.set_inspector_error(
                        format!("摘要超过 {MAX_SUMMARY_BYTES} 字节，请缩短后保存。"),
                        cx,
                    );
                    return;
                }
                let Some(original) = self.session.as_ref().and_then(|session| {
                    session
                        .registry()
                        .file
                        .regions
                        .iter()
                        .find(|region| region.id == region_id)
                        .cloned()
                }) else {
                    self.set_inspector_error("区域已不存在，请重新选择。".to_string(), cx);
                    return;
                };
                if label == original.label
                    && summary == original.summary
                    && kind == original.kind
                    && color == original_color
                {
                    self.status = super::Status {
                        tone: Tone::Info,
                        message: "没有修改".to_string(),
                    };
                    self.finish_inspector_edit(window, cx);
                    return;
                }
                let mut updated = original;
                updated.label = label.clone();
                updated.summary = summary;
                updated.kind = kind;
                updated.color = color;
                let result = self
                    .session
                    .as_mut()
                    .map(|session| session.upsert_region(updated));
                match result {
                    Some(Ok(state)) => {
                        self.status = super::Status {
                            tone: Tone::Success,
                            message: format!(
                                "已更新区域「{label}」（可撤销）· revision {}",
                                state.registry_revision
                            ),
                        };
                        self.finish_inspector_edit(window, cx);
                        self.sanitize_selection(cx);
                    }
                    Some(Err(error)) => self.set_inspector_error(error.to_string(), cx),
                    None => self.set_inspector_error("项目尚未打开".to_string(), cx),
                }
            }
            InspectorEdit::Link {
                link_id,
                note,
                role,
                ..
            } => {
                let note = note.trim().to_string();
                if note.len() > MAX_NOTE_BYTES {
                    self.set_inspector_error(
                        format!("备注超过 {MAX_NOTE_BYTES} 字节，请缩短后保存。"),
                        cx,
                    );
                    return;
                }
                let Some(original) = self.session.as_ref().and_then(|session| {
                    session
                        .registry()
                        .file
                        .links
                        .iter()
                        .find(|link| link.id == link_id)
                        .cloned()
                }) else {
                    self.set_inspector_error("关联已不存在，请重新选择。".to_string(), cx);
                    return;
                };
                if note == original.note && role == original.role {
                    self.status = super::Status {
                        tone: Tone::Info,
                        message: "没有修改".to_string(),
                    };
                    self.finish_inspector_edit(window, cx);
                    return;
                }
                let mut updated = original;
                updated.note = note.clone();
                updated.role = role;
                let result = self
                    .session
                    .as_mut()
                    .map(|session| session.upsert_link(updated));
                match result {
                    Some(Ok(state)) => {
                        let message = if note.is_empty() {
                            format!(
                                "已清空关联备注（可撤销）· revision {}",
                                state.registry_revision
                            )
                        } else {
                            format!(
                                "已更新关联批注（可撤销）· revision {}",
                                state.registry_revision
                            )
                        };
                        self.status = super::Status {
                            tone: Tone::Success,
                            message,
                        };
                        self.finish_inspector_edit(window, cx);
                        self.sanitize_selection(cx);
                    }
                    Some(Err(error)) => self.set_inspector_error(error.to_string(), cx),
                    None => self.set_inspector_error("项目尚未打开".to_string(), cx),
                }
            }
        }
    }

    pub(super) fn set_inspector_region_kind(&mut self, kind: RegionKind, cx: &mut Context<Self>) {
        if let Some(InspectorEdit::Region {
            kind: current,
            error,
            ..
        }) = self.inspector_edit.as_mut()
        {
            *current = kind;
            *error = None;
            cx.notify();
        }
    }

    pub(super) fn set_inspector_region_color(&mut self, tone: u8, cx: &mut Context<Self>) {
        if let Some(InspectorEdit::Region { color, error, .. }) = self.inspector_edit.as_mut() {
            *color = Some(tone);
            *error = None;
            cx.notify();
        }
    }

    pub(super) fn set_inspector_link_role(&mut self, role: Role, cx: &mut Context<Self>) {
        if let Some(InspectorEdit::Link {
            role: current,
            error,
            ..
        }) = self.inspector_edit.as_mut()
        {
            *current = role;
            *error = None;
            cx.notify();
        }
    }

    pub(super) fn duplicate_region_action(&mut self, region_id: String, cx: &mut Context<Self>) {
        if self.guard_dirty_inspector("新增区域副本") {
            cx.notify();
            return;
        }
        let Some(original) = self.session.as_ref().and_then(|session| {
            session
                .registry()
                .file
                .regions
                .iter()
                .find(|region| region.id == region_id)
                .cloned()
        }) else {
            self.status = super::Status {
                tone: Tone::Error,
                message: "区域已不存在，无法新增副本".to_string(),
            };
            cx.notify();
            return;
        };
        let (new_id, tone) = {
            let session = self.session.as_ref().expect("checked above");
            let existing = &session.registry().file.regions;
            let mut new_id = generate_record_id("reg_gpui");
            while existing.iter().any(|region| region.id == new_id) {
                new_id = generate_record_id("reg_gpui");
            }
            (new_id, unused_region_tone(existing))
        };
        let mut copy = original.clone();
        copy.id = new_id;
        // Historical kinds can only be retained on the original record.
        if copy.kind == RegionKind::Experiment {
            copy.kind = RegionKind::Other;
        }
        copy.label = truncate_utf8_bytes(
            &if original.label.trim().is_empty() {
                "新区域".to_string()
            } else {
                format!("{}（副本）", original.label.trim())
            },
            MAX_LABEL_BYTES,
        );
        copy.color = Some(tone);
        copy.created_at.clear();
        copy.updated_at.clear();
        let new_id = copy.id.clone();
        let label = copy.label.clone();
        let result = self
            .session
            .as_mut()
            .map(|session| session.upsert_region(copy));
        match result {
            Some(Ok(state)) => {
                self.discard_inspector_edit();
                self.select_region(&new_id, cx);
                self.status = super::Status {
                    tone: Tone::Success,
                    message: format!(
                        "已新增区域「{label}」（可撤销）· revision {}",
                        state.registry_revision
                    ),
                };
                cx.notify();
            }
            Some(Err(error)) => {
                self.status = super::Status {
                    tone: Tone::Error,
                    message: error.to_string(),
                };
                cx.notify();
            }
            None => {}
        }
    }

    fn inspector_field_box(
        &self,
        caption: &'static str,
        field: InspectorField,
        value: &str,
        placeholder: &'static str,
        selector: &'static str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let active = self
            .inspector_edit
            .as_ref()
            .is_some_and(|edit| edit.field() == field);
        let listener = cx.listener(move |this, _, window, cx| {
            cx.stop_propagation();
            this.focus_inspector_field(field, window, cx);
        });
        let mut input = div()
            .id(selector)
            .debug_selector(move || selector.to_string())
            .h(px(tokens::ROW))
            .w_full()
            .px_2()
            .flex()
            .items_center()
            .rounded_md()
            .border_1()
            .border_color(if active {
                rgb(ACCENT)
            } else {
                rgba(tokens::BORDER_RGBA)
            })
            .bg(rgb(if active { tokens::CURRENT_LINE } else { PANEL }))
            .text_size(px(tokens::BODY))
            .text_color(rgb(TEXT))
            .cursor(CursorStyle::IBeam)
            .on_mouse_down(MouseButton::Left, listener);
        if active {
            input = input
                .track_focus(&self.inspector_focus)
                .on_key_down(cx.listener(Self::on_inspector_key_down))
                .child(InspectorInputElement {
                    app: cx.entity(),
                    field,
                });
        } else if value.is_empty() {
            input = input.child(
                div()
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(FAINT))
                    .child(placeholder),
            );
        } else {
            let display = single_line_display(value);
            input = input.child(
                div()
                    .min_w(px(0.))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .truncate()
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(TEXT))
                    .child(display),
            );
        }
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(MUTED))
                    .child(caption),
            )
            .child(input)
            .into_any_element()
    }

    pub(super) fn render_region_edit(&self, region: &Region, cx: &mut Context<Self>) -> AnyElement {
        let Some(InspectorEdit::Region {
            label,
            summary,
            kind,
            color,
            error,
            ..
        }) = self
            .inspector_edit
            .as_ref()
            .filter(|edit| matches!(edit, InspectorEdit::Region { region_id, .. } if region_id == &region.id))
        else {
            return div().into_any_element();
        };
        let label = label.clone();
        let summary = summary.clone();
        let kind = *kind;
        let color = *color;
        let error = error.clone();
        let active_tone = color.unwrap_or(0) as usize % PALETTE.len();

        let label_box = self.inspector_field_box(
            "名称",
            InspectorField::RegionLabel,
            &label,
            "例如：前向过程",
            "region-edit-label",
            cx,
        );
        let summary_box = self.inspector_field_box(
            "摘要",
            InspectorField::RegionSummary,
            &summary,
            "这一段在原理中起什么作用（可选）",
            "region-edit-summary",
            cx,
        );
        let kind_chips = REGION_KINDS.iter().map(|&(index, ref option)| {
            let selected = kind == *option;
            div()
                .id(("region-kind", index))
                .debug_selector(move || format!("region-kind-{index}"))
                .px(px(6.))
                .py(px(2.))
                .rounded_sm()
                .border_1()
                .border_color(if selected {
                    rgb(ACCENT)
                } else {
                    rgba(tokens::BORDER_RGBA)
                })
                .bg(rgb(if selected { ACCENT_SOFT } else { PANEL }))
                .text_size(px(tokens::CAPTION))
                .text_color(rgb(if selected { ACCENT } else { MUTED }))
                .cursor_pointer()
                .hover(|style| style.bg(rgba(tokens::HOVER_RGBA)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.set_inspector_region_kind(*option, cx);
                }))
                .child(kind_label(*option))
                .into_any_element()
        });
        let color_chips = PALETTE.iter().enumerate().map(|(index, tone)| {
            let selected = index == active_tone;
            div()
                .id(("region-color", index))
                .debug_selector(move || format!("region-color-{index}"))
                .w(px(18.))
                .h(px(18.))
                .rounded_full()
                .border_1()
                .border_color(rgb(if selected { TEXT } else { *tone }))
                .bg(rgb(*tone))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.set_inspector_region_color(index as u8, cx);
                }))
                .into_any_element()
        });

        div()
            .flex_none()
            .p_3()
            .flex()
            .flex_col()
            .gap_2()
            .border_b_1()
            .border_color(rgba(tokens::BORDER_RGBA))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(tokens::TITLE))
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(rgb(TEXT))
                            .child("编辑区域"),
                    )
                    .child(
                        div()
                            .text_size(px(tokens::CAPTION))
                            .text_color(rgb(FAINT))
                            .child("Enter 保存 · Esc 取消"),
                    ),
            )
            .child(label_box)
            .child(summary_box)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_size(px(tokens::CAPTION))
                            .text_color(rgb(MUTED))
                            .child("类型"),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .gap_1()
                            .children(kind_chips),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_size(px(tokens::CAPTION))
                            .text_color(rgb(MUTED))
                            .child("颜色"),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .children(color_chips),
                    ),
            )
            .when(error.is_some(), |this| {
                this.child(
                    div()
                        .debug_selector(|| "inspector-edit-error".to_string())
                        .text_size(px(tokens::CAPTION))
                        .text_color(rgb(ERROR))
                        .child(error.unwrap_or_default()),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_end()
                    .gap_2()
                    .child(inspector_button(
                        "取消",
                        "region-edit-cancel",
                        false,
                        move |this, window, cx| {
                            this.cancel_inspector_edit(Some(window), cx);
                        },
                        cx,
                    ))
                    .child(inspector_button(
                        "保存",
                        "region-edit-save",
                        true,
                        move |this, window, cx| {
                            this.commit_inspector_edit(Some(window), cx);
                        },
                        cx,
                    )),
            )
            .into_any_element()
    }

    pub(super) fn render_link_edit(&self, link: &Link, cx: &mut Context<Self>) -> AnyElement {
        let Some(InspectorEdit::Link {
            note, role, error, ..
        }) = self.inspector_edit.as_ref().filter(
            |edit| matches!(edit, InspectorEdit::Link { link_id, .. } if link_id == &link.id),
        )
        else {
            return div().into_any_element();
        };
        let note = note.clone();
        let role = *role;
        let error = error.clone();
        let note_box = self.inspector_field_box(
            "备注",
            InspectorField::LinkNote,
            &note,
            "写下这段实现和原文的关系…",
            "link-note-input",
            cx,
        );
        let role_chips = ROLES.iter().enumerate().map(|(index, option)| {
            let selected = role == *option;
            div()
                .id(("link-role", index))
                .debug_selector(move || format!("link-role-{index}"))
                .px(px(6.))
                .py(px(2.))
                .rounded_sm()
                .border_1()
                .border_color(if selected {
                    rgb(ACCENT)
                } else {
                    rgba(tokens::BORDER_RGBA)
                })
                .bg(rgb(if selected { ACCENT_SOFT } else { PANEL }))
                .text_size(px(tokens::CAPTION))
                .text_color(rgb(if selected { ACCENT } else { MUTED }))
                .cursor_pointer()
                .hover(|style| style.bg(rgba(tokens::HOVER_RGBA)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.set_inspector_link_role(*option, cx);
                }))
                .child(role_label(*option))
                .into_any_element()
        });

        div()
            .flex()
            .flex_col()
            .gap_2()
            .p_2()
            .mt_1()
            .rounded_md()
            .border_1()
            .border_color(rgba(tokens::BORDER_RGBA))
            .bg(rgb(PANEL))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _, _, cx| cx.stop_propagation()),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(tokens::TITLE))
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(rgb(TEXT))
                            .child("编辑关联"),
                    )
                    .child(
                        div()
                            .text_size(px(tokens::CAPTION))
                            .text_color(rgb(FAINT))
                            .child("Enter 保存 · Esc 取消"),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_size(px(tokens::CAPTION))
                            .text_color(rgb(MUTED))
                            .child("关系"),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .gap_1()
                            .children(role_chips),
                    ),
            )
            .child(note_box)
            .when(error.is_some(), |this| {
                this.child(
                    div()
                        .debug_selector(|| "inspector-edit-error".to_string())
                        .text_size(px(tokens::CAPTION))
                        .text_color(rgb(ERROR))
                        .child(error.unwrap_or_default()),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_end()
                    .gap_2()
                    .child(inspector_button(
                        "取消",
                        "link-edit-cancel",
                        false,
                        move |this, window, cx| {
                            this.cancel_inspector_edit(Some(window), cx);
                        },
                        cx,
                    ))
                    .child(inspector_button(
                        "保存",
                        "link-edit-save",
                        true,
                        move |this, window, cx| {
                            this.commit_inspector_edit(Some(window), cx);
                        },
                        cx,
                    )),
            )
            .into_any_element()
    }

    pub(super) fn inspector_text_for_range(
        &self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
    ) -> Option<String> {
        let text = self.inspector_edit.as_ref()?.text();
        let start = offset_from_utf16(text, range_utf16.start).min(text.len());
        let end = offset_from_utf16(text, range_utf16.end)
            .max(start)
            .min(text.len());
        let start = clamp_char_boundary(text, start);
        let end = clamp_char_boundary(text, end).max(start);
        actual_range.replace(offset_to_utf16(text, start)..offset_to_utf16(text, end));
        text.get(start..end).map(str::to_string)
    }

    pub(super) fn inspector_selection_for_input(&self) -> Option<UTF16Selection> {
        let text = self.inspector_edit.as_ref()?.text();
        let cursor = clamp_char_boundary(text, self.inspector_cursor);
        let anchor = self
            .inspector_anchor
            .map(|anchor| clamp_char_boundary(text, anchor))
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

    fn inspector_selection_bytes(&self, text: &str) -> Option<Range<usize>> {
        let cursor = clamp_char_boundary(text, self.inspector_cursor);
        let anchor = self
            .inspector_anchor
            .map(|anchor| clamp_char_boundary(text, anchor))?;
        (anchor != cursor).then(|| anchor.min(cursor)..anchor.max(cursor))
    }

    pub(super) fn inspector_marked_text_range(&self) -> Option<Range<usize>> {
        let text = self.inspector_edit.as_ref()?.text();
        self.inspector_marked_range.as_ref().map(|range| {
            let start = clamp_char_boundary(text, range.start);
            let end = clamp_char_boundary(text, range.end).max(start);
            offset_to_utf16(text, start)..offset_to_utf16(text, end)
        })
    }

    pub(super) fn inspector_unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.inspector_marked_range.take().is_some() {
            window.notify_text_input_changed(&self.inspector_focus);
            cx.notify();
        }
    }

    fn replace_inspector_range(
        &mut self,
        start: usize,
        end: usize,
        replacement: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let replacement = sanitize_single_line(replacement);
        let Some(edit) = self.inspector_edit.as_mut() else {
            return;
        };
        let text = edit.text_mut();
        let start = clamp_char_boundary(text, start.min(text.len()));
        let end = clamp_char_boundary(text, end.min(text.len())).max(start);
        text.replace_range(start..end, &replacement);
        let cursor = start + replacement.len();
        edit.set_error(None);
        self.inspector_cursor = cursor;
        self.inspector_anchor = None;
        self.inspector_marked_range = None;
        window.notify_text_input_changed(&self.inspector_focus);
        window.notify_text_selection_changed(&self.inspector_focus);
        cx.notify();
    }

    pub(super) fn inspector_replace_input_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(text) = self
            .inspector_edit
            .as_ref()
            .map(|edit| edit.text().to_string())
        else {
            return;
        };
        let (start, end) = if let Some(range) = range_utf16 {
            (
                clamp_char_boundary(&text, offset_from_utf16(&text, range.start)),
                clamp_char_boundary(&text, offset_from_utf16(&text, range.end)),
            )
        } else if let Some(marked) = self.inspector_marked_range.take() {
            (
                clamp_char_boundary(&text, marked.start),
                clamp_char_boundary(&text, marked.end),
            )
        } else if let Some(selection) = self.inspector_selection_bytes(&text) {
            (selection.start, selection.end)
        } else {
            let cursor = clamp_char_boundary(&text, self.inspector_cursor);
            (cursor, cursor)
        };
        self.replace_inspector_range(start, end.max(start), new_text, window, cx);
    }

    pub(super) fn inspector_replace_and_mark_input_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(text) = self
            .inspector_edit
            .as_ref()
            .map(|edit| edit.text().to_string())
        else {
            return;
        };
        let (start, end) = if let Some(range) = range_utf16 {
            (
                clamp_char_boundary(&text, offset_from_utf16(&text, range.start)),
                clamp_char_boundary(&text, offset_from_utf16(&text, range.end)),
            )
        } else if let Some(marked) = self.inspector_marked_range.take() {
            (
                clamp_char_boundary(&text, marked.start),
                clamp_char_boundary(&text, marked.end),
            )
        } else if let Some(selection) = self.inspector_selection_bytes(&text) {
            (selection.start, selection.end)
        } else {
            let cursor = clamp_char_boundary(&text, self.inspector_cursor);
            (cursor, cursor)
        };
        let sanitized = sanitize_single_line(new_text);
        self.replace_inspector_range(start, end.max(start), &sanitized, window, cx);
        if !sanitized.is_empty() {
            let insertion_start = start;
            self.inspector_marked_range = Some(insertion_start..insertion_start + sanitized.len());
            if let Some(selected) = new_selected_range_utf16 {
                let relative_start = offset_from_utf16(&sanitized, selected.start);
                let relative_end = offset_from_utf16(&sanitized, selected.end).max(relative_start);
                self.inspector_anchor = Some(insertion_start + relative_start);
                self.inspector_cursor = insertion_start + relative_end;
            }
            window.notify_text_input_changed(&self.inspector_focus);
            window.notify_text_selection_changed(&self.inspector_focus);
            cx.notify();
        }
    }

    pub(super) fn inspector_bounds_for_range(
        &self,
        range_utf16: Range<usize>,
        bounds: Bounds<gpui::Pixels>,
    ) -> Option<Bounds<gpui::Pixels>> {
        let text = self.inspector_edit.as_ref()?.text();
        let line = self.inspector_last_layout.as_ref()?;
        let display = single_line_display(text);
        if line.text.as_ref() != display.as_str() {
            return None;
        }
        let start = clamp_char_boundary(text, offset_from_utf16(text, range_utf16.start));
        let end = clamp_char_boundary(text, offset_from_utf16(text, range_utf16.end));
        Some(Bounds::from_corners(
            point(bounds.left() + line.x_for_index(start), bounds.top()),
            point(bounds.left() + line.x_for_index(end), bounds.bottom()),
        ))
    }

    pub(super) fn inspector_character_index_for_point(
        &self,
        point: gpui::Point<gpui::Pixels>,
    ) -> Option<usize> {
        let text = self.inspector_edit.as_ref()?.text();
        let line = self.inspector_last_layout.as_ref()?;
        let bounds = self.inspector_last_bounds?;
        let point = bounds.localize(&point)?;
        let display = single_line_display(text);
        if line.text.as_ref() != display.as_str() {
            return None;
        }
        let utf8_index = clamp_char_boundary(text, line.closest_index_for_x(point.x));
        Some(offset_to_utf16(text, utf8_index))
    }

    pub(super) fn inspector_text_length_utf16(&self) -> usize {
        self.inspector_edit
            .as_ref()
            .map_or(0, |edit| edit.text().encode_utf16().count())
    }

    pub(super) fn inspector_set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(text) = self
            .inspector_edit
            .as_ref()
            .map(|edit| edit.text().to_string())
        else {
            return;
        };
        let start = clamp_char_boundary(&text, offset_from_utf16(&text, range_utf16.start));
        let end = clamp_char_boundary(&text, offset_from_utf16(&text, range_utf16.end));
        self.inspector_cursor = end;
        self.inspector_anchor = (start != end).then_some(start);
        window.notify_text_selection_changed(&self.inspector_focus);
        cx.notify();
    }

    pub(super) fn inspector_accepts_text_input(&self) -> bool {
        self.inspector_edit.is_some()
    }

    fn move_inspector_cursor(
        &mut self,
        target: usize,
        extend_selection: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(text) = self
            .inspector_edit
            .as_ref()
            .map(|edit| edit.text().to_string())
        else {
            return;
        };
        let new_cursor = clamp_char_boundary(&text, target);
        if extend_selection {
            if self.inspector_anchor.is_none() {
                self.inspector_anchor = Some(clamp_char_boundary(&text, self.inspector_cursor));
            }
        } else {
            self.inspector_anchor = None;
        }
        self.inspector_cursor = new_cursor;
        self.inspector_marked_range = None;
        window.notify_text_selection_changed(&self.inspector_focus);
        cx.notify();
    }

    pub(super) fn on_inspector_key_down(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.inspector_edit.is_none() || self.inspector_marked_range.is_some() {
            return;
        }
        let key = event.keystroke.key.to_ascii_lowercase();
        let modifiers = event.keystroke.modifiers;
        let secondary = if cx.platform_info().is_mac() {
            modifiers.platform
        } else {
            modifiers.control
        };
        if secondary && key == "s" {
            self.commit_inspector_edit(Some(window), cx);
            cx.stop_propagation();
            return;
        }
        if secondary && key == "a" {
            let Some(text) = self
                .inspector_edit
                .as_ref()
                .map(|edit| edit.text().to_string())
            else {
                return;
            };
            self.inspector_anchor = Some(0);
            self.inspector_cursor = text.len();
            self.inspector_marked_range = None;
            window.notify_text_selection_changed(&self.inspector_focus);
            cx.notify();
            cx.stop_propagation();
            return;
        }
        if secondary && matches!(key.as_str(), "c" | "x" | "v") {
            let Some(text) = self
                .inspector_edit
                .as_ref()
                .map(|edit| edit.text().to_string())
            else {
                return;
            };
            let selection = self.inspector_selection_bytes(&text);
            match key.as_str() {
                "c" => {
                    if let Some(range) = selection {
                        if let Some(selected) = text.get(range) {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                selected.to_string(),
                            ));
                        }
                    }
                }
                "x" => {
                    if let Some(range) = selection {
                        self.replace_inspector_range(range.start, range.end, "", window, cx);
                    }
                }
                "v" => {
                    if let Some(pasted) = cx.read_from_clipboard().and_then(|item| item.text()) {
                        let (start, end) = selection.map_or_else(
                            || {
                                let cursor = clamp_char_boundary(&text, self.inspector_cursor);
                                (cursor, cursor)
                            },
                            |range| (range.start, range.end),
                        );
                        self.replace_inspector_range(start, end, &pasted, window, cx);
                    }
                }
                _ => {}
            }
            cx.stop_propagation();
            return;
        }
        let Some(text) = self
            .inspector_edit
            .as_ref()
            .map(|edit| edit.text().to_string())
        else {
            return;
        };
        let cursor = clamp_char_boundary(&text, self.inspector_cursor);
        let selection = self.inspector_selection_bytes(&text);
        let extend = modifiers.shift;
        match key.as_str() {
            "escape" => {
                self.cancel_inspector_edit(Some(window), cx);
            }
            "enter" => {
                self.commit_inspector_edit(Some(window), cx);
            }
            "tab" => {
                if let Some(InspectorEdit::Region { field, .. }) = self.inspector_edit.as_mut() {
                    let next = if *field == InspectorField::RegionLabel {
                        InspectorField::RegionSummary
                    } else {
                        InspectorField::RegionLabel
                    };
                    self.focus_inspector_field(next, window, cx);
                }
            }
            "left" => {
                let target = selection.map_or_else(
                    || previous_char_boundary(&text, cursor),
                    |range| range.start,
                );
                self.move_inspector_cursor(target, extend, window, cx);
            }
            "right" => {
                let target =
                    selection.map_or_else(|| next_char_boundary(&text, cursor), |range| range.end);
                self.move_inspector_cursor(target, extend, window, cx);
            }
            "home" => self.move_inspector_cursor(0, extend, window, cx),
            "end" => self.move_inspector_cursor(text.len(), extend, window, cx),
            "backspace" => {
                if let Some(range) = selection {
                    self.replace_inspector_range(range.start, range.end, "", window, cx);
                } else if cursor > 0 {
                    let previous = previous_char_boundary(&text, cursor);
                    self.replace_inspector_range(previous, cursor, "", window, cx);
                }
            }
            "delete" => {
                if let Some(range) = selection {
                    self.replace_inspector_range(range.start, range.end, "", window, cx);
                } else if cursor < text.len() {
                    let next = next_char_boundary(&text, cursor);
                    self.replace_inspector_range(cursor, next, "", window, cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
    }
}

fn inspector_button(
    label: &'static str,
    selector: &'static str,
    primary: bool,
    action: impl Fn(&mut HeronApp, &mut Window, &mut Context<HeronApp>) + 'static,
    cx: &mut Context<HeronApp>,
) -> AnyElement {
    div()
        .id(selector)
        .debug_selector(move || selector.to_string())
        .px_2()
        .py(px(4.))
        .rounded_md()
        .border_1()
        .border_color(if primary {
            rgb(ACCENT)
        } else {
            rgba(tokens::BORDER_RGBA)
        })
        .bg(rgb(if primary { ACCENT } else { PANEL }))
        .text_size(px(tokens::CAPTION))
        .text_color(rgb(if primary { PANEL } else { MUTED }))
        .cursor_pointer()
        .hover(|style| style.opacity(0.88))
        .on_click(cx.listener(move |this, _, window, cx| {
            cx.stop_propagation();
            action(this, window, cx);
        }))
        .child(label)
        .into_any_element()
}

pub(super) fn inspector_secondary_button(
    label: &'static str,
    selector: &'static str,
    action: impl Fn(&mut HeronApp, &mut Window, &mut Context<HeronApp>) + 'static,
    cx: &mut Context<HeronApp>,
) -> AnyElement {
    inspector_button(label, selector, false, action, cx)
}

pub(super) fn inspector_danger_button(
    label: &'static str,
    selector: &'static str,
    action: impl Fn(&mut HeronApp, &mut Window, &mut Context<HeronApp>) + 'static,
    cx: &mut Context<HeronApp>,
) -> AnyElement {
    div()
        .id(selector)
        .debug_selector(move || selector.to_string())
        .px_2()
        .py(px(3.))
        .rounded_md()
        .border_1()
        .border_color(rgba(tokens::BORDER_RGBA))
        .bg(rgb(PANEL))
        .text_size(px(tokens::CAPTION))
        .text_color(rgb(ERROR))
        .cursor_pointer()
        .hover(|style| style.bg(rgba(tokens::DIFF_DEL_RGBA)))
        .on_click(cx.listener(move |this, _, window, cx| {
            cx.stop_propagation();
            action(this, window, cx);
        }))
        .child(label)
        .into_any_element()
}

pub(super) struct InspectorInputElement {
    pub(super) app: Entity<HeronApp>,
    pub(super) field: InspectorField,
}

pub(super) struct InspectorInputPrepaint {
    line: ShapedLine,
    cursor: PaintQuad,
    scroll_x: gpui::Pixels,
}

impl Element for InspectorInputElement {
    type RequestLayoutState = ();
    type PrepaintState = InspectorInputPrepaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        // 这四个文件按归位表判在应用层，等到拆出视图代码时再共用 design::layout。
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = window.line_height().max(px(22.)).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<gpui::Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let app = self.app.read(cx);
        let style = window.text_style();
        let (text, placeholder) = match app.inspector_edit.as_ref() {
            Some(edit) => (
                edit.text().to_string(),
                match self.field {
                    InspectorField::RegionLabel => "例如：前向过程",
                    InspectorField::RegionSummary => "这一段在原理中起什么作用（可选）",
                    InspectorField::LinkNote => "写下这段实现和原文的关系…",
                },
            ),
            None => (String::new(), ""),
        };
        let display_text: SharedString = if text.is_empty() {
            placeholder.to_string().into()
        } else {
            single_line_display(&text).into()
        };
        let display_color = if text.is_empty() {
            rgb(FAINT).into()
        } else {
            style.color
        };
        let run = TextRun {
            len: display_text.len(),
            font: style.font(),
            color: display_color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let font_pixels = style.font_size.to_pixels(window.rem_size());
        let line = window
            .text_system()
            .shape_line(display_text, font_pixels, &[run], None);
        let cursor_index = if text.is_empty() {
            0
        } else {
            clamp_char_boundary(&text, app.inspector_cursor)
        };
        let cursor_x = line.x_for_index(cursor_index);
        let max_visible_x = (bounds.size.width - px(12.)).max(px(0.));
        let scroll_x = if cursor_x > max_visible_x {
            cursor_x - max_visible_x
        } else {
            px(0.)
        };
        let visible_cursor_x = (cursor_x - scroll_x).max(px(0.));
        let cursor = fill(
            Bounds::new(
                point(bounds.left() + visible_cursor_x, bounds.top() + px(2.)),
                size(px(1.5), bounds.size.height - px(4.)),
            ),
            rgb(ACCENT),
        );
        InspectorInputPrepaint {
            line,
            cursor,
            scroll_x,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<gpui::Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus_handle = self.app.read(cx).inspector_focus.clone();
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.app.clone()),
            cx,
        );
        prepaint
            .line
            .paint(
                point(bounds.left() - prepaint.scroll_x, bounds.top()),
                bounds.size.height,
                gpui::TextAlign::Left,
                None,
                window,
                cx,
            )
            .ok();
        let focused = focus_handle.is_focused(window);
        if focused {
            window.paint_quad(prepaint.cursor.clone());
        }
        let line = prepaint.line.clone();
        self.app.update(cx, |app, _| {
            app.inspector_last_layout = Some(line);
            app.inspector_last_bounds = Some(bounds);
            if !focused && app.inspector_marked_range.is_some() {
                app.inspector_marked_range = None;
            }
        });
    }
}
