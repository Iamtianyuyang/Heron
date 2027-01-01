use super::*;

impl HeronApp {
    pub(in crate::app) fn discard_inspector_edit(&mut self) {
        self.inspector_edit = None;
        self.inspector_cursor = 0;
        self.inspector_anchor = None;
        self.inspector_marked_range = None;
        self.inspector_last_layout = None;
        self.inspector_last_bounds = None;
    }

    pub(in crate::app) fn inspector_has_unsaved_changes(&self) -> bool {
        self.inspector_edit
            .as_ref()
            .is_some_and(InspectorEdit::is_dirty)
    }

    pub(in crate::app) fn guard_dirty_inspector(&mut self, destination: &str) -> bool {
        if !self.inspector_has_unsaved_changes() {
            return false;
        }
        self.status = super::super::Status {
            tone: Tone::Warn,
            message: format!(
                "检查器有未保存修改，已保留草稿；请先保存或取消编辑，再{destination}。"
            ),
        };
        true
    }

    pub(in crate::app) fn inspector_region_is_editing(&self, region_id: &str) -> bool {
        matches!(
            &self.inspector_edit,
            Some(InspectorEdit::Region { region_id: editing, .. }) if editing == region_id
        )
    }

    pub(in crate::app) fn inspector_link_is_editing(&self, link_id: &str) -> bool {
        matches!(
            &self.inspector_edit,
            Some(InspectorEdit::Link { link_id: editing, .. }) if editing == link_id
        )
    }

    pub(in crate::app) fn start_region_edit(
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
            self.status = super::super::Status {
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

    pub(in crate::app) fn start_link_edit(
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
            self.status = super::super::Status {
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

    pub(in crate::app) fn focus_inspector_field(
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

    pub(in crate::app) fn finish_inspector_edit(
        &mut self,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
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

    pub(in crate::app) fn cancel_inspector_edit(
        &mut self,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        if self.inspector_edit.is_none() {
            return;
        }
        self.status = super::super::Status {
            tone: Tone::Info,
            message: "已取消编辑，未写入 SQLite".to_string(),
        };
        self.finish_inspector_edit(window, cx);
    }

    pub(in crate::app) fn set_inspector_error(&mut self, message: String, cx: &mut Context<Self>) {
        if let Some(edit) = self.inspector_edit.as_mut() {
            edit.set_error(Some(message.clone()));
        }
        self.status = super::super::Status {
            tone: Tone::Error,
            message,
        };
        cx.notify();
    }

    pub(in crate::app) fn commit_inspector_edit(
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
                    self.status = super::super::Status {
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
                        self.status = super::super::Status {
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
                    self.status = super::super::Status {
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
                        self.status = super::super::Status {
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

    pub(in crate::app) fn set_inspector_region_kind(
        &mut self,
        kind: RegionKind,
        cx: &mut Context<Self>,
    ) {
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

    pub(in crate::app) fn set_inspector_region_color(&mut self, tone: u8, cx: &mut Context<Self>) {
        if let Some(InspectorEdit::Region { color, error, .. }) = self.inspector_edit.as_mut() {
            *color = Some(tone);
            *error = None;
            cx.notify();
        }
    }

    pub(in crate::app) fn set_inspector_link_role(&mut self, role: Role, cx: &mut Context<Self>) {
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

    pub(in crate::app) fn duplicate_region_action(
        &mut self,
        region_id: String,
        cx: &mut Context<Self>,
    ) {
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
            self.status = super::super::Status {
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
                self.status = super::super::Status {
                    tone: Tone::Success,
                    message: format!(
                        "已新增区域「{label}」（可撤销）· revision {}",
                        state.registry_revision
                    ),
                };
                cx.notify();
            }
            Some(Err(error)) => {
                self.status = super::super::Status {
                    tone: Tone::Error,
                    message: error.to_string(),
                };
                cx.notify();
            }
            None => {}
        }
    }
}
