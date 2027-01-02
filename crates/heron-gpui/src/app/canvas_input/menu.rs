use super::*;

impl HeronApp {
    pub(in crate::app) fn selected_canvas_menu_subject(&self) -> Option<CanvasMenuSubject> {
        if let Some(link_id) = &self.selected_link {
            return Some(CanvasMenuSubject::Link {
                link_id: link_id.clone(),
            });
        }
        self.selected_region
            .as_ref()
            .map(|id| CanvasMenuSubject::Target(CanvasTarget::Region { id: id.clone() }))
    }

    pub(in crate::app) fn canvas_link_is_rewirable(&self, link_id: &str) -> bool {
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

    pub(in crate::app) fn guard_dirty_canvas_note(&mut self, destination: &str) -> bool {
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

    pub(in crate::app) fn discard_canvas_note_edit(&mut self) {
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

    pub(in crate::app) fn finish_canvas_note_edit(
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

    pub(in crate::app) fn start_canvas_note_edit(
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
            confirm_cancel: false,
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

    pub(in crate::app) fn cancel_canvas_note_edit(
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

    pub(in crate::app) fn commit_canvas_note_edit(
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

    pub(in crate::app) fn open_canvas_menu(
        &mut self,
        subject: CanvasMenuSubject,
        cx: &mut Context<Self>,
    ) {
        self.canvas.pending_rewire = None;
        self.canvas.menu = Some(CanvasActionMenu { subject });
        cx.notify();
    }
}
