use super::*;

impl HeronApp {
    pub(in crate::app) fn code_anchor_for_key(&self, key: &str) -> Option<CodeAnchor> {
        let session = self.session.as_ref()?;
        let file = &session.registry().file;
        file.links
            .iter()
            .map(|link| &link.code)
            .chain(file.code_blocks.iter().map(|block| &block.code))
            .find(|anchor| code_key(anchor) == key)
            .cloned()
    }

    pub(in crate::app) fn create_canvas_link(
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

    pub(in crate::app) fn reject_canvas_rewire(&mut self, message: &str, cx: &mut Context<Self>) {
        self.status = Status {
            tone: Tone::Warn,
            message: message.to_string(),
        };
        cx.notify();
    }

    pub(in crate::app) fn rewire_canvas_link(
        &mut self,
        link_id: &str,
        endpoint: &CanvasWireEnd,
        target: &CanvasWireEnd,
        scene: &super::super::canvas::CanvasBaseScene,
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

    pub(in crate::app) fn on_canvas_scroll(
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

    pub(in crate::app) fn on_canvas_note_scroll(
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

    pub(in crate::app) fn handle_canvas_key_down(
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
}
